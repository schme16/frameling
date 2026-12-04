//! Installed plugins (`src/plugins/manager.ts`): which are on, what each was allowed, starting and stopping them, and the question that
//! comes first. The plugin code itself only ever runs in its engine. This is everything but the windows: the app gives it a `Host` (what
//! to hand each plugin's hooks, and how to take away what a plugin added) and draws the question it holds.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::fingerprint::code_fingerprint;
use crate::manifest::*;
use crate::runtime::*;
use crate::watchdog::{trip_message, Trip};

/// What is true of one plugin right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    On,
    Problem,
    Off,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Starting => "Starting",
            Status::On => "On",
            Status::Problem => "Problem",
            Status::Off => "Off",
        }
    }
}

#[derive(Clone, Debug)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub enabled: bool,
    /// What it may do (the powers the person said yes to).
    pub granted: Vec<Permission>,
    pub network: Vec<String>,
    /// The version the person decided about. A newer version that asks for nothing new keeps the decision.
    pub granted_for: Option<String>,
    pub status: Status,
    pub problem: Option<String>,
}

/// What is remembered about a decision (`frameling.plugins.v1` in Electron: the same names).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub enabled: bool,
    pub permissions: Vec<Permission>,
    pub network: Vec<String>,
    pub version: Option<String>,
    pub asked: Option<Vec<Permission>>,
    pub asked_network: Option<Vec<String>>,
    /// The fingerprint (SHA-256) of the plugin's code when the person decided. A different fingerprint from another place asks again.
    pub fingerprint: Option<String>,
    /// Where the plugin was picked from when they decided. Updates from the same place are trusted to be the same author.
    pub source: Option<String>,
}

impl Saved {
    pub fn to_json(&self) -> Value {
        let names = |l: &[Permission]| l.iter().map(|p| p.as_str()).collect::<Vec<_>>();
        let mut o = Map::new();
        o.insert("enabled".into(), json!(self.enabled));
        o.insert("permissions".into(), json!(names(&self.permissions)));
        o.insert("network".into(), json!(self.network));
        if let Some(v) = &self.version {
            o.insert("version".into(), json!(v));
        }
        if let Some(a) = &self.asked {
            o.insert("asked".into(), json!(names(a)));
        }
        if let Some(a) = &self.asked_network {
            o.insert("askedNetwork".into(), json!(a));
        }
        if let Some(f) = &self.fingerprint {
            o.insert("fingerprint".into(), json!(f));
        }
        if let Some(s) = &self.source {
            o.insert("source".into(), json!(s));
        }
        Value::Object(o)
    }

    pub fn from_json(v: &Value) -> Option<Saved> {
        let o = v.as_object()?;
        let perms = |x: Option<&Value>| x.and_then(Value::as_array).map(|a| a.iter().filter_map(|p| p.as_str().and_then(Permission::from_name)).collect::<Vec<_>>());
        let strs = |x: Option<&Value>| x.and_then(Value::as_array).map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect::<Vec<_>>());
        Some(Saved {
            enabled: crate::js::js_truthy(o.get("enabled")),
            permissions: perms(o.get("permissions")).unwrap_or_default(),
            network: strs(o.get("network")).unwrap_or_default(),
            version: o.get("version").and_then(Value::as_str).map(str::to_string),
            asked: perms(o.get("asked")),
            asked_network: strs(o.get("askedNetwork")),
            fingerprint: o.get("fingerprint").and_then(Value::as_str).map(str::to_string),
            source: o.get("source").and_then(Value::as_str).map(str::to_string),
        })
    }

    fn decision(&self) -> Decision {
        Decision { permissions: self.permissions.clone(), network: self.network.clone(), asked: self.asked.clone(), asked_network: self.asked_network.clone() }
    }
}

/// What the Electron app kept about its plugins (`frameling.plugins.v1` in its local storage: what is on, what each was allowed) as the
/// `plugins.json` this app reads, keeping only the plugins that came over too. Same shape both ways, so each entry is read and written
/// through `Saved`, and a damaged entry is left out and not guessed at. None when nothing is left to keep.
pub fn carry_saved(raw: &str, ids: &[String]) -> Option<String> {
    let v = serde_json::from_str::<Value>(raw).ok()?;
    let mut out = Map::new();
    for (k, v) in v.as_object()? {
        if ids.iter().any(|i| i == k) && v.is_object() {
            if let Some(s) = Saved::from_json(v) {
                out.insert(k.clone(), s.to_json());
            }
        }
    }
    (!out.is_empty()).then(|| serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default())
}

/// The word the question uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Install,
    TurnOn,
    Update,
}

impl Verb {
    pub fn word(self) -> &'static str {
        match self {
            Verb::Install => "Install",
            Verb::TurnOn => "Turn on",
            Verb::Update => "Update",
        }
    }
}

/// What to do once the question is answered.
enum Then {
    Install(PluginPackage),
    TurnOn(String),
}

/// The question on screen: "Install this plugin?" with what it asks for.
pub struct Approval {
    pub manifest: PluginManifest,
    pub verb: Verb,
    then: Then,
}

/// A message for the person, with a way back when there is one.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    /// `info`, `success`, `warn` or `error`.
    pub kind: &'static str,
    /// A button on the message: its label and what it does.
    pub action: Option<(String, NoticeAct)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoticeAct {
    TurnOff(String),
    TurnOn(String),
}

/// What the app does for the manager.
pub trait Host {
    /// The app's side of a plugin's hooks (the store, the registries, the toasts). The manager wraps it to hear what it needs.
    fn hooks(&mut self, m: &PluginManifest, granted: &[Permission]) -> Box<dyn Hooks>;
    /// A plugin was turned off: take away what it added (commands, panels, tools, guides).
    fn stopped(&mut self, id: &str);
}

/// What the wrapped hooks heard that the manager acts on.
#[derive(Debug)]
pub enum Heard {
    Loaded,
    Problem { message: String, loading: bool },
    Trip(Trip),
}

type Events = Rc<RefCell<Vec<(String, Heard)>>>;

struct Wrapped {
    id: String,
    inner: Box<dyn Hooks>,
    events: Events,
}

macro_rules! forward {
    ($($name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $(fn $name(&mut self, $($arg: $ty),*) $(-> $ret)? { self.inner.$name($($arg),*) })*
    };
}

impl Hooks for Wrapped {
    forward! {
        get_doc() -> crate::wire::Msg;
        get_state() -> UiSnapshot;
        edit(label: &str, ops: &Value) -> Result<(), String>;
        notify(message: &str, kind: &str);
        add_command(def: &CommandDef);
        add_exporter(def: &ExporterDef);
        add_panel(def: &PanelDef, ui: &Value);
        update_panel(id: &str, ui: &Value);
        add_tool(def: &ToolDef);
        add_shape_kind(def: &ShapeDef);
        set_overlay(target: &str, list: Vec<Value>);
        place_shape(p: &ShapePlacement) -> Result<String, String>;
        pick_file(extensions: &[String], title: &str) -> Option<PickedFile>;
        subscriptions_changed();
        diagnostics() -> bool;
        app_commands() -> Vec<Value>;
        app_run(id: &str) -> Result<(), String>;
        app_set(what: &crate::app_rules::AppSet) -> Result<(), String>;
        printed(level: &str, text: &str);
    }
    fn problem(&mut self, message: &str, loading: bool, line: Option<u32>) {
        self.events.borrow_mut().push((self.id.clone(), Heard::Problem { message: message.to_string(), loading }));
        self.inner.problem(message, loading, line);
    }
    fn loaded(&mut self) {
        self.events.borrow_mut().push((self.id.clone(), Heard::Loaded));
        self.inner.loaded();
    }
    fn watchdog(&mut self, t: Trip) {
        self.events.borrow_mut().push((self.id.clone(), Heard::Trip(t)));
        self.inner.watchdog(t);
    }
}

pub struct Manager {
    dir: PathBuf,
    pub list: Vec<InstalledPlugin>,
    packages: HashMap<String, PluginPackage>,
    pub runtimes: HashMap<String, PluginRuntime>,
    saved: BTreeMap<String, Saved>,
    /// The question waiting for an answer, if there is one.
    pub approval: Option<Approval>,
    notices: Vec<Notice>,
    events: Events,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// Bumped by every stop, so a start that was overtaken can tell.
    pub version: u64,
}

fn sort_by_name(list: &mut [InstalledPlugin]) {
    list.sort_by(|a, b| a.manifest.name.to_lowercase().cmp(&b.manifest.name.to_lowercase()));
}

impl Manager {
    /// A manager keeping its plugins and decisions in `dir` (`<id>.zip` for each plugin, and `plugins.json`).
    pub fn new(dir: PathBuf, wake: Arc<dyn Fn() + Send + Sync>) -> Manager {
        Manager { dir, list: Vec::new(), packages: HashMap::new(), runtimes: HashMap::new(), saved: BTreeMap::new(), approval: None, notices: Vec::new(), events: Rc::new(RefCell::new(Vec::new())), wake, version: 0 }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn saved_path(&self) -> PathBuf {
        self.dir.join("plugins.json")
    }

    fn write_saved(&self) {
        let mut o = Map::new();
        for (k, v) in &self.saved {
            o.insert(k.clone(), v.to_json());
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let text = serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default();
        let tmp = self.saved_path().with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, self.saved_path());
        }
    }

    pub fn notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    fn say(&mut self, text: impl Into<String>, kind: &'static str) {
        self.notices.push(Notice { text: text.into(), kind, action: None });
    }

    fn patch(&mut self, id: &str, f: impl FnOnce(&mut InstalledPlugin)) {
        if let Some(p) = self.list.iter_mut().find(|p| p.manifest.id == id) {
            f(p);
        }
    }

    pub fn plugin(&self, id: &str) -> Option<&InstalledPlugin> {
        self.list.iter().find(|p| p.manifest.id == id)
    }

    pub fn package(&self, id: &str) -> Option<&PluginPackage> {
        self.packages.get(id)
    }

    // ------------------------------------------------------------ reading what is kept

    /// Reads every installed plugin and starts the ones that are on.
    pub fn load(&mut self, host: &mut dyn Host) {
        self.saved = std::fs::read_to_string(self.saved_path())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .map(|o| o.iter().filter_map(|(k, v)| Saved::from_json(v).map(|s| (k.clone(), s))).collect())
            .unwrap_or_default();
        let mut list: Vec<InstalledPlugin> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            let mut files: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "zip")).collect();
            files.sort();
            for f in files {
                let Ok(bytes) = std::fs::read(&f) else { continue };
                // A broken file in the folder: leave it, say nothing at start-up.
                let Ok(pkg) = read_plugin_zip(&bytes) else { continue };
                let id = pkg.manifest.id.clone();
                let s = self.saved.get(&id);
                // Permissions it now asks for that nobody allowed: it stays off until someone does.
                let ok = s.is_some_and(|s| same_permissions(&pkg.manifest, &s.decision()));
                let problem = (s.is_some() && !ok).then(|| "It asks for more than before. Turn it on to look and allow it.".to_string());
                list.push(InstalledPlugin {
                    manifest: pkg.manifest.clone(),
                    enabled: s.is_some_and(|s| s.enabled) && ok,
                    granted: s.map(|s| s.permissions.clone()).unwrap_or_default(),
                    network: s.map(|s| s.network.clone()).unwrap_or_default(),
                    granted_for: s.and_then(|s| s.version.clone()),
                    status: Status::Off,
                    problem,
                });
                self.packages.insert(id, pkg);
            }
        }
        sort_by_name(&mut list);
        let on: Vec<String> = list.iter().filter(|p| p.enabled).map(|p| p.manifest.id.clone()).collect();
        self.list = list;
        for id in on {
            self.start(&id, host);
        }
    }

    // ------------------------------------------------------------ running

    /// Starts one that is on and not running yet.
    pub fn start(&mut self, id: &str, host: &mut dyn Host) {
        let Some(p) = self.plugin(id).cloned() else { return };
        let Some(pkg) = self.packages.get(id).cloned() else { return };
        if self.runtimes.contains_key(id) {
            return;
        }
        self.patch(id, |p| {
            p.status = Status::Starting;
            p.problem = None;
        });
        let inner = host.hooks(&pkg.manifest, &p.granted);
        let hooks = Wrapped { id: id.to_string(), inner, events: self.events.clone() };
        let rt = PluginRuntime::start(pkg.manifest.clone(), p.granted.clone(), &pkg.code, Box::new(hooks), RuntimeOptions::default(), true, self.wake.clone());
        self.runtimes.insert(id.to_string(), rt);
    }

    /// Turns one off and takes away what it added.
    pub fn stop(&mut self, id: &str, host: &mut dyn Host) {
        self.version += 1;
        if let Some(mut rt) = self.runtimes.remove(id) {
            rt.stop();
        }
        host.stopped(id);
        self.patch(id, |p| p.status = Status::Off);
    }

    /// Every frame: reads what the plugins sent and answers it, hears what the wrapped hooks heard, and gives back what has finished.
    pub fn tick(&mut self, host: &mut dyn Host) -> Vec<(String, ReqId, Outcome)> {
        let mut done: Vec<(String, ReqId, Outcome)> = Vec::new();
        let ids: Vec<String> = self.runtimes.keys().cloned().collect();
        for id in ids {
            if let Some(rt) = self.runtimes.get_mut(&id) {
                for (req, o) in rt.pump() {
                    done.push((id.clone(), req, o));
                }
            }
        }
        let heard: Vec<(String, Heard)> = std::mem::take(&mut *self.events.borrow_mut());
        for (id, h) in heard {
            let name = self.plugin(&id).map(|p| p.manifest.name.clone()).unwrap_or_default();
            match h {
                Heard::Loaded => self.patch(&id, |p| {
                    p.status = Status::On;
                    p.problem = None;
                }),
                Heard::Problem { message, loading } => {
                    if loading {
                        let m = message.clone();
                        self.patch(&id, |p| {
                            p.status = Status::Problem;
                            p.problem = Some(m);
                        });
                    }
                    self.notices.push(Notice { text: format!("The \"{name}\" plugin hit a problem: {message}"), kind: "error", action: Some(("Turn it off".into(), NoticeAct::TurnOff(id.clone()))) });
                }
                Heard::Trip(t) => {
                    // A plugin got stuck or grew too big: turn it off, remember that, and say so plainly with a way back.
                    let text = trip_message(&name, t);
                    self.set_enabled_now(&id, false, host);
                    self.patch(&id, |p| p.problem = Some(text.clone()));
                    self.notices.push(Notice { text, kind: "warn", action: Some(("Turn it on".into(), NoticeAct::TurnOn(id.clone()))) });
                }
            }
        }
        done
    }

    /// How soon to look again (for a window that otherwise sleeps).
    pub fn next_wake_ms(&self) -> Option<f64> {
        self.runtimes.values().filter_map(PluginRuntime::next_wake_ms).reduce(f64::min)
    }

    // ------------------------------------------------------------ asking

    /// Asks the person: the question is held until `answer` (the window draws it).
    fn ask(&mut self, m: PluginManifest, verb: Verb, then: Then) {
        self.approval = Some(Approval { manifest: m, verb, then });
    }

    /// The question's answer: the powers they switched on and whether the internet is one of them, or None for cancel.
    pub fn answer(&mut self, answer: Option<(Vec<Permission>, bool)>, host: &mut dyn Host) {
        let Some(a) = self.approval.take() else { return };
        let Some((chosen, internet)) = answer else { return };
        let d = decide(&a.manifest, &chosen, internet);
        match a.then {
            Then::Install(pkg) => self.commit_install(pkg, d, host),
            Then::TurnOn(id) => self.commit_turn_on(&id, d, host),
        }
    }

    /// Whether an update's code may keep what was allowed to the plugin before. The same code always does. Different code does only when it
    /// comes from the very place the earlier one came from; the same id from anywhere else is not known to be the same author.
    fn same_code(prior: &Saved, stored: Option<&PluginPackage>, fingerprint: &str, source: Option<&str>) -> bool {
        let before = prior.fingerprint.clone().or_else(|| stored.map(|s| code_fingerprint(&s.code)));
        if before.as_deref() == Some(fingerprint) {
            return true;
        }
        matches!((source, prior.source.as_deref()), (Some(a), Some(b)) if a == b)
    }

    /// Installs (or updates) a plugin from a package, after asking.
    pub fn install_package(&mut self, pkg: PluginPackage, host: &mut dyn Host) {
        let m = pkg.manifest.clone();
        let had = self.plugin(&m.id).is_some();
        // A new version that asks for nothing it was not already asked about keeps what the person decided before.
        let fingerprint = code_fingerprint(&pkg.code);
        let kept = self.saved.get(&m.id).filter(|prior| had && same_permissions(&m, &prior.decision()) && Self::same_code(prior, self.packages.get(&m.id), &fingerprint, pkg.source.as_deref())).map(|prior| {
            let mut asked = prior.asked.clone().unwrap_or_else(|| prior.permissions.clone());
            for p in &m.permissions {
                if !asked.contains(p) {
                    asked.push(*p);
                }
            }
            let mut asked_net = prior.asked_network.clone().unwrap_or_else(|| prior.network.clone());
            for o in &m.network {
                if !asked_net.contains(o) {
                    asked_net.push(o.clone());
                }
            }
            Decision { permissions: prior.permissions.clone(), network: prior.network.clone(), asked: Some(asked), asked_network: Some(asked_net) }
        });
        match kept {
            Some(d) => self.commit_install(pkg, d, host),
            None => self.ask(m, if had { Verb::Update } else { Verb::Install }, Then::Install(pkg)),
        }
    }

    fn commit_install(&mut self, pkg: PluginPackage, d: Decision, host: &mut dyn Host) {
        let m = pkg.manifest.clone();
        if self.plugin(&m.id).is_some() {
            self.stop(&m.id, host);
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(self.dir.join(format!("{}.zip", m.id)), pack_plugin(&pkg));
        let fingerprint = code_fingerprint(&pkg.code);
        self.saved.insert(m.id.clone(), Saved { enabled: true, permissions: d.permissions.clone(), network: d.network.clone(), version: Some(m.version.clone()), asked: d.asked.clone(), asked_network: d.asked_network.clone(), fingerprint: Some(fingerprint), source: pkg.source.clone() });
        self.write_saved();
        self.packages.insert(m.id.clone(), pkg);
        let entry = InstalledPlugin { manifest: m.clone(), enabled: true, granted: d.permissions, network: d.network, granted_for: Some(m.version.clone()), status: Status::Off, problem: None };
        self.list.retain(|x| x.manifest.id != m.id);
        self.list.push(entry);
        sort_by_name(&mut self.list);
        self.start(&m.id, host);
        self.say(format!("\"{}\" is installed. Find it in Edit > Plugins.", m.name), "success");
    }

    /// Installs from a zip's bytes, or a folder's files. Says what went wrong in plain words.
    pub fn install_from(&mut self, input: Result<Vec<u8>, Files>, source: Option<String>, host: &mut dyn Host) -> bool {
        let read = match input {
            Ok(bytes) => read_plugin_zip(&bytes),
            Err(files) => read_plugin_files(files),
        };
        match read {
            Ok(mut pkg) => {
                pkg.source = source;
                self.install_package(pkg, host);
                true
            }
            Err(e) => {
                self.say(e.0, "error");
                false
            }
        }
    }

    pub fn set_enabled(&mut self, id: &str, on: bool, host: &mut dyn Host) {
        let Some(p) = self.plugin(id).cloned() else { return };
        if on {
            // Never decided about, or it asks for more now: ask first.
            let known = self.saved.get(id).is_some_and(|s| same_permissions(&p.manifest, &s.decision()));
            if !known {
                self.ask(p.manifest.clone(), Verb::TurnOn, Then::TurnOn(id.to_string()));
                return;
            }
            self.set_enabled_now(id, true, host);
        } else {
            self.set_enabled_now(id, false, host);
        }
    }

    fn commit_turn_on(&mut self, id: &str, d: Decision, host: &mut dyn Host) {
        let Some(p) = self.plugin(id).cloned() else { return };
        let entry = self.saved.entry(id.to_string()).or_insert_with(|| Saved { enabled: true, ..Default::default() });
        entry.version = Some(p.manifest.version.clone());
        entry.asked = d.asked.clone();
        entry.asked_network = d.asked_network.clone();
        entry.permissions = d.permissions.clone();
        entry.network = d.network.clone();
        self.patch(id, |p| {
            p.granted = d.permissions.clone();
            p.network = d.network.clone();
        });
        self.set_enabled_now(id, true, host);
    }

    fn set_enabled_now(&mut self, id: &str, on: bool, host: &mut dyn Host) {
        let Some(p) = self.plugin(id).cloned() else { return };
        let entry = self.saved.entry(id.to_string()).or_insert_with(|| Saved { permissions: p.granted.clone(), network: p.network.clone(), ..Default::default() });
        entry.enabled = on;
        self.write_saved();
        if on {
            let v = self.saved.get(id).and_then(|s| s.version.clone());
            self.patch(id, |p| {
                p.enabled = true;
                p.problem = None;
                p.granted_for = v;
            });
            self.start(id, host);
        } else {
            self.patch(id, |p| p.enabled = false);
            self.stop(id, host);
        }
    }

    /// Turns one power of a plugin on or off from Preferences. The plugin restarts with the new set, so what that power added goes away or
    /// comes back. (Turning one on is asked about by the window first, for the powers that have a risk.)
    pub fn set_power(&mut self, id: &str, power: Permission, on: bool, host: &mut dyn Host) {
        let Some(p) = self.plugin(id).cloned() else { return };
        if !p.manifest.has(power) || on == p.granted.contains(&power) {
            return;
        }
        let mut granted = p.granted.clone();
        if on {
            granted.push(power);
        } else {
            granted.retain(|x| *x != power);
        }
        let network = if power == Permission::Network { if on { p.manifest.network.clone() } else { Vec::new() } } else { p.network.clone() };
        let e = self.saved.entry(id.to_string()).or_insert_with(|| Saved { enabled: p.enabled, ..Default::default() });
        e.permissions = granted.clone();
        e.network = network.clone();
        e.version = Some(p.manifest.version.clone());
        if e.asked.is_none() {
            e.asked = Some(p.manifest.permissions.clone());
        }
        if e.asked_network.is_none() {
            e.asked_network = Some(p.manifest.network.clone());
        }
        self.write_saved();
        let v = p.manifest.version.clone();
        self.patch(id, |p| {
            p.granted = granted;
            p.network = network;
            p.granted_for = Some(v);
        });
        if p.enabled {
            self.stop(id, host);
            self.start(id, host);
        }
    }

    pub fn remove(&mut self, id: &str, host: &mut dyn Host) {
        let Some(p) = self.plugin(id).cloned() else { return };
        self.stop(id, host);
        let _ = std::fs::remove_file(self.dir.join(format!("{id}.zip")));
        self.packages.remove(id);
        self.saved.remove(id);
        self.write_saved();
        self.list.retain(|x| x.manifest.id != id);
        self.say(format!("\"{}\" is removed.", p.manifest.name), "info");
    }

    /// Does what a message's button says.
    pub fn do_action(&mut self, a: &NoticeAct, host: &mut dyn Host) {
        match a {
            NoticeAct::TurnOff(id) => self.set_enabled(id, false, host),
            NoticeAct::TurnOn(id) => self.set_enabled(id, true, host),
        }
    }

    /// Turns every plugin off (the app is closing).
    pub fn stop_all(&mut self, host: &mut dyn Host) {
        let ids: Vec<String> = self.runtimes.keys().cloned().collect();
        for id in ids {
            self.stop(&id, host);
        }
    }
}
