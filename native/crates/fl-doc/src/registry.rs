//! The registries every feature plugs into (`src/core/registry.ts`): commands, help topics, panels and tools, each as
//! plain data plus a registry with `register`, `get`, `unregister` and `all`, in the order TypeScript's `Map`s give.
//!
//! What stays out, because it is the screen's business and not the document's: a panel's React `component` and a tool's
//! `options` component and `overlay` (they only say here whether there is one: `has_options`, `has_overlay`, and
//! `has_on_key` for the key hook, which takes a browser `KeyboardEvent`). The pointer hooks (`down`, `move`, `up`, `hover`,
//! `cancel`, `leave`) are boxed closures over small stand-ins (`ToolPointer`, the `ToolContext` trait), so a tool can be
//! written now and the canvas fills the context in later.
//!
//! The closures that look at the app (`enabled`, `reason`, `checked`) take the `Store`, which is the app's `State`
//! (document plus view). A command's `run` takes nothing: TypeScript's may return a promise, which nobody waits on.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::jsmap::JsMap;
use crate::owners::Owners;
use crate::store::Store;

// ---------------------------------------------------------------- small helpers for the JSON shape

/// A number the way JSON.stringify writes it: a whole number has no `.0`.
pub fn num(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 { Value::from(n as i64) } else { Value::from(n) }
}

fn put(m: &mut Map<String, Value>, k: &str, v: Option<Value>) {
    if let Some(v) = v {
        m.insert(k.to_string(), v);
    }
}

fn s(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k).and_then(Value::as_str).map(str::to_string)
}

fn list(o: &Map<String, Value>, k: &str) -> Option<Vec<String>> {
    o.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
}

fn strs(v: &Option<Vec<String>>) -> Option<Value> {
    v.as_ref().map(|v| Value::from(v.clone()))
}

fn b(o: &Map<String, Value>, k: &str) -> Option<bool> {
    o.get(k).and_then(Value::as_bool)
}

fn n(o: &Map<String, Value>, k: &str) -> Option<f64> {
    o.get(k).and_then(Value::as_f64)
}

/// JavaScript's `(a.order ?? 50) - (b.order ?? 50)` as a comparator for a stable sort: a difference of nothing (or NaN) keeps order.
fn by_order(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    let d = a.unwrap_or(50.0) - b.unwrap_or(50.0);
    if d < 0.0 {
        std::cmp::Ordering::Less
    } else if d > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

// ---------------------------------------------------------------- commands

pub type StateTest = Box<dyn Fn(&Store) -> bool>;
pub type StateReason = Box<dyn Fn(&Store) -> Option<String>>;

/// Anything a person can do: feeds the palette, menus, shortcuts and tooltips.
pub struct Command {
    /// Stable id, `area.verb`.
    pub id: String,
    pub label: String,
    pub category: String,
    /// Default shortcuts, e.g. `Mod+Z`.
    pub keys: Option<Vec<String>>,
    pub description: Option<String>,
    /// Help topic id for "Learn more".
    pub help: Option<String>,
    pub keywords: Option<Vec<String>>,
    /// Grey out when false.
    pub enabled: Option<StateTest>,
    /// What would turn it on, asked only while `enabled` says no.
    pub reason: Option<StateReason>,
    /// Shows a tick in menus when true.
    pub checked: Option<StateTest>,
    pub run: Box<dyn Fn()>,
    /// Runs even while typing in a text field.
    pub global: Option<bool>,
    pub hidden: Option<bool>,
    /// Only works on these layer kinds (`vector`, `pixel`, `tilemap`, `camera`).
    pub layers: Option<Vec<String>>,
}

impl Command {
    pub fn new(id: &str, label: &str, category: &str) -> Command {
        Command { id: id.into(), label: label.into(), category: category.into(), keys: None, description: None, help: None, keywords: None, enabled: None, reason: None, checked: None, run: Box::new(|| {}), global: None, hidden: None, layers: None }
    }

    /// The plain fields, and whether each closure is there (`hasEnabled`, `hasReason`, `hasChecked`).
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("label".into(), self.label.clone().into());
        m.insert("category".into(), self.category.clone().into());
        put(&mut m, "keys", strs(&self.keys));
        put(&mut m, "description", self.description.clone().map(Value::from));
        put(&mut m, "help", self.help.clone().map(Value::from));
        put(&mut m, "keywords", strs(&self.keywords));
        put(&mut m, "global", self.global.map(Value::from));
        put(&mut m, "hidden", self.hidden.map(Value::from));
        put(&mut m, "layers", strs(&self.layers));
        m.insert("hasEnabled".into(), self.enabled.is_some().into());
        m.insert("hasReason".into(), self.reason.is_some().into());
        m.insert("hasChecked".into(), self.checked.is_some().into());
        Value::Object(m)
    }

    /// Reads `to_json`'s shape back. A closure that was there comes back as a stand-in (always true, no reason).
    pub fn from_json(v: &Value) -> Option<Command> {
        let o = v.as_object()?;
        let mut c = Command::new(o.get("id")?.as_str()?, o.get("label")?.as_str()?, o.get("category")?.as_str()?);
        c.keys = list(o, "keys");
        c.description = s(o, "description");
        c.help = s(o, "help");
        c.keywords = list(o, "keywords");
        c.global = b(o, "global");
        c.hidden = b(o, "hidden");
        c.layers = list(o, "layers");
        if b(o, "hasEnabled") == Some(true) {
            c.enabled = Some(Box::new(|_| true));
        }
        if b(o, "hasReason") == Some(true) {
            c.reason = Some(Box::new(|_| None));
        }
        if b(o, "hasChecked") == Some(true) {
            c.checked = Some(Box::new(|_| true));
        }
        Some(c)
    }
}

// ---------------------------------------------------------------- help

/// An in-app help topic. Plain fields only, so they read straight from JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct HelpTopic {
    pub id: String,
    pub title: String,
    /// One or two plain sentences.
    pub summary: String,
    /// Markdown. Left out on the built-in topics, whose words are set with `set_help_bodies`; read it with `help_body`.
    pub body: Option<String>,
    /// Where it sits in the help contents.
    pub section: String,
    pub keywords: Option<Vec<String>>,
    /// The base name of a picture or video under public/help/.
    pub media: Option<String>,
    /// Place in its section's list, lower first (missing = 50, then by title).
    pub order: Option<f64>,
}

impl HelpTopic {
    pub fn new(id: &str, title: &str, summary: &str, section: &str) -> HelpTopic {
        HelpTopic { id: id.into(), title: title.into(), summary: summary.into(), body: None, section: section.into(), keywords: None, media: None, order: None }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("title".into(), self.title.clone().into());
        m.insert("summary".into(), self.summary.clone().into());
        put(&mut m, "body", self.body.clone().map(Value::from));
        m.insert("section".into(), self.section.clone().into());
        put(&mut m, "keywords", strs(&self.keywords));
        put(&mut m, "media", self.media.clone().map(Value::from));
        put(&mut m, "order", self.order.map(num));
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Option<HelpTopic> {
        let o = v.as_object()?;
        let mut t = HelpTopic::new(o.get("id")?.as_str()?, o.get("title")?.as_str()?, o.get("summary")?.as_str()?, o.get("section")?.as_str()?);
        t.body = s(o, "body");
        t.keywords = list(o, "keywords");
        t.media = s(o, "media");
        t.order = n(o, "order");
        Some(t)
    }
}

// ---------------------------------------------------------------- panels

pub const ZONES: [&str; 4] = ["left", "right", "bottom", "top"];

/// A dockable panel. The panel's React component is the screen's: there is no field for it here.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelDef {
    pub id: String,
    pub title: String,
    pub command_label: Option<String>,
    pub icon: String,
    /// Where it docks in the default workspace: `left`, `right`, `bottom` or `top`.
    pub zone: String,
    /// Order within that zone (lower first; missing counts as 50).
    pub order: Option<f64>,
    pub starts_away: Option<bool>,
    pub help: Option<String>,
}

impl PanelDef {
    pub fn new(id: &str, title: &str, icon: &str, zone: &str) -> PanelDef {
        PanelDef { id: id.into(), title: title.into(), command_label: None, icon: icon.into(), zone: zone.into(), order: None, starts_away: None, help: None }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("title".into(), self.title.clone().into());
        put(&mut m, "commandLabel", self.command_label.clone().map(Value::from));
        m.insert("icon".into(), self.icon.clone().into());
        m.insert("zone".into(), self.zone.clone().into());
        put(&mut m, "order", self.order.map(num));
        put(&mut m, "startsAway", self.starts_away.map(Value::from));
        put(&mut m, "help", self.help.clone().map(Value::from));
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Option<PanelDef> {
        let o = v.as_object()?;
        let mut p = PanelDef::new(o.get("id")?.as_str()?, o.get("title")?.as_str()?, o.get("icon")?.as_str()?, o.get("zone")?.as_str()?);
        p.command_label = s(o, "commandLabel");
        p.order = n(o, "order");
        p.starts_away = b(o, "startsAway");
        p.help = s(o, "help");
        Some(p)
    }
}

// ---------------------------------------------------------------- tools

/// A pointer event on the canvas, already in document coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolPointer {
    pub x: f64,
    pub y: f64,
    /// 0 to 1. 0.5 for devices without pressure.
    pub pressure: f64,
    pub has_pressure: bool,
    pub shift: bool,
    pub alt: bool,
    pub r#mod: bool,
    pub button: i32,
    pub pointer_type: String,
    /// Milliseconds, for velocity.
    pub time: f64,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    pub twist: Option<f64>,
}

/// What a tool gets from the canvas. A placeholder for now: the canvas will implement it.
pub trait ToolContext {
    /// Screen pixels per document pixel.
    fn zoom(&self) -> f64;
    /// Ask the canvas to redraw the overlay.
    fn request_overlay(&mut self);
    /// Show a short friendly message near the cursor or as a toast.
    fn hint(&mut self, message: &str);
}

pub type PointerHook = Box<dyn Fn(&ToolPointer, &mut dyn ToolContext)>;
pub type ContextHook = Box<dyn Fn(&mut dyn ToolContext)>;

pub struct Tool {
    pub id: String,
    pub label: String,
    pub command_label: Option<String>,
    pub icon: String,
    /// Default shortcut (a single key like `b`, or `Shift+K`).
    pub key: Option<String>,
    /// Which layer kinds it works on.
    pub layers: Vec<String>,
    /// Toolbar order (lower first; missing counts as 50).
    pub order: Option<f64>,
    pub group: Option<String>,
    pub group_at: Option<f64>,
    pub stack: Option<String>,
    pub slot: Option<String>,
    pub help: Option<String>,
    /// Left off the tool rail, menus and keyboard list.
    pub railless: Option<bool>,
    pub cursor: Option<String>,
    pub hover_drag: Option<bool>,
    /// Placeholders for the parts that are the screen's: the options component, the live overlay, the key hook.
    pub has_options: bool,
    pub has_overlay: bool,
    pub has_on_key: bool,
    pub down: Option<PointerHook>,
    pub r#move: Option<PointerHook>,
    pub up: Option<PointerHook>,
    pub hover: Option<PointerHook>,
    pub cancel: Option<ContextHook>,
    pub leave: Option<ContextHook>,
}

impl Tool {
    pub fn new(id: &str, label: &str, icon: &str, layers: &[&str]) -> Tool {
        Tool {
            id: id.into(), label: label.into(), command_label: None, icon: icon.into(), key: None, layers: layers.iter().map(|l| l.to_string()).collect(), order: None, group: None, group_at: None, stack: None, slot: None, help: None, railless: None, cursor: None,
            hover_drag: None, has_options: false, has_overlay: false, has_on_key: false, down: None, r#move: None, up: None, hover: None, cancel: None, leave: None,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("label".into(), self.label.clone().into());
        put(&mut m, "commandLabel", self.command_label.clone().map(Value::from));
        m.insert("icon".into(), self.icon.clone().into());
        put(&mut m, "key", self.key.clone().map(Value::from));
        m.insert("layers".into(), Value::from(self.layers.clone()));
        put(&mut m, "order", self.order.map(num));
        put(&mut m, "group", self.group.clone().map(Value::from));
        put(&mut m, "groupAt", self.group_at.map(num));
        put(&mut m, "stack", self.stack.clone().map(Value::from));
        put(&mut m, "slot", self.slot.clone().map(Value::from));
        put(&mut m, "help", self.help.clone().map(Value::from));
        put(&mut m, "railless", self.railless.map(Value::from));
        put(&mut m, "cursor", self.cursor.clone().map(Value::from));
        put(&mut m, "hoverDrag", self.hover_drag.map(Value::from));
        m.insert("hasOptions".into(), self.has_options.into());
        m.insert("hasDown".into(), self.down.is_some().into());
        m.insert("hasMove".into(), self.r#move.is_some().into());
        m.insert("hasUp".into(), self.up.is_some().into());
        m.insert("hasHover".into(), self.hover.is_some().into());
        m.insert("hasCancel".into(), self.cancel.is_some().into());
        m.insert("hasOverlay".into(), self.has_overlay.into());
        m.insert("hasOnKey".into(), self.has_on_key.into());
        m.insert("hasLeave".into(), self.leave.is_some().into());
        Value::Object(m)
    }

    /// Reads `to_json`'s shape back. A hook that was there comes back as one that does nothing.
    pub fn from_json(v: &Value) -> Option<Tool> {
        let o = v.as_object()?;
        let layers: Vec<&str> = o.get("layers")?.as_array()?.iter().filter_map(Value::as_str).collect();
        let mut t = Tool::new(o.get("id")?.as_str()?, o.get("label")?.as_str()?, o.get("icon")?.as_str()?, &layers);
        t.command_label = s(o, "commandLabel");
        t.key = s(o, "key");
        t.order = n(o, "order");
        t.group = s(o, "group");
        t.group_at = n(o, "groupAt");
        t.stack = s(o, "stack");
        t.slot = s(o, "slot");
        t.help = s(o, "help");
        t.railless = b(o, "railless");
        t.cursor = s(o, "cursor");
        t.hover_drag = b(o, "hoverDrag");
        t.has_options = b(o, "hasOptions") == Some(true);
        t.has_overlay = b(o, "hasOverlay") == Some(true);
        t.has_on_key = b(o, "hasOnKey") == Some(true);
        let pointer = |k: &str| if b(o, k) == Some(true) { Some(Box::new(|_: &ToolPointer, _: &mut dyn ToolContext| {}) as PointerHook) } else { None };
        let context = |k: &str| if b(o, k) == Some(true) { Some(Box::new(|_: &mut dyn ToolContext| {}) as ContextHook) } else { None };
        t.down = pointer("hasDown");
        t.r#move = pointer("hasMove");
        t.up = pointer("hasUp");
        t.hover = pointer("hasHover");
        t.cancel = context("hasCancel");
        t.leave = context("hasLeave");
        Some(t)
    }
}

// ---------------------------------------------------------------- the registries

#[derive(Default)]
struct Bodies {
    map: HashMap<String, String>,
    loaded: bool,
    listeners: Vec<(u64, Rc<dyn Fn()>)>,
    next: u64,
}

/// Which `on_help_bodies` listener to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodiesListener(u64);

type Map1<T> = Rc<RefCell<JsMap<Rc<T>>>>;

/// All four registries. Clones share the same books. Registering inside `owners.with_owner(..)` hands the way to take the
/// thing away to `owners`, so `owners.remove_owned(..)` removes exactly what that feature added.
#[derive(Clone)]
pub struct Registry {
    owners: Owners,
    commands: Map1<Command>,
    topics: Map1<HelpTopic>,
    panels: Map1<PanelDef>,
    tools: Map1<Tool>,
    bodies: Rc<RefCell<Bodies>>,
}

/// Adds to a map and hands `owners` the undo: take it away again, unless something else has since taken its place.
fn add<T: 'static>(owners: &Owners, map: &Map1<T>, id: &str, item: T) -> Rc<T> {
    let item = Rc::new(item);
    map.borrow_mut().set(id, item.clone());
    let (map, id, mine) = (map.clone(), id.to_string(), item.clone());
    owners.owned_undo(move || {
        let same = map.borrow().get(&id).is_some_and(|c| Rc::ptr_eq(c, &mine));
        if same {
            map.borrow_mut().delete(&id);
        }
    });
    item
}

impl Registry {
    pub fn new(owners: Owners) -> Registry {
        Registry { owners, commands: Default::default(), topics: Default::default(), panels: Default::default(), tools: Default::default(), bodies: Default::default() }
    }

    pub fn owners(&self) -> &Owners {
        &self.owners
    }

    // commands

    pub fn register_command(&self, c: Command) -> Rc<Command> {
        let id = c.id.clone();
        add(&self.owners, &self.commands, &id, c)
    }
    pub fn register_commands(&self, list: Vec<Command>) {
        for c in list {
            self.register_command(c);
        }
    }
    pub fn get_command(&self, id: &str) -> Option<Rc<Command>> {
        self.commands.borrow().get(id).cloned()
    }
    /// Takes a command away again (a plugin turned off).
    pub fn unregister_command(&self, id: &str) {
        self.commands.borrow_mut().delete(id);
    }
    pub fn all_commands(&self) -> Vec<Rc<Command>> {
        self.commands.borrow().values().cloned().collect()
    }

    // help

    pub fn register_help(&self, t: HelpTopic) -> Rc<HelpTopic> {
        let id = t.id.clone();
        add(&self.owners, &self.topics, &id, t)
    }
    pub fn register_help_topics(&self, list: Vec<HelpTopic>) {
        for t in list {
            self.register_help(t);
        }
    }
    pub fn get_help(&self, id: &str) -> Option<Rc<HelpTopic>> {
        self.topics.borrow().get(id).cloned()
    }
    pub fn all_help(&self) -> Vec<Rc<HelpTopic>> {
        self.topics.borrow().values().cloned().collect()
    }

    /// A topic's words: the ones it carries itself, else the loaded ones, else an empty string while they are still to come.
    pub fn help_body(&self, t: &HelpTopic) -> String {
        t.body.clone().unwrap_or_else(|| self.bodies.borrow().map.get(&t.id).cloned().unwrap_or_default())
    }
    /// True once the words of the built-in topics are in.
    pub fn help_bodies_loaded(&self) -> bool {
        self.bodies.borrow().loaded
    }
    /// Sets the words of the built-in topics, once (TypeScript's `loadHelpBodies`, which fetches them and tells the listeners).
    /// A second call changes nothing and says false.
    pub fn set_help_bodies(&self, words: HashMap<String, String>) -> bool {
        if self.bodies.borrow().loaded {
            return false;
        }
        let listeners: Vec<Rc<dyn Fn()>> = {
            let mut b = self.bodies.borrow_mut();
            b.map = words;
            b.loaded = true;
            b.listeners.iter().map(|(_, f)| f.clone()).collect()
        };
        for f in listeners {
            f();
        }
        true
    }
    /// Told when the words arrive (for a view that waited on them).
    pub fn on_help_bodies(&self, f: impl Fn() + 'static) -> BodiesListener {
        let mut b = self.bodies.borrow_mut();
        b.next += 1;
        let id = b.next;
        b.listeners.push((id, Rc::new(f)));
        BodiesListener(id)
    }
    pub fn off_help_bodies(&self, l: BodiesListener) {
        self.bodies.borrow_mut().listeners.retain(|(id, _)| *id != l.0);
    }

    // panels

    pub fn register_panel(&self, p: PanelDef) -> Rc<PanelDef> {
        let id = p.id.clone();
        add(&self.owners, &self.panels, &id, p)
    }
    pub fn get_panel(&self, id: &str) -> Option<Rc<PanelDef>> {
        self.panels.borrow().get(id).cloned()
    }
    /// Takes a panel away again (a plugin turned off).
    pub fn unregister_panel(&self, id: &str) {
        self.panels.borrow_mut().delete(id);
    }
    /// By `order` (missing counts as 50); panels with the same order stay in the order they were registered.
    pub fn all_panels(&self) -> Vec<Rc<PanelDef>> {
        let mut v: Vec<Rc<PanelDef>> = self.panels.borrow().values().cloned().collect();
        v.sort_by(|a, b| by_order(a.order, b.order));
        v
    }

    // tools

    pub fn register_tool(&self, t: Tool) -> Rc<Tool> {
        let id = t.id.clone();
        add(&self.owners, &self.tools, &id, t)
    }
    /// Takes a tool away again (its feature turned off).
    pub fn unregister_tool(&self, id: &str) {
        self.tools.borrow_mut().delete(id);
    }
    /// Any tool, rail or not.
    pub fn get_tool(&self, id: &str) -> Option<Rc<Tool>> {
        self.tools.borrow().get(id).cloned()
    }
    /// The tools on the rail (not `railless`), by `order` (missing counts as 50), ties in registration order.
    pub fn all_tools(&self) -> Vec<Rc<Tool>> {
        let mut v: Vec<Rc<Tool>> = self.tools.borrow().values().filter(|t| t.railless != Some(true)).cloned().collect();
        v.sort_by(|a, b| by_order(a.order, b.order));
        v
    }
}
