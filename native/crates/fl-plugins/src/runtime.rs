//! The host's side of one running plugin (`src/plugins/runtime.ts`). It answers the plugin's messages, and checks every one of them: the plugin
//! can send anything at all down its port, so nothing it says is trusted. It knows nothing about the windows or the store; the manager hands it
//! a worker (the engine) and hooks (the store, registries and toasts).
//!
//! The engine runs on its own thread, so this side never waits for it: `pump` is called every frame, reads what the plugin sent, answers it, and
//! hands back what has finished (a command, an export, a tool's answer).

use std::collections::HashMap;
use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::app_rules::{clean_app_set, is_runnable, AppSet};
use crate::diagnostics::{Diagnostics, PluginDiag};
use crate::drawlist::{plain_props, sanitize_draw_list};
use crate::engine::{Boot, Worker};
use crate::events::{summarize, EventGate, EVENT_NAMES, MAX_UNANSWERED};
use crate::js::{blank_controls, clean_text, is_id, slice, trim};
use crate::manifest::{Permission, PluginManifest};
use crate::options::{clean_values, sanitize_options};
use crate::ui_schema::sanitize_ui;
use crate::watchdog::{Act, Look, Trip, Watchdog, WATCHDOG};
use crate::wire::{bytes_of, is_bytes_of, Msg};

#[derive(Clone, Debug, PartialEq)]
pub struct CommandDef {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExporterDef {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    /// The file extension of what it makes, without the dot.
    pub extension: String,
    /// Makes several files (saved into a folder).
    pub multiple: bool,
    /// Wants frames with a see-through background.
    pub transparent: bool,
    /// Version 2: what it asks in the Export dialog.
    pub options: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolKey {
    pub id: String,
    pub label: String,
}

pub const MAX_TOOL_KEYS: usize = 8;

/// A tool a plugin adds to the toolbox (version 2, needs the `tools` power).
#[derive(Clone, Debug, PartialEq)]
pub struct ToolDef {
    pub id: String,
    pub label: String,
    pub icon: String,
    /// The layer kinds it works on.
    pub layers: Vec<String>,
    pub snap: bool,
    pub keys: Vec<ToolKey>,
}

/// A kind of shape a plugin draws (version 2, needs the `shapes` power).
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeDef {
    pub kind: String,
    pub label: String,
    /// Version 2: the settings Properties shows for a shape of this kind.
    pub options: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelDef {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct ShapePlacement {
    pub plugin_id: String,
    pub kind: String,
    /// What the plugin keeps to draw it again (plain data).
    pub props: Map<String, Value>,
    pub drawn: Vec<Value>,
    pub at: (Option<f64>, Option<f64>),
    /// Redraw this one instead of adding a new one.
    pub inst: Option<String>,
    pub drawing_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PickedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct UiSnapshot {
    pub frame: f64,
    pub active_layer_id: Option<String>,
    pub selection: Vec<String>,
    pub drawing_id: Option<String>,
}

/// One frame an exporter is given.
pub struct ExportFrame {
    pub width: u32,
    pub height: u32,
    /// RGBA, 4 bytes a pixel, row by row.
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What the app does for a plugin. Each is only called when the person allowed that power.
pub trait Hooks {
    /// The open drawing for `document.get()`: the document, with the bytes of pixel drawings on the side.
    fn get_doc(&mut self) -> Msg;
    fn get_state(&mut self) -> UiSnapshot;
    /// Applies a batch of changes as one undo step. Fails with a message fit to send back.
    fn edit(&mut self, label: &str, ops: &Value) -> Result<(), String>;
    fn notify(&mut self, message: &str, kind: &str);
    fn add_command(&mut self, def: &CommandDef);
    fn add_exporter(&mut self, def: &ExporterDef);
    fn add_panel(&mut self, def: &PanelDef, ui: &Value);
    fn update_panel(&mut self, id: &str, ui: &Value);
    /// The plugin hit a problem (an error in its code). `line` is the line of its code it happened on, when that is known.
    fn problem(&mut self, message: &str, loading: bool, line: Option<u32>);
    fn loaded(&mut self) {}
    fn add_tool(&mut self, _def: &ToolDef) {}
    fn add_shape_kind(&mut self, _def: &ShapeDef) {}
    /// Sets what the plugin's guide on the canvas (`target` "canvas") or one of its tools (`tool:<id>`) shows. An empty list takes it away.
    fn set_overlay(&mut self, _target: &str, _list: Vec<Value>) {}
    /// Adds or redraws one of its shapes as one undo step. Gives the shape's instance id.
    fn place_shape(&mut self, _p: &ShapePlacement) -> Result<String, String> {
        Err("Shapes are not available here.".into())
    }
    /// Asks the person to pick a file (nothing else is ever readable). None means they cancelled.
    fn pick_file(&mut self, _extensions: &[String], _title: &str) -> Option<PickedFile> {
        None
    }
    /// The set of events the plugin listens to changed.
    fn subscriptions_changed(&mut self) {}
    /// The plugin got stuck or used too much memory. Turning it off is the host's job.
    fn watchdog(&mut self, _trip: Trip) {}
    /// Whether "Measure my plugins" (Preferences > Diagnostics) is on.
    fn diagnostics(&mut self) -> bool {
        false
    }
    // Version 2, with the `app` power: Frameling's own commands.
    fn app_commands(&mut self) -> Vec<Value> {
        Vec::new()
    }
    /// Presses one. Fails, in plain words, when it can't be pressed.
    fn app_run(&mut self, _id: &str) -> Result<(), String> {
        Err("Commands are not available here.".into())
    }
    /// Chooses what commands act on. Already checked for shape; the host checks that the layer and shapes exist.
    fn app_set(&mut self, _what: &AppSet) -> Result<(), String> {
        Ok(())
    }
    /// The plugin printed a line (console.log and friends). Only a script's panel listens.
    fn printed(&mut self, _level: &str, _text: &str) {}
}

/// Options for how one runtime is held to account.
#[derive(Clone, Copy, Debug, Default)]
pub struct RuntimeOptions {
    /// A script from the Scripts panel: it is stopped sooner when stuck, and running does not buy the long limit a plugin's command gets.
    pub script: bool,
}

pub struct Limits {
    pub logs_per_second: u32,
    pub log_chars: usize,
    pub commands: usize,
    pub exporters: usize,
    pub panels: usize,
    pub files: usize,
    pub bytes: usize,
    pub tools: usize,
    pub shape_kinds: usize,
    pub overlays_per_second: u32,
    pub shapes_per_second: u32,
    pub pick_bytes: usize,
    pub notifies_per_ten_seconds: u32,
    pub pick_cooldown_ms: f64,
    pub pick_cooldown_max_ms: f64,
    pub messages_per_second: u32,
    pub message_bytes_per_second: usize,
    pub progress_step: f64,
}

pub const LIMITS: Limits = Limits {
    logs_per_second: 100,
    log_chars: 500,
    commands: 50,
    exporters: 10,
    panels: 5,
    files: 1000,
    bytes: 1024 * 1024 * 1024,
    tools: 5,
    shape_kinds: 10,
    overlays_per_second: 30,
    shapes_per_second: 20,
    pick_bytes: 50 * 1024 * 1024,
    notifies_per_ten_seconds: 10,
    pick_cooldown_ms: 10_000.0,
    pick_cooldown_max_ms: 60_000.0,
    messages_per_second: 600,
    message_bytes_per_second: 24 * 1024 * 1024,
    progress_step: 0.005,
};

/// How long the host waits for a plugin to answer, so one that hangs cannot hold things up.
pub const TIMEOUT_TOOL_EVENT: f64 = 2000.0;
pub const TIMEOUT_SHAPE_DRAW: f64 = 5000.0;
pub const TOO_SLOW_IN_A_ROW: u32 = 3;

/// `needs` of `NEEDS`: the power a call asks for (None: none), or not a call at all.
fn needs(method: &str) -> Option<Option<Permission>> {
    Some(match method {
        "document.get" | "ui.state" | "document.selected" => Some(Permission::DocumentRead),
        "document.edit" => Some(Permission::DocumentEdit),
        "ui.notify" | "permissions" => None,
        "files.pick" => Some(Permission::FilesRead),
        "shapes.place" | "shapes.update" => Some(Permission::Shapes),
        "app.commands" | "app.run" | "app.set" => Some(Permission::App),
        _ => return None,
    })
}

/// What a message from a plugin costs to handle, roughly and cheaply: strings, numbers and binary data, looking at only so many parts.
pub fn approx_bytes(v: &Value, budget: &mut i32) -> usize {
    match v {
        Value::String(s) => s.len() * 2,
        Value::Object(o) if o.contains_key("$u8") => crate::wire::byte_len(v),
        Value::Array(a) => {
            *budget -= 1;
            if *budget < 0 {
                return 0;
            }
            // A long list of numbers (pixels, points) is counted by its length rather than walked.
            if a.len() > 16 && a[0].is_number() {
                return a.len() * 8;
            }
            let mut n = 16;
            for x in a {
                n += approx_bytes(x, budget);
                if *budget < 0 {
                    break;
                }
            }
            n
        }
        Value::Object(o) => {
            *budget -= 1;
            if *budget < 0 {
                return 0;
            }
            let mut n = 16;
            for (k, x) in o {
                n += k.len() * 2 + approx_bytes(x, budget);
                if *budget < 0 {
                    break;
                }
            }
            n
        }
        _ => 8,
    }
}

/// A file name that stays a plain name: no folders, nothing Windows refuses.
pub fn safe_name(v: Option<&Value>, fallback: &str) -> String {
    let s = clean_text(v, 120);
    let s: String = s.chars().map(|c| c).collect();
    let mut out = String::new();
    let mut in_run = false;
    for c in s.chars() {
        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            if !in_run {
                out.push('_');
            }
            in_run = true;
        } else {
            in_run = false;
            out.push(c);
        }
    }
    let out = out.trim_start_matches('.').to_string();
    if out.is_empty() { fallback.to_string() } else { out }
}

/// `name.replace(/(\.[^.]*)?$/, ext => '_' + ext)`: puts an underscore before the last extension (or at the end).
fn underscore_before_ext(name: &str) -> String {
    match name.rfind('.') {
        Some(i) => format!("{}_{}", &name[..i], &name[i..]),
        None => format!("{name}_"),
    }
}

/// Whatever an exporter handed back, as files. Text becomes UTF-8 and pictures become PNGs. Fails in plain words.
pub fn normalize_files(raw: &Value, fallback_name: &str) -> Result<Vec<OutFile>, String> {
    let Value::Array(list) = raw else { return Err("The exporter should hand back a list of files.".into()) };
    if list.len() > LIMITS.files {
        return Err("The exporter made too many files.".into());
    }
    let mut out: Vec<OutFile> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total = 0usize;
    for (i, f) in list.iter().enumerate() {
        let Some(fo) = f.as_object() else { return Err("Each file should be { name, bytes } (or text, or image).".into()) };
        let mut name = safe_name(fo.get("name"), &if i > 0 { format!("{fallback_name}-{}", i + 1) } else { fallback_name.to_string() });
        while seen.contains(&name.to_lowercase()) {
            name = underscore_before_ext(&name);
        }
        seen.insert(name.to_lowercase());
        let bytes: Vec<u8> = if let Some(b) = fo.get("bytes").filter(|b| is_bytes_of(b, &["Uint8Array", "Uint8ClampedArray", "ArrayBuffer"])) {
            bytes_of(b).unwrap_or_default()
        } else if let Some(Value::String(t)) = fo.get("text") {
            t.as_bytes().to_vec()
        } else if let Some(im) = fo.get("image").and_then(Value::as_object) {
            let (w, h) = (im.get("width").and_then(Value::as_f64), im.get("height").and_then(Value::as_f64));
            let data = im.get("data").filter(|d| !d.is_null()).or_else(|| im.get("pixels"));
            let whole = |x: Option<f64>| x.filter(|n| n.fract() == 0.0 && (1.0..=16384.0).contains(n));
            let bad = || format!("The picture for \"{name}\" isn't the right size (it needs width x height x 4 bytes).");
            let (Some(w), Some(h)) = (whole(w), whole(h)) else { return Err(bad()) };
            let Some(d) = data.filter(|d| is_bytes_of(d, &["Uint8Array", "Uint8ClampedArray"])).and_then(bytes_of) else { return Err(bad()) };
            if d.len() != (w * h * 4.0) as usize {
                return Err(bad());
            }
            encode_png(w as u32, h as u32, &d)
        } else {
            return Err(format!("\"{name}\" has nothing in it. Give it bytes, text or an image."));
        };
        total += bytes.len();
        if total > LIMITS.bytes {
            return Err("The exported files are too big.".into());
        }
        out.push(OutFile { name, bytes });
    }
    if out.is_empty() {
        return Err("The exporter made no files.".into());
    }
    Ok(out)
}

/// A picture as a PNG.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut w) = enc.write_header() {
            let _ = w.write_image_data(rgba);
        }
    }
    out
}

/// What came of something the host asked the plugin to do.
#[derive(Debug)]
pub enum Outcome {
    /// A command ran. On failure, the plain message and the line of the plugin's code.
    Command(Result<(), CommandError>),
    Export(Result<Vec<OutFile>, String>),
    /// A tool answered: a short message to show the person, if there is one.
    Tool { tool_id: String, hint: Option<String> },
    /// One of its shapes was drawn again (Properties asked): the instance id, or why not.
    Redraw(Result<String, String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandError {
    pub message: String,
    pub line: Option<u32>,
}

pub type ReqId = u64;

enum Waiter {
    Command { report: bool },
    Export { fallback: String },
    Tool { tool_id: String },
    Panel,
    Draw { call: Option<u64>, kind: String, props: Map<String, Value>, at: (Option<f64>, Option<f64>), inst: Option<String>, drawing_id: Option<String> },
}

struct Pending {
    waiter: Waiter,
    deadline: Option<f64>,
}

/// A window of time a rate limit counts in.
#[derive(Default, Clone, Copy)]
struct Window {
    start: f64,
    count: u32,
}

fn bump(w: &mut Window, now: f64, span: f64) -> u32 {
    if now - w.start >= span {
        *w = Window { start: now, count: 0 };
    }
    w.count += 1;
    w.count
}

fn lineno(v: Option<&Value>) -> Option<u32> {
    v.and_then(Value::as_f64).filter(|n| n.fract() == 0.0 && *n > 0.0 && *n < 1_000_000.0).map(|n| n as u32)
}

type EventBody = Box<dyn FnOnce() -> Value>;

pub struct PluginRuntime {
    pub manifest: PluginManifest,
    pub granted: Vec<Permission>,
    pub commands: Vec<CommandDef>,
    pub exporters: Vec<ExporterDef>,
    pub panels: Vec<PanelDef>,
    pub tools: Vec<ToolDef>,
    pub shape_kinds: Vec<ShapeDef>,
    /// The events it listens to (each one it also listed in its manifest).
    pub subscribed: Vec<String>,
    opts: RuntimeOptions,
    worker: Option<Worker>,
    hooks: Box<dyn Hooks>,
    gate: EventGate<EventBody>,
    unanswered: u32,
    slow_in_a_row: u32,
    overlay_window: Window,
    shape_window: Window,
    notify_window: Window,
    log_window: Window,
    picking: bool,
    pick_cancels: u32,
    pick_blocked_until: f64,
    waiting: HashMap<ReqId, Pending>,
    next_id: ReqId,
    stopped: bool,
    problems: u32,
    watch: Option<Watchdog>,
    last_watch: f64,
    measured: Diagnostics,
    /// Commands and exports being waited for: honest work that may keep the plugin busy for a while.
    heavy: u32,
    last_done: f64,
    job_total: f64,
    credited_done: f64,
    inbound: (f64, u32, usize),
    flooded: bool,
    progress: Option<(f64, f64)>,
    inflight: u32,
    clock: Box<dyn Fn() -> f64>,
    /// What finished since the last `pump`.
    done: Vec<(ReqId, Outcome)>,
}

fn system_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

impl PluginRuntime {
    /// Starts the plugin's engine and begins watching it (`watch` false: nobody watches, as when no one is there to turn it off).
    pub fn start(manifest: PluginManifest, granted: Vec<Permission>, code: &str, hooks: Box<dyn Hooks>, opts: RuntimeOptions, watch: bool, wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> PluginRuntime {
        let boot = Boot { code: code.to_string(), id: manifest.id.clone(), name: manifest.name.clone(), version: manifest.version.clone(), network: granted.contains(&Permission::Network) && manifest.permissions.contains(&Permission::Network), sites: if granted.contains(&Permission::Network) && manifest.permissions.contains(&Permission::Network) { manifest.network.clone() } else { Vec::new() } };
        let worker = Worker::start(boot, wake);
        Self::with_worker(manifest, granted, worker, hooks, opts, watch)
    }

    pub fn with_worker(manifest: PluginManifest, granted: Vec<Permission>, worker: Worker, hooks: Box<dyn Hooks>, opts: RuntimeOptions, watch: bool) -> PluginRuntime {
        let now = system_ms();
        let mut wd = None;
        if watch {
            let mut w = Watchdog::new(WATCHDOG);
            w.start(now);
            wd = Some(w);
        }
        PluginRuntime {
            manifest,
            granted,
            commands: Vec::new(),
            exporters: Vec::new(),
            panels: Vec::new(),
            tools: Vec::new(),
            shape_kinds: Vec::new(),
            subscribed: Vec::new(),
            opts,
            worker: Some(worker),
            hooks,
            gate: EventGate::new(),
            unanswered: 0,
            slow_in_a_row: 0,
            overlay_window: Window::default(),
            shape_window: Window::default(),
            notify_window: Window::default(),
            log_window: Window::default(),
            picking: false,
            pick_cancels: 0,
            pick_blocked_until: 0.0,
            waiting: HashMap::new(),
            next_id: 1,
            stopped: false,
            problems: 0,
            watch: wd,
            last_watch: now,
            measured: Diagnostics::default(),
            heavy: 0,
            last_done: -1.0,
            job_total: 0.0,
            credited_done: -1.0,
            inbound: (0.0, 0, 0),
            flooded: false,
            progress: None,
            inflight: 0,
            clock: Box::new(system_ms),
            done: Vec::new(),
        }
    }

    /// Swaps the clock (tests that must not wait).
    pub fn set_clock(&mut self, c: Box<dyn Fn() -> f64>) {
        self.clock = c;
    }

    /// Replaces the limits' clock-driven watchdog (tests shorten them).
    pub fn set_watchdog_limits(&mut self, l: crate::watchdog::Limits) {
        if let Some(w) = &mut self.watch {
            w.limits = l;
        }
    }

    pub fn running(&self) -> bool {
        !self.stopped
    }

    /// Calls from the plugin that Frameling is still working on (a script waits for these before it counts as finished).
    pub fn calling(&self) -> u32 {
        self.inflight
    }

    pub fn hooks_mut(&mut self) -> &mut dyn Hooks {
        &mut *self.hooks
    }

    /// What the heartbeat has seen of this plugin over the last minute.
    pub fn diag(&mut self) -> PluginDiag {
        let mem = self.worker.as_ref().map(|w| w.memory());
        let now = (self.clock)();
        self.measured.snapshot(now, mem)
    }

    /// The plugin's memory in bytes, when it is running.
    pub fn memory(&self) -> Option<u64> {
        self.worker.as_ref().map(|w| w.memory())
    }

    fn now(&self) -> f64 {
        (self.clock)()
    }

    fn can(&self, p: Permission) -> bool {
        self.granted.contains(&p) && self.manifest.permissions.contains(&p)
    }

    /// Whether it may use a power. A plugin that never asked for it gets a problem (it is a mistake in the plugin); one the person said no to
    /// just has that part left out, quietly.
    fn allow(&mut self, p: Permission, what: &str) -> bool {
        if self.can(p) {
            return true;
        }
        if !self.manifest.permissions.contains(&p) {
            self.problem(&format!("It tried to {what}, but it did not ask for that permission."), false, None);
        }
        false
    }

    fn send(&mut self, v: Value) {
        self.send_msg(Msg::new(v));
    }

    fn send_msg(&mut self, m: Msg) {
        if self.stopped {
            return;
        }
        if let Some(w) = &self.worker {
            w.post(m);
        }
    }

    fn problem(&mut self, message: &str, loading: bool, line: Option<u32>) {
        // A broken plugin could shout in a loop: say it a few times at most.
        self.problems += 1;
        if self.problems > 3 && !loading {
            return;
        }
        let t = clean_text(Some(&Value::String(message.to_string())), 300);
        let t = if t.is_empty() { "Something went wrong.".to_string() } else { t };
        self.hooks.problem(&t, loading, line);
    }

    // ------------------------------------------------------------ the loop

    /// Reads what the plugin sent, answers it, looks at the watchdog, and gives back what has finished.
    pub fn pump(&mut self) -> Vec<(ReqId, Outcome)> {
        if self.stopped {
            return std::mem::take(&mut self.done);
        }
        let mut guard = 0;
        while let Some(m) = self.worker.as_ref().and_then(Worker::try_recv) {
            self.receive(m);
            guard += 1;
            if self.stopped || guard > 5000 {
                break;
            }
        }
        if !self.stopped {
            self.housekeeping();
        }
        std::mem::take(&mut self.done)
    }

    fn housekeeping(&mut self) {
        let now = self.now();
        // Held events whose gap is over.
        for (name, body) in self.gate.tick(now) {
            self.send_event(&name, body);
        }
        // Requests that took too long.
        let late: Vec<ReqId> = self.waiting.iter().filter(|(_, p)| p.deadline.is_some_and(|d| now >= d)).map(|(id, _)| *id).collect();
        for id in late {
            self.finish_request(id, Err("The plugin took too long to answer.".to_string()), None);
        }
        // The heartbeat.
        let every = self.watch.as_ref().map(|w| w.every());
        if let Some(every) = every {
            if now - self.last_watch >= every || self.last_watch > now {
                self.last_watch = now;
                let look = Look { busy: self.heavy > 0 && !self.opts.script, limit: if self.opts.script { Some(WATCHDOG.script_stuck_ms) } else { None }, memory: self.worker.as_ref().map(|w| w.memory()) };
                let acts = self.watch.as_mut().map(|w| w.tick(now, look)).unwrap_or_default();
                for a in acts {
                    match a {
                        Act::Ping(n) => self.send(json!({ "t": "ping", "n": n })),
                        Act::Trip(t) => self.hooks.watchdog(t),
                    }
                }
            }
        }
    }

    /// How soon `pump` should be called again (for a window that otherwise sleeps): the heartbeat, a held event, a deadline.
    pub fn next_wake_ms(&self) -> Option<f64> {
        if self.stopped {
            return None;
        }
        let now = self.now();
        let mut at: Option<f64> = None;
        let mut take = |t: f64| at = Some(at.map_or(t, |a: f64| a.min(t)));
        if let Some(w) = &self.watch {
            take(self.last_watch + w.every());
        }
        if let Some(d) = self.gate.next_due() {
            take(d);
        }
        for p in self.waiting.values() {
            if let Some(d) = p.deadline {
                take(d);
            }
        }
        at.map(|t| (t - now).max(0.0))
    }

    fn receive(&mut self, mut m: Value) {
        if self.stopped {
            return;
        }
        let Some(kind) = m.get("t").and_then(Value::as_str).map(str::to_string) else { return };
        if matches!(kind.as_str(), "register" | "panel" | "call" | "subscribe" | "unsubscribe" | "overlay" | "progress" | "log") && !self.admit(&m) {
            return;
        }
        if self.hooks.diagnostics() && matches!(kind.as_str(), "call" | "panel" | "overlay") {
            let items = if kind == "overlay" { m.get("list").and_then(Value::as_array).map_or(0, Vec::len) as u64 } else { 0 };
            let now = self.now();
            self.measured.op(now, items);
        }
        match kind.as_str() {
            "register" => self.register(&m),
            "panel" => {
                if let Some(id) = m.get("id").and_then(Value::as_str).filter(|s| is_id(s)) {
                    if self.panels.iter().any(|p| p.id == id) {
                        let ui = sanitize_ui(m.get("ui").unwrap_or(&Value::Null));
                        self.hooks.update_panel(id, &ui);
                    }
                }
            }
            "call" => self.answer(&mut m),
            "reply" => {
                let id = m.get("id").and_then(Value::as_u64);
                let Some(id) = id else { return };
                if !self.waiting.contains_key(&id) {
                    return;
                }
                if m.get("ok") == Some(&Value::Bool(true)) || crate::js::js_truthy(m.get("ok")) {
                    let v = m.get_mut("value").map(Value::take).unwrap_or(Value::Null);
                    self.finish_request(id, Ok(v), None);
                } else {
                    let e = clean_text(m.get("error"), 300);
                    let e = if e.is_empty() { "The plugin hit a problem.".to_string() } else { e };
                    self.finish_request(id, Err(e), lineno(m.get("line")));
                }
            }
            "error" => {
                let msg = m.get("message").map(crate::js::string_of).unwrap_or_default();
                self.problem(&msg, crate::js::js_truthy(m.get("loading")), lineno(m.get("line")));
            }
            "log" => self.log(&m),
            "loaded" => self.hooks.loaded(),
            "subscribe" => {
                if let Some(e) = m.get("event").and_then(Value::as_str) {
                    self.subscribe(e);
                }
            }
            "unsubscribe" => {
                if let Some(e) = m.get("event").and_then(Value::as_str) {
                    if let Some(i) = self.subscribed.iter().position(|x| x == e) {
                        self.subscribed.remove(i);
                        self.hooks.subscriptions_changed();
                    }
                }
            }
            "pong" => {
                let now = self.now();
                if let (Some(n), Some(w)) = (m.get("n").and_then(Value::as_u64), self.watch.as_mut()) {
                    if let Some(ms) = w.pong(n, now) {
                        if self.hooks.diagnostics() {
                            self.measured.latency(now, ms);
                        }
                    }
                }
            }
            "evAck" => self.unanswered = self.unanswered.saturating_sub(1),
            "overlay" => self.canvas_overlay(m.get("list").unwrap_or(&Value::Null)),
            "progress" => self.report_progress(m.get("done"), m.get("total")),
            _ => {}
        }
    }

    fn log(&mut self, m: &Value) {
        let now = self.now();
        if bump(&mut self.log_window, now, 1000.0) > LIMITS.logs_per_second {
            return;
        }
        let level = match m.get("level").and_then(Value::as_str) {
            Some(l @ ("info" | "warn" | "error")) => l.to_string(),
            _ => "log".to_string(),
        };
        let text = clean_text(m.get("text"), LIMITS.log_chars);
        self.hooks.printed(&level, &text);
    }

    /// Keeps what a plugin can ask of the host in one second bounded, in how many messages and how big they are. Over it, the message is
    /// dropped (a call is answered with a refusal).
    fn admit(&mut self, m: &Value) -> bool {
        let now = self.now();
        if now - self.inbound.0 >= 1000.0 {
            self.inbound = (now, 0, 0);
        }
        self.inbound.1 += 1;
        if self.inbound.1 <= LIMITS.messages_per_second {
            let mut budget = 2000;
            self.inbound.2 += approx_bytes(m, &mut budget);
        }
        if self.inbound.1 <= LIMITS.messages_per_second && self.inbound.2 <= LIMITS.message_bytes_per_second {
            return true;
        }
        if !self.flooded {
            self.flooded = true;
            self.problem("It is sending messages faster than Frameling can deal with, so some were skipped.", false, None);
        }
        if m.get("t") == Some(&Value::String("call".into())) {
            if let Some(id) = m.get("id").and_then(Value::as_u64) {
                self.send(json!({ "t": "reply", "id": id, "ok": false, "error": "Too many requests at once. Slow down." }));
            }
        }
        false
    }

    fn subscribe(&mut self, event: &str) {
        if !self.manifest.events.iter().any(|e| e == event) {
            let e = slice(event, 40);
            return self.problem(&format!("It tried to listen for \"{e}\", but its manifest does not list that event."), false, None);
        }
        if self.subscribed.iter().any(|e| e == event) {
            return;
        }
        self.subscribed.push(event.to_string());
        self.hooks.subscriptions_changed();
    }

    /// Progress from a long command or export: it only counts while one is running, and only when it moves forward.
    fn report_progress(&mut self, done: Option<&Value>, total: Option<&Value>) {
        let (Some(done), Some(total)) = (done.and_then(Value::as_f64), total.and_then(Value::as_f64)) else { return };
        if self.heavy == 0 || !done.is_finite() || !total.is_finite() || total <= 0.0 || done < 0.0 {
            return;
        }
        if self.job_total == 0.0 {
            self.job_total = total;
        }
        let d = done.min(self.job_total);
        if d <= self.last_done {
            return;
        }
        self.last_done = d;
        // Only a real step forward (half a percent of the job) buys more time: a plugin cannot keep itself alive with tiny increases.
        if d - self.credited_done >= self.job_total * LIMITS.progress_step {
            self.credited_done = d;
            let now = self.now();
            if let Some(w) = &mut self.watch {
                w.progress(now);
            }
        }
        self.progress = Some((d, self.job_total));
    }

    /// How far the job running now has got (done, total), if the plugin said.
    pub fn job_progress(&self) -> Option<(f64, f64)> {
        self.progress
    }

    fn canvas_overlay(&mut self, list: &Value) {
        if !self.allow(Permission::Canvas, "draw on the canvas") {
            return;
        }
        // A plugin that sends a new picture every moment gets the first few; the rest are dropped.
        let now = self.now();
        if bump(&mut self.overlay_window, now, 1000.0) > LIMITS.overlays_per_second {
            return;
        }
        self.hooks.set_overlay("canvas", sanitize_draw_list(list));
    }

    // ------------------------------------------------------------ events

    /// Tells the plugin about something, if it listens for it. Summaries only; ids of the selection only with `document.read`.
    pub fn emit(&mut self, name: &str, payload: impl FnOnce() -> Value + 'static) {
        if self.stopped || !self.subscribed.iter().any(|e| e == name) {
            return;
        }
        let strip = name == "selection.changed" && !self.can(Permission::DocumentRead);
        // Built only when it is about to be sent, so a burst of changes costs one summary.
        let body: EventBody = Box::new(move || {
            let b = payload();
            if strip { json!({ "count": b.get("count").cloned().unwrap_or(Value::Null) }) } else { b }
        });
        let now = self.now();
        if let Some((n, b)) = self.gate.offer(name, body, now) {
            self.send_event(&n, b);
        }
    }

    /// Tells the plugin about a change of the document, as its summary.
    pub fn emit_document_changed(&mut self, doc: &Value, frame: f64, label: Option<&str>) {
        if !self.subscribed.iter().any(|e| e == "document.changed") {
            return;
        }
        let s = summarize(doc, frame, label);
        self.emit("document.changed", move || s);
    }

    fn send_event(&mut self, name: &str, body: EventBody) {
        if self.unanswered >= MAX_UNANSWERED {
            if self.unanswered == MAX_UNANSWERED {
                self.unanswered += 1;
                self.problem("It is not keeping up with what is happening, so Frameling stopped telling it.", false, None);
            }
            return;
        }
        self.unanswered += 1;
        let payload = body();
        self.send(json!({ "t": "event", "name": name, "payload": payload }));
    }

    // ------------------------------------------------------------ what it registers

    fn register(&mut self, m: &Value) {
        let empty = Value::Object(Map::new());
        let d = m.get("def").filter(|d| d.is_object()).unwrap_or(&empty);
        let Some(id) = d.get("id").and_then(Value::as_str).filter(|s| is_id(s)).map(str::to_string) else { return };
        match m.get("kind").and_then(Value::as_str).unwrap_or("") {
            "command" => {
                if self.commands.len() >= LIMITS.commands && !self.commands.iter().any(|c| c.id == id) {
                    return;
                }
                let keys: Vec<String> = match d.get("keys") {
                    Some(Value::Array(ks)) => ks.iter().filter_map(Value::as_str).filter(|k| crate::js::len16(k) < 30).take(2).map(str::to_string).collect(),
                    _ => Vec::new(),
                };
                let label = clean_text(d.get("label"), 60);
                let desc = crate::js::js_truthy(d.get("description")).then(|| clean_text(d.get("description"), 200));
                let def = CommandDef { id: id.clone(), label: if label.is_empty() { id.clone() } else { label }, description: desc, keys };
                match self.commands.iter_mut().find(|c| c.id == id) {
                    Some(c) => *c = def.clone(),
                    None => self.commands.push(def.clone()),
                }
                self.hooks.add_command(&def);
            }
            "exporter" => {
                if !self.allow(Permission::Export, "add an export") {
                    return;
                }
                if self.exporters.len() >= LIMITS.exporters && !self.exporters.iter().any(|c| c.id == id) {
                    return;
                }
                let ext = match d.get("extension") {
                    Some(Value::String(e)) if (1..=10).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()) => e.to_lowercase(),
                    _ => "bin".to_string(),
                };
                // The manifest's description of the options wins; a plugin may also give them as it registers (version 2).
                let options = match self.manifest.exporter_options_of(&id) {
                    Some(o) => o.clone(),
                    None => if self.manifest.api_version >= 2 { sanitize_options(d.get("options")) } else { Vec::new() },
                };
                let label = clean_text(d.get("label"), 60);
                let def = ExporterDef {
                    id: id.clone(),
                    label: if label.is_empty() { id.clone() } else { label },
                    description: crate::js::js_truthy(d.get("description")).then(|| clean_text(d.get("description"), 200)),
                    extension: ext,
                    multiple: crate::js::js_truthy(d.get("multiple")),
                    transparent: d.get("transparent") != Some(&Value::Bool(false)),
                    options,
                };
                match self.exporters.iter_mut().find(|c| c.id == id) {
                    Some(c) => *c = def.clone(),
                    None => self.exporters.push(def.clone()),
                }
                self.hooks.add_exporter(&def);
            }
            "panel" => {
                if !self.allow(Permission::Panels, "add a panel") {
                    return;
                }
                if self.panels.len() >= LIMITS.panels && !self.panels.iter().any(|c| c.id == id) {
                    return;
                }
                let title = clean_text(d.get("title"), 40);
                let def = PanelDef { id: id.clone(), title: if title.is_empty() { self.manifest.name.clone() } else { title } };
                match self.panels.iter_mut().find(|c| c.id == id) {
                    Some(c) => *c = def.clone(),
                    None => self.panels.push(def.clone()),
                }
                let ui = sanitize_ui(m.get("ui").unwrap_or(&Value::Null));
                self.hooks.add_panel(&def, &ui);
            }
            "tool" => {
                if !self.allow(Permission::Tools, "add a tool") {
                    return;
                }
                if self.tools.len() >= LIMITS.tools && !self.tools.iter().any(|c| c.id == id) {
                    return;
                }
                let default_layers = vec![Value::String("vector".into())];
                let src = match d.get("layers") {
                    Some(Value::Array(a)) => a.clone(),
                    _ => default_layers,
                };
                let mut layers: Vec<String> = src.iter().filter_map(Value::as_str).filter(|l| *l == "vector" || *l == "pixel").map(str::to_string).collect();
                let mut keys: Vec<ToolKey> = Vec::new();
                if let Some(Value::Array(ks)) = d.get("keys") {
                    for k in ks {
                        let kid = k.get("id").and_then(Value::as_str).filter(|s| is_id(s)).map(str::to_string);
                        if let Some(kid) = kid {
                            if !keys.iter().any(|x| x.id == kid) && keys.len() < MAX_TOOL_KEYS {
                                let l = clean_text(k.get("label"), 40);
                                keys.push(ToolKey { id: kid.clone(), label: if l.is_empty() { kid } else { l } });
                            }
                        }
                    }
                }
                if layers.is_empty() {
                    layers.push("vector".into());
                }
                let label = clean_text(d.get("label"), 40);
                let def = ToolDef {
                    id: id.clone(),
                    label: if label.is_empty() { id.clone() } else { label },
                    icon: match d.get("icon") { Some(Value::String(s)) => slice(s, 40), _ => "plugin".into() },
                    layers,
                    snap: d.get("snap") == Some(&Value::Bool(true)),
                    keys,
                };
                match self.tools.iter_mut().find(|c| c.id == id) {
                    Some(c) => *c = def.clone(),
                    None => self.tools.push(def.clone()),
                }
                self.hooks.add_tool(&def);
            }
            "shape" => {
                if !self.allow(Permission::Shapes, "add a kind of shape") {
                    return;
                }
                if self.shape_kinds.len() >= LIMITS.shape_kinds && !self.shape_kinds.iter().any(|c| c.kind == id) {
                    return;
                }
                let label = clean_text(d.get("label"), 40);
                let def = ShapeDef { kind: id.clone(), label: if label.is_empty() { id.clone() } else { label }, options: if self.manifest.api_version >= 2 { sanitize_options(d.get("options")) } else { Vec::new() } };
                match self.shape_kinds.iter_mut().find(|c| c.kind == id) {
                    Some(c) => *c = def.clone(),
                    None => self.shape_kinds.push(def.clone()),
                }
                self.hooks.add_shape_kind(&def);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ what it asks

    fn reply(&mut self, id: u64, ok: bool, value: Option<Value>, error: Option<String>) {
        let mut o = Map::new();
        o.insert("t".into(), json!("reply"));
        o.insert("id".into(), json!(id));
        o.insert("ok".into(), json!(ok));
        if let Some(v) = value {
            o.insert("value".into(), v);
        }
        if let Some(e) = error {
            o.insert("error".into(), json!(e));
        }
        self.send(Value::Object(o));
    }

    fn refuse(&mut self, id: u64, error: impl Into<String>) {
        self.reply(id, false, None, Some(error.into()));
    }

    fn answer(&mut self, m: &mut Value) {
        let Some(id) = m.get("id").and_then(Value::as_u64) else { return };
        let method = m.get("method").and_then(Value::as_str).unwrap_or("").to_string();
        let Some(need) = needs(&method) else { return self.refuse(id, format!("Frameling has no \"{}\".", slice(&method, 40))) };
        if let Some(p) = need {
            if !self.can(p) {
                return self.refuse(
                    id,
                    if p == Permission::App { "This plugin did not ask for permission to run Frameling's commands.".to_string() } else { format!("This plugin did not ask for permission to {} the drawing.", if p == Permission::DocumentEdit { "change" } else { "see" }) },
                );
            }
        }
        let empty = Value::Object(Map::new());
        let a: Value = match m.get_mut("args") {
            Some(v) if v.is_object() => v.take(),
            _ => empty,
        };
        match method.as_str() {
            "document.get" => {
                let doc = self.hooks.get_doc();
                self.send_msg(Msg { value: json!({ "t": "reply", "id": id, "ok": true, "value": doc.value }), bufs: doc.bufs });
            }
            "ui.state" => {
                let s = self.hooks.get_state();
                self.reply(id, true, Some(json!({ "frame": s.frame, "activeLayerId": s.active_layer_id, "selection": s.selection, "drawingId": s.drawing_id })), None);
            }
            "document.edit" => {
                let label = clean_text(a.get("label"), 60);
                match self.hooks.edit(&label, a.get("ops").unwrap_or(&Value::Null)) {
                    Ok(()) => self.reply(id, true, Some(Value::Null), None),
                    Err(e) => self.refuse(id, e),
                }
            }
            "document.selected" => {
                let st = self.hooks.get_state();
                let doc = self.hooks.get_doc();
                let drawing = st.drawing_id.as_ref().and_then(|d| fl_format::packed::drawing(&doc.value, d));
                let picked: HashSet<&String> = st.selection.iter().collect();
                let shapes: Vec<Value> = match drawing {
                    Some(d) if d.get("kind") == Some(&json!("vector")) => d.get("shapes").and_then(Value::as_array).map(|a| a.iter().filter(|s| s.get("id").and_then(Value::as_str).is_some_and(|i| picked.contains(&i.to_string()))).cloned().collect()).unwrap_or_default(),
                    _ => Vec::new(),
                };
                self.reply(id, true, Some(json!({ "frame": st.frame, "layerId": st.active_layer_id, "drawingId": st.drawing_id, "shapes": shapes })), None);
            }
            "app.commands" => {
                let c = self.hooks.app_commands();
                self.reply(id, true, Some(Value::Array(c)), None);
            }
            "app.run" => {
                let cid = clean_text(a.get("id"), 80);
                if !is_runnable(&cid) {
                    return self.refuse(id, format!("A script can't press \"{cid}\". It opens windows or touches files, accounts or other plugins. Run `frameling.app.commands()` to see what it can press."));
                }
                self.inflight += 1;
                let r = self.hooks.app_run(&cid);
                self.inflight -= 1;
                match r {
                    Ok(()) => self.reply(id, true, Some(Value::Null), None),
                    Err(e) => self.refuse(id, e),
                }
            }
            "app.set" => {
                let obj = a.as_object().cloned().unwrap_or_default();
                match clean_app_set(&obj).and_then(|s| self.hooks.app_set(&s)) {
                    Ok(()) => self.reply(id, true, Some(Value::Null), None),
                    Err(e) => self.refuse(id, e),
                }
            }
            "permissions" => {
                let granted: Vec<&str> = self.manifest.permissions.iter().filter(|p| self.granted.contains(p)).map(|p| p.as_str()).collect();
                self.reply(id, true, Some(json!({ "granted": granted })), None);
            }
            "files.pick" => {
                let exts: Vec<String> = match a.get("extensions") {
                    Some(Value::Array(e)) => e.iter().filter_map(Value::as_str).filter(|x| (1..=10).contains(&x.len()) && x.bytes().all(|b| b.is_ascii_alphanumeric())).take(10).map(str::to_string).collect(),
                    _ => Vec::new(),
                };
                if self.picking {
                    return self.refuse(id, "It is already asking for a file.");
                }
                let now = self.now();
                if now < self.pick_blocked_until {
                    return self.refuse(id, "The person just said no to a file. Wait a while before asking again.");
                }
                self.picking = true;
                let title = clean_text(a.get("title"), 80);
                let title = if title.is_empty() { "Pick a file".to_string() } else { title };
                self.inflight += 1;
                let file = self.hooks.pick_file(&exts, &title);
                self.inflight -= 1;
                self.picking = false;
                let Some(file) = file else {
                    self.pick_cancels += 1;
                    self.pick_blocked_until = self.now() + LIMITS.pick_cooldown_max_ms.min(LIMITS.pick_cooldown_ms * self.pick_cancels as f64);
                    return self.reply(id, true, Some(Value::Null), None);
                };
                self.pick_cancels = 0;
                if file.bytes.len() > LIMITS.pick_bytes {
                    return self.refuse(id, "That file is too big for a plugin to read.");
                }
                let mut msg = Msg::new(Value::Null);
                let bytes = msg.bytes("Uint8Array", file.bytes);
                msg.value = json!({ "t": "reply", "id": id, "ok": true, "value": { "name": safe_name(Some(&Value::String(file.name)), "file"), "bytes": bytes } });
                self.send_msg(msg);
            }
            "shapes.place" | "shapes.update" => {
                if let Err(e) = self.place_shape(Some(id), &a, method == "shapes.update") {
                    self.refuse(id, e);
                }
            }
            "ui.notify" => {
                // A message on screen (and a sound for the sad ones) is the person's attention: a plugin cannot take it over.
                let now = self.now();
                if bump(&mut self.notify_window, now, 10_000.0) > LIMITS.notifies_per_ten_seconds {
                    return self.reply(id, true, Some(Value::Null), None);
                }
                let kind = match a.get("kind").and_then(Value::as_str) {
                    Some(k @ ("success" | "warn" | "error")) => k,
                    _ => "info",
                };
                let text = clean_text(a.get("message"), 200);
                self.hooks.notify(&text, kind);
                self.reply(id, true, Some(Value::Null), None);
            }
            _ => {}
        }
    }

    /// Adds one of the plugin's shapes (or redraws one): the plugin draws it from its props, Frameling checks it and puts it in the drawing.
    /// `call` is the plugin's own call to answer when done; None when the host asked (Properties). Fails at once with a message, or goes on to
    /// wait for the plugin's drawing.
    fn place_shape(&mut self, call: Option<u64>, a: &Value, redraw: bool) -> Result<(), String> {
        let kind = a.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
        if !self.shape_kinds.iter().any(|k| k.kind == kind) {
            return Err(format!("This plugin has no kind of shape called \"{}\".", slice(&kind, 40)));
        }
        // Each one is an undo step and a drawing job: a plugin cannot add them faster than this.
        let now = self.now();
        if bump(&mut self.shape_window, now, 1000.0) > LIMITS.shapes_per_second {
            return Err("That is too many shapes at once. Slow down.".into());
        }
        let Some(props) = plain_props(a.get("props")) else { return Err("The shape's settings must be plain data (text, numbers, true or false, lists and objects) and not too big.".into()) };
        let inst = if redraw { Some(a.get("inst").and_then(Value::as_str).map(|s| slice(s, 60)).unwrap_or_default()) } else { None };
        if redraw && inst.as_deref().unwrap_or("").is_empty() {
            return Err("Say which shape to redraw (its inst).".into());
        }
        let x = a.get("x").and_then(Value::as_f64).filter(|n| n.is_finite());
        let y = a.get("y").and_then(Value::as_f64).filter(|n| n.is_finite());
        let drawing_id = a.get("drawingId").and_then(Value::as_str).map(str::to_string);
        if call.is_some() {
            self.inflight += 1;
        }
        let req = self.request("shapeDraw", json!({ "kind": kind, "props": Value::Object(props.clone()) }), Waiter::Draw { call, kind, props, at: (x, y), inst, drawing_id }, Some(TIMEOUT_SHAPE_DRAW));
        let _ = req;
        Ok(())
    }

    /// Draws one of its shapes again from new settings, as if the plugin had asked (Properties uses this).
    pub fn redraw_shape(&mut self, kind: &str, inst: &str, props: &Value, drawing_id: Option<&str>) -> Result<ReqId, String> {
        if self.stopped || !self.can(Permission::Shapes) {
            return Err("This plugin is not able to draw shapes right now.".into());
        }
        let a = json!({ "kind": kind, "inst": inst, "props": props, "drawingId": drawing_id });
        let before = self.next_id;
        self.place_shape(None, &a, true)?;
        Ok(before)
    }

    fn request(&mut self, method: &str, args: Value, waiter: Waiter, timeout: Option<f64>) -> ReqId {
        self.request_msg(method, Msg::new(args), waiter, timeout)
    }

    fn request_msg(&mut self, method: &str, args: Msg, waiter: Waiter, timeout: Option<f64>) -> ReqId {
        let id = self.next_id;
        self.next_id += 1;
        let deadline = timeout.map(|t| self.now() + t);
        self.waiting.insert(id, Pending { waiter, deadline });
        self.send_msg(Msg { value: json!({ "t": "call", "id": id, "method": method, "args": args.value }), bufs: args.bufs });
        id
    }

    fn begin(&mut self) {
        if self.heavy == 0 {
            self.last_done = -1.0;
            self.credited_done = -1.0;
            self.job_total = 0.0;
            self.progress = None;
        }
        self.heavy += 1;
    }

    fn end(&mut self) {
        self.heavy = self.heavy.saturating_sub(1);
    }

    /// Something the host asked came back (or never will).
    fn finish_request(&mut self, id: ReqId, result: Result<Value, String>, line: Option<u32>) {
        let Some(p) = self.waiting.remove(&id) else { return };
        match p.waiter {
            Waiter::Command { report } => {
                self.end();
                let r = result.map(|_| ()).map_err(|message| CommandError { message, line });
                if report {
                    if let Err(e) = &r {
                        let m = e.message.clone();
                        self.problem(&m, false, None);
                    }
                }
                self.done.push((id, Outcome::Command(r)));
            }
            Waiter::Export { fallback } => {
                self.end();
                self.progress = None;
                self.done.push((id, Outcome::Export(result.and_then(|raw| normalize_files(&raw, &fallback)))));
            }
            Waiter::Panel => {
                if let Err(e) = result {
                    self.problem(&e, false, None);
                }
            }
            Waiter::Tool { tool_id } => {
                match result {
                    Ok(raw) => {
                        self.slow_in_a_row = 0;
                        let hint = self.tool_answer(&tool_id, raw);
                        self.done.push((id, Outcome::Tool { tool_id, hint }));
                    }
                    Err(_) => {
                        self.slow_in_a_row += 1;
                        if self.slow_in_a_row >= TOO_SLOW_IN_A_ROW {
                            self.problem("One of its tools is not answering, so Frameling stopped using it. Turn the plugin off and on to try again.", false, None);
                        }
                        self.done.push((id, Outcome::Tool { tool_id, hint: None }));
                    }
                }
            }
            Waiter::Draw { call, kind, props, at, inst, drawing_id } => {
                if call.is_some() {
                    self.inflight = self.inflight.saturating_sub(1);
                }
                let outcome: Result<String, String> = match result {
                    Err(e) => Err(e),
                    Ok(raw) => {
                        let drawn = sanitize_draw_list(&raw);
                        let pl = ShapePlacement { plugin_id: self.manifest.id.clone(), kind, props, drawn, at, inst, drawing_id };
                        self.hooks.place_shape(&pl)
                    }
                };
                match call {
                    Some(cid) => match outcome {
                        Ok(inst) => self.reply(cid, true, Some(Value::String(inst)), None),
                        Err(e) => self.refuse(cid, e),
                    },
                    None => self.done.push((id, Outcome::Redraw(outcome))),
                }
            }
        }
    }

    /// What a tool answered, checked and used: edits and a picture to show. Gives a short message for the person, if there is one.
    fn tool_answer(&mut self, tool_id: &str, raw: Value) -> Option<String> {
        let o = raw.as_object()?;
        let mut hint = match o.get("hint") {
            Some(Value::String(h)) => Some(clean_text(Some(&Value::String(h.clone())), 120)).filter(|s| !s.is_empty()),
            _ => None,
        };
        if let Some(ov) = o.get("overlay") {
            self.hooks.set_overlay(&format!("tool:{tool_id}"), sanitize_draw_list(ov));
        }
        if let Some(ops) = o.get("ops") {
            if !self.can(Permission::DocumentEdit) {
                hint = Some("This tool can't change your drawing (it wasn't allowed to).".into());
            } else {
                let label = clean_text(o.get("label"), 60);
                let label = if label.is_empty() { self.tools.iter().find(|t| t.id == tool_id).map(|t| t.label.clone()).unwrap_or_default() } else { label };
                if let Err(e) = self.hooks.edit(&label, ops) {
                    hint = Some(slice(&e, 120));
                }
            }
        }
        hint
    }

    // ------------------------------------------------------------ what the host asks

    /// Tells a tool of the plugin where the pointer is. Its answer (edits and a picture to show) is checked and used when it comes; `pump`
    /// then gives `Outcome::Tool`. None when the tool is not there, not allowed, or has been left alone for being too slow.
    pub fn tool_event(&mut self, tool_id: &str, event: Value) -> Option<ReqId> {
        if !self.tools.iter().any(|t| t.id == tool_id) || !self.can(Permission::Tools) {
            return None;
        }
        // A tool that keeps missing its deadline is left alone for the rest of the session.
        if self.slow_in_a_row >= TOO_SLOW_IN_A_ROW {
            return None;
        }
        Some(self.request("toolEvent", json!({ "toolId": tool_id, "event": event }), Waiter::Tool { tool_id: tool_id.to_string() }, Some(TIMEOUT_TOOL_EVENT)))
    }

    /// Runs one of its commands. A failure is reported as a problem when `report`. `pump` gives `Outcome::Command` when it is over.
    pub fn run_command(&mut self, id: &str, report: bool) -> ReqId {
        self.begin();
        self.request("command", json!({ "id": id }), Waiter::Command { report }, None)
    }

    /// Hands frames to an exporter and, when `pump` gives `Outcome::Export`, gets its files back.
    pub fn run_export(&mut self, id: &str, frames: Vec<ExportFrame>, info: Value, options: Option<&Value>) -> Result<ReqId, String> {
        let Some(ex) = self.exporters.iter().find(|e| e.id == id).cloned() else { return Err("That export is not there any more.".into()) };
        // Whatever the dialog sent, the plugin only gets values that fit the options it described.
        let values = clean_values(&ex.options, options);
        let mut msg = Msg::new(Value::Null);
        let frs: Vec<Value> = frames
            .into_iter()
            .map(|f| {
                let data = msg.bytes("Uint8ClampedArray", f.data);
                json!({ "width": f.width, "height": f.height, "data": data })
            })
            .collect();
        msg.value = json!({ "id": id, "frames": frs, "info": info, "options": values });
        let name = info.get("name").cloned();
        let fallback = format!("{}.{}", safe_name(name.as_ref(), "export"), ex.extension);
        self.begin();
        Ok(self.request_msg("export", msg, Waiter::Export { fallback }, None))
    }

    /// A button, slider or field in one of its panels was used.
    pub fn panel_event(&mut self, panel_id: &str, id: &str, value: Value) {
        self.request("panelEvent", json!({ "panelId": panel_id, "id": id, "value": value }), Waiter::Panel, None);
    }

    /// Whether anything is still being waited for (tests and Scripts use it to know it is quiet).
    pub fn idle(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if let Some(w) = &mut self.watch {
            w.stop();
        }
        self.gate.stop();
        let waiting: Vec<(ReqId, Pending)> = self.waiting.drain().collect();
        for (id, p) in waiting {
            match p.waiter {
                Waiter::Command { .. } => {
                    self.end();
                    self.done.push((id, Outcome::Command(Err(CommandError { message: "The plugin was turned off.".into(), line: None }))));
                }
                Waiter::Export { .. } => {
                    self.end();
                    self.done.push((id, Outcome::Export(Err("The plugin was turned off.".into()))));
                }
                Waiter::Tool { tool_id } => self.done.push((id, Outcome::Tool { tool_id, hint: None })),
                Waiter::Draw { call: None, .. } => self.done.push((id, Outcome::Redraw(Err("The plugin was turned off.".into())))),
                _ => {}
            }
        }
        self.inflight = 0;
        if let Some(mut w) = self.worker.take() {
            w.stop();
        }
    }
}

impl Drop for PluginRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

#[allow(dead_code)]
fn unused() {
    let _ = (trim("x"), blank_controls("x"), EVENT_NAMES);
}
