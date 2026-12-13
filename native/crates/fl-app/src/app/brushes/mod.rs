//! The brush library (`src/brushes/`): the brushes that come with Frameling, the ones you keep, the picker, favourites, and the commands to
//! pick, save, update, rename, delete, step through, share and take apart a brush. The rules are `fl_doc::brush_library`, held to today's.
//!
//! A brush has two halves: a vector one for vector layers (`ui.brush`) and a pixel one for pixel layers (the pixel brush in the tool
//! options). A starter that comes in a pair has both; one that doesn't has the other half worked out from the one it has (`translate`), as
//! close as that kind of layer draws it, and the brush stays picked as you move between a pixel layer and a vector layer.

pub mod card;
pub mod paste_card;
pub mod commands;
pub mod own;
#[cfg(test)]
mod parity;
pub mod parts;
pub mod parts_ui;
pub mod picker;
pub mod pictures;
pub mod samples;
pub mod tip_editor;
pub mod translate;

use crate::app::ask::{Action, Queue, ToastOpts};
use crate::app::draw::dab::starters as pixel_starters;
use crate::app::tool_options::ToolState;
use fl_doc::brush_library as lib;
use fl_doc::brush_tips as tips;
use fl_doc::choices::{AskOpts, Choices};
use fl_doc::jv::{list, s};
use fl_doc::store::{Store, UiPatch};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

static VECTOR_STARTERS: &str = include_str!("../../../../../data/starters/vector.json");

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
    /// How tall the picker's rows are, 0.6 to 1.5 (`rowScale`).
    row_scale: f64,
    /// The tips you left behind (one for each family), so picking that tip again gives it back with its stick and tweaks (`tipMemory`).
    tips: tips::Memory,
}

/// How tall the picker's rows can be made.
pub const ROW_SCALE: (f64, f64) = (0.6, 1.5);

pub struct Library {
    store: Rc<RefCell<Store>>,
    tools: Rc<RefCell<ToolState>>,
    pub asks: Queue,
    file: Option<PathBuf>,
    mem: RefCell<Memory>,
    starters: Vec<Listed>,
    starter_names: Vec<String>,
    pub card: RefCell<card::Card>,
    /// The "Add brushes from pasted text" box.
    pub paste: RefCell<paste_card::PasteCard>,
    pub picker: RefCell<picker::State>,
    pub ctx: egui::Context,
    pub choices: Choices,
    /// Which brush each kind of layer last had put in it, so a kind that already has the picked brush keeps what it has.
    applied: RefCell<[Option<String>; 2]>,
    seen_side: Cell<Option<Side>>,
    /// The tool that was changed for you when a swap went to a pixel layer, so a swap back puts it right.
    swap_tool: RefCell<Option<(String, String)>>,
    pub samples: RefCell<samples::Cache>,
    /// Moves when the list changes, so a picture kept for a row is made again.
    version: Cell<u64>,
    halves: RefCell<std::collections::HashMap<String, (Value, Value)>>,
    /// What the commands asked the picture tip editor to open on (`tip_editor.rs`).
    pub tip_wants: RefCell<Vec<tip_editor::Wants>>,
    /// The list the palette commands for your brushes were last made for, and their ids (`commands::sync_pick_commands`).
    pub pick_synced: Cell<Option<(u64, usize)>>,
    pub pick_registered: RefCell<Vec<String>>,
}

/// A brush's half for one kind of layer, to draw.
pub enum Half2 {
    Vector(Value),
    Pixel(Value),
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
    // The tips on their own, a plain line first: the same ready-made line each tip gives, in the one list instead of a second choice.
    for (id, name, brush) in basic_tips() {
        out.push(Listed { id, name, group: BASIC_TIPS_GROUP.into(), builtin: true, vector: Some(brush), pixel: None });
    }
    // The sticks chalk, charcoal and pencil catch paper with, each its own row: pick one and the brush is a dry line with that stick.
    for (id, name, brush) in stick_rows() {
        out.push(Listed { id, name, group: STICKS_GROUP.into(), builtin: true, vector: Some(brush), pixel: None });
    }
    // The names every starter has, merged away or not: yours can't take them.
    let mut names: Vec<String> = v["starters"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str().map(String::from)).collect();
    names.extend(px.list.iter().map(|p| p.name.clone()));
    names.extend(out.iter().filter(|p| p.group == BASIC_TIPS_GROUP || p.group == STICKS_GROUP).map(|p| p.name.clone()));
    (out, names)
}

/// The group the plain tips sit in, last in the picker.
pub const BASIC_TIPS_GROUP: &str = "Basic tips";

/// The group the sticks sit in, after the tips.
pub const STICKS_GROUP: &str = "Sticks";

/// The name of the one dry tip: chalk and charcoal are one tip with the stick as its choice.
pub const DRY_TIP_NAME: &str = "Dry tip";

/// The tip kinds the picker lists as a row of their own. Charcoal is the Dry tip too (its row is the chalk one), so it has no row.
fn listed_tip_kinds() -> impl Iterator<Item = &'static fl_geom::tip::TipInfo> {
    fl_geom::tip::TIPS.iter().filter(|t| t.id != "charcoal")
}

/// A plain line, and one brush for each tip with the tip's usual settings: (id, name, brush). The Dry tip is one row (`tip:chalk`, the id
/// it always had) and the sticks are rows of their own (`stick_rows`).
pub fn basic_tips() -> Vec<(String, String, Value)> {
    let plain = serde_json::to_value(fl_doc::store::default_brush()).unwrap_or(Value::Null);
    let mut out = vec![("tip:plain".to_string(), "Plain line".to_string(), plain.clone())];
    for t in listed_tip_kinds() {
        let kind = <fl_format::types::TipKind as std::str::FromStr>::from_str(t.id).unwrap_or_else(|e| match e {});
        let mut b = plain.clone();
        b["tip"] = serde_json::to_value(fl_geom::tip::default_tip(&kind)).unwrap_or(Value::Null);
        let name = if t.id == "chalk" { DRY_TIP_NAME.to_string() } else { format!("{} tip", t.label) };
        out.push((format!("tip:{}", t.id), name, b));
    }
    out
}

/// One brush for each stick, a dry line with that stick: (id, name, brush). Named "Chalk stick" and so on, because the stick's own name is
/// also the name of a brush.
pub fn stick_rows() -> Vec<(String, String, Value)> {
    let plain = serde_json::to_value(fl_doc::store::default_brush()).unwrap_or(Value::Null);
    let usual = serde_json::to_value(fl_geom::tip::default_tip(&<fl_format::types::TipKind as std::str::FromStr>::from_str("chalk").unwrap_or_else(|e| match e {}))).unwrap_or(Value::Null);
    fl_media::dry::MEDIA
        .iter()
        .map(|m| {
            let mut b = plain.clone();
            b["tip"] = tips::with_stick(&usual, m.name);
            (tips::stick_row_id(m.name), tips::stick_row_name(m.label), b)
        })
        .collect()
}

/// The groups the vector starters sit in, in their own order.
pub fn vector_groups() -> Vec<String> {
    let v: Value = serde_json::from_str(VECTOR_STARTERS).expect("the vector starters read");
    v["groups"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

impl Library {
    pub fn new(store: Rc<RefCell<Store>>, tools: Rc<RefCell<ToolState>>, asks: Queue, ctx: egui::Context, choices: Choices) -> Rc<Library> {
        let file = crate::app::shell::prefs::config_dir().map(|d| d.join("brushes.json"));
        let (starters, starter_names) = starters_list();
        let raw = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        let strs = |k: &str| -> Vec<String> { raw[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
        let row_scale = raw["rowScale"].as_f64().filter(|v| v.is_finite()).map_or(1.0, |v| v.clamp(ROW_SCALE.0, ROW_SCALE.1));
        let mem = Memory { mine: lib::sanitize_list(&raw["presets"], &starter_names), picked: raw["picked"].as_str().map(String::from), favourites: strs("favourites"), recent: strs("recent"), row_scale, tips: raw["tipMemory"].as_object().cloned().unwrap_or_default() };
        let applied = [mem.picked.clone(), mem.picked.clone()];
        Rc::new(Library { store, tools, asks, file, mem: RefCell::new(mem), starters, starter_names, card: Default::default(), paste: Default::default(), picker: Default::default(), ctx, choices, applied: RefCell::new(applied), seen_side: Cell::new(None), swap_tool: RefCell::new(None), samples: Default::default(), version: Cell::new(0), halves: Default::default(), tip_wants: Default::default(), pick_synced: Cell::new(None), pick_registered: Default::default() })
    }

    fn save(&self) {
        self.version.set(self.version.get() + 1);
        self.halves.borrow_mut().clear();
        let Some(f) = &self.file else { return };
        let m = self.mem.borrow();
        let v = json!({"presets": m.mine, "picked": m.picked, "favourites": m.favourites, "recent": m.recent, "rowScale": m.row_scale, "tipMemory": m.tips});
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
        // The brushes brought in from other programs' files are pixel brushes of yours too, drawn on vectors as close as a line can.
        for b in crate::app::brush_import::library::lib().list() {
            all.push(Listed { id: format!("imp:{}", b.id), name: b.name.clone(), group: b.group.clone(), builtin: false, vector: None, pixel: Some(Half::Spec(json!({"kind": "dab", "dab": crate::app::brush_import::library::as_brush_in_hand(&b.dab)}))) });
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

    // ---------------------------------------------------------------- the two halves

    /// The brush as it is drawn on a vector layer: its own vector half, or the pixel one worked out as a vector brush.
    pub fn vector_half(&self, p: &Listed) -> Value {
        if let Some(v) = &p.vector {
            return v.clone();
        }
        if let Some((v, _)) = self.halves.borrow().get(&p.id) {
            return v.clone();
        }
        let v = made_pixel(p).map(|s| translate::to_vector(&s)).unwrap_or_else(|| serde_json::to_value(fl_doc::store::default_brush()).unwrap_or(Value::Null));
        self.halves.borrow_mut().entry(p.id.clone()).or_insert((v.clone(), Value::Null)).0 = v.clone();
        v
    }

    /// The brush as it is drawn on a pixel layer: its own pixel half, or the vector one worked out as a pixel brush.
    pub fn pixel_half(&self, p: &Listed) -> Value {
        if let Some(s) = made_pixel(p) {
            return s;
        }
        if let Some((_, s)) = self.halves.borrow().get(&p.id).filter(|(_, s)| !s.is_null()) {
            return s.clone();
        }
        let s = translate::to_pixel(&p.vector.clone().unwrap_or_else(|| serde_json::to_value(fl_doc::store::default_brush()).unwrap_or(Value::Null)));
        self.halves.borrow_mut().entry(p.id.clone()).or_insert((Value::Null, Value::Null)).1 = s.clone();
        s
    }

    /// The half of a brush to draw a picture of it on a kind of layer: the brush in use shows how it is now, so its picture follows the sliders.
    pub fn pick_half(&self, p: &Listed, side: Side, on: bool, live_spec: &Value, live_brush: &Value) -> Half2 {
        match side {
            Side::Vector => Half2::Vector(if on { live_brush.clone() } else { self.vector_half(p) }),
            Side::Pixel => {
                let half = self.pixel_half(p);
                Half2::Pixel(if on && parts::spec_tool(&half) == parts::spec_tool(live_spec) { live_spec.clone() } else { half })
            }
        }
    }

    pub fn list_version(&self) -> u64 {
        self.version.get()
    }

    pub fn ui_brush_value(&self) -> Value {
        self.ui_brush()
    }

    /// The paper the sheet is on, for a stick's picture.
    pub fn sheet_paper(&self) -> fl_dab::paper::PaperKind {
        self.tools.try_borrow().map(|t| t.dry.paper).unwrap_or(fl_dab::paper::PaperKind::Fine)
    }

    pub fn set_smoothing(&self, v: f64) {
        let mut b = self.ui_brush();
        b["streamline"] = json!(v);
        b["smoothing"] = json!(v);
        self.set_ui_brush(&b);
    }

    /// True when the pixel brush draws with a picture (one made from a selection, or a picture tip).
    pub fn has_picture_tip(&self) -> bool {
        self.tools.try_borrow().is_ok_and(|t| t.brush["tip"] == "picture")
    }

    /// Back to the usual pixel brush: a one pixel square, with the rest of what the brush had left as it was (`clearPixelStamp`).
    pub fn pixel_reset(&self) {
        let spacing = pixel_starters::all().default_dab["spacing"].clone();
        if let Ok(mut t) = self.tools.try_borrow_mut() {
            t.set_brush_fields(&[("tip", json!("square")), ("picture", Value::Null), ("size", json!(1)), ("spacing", spacing)]);
        }
    }

    pub fn mine_count(&self) -> usize {
        self.mem.borrow().mine.len()
    }

    /// Stars or un-stars a brush by id (the star on its row).
    pub fn star(&self, id: &str) {
        let name = self.find(id).map(|p| p.name).unwrap_or_default();
        let on = {
            let mut m = self.mem.borrow_mut();
            if let Some(at) = m.favourites.iter().position(|x| x == id) {
                m.favourites.remove(at);
                false
            } else {
                m.favourites.push(id.to_string());
                true
            }
        };
        self.save();
        self.asks.toast(&if on { format!("\"{name}\" is in your Favourites.") } else { format!("\"{name}\" is out of your Favourites.") }, ToastOpts { duration_ms: Some(1600), ..Default::default() });
    }

    /// What a layer of this kind cannot draw of the brush, when its half for it is worked out and not made. Empty when nothing is lost.
    pub fn kept_for(&self, p: &Listed, side: Side) -> Vec<translate::Kept> {
        if p.made_on(side) {
            return vec![];
        }
        match side {
            Side::Pixel => p.vector.as_ref().map(translate::kept_on_pixels).unwrap_or_default(),
            Side::Vector => made_pixel(p).map(|s| translate::kept_on_vectors(&s)).unwrap_or_default(),
        }
    }

    /// The brush that is picked, if one is.
    pub fn picked_listed(&self) -> Option<Listed> {
        self.picked().and_then(|id| self.find(&id))
    }

    /// The pixel brush in use: the soft tool or stick in hand, or else the dab brush (`currentSpec`).
    pub fn current_spec(&self) -> Value {
        let tool = self.store.try_borrow().map(|s| s.ui().tool.clone()).unwrap_or_default();
        let Ok(t) = self.tools.try_borrow() else { return json!({"kind": "dab", "dab": Value::Null}) };
        if let Some(k) = fl_media::soft::SoftKind::of(&tool) {
            let o = t.soft.tool(k);
            return json!({"kind": "soft", "tool": k.id(), "size": o.size, "hardness": o.hardness, "flow": o.flow});
        }
        if tool == "charcoal" {
            let id = t.dry.medium;
            let o = t.dry.tool(id);
            let name = fl_media::dry::MEDIA.iter().find(|m| m.id == id).map_or("chalk", |m| m.name);
            let grain_at = o.grain_at.unwrap_or_else(|| fl_media::dry::medium_info(id).size);
            let mut spec = json!({"kind": "dry", "medium": name, "size": o.size, "hardness": o.hardness, "press": o.press, "grainAt": grain_at});
            // Only this app has the switch: a brush that keeps its grain one size says so, and today's app reads it as it always has.
            if !o.grain_follow {
                spec["grainFollow"] = json!(false);
            }
            return spec;
        }
        json!({"kind": "dab", "dab": t.brush})
    }

    /// The lit brush for this kind of layer: which one is in use and whether it has been changed since.
    pub fn state(&self, side: Side) -> (Option<String>, bool) {
        let all = self.every();
        let picked = self.picked().and_then(|id| all.iter().find(|p| p.id == id).cloned());
        match side {
            Side::Vector => {
                let live = typed(&self.ui_brush());
                if let Some(p) = picked {
                    return (Some(p.id.clone()), !lib::same_brush(&typed(&self.vector_half(&p)), &live));
                }
                // Yours first, so a copy of a starter reads as yours.
                let hit = |p: &&Listed| p.vector.as_ref().is_some_and(|v| lib::same_brush(&typed(v), &live));
                (all.iter().filter(|p| !p.builtin).find(hit).or_else(|| all.iter().find(hit)).map(|p| p.id.clone()), false)
            }
            Side::Pixel => {
                let live = self.current_spec();
                // The one you picked only stays lit while you are still on its tool (a charcoal brush is not lit on the airbrush).
                if let Some(p) = picked.filter(|p| parts::spec_tool(&self.pixel_half(p)) == parts::spec_tool(&live)) {
                    return (Some(p.id.clone()), !parts::same_spec(&self.pixel_half(&p), &live));
                }
                let hit = |p: &&Listed| made_pixel(p).is_some_and(|s| parts::same_spec(&s, &live));
                (all.iter().filter(|p| !p.builtin).find(hit).or_else(|| all.iter().find(hit)).map(|p| p.id.clone()), false)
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

    fn set_tool(&self, tool: &str) {
        if let Ok(mut s) = self.store.try_borrow_mut() {
            if s.ui().tool != tool {
                s.set_ui(UiPatch { tool: Some(tool.to_string()), ..Default::default() });
            }
        }
    }

    fn tool_now(&self) -> String {
        self.store.try_borrow().map(|s| s.ui().tool.clone()).unwrap_or_default()
    }

    /// Puts a pixel brush where it lives: a dab in the pixel brush, a soft tool or a stick in that tool's own settings. `pick` also picks its tool
    /// (the plain Brush on a pixel layer keeps its tool for a dab: it draws with it).
    fn apply_spec(&self, spec: &Value, pick: bool) {
        let own_tool = self.tools.try_borrow_mut().ok().and_then(|mut t| t.use_spec(spec));
        if !pick {
            return;
        }
        match own_tool {
            Some(t) => self.set_tool(t),
            None => {
                let now = self.tool_now();
                if now != "brush" && now != pixel_starters_tool() {
                    self.set_tool(pixel_starters_tool());
                }
            }
        }
    }

    /// Puts one half of a brush in the settings that kind of layer draws with, worked out when the brush was made for the other kind.
    fn put_half(&self, p: &Listed, side: Side, pick: bool, on_swap: bool) {
        match side {
            Side::Vector => {
                if let Some(b) = typed_opt(&self.vector_half(p)) {
                    if let Ok(mut st) = self.store.try_borrow_mut() {
                        st.set_ui_with(|ui| ui.brush = b);
                    }
                    if pick {
                        self.set_tool("brush");
                    }
                }
            }
            Side::Pixel => {
                let before = self.tool_now();
                self.apply_spec(&self.pixel_half(p), pick);
                let after = self.tool_now();
                // Only a swap puts the tool back on the way out; picking a brush yourself on a pixel layer is you choosing to paint with it.
                if on_swap && after != before {
                    *self.swap_tool.borrow_mut() = Some((before, after));
                }
            }
        }
        self.applied.borrow_mut()[side.index()] = Some(p.id.clone());
    }

    /// No brush is picked: what each kind of layer has stays as it is, and nothing follows the layer until one is picked.
    pub fn pick_none(&self) {
        self.set_picked(None);
        *self.applied.borrow_mut() = [None, None];
        *self.swap_tool.borrow_mut() = None;
    }

    /// Uses a brush: its half for the kind of layer you are on goes to the brush in use.
    pub fn pick(&self, id: &str) -> bool {
        let id = canonical(id, &self.starters);
        let Some(p) = self.find(&id) else { return false };
        let side = self.side();
        // Leaving a tip: keep it as it is, so picking that tip again gives it back with its stick and tweaks.
        let before = if side == Side::Vector { tips::tip_of(&self.ui_brush()).cloned() } else { None };
        if side == Side::Vector {
            self.remember_live_tip();
        }
        self.set_picked(Some(p.id.clone()));
        *self.swap_tool.borrow_mut() = None;
        self.put_half(&p, side, true, false);
        if side == Side::Vector {
            self.recall_row_tip(&p.id, before.as_ref());
        }
        self.note_recent(&p.id);
        true
    }

    /// Keeps the tip the brush in use has now (a plain line has none).
    fn remember_live_tip(&self) {
        let live = self.ui_brush();
        let mut m = self.mem.borrow_mut();
        tips::remember(&mut m.tips, tips::tip_of(&live));
        drop(m);
        self.save_tips();
    }

    /// Writes the remembered tips without touching which brush is picked.
    fn save_tips(&self) {
        let Some(f) = &self.file else { return };
        let m = self.mem.borrow();
        let v = json!({"presets": m.mine, "picked": m.picked, "favourites": m.favourites, "recent": m.recent, "rowScale": m.row_scale, "tipMemory": m.tips});
        crate::app::shell::prefs::write_atomic(f, serde_json::to_string(&v).unwrap_or_default().as_bytes());
    }

    /// A tip row or a stick row was just picked. Its tip is the one you already had when it is the same kind of tip (you are on a dry tip and
    /// pick the Dry tip, or a stick), else the one you last had of that kind, else the kind's usual tip. A stick row then sets its stick.
    fn recall_row_tip(&self, id: &str, before: Option<&Value>) {
        let kind = if let Some(k) = id.strip_prefix("tip:") {
            if k == "plain" {
                return;
            }
            k.to_string()
        } else if tips::stick_of_row(id).is_some() {
            "chalk".to_string()
        } else {
            return;
        };
        let live = self.ui_brush();
        let Some(usual) = tips::tip_of(&live).cloned() else { return };
        let mut tip = match before.filter(|b| b["kind"].as_str().is_some_and(|k| tips::family(k) == tips::family(&kind))) {
            Some(b) => {
                let mut b = b.clone();
                b["kind"] = Value::String(kind.clone());
                b
            }
            None => tips::recall(&self.mem.borrow().tips, &kind, &usual),
        };
        if let Some(stick) = tips::stick_of_row(id) {
            tip = tips::with_stick(&tip, stick);
        }
        if tip != usual {
            self.set_ui_brush(&tips::with_tip(&live, Some(tip)));
        }
    }

    /// The brush stays picked and its half for the new kind of layer is put in: the layer decides the side (`followLayer`).
    pub fn follow_layer(self: &Rc<Self>, kind: Side) {
        let Some(p) = self.picked_listed() else { return };
        if kind == Side::Vector {
            // A swap to pixels changed the tool for the brush's sake: a swap back puts it as it was.
            let back = self.swap_tool.borrow_mut().take();
            if let Some((from, to)) = back {
                if self.tool_now() == to {
                    self.set_tool(&from);
                }
            }
        }
        if self.applied.borrow()[kind.index()].as_deref() == Some(p.id.as_str()) {
            return;
        }
        let tool = self.tool_now();
        let pick = tool == "brush" || is_pixel_brush_tool(&tool);
        let kept = self.kept_for(&p, kind);
        if !translate::big_loss(&kept) {
            self.put_half(&p, kind, pick, true);
            return;
        }
        let me = self.clone();
        let id = if kind == Side::Pixel { SWAP_PIXELS } else { SWAP_VECTORS };
        let _ = self.choices.with_choice(
            id,
            move |answer| {
                if answer == "close" || answer.is_empty() {
                    if let Some(p) = me.picked_listed() {
                        me.put_half(&p, kind, pick, true);
                    }
                } else {
                    // Not this brush on this kind: the layer keeps the brush it has, and the picker opens to pick one for it.
                    me.pick_none();
                    me.picker.borrow_mut().wanted = 40;
                }
            },
            &AskOpts::default(),
        );
    }

    /// Called every frame: when the layer in use changes kind, the picked brush follows it.
    pub fn follow(self: &Rc<Self>) {
        let side = self.side();
        if self.seen_side.get() == Some(side) {
            return;
        }
        let first = self.seen_side.replace(Some(side)).is_none();
        if !first {
            self.follow_layer(side);
        }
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

    // ---------------------------------------------------------------- the picker's own memory

    pub fn row_scale(&self) -> f64 {
        self.mem.borrow().row_scale
    }

    pub fn set_row_scale(&self, v: f64) {
        let n = ((v * 20.0).round() / 20.0).clamp(ROW_SCALE.0, ROW_SCALE.1);
        if (self.mem.borrow().row_scale - n).abs() < 1e-9 {
            return;
        }
        self.mem.borrow_mut().row_scale = n;
        self.save();
    }

    /// Whether the picker shows its rows in one wide column ("tip") or two denser ones.
    pub fn two_columns(&self) -> bool {
        self.choices.current_choice("brushes.rows").as_deref() == Some("two")
    }

    pub fn flip_rows(&self) {
        self.choices.set_choice("brushes.rows", Some(if self.two_columns() { "tip" } else { "two" }));
    }

    /// How wide the brush in use is, and the range its kind can be (`sizeRange`).
    pub fn size_now(&self, side: Side) -> (f64, (f64, f64)) {
        match side {
            Side::Vector => (self.ui_brush()["size"].as_f64().unwrap_or(8.0), (1.0, 300.0)),
            Side::Pixel => {
                let s = self.current_spec();
                match s["kind"].as_str() {
                    Some("soft") => (s["size"].as_f64().unwrap_or(12.0), (1.0, 300.0)),
                    Some("dry") => (s["size"].as_f64().unwrap_or(12.0), (1.0, 300.0)),
                    _ => (s["dab"]["size"].as_f64().unwrap_or(6.0), (fl_dab::spec::SIZE_RANGE.0, fl_dab::spec::SIZE_SLIDER_MAX)),
                }
            }
        }
    }

    pub fn set_size(&self, side: Side, v: f64) {
        match side {
            Side::Vector => {
                let mut b = self.ui_brush();
                b["size"] = json!(v);
                self.set_ui_brush(&b);
            }
            Side::Pixel => {
                let mut s = self.current_spec();
                if s["kind"] == "dab" {
                    s["dab"]["size"] = json!(v.round());
                } else {
                    s["size"] = json!(v.round());
                }
                if let Ok(mut t) = self.tools.try_borrow_mut() {
                    t.use_spec(&s);
                }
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
                Side::Pixel => lib::save_pixel_preset(&m.mine, &self.starter_names, name, &self.current_spec(), &self.new_id(), group),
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
                Side::Pixel => lib::update_pixel_preset(&m.mine, &id, &self.current_spec()),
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
        let Some(path) = crate::app::files::picker::Picker::new().set_file_name(lib::brushes_file_name()).add_filter("Frameling brushes", &["json"]).set_title("Save my brushes").save_file() else { return };
        match std::fs::write(&path, self.text()) {
            Ok(()) => self.say(&format!("Saved your brushes to {}.", path.display())),
            Err(_) => self.say("Those brushes couldn't be saved there."),
        }
    }

    // ---------------------------------------------------------------- tips and parts (vector brushes)

    /// The brush that is picked, for the vector Brush: its vector half as it came (made, or worked out from its pixel half).
    fn was(&self) -> Option<Value> {
        let (id, _) = self.state(Side::Vector);
        let p = self.find(&id?)?;
        Some(self.vector_half(&p))
    }

    /// The brush that is picked, for a pixel brush tool: it counts while you are on a tool of the kind its pixel half is.
    fn was_pixel(&self) -> Option<Value> {
        let p = self.picked_listed()?;
        let half = self.pixel_half(&p);
        (parts::spec_tool(&half) == parts::spec_tool(&self.current_spec())).then_some(half)
    }

    /// What differs from how the picked brush came, part by part, on the side you are on.
    pub fn parts(&self) -> lib::Parts {
        if self.side() == Side::Pixel {
            return parts::pixel_parts_of(self.was_pixel().as_ref(), Some(&self.current_spec()));
        }
        self.was().map(|w| lib::parts_of(&w, &self.ui_brush())).unwrap_or_default()
    }

    fn set_ui_brush(&self, v: &Value) {
        if let (Some(b), Ok(mut st)) = (typed_opt(v), self.store.try_borrow_mut()) {
            st.set_ui_with(|ui| ui.brush = b);
        }
    }

    /// Puts one part of the brush back as it came (`tip`, `stick` or `paper`), on the side you are on. Says so when it already is.
    pub fn reset(&self, what: &str) -> bool {
        let pixel = self.side() == Side::Pixel;
        let p = self.parts();
        let ok = match what {
            "tip" => p.tip,
            "stick" => p.stick,
            _ => p.paper,
        };
        if !ok {
            self.asks.toast(&format!("The {what} is already as the brush comes."), ToastOpts { duration_ms: Some(1600), ..Default::default() });
            return false;
        }
        if pixel {
            let (Some(was), live) = (self.was_pixel(), self.current_spec()) else { return false };
            let next = match what {
                "tip" => parts::with_pixel_tip_of(&live, &was),
                "stick" => parts::with_pixel_stick_of(&live, &was),
                _ => parts::with_pixel_paper_of(&live, &was),
            };
            self.apply_spec(&next, false);
            return true;
        }
        let Some(was) = self.was() else { return false };
        let live = self.ui_brush();
        let next = match what {
            "tip" => lib::with_tip_of(&live, &was),
            "stick" => lib::with_stick_of(&live, &was),
            _ => lib::with_paper_of(&live, &was),
        };
        self.set_ui_brush(&next);
        true
    }

    /// The whole brush back as it came.
    pub fn back_to_how_it_came(&self) -> bool {
        if !self.parts().changed {
            self.asks.toast("The brush is already as the brush comes.", ToastOpts { duration_ms: Some(1600), ..Default::default() });
            return false;
        }
        self.revert_active()
    }

    /// Picks the tip a brush draws with: none for a plain line. The tip comes back as you last had it (a Dry tip keeps its stick, grain and
    /// paper through a plain line and back). `chalk` and `charcoal` are the two commands that name a stick: they give that stick.
    pub fn set_tip_kind(&self, kind: Option<&str>) {
        self.switch_tip(kind, true);
    }

    fn switch_tip(&self, kind: Option<&str>, name_the_stick: bool) {
        let mut b = self.ui_brush();
        let now = b["tip"]["kind"].as_str().map(String::from);
        let named_stick = match kind {
            Some("chalk") if name_the_stick => Some("chalk"),
            Some("charcoal") if name_the_stick => Some("compressed-charcoal"),
            _ => None,
        };
        let same_stick = named_stick.is_none_or(|s| b["tip"]["dry"].as_str() == Some(s));
        if now.as_deref() == kind && same_stick {
            return;
        }
        // Dry tip to dry tip with no stick named (stepping through the tips): the same tip.
        if let (Some(n), Some(k), None) = (now.as_deref(), kind, named_stick) {
            if tips::family(n) == tips::family(k) {
                return;
            }
        }
        self.remember_live_tip();
        match kind {
            None => b = tips::with_tip(&b, None),
            Some(k) => {
                let tk = <fl_format::types::TipKind as std::str::FromStr>::from_str(k).unwrap_or_else(|e| match e {});
                let usual = serde_json::to_value(fl_geom::tip::default_tip(&tk)).unwrap_or(Value::Null);
                let mut tip = tips::recall(&self.mem.borrow().tips, k, &usual);
                if let Some(s) = named_stick {
                    tip = tips::with_stick(&tip, s);
                }
                // A stick on paper keeps its grain in proportion to the brush: it is as written at the size it was picked at.
                tip = tips::with_grain_at(&tip, b["size"].as_f64());
                b = tips::with_tip(&b, Some(tip));
            }
        }
        self.set_ui_brush(&b);
    }

    /// A chalk, charcoal or pencil brush on a drawing layer can keep a paper of its own.
    pub fn can_keep_paper(&self) -> bool {
        self.side() == Side::Vector && fl_geom::tip::is_dry(&typed(&self.ui_brush()))
    }

    /// Whether the brush in use keeps a paper of its own, whatever the sheet is on.
    pub fn keeps_paper(&self) -> bool {
        self.ui_brush()["tip"]["paper"].is_string()
    }

    /// Keeps the brush on the paper the sheet is on now, or lets it follow the sheet again.
    pub fn toggle_paper_keep(&self) {
        if !self.can_keep_paper() {
            self.asks.toast("Pick a chalk, charcoal or pencil brush on a drawing layer first.", ToastOpts { duration_ms: Some(1800), ..Default::default() });
            return;
        }
        let mut b = self.ui_brush();
        if self.keeps_paper() {
            if let Some(t) = b["tip"].as_object_mut() {
                t.shift_remove("paper");
            }
            self.asks.toast("This brush follows the sheet's paper again.", ToastOpts { duration_ms: Some(1800), ..Default::default() });
        } else {
            b["tip"]["paper"] = json!(self.sheet_paper().name());
            self.asks.toast("This brush keeps its paper, even if you change the sheet's.", ToastOpts { duration_ms: Some(1800), ..Default::default() });
        }
        self.set_ui_brush(&b);
    }

    /// Picks a stick for the brush in use: a Dry tip if it has none, with the stick set; the size and the rest stay.
    pub fn set_stick(&self, stick: &str) {
        let b = self.ui_brush();
        let now = tips::tip_of(&b).cloned();
        let base = match now.filter(|t| t["kind"].as_str().is_some_and(tips::is_dry_kind)) {
            Some(t) => t,
            None => {
                self.remember_live_tip();
                let usual = serde_json::to_value(fl_geom::tip::default_tip(&<fl_format::types::TipKind as std::str::FromStr>::from_str("chalk").unwrap_or_else(|e| match e {}))).unwrap_or(Value::Null);
                tips::recall(&self.mem.borrow().tips, "chalk", &usual)
            }
        };
        let tip = tips::with_grain_at(&tips::with_stick(&base, stick), b["size"].as_f64());
        self.set_ui_brush(&tips::with_tip(&b, Some(tip)));
    }

    pub fn step_tip(&self, by: i64) {
        let order: Vec<Option<&str>> = std::iter::once(None).chain(listed_tip_kinds().map(|t| Some(t.id))).collect();
        // Charcoal is the Dry tip, so it counts as the chalk step.
        let now = self.ui_brush()["tip"]["kind"].as_str().map(|k| if k == "charcoal" { "chalk" } else { k }.to_string());
        let i = order.iter().position(|k| k.map(String::from) == now).unwrap_or(0) as i64;
        let next = order[((i + by).rem_euclid(order.len() as i64)) as usize];
        self.switch_tip(next, false);
        self.asks.toast(next.and_then(|n| fl_geom::tip::TIPS.iter().find(|t| t.id == n)).map_or("Plain tip", |t| if t.id == "chalk" { DRY_TIP_NAME } else { t.label }), ToastOpts { duration_ms: Some(1400), ..Default::default() });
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
    // Charcoal tip was a row of its own once; the Dry tip is the one row for both.
    if id == "tip:charcoal" {
        return "tip:chalk".to_string();
    }
    starters.iter().find(|p| matches!(&p.pixel, Some(Half::Starter(x)) if x == id) && p.vector.is_some()).map_or_else(|| id.to_string(), |p| p.id.clone())
}

impl Listed {
    /// True when this side's half of the brush was made, not worked out.
    pub fn made_on(&self, side: Side) -> bool {
        match side {
            Side::Vector => self.vector.is_some(),
            Side::Pixel => self.pixel.is_some(),
        }
    }
}

impl Side {
    fn index(self) -> usize {
        match self {
            Side::Vector => 0,
            Side::Pixel => 1,
        }
    }
}

/// The pixel half a brush was made with, as a pixel brush spec (`{kind: "dab", dab}`, a soft tool or a stick).
fn made_pixel(p: &Listed) -> Option<Value> {
    match p.pixel.as_ref()? {
        Half::Starter(id) => pixel_starters::all().list.iter().find(|x| x.id == *id).map(|x| if x.kind == pixel_starters::Kind::Dab { json!({"kind": "dab", "dab": x.spec}) } else { x.spec.clone() }),
        Half::Spec(v) if v.get("kind").is_some() => Some(v.clone()),
        Half::Spec(_) => None,
    }
}

/// The tools that paint pixels with a brush: the Pixel brush, the soft paint tools and Chalk and charcoal.
pub fn is_pixel_brush_tool(tool: &str) -> bool {
    tool == pixel_starters_tool() || tool == "charcoal" || fl_media::soft::SoftKind::of(tool).is_some()
}

/// What to do when a brush made for the other kind of layer would look quite different here: draw it as close as this kind can, or pick another.
pub const SWAP_PIXELS: &str = "brushes.swap.pixels";
pub const SWAP_VECTORS: &str = "brushes.swap.vectors";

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

#[cfg(test)]
mod basic_tip_tests {
    use super::*;

    #[test]
    fn every_tip_has_its_own_brush_in_the_one_list_and_a_plain_line_leads() {
        let tips = basic_tips();
        // Charcoal is the Dry tip too, so it has no row of its own.
        assert_eq!(tips.len(), fl_geom::tip::TIPS.len());
        assert_eq!(tips[0].0, "tip:plain");
        assert!(tips[0].2.get("tip").is_none_or(Value::is_null));
        assert!(!tips.iter().any(|t| t.0 == "tip:charcoal"));
        for (t, (id, name, brush)) in listed_tip_kinds().zip(tips.iter().skip(1)) {
            assert_eq!(id, &format!("tip:{}", t.id));
            assert_eq!(brush["tip"]["kind"].as_str(), Some(t.id), "{name} draws with its own tip");
        }
        assert_eq!(tips[1].1, DRY_TIP_NAME);
        let mut ids: Vec<&String> = tips.iter().map(|t| &t.0).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), tips.len());
    }

    #[test]
    fn every_stick_is_a_row_named_so_it_never_matches_a_brush() {
        let rows = stick_rows();
        assert_eq!(rows.len(), fl_media::dry::MEDIA.len());
        for (m, (id, name, brush)) in fl_media::dry::MEDIA.iter().zip(&rows) {
            assert_eq!(id, &format!("stick:{}", m.name));
            assert_eq!(name, &format!("{} stick", m.label));
            assert_eq!(brush["tip"]["dry"].as_str(), Some(m.name));
            assert!(tips::is_dry_kind(brush["tip"]["kind"].as_str().unwrap()));
        }
        let (list, names) = starters_list();
        let sticks: Vec<&Listed> = list.iter().filter(|p| p.group == STICKS_GROUP).collect();
        assert_eq!(sticks.len(), rows.len());
        for p in &sticks {
            assert_eq!(list.iter().filter(|q| q.name.eq_ignore_ascii_case(&p.name)).count(), 1, "{} is named once", p.name);
            assert!(names.iter().any(|n| n == &p.name), "{} is taken", p.name);
        }
        // The names the sticks share with a starter brush are exactly why they say "stick".
        for m in fl_media::dry::MEDIA.iter() {
            if list.iter().any(|q| q.group != STICKS_GROUP && q.name == m.label) {
                assert!(sticks.iter().all(|p| p.name != m.label));
            }
        }
    }

    #[test]
    fn the_tips_are_listed_in_the_basic_tips_group_and_their_names_are_taken() {
        let (list, names) = starters_list();
        let basic: Vec<&Listed> = list.iter().filter(|p| p.group == BASIC_TIPS_GROUP).collect();
        assert_eq!(basic.len(), fl_geom::tip::TIPS.len());
        assert!(basic.iter().all(|p| p.builtin && p.vector.is_some() && p.pixel.is_none()));
        assert!(names.iter().any(|n| n == DRY_TIP_NAME));
        // No starter shares a name with one of them, so a search finds each one once.
        for p in &basic {
            assert_eq!(list.iter().filter(|q| q.name == p.name).count(), 1, "{} is named once", p.name);
        }
    }

    #[test]
    fn the_old_charcoal_tip_id_is_the_dry_tip() {
        let (list, _) = starters_list();
        assert_eq!(canonical("tip:charcoal", &list), "tip:chalk");
        assert_eq!(canonical("tip:nib", &list), "tip:nib");
    }
}

#[cfg(test)]
mod tip_memory_tests {
    use super::*;
    use crate::app::tool_options::ToolState;

    /// The tests set the settings folder in the environment, one folder at a time.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A library on a throwaway settings folder, with no layers (so it draws the vector side).
    fn library(tag: &str) -> (Rc<Library>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("fl-brush-memory-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: the tests in this module are the only ones that set this variable, and they set it to a folder of their own before each build.
        unsafe { std::env::set_var("FRAMELING_CONFIG_DIR", &dir) };
        let store = Rc::new(RefCell::new(Store::new(crate::app::host::blank_doc())));
        let tools = Rc::new(RefCell::new(ToolState::load()));
        let lib = Library::new(store, tools, Queue::new(false), egui::Context::default(), Choices::new(fl_doc::owners::Owners::new(), None));
        (lib, dir)
    }

    fn tip(l: &Library) -> Value {
        l.ui_brush()["tip"].clone()
    }

    #[test]
    fn a_stick_kept_through_a_plain_line_and_back() {
        let _one_at_a_time = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (l, dir) = library("back");
        assert!(l.pick("stick:sketch-pencil"));
        assert_eq!(tip(&l)["dry"], "sketch-pencil");
        assert!(l.pick("tip:plain"));
        assert!(tip(&l).is_null(), "a plain line has no tip");
        assert!(l.pick("tip:chalk"));
        assert_eq!(tip(&l)["dry"], "sketch-pencil", "the Dry tip comes back with the stick it had");
        // It is not the brush as it came, and the lit brush says so.
        assert!(l.state(Side::Vector).1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_first_dry_tip_is_chalk_on_chalk_and_a_stick_row_changes_only_the_stick() {
        let _one_at_a_time = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (l, dir) = library("first");
        assert!(l.pick("tip:chalk"));
        assert_eq!(tip(&l)["dry"], "chalk");
        assert!(!l.state(Side::Vector).1, "as it comes");
        l.set_stick("colour-pencil");
        assert_eq!(tip(&l)["dry"], "colour-pencil");
        assert_eq!(tip(&l)["kind"], "chalk");
        assert!(l.parts().stick, "only the stick differs");
        // Another stick again: still one tip, no pair like Charcoal with a pencil.
        assert!(l.pick("stick:crayon"));
        assert_eq!(tip(&l)["dry"], "crayon");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_tip_commands_keep_the_stick_and_the_old_ones_still_name_one() {
        let _one_at_a_time = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (l, dir) = library("cmds");
        l.set_stick("oil-pastel");
        l.set_tip_kind(None);
        assert!(tip(&l).is_null());
        // Stepping back to the dry tip gives the oil pastel back.
        l.step_tip(1);
        assert_eq!(tip(&l)["dry"], "oil-pastel");
        // "Brush tip: Charcoal" names the stick it always gave.
        l.set_tip_kind(Some("charcoal"));
        assert_eq!(tip(&l)["dry"], "compressed-charcoal");
        l.set_tip_kind(Some("chalk"));
        assert_eq!(tip(&l)["dry"], "chalk");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_remembered_tips_survive_a_restart() {
        let _one_at_a_time = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (l, dir) = library("restart");
        l.set_stick("vine-charcoal");
        l.set_tip_kind(None);
        drop(l);
        let (l2, dir2) = library("restart");
        assert_eq!(dir, dir2);
        l2.pick("tip:chalk");
        assert_eq!(tip(&l2)["dry"], "vine-charcoal");
        let _ = std::fs::remove_dir_all(dir);
    }
}
