//! The brush library (`src/brushes/`): the brushes that come with Frameling, the ones you keep, the picker, favourites, and the commands to
//! pick, save, update, rename, delete, step through, share and take apart a brush. The rules are `fl_doc::brush_library`, held to today's.
//!
//! A brush has two halves: a vector one for vector layers (`ui.brush`) and a pixel one for pixel layers (the pixel brush in the tool
//! options). A starter that comes in a pair has both; one that doesn't is only for its own kind of layer, and says so on the other.
//! Saving brushes made on a pixel layer keeps the pixel brush (the dab); soft paint and chalk starters can be picked but not kept yet.

pub mod card;
pub mod commands;
pub mod picker;

use crate::app::ask::{Action, Queue, ToastOpts};
use crate::app::draw::dab::starters as pixel_starters;
use crate::app::tool_options::ToolState;
use fl_doc::brush_library as lib;
use fl_doc::jv::{list, s};
use fl_doc::store::{Store, UiPatch};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

static VECTOR_STARTERS: &str = include_str!("../../../../../goldens/commands2/starters.json");

/// Which kind of layer a brush is being used on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Vector,
    Pixel,
}

/// One brush in the list: a starter or one of yours.
#[derive(Clone, Debug)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub group: String,
    pub builtin: bool,
    /// The brush for vector layers, when there is one.
    pub vector: Option<Value>,
    /// The pixel half: a pixel starter's id, or a pixel brush spec of your own.
    pub pixel: Option<Half>,
}

#[derive(Clone, Debug)]
pub enum Half {
    Starter(String),
    Spec(Value),
}

/// What the brushes need to remember: yours, which is picked, the stars and the ones you used lately.
#[derive(Default)]
struct Memory {
    mine: Vec<Value>,
    picked: Option<String>,
    favourites: Vec<String>,
    recent: Vec<String>,
}

pub struct Library {
    store: Rc<RefCell<Store>>,
    tools: Rc<RefCell<ToolState>>,
    pub asks: Queue,
    file: Option<PathBuf>,
    mem: RefCell<Memory>,
    starters: Vec<Listed>,
    starter_names: Vec<String>,
    pub card: RefCell<card::Card>,
    pub picker: RefCell<picker::State>,
    pub ctx: egui::Context,
}

const RECENT_KEPT: usize = 8;

fn starters_list() -> (Vec<Listed>, Vec<String>) {
    let v: Value = serde_json::from_str(VECTOR_STARTERS).expect("the vector starters read");
    let pairs: Vec<(String, String)> = v["pairs"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_str()?.to_string()))).collect();
    let px = pixel_starters::all();
    let mut out: Vec<Listed> = Vec::new();
    for st in v["starters"].as_array().into_iter().flatten() {
        let id = s(st, "id").unwrap_or("").to_string();
        let pair = pairs.iter().find(|(vid, _)| *vid == id).map(|(_, p)| p.clone()).filter(|p| px.list.iter().any(|x| x.id == *p));
        out.push(Listed { id, name: s(st, "name").unwrap_or("").into(), group: s(st, "group").unwrap_or(lib::STARTERS_GROUP).into(), builtin: true, vector: Some(st["brush"].clone()), pixel: pair.map(Half::Starter) });
    }
    for p in &px.list {
        if pairs.iter().any(|(_, pid)| *pid == p.id) {
            continue;
        }
        out.push(Listed { id: p.id.clone(), name: p.name.clone(), group: p.group.clone(), builtin: true, vector: None, pixel: Some(Half::Starter(p.id.clone())) });
    }
    // The names every starter has, merged away or not: yours can't take them.
    let mut names: Vec<String> = v["starters"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str().map(String::from)).collect();
    names.extend(px.list.iter().map(|p| p.name.clone()));
    (out, names)
}

/// The groups the starters sit in, in the order the picker lists them: the vector ones, then the pixel ones that are not already there.
pub fn starter_groups() -> Vec<String> {
    let v: Value = serde_json::from_str(VECTOR_STARTERS).expect("the vector starters read");
    let mut g: Vec<String> = v["groups"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    for p in &pixel_starters::all().groups {
        if !g.contains(p) {
            g.push(p.clone());
        }
    }
    g
}

impl Library {
    pub fn new(store: Rc<RefCell<Store>>, tools: Rc<RefCell<ToolState>>, asks: Queue, ctx: egui::Context) -> Rc<Library> {
        let file = crate::app::shell::prefs::config_dir().map(|d| d.join("brushes.json"));
        let (starters, starter_names) = starters_list();
        let raw = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        let strs = |k: &str| -> Vec<String> { raw[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
        let mem = Memory { mine: lib::sanitize_list(&raw["presets"], &starter_names), picked: raw["picked"].as_str().map(String::from), favourites: strs("favourites"), recent: strs("recent") };
        Rc::new(Library { store, tools, asks, file, mem: RefCell::new(mem), starters, starter_names, card: Default::default(), picker: Default::default(), ctx })
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        let m = self.mem.borrow();
        let v = json!({"presets": m.mine, "picked": m.picked, "favourites": m.favourites, "recent": m.recent});
        crate::app::shell::prefs::write_atomic(f, serde_json::to_string(&v).unwrap_or_default().as_bytes());
    }

    fn say(&self, m: &str) {
        self.asks.toast(m, ToastOpts::default());
    }

    pub fn side(&self) -> Side {
        let Ok(st) = self.store.try_borrow() else { return Side::Vector };
        let l = fl_doc::doc::find_layer(st.doc(), st.ui().active_layer_id.as_deref()).or_else(|| list(st.doc(), "layers").last());
        if l.is_some_and(|l| s(l, "kind") == Some("pixel")) {
            Side::Pixel
        } else {
            Side::Vector
        }
    }

    /// Every brush, starters first, then yours.
    pub fn every(&self) -> Vec<Listed> {
        let mut all = self.starters.clone();
        for p in &self.mem.borrow().mine {
            all.push(own_listed(p));
        }
        all
    }

    pub fn find(&self, id: &str) -> Option<Listed> {
        self.every().into_iter().find(|p| p.id == id)
    }

    pub fn picked(&self) -> Option<String> {
        self.mem.borrow().picked.clone()
    }

    pub fn favourites(&self) -> Vec<String> {
        self.mem.borrow().favourites.clone()
    }

    pub fn recent(&self) -> Vec<String> {
        self.mem.borrow().recent.clone()
    }

    fn set_picked(&self, id: Option<String>) {
        self.mem.borrow_mut().picked = id;
        self.save();
    }

    fn note_recent(&self, id: &str) {
        {
            let mut m = self.mem.borrow_mut();
            if m.recent.first().map(String::as_str) == Some(id) {
                return;
            }
            m.recent.retain(|x| x != id);
            m.recent.insert(0, id.to_string());
            m.recent.truncate(RECENT_KEPT);
        }
        self.save();
    }

    fn ui_brush(&self) -> Value {
        self.store.try_borrow().map(|s| serde_json::to_value(&s.ui().brush).unwrap_or(Value::Null)).unwrap_or(Value::Null)
    }

    fn pixel_brush(&self) -> Value {
        self.tools.try_borrow().map(|t| t.brush.clone()).unwrap_or(Value::Null)
    }

    /// The lit brush for this kind of layer: which one is in use and whether it has been changed since.
    pub fn state(&self, side: Side) -> (Option<String>, bool) {
        let all = self.every();
        let picked = self.picked().and_then(|id| all.iter().find(|p| p.id == id).cloned());
        match side {
            Side::Vector => {
                let live = typed(&self.ui_brush());
                if let Some(p) = picked.filter(|p| p.vector.is_some()) {
                    return (Some(p.id.clone()), !lib::same_brush(&typed(p.vector.as_ref().unwrap()), &live));
                }
                (all.iter().find(|p| p.vector.as_ref().is_some_and(|v| lib::same_brush(&typed(v), &live))).map(|p| p.id.clone()), false)
            }
            Side::Pixel => {
                let live = self.pixel_brush();
                let same = |p: &Listed| half_dab(p).is_some_and(|d| crate::app::tool_options::state::brush_value(&d, &live) == live);
                if let Some(p) = picked.filter(|p| p.pixel.is_some()) {
                    return (Some(p.id.clone()), !same(&p));
                }
                (all.iter().find(|p| same(p)).map(|p| p.id.clone()), false)
            }
        }
    }

    /// The saved brush of yours that is lit, if one is (starters can't be changed).
    pub fn active_own(&self) -> Option<Value> {
        let (id, _) = self.state(self.side());
        let id = id?;
        self.mem.borrow().mine.iter().find(|p| lib::id_of(p) == id).cloned()
    }

    // ---------------------------------------------------------------- picking

    /// Puts one half of a brush in the settings that kind of layer draws with. False when the brush has none for this kind.
    fn put_half(&self, p: &Listed, side: Side) -> bool {
        match side {
            Side::Vector => {
                let Some(v) = &p.vector else { return false };
                let b = typed_opt(v);
                let Some(b) = b else { return false };
                if let Ok(mut st) = self.store.try_borrow_mut() {
                    st.set_ui_with(|ui| ui.brush = b);
                    if st.ui().tool != "brush" {
                        st.set_ui(UiPatch { tool: Some("brush".into()), ..Default::default() });
                    }
                }
                true
            }
            Side::Pixel => match &p.pixel {
                Some(Half::Starter(id)) => {
                    let Some(st) = pixel_starters::all().list.iter().find(|x| x.id == *id) else { return false };
                    let tool = self.tools.try_borrow_mut().ok().and_then(|mut t| t.use_starter(st));
                    let tool = tool.unwrap_or(pixel_starters_tool());
                    if let Ok(mut s) = self.store.try_borrow_mut() {
                        s.set_ui(UiPatch { tool: Some(tool.to_string()), ..Default::default() });
                    }
                    true
                }
                Some(Half::Spec(spec)) if spec["kind"] == "dab" => {
                    if let Ok(mut t) = self.tools.try_borrow_mut() {
                        t.set_brush(spec["dab"].clone());
                    }
                    if let Ok(mut s) = self.store.try_borrow_mut() {
                        s.set_ui(UiPatch { tool: Some(crate::app::draw::dab::TOOL_ID.to_string()), ..Default::default() });
                    }
                    true
                }
                _ => false,
            },
        }
    }

    /// Uses a brush: its half for the kind of layer you are on goes to the brush in use. Says why when it has none.
    pub fn pick(&self, id: &str) -> bool {
        let id = canonical(id, &self.starters);
        let Some(p) = self.find(&id) else { return false };
        let side = self.side();
        if !self.put_half(&p, side) {
            self.say(&match side {
                Side::Vector => format!("{} is a pixel brush, so it needs a pixel layer. Pick one in the timeline first.", p.name),
                Side::Pixel => format!("{} is a brush for vector layers and has no pixel version yet. Pick a vector layer, or a pixel brush.", p.name),
            });
            return false;
        }
        self.set_picked(Some(p.id.clone()));
        self.note_recent(&p.id);
        true
    }

    /// Moves to the next (or previous) brush in the list.
    pub fn step(&self, by: i64) {
        let side = self.side();
        let all: Vec<Listed> = self.every();
        let ids: Vec<String> = all.iter().map(|p| p.id.clone()).collect();
        let (active, _) = self.state(side);
        if let Some(i) = lib::step_index(&ids, active.as_deref(), by) {
            if self.pick(&ids[i]) {
                self.asks.toast(&all[i].name, ToastOpts { duration_ms: Some(1400), ..Default::default() });
            }
        }
    }

    pub fn toggle_favourite(&self) -> bool {
        let (id, _) = self.state(self.side());
        let Some(id) = id.and_then(|i| self.find(&i)) else {
            self.asks.toast("Pick or save a brush first, then star it.", ToastOpts { kind: Some(crate::app::ask::Kind::Warn), ..Default::default() });
            return false;
        };
        let on = {
            let mut m = self.mem.borrow_mut();
            if let Some(at) = m.favourites.iter().position(|x| *x == id.id) {
                m.favourites.remove(at);
                false
            } else {
                m.favourites.push(id.id.clone());
                true
            }
        };
        self.save();
        self.asks.toast(&if on { format!("\"{}\" is in your Favourites.", id.name) } else { format!("\"{}\" is out of your Favourites.", id.name) }, ToastOpts { duration_ms: Some(1600), ..Default::default() });
        on
    }

    // ---------------------------------------------------------------- yours

    fn new_id(&self) -> String {
        fl_doc::doc::uid("b")
    }

    /// Saves the brush in use under a name. Returns the name it was saved as.
    pub fn save_as(&self, name: &str, group: Option<&str>) -> Option<String> {
        let side = self.side();
        let r = {
            let m = self.mem.borrow();
            match side {
                Side::Vector => lib::save_preset(&m.mine, &self.starter_names, name, &self.ui_brush(), &self.new_id(), group),
                Side::Pixel => lib::save_pixel_preset(&m.mine, &self.starter_names, name, &json!({"kind": "dab", "dab": self.pixel_brush()}), &self.new_id(), group),
            }
        };
        let Some(r) = r else {
            self.asks.toast(&if name.trim().is_empty() { "Give the brush a name first.".to_string() } else { format!("You have {} saved brushes already. Delete one to make room.", lib::MAX_PRESETS) }, ToastOpts { kind: Some(crate::app::ask::Kind::Warn), ..Default::default() });
            return None;
        };
        let (pname, pid) = (lib::name_of(&r.preset).to_string(), lib::id_of(&r.preset).to_string());
        self.mem.borrow_mut().mine = r.list;
        self.set_picked(Some(pid.clone()));
        self.note_recent(&pid);
        self.asks.toast(&if r.replaced { format!("Updated \"{pname}\" with this brush.") } else { format!("Saved \"{pname}\". Find it in the brush picker, under the preview.") }, ToastOpts { kind: Some(crate::app::ask::Kind::Success), ..Default::default() });
        Some(pname)
    }

    /// Puts the brush in use into the lit saved brush.
    pub fn update_active(&self) -> bool {
        let Some(own) = self.active_own() else { return false };
        let id = lib::id_of(&own).to_string();
        let next = {
            let m = self.mem.borrow();
            match self.side() {
                Side::Vector => lib::update_preset(&m.mine, &id, &self.ui_brush()),
                Side::Pixel => lib::update_pixel_preset(&m.mine, &id, &json!({"kind": "dab", "dab": self.pixel_brush()})),
            }
        };
        self.mem.borrow_mut().mine = next;
        self.save();
        self.asks.toast(&format!("Updated \"{}\".", lib::name_of(&own)), ToastOpts { kind: Some(crate::app::ask::Kind::Success), ..Default::default() });
        true
    }

    /// Back to how the lit brush was saved, undoing the changes since.
    pub fn revert_active(&self) -> bool {
        let (id, _) = self.state(self.side());
        id.is_some_and(|id| self.pick(&id))
    }

    /// Gives the lit saved brush a new name and, when `group` is given, moves it there (empty: back to "My brushes").
    pub fn rename_active(&self, name: &str, group: Option<&str>) -> bool {
        let Some(own) = self.active_own() else { return false };
        if name.trim().is_empty() {
            return false;
        }
        let id = lib::id_of(&own).to_string();
        let mut next = lib::rename_preset(&self.mem.borrow().mine, &self.starter_names, &id, name);
        if let Some(g) = group {
            next = lib::move_preset(&next, &id, g);
        }
        self.mem.borrow_mut().mine = next;
        self.save();
        true
    }

    /// Deletes the lit saved brush, with an Undo on the toast.
    pub fn delete_active(self: &Rc<Self>) -> bool {
        let Some(own) = self.active_own() else { return false };
        let id = lib::id_of(&own).to_string();
        let at = self.mem.borrow().mine.iter().position(|p| lib::id_of(p) == id).unwrap_or(0);
        let next = lib::delete_preset(&self.mem.borrow().mine, &id);
        self.mem.borrow_mut().mine = next;
        if self.picked().as_deref() == Some(id.as_str()) {
            self.set_picked(None);
        }
        self.save();
        let me = self.clone();
        let back = own.clone();
        self.asks.toast(
            &format!("Deleted \"{}\".", lib::name_of(&own)),
            ToastOpts {
                action: Some(Action::new("Undo", move || {
                    let mut m = me.mem.borrow_mut();
                    if m.mine.iter().any(|p| lib::id_of(p) == lib::id_of(&back)) {
                        return;
                    }
                    let at = at.min(m.mine.len());
                    m.mine.insert(at, back.clone());
                    m.picked = Some(lib::id_of(&back).to_string());
                    drop(m);
                    me.save();
                })),
                ..Default::default()
            },
        );
        true
    }

    // ---------------------------------------------------------------- sharing

    /// The text of every brush of yours, as a shared file has it.
    pub fn text(&self) -> String {
        lib::brushes_to_text(&self.mem.borrow().mine)
    }

    pub fn has_mine(&self) -> bool {
        !self.mem.borrow().mine.is_empty()
    }

    pub fn copy_text(&self) {
        if !self.has_mine() {
            self.say("Save a brush of your own first.");
            return;
        }
        self.ctx.copy_text(self.text());
        let n = self.mem.borrow().mine.len();
        self.say(&format!("Copied {n} brush{} as text. Paste it into a message, or into Add brushes from pasted text.", if n == 1 { "" } else { "es" }));
    }

    pub fn save_file(&self) {
        if !self.has_mine() {
            self.say("Save a brush of your own first.");
            return;
        }
        let Some(path) = rfd::FileDialog::new().set_file_name(lib::brushes_file_name()).add_filter("Frameling brushes", &["json"]).set_title("Save my brushes").save_file() else { return };
        match std::fs::write(&path, self.text()) {
            Ok(()) => self.say(&format!("Saved your brushes to {}.", path.display())),
            Err(_) => self.say("Those brushes couldn't be saved there."),
        }
    }

    // ---------------------------------------------------------------- tips and parts (vector brushes)

    /// What the lit brush came as, for a vector layer: the picked brush's vector half, when one is lit.
    fn was(&self) -> Option<Value> {
        let (id, _) = self.state(Side::Vector);
        self.find(&id?)?.vector
    }

    pub fn parts(&self) -> lib::Parts {
        if self.side() != Side::Vector {
            return lib::Parts::default();
        }
        self.was().map(|w| lib::parts_of(&w, &self.ui_brush())).unwrap_or_default()
    }

    fn set_ui_brush(&self, v: &Value) {
        if let (Some(b), Ok(mut st)) = (typed_opt(v), self.store.try_borrow_mut()) {
            st.set_ui_with(|ui| ui.brush = b);
        }
    }

    pub fn reset(&self, what: &str) -> bool {
        let Some(was) = self.was() else { return false };
        let live = self.ui_brush();
        let ok = match what {
            "tip" => self.parts().tip,
            "stick" => self.parts().stick,
            _ => self.parts().paper,
        };
        if !ok {
            self.asks.toast(&format!("The {what} is already as the brush comes."), ToastOpts { duration_ms: Some(1600), ..Default::default() });
            return false;
        }
        let next = match what {
            "tip" => lib::with_tip_of(&live, &was),
            "stick" => lib::with_stick_of(&live, &was),
            _ => lib::with_paper_of(&live, &was),
        };
        self.set_ui_brush(&next);
        true
    }

    /// Picks the tip a brush draws with: none for a plain line. A chalk or charcoal stays chalk or charcoal if it already is.
    pub fn set_tip_kind(&self, kind: Option<&str>) {
        let mut b = self.ui_brush();
        let now = b["tip"]["kind"].as_str().map(String::from);
        if now.as_deref() == kind {
            return;
        }
        match kind {
            None => {
                if let Some(o) = b.as_object_mut() {
                    o.shift_remove("tip");
                }
            }
            Some(k) => {
                let tk = <fl_format::types::TipKind as std::str::FromStr>::from_str(k).unwrap_or_else(|e| match e {});
                b["tip"] = serde_json::to_value(fl_geom::tip::default_tip(&tk)).unwrap_or(Value::Null);
            }
        }
        self.set_ui_brush(&b);
    }

    /// The kind of tip the brush in use has, or none for a plain line.
    pub fn tip_kind(&self) -> Option<String> {
        self.ui_brush()["tip"]["kind"].as_str().map(String::from)
    }

    pub fn step_tip(&self, by: i64) {
        let order: Vec<Option<&str>> = std::iter::once(None).chain(fl_geom::tip::TIPS.iter().map(|t| Some(t.id))).collect();
        let now = self.ui_brush()["tip"]["kind"].as_str().map(String::from);
        let i = order.iter().position(|k| k.map(String::from) == now).unwrap_or(0) as i64;
        let next = order[((i + by).rem_euclid(order.len() as i64)) as usize];
        self.set_tip_kind(next);
        self.asks.toast(next.and_then(|n| fl_geom::tip::TIPS.iter().find(|t| t.id == n)).map_or("Plain tip", |t| t.label), ToastOpts { duration_ms: Some(1400), ..Default::default() });
    }
}

fn pixel_starters_tool() -> &'static str {
    crate::app::draw::dab::TOOL_ID
}

fn typed(v: &Value) -> fl_format::types::BrushSettings {
    typed_opt(v).unwrap_or_else(fl_doc::store::default_brush)
}

fn typed_opt(v: &Value) -> Option<fl_format::types::BrushSettings> {
    serde_json::from_value(v.clone()).ok()
}

/// The id a brush has in the one list now: an old pixel starter id of a pair is the vector starter's.
fn canonical(id: &str, starters: &[Listed]) -> String {
    starters.iter().find(|p| matches!(&p.pixel, Some(Half::Starter(x)) if x == id) && p.vector.is_some()).map_or_else(|| id.to_string(), |p| p.id.clone())
}

/// One of your saved brushes as a listed brush.
fn own_listed(p: &Value) -> Listed {
    let tool = p.get("tool").and_then(Value::as_str).unwrap_or("brush");
    let pair = p.get("pair").filter(|v| v.get("kind").is_some()).cloned();
    Listed {
        id: lib::id_of(p).into(),
        name: lib::name_of(p).into(),
        group: p.get("group").and_then(Value::as_str).unwrap_or(lib::MY_GROUP).into(),
        builtin: false,
        vector: (tool == "brush").then(|| p["brush"].clone()),
        pixel: if tool == "pixel" { Some(Half::Spec(p["pixel"].clone())) } else { pair.map(Half::Spec) },
    }
}

/// The dab a listed brush draws with on pixels, when its pixel half is one.
fn half_dab(p: &Listed) -> Option<Value> {
    match p.pixel.as_ref()? {
        Half::Starter(id) => pixel_starters::all().list.iter().find(|x| x.id == *id).filter(|x| x.kind == pixel_starters::Kind::Dab).map(|x| x.spec.clone()),
        Half::Spec(v) if v["kind"] == "dab" => Some(v["dab"].clone()),
        _ => None,
    }
}
