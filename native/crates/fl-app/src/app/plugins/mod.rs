//! Plugins (`src/plugins/`) and Scripts (`src/scripts/`) in the native app. The checking, the engine (QuickJS) and the rules about what a plugin
//! may do are `fl-plugins`, held to goldens from today's TypeScript; this is the part you see: the Plugins page, the question asked before a plugin
//! comes in, its commands in the palette, its panels, its guides on the canvas, and the Scripts panel.
//!
//! A plugin's tools are in the tool rail (`tools.rs`), its kinds of shape are drawn and have a section in Properties (`shape_panel.rs`), and its
//! ways to export open a small window of their own (`export.rs`).

pub mod approve;
pub mod export;
pub mod feature_cmds;
pub mod features;
pub mod hooks;
pub mod options_ui;
pub mod overlay;
pub mod panels;
pub mod scripts;
pub mod shape_panel;
pub mod tools;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use fl_doc::registry::Command;
use fl_doc::store::Store;
use fl_plugins::manager::{Host, Manager, Notice, NoticeAct, Status};
use fl_plugins::manifest::{ELEVATED, PluginManifest, Permission};
use fl_plugins::runtime::{Hooks, Outcome};

use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::prefs::plugins_link::{PluginAct, PluginRow};
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use crate::app::timeline::edit::Hub;
use hooks::{AppHooks, Shared, Todo};

/// What the manager asks of the app: hooks for each plugin, and taking away what one added.
pub struct AppHost {
    pub shared: Rc<Shared>,
}

impl Host for AppHost {
    fn hooks(&mut self, m: &PluginManifest, _granted: &[Permission]) -> Box<dyn Hooks> {
        Box::new(AppHooks { pid: m.id.clone(), name: m.name.clone(), shared: self.shared.clone() })
    }

    fn stopped(&mut self, id: &str) {
        let s = &self.shared;
        s.panels.borrow_mut().retain(|p| p.plugin_id != id);
        s.overlays.borrow_mut().remove(id);
        s.tools.borrow_mut().retain(|(p, _)| p != id);
        s.exporters.borrow_mut().retain(|(p, _, _)| p != id);
        s.todo.borrow_mut().retain(|t| match t {
            Todo::Command { pid, .. } | Todo::Exporter { pid, .. } | Todo::Panel { pid, .. } => pid != id,
        });
        s.removed.borrow_mut().push(id.to_string());
        s.ctx.request_repaint();
    }
}

pub struct Plugins {
    pub mgr: RefCell<Manager>,
    pub shared: Rc<Shared>,
    host: RefCell<AppHost>,
    me: RefCell<Weak<Plugins>>,
    pub hub: Rc<Hub>,
    /// The question's switches, while it is on screen.
    pub asking: RefCell<Vec<Permission>>,
    pub scripts: scripts::Scripts,
    loaded: std::cell::Cell<bool>,
    /// Open the Plugins page at the next frame.
    pub open_prefs: std::cell::Cell<bool>,
    demo_wait: std::cell::Cell<f64>,
    pub features: RefCell<features::FeatureHost>,
    /// What a toast's button asked for, done at the next frame.
    later: RefCell<Vec<NoticeAct>>,
    /// Steps for a picture run (`FRAMELING_PLUGIN_DEMO`): install a zip, open a panel, run a command, once each is possible.
    demo: RefCell<std::collections::VecDeque<String>>,
    /// The tools the plugins added, with the pointer events on their way to them.
    pub tools: RefCell<tools::Tools>,
    /// The "Export with a plugin" window, while it is open.
    pub export: RefCell<Option<export::ExportWin>>,
    /// Shapes being drawn again for Properties: the request and which shape it is for.
    redraws: RefCell<std::collections::HashMap<(String, fl_plugins::runtime::ReqId), String>>,
    /// Whether the Plugin shape section is in Properties, and a change of that the window has not done yet.
    section_on: std::cell::Cell<bool>,
    section_change: std::cell::Cell<Option<bool>>,
}

fn plugins_dir() -> PathBuf {
    crate::app::shell::prefs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("plugins")
}

impl Plugins {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, hub: Rc<Hub>) -> Rc<Plugins> {
        let wake_ctx = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake_ctx.request_repaint());
        let shared = Shared::new(store.clone(), hub.clone(), ctx.clone());
        let me = Rc::new(Plugins {
            mgr: RefCell::new(Manager::new(plugins_dir(), wake.clone())),
            host: RefCell::new(AppHost { shared: shared.clone() }),
            shared: shared.clone(),
            me: RefCell::new(Weak::new()),
            hub: hub.clone(),
            asking: RefCell::new(Vec::new()),
            scripts: scripts::Scripts::new(store, shared, hub, wake),
            loaded: std::cell::Cell::new(false),
            open_prefs: std::cell::Cell::new(false),
            demo_wait: std::cell::Cell::new(0.0),
            features: RefCell::new(features::FeatureHost::new()),
            later: RefCell::new(Vec::new()),
            demo: RefCell::new(std::env::var("FRAMELING_PLUGIN_DEMO").ok().map(|v| v.split(',').map(str::to_string).collect()).unwrap_or_default()),
            tools: RefCell::new(tools::Tools::default()),
            export: RefCell::new(None),
            redraws: RefCell::new(std::collections::HashMap::new()),
            section_on: std::cell::Cell::new(false),
            section_change: std::cell::Cell::new(None),
        });
        *me.me.borrow_mut() = Rc::downgrade(&me);
        me
    }

    /// The commands `plugins.*` and `scripts.*`, and the one for each saved script as it comes.
    pub fn register(self: &Rc<Self>, shell: &mut Shell) {
        let p = self.clone();
        shell.commands.register("plugins.manage", Handler::new(move || p.open_prefs.set(true)));
        let p = self.clone();
        shell.commands.register("plugins.install", Handler::new(move || p.install_from_file()));
        scripts::register(self, shell);
    }

    /// Reads the installed plugins and starts the ones that are on (the first frame, so the window is up first).
    fn load_once(&self) {
        if self.loaded.replace(true) {
            return;
        }
        let mut mgr = self.mgr.borrow_mut();
        mgr.load(&mut *self.host.borrow_mut());
    }

    pub fn host_mut(&self) -> std::cell::RefMut<'_, AppHost> {
        self.host.borrow_mut()
    }

    pub fn install_from_file(&self) {
        let Some(path) = crate::app::files::picker::Picker::new().set_title("Install a plugin").add_filter("Frameling plugins", &["zip", "flplugin"]).pick_file() else { return };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let mut mgr = self.mgr.borrow_mut();
                mgr.install_from(Ok(bytes), Some(path.to_string_lossy().into_owned()), &mut *self.host.borrow_mut());
            }
            Err(_) => {
                self.hub.asks.toast("That file couldn't be read.", ToastOpts { kind: Some(Kind::Error), ..Default::default() });
            }
        }
    }

    /// Install straight from a folder a plugin maker is working in.
    pub fn install_from_folder(&self) {
        let Some(dir) = crate::app::files::picker::Picker::new().set_title("Install a plugin from its folder").pick_folder() else { return };
        let mut files: fl_plugins::manifest::Files = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.filter_map(Result::ok) {
                let p = e.path();
                if p.is_file() && p.extension().is_some_and(|x| x == "js" || x == "json") {
                    if let Ok(b) = std::fs::read(&p) {
                        files.push((e.file_name().to_string_lossy().into_owned(), b));
                    }
                }
            }
        }
        let mut mgr = self.mgr.borrow_mut();
        mgr.install_from(Err(files), Some(dir.to_string_lossy().into_owned()), &mut *self.host.borrow_mut());
    }

    /// Runs one of a plugin's commands.
    pub fn run_command(&self, pid: &str, cid: &str) {
        if let Some(rt) = self.mgr.borrow_mut().runtimes.get_mut(pid) {
            rt.run_command(cid, true);
        }
    }

    fn page_rows(&self) -> Vec<PluginRow> {
        // How each running plugin is doing, when Preferences > Diagnostics > Plugin measuring is on.
        let measuring = self.shared.diagnostics.get();
        let mut lines: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        if measuring {
            for (id, rt) in self.mgr.borrow_mut().runtimes.iter_mut() {
                lines.insert(id.clone(), fl_plugins::diagnostics::diag_line(&rt.diag()));
            }
        }
        let mgr = self.mgr.borrow();
        mgr.list
            .iter()
            .map(|p| {
                let m = &p.manifest;
                let powers = m.permissions.iter().map(|perm| (*perm, p.granted.contains(perm), ELEVATED.contains(perm) && m.api_version >= 2 || *perm == Permission::Network)).collect();
                PluginRow {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    version: m.version.clone(),
                    author: m.author.clone(),
                    description: m.description.clone(),
                    enabled: p.enabled,
                    status: if p.enabled { p.status.word() } else { Status::Off.word() },
                    problem: p.problem.clone(),
                    powers,
                    sites: m.network.clone(),
                    granted_for: p.granted_for.clone(),
                    diag: lines.get(&m.id).cloned(),
                }
            })
            .collect()
    }

    /// Once a frame, between frames: reads what the plugins sent, answers it, and does what they asked of the registries.
    pub fn frame(self: &Rc<Self>, shell: &mut Shell, ctx: &egui::Context) {
        self.load_once();
        self.shared.diagnostics.set(shell.prefs.plugin_diagnostics);
        let busy = !self.mgr.borrow().runtimes.is_empty() || self.scripts.running();
        if busy {
            // What a plugin with the app power may press, as it stands now.
            let mut handlers = std::collections::HashMap::new();
            for c in shell.registry.all_commands() {
                if let Some(crate::app::shell::commands::Action::Handler(h)) = shell.commands.get(&c.id) {
                    handlers.insert(c.id.clone(), h.clone());
                }
            }
            *self.shared.commands.borrow_mut() = hooks::command_infos(&shell.registry, &handlers);
            *self.shared.handlers.borrow_mut() = handlers;
        }
        self.pump_tools();
        let done = {
            let mut mgr = self.mgr.borrow_mut();
            mgr.tick(&mut *self.host.borrow_mut())
        };
        for (pid, req, o) in done {
            match o {
                Outcome::Tool { tool_id, hint } => self.tool_answered(&pid, req, &tool_id, hint),
                Outcome::Export(r) => self.export_finished(&pid, req, r, shell),
                Outcome::Redraw(r) => self.redraw_done(&pid, req, r),
                Outcome::Command(_) => {}
            }
        }
        self.features.borrow_mut().frame(shell);
        self.demo_step();
        self.scripts.frame(shell);
        // A script that is becoming a plugin: the question about its powers comes first.
        let made: Vec<fl_plugins::manifest::PluginPackage> = std::mem::take(&mut *self.shared.make_plugin.borrow_mut());
        for pkg in made {
            self.mgr.borrow_mut().install_package(pkg, &mut *self.host.borrow_mut());
        }
        self.apply_todo(shell);
        self.sync_tools(shell);
        self.sync_section();
        let notices = self.mgr.borrow_mut().notices();
        for n in notices {
            self.show_notice(n);
        }
        // The Plugins page: what it shows, and what was done on it.
        {
            let rows = self.page_rows();
            let mut link = shell.plugins_link.borrow_mut();
            link.rows = rows;
        }
        let acts: Vec<PluginAct> = std::mem::take(&mut shell.plugins_link.borrow_mut().acts);
        for a in acts {
            self.do_act(a, shell);
        }
        if self.open_prefs.replace(false) {
            shell.open_prefs("plugins", None);
        }
        if let Some(ms) = self.mgr.borrow().next_wake_ms() {
            ctx.request_repaint_after(std::time::Duration::from_millis(ms.clamp(5.0, 1000.0) as u64));
        }
    }

    /// A picture run still has steps to do (the shot waits for them).
    pub fn demo_busy(&self) -> bool {
        !self.demo.borrow().is_empty()
    }

    /// One step of a picture run, when it can be done.
    fn demo_step(&self) {
        let step = self.demo.borrow().front().cloned();
        let Some(step) = step else { return };
        let mut parts = step.splitn(3, ':');
        let (kind, a, b) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let done = match kind {
            "install" => {
                if let Ok(bytes) = std::fs::read(a) {
                    self.mgr.borrow_mut().install_from(Ok(bytes), Some(a.to_string()), &mut *self.host.borrow_mut());
                }
                true
            }
            "answer" => {
                // Answer the question: `answer:allow` switches on every power it lists, `answer:without` none.
                let m = self.mgr.borrow().approval.as_ref().map(|x| x.manifest.clone());
                match m {
                    Some(m) => {
                        let chosen = if a == "allow" { fl_plugins::manifest::elevated_in(&m) } else { Vec::new() };
                        let net = a == "allow" && m.has(Permission::Network);
                        self.mgr.borrow_mut().answer(Some((chosen, net)), &mut *self.host.borrow_mut());
                        true
                    }
                    None => false,
                }
            }
            "panel" => {
                let has = self.shared.panels.borrow().iter().any(|p| p.plugin_id == a);
                if has {
                    self.open_panel_of(a);
                }
                has
            }
            "run" => {
                let ready = self.mgr.borrow().runtimes.get(a).is_some_and(|r| r.commands.iter().any(|c| c.id == b));
                if ready {
                    self.run_command(a, b);
                }
                ready
            }
            "tool" => {
                // `tool:<plugin>:<tool>`: picks one of its tools, once it is there.
                let id = tools::tool_id(a, b);
                let ready = self.tools.borrow().entries.contains_key(&id);
                if ready {
                    self.shared.store.borrow_mut().set_ui_with(|u| u.tool = id);
                }
                ready
            }
            "export" => {
                // `export:<plugin>:<exporter>`: opens its window.
                let found = self.shared.exporters.borrow().iter().find(|(p, _, d)| p == a && d.id == b).cloned();
                match found {
                    Some((pid, pname, def)) => {
                        self.open_export(&pid, &pname, &def);
                        true
                    }
                    None => false,
                }
            }
            "scripts" => {
                self.scripts.in_window.set(false);
                self.hub.run_command("scripts.open");
                true
            }
            "script" => {
                let ex = self.scripts.find_by_name(a);
                if let Some(s) = ex {
                    *self.scripts.open_id.borrow_mut() = Some(s.id.clone());
                    if b == "run" {
                        self.scripts.run_script(&s);
                    }
                }
                true
            }
            "wait" => {
                let n: u64 = a.parse().unwrap_or(500);
                let t = self.shared.ctx.input(|i| i.time);
                let until = self.demo_wait.get();
                if until == 0.0 {
                    self.demo_wait.set(t + n as f64 / 1000.0);
                    false
                } else if t >= until {
                    self.demo_wait.set(0.0);
                    true
                } else {
                    self.shared.ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    false
                }
            }
            _ => true,
        };
        if done {
            self.demo.borrow_mut().pop_front();
        }
        self.shared.ctx.request_repaint();
    }

    fn do_act(&self, a: PluginAct, _shell: &mut Shell) {
        let mut host = self.host.borrow_mut();
        match a {
            PluginAct::Enable(id, on) => self.mgr.borrow_mut().set_enabled(&id, on, &mut *host),
            PluginAct::Power(id, perm, on) => self.mgr.borrow_mut().set_power(&id, perm, on, &mut *host),
            PluginAct::Remove(id) => self.mgr.borrow_mut().remove(&id, &mut *host),
            PluginAct::Install => {
                drop(host);
                self.install_from_file();
            }
            PluginAct::InstallFolder => {
                drop(host);
                self.install_from_folder();
            }
            PluginAct::ShowFolder => {
                let dir = self.mgr.borrow().dir().to_path_buf();
                let _ = std::fs::create_dir_all(&dir);
                let _ = open_folder(&dir);
            }
            PluginAct::Help => self.hub.run_command("help.contents"),
        }
    }

    fn show_notice(&self, n: Notice) {
        let kind = match n.kind {
            "success" => Kind::Success,
            "warn" => Kind::Warn,
            "error" => Kind::Error,
            _ => Kind::Info,
        };
        let mut o = ToastOpts { kind: Some(kind), duration_ms: Some(if n.action.is_some() { 9000 } else { 5000 }), ..Default::default() };
        if let Some((label, act)) = n.action {
            let me = self.me.borrow().clone();
            o.action = Some(Action::new(&label, move || {
                if let Some(p) = me.upgrade() {
                    p.later.borrow_mut().push(act.clone());
                }
            }));
        }
        self.hub.asks.toast(&n.text, o);
    }

    /// Takes what plugins asked of the registries (commands, panels) and does it.
    fn apply_todo(self: &Rc<Self>, shell: &mut Shell) {
        // What was taken away goes out of the registries first.
        let removed: Vec<String> = std::mem::take(&mut *self.shared.removed.borrow_mut());
        for pid in removed {
            let ids = self.shared.added.borrow_mut().remove(&pid).unwrap_or_default();
            for id in ids {
                shell.registry.unregister_command(&id);
                shell.commands.unregister(&id);
            }
        }
        let later: Vec<NoticeAct> = std::mem::take(&mut *self.later.borrow_mut());
        for a in later {
            self.mgr.borrow_mut().do_action(&a, &mut *self.host.borrow_mut());
        }
        let todo: Vec<Todo> = std::mem::take(&mut *self.shared.todo.borrow_mut());
        for t in todo {
            match t {
                Todo::Command { pid, pname, def } => {
                    let id = format!("plugin.{pid}.{}", def.id);
                    // A plugin may suggest keys, but never one that something else already uses.
                    let taken: std::collections::HashSet<String> = shell.registry.all_commands().iter().filter(|c| c.id != id).flat_map(|c| c.keys.clone().unwrap_or_default()).map(|k| k.to_lowercase()).collect();
                    let keys: Vec<String> = def.keys.iter().filter(|k| !taken.contains(&k.to_lowercase())).cloned().collect();
                    let mut c = Command::new(&id, &def.label, "Plugins");
                    c.description = Some(def.description.clone().unwrap_or_else(|| format!("From the {pname} plugin.")));
                    c.help = Some("plugins".into());
                    c.keywords = Some(vec!["plugin".into(), pname.clone()]);
                    if !keys.is_empty() {
                        c.keys = Some(keys);
                    }
                    shell.registry.register_command(c);
                    let (me, pid2, cid) = (Rc::downgrade(self), pid.clone(), def.id.clone());
                    shell.commands.register(&id, Handler::new(move || {
                        if let Some(p) = me.upgrade() {
                            p.run_command(&pid2, &cid);
                        }
                    }));
                    self.note_added(&pid, &id);
                }
                Todo::Exporter { pid, pname, def } => {
                    let id = format!("plugin.{pid}.export.{}", def.id);
                    let mut c = Command::new(&id, &format!("Export {}...", def.label), "Export");
                    c.description = Some(def.description.clone().unwrap_or_else(|| format!("Export with the {pname} plugin.")));
                    c.help = Some("plugin-exports".into());
                    c.keywords = Some(vec!["plugin".into(), "export".into(), pname.clone()]);
                    shell.registry.register_command(c);
                    let (me, pid2, pname2, def2) = (Rc::downgrade(self), pid.clone(), pname.clone(), def.clone());
                    let me2 = Rc::downgrade(self);
                    let pid3 = pid.clone();
                    shell.commands.register(&id, Handler::new(move || {
                        if let Some(p) = me.upgrade() {
                            p.open_export(&pid2, &pname2, &def2);
                        }
                    }).enabled(move || me2.upgrade().is_some_and(|p| p.mgr.borrow().runtimes.contains_key(&pid3))));
                    self.shared.exporters.borrow_mut().push((pid.clone(), pname.clone(), def));
                    self.note_added(&pid, &id);
                }
                Todo::Panel { pid, pname, def } => {
                    let id = format!("plugin.{pid}.panel.{}", def.id);
                    let mut c = Command::new(&id, &format!("Show {}", def.title), "Plugins");
                    c.description = Some(format!("Open the {} panel from the {pname} plugin.", def.title));
                    c.help = Some("plugin-panels".into());
                    c.keywords = Some(vec!["plugin".into(), "panel".into(), pname.clone()]);
                    shell.registry.register_command(c);
                    let (me, full) = (Rc::downgrade(self), format!("plugin.{pid}.{}", def.id));
                    shell.commands.register(&id, Handler::new(move || {
                        if let Some(p) = me.upgrade() {
                            p.toggle_panel(&full);
                        }
                    }));
                    self.note_added(&pid, &id);
                }
            }
        }
    }

    fn note_added(&self, pid: &str, id: &str) {
        let mut a = self.shared.added.borrow_mut();
        let list = a.entry(pid.to_string()).or_default();
        if !list.iter().any(|x| x == id) {
            list.push(id.to_string());
        }
    }

    pub fn toggle_panel(&self, full: &str) {
        if let Some(p) = self.shared.panels.borrow_mut().iter_mut().find(|p| p.full_id == full) {
            p.open = !p.open;
        }
        self.shared.ctx.request_repaint();
    }

    /// Opens a plugin's panel (the first one it has when it has several).
    pub fn open_panel_of(&self, pid: &str) {
        if let Some(p) = self.shared.panels.borrow_mut().iter_mut().find(|p| p.plugin_id == pid) {
            p.open = true;
        }
    }

    /// Draws one of its shapes again from new settings (Properties asks). The answer comes with the next frames.
    pub fn redraw_shape(&self, pid: &str, kind: &str, inst: &str, props: &serde_json::Value, drawing_id: Option<&str>) {
        *self.shared.shape_error.borrow_mut() = None;
        let sent = match self.mgr.borrow_mut().runtimes.get_mut(pid) {
            Some(rt) => rt.redraw_shape(kind, inst, props, drawing_id),
            None => Err("This plugin is turned off.".to_string()),
        };
        match sent {
            Ok(req) => {
                self.redraws.borrow_mut().insert((pid.to_string(), req), inst.to_string());
            }
            Err(e) => *self.shared.shape_error.borrow_mut() = Some((inst.to_string(), e)),
        }
        self.shared.ctx.request_repaint();
    }

    fn redraw_done(&self, pid: &str, req: fl_plugins::runtime::ReqId, r: Result<String, String>) {
        let inst = self.redraws.borrow_mut().remove(&(pid.to_string(), req)).unwrap_or_default();
        if let Err(e) = r {
            *self.shared.shape_error.borrow_mut() = Some((inst, e));
        }
        self.shared.ctx.request_repaint();
    }

    /// Whether a shape is being drawn again right now.
    pub fn redraw_busy(&self) -> bool {
        !self.redraws.borrow().is_empty()
    }

    /// Turns a plugin on (the button in Properties for a shape whose plugin is off).
    pub fn turn_on(&self, pid: &str) {
        self.mgr.borrow_mut().set_enabled(pid, true, &mut *self.host.borrow_mut());
    }

    /// The Plugin shape section is in Properties while some installed plugin may make shapes, so nobody who uses none ever sees it.
    fn sync_section(&self) {
        let wanted = self.mgr.borrow().list.iter().any(|p| p.manifest.permissions.contains(&Permission::Shapes));
        if wanted != self.section_on.get() {
            self.section_on.set(wanted);
            self.section_change.set(Some(wanted));
        }
    }

    /// The window adds or takes away the section when this says so.
    pub fn take_section_change(&self) -> Option<bool> {
        self.section_change.take()
    }

    /// The windows: the question, the plugins' panels, and the Scripts window.
    pub fn show(self: &Rc<Self>, ctx: &egui::Context, shell: &mut Shell) {
        approve::show(self, ctx, shell);
        self.show_export(ctx, shell);
        panels::show(self, ctx, shell);
        self.scripts.show_window(ctx, shell);
    }
}

fn open_folder(dir: &std::path::Path) -> std::io::Result<()> {
    let cmd = if cfg!(target_os = "windows") { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(cmd).arg(dir).spawn().map(|_| ())
}

