//! The remote door in the app (`src/remotedoor/driver.ts`, `instance.ts`, `switch.ts`, `log.ts`): what a request does once the server has
//! handed it over. Reads are answered at once. A run presses commands and makes choices one step a frame, so what each command queues is done
//! before the next, and the whole run is one Undo step, taken back whole if any step fails. A request that would change the drawing while
//! someone is drawing, a dialog is open, or another run is under way is refused, never queued.

use super::handler::Ask;
use super::rules::*;
use super::server::{self, Pending, Problem, Server};
use crate::app::plugins::scripts::Scripts;
use crate::app::shell::Shell;
use fl_doc::doc::find_layer;
use fl_doc::jv::list;
use fl_doc::store::{GroupMark, Store, UiPatch};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const LOG_LIMIT: usize = 200;

/// What `GET /v1` says the door reaches (held to today's in `goldens/remote`).
pub const REACHES: [&str; 5] = ["commands", "choices", "scripts", "state", "document summary"];

/// How long a shown key stays shown.
pub const SHOW_FOR: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Refused,
    Failed,
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub at: String,
    pub what: String,
    pub outcome: Outcome,
    pub note: Option<String>,
}

/// What the commands, the pill and the window asked for; the app does them each frame (it has the clipboard and the toasts).
#[derive(Default)]
pub struct Wants {
    pub toggle: Option<bool>,
    pub window: bool,
    pub copy_key: bool,
    pub copy_address: bool,
    pub roll: bool,
    /// The door closed with a script going: stop it.
    pub stop_script: bool,
}

/// A script the door started, and who is waiting for how it went.
struct ScriptWait {
    reply: Sender<Option<Value>>,
    what: String,
}

pub type WantsHandle = Rc<RefCell<Wants>>;

struct Run {
    reply: Sender<Option<Value>>,
    steps: Vec<Step>,
    next: usize,
    mark: Option<GroupMark>,
    what: String,
    label: String,
    /// Frames to leave after a press, so what it queued is done before the next step.
    settle: u8,
}

pub struct Door {
    key: Arc<Mutex<String>>,
    tx: Sender<Pending>,
    rx: Receiver<Pending>,
    server: Option<Server>,
    pub problem: Option<Problem>,
    pub port: u16,
    pub port_text: String,
    pub log: Vec<LogEntry>,
    run: Option<Run>,
    script: Option<ScriptWait>,
    /// When the key was shown on the Plugins page (it hides itself after a few seconds).
    pub key_shown_at: Option<Instant>,
    pub last_driven: Option<Instant>,
    pub window_open: bool,
    /// Words for a toast, taken by the app.
    pub says: Vec<String>,
    pub confirm_roll: bool,
    wants: WantsHandle,
}

fn prefs_path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("remote-door-port.json"))
}

fn load_port() -> u16 {
    prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.get("port").and_then(Value::as_u64)).filter(|p| server::valid_port(*p as u32)).map_or(server::DEFAULT_PORT, |p| p as u16)
}

pub(super) fn ok(body: Value) -> Value {
    let mut b = json!({"ok": true});
    if let (Some(m), Some(o)) = (b.as_object_mut(), body.as_object()) {
        for (k, v) in o {
            m.insert(k.clone(), v.clone());
        }
    }
    json!({"status": 200, "body": b})
}

pub(super) fn no(status: u16, reason: &str, message: &str, extra: Value) -> Value {
    let mut b = json!({"ok": false, "reason": reason, "message": message});
    if let (Some(m), Some(o)) = (b.as_object_mut(), extra.as_object()) {
        for (k, v) in o {
            m.insert(k.clone(), v.clone());
        }
    }
    json!({"status": status, "body": b})
}

impl Door {
    pub fn new() -> Door {
        let (tx, rx) = server::channel_pair();
        let port = load_port();
        Door { key: Arc::new(Mutex::new(String::new())), tx, rx, server: None, problem: None, port, port_text: port.to_string(), log: Vec::new(), run: None, script: None, key_shown_at: None, last_driven: None, window_open: false, says: Vec::new(), confirm_roll: false, wants: Rc::default() }
    }

    pub fn wants(&self) -> WantsHandle {
        self.wants.clone()
    }

    pub fn running(&self) -> bool {
        self.server.is_some()
    }

    pub fn address(&self) -> String {
        self.server.as_ref().map(Server::address).unwrap_or_default()
    }

    pub fn moved(&self) -> bool {
        self.server.as_ref().is_some_and(|s| s.moved)
    }

    pub fn key(&self) -> String {
        let mut k = self.key.lock().unwrap_or_else(|e| e.into_inner());
        if k.is_empty() {
            *k = server::read_or_make_key();
        }
        k.clone()
    }

    /// A new key. The old one stops working at once.
    pub fn roll(&mut self) {
        let k = server::write_key(&server::make_key());
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = k;
    }

    pub fn set_port(&mut self, text: &str) -> bool {
        self.port_text = text.to_string();
        let Ok(p) = text.trim().parse::<u32>() else { return false };
        if !server::valid_port(p) {
            return false;
        }
        self.port = p as u16;
        if let Some(path) = prefs_path() {
            crate::app::shell::prefs::write_atomic(&path, json!({"port": p}).to_string().as_bytes());
        }
        true
    }

    /// Is what is in the port box a port?
    pub fn set_port_valid(&self) -> bool {
        self.port_text.trim().parse::<u32>().is_ok_and(server::valid_port)
    }

    pub fn note(&mut self, what: &str, outcome: Outcome, note: Option<&str>) {
        let at = jiff::Zoned::now().strftime("%H:%M:%S").to_string();
        self.log.insert(0, LogEntry { at, what: what.to_string(), outcome, note: note.map(String::from) });
        self.log.truncate(LOG_LIMIT);
    }

    /// The person switched it on. True when it is open now.
    pub fn open(&mut self, ctx: &egui::Context) -> bool {
        if self.server.is_some() {
            return true;
        }
        self.key();
        match {
            let c = ctx.clone();
            Server::open(self.port, false, self.key.clone(), self.tx.clone(), Arc::new(move || c.request_repaint()))
        } {
            Ok(s) => {
                self.problem = None;
                let (port, moved) = (s.port, s.moved);
                self.server = Some(s);
                let _ = moved;
                self.note(&format!("Remote door switched on (port {port})"), Outcome::Done, None);
                self.says.push("The remote door is open, on this computer only. A program with your key can drive Frameling. Switch it off from the pill at the top, or here.".into());
                true
            }
            Err(p) => {
                self.problem = Some(p);
                self.says.push(if p == Problem::PortBusy { format!("The remote door could not open: port {} is taken by another program. Pick another in the Remote door window.", self.port) } else { "The remote door could not open. Try again from the Remote door window.".to_string() });
                false
            }
        }
    }

    /// The person (or Stop everything, or the app) switched it off.
    pub fn close(&mut self, why: Option<&str>) {
        let Some(s) = self.server.take() else { return };
        s.close();
        self.fail_run("The door was closed part way. Everything it had done was taken back.", "closed");
        if let Some(w) = self.script.take() {
            let m = "The door was closed while the script was running, so it was stopped. Everything it had done was taken back.";
            let _ = w.reply.send(Some(no(503, "closed", m, json!({}))));
            self.note(&w.what, Outcome::Failed, Some(m));
            self.wants.borrow_mut().stop_script = true;
        }
        self.note("Remote door switched off", Outcome::Done, why);
        if let Some(w) = why {
            self.says.push(format!("The remote door is off. {w}"));
        }
    }

    fn busy(&self, ctx: &egui::Context, shell: &Shell, scripts_running: bool) -> Busy {
        Busy { pointer_down: ctx.input(|i| i.pointer.any_down()), dialog_open: shell.dialog_open(), script_running: scripts_running, run_in_progress: self.run.is_some() || self.script.is_some() }
    }

    fn fail_run(&mut self, message: &str, reason: &str) {
        if let Some(r) = self.run.take() {
            let _ = r.reply.send(Some(no(503, reason, message, json!({}))));
            self.note(&r.what, Outcome::Failed, Some(message));
        }
    }

    /// One frame of the door: handles what the server handed over, and carries on a run under way.
    pub fn frame(&mut self, ctx: &egui::Context, shell: &mut Shell, store: &Rc<RefCell<Store>>, scripts: &Scripts) {
        let w = std::mem::take(&mut *self.wants.borrow_mut());
        if let Some(on) = w.toggle {
            if on { self.open(ctx); } else { self.close(None) }
        }
        if w.window {
            self.window_open = true;
        }
        if w.roll {
            self.window_open = true;
            self.confirm_roll = true;
        }
        if w.copy_key {
            ctx.copy_text(self.key());
            self.says.push("Copied the key. It is not shown on screen. Give it to the program that should drive Frameling.".into());
        }
        if w.copy_address {
            let a = self.address();
            if a.is_empty() {
                self.says.push("The remote door is off, so there is no address yet.".into());
            } else {
                ctx.copy_text(a.clone());
                self.says.push(format!("Copied {a}."));
            }
        }
        if w.stop_script {
            scripts.stop();
        }
        if self.server.is_none() {
            while let Ok(p) = self.rx.try_recv() {
                let _ = p.reply.send(None);
            }
            return;
        }
        if self.run.is_some() {
            self.step_run(ctx, shell, store);
            ctx.request_repaint();
            return;
        }
        if self.script.is_some() {
            ctx.request_repaint();
            if let Some(o) = scripts.take_remote() {
                if let Some(w) = self.script.take() {
                    let (answer, outcome, note) = super::script::answer(&super::script::ScriptResult::from_outcome(&o));
                    self.note(&w.what, outcome, note.as_deref());
                    let _ = w.reply.send(Some(answer));
                }
            }
        }
        if let Ok(p) = self.rx.try_recv() {
            self.answer(ctx, shell, store, p, scripts);
            ctx.request_repaint();
        }
    }

    fn answer(&mut self, ctx: &egui::Context, shell: &mut Shell, store: &Rc<RefCell<Store>>, p: Pending, scripts: &Scripts) {
        let send = |v: Value| {
            let _ = p.reply.send(Some(v));
        };
        let busy = self.busy(ctx, shell, scripts.running() && self.script.is_none());
        let busy_answer = |door: &mut Door, what: &str| -> Option<Value> {
            let (d, m) = busy_reason(busy)?;
            door.note(what, Outcome::Refused, Some(m));
            Some(no(409, "busy", m, json!({"detail": d, "retryInMs": RETRY_MS})))
        };
        match &p.ask {
            Ask::Hello => send(ok(json!({"app": "frameling", "door": "remote", "version": 1, "reaches": REACHES, "busy": busy_reason(Busy { run_in_progress: false, ..busy }).map(|b| b.0)}))),
            Ask::State => {
                let st = store.borrow();
                let ui = st.ui();
                let doc = st.doc();
                let layer = find_layer(doc, ui.active_layer_id.as_deref());
                let drawing = layer.and_then(|l| fl_doc::doc::cel_at(l, ui.frame).and_then(|ci| list(l, "cels")[ci].get("drawingId").cloned())).unwrap_or(Value::Null);
                send(ok(json!({"frame": num(ui.frame), "frames": num(fl_doc::jv::f(doc, "length")), "activeLayerId": ui.active_layer_id, "selection": ui.selection, "drawingId": drawing, "dirty": ui.dirty, "undoSteps": st.history_list().0.len(), "busy": busy_reason(busy).map(|b| b.0)})));
            }
            Ask::Document => {
                let st = store.borrow();
                send(ok(summarize(&st.root_doc())));
            }
            Ask::Commands => {
                let mut cmds: Vec<Value> = shell.registry.all_commands().iter().filter(|c| is_runnable(&c.id)).map(|c| json!({"id": c.id, "label": c.label, "category": c.category, "description": c.description.clone().unwrap_or_default(), "keys": shell.command_keys(c), "enabled": shell.enabled(c)})).collect();
                cmds.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
                send(ok(json!({"commands": cmds})));
            }
            Ask::Run(body) => match clean_run(body.as_ref().unwrap_or(&Value::Null)) {
                Err(e) => {
                    self.note("A run that could not be read", Outcome::Refused, Some(&e.message));
                    send(no(if e.refused { 403 } else { 400 }, if e.refused { "refused" } else { "invalid" }, &e.message, json!({})));
                }
                Ok(run) => {
                    let labels = |id: &str| shell.registry.get_command(id).map(|c| c.label.clone());
                    let what = describe_run(&run.steps, &labels);
                    if let Some(v) = busy_answer(self, &what) {
                        return send(v);
                    }
                    self.last_driven = Some(Instant::now());
                    let mark = store.borrow_mut().start_group();
                    self.run = Some(Run { reply: p.reply.clone(), steps: run.steps, next: 0, mark: Some(mark), what, label: run.label, settle: 0 });
                }
            },
            Ask::Script(body) => match clean_script(body.as_ref().unwrap_or(&Value::Null)) {
                Err(e) => {
                    self.note("A script that could not be read", Outcome::Refused, Some(&e.message));
                    send(no(400, "invalid", &e.message, json!({})));
                }
                Ok(sc) => {
                    let what = format!("Ran the script \"{}\" ({} lines)", sc.name, sc.code.split('\n').count());
                    if let Some(v) = busy_answer(self, &what) {
                        return send(v);
                    }
                    self.last_driven = Some(Instant::now());
                    match scripts.run_remote(&sc.code, &sc.name) {
                        Ok(()) => self.script = Some(ScriptWait { reply: p.reply.clone(), what }),
                        Err(m) => {
                            self.note(&what, Outcome::Failed, Some(&m));
                            send(no(422, "failed", &m, json!({})));
                        }
                    }
                }
            },
        }
    }

    fn step_run(&mut self, ctx: &egui::Context, shell: &mut Shell, store: &Rc<RefCell<Store>>) {
        let Some(mut run) = self.run.take() else { return };
        if run.settle > 0 {
            run.settle -= 1;
            self.run = Some(run);
            return;
        }
        if run.next < run.steps.len() {
            let step = run.steps[run.next].clone();
            run.next += 1;
            let res = match &step {
                Step::Command(id) => {
                    let r = shell.press(ctx, id);
                    run.settle = 1;
                    r
                }
                Step::Set(m) => apply_set(&mut store.borrow_mut(), m),
            };
            match res {
                Ok(()) => self.run = Some(run),
                Err(message) => {
                    let undone = run.mark.take().map_or(0, |m| store.borrow_mut().abort_group(m));
                    let message = format!("{message}{}", if undone > 0 { " Everything this run had changed was taken back." } else { "" });
                    self.note(&run.what, Outcome::Failed, Some(&message));
                    let _ = run.reply.send(Some(no(422, "failed", &message, json!({"undone": undone}))));
                }
            }
            return;
        }
        let label = if !run.label.is_empty() {
            run.label.clone()
        } else if let [Step::Command(id)] = run.steps.as_slice() {
            shell.registry.get_command(id).map_or_else(|| "run".to_string(), |c| c.label.clone())
        } else {
            "run".to_string()
        };
        let changes = run.mark.take().map_or(0, |m| store.borrow_mut().end_group(&m, &format!("Remote: {label}")));
        self.note(&run.what, Outcome::Done, None);
        let _ = run.reply.send(Some(ok(json!({"steps": run.steps.len(), "changes": changes}))));
    }
}

/// Chooses the frame, layer, shapes and colours the commands act on (`appSet`).
fn apply_set(st: &mut Store, m: &serde_json::Map<String, Value>) -> Result<(), String> {
    if let Some(id) = m.get("layerId").and_then(Value::as_str) {
        if find_layer(st.doc(), Some(id)).is_none() {
            return Err(format!("There's no layer \"{}\".", id.chars().take(40).collect::<String>()));
        }
        st.set_ui(UiPatch { active_layer_id: Some(Some(id.to_string())), ..Default::default() });
    }
    if let Some(n) = m.get("frame").and_then(Value::as_f64) {
        let len = fl_doc::jv::f(st.doc(), "length");
        st.set_ui(UiPatch { frame: Some(n.max(0.0).min(len - 1.0)), ..Default::default() });
    }
    if let Some(a) = m.get("selection").and_then(Value::as_array) {
        st.set_ui(UiPatch { selection: Some(a.iter().filter_map(|x| s_of(x)).collect()), ..Default::default() });
    }
    if let Some(c) = m.get("color").and_then(Value::as_str) {
        st.set_ui_with(|ui| ui.color = c.to_string());
    }
    if let Some(v) = m.get("fillColor") {
        st.set_ui_with(|ui| ui.fill_color = v.as_str().map(String::from));
    }
    Ok(())
}

fn s_of(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}
