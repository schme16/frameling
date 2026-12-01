//! What a plugin's requests do in the app: read the drawing, change it as one step in Undo, say something, add commands and panels, show a guide.
//! Anything that needs the windows or the registries is left in `Shared` for `Plugins::frame` to do between frames.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UpdateOpts};
use fl_plugins::app_rules::AppSet;
use fl_plugins::ops::{apply_checked, OpsCx};
use fl_plugins::runtime::*;
use fl_plugins::wire::Msg;
use serde_json::{json, Value};

use crate::app::ask::{Kind, ToastOpts};
use crate::app::shell::commands::Handler;
use crate::app::timeline::edit::Hub;

/// A panel a plugin added, drawn in a window of its own.
pub struct PanelEntry {
    pub full_id: String,
    pub plugin_id: String,
    pub local_id: String,
    pub title: String,
    pub tree: Value,
    pub open: bool,
}

/// What a plugin asked for that the app does between frames.
pub enum Todo {
    Command { pid: String, pname: String, def: CommandDef },
    Exporter { pid: String, pname: String, def: ExporterDef },
    Panel { pid: String, pname: String, def: PanelDef },
}

pub struct Shared {
    pub store: Rc<RefCell<Store>>,
    pub hub: Rc<Hub>,
    pub todo: RefCell<Vec<Todo>>,
    pub panels: RefCell<Vec<PanelEntry>>,
    /// What each plugin shows on the canvas: by plugin, then `canvas` for its guide or `tool:<id>`.
    pub overlays: RefCell<HashMap<String, HashMap<String, Vec<Value>>>>,
    /// The commands a plugin may press, with their handlers, as they were at the start of this frame.
    pub handlers: RefCell<HashMap<String, Handler>>,
    pub commands: RefCell<Vec<Value>>,
    /// The ids of what each plugin added to the registry, so turning it off takes it away.
    pub added: RefCell<HashMap<String, Vec<String>>>,
    pub tools: RefCell<Vec<(String, ToolDef)>>,
    pub exporters: RefCell<Vec<(String, String, ExporterDef)>>,
    pub removed: RefCell<Vec<String>>,
    /// Plugins made from scripts, waiting for the question about their powers.
    pub make_plugin: RefCell<Vec<fl_plugins::manifest::PluginPackage>>,
    pub diagnostics: Cell<bool>,
    pub ctx: egui::Context,
    /// A file a plugin asked for: left here by the file chooser the app opens (the answer comes next frame).
    pub kinds: ShapeKinds,
}

impl Shared {
    pub fn new(store: Rc<RefCell<Store>>, hub: Rc<Hub>, ctx: egui::Context) -> Rc<Shared> {
        Rc::new(Shared { store, hub, todo: RefCell::new(Vec::new()), panels: RefCell::new(Vec::new()), overlays: RefCell::new(HashMap::new()), handlers: RefCell::new(HashMap::new()), commands: RefCell::new(Vec::new()), added: RefCell::new(HashMap::new()), tools: RefCell::new(Vec::new()), exporters: RefCell::new(Vec::new()), removed: RefCell::new(Vec::new()), make_plugin: RefCell::new(Vec::new()), diagnostics: Cell::new(false), ctx, kinds: crate::app::draw::kinds::kinds() })
    }
}

pub struct AppHooks {
    pub pid: String,
    pub name: String,
    pub shared: Rc<Shared>,
}

fn drawing_id_of(doc: &Value, layer_id: Option<&str>, frame: f64) -> Option<String> {
    let layer = fl_doc::doc::find_layer(doc, layer_id)?;
    let i = fl_doc::doc::cel_at(layer, frame)?;
    layer.get("cels")?.get(i)?.get("drawingId")?.as_str().map(str::to_string)
}

/// Why a plugin cannot change the drawing right now, in plain words, or None.
pub fn cannot_edit(st: &Store) -> Option<&'static str> {
    if st.nested_tag().is_some() || st.doc().get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
        return Some("Close the symbol or tile being edited first, then try again.");
    }
    None
}

impl Hooks for AppHooks {
    fn get_doc(&mut self) -> Msg {
        match self.shared.store.try_borrow() {
            Ok(st) => fl_plugins::docwire::for_plugin(&st.root_doc(), &st.blobs),
            Err(_) => Msg::new(Value::Null),
        }
    }

    fn get_state(&mut self) -> UiSnapshot {
        match self.shared.store.try_borrow() {
            Ok(st) => {
                let ui = st.ui();
                UiSnapshot { frame: ui.frame, active_layer_id: ui.active_layer_id.clone(), selection: ui.selection.clone(), drawing_id: drawing_id_of(st.doc(), ui.active_layer_id.as_deref(), ui.frame) }
            }
            Err(_) => UiSnapshot { frame: 0.0, active_layer_id: None, selection: Vec::new(), drawing_id: None },
        }
    }

    fn edit(&mut self, label: &str, ops: &Value) -> Result<(), String> {
        let mut st = self.shared.store.try_borrow_mut().map_err(|_| "Frameling is busy. Try again.".to_string())?;
        if let Some(why) = cannot_edit(&st) {
            return Err(why.into());
        }
        let mut blobs = st.blobs.clone();
        let mut res: Result<(), String> = Ok(());
        let name = if label.is_empty() { self.name.clone() } else { format!("{}: {label}", self.name) };
        let kinds = &self.shared.kinds;
        st.update(&name, |d| {
            let mut cx = OpsCx { blobs: &mut blobs, kinds };
            res = apply_checked(d, &mut cx, ops);
        }, UpdateOpts::default());
        if res.is_ok() {
            st.blobs = blobs;
        }
        res
    }

    fn notify(&mut self, message: &str, kind: &str) {
        let k = match kind {
            "success" => Kind::Success,
            "warn" => Kind::Warn,
            "error" => Kind::Error,
            _ => Kind::Info,
        };
        self.shared.hub.asks.toast(&format!("{}: {message}", self.name), ToastOpts { kind: Some(k), duration_ms: Some(6000), ..Default::default() });
    }

    fn add_command(&mut self, def: &CommandDef) {
        self.shared.todo.borrow_mut().push(Todo::Command { pid: self.pid.clone(), pname: self.name.clone(), def: def.clone() });
    }

    fn add_exporter(&mut self, def: &ExporterDef) {
        self.shared.todo.borrow_mut().push(Todo::Exporter { pid: self.pid.clone(), pname: self.name.clone(), def: def.clone() });
    }

    fn add_panel(&mut self, def: &PanelDef, ui: &Value) {
        let full = format!("plugin.{}.{}", self.pid, def.id);
        {
            let mut panels = self.shared.panels.borrow_mut();
            match panels.iter_mut().find(|p| p.full_id == full) {
                Some(p) => {
                    p.title = def.title.clone();
                    p.tree = ui.clone();
                }
                None => panels.push(PanelEntry { full_id: full, plugin_id: self.pid.clone(), local_id: def.id.clone(), title: def.title.clone(), tree: ui.clone(), open: false }),
            }
        }
        self.shared.todo.borrow_mut().push(Todo::Panel { pid: self.pid.clone(), pname: self.name.clone(), def: def.clone() });
    }

    fn update_panel(&mut self, id: &str, ui: &Value) {
        let full = format!("plugin.{}.{id}", self.pid);
        if let Some(p) = self.shared.panels.borrow_mut().iter_mut().find(|p| p.full_id == full) {
            p.tree = ui.clone();
        }
        self.shared.ctx.request_repaint();
    }

    fn problem(&mut self, _message: &str, _loading: bool, _line: Option<u32>) {}

    fn add_tool(&mut self, def: &ToolDef) {
        let mut t = self.shared.tools.borrow_mut();
        t.retain(|(p, d)| !(p == &self.pid && d.id == def.id));
        t.push((self.pid.clone(), def.clone()));
    }

    fn set_overlay(&mut self, target: &str, list: Vec<Value>) {
        let mut o = self.shared.overlays.borrow_mut();
        let mine = o.entry(self.pid.clone()).or_default();
        if list.is_empty() {
            mine.remove(target);
        } else {
            mine.insert(target.to_string(), list);
        }
        self.shared.ctx.request_repaint();
    }

    fn pick_file(&mut self, extensions: &[String], title: &str) -> Option<PickedFile> {
        let mut d = rfd::FileDialog::new().set_title(title);
        if !extensions.is_empty() {
            let e: Vec<&str> = extensions.iter().map(String::as_str).collect();
            d = d.add_filter(extensions.join(", "), &e);
        }
        let path = d.pick_file()?;
        let bytes = std::fs::read(&path).ok()?;
        Some(PickedFile { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), bytes })
    }

    fn diagnostics(&mut self) -> bool {
        self.shared.diagnostics.get()
    }

    fn app_commands(&mut self) -> Vec<Value> {
        self.shared.commands.borrow().clone()
    }

    fn app_run(&mut self, id: &str) -> Result<(), String> {
        let h = self.shared.handlers.borrow().get(id).cloned();
        let Some(h) = h else { return Err(format!("Frameling has no command \"{}\" a script can press.", fl_plugins::js::slice(id, 60))) };
        if let Some(en) = &h.enabled {
            if !en() {
                let why = h.reason.as_ref().and_then(|r| r());
                let label = self.shared.commands.borrow().iter().find(|c| c["id"] == id).and_then(|c| c["label"].as_str().map(str::to_string)).unwrap_or_else(|| id.to_string());
                return Err(match why {
                    Some(w) => format!("\"{label}\" can't run right now: {w}"),
                    None => format!("\"{label}\" can't run right now."),
                });
            }
        }
        (h.run)();
        Ok(())
    }

    fn app_set(&mut self, what: &AppSet) -> Result<(), String> {
        let mut st = self.shared.store.try_borrow_mut().map_err(|_| "Frameling is busy. Try again.".to_string())?;
        if let Some(l) = &what.layer_id {
            if fl_doc::doc::find_layer(st.doc(), Some(l)).is_none() {
                return Err(format!("There's no layer \"{}\".", fl_plugins::js::slice(l, 40)));
            }
        }
        let len = st.doc().get("length").and_then(Value::as_f64).unwrap_or(1.0);
        st.set_ui(fl_doc::store::UiPatch { active_layer_id: what.layer_id.clone().map(Some), frame: what.frame.map(|f| f.max(0.0).min(len - 1.0)), selection: what.selection.clone(), ..Default::default() });
        if let Some(c) = &what.color {
            st.set_ui_with(|u| u.color = c.clone());
        }
        if let Some(c) = &what.fill_color {
            st.set_ui_with(|u| u.fill_color = c.clone());
        }
        Ok(())
    }

    fn printed(&mut self, _level: &str, _text: &str) {}
}

/// `{ id, label, category, description, keys, enabled }` for each command a script may press.
pub fn command_infos(registry: &fl_doc::registry::Registry, handlers: &HashMap<String, Handler>) -> Vec<Value> {
    let mut out: Vec<Value> = registry
        .all_commands()
        .iter()
        .filter(|c| fl_plugins::app_rules::is_runnable(&c.id))
        .filter(|c| handlers.contains_key(&c.id))
        .map(|c| {
            let h = &handlers[&c.id];
            json!({ "id": c.id, "label": c.label, "category": c.category, "description": c.description.clone().unwrap_or_default(), "keys": c.keys.clone().unwrap_or_default(), "enabled": h.enabled.as_ref().is_none_or(|e| e()) })
        })
        .collect();
    out.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    out
}

