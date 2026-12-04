//! The JavaScript engine: QuickJS (the `rquickjs` crate), one runtime on a thread of its own for each running plugin, so a plugin stuck in a
//! loop can never hold Frameling up. It runs the very same prelude the Electron app's sandbox runs, so `frameling.*` is the same object with
//! the same names. Its only way out is the two channels in `Worker`; it has no files, no network, no timers but the ones here.
//!
//! Stuck code is stopped with QuickJS's interrupt handler (a flag the host raises), which ends a loop that would otherwise never give the
//! thread back. Memory is capped by the runtime itself.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::function::Func;
use rquickjs::{ArrayBuffer, Context, Ctx, Function, Object, Runtime, TypedArray, Value as JsValue};
use serde_json::{json, Value};

use crate::wire::{adopt, Msg};

const PRELUDE: &str = include_str!("prelude.js");
const BOOTSTRAP: &str = include_str!("bootstrap.js");

/// QuickJS refuses more memory past this. It is a quarter of a gigabyte over the watchdog's 1 GB, so the watchdog turns a plugin off for holding too much before the engine runs dry.
pub const MEMORY_CAP: usize = 1280 * 1024 * 1024;

enum ToWorker {
    Msg(Msg),
    /// What a `fetch` the plugin made came to (the request ran on a thread of its own).
    Fetched(u64, Result<crate::net::Reply, String>),
    Stop,
}

/// What the worker starts with.
#[derive(Clone, Debug)]
pub struct Boot {
    pub code: String,
    pub id: String,
    pub name: String,
    pub version: String,
    /// The plugin may use the internet (it listed sites and the person allowed it). A plugin without this is told so when it tries.
    pub network: bool,
    /// The https sites (origins) its `fetch` may reach; nothing else is ever contacted (`net.rs`).
    pub sites: Vec<String>,
}

/// The host's end of a running plugin.
pub struct Worker {
    tx: Sender<ToWorker>,
    rx: Receiver<Value>,
    interrupt: Arc<AtomicBool>,
    memory: Arc<AtomicU64>,
    done: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts the engine on its own thread. `wake` is called when something arrives from the plugin (the window asks to be drawn again).
    pub fn start(boot: Boot, wake: Arc<dyn Fn() + Send + Sync>) -> Worker {
        let (tx, wrx) = channel::<ToWorker>();
        let (wtx, rx) = channel::<Value>();
        let interrupt = Arc::new(AtomicBool::new(false));
        let memory = Arc::new(AtomicU64::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let (i2, m2, d2) = (interrupt.clone(), memory.clone(), done.clone());
        let self_tx = tx.clone();
        let join = std::thread::Builder::new()
            .name(format!("plugin-{}", boot.id))
            // Plenty for the engine's own stack (QuickJS is told its limit below).
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                run(boot, wrx, wtx, self_tx, i2, m2, wake);
                d2.store(true, Ordering::SeqCst);
            })
            .ok();
        Worker { tx, rx, interrupt, memory, done, join }
    }

    /// Sends a message to the plugin (it hears it when it is next free).
    pub fn post(&self, msg: Msg) {
        let _ = self.tx.send(ToWorker::Msg(msg));
    }

    /// The next message the plugin sent, if any.
    pub fn try_recv(&self) -> Option<Value> {
        self.rx.try_recv().ok()
    }

    /// What the plugin's runtime holds now, in bytes (as of the last time it was free).
    pub fn memory(&self) -> u64 {
        self.memory.load(Ordering::Relaxed)
    }

    /// The thread has ended (turned off, or it could not start).
    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// Ends it now, even one stuck in a loop: the interrupt flag makes QuickJS give the thread back.
    pub fn stop(&mut self) {
        self.interrupt.store(true, Ordering::SeqCst);
        let _ = self.tx.send(ToWorker::Stop);
        if let Some(j) = self.join.take() {
            // A thread that has been told to stop ends within a moment; one that somehow does not is left to end on its own.
            let t0 = Instant::now();
            while !j.is_finished() && t0.elapsed() < Duration::from_millis(300) {
                std::thread::sleep(Duration::from_millis(2));
            }
            if j.is_finished() {
                let _ = j.join();
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn eval_named<'js>(ctx: &Ctx<'js>, code: &str, name: &str) -> rquickjs::Result<JsValue<'js>> {
    let mut o = EvalOptions::default();
    o.global = true;
    o.strict = false;
    o.filename = Some(name.to_string());
    ctx.eval_with_options(code, o)
}

fn describe(ctx: &Ctx<'_>, e: rquickjs::Error) -> String {
    if e.is_exception() {
        let ex = ctx.catch();
        if let Some(o) = ex.as_object() {
            let m: String = o.get("message").unwrap_or_default();
            return m;
        }
    }
    e.to_string()
}

fn run(boot: Boot, rx: Receiver<ToWorker>, tx: Sender<Value>, back: Sender<ToWorker>, interrupt: Arc<AtomicBool>, memory: Arc<AtomicU64>, wake: Arc<dyn Fn() + Send + Sync>) {
    let Ok(rt) = Runtime::new() else { return };
    rt.set_memory_limit(MEMORY_CAP);
    rt.set_max_stack_size(512 * 1024);
    {
        let i = interrupt.clone();
        rt.set_interrupt_handler(Some(Box::new(move || i.load(Ordering::Relaxed))));
    }
    let Ok(ctx) = Context::full(&rt) else { return };
    let timers: Rc<RefCell<BTreeMap<u64, Instant>>> = Rc::new(RefCell::new(BTreeMap::new()));
    let tx2 = tx.clone();
    let wake2 = wake.clone();
    let boot_json = json!({ "t": "boot", "code": boot.code, "plugin": { "id": boot.id, "name": boot.name, "version": boot.version }, "network": boot.network }).to_string();
    let booted = ctx.with(|ctx| -> Result<(), String> {
        let g = ctx.globals();
        let t1 = timers.clone();
        g.set("__timer", Func::from(move |id: f64, ms: f64| {
            t1.borrow_mut().insert(id as u64, Instant::now() + Duration::from_millis(ms.max(0.0) as u64));
        })).map_err(|e| e.to_string())?;
        let t2 = timers.clone();
        g.set("__untimer", Func::from(move |id: f64| {
            t2.borrow_mut().remove(&(id as u64));
        })).map_err(|e| e.to_string())?;
        // `fetch`: the request runs on a thread of its own and its outcome comes back as a message, so the plugin is never held up by the network.
        let (sites, in_flight, back2, wake3, stop3) = (boot.sites.clone(), Arc::new(std::sync::atomic::AtomicUsize::new(0)), back.clone(), wake.clone(), interrupt.clone());
        g.set("__fetch", Func::from(move |id: f64, meta: String, body: Option<TypedArray<'_, u8>>| -> bool {
            let Ok(m) = serde_json::from_str::<Value>(&meta) else { return false };
            let headers: Vec<(String, String)> = m["headers"].as_array().map(|a| a.iter().filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))).collect()).unwrap_or_default();
            let req = crate::net::Request { url: m["url"].as_str().unwrap_or("").to_string(), method: m["method"].as_str().unwrap_or("GET").to_string(), headers, body: body.and_then(|t| t.as_bytes().map(<[u8]>::to_vec)).unwrap_or_default() };
            if in_flight.load(Ordering::SeqCst) >= crate::net::MAX_IN_FLIGHT {
                return false;
            }
            in_flight.fetch_add(1, Ordering::SeqCst);
            let (sites, back, wake, flight, stop) = (sites.clone(), back2.clone(), wake3.clone(), in_flight.clone(), stop3.clone());
            let id = id as u64;
            std::thread::spawn(move || {
                let out = crate::net::run(&req, &sites, &stop);
                flight.fetch_sub(1, Ordering::SeqCst);
                let _ = back.send(ToWorker::Fetched(id, out));
                wake();
            });
            true
        })).map_err(|e| e.to_string())?;
        g.set("__send", Func::from(move |ctx: Ctx<'_>, json: String, bufs: rquickjs::Array<'_>| {
            let mut v: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
            let mut bytes: Vec<Vec<u8>> = Vec::new();
            for i in 0..bufs.len() {
                let item: rquickjs::Result<JsValue> = bufs.get(i);
                let b = item.ok().and_then(|x| TypedArray::<u8>::from_value(x).ok()).and_then(|t| t.as_bytes().map(<[u8]>::to_vec)).unwrap_or_default();
                bytes.push(b);
            }
            let _ = ctx;
            adopt(&mut v, &bytes);
            let _ = tx2.send(v);
            wake2();
        })).map_err(|e| e.to_string())?;
        // Where the plugin's own script is loaded: as a classic script under a name the error lines carry.
        let name = format!("frameling-plugin:{}", boot.id);
        g.set("__framelingLoad", Func::from(move |ctx: Ctx<'_>, code: String, _api: JsValue| -> rquickjs::Result<()> {
            match eval_named(&ctx, &code, &name) {
                Ok(_) => Ok(()),
                Err(e) => {
                    // A mistake in how the code is written: say it as an ordinary error that carries the line, so it is reported like any other.
                    if e.is_exception() {
                        let ex = ctx.catch();
                        if let Some(o) = ex.as_object() {
                            let is_syntax: String = o.get("name").unwrap_or_default();
                            if is_syntax == "SyntaxError" {
                                let msg: String = o.get("message").unwrap_or_default();
                                let stack: String = o.get("stack").unwrap_or_default();
                                let plain: Object = ctx.eval("new Error('')")?;
                                plain.set("message", msg)?;
                                plain.set("stack", stack)?;
                                return Err(ctx.throw(plain.into_value()));
                            }
                        }
                        return Err(ctx.throw(ex));
                    }
                    Err(e)
                }
            }
        })).map_err(|e| e.to_string())?;
        eval_named(&ctx, BOOTSTRAP, "frameling-bootstrap").map_err(|e| describe(&ctx, e))?;
        eval_named(&ctx, PRELUDE, "frameling-prelude").map_err(|e| describe(&ctx, e))?;
        let boot_fn: Function = g.get("__boot").map_err(|e| e.to_string())?;
        boot_fn.call::<_, ()>((boot_json,)).map_err(|e| describe(&ctx, e))?;
        Ok(())
    });
    if let Err(e) = booted {
        eprintln!("plugin engine did not start: {e}");
        let _ = tx.send(json!({ "t": "error", "message": e, "loading": true }));
        wake();
        return;
    }
    // Promises that nobody caught are reported the way a browser's worker reports them.
    rt.set_host_promise_rejection_tracker(Some(Box::new(|ctx, promise, reason, handled| {
        if let Ok(f) = ctx.globals().get::<_, Function>("__rejection") {
            let _ = f.call::<_, ()>((promise, reason, handled));
        }
    })));
    let running = Cell::new(true);
    let drain = |rt: &Runtime| {
        // Everything the plugin's promises have queued, until there is nothing left to do.
        for _ in 0..100_000 {
            match rt.execute_pending_job() {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    let _ = e;
                    break;
                }
            }
        }
        ctx.with(|ctx| {
            if let Ok(f) = ctx.globals().get::<_, Function>("__flush") {
                let _ = f.call::<_, ()>(());
            }
        });
        memory.store(rt.memory_usage().memory_used_size.max(0) as u64, Ordering::Relaxed);
    };
    drain(&rt);
    while running.get() && !interrupt.load(Ordering::Relaxed) {
        // The next timer that is due, or wait for a message.
        let now = Instant::now();
        let next = timers.borrow().iter().min_by_key(|(_, at)| **at).map(|(id, at)| (*id, *at));
        let wait = match next {
            Some((_, at)) => at.saturating_duration_since(now),
            None => Duration::from_millis(100),
        };
        match rx.recv_timeout(wait) {
            Ok(ToWorker::Stop) | Err(RecvTimeoutError::Disconnected) => running.set(false),
            Ok(ToWorker::Fetched(id, out)) => {
                ctx.with(|ctx| {
                    let g = ctx.globals();
                    let Ok(f) = g.get::<_, Function>("__fetched") else { return };
                    match out {
                        Ok(r) => {
                            let head = json!({ "status": r.status, "statusText": r.status_text, "url": r.url, "headers": r.headers }).to_string();
                            let body = ArrayBuffer::new(ctx.clone(), r.body).ok();
                            let _ = f.call::<_, ()>((id as f64, true, head, body));
                        }
                        Err(e) => {
                            let _ = f.call::<_, ()>((id as f64, false, e, Option::<ArrayBuffer>::None));
                        }
                    }
                });
                drain(&rt);
            }
            Ok(ToWorker::Msg(m)) => {
                ctx.with(|ctx| {
                    let g = ctx.globals();
                    let Ok(f) = g.get::<_, Function>("__deliver") else { return };
                    let mut arrays: Vec<JsValue> = Vec::new();
                    for b in &m.bufs {
                        if let Ok(ab) = ArrayBuffer::new(ctx.clone(), b.clone()) {
                            arrays.push(ab.into_value());
                        }
                    }
                    let list = rquickjs::Array::new(ctx.clone());
                    if let Ok(list) = list {
                        for (i, a) in arrays.into_iter().enumerate() {
                            let _ = list.set(i, a);
                        }
                        let _ = f.call::<_, ()>((m.value.to_string(), list));
                    }
                });
                drain(&rt);
            }
            Err(RecvTimeoutError::Timeout) => {
                let due: Vec<u64> = {
                    let now = Instant::now();
                    timers.borrow().iter().filter(|(_, at)| **at <= now).map(|(id, _)| *id).collect()
                };
                for id in due {
                    timers.borrow_mut().remove(&id);
                    ctx.with(|ctx| {
                        if let Ok(f) = ctx.globals().get::<_, Function>("__runTimer") {
                            let _ = f.call::<_, ()>((id as f64,));
                        }
                    });
                    drain(&rt);
                }
            }
        }
    }
}
