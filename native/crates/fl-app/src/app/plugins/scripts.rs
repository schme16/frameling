//! Scripts (`src/scripts/`): a few lines of JavaScript that run in the same engine as plugins, with the same checked changes, and one Undo step
//! for a whole run. A saved script is a command, so it is in the palette and the menus. The panel sits in the drawer along the bottom (or in a
//! wide window of its own); the running, the rules and the words are `fl-plugins`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use egui::{Context, Id, RichText, Ui};
use fl_doc::registry::Command;
use fl_doc::store::{GroupMark, Store};
use fl_plugins::script_run::{Groups, PrintedLine, RunOutcome, ScriptRun};
use fl_plugins::scripts::*;
use serde_json::{json, Value};

use super::hooks::{AppHooks, Shared};
use super::Plugins;
use crate::app::ask::{Kind, ToastOpts};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::commands::Handler;
use crate::app::shell::theme::Palette;
use crate::app::shell::Shell;
use crate::app::timeline::edit::Hub;

#[derive(serde::Deserialize)]
struct Example {
    id: String,
    name: String,
    about: String,
    code: String,
}

#[derive(serde::Deserialize)]
struct ExampleFile {
    blank: String,
    examples: Vec<Example>,
}

static EXAMPLES_JSON: &str = include_str!("../../../../../goldens/plugins/scriptExamples.json");

fn examples() -> ExampleFile {
    serde_json::from_str(EXAMPLES_JSON).unwrap_or(ExampleFile { blank: "console.log('Hello from my script!');\n".into(), examples: Vec::new() })
}

/// The id of the run the remote door starts.
pub const REMOTE_ID: &str = "remote";

fn path(name: &str) -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join(name))
}

/// The store's group, for the run's one Undo step.
struct StoreGroups {
    store: Rc<RefCell<Store>>,
    mark: Option<GroupMark>,
}

impl Groups for StoreGroups {
    fn start(&mut self) {
        if let Ok(mut s) = self.store.try_borrow_mut() {
            self.mark = Some(s.start_group());
        }
    }
    fn end(&mut self, label: &str) -> usize {
        match (self.store.try_borrow_mut(), self.mark.take()) {
            (Ok(mut s), Some(m)) => s.end_group(&m, label),
            _ => 0,
        }
    }
    fn abort(&mut self) -> usize {
        match (self.store.try_borrow_mut(), self.mark.take()) {
            (Ok(mut s), Some(m)) => s.abort_group(m),
            _ => 0,
        }
    }
}

/// What the panel shows about the latest run.
pub struct RunView {
    pub id: String,
    pub name: String,
    pub printed: Vec<PrintedLine>,
    /// None while it is still going.
    pub outcome: Option<RunOutcome>,
}

pub struct Scripts {
    store: Rc<RefCell<Store>>,
    shared: Rc<Shared>,
    hub: Rc<Hub>,
    wake: Arc<dyn Fn() + Send + Sync>,
    pub app: RefCell<Vec<Script>>,
    pub doc: RefCell<Vec<Script>>,
    pub doc_on: Cell<bool>,
    doc_loaded_for: RefCell<String>,
    pub open_id: RefCell<Option<String>>,
    run: RefCell<Option<ScriptRun>>,
    pub last: RefCell<Option<RunView>>,
    /// The script's code as it is being typed (written back when it changes).
    editing: RefCell<Option<(String, String)>>,
    /// The sheet that stops a script from somewhere else.
    look: RefCell<Option<String>>,
    pub in_window: Cell<bool>,
    /// What the registry has a command for now.
    made: RefCell<Vec<String>>,
    want_open: Cell<bool>,
    loaded: Cell<bool>,
    example_pick: Cell<usize>,
    /// How a run the remote door started ended, until the door takes it.
    remote_done: RefCell<Option<RunOutcome>>,
}

impl Scripts {
    pub fn new(store: Rc<RefCell<Store>>, shared: Rc<Shared>, hub: Rc<Hub>, wake: Arc<dyn Fn() + Send + Sync>) -> Scripts {
        Scripts {
            store,
            shared,
            hub,
            wake,
            app: RefCell::new(Vec::new()),
            doc: RefCell::new(Vec::new()),
            doc_on: Cell::new(false),
            doc_loaded_for: RefCell::new(String::new()),
            open_id: RefCell::new(None),
            run: RefCell::new(None),
            last: RefCell::new(None),
            editing: RefCell::new(None),
            look: RefCell::new(None),
            in_window: Cell::new(false),
            made: RefCell::new(Vec::new()),
            want_open: Cell::new(false),
            loaded: Cell::new(false),
            example_pick: Cell::new(0),
            remote_done: RefCell::new(None),
        }
    }

    pub fn running(&self) -> bool {
        self.run.borrow().is_some()
    }

    fn all(&self) -> Vec<Script> {
        let mut v = self.app.borrow().clone();
        v.extend(self.doc.borrow().iter().cloned());
        v
    }

    pub fn find_by_name(&self, name: &str) -> Option<Script> {
        self.all().into_iter().find(|s| s.name == name)
    }

    pub fn find(&self, id: &str) -> Option<Script> {
        self.all().into_iter().find(|s| s.id == id)
    }

    fn can_run(&self, s: &Script) -> bool {
        s.home == Home::App || self.doc_on.get()
    }

    // ------------------------------------------------------------ keeping them

    fn read_app(&self) {
        let list = path("scripts.json").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| sanitize_scripts(&v, Home::App)).unwrap_or_default();
        *self.app.borrow_mut() = list;
    }

    fn write_app(&self) {
        if let Some(p) = path("scripts.json") {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let text = serde_json::to_string_pretty(&pack_scripts(&self.app.borrow(), Home::App)).unwrap_or_default();
            let _ = crate::app::shell::prefs::write_atomic(&p, text.as_bytes());
        }
    }

    /// What `doc.ext.scripts` holds, as scripts. Nothing from a file is taken as reviewed.
    fn read_doc(&self) -> Vec<Script> {
        let st = self.store.borrow();
        let items = st.root_doc().get("ext").and_then(|e| e.get("scripts")).and_then(|s| s.get("items")).cloned().unwrap_or(Value::Null);
        sanitize_scripts(&items, Home::Doc)
    }

    fn write_doc(&self) -> bool {
        let list = self.doc.borrow().clone();
        let Ok(mut st) = self.store.try_borrow_mut() else { return false };
        st.update_quiet(|d| {
            let mut ext = d.doc().get("ext").and_then(Value::as_object).cloned().unwrap_or_default();
            if list.is_empty() {
                ext.shift_remove("scripts");
            } else {
                ext.insert("scripts".into(), json!({ "v": 1, "items": pack_scripts(&list, Home::Doc) }));
            }
            if ext.is_empty() {
                d.put_key(&[], "ext", None);
            } else {
                d.put_key(&[], "ext", Some(Value::Object(ext)));
            }
        })
    }

    fn fingerprint(list: &[Script]) -> String {
        let v: Vec<Value> = list.iter().map(|s| json!([s.id, s.name, s.code])).collect();
        fl_plugins::fingerprint::sha256_hex(serde_json::to_string(&v).unwrap_or_default().as_bytes())
    }

    fn allowed_path() -> Option<std::path::PathBuf> {
        path("scripts-drawings.json")
    }

    fn was_allowed(&self, doc_id: &str, list: &[Script]) -> bool {
        !list.is_empty()
            && Self::allowed_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.get(doc_id).and_then(Value::as_str).map(str::to_string)).as_deref() == Some(&Self::fingerprint(list))
    }

    fn remember_allowed(&self, doc_id: &str, list: &[Script]) {
        let Some(p) = Self::allowed_path() else { return };
        let mut all = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        all.insert(doc_id.to_string(), json!(Self::fingerprint(list)));
        while all.len() > 60 {
            let k = all.keys().next().cloned().unwrap_or_default();
            all.shift_remove(&k);
        }
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
        let _ = crate::app::shell::prefs::write_atomic(&p, Value::Object(all).to_string().as_bytes());
    }

    fn doc_id(&self) -> String {
        self.store.borrow().root_doc().get("id").and_then(Value::as_str).unwrap_or("").to_string()
    }

    /// A drawing was opened: read its scripts. They are off until the person has read them, unless they said yes to exactly these before.
    fn drawing_changed(&self) {
        let id = self.doc_id();
        let found = self.read_doc();
        let on = self.was_allowed(&id, &found);
        *self.doc.borrow_mut() = found;
        self.doc_on.set(on);
        *self.doc_loaded_for.borrow_mut() = id;
    }

    fn allow_drawing(&self) {
        self.doc_on.set(true);
        self.remember_allowed(&self.doc_id(), &self.doc.borrow());
    }

    // ------------------------------------------------------------ changing them

    fn put(&self, next: Vec<Script>, home: Home) -> Result<(), String> {
        match home {
            Home::App => {
                *self.app.borrow_mut() = next;
                self.write_app();
            }
            Home::Doc => {
                let old = std::mem::replace(&mut *self.doc.borrow_mut(), next);
                if !self.write_doc() {
                    *self.doc.borrow_mut() = old;
                    return Err("Close the symbol or tile you are editing first, then save this script into the drawing.".into());
                }
                if self.doc_on.get() {
                    self.remember_allowed(&self.doc_id(), &self.doc.borrow());
                }
            }
        }
        Ok(())
    }

    fn list_of(&self, home: Home) -> Vec<Script> {
        if home == Home::App { self.app.borrow().clone() } else { self.doc.borrow().clone() }
    }

    pub fn create(&self, name: &str, code: &str, home: Home, reviewed: bool) -> Result<Script, String> {
        let all = self.all();
        if all.len() >= MAX_SCRIPTS {
            return Err(format!("That's a lot of scripts (up to {MAX_SCRIPTS}). Delete one you don't use first."));
        }
        let ids: Vec<String> = all.iter().map(|s| s.id.clone()).collect();
        let names: Vec<String> = all.iter().map(|s| s.name.clone()).collect();
        let s = Script { id: new_script_id(&ids), name: unique_name(name, &names), code: fl_plugins::js::slice(code, MAX_CODE), home, reviewed, updated: now_ms() };
        let mut list = self.list_of(home);
        list.push(s.clone());
        self.put(list, home)?;
        // A person who puts a script into a drawing that has none of somebody else's has no reason to be asked about their own.
        if home == Home::Doc && !self.doc_on.get() && self.doc.borrow().len() == 1 {
            self.allow_drawing();
        }
        *self.open_id.borrow_mut() = Some(s.id.clone());
        Ok(s)
    }

    pub fn update(&self, id: &str, name: Option<&str>, code: Option<&str>, reviewed: Option<bool>) {
        let Some(s) = self.find(id) else { return };
        let others: Vec<String> = self.all().iter().filter(|x| x.id != id).map(|x| x.name.clone()).collect();
        let mut n = s.clone();
        if let Some(c) = code {
            n.code = fl_plugins::js::slice(c, MAX_CODE);
        }
        if let Some(nm) = name {
            n.name = unique_name(nm, &others);
        }
        if let Some(r) = reviewed {
            n.reviewed = r;
        }
        n.updated = now_ms();
        let list: Vec<Script> = self.list_of(s.home).into_iter().map(|x| if x.id == id { n.clone() } else { x }).collect();
        let _ = self.put(list, s.home);
    }

    fn delete(&self, id: &str) {
        let Some(s) = self.find(id) else { return };
        let list: Vec<Script> = self.list_of(s.home).into_iter().filter(|x| x.id != id).collect();
        let _ = self.put(list, s.home);
        if self.open_id.borrow().as_deref() == Some(id) {
            *self.open_id.borrow_mut() = None;
        }
    }

    fn move_to(&self, id: &str, home: Home) {
        let Some(s) = self.find(id) else { return };
        if s.home == home {
            return;
        }
        let moved = Script { home, updated: now_ms(), reviewed: if s.home == Home::Doc { false } else { s.reviewed }, ..s.clone() };
        let into_empty = home == Home::Doc && self.doc.borrow().is_empty();
        let mut dest = self.list_of(home);
        dest.push(moved);
        if let Err(e) = self.put(dest, home) {
            self.hub.warn(&e);
            return;
        }
        if into_empty {
            self.allow_drawing();
        }
        let rest: Vec<Script> = self.list_of(s.home).into_iter().filter(|x| x.id != id).collect();
        let _ = self.put(rest, s.home);
    }

    // ------------------------------------------------------------ running

    /// Runs a script the way a person asked: after the look-first sheet when it is somebody else's.
    pub fn run_script(&self, s: &Script) {
        if !self.can_run(s) {
            self.hub.say("This drawing's scripts are off. Open the Scripts panel to read them and turn them on.");
            return;
        }
        if let Some(r) = self.run.borrow().as_ref() {
            self.hub.say(&format!("\"{}\" is still running. Stop it first, or wait for it.", r.name));
            return;
        }
        if s.home == Home::App && !s.reviewed {
            *self.look.borrow_mut() = Some(s.id.clone());
            return;
        }
        self.start(s);
    }

    fn start(&self, s: &Script) {
        *self.last.borrow_mut() = Some(RunView { id: s.id.clone(), name: s.name.clone(), printed: Vec::new(), outcome: None });
        let hooks = AppHooks { pid: plugin_id_of(&s.id), name: s.name.clone(), shared: self.shared.clone() };
        let groups = StoreGroups { store: self.store.clone(), mark: None };
        *self.run.borrow_mut() = Some(ScriptRun::start(s, Box::new(hooks), Box::new(groups), self.wake.clone()));
    }

    /// Runs a script for the remote door: no look-first sheet, no toast, and not shown in the panel. The door takes how it ended with `take_remote`.
    pub fn run_remote(&self, code: &str, name: &str) -> Result<(), String> {
        if let Some(r) = self.run.borrow().as_ref() {
            return Err(format!("\"{}\" is still running.", r.name));
        }
        *self.remote_done.borrow_mut() = None;
        let s = Script { id: REMOTE_ID.into(), name: name.into(), code: code.into(), home: Home::App, reviewed: true, updated: 0.0 };
        let hooks = AppHooks { pid: plugin_id_of(&s.id), name: s.name.clone(), shared: self.shared.clone() };
        let groups = StoreGroups { store: self.store.clone(), mark: None };
        *self.run.borrow_mut() = Some(ScriptRun::start(&s, Box::new(hooks), Box::new(groups), self.wake.clone()));
        Ok(())
    }

    /// How the remote door's script ended, once it has.
    pub fn take_remote(&self) -> Option<RunOutcome> {
        self.remote_done.borrow_mut().take()
    }

    pub fn stop(&self) -> bool {
        match self.run.borrow_mut().as_mut() {
            Some(r) => {
                r.stop();
                true
            }
            None => false,
        }
    }

    fn tell(&self, s: &Script, o: &RunOutcome) {
        if o.ok {
            let msg = if o.changes > 0 { format!("{}: done. Ctrl+Z takes it all back in one step.", s.name) } else { format!("{}: done. It didn't change the drawing.", s.name) };
            self.hub.asks.toast(&msg, ToastOpts { kind: Some(Kind::Success), duration_ms: Some(3500), ..Default::default() });
        } else {
            let at = o.line.map(|l| format!(" (line {l})")).unwrap_or_default();
            let id = s.id.clone();
            let open = Rc::new(self.open_id.clone());
            let _ = (id, open);
            self.hub.asks.toast(&format!("{}{at}: {}", s.name, o.message.clone().unwrap_or_default()), ToastOpts { kind: Some(if o.ended.is_some() { Kind::Warn } else { Kind::Error }), duration_ms: Some(9000), ..Default::default() });
        }
    }

    /// Every frame: moves a run along, keeps the commands in step with the scripts.
    pub fn frame(&self, shell: &mut Shell) {
        if !self.loaded.replace(true) {
            self.read_app();
        }
        if *self.doc_loaded_for.borrow() != self.doc_id() {
            self.drawing_changed();
        }
        if let Some(sid) = PENDING.with(|p| p.borrow_mut().take()) {
            if let Some(s) = self.find(&sid) {
                self.run_script(&s);
            }
        }
        let mut finished: Option<(RunView, RunOutcome)> = None;
        {
            let mut run = self.run.borrow_mut();
            if let Some(r) = run.as_mut() {
                let fresh = r.take_printed();
                let mine = r.id != REMOTE_ID;
                if let Some(v) = self.last.borrow_mut().as_mut().filter(|_| mine) {
                    v.printed.extend(fresh);
                    let n = v.printed.len();
                    if n > 300 {
                        v.printed.drain(0..n - 300);
                    }
                }
                if let Some(o) = r.poll() {
                    let id = r.id.clone();
                    let name = r.name.clone();
                    let printed = o.printed.clone();
                    *run = None;
                    finished = Some((RunView { id, name, printed, outcome: None }, o));
                }
            }
        }
        if let Some((v, o)) = finished {
            if v.id == REMOTE_ID {
                *self.remote_done.borrow_mut() = Some(o);
            } else {
                if let Some(s) = self.find(&v.id) {
                    self.tell(&s, &o);
                }
                *self.last.borrow_mut() = Some(RunView { id: v.id, name: v.name, printed: o.printed.iter().rev().take(300).rev().cloned().collect(), outcome: Some(o) });
            }
        }
        self.sync_commands(shell);
        if self.want_open.replace(false) {
            self.open_panel(shell);
        }
    }

    /// One command for each script that may run (`script.<id>`), none for the others.
    fn sync_commands(&self, shell: &mut Shell) {
        let want: Vec<Script> = self.all().into_iter().filter(|s| self.can_run(s)).collect();
        let mut made = self.made.borrow_mut();
        let key = |s: &Script| format!("{}\u{1}{}\u{1}{}", command_id_of(&s.id), s.name, describe_script(&s.code));
        let have: Vec<String> = made.clone();
        let wanted: Vec<String> = want.iter().map(key).collect();
        if have == wanted {
            return;
        }
        for k in &have {
            let id = k.split('\u{1}').next().unwrap_or("");
            shell.registry.unregister_command(id);
            shell.commands.unregister(id);
        }
        for s in &want {
            let id = command_id_of(&s.id);
            let mut c = Command::new(&id, &s.name, "Scripts");
            let d = describe_script(&s.code);
            c.description = Some(if d.is_empty() { "One of your scripts.".to_string() } else { d });
            c.help = Some("scripts".into());
            c.keywords = Some(vec!["script".into(), "macro".into(), "javascript".into(), "automate".into()]);
            shell.registry.register_command(c);
            let (sid, pend) = (s.id.clone(), self.pending_run_cell());
            shell.commands.register(&id, Handler::new(move || *pend.borrow_mut() = Some(sid.clone())));
        }
        *made = wanted;
    }

    fn pending_run_cell(&self) -> Rc<RefCell<Option<String>>> {
        // The handlers outlive a borrow of `self`, so they leave the script's id where the next frame finds it.
        PENDING.with(|p| p.clone())
    }

    fn open_panel(&self, shell: &mut Shell) {
        self.hub.run_command("view.panel.scripts");
        let _ = shell;
    }

    // ------------------------------------------------------------ the panel

    /// The body of the panel, in the drawer or in the window.
    pub fn ui(&self, ui: &mut Ui, pal: &Palette) {
        let all = self.all();
        let open = self.open_id.borrow().clone().filter(|id| all.iter().any(|s| &s.id == id));
        ui.horizontal(|ui| {
            let shown = open.as_ref().and_then(|id| all.iter().find(|s| &s.id == id)).map(|s| s.name.clone()).unwrap_or_else(|| "Pick a script...".into());
            egui::ComboBox::from_id_salt("scripts-pick").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                for s in &all {
                    let label = if s.home == Home::Doc { format!("{} (in this drawing)", s.name) } else { s.name.clone() };
                    if ui.selectable_label(open.as_deref() == Some(&s.id), label).clicked() {
                        *self.open_id.borrow_mut() = Some(s.id.clone());
                    }
                }
            });
            if ui.button("New").clicked() {
                let ex = examples();
                match self.create("My script", &ex.blank, Home::App, true) {
                    Ok(_) => {}
                    Err(e) => self.hub.warn(&e),
                }
            }
            let ex = examples();
            let cur = self.example_pick.get();
            egui::ComboBox::from_id_salt("scripts-example").selected_text("Start from an example...").width(260.0).show_ui(ui, |ui| {
                for (i, e) in ex.examples.iter().enumerate() {
                    if ui.selectable_label(cur == i + 1, &e.name).on_hover_text(&e.about).clicked() {
                        let _ = e.id.len();
                        if let Err(m) = self.create(&e.name, &e.code, Home::App, true) {
                            self.hub.warn(&m);
                        }
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.in_window.get() { "Put Scripts back in the drawer" } else { "Wide window" };
                if ui.button(label).clicked() {
                    self.in_window.set(!self.in_window.get());
                }
            });
        });
        ui.add_space(6.0);
        let Some(id) = open else {
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.label(RichText::new("Scripts").strong().size(16.0).color(pal.text));
                ui.label(RichText::new("A script is a few lines of JavaScript that change your drawing for you, then keep themselves as a command.").color(pal.faint));
                ui.label(RichText::new("Pick New, or start from an example, then press Run.").color(pal.faint));
            });
            return;
        };
        let Some(script) = all.iter().find(|s| s.id == id).cloned() else { return };
        if script.home == Home::Doc && !self.doc_on.get() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("This drawing's scripts are off.").strong().color(pal.text));
                ui.label(RichText::new("They came inside the file, so read them first. A script can change your drawing and press commands; it has no internet and can't reach your files.").color(pal.faint));
                if ui.button("Turn them on").clicked() {
                    self.allow_drawing();
                }
            });
        } else if script.home == Home::App && !script.reviewed {
            ui.label(RichText::new("This came from somewhere else. Read it before you run it. The first run stops and asks, and you can trust it from there.").color(pal.faint));
        }
        let run_view_id = self.last.borrow().as_ref().map(|v| v.id.clone());
        let running_this = self.run.borrow().as_ref().is_some_and(|r| r.id == script.id);
        let error_line = self.last.borrow().as_ref().filter(|v| v.id == script.id).and_then(|v| v.outcome.as_ref()).and_then(|o| if o.ok { None } else { o.line });
        let mut code = {
            let mut e = self.editing.borrow_mut();
            match e.as_ref() {
                Some((eid, text)) if *eid == script.id => text.clone(),
                _ => {
                    *e = Some((script.id.clone(), script.code.clone()));
                    script.code.clone()
                }
            }
        };
        let mut name = script.name.clone();
        let mut act: Option<&str> = None;
        let avail = ui.available_height();
        ui.horizontal_top(|ui| {
            let left = (ui.available_width() * 0.62).max(300.0);
            ui.vertical(|ui| {
                ui.set_width(left);
                let lines = code.split('\n').count().max(1);
                egui::ScrollArea::vertical().id_salt("scripts-code").max_height((avail - 44.0).max(120.0)).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let mut gutter = String::new();
                        for n in 1..=lines {
                            gutter.push_str(&format!("{n}\n"));
                        }
                        gutter.pop();
                        ui.add(egui::Label::new(RichText::new(gutter).monospace().color(pal.faint)));
                        let resp = ui.add(egui::TextEdit::multiline(&mut code).code_editor().desired_width(left - 40.0).desired_rows(8).lock_focus(true).hint_text("Write what you want to happen, then press Run."));
                        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command) {
                            act = Some("run");
                        }
                    });
                });
                ui.label(RichText::new("Ctrl+Enter runs it. Tab indents; press Esc, then Tab, to leave the box.").small().color(pal.faint));
            });
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Name").color(pal.faint));
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0));
                });
                ui.horizontal(|ui| {
                    if running_this {
                        if ui.add(egui::Button::new(RichText::new("Stop").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(0xb4, 0x3c, 0x3c))).clicked() {
                            act = Some("stop");
                        }
                    } else if ui.add_enabled(self.can_run(&script), egui::Button::new(RichText::new("Run").color(pal.chosen_fg)).fill(pal.chosen_bg)).clicked() {
                        act = Some("run");
                    }
                });
                if self.can_run(&script) {
                    ui.label(RichText::new(format!("\"{}\" is a command now: find it in the command palette (Ctrl+K).", script.name)).small().color(pal.faint));
                }
                let mut home = script.home;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Kept").color(pal.faint));
                    egui::ComboBox::from_id_salt("scripts-home").selected_text(if home == Home::App { "With Frameling (every drawing)" } else { "Inside this drawing (travels with the file)" }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut home, Home::App, "With Frameling (every drawing)");
                        ui.selectable_value(&mut home, Home::Doc, "Inside this drawing (travels with the file)");
                    });
                });
                if home != script.home {
                    act = Some(if home == Home::Doc { "to-doc" } else { "to-app" });
                }
                if script.home == Home::Doc {
                    ui.label(RichText::new("Whoever opens this drawing is asked before its scripts can run.").small().color(pal.faint));
                }
                ui.horizontal(|ui| {
                    if ui.button("Make it a plugin").on_hover_text(format!("Same code, now a plugin called \"{}\". You are asked about its powers first.", plugin_slug(&script.name))).clicked() {
                        act = Some("plugin");
                    }
                    if ui.add(egui::Button::new(RichText::new("Delete").color(egui::Color32::from_rgb(0xd8, 0x5a, 0x5a)))).clicked() {
                        act = Some("delete");
                    }
                });
                ui.add_space(6.0);
                self.output(ui, pal, &script, run_view_id.as_deref());
            });
        });
        let _ = error_line;
        // What was typed is kept as it goes.
        if code != script.code {
            *self.editing.borrow_mut() = Some((script.id.clone(), code.clone()));
            self.update(&script.id, None, Some(&code), None);
        }
        if name != script.name && !name.trim().is_empty() {
            self.update(&script.id, Some(&name), None, None);
        }
        match act {
            Some("run") => {
                if let Some(s) = self.find(&script.id) {
                    self.run_script(&s);
                }
            }
            Some("stop") => {
                self.stop();
            }
            Some("to-doc") => self.move_to(&script.id, Home::Doc),
            Some("to-app") => self.move_to(&script.id, Home::App),
            Some("delete") => self.delete(&script.id),
            Some("plugin") => self.make_plugin(&script),
            _ => {}
        }
    }

    fn output(&self, ui: &mut Ui, pal: &Palette, script: &Script, _last: Option<&str>) {
        let last = self.last.borrow();
        let Some(v) = last.as_ref().filter(|v| v.id == script.id) else {
            ui.label(RichText::new("Press Run and what happens shows up here.").color(pal.faint));
            return;
        };
        match &v.outcome {
            None => {
                ui.label(RichText::new(format!("Running \"{}\"...", v.name)).color(pal.text));
            }
            Some(o) if o.ok => {
                let words = if o.changes > 0 { format!("Done in {} ms. {} change{} made, one step in Undo.", o.ms, o.changes, if o.changes == 1 { "" } else { "s" }) } else { format!("Done in {} ms. It didn't change the drawing.", o.ms) };
                ui.label(RichText::new(words).color(egui::Color32::from_rgb(0x3d, 0x9a, 0x5a)));
            }
            Some(o) => {
                let mut t = String::new();
                if let Some(l) = o.line {
                    t.push_str(&format!("Line {l}: "));
                }
                t.push_str(o.message.as_deref().unwrap_or(""));
                ui.label(RichText::new(t).color(if o.ended.is_some() { egui::Color32::from_rgb(0xc8, 0x8a, 0x2a) } else { egui::Color32::from_rgb(0xd8, 0x5a, 0x5a) }));
            }
        }
        if !v.printed.is_empty() {
            egui::ScrollArea::vertical().id_salt("scripts-printed").max_height(120.0).show(ui, |ui| {
                for l in &v.printed {
                    let c = match l.level.as_str() {
                        "error" => egui::Color32::from_rgb(0xd8, 0x5a, 0x5a),
                        "warn" => egui::Color32::from_rgb(0xc8, 0x8a, 0x2a),
                        _ => pal.text,
                    };
                    ui.label(RichText::new(&l.text).monospace().color(c));
                }
            });
        }
    }

    fn make_plugin(&self, s: &Script) {
        let manifest = script_as_plugin_manifest(&s.name);
        let pkg = fl_plugins::manifest::parse_manifest(&manifest).map(|m| fl_plugins::manifest::PluginPackage { manifest: m, code: wrap_script(&s.name, &s.code), source: None });
        match pkg {
            Ok(pkg) => self.shared.make_plugin.borrow_mut().push(pkg),
            Err(e) => self.hub.warn(&e.0),
        }
    }

    /// The sheet that stops a script from somewhere else, and the Scripts window.
    pub fn show_window(&self, ctx: &Context, shell: &mut Shell) {
        let (pal, look) = (shell.palette().clone(), shell.look());
        if let Some(id) = self.look.borrow().clone() {
            let Some(s) = self.find(&id) else {
                *self.look.borrow_mut() = None;
                return;
            };
            let known = |i: &str| shell.registry.get_command(i).is_some();
            let l = look_at(&s.code, &known);
            let (msg, detail) = look_words(&s.name, &l, &|i| shell.registry.get_command(i).map(|c| c.label.clone()));
            let mut choice: Option<u8> = None;
            let mut cx = crate::app::prefs::widgets::Cx { pal: &pal, look, icons: shell.icons_mut() };
            crate::app::files::ui::raise(ctx, "scripts-look");
            if crate::app::files::ui::backdrop(ctx, &pal, "scripts-look") {
                choice = Some(2);
            }
            crate::app::files::ui::window(ctx, &mut cx, "scripts-look", 460.0, true, |ui, cx| {
                use crate::app::files::ui as u;
                let (pal, look) = (cx.pal.clone(), cx.look);
                egui::Frame::new().inner_margin(egui::Margin::same(22)).show(ui, |ui| {
                    ui.set_width(416.0);
                    u::words(ui, "Look before it runs", 800, 17.0, pal.text, look, 416.0);
                    u::gap(ui, 10.0);
                    u::words(ui, &msg, 700, look.metrics().fs, pal.text, look, 416.0);
                    u::gap(ui, 8.0);
                    u::words(ui, &detail, 400, look.metrics().fs - 1.0, pal.faint, look, 416.0);
                    u::gap(ui, 14.0);
                    ui.horizontal(|ui| {
                        if u::btn(ui, cx, Id::unique("look-once"), "Run it this time", u::Kind::Primary, true) {
                            choice = Some(0);
                        }
                        if u::btn(ui, cx, Id::unique("look-trust"), "I have read it, trust it", u::Kind::Plain, true) {
                            choice = Some(1);
                        }
                        if u::btn(ui, cx, Id::unique("look-cancel"), "Cancel", u::Kind::Quiet, true) {
                            choice = Some(2);
                        }
                    });
                });
            });
            if let Some(c) = choice {
                *self.look.borrow_mut() = None;
                if c < 2 {
                    if c == 1 {
                        self.update(&s.id, None, None, Some(true));
                    }
                    if let Some(s) = self.find(&s.id) {
                        self.start(&s);
                    }
                }
            }
        }
        if self.in_window.get() {
            let mut open = true;
            // Where today's `windowBox` puts it (`place.ts`): near the middle of the work area under the menu bar, and a little
            // further down and across for each window already open, so none lands on another or on the bar.
            let top = look.metrics().bar_h;
            let screen = ctx.content_rect();
            let work = egui::Rect::from_min_max(egui::pos2(screen.left(), screen.top() + top), screen.max);
            let others = self.shared.panels.borrow().iter().filter(|p| p.open).count();
            let b = window_box(work.size(), others);
            let size = egui::vec2(b.2, b.3);
            egui::Window::new(RichText::new("Scripts").strong().color(pal.text))
                .id(Id::unique("scripts-window"))
                .open(&mut open)
                .default_pos(work.min + egui::vec2(b.0, b.1))
                .default_size(size)
                .constrain_to(work)
                .frame(egui::Frame::new().fill(pal.panel).stroke(egui::Stroke::new(1.0, pal.line)).corner_radius(egui::CornerRadius::same(look.metrics().radius as u8)).inner_margin(egui::Margin::same(12)).shadow(pal.shadow.egui()))
                .show(ctx, |ui| self.ui(ui, &pal));
            if !open {
                self.in_window.set(false);
            }
        }
    }
}

thread_local! {
    static PENDING: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// The Scripts panel in the drawer along the bottom.
pub struct ScriptsPanel {
    plugins: Rc<Plugins>,
}

impl ScriptsPanel {
    pub fn new(plugins: Rc<Plugins>) -> ScriptsPanel {
        ScriptsPanel { plugins }
    }
}

impl Panel for ScriptsPanel {
    fn id(&self) -> &str {
        "scripts"
    }
    fn title(&self) -> &str {
        "Scripts"
    }
    fn icon(&self) -> &str {
        "script"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            let s = &self.plugins.scripts;
            if s.in_window.get() {
                ui.label(RichText::new("Scripts are in a window of their own.").color(pal.faint));
                if ui.button("Put Scripts back in the drawer").clicked() {
                    s.in_window.set(false);
                }
            } else {
                s.ui(ui, &pal);
            }
        });
    }
}

/// `scripts.open`, `scripts.window`, `scripts.new` and `scripts.stop`.
pub fn register(p: &Rc<Plugins>, shell: &mut Shell) {
    let me = p.clone();
    shell.commands.register("scripts.open", Handler::new(move || {
        me.scripts.in_window.set(false);
        me.hub.run_command("view.panel.scripts");
    }));
    let me = p.clone();
    shell.commands.register("scripts.window", Handler::new(move || me.scripts.in_window.set(!me.scripts.in_window.get())));
    let me = p.clone();
    shell.commands.register("scripts.new", Handler::new(move || {
        let ex = examples();
        match me.scripts.create("My script", &ex.blank, Home::App, true) {
            Ok(_) => me.hub.run_command("scripts.open"),
            Err(e) => me.hub.warn(&e),
        }
    }));
    let me = p.clone();
    let me2 = p.clone();
    shell.commands.register("scripts.stop", Handler::new(move || {
        me.scripts.stop();
    }).enabled(move || me2.scripts.running()).reason(|| Some("No script is running right now.".into())));
}

/// The size a Scripts window opens at (`WINDOW_SIZE` in `place.ts`).
pub const WINDOW_SIZE: (f32, f32) = (820.0, 440.0);

/// Where a new Scripts window goes in a work area of this size, as (x, y, w, h) from its top left (`windowBox` in `place.ts`): near the
/// middle, clear of the edges and no bigger than the area, then cascaded 28 px for each window already open, kept inside.
pub fn window_box(area: egui::Vec2, open_already: usize) -> (f32, f32, f32, f32) {
    let w = WINDOW_SIZE.0.min((area.x - 80.0).max(380.0));
    let h = WINDOW_SIZE.1.min((area.y - 120.0).max(320.0));
    let step = 28.0 * (open_already % 6) as f32;
    let x = ((area.x - w) / 2.0).round().max(20.0) + step;
    let y = ((area.y - h) / 2.0).round().max(8.0) + step;
    (x.min((area.x - w).max(0.0)), y.min((area.y - h).max(0.0)), w, h)
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn a_new_window_sits_inside_the_work_area_near_the_middle() {
        let (x, y, w, h) = window_box(egui::vec2(1600.0, 964.0), 0);
        assert_eq!((w, h), (820.0, 440.0));
        assert_eq!((x, y), (390.0, 262.0));
    }

    #[test]
    fn a_small_screen_shrinks_it_and_keeps_it_inside() {
        let (x, y, w, h) = window_box(egui::vec2(1280.0, 684.0), 0);
        assert!(x >= 0.0 && y >= 8.0 && x + w <= 1280.0 && y + h <= 684.0);
        let (x, y, w, h) = window_box(egui::vec2(500.0, 400.0), 5);
        assert!(x + w <= 500.0 + 0.5 && y + h <= 400.0 + 0.5 && x >= 0.0 && y >= 0.0);
    }

    #[test]
    fn each_open_window_moves_the_next_one_down_and_across() {
        let a = window_box(egui::vec2(1600.0, 964.0), 0);
        let b = window_box(egui::vec2(1600.0, 964.0), 1);
        assert_eq!((b.0 - a.0, b.1 - a.1), (28.0, 28.0));
    }
}
