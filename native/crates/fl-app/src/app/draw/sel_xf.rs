//! The selection tool with the Transform handles, and picking what you can see.
//!
//! Two options of the selection tool, both on to begin with and both remembered as answers (so Preferences and the command palette can
//! flip them): the Transform handles (move, stretch, squash, slant and turn a selection, with Apply and Put back, without switching
//! tools), and picking from any layer (a click picks the topmost thing you can see, and the layer list follows).
//!
//! The handle code is the Transform tool's own (`transform/`): this file only decides when the select tool hands a press to it, and what
//! a click picks. The deciding is pure functions (`look`, `is_on`) so the tests need no canvas.

use super::hit::HitIndex;
use super::select::{set_selection, vector_drawing, Cursor, HIT_TOL};
use super::transform::maths::{hit_box, BoxHit};
use super::dab::block_of;
use super::tile::session::MapSession;
use fl_doc::tiles::cells::cell_key;
use super::dab::session::Block;
use super::select::Way;
use super::{Cx, Draw, Tool};
use fl_pixel::mask::SelectOp;
use fl_pixel::px::doc_to_pixel;
use fl_doc::choices::{AskOpts, Choices, Gently};
use fl_doc::folders::folder_chain;
use fl_doc::jv::{self, list, s};
use fl_doc::pose::shown_drawing;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UiPatch};
use fl_pen::stream::ToolPointer;
use serde_json::Value;

/// Show the Transform handles on the selection tool ("on" or "off"; on to begin with).
pub const HANDLES_CHOICE: &str = "select.handles";
/// Pick the topmost thing you can see, on whatever layer ("on" or "off"; on to begin with).
pub const AUTO_LAYER_CHOICE: &str = "select.autoLayer";
/// What a click does when the thing it lands on is on a locked layer ("through" or "stop"; asked once).
pub const LOCKED_CHOICE: &str = "select.lockedLayers";
/// What a click on pixels picks: everything on that layer ("layer") or the piece it lands on ("piece"); asked once.
pub const PIXEL_PICK_CHOICE: &str = "select.pixelPick";
/// The tile map's own Select, which a click on a tile hands over to.
const TILE_SELECT: &str = super::tile::select::TOOL;

/// A click that lands on a locked layer: carry on to what is underneath, or stop there and say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locked {
    Through,
    Stop,
}

impl Locked {
    pub fn of(word: Option<&str>) -> Locked {
        if word == Some("stop") {
            Locked::Stop
        } else {
            Locked::Through
        }
    }
}

/// Anything but a plain "off" is on, so a missing answer, an old file and a typo all leave the options on.
pub fn is_on(word: Option<&str>) -> bool {
    word != Some("off")
}

/// What the selection tool reads of its options, kept fresh from the remembered answers on every press and every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelPrefs {
    pub handles: bool,
    pub auto_layer: bool,
    pub locked: Locked,
}

impl Default for SelPrefs {
    fn default() -> Self {
        SelPrefs { handles: true, auto_layer: true, locked: Locked::Through }
    }
}

impl SelPrefs {
    pub fn read(c: &Choices) -> SelPrefs {
        SelPrefs { handles: is_on(c.current_choice(HANDLES_CHOICE).as_deref()), auto_layer: is_on(c.current_choice(AUTO_LAYER_CHOICE).as_deref()), locked: Locked::of(c.current_choice(LOCKED_CHOICE).as_deref()) }
    }
}

/// What is under a point, looking from the top layer down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Nothing you can see and pick is there.
    Nothing,
    /// The topmost thing: the layer it is on and its id.
    Pick { layer_id: String, shape_id: String },
    /// The topmost thing is a pixel you can see, on this pixel layer.
    Pixels { layer_id: String },
    /// The topmost thing is a tile, on this tile map layer.
    Tiles { layer_id: String },
    /// The topmost thing is on a locked layer, and a click stops there.
    Stopped { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub seen: Seen,
    /// A locked layer had something there and was gone through to reach the answer.
    pub skipped_locked: bool,
}

/// Can this layer's shapes or pixels be seen (and so picked)? Hidden layers, see-through ones, reference layers, masks, layers in a hidden
/// folder and layers that are neither vector nor pixel ones are not.
pub fn layer_shows(doc: &Value, l: &Value) -> bool {
    if !jv::has(l, "visible") || jv::has(l, "reference") || jv::has(l, "mask") || !matches!(s(l, "kind").unwrap_or("vector"), "vector" | "pixel" | "tilemap") {
        return false;
    }
    if l.get("opacity").and_then(Value::as_f64).is_some_and(|o| o <= 0.0) {
        return false;
    }
    !(jv::has(l, "folder") && folder_chain(doc.get("folders"), s(l, "folder")).iter().any(|fo| !jv::has(fo, "visible")))
}

/// Is this layer locked, itself or by a folder it is in?
pub fn layer_locked(doc: &Value, l: &Value) -> bool {
    jv::has(l, "locked") || (jv::has(l, "folder") && folder_chain(doc.get("folders"), s(l, "folder")).iter().any(|fo| jv::has(fo, "locked")))
}

/// Is the pixel of this block at grid cell (x, y) one you can see?
pub fn block_seen(b: &Block, x: i64, y: i64) -> bool {
    let (bx, by) = (x - b.x, y - b.y);
    if bx < 0 || by < 0 || bx >= b.width as i64 || by >= b.height as i64 {
        return false;
    }
    b.pixels.get((by as usize * b.width + bx as usize) * 4 + 3).is_some_and(|a| *a != 0)
}

/// The topmost thing you can see at a point (`tol` is how far off still counts, in document pixels): layers from the top down, skipping the
/// ones that do not show, and the locked ones as `locked` says. `seen_at(layer, drawing)` says whether a pixel layer's drawing has a pixel you
/// can see at the point, or a tile map's has a tile there.
#[allow(clippy::too_many_arguments)]
pub fn look(doc: &Value, frame: f64, kinds: &ShapeKinds, x: f64, y: f64, tol: f64, locked: Locked, seen_at: &dyn Fn(&Value, &Value) -> bool) -> Looked {
    let mut skipped_locked = false;
    for l in list(doc, "layers").iter().rev() {
        if !layer_shows(doc, l) {
            continue;
        }
        let Some(d) = shown_drawing(doc, l, frame) else { continue };
        let layer_id = s(l, "id").unwrap_or("").to_string();
        let seen = match (s(l, "kind").unwrap_or("vector"), s(&d, "kind")) {
            ("vector", Some("vector")) => {
                let shapes = list(&d, "shapes");
                if shapes.is_empty() {
                    continue;
                }
                let Some(i) = HitIndex::new(doc, kinds, shapes).top_at(shapes, doc, kinds, x, y, tol) else { continue };
                Seen::Pick { layer_id, shape_id: s(&shapes[i], "id").unwrap_or("").to_string() }
            }
            ("pixel", Some("pixel")) if seen_at(l, &d) => Seen::Pixels { layer_id },
            ("tilemap", Some("tilemap")) if seen_at(l, &d) => Seen::Tiles { layer_id },
            _ => continue,
        };
        if layer_locked(doc, l) {
            match locked {
                Locked::Stop => return Looked { seen: Seen::Stopped { name: s(l, "name").unwrap_or("").to_string() }, skipped_locked },
                Locked::Through => {
                    skipped_locked = true;
                    continue;
                }
            }
        }
        return Looked { seen, skipped_locked };
    }
    Looked { seen: Seen::Nothing, skipped_locked }
}

/// What a click does about picking from any layer.
pub(super) enum Plan {
    /// Carry on as the tool always did, on the layer you are on.
    Normal,
    /// The topmost thing is on this other layer (the layer, the shape): the layer list goes there and the press runs again, or with Shift
    /// and something already picked, the shape joins the pick.
    Switch(String, String),
    /// The topmost thing is a pixel on this pixel layer (maybe the one you are on): Select picks pixels there.
    Pixels(String),
    /// The topmost thing is a tile on this tile map layer: the tile Select picks it.
    Tiles(String),
    /// The topmost thing is on a locked layer (named) and the click stops there.
    Stop(String),
}

/// The layer you are on is locked or hidden, so nothing can be picked or changed on it.
fn on_shut_layer(store: &Store) -> bool {
    super::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref()).1.is_some()
}

fn in_select_tool(store: &Store) -> bool {
    matches!(Tool::of(&store.ui().tool), Some(Tool::Select(_)))
}

impl Draw {
    /// Reads the options the selection tool takes from the remembered answers.
    pub(super) fn sync_select_prefs(&mut self, choices: &Choices) {
        self.sel.prefs = SelPrefs::read(choices);
    }

    /// Is the Transform box the thing in hand: the Transform tool, or a selection tool with its handles on?
    pub(super) fn xf_tool_active(&self, store: &Store) -> bool {
        store.ui().tool == "transform" || (self.sel.prefs.handles && in_select_tool(store))
    }

    /// Does the selection tool show the Transform handles right now: the option is on, it is a vector layer, and whole shapes are picked
    /// (picked points of a shape keep the select tool's own handles, which move just those points).
    pub fn sel_xf_shown(&mut self, store: &Store) -> bool {
        if !self.sel.prefs.handles || !in_select_tool(store) || super::many::spans(store).is_some() {
            return false;
        }
        let Some(d) = vector_drawing(store) else { return false };
        let id = s(&d, "id").unwrap_or("").to_string();
        let picked = store.ui().selection.clone();
        if picked.is_empty() || !self.sel.current_parts(&id, &picked).is_empty() {
            return false;
        }
        drop(d);
        self.xf_selection_box(store).is_some()
    }

    /// A press with the selection tool: when it lands on a Transform handle (or anywhere in the box while a change is open), the Transform
    /// code takes it. Anywhere else what is open lands first and the press goes on as a select press. True when the press was taken.
    pub(super) fn select_xf_down(&mut self, e: &ToolPointer, cx: &mut Cx) -> bool {
        if self.sel.lasso_open() || !self.sel_xf_shown(cx.store) {
            return false;
        }
        let Some(f) = self.xf_current_frame(cx.store) else { return false };
        let open = self.xf.session().is_some();
        match hit_box(&f, e.x, e.y, cx.zoom) {
            // The middle of the box and the pivot in it are a shape you drag, as they always were, until a change is open.
            Some(h) if open || !matches!(h, BoxHit::Move | BoxHit::Pivot) => {
                self.xf_down(e, cx);
                true
            }
            _ => {
                if self.xf_dirty() {
                    self.xf_land(cx);
                } else {
                    self.xf_cancel();
                }
                false
            }
        }
    }

    /// The arrow the pointer gets over a Transform handle of the selection tool, when it is over one.
    pub(super) fn select_xf_hover(&mut self, e: &ToolPointer, cx: &mut Cx) -> Option<Cursor> {
        if !self.sel_xf_shown(cx.store) {
            return None;
        }
        let f = self.xf_current_frame(cx.store)?;
        let open = self.xf.session().is_some();
        match hit_box(&f, e.x, e.y, cx.zoom) {
            None => None,
            Some(BoxHit::Move | BoxHit::Pivot) if !open => None,
            Some(_) => Some(self.xf_hover(e, cx)),
        }
    }

    /// What a click does about picking from any layer: look from the top down, and when the topmost thing is on another layer, plan to move
    /// the layer list there. The first time a click goes through a locked layer, the other way is offered (it does the usual thing meanwhile).
    ///
    /// On a locked or hidden layer there is nothing the tool could do there, so it looks whatever the option says.
    pub(super) fn auto_layer_plan(&self, e: &ToolPointer, cx: &Cx) -> Plan {
        if !self.sel.prefs.auto_layer && !on_shut_layer(cx.store) {
            return Plan::Normal;
        }
        let ui = cx.store.ui();
        let blobs = &cx.store.blobs;
        let doc = cx.store.doc();
        let seen_at = |l: &Value, d: &Value| {
            if s(d, "kind") == Some("tilemap") {
                let m = MapSession::new(doc, l, ui.frame, false);
                let (x, y) = m.cell(e.x, e.y);
                return x >= 0 && y >= 0 && x < m.columns && y < m.rows && m.cells.get((y * m.columns + x) as usize).is_some_and(|c| cell_key(*c) != 0);
            }
            let c = doc_to_pixel(e.x, e.y, jv::f_or(l, "pixelSize", 1.0).max(1.0));
            // Words kept on a pixel layer are there to be picked as much as its pixels are.
            block_seen(&block_of(Some(d), blobs, false).0, c.x, c.y) || fl_text::pixel::kept_text_at(d, c.x, c.y).is_some()
        };
        let looked = look(doc, ui.frame, &self.kinds, e.x, e.y, HIT_TOL / cx.zoom, self.sel.prefs.locked, &seen_at);
        if looked.skipped_locked && cx.choices.remembered_choice(LOCKED_CHOICE).is_none() {
            let _ = cx.choices.with_choice(LOCKED_CHOICE, |_| {}, &AskOpts { matters: None, gently: Some(Gently::Yes) });
        }
        match looked.seen {
            Seen::Nothing => Plan::Normal,
            Seen::Stopped { name } => Plan::Stop(name),
            Seen::Pick { layer_id, .. } if ui.active_layer_id.as_deref() == Some(layer_id.as_str()) => {
                let _ = layer_id;
                Plan::Normal
            }
            Seen::Pick { layer_id, shape_id } => Plan::Switch(layer_id, shape_id),
            Seen::Pixels { layer_id } => Plan::Pixels(layer_id),
            Seen::Tiles { layer_id } => Plan::Tiles(layer_id),
        }
    }

    /// A press of a pixel or tile Select on a layer that is locked or hidden: when it lands on something on a layer you can work on, the layer
    /// list goes there and the press carries on there, with the Select for that kind of layer. False when there is nothing to go to.
    pub(super) fn leave_shut_layer(&mut self, e: &ToolPointer, cx: &mut Cx) -> bool {
        self.sync_select_prefs(cx.choices);
        let tool = cx.store.ui().tool.clone();
        let way = tool.strip_prefix("pixel-select").unwrap_or("");
        let (layer_id, tool) = match self.auto_layer_plan(e, cx) {
            Plan::Normal => return false,
            Plan::Stop(name) => {
                self.hints.push(format!("That's on \"{name}\", which is locked. Unlock it in the timeline to select it."));
                return true;
            }
            // The same way of selecting where there is one: a lasso stays a lasso. The wand is only for pixels.
            Plan::Switch(id, _) => (id, if way == "-wand" { "select".to_string() } else { format!("select{way}") }),
            Plan::Pixels(id) => (id, if tool.starts_with("pixel-select") { tool } else { "pixel-select".to_string() }),
            Plan::Tiles(id) => (id, TILE_SELECT.to_string()),
        };
        self.set_pixel_selection(None, cx);
        set_selection(cx.store, Vec::new());
        cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id)), tool: Some(tool.clone()), ..Default::default() });
        self.live_changed = true;
        self.forget_select_click();
        // Never round and round: the press goes on only where there is something it can do.
        if on_shut_layer(cx.store) {
            return false;
        }
        if let Some(t) = Tool::of(&tool) {
            self.down(t, e, cx);
        }
        true
    }

    /// A click (not a drag) with Select on a pixel layer, when picking from any layer is on: the topmost thing you can see is picked and the
    /// layer list goes to its layer. Pixels are picked as pixels (all of that layer, or the piece clicked, as asked once); a vector shape
    /// switches to the vector Select and picks the shape. False when nothing is there, so the click does what it always did.
    pub(super) fn pixel_click_pick(&mut self, e: &ToolPointer, op: SelectOp, cx: &mut Cx) -> bool {
        self.sync_select_prefs(cx.choices);
        match self.auto_layer_plan(e, cx) {
            Plan::Normal => false,
            Plan::Stop(name) => {
                self.set_pixel_selection(None, cx);
                self.hints.push(format!("That's on \"{name}\", which is locked. Unlock it in the timeline to select it."));
                true
            }
            Plan::Switch(layer_id, _) => {
                self.set_pixel_selection(None, cx);
                set_selection(cx.store, Vec::new());
                cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id)), tool: Some("select".into()), ..Default::default() });
                self.live_changed = true;
                // This is the same click handed on, not a second one.
                self.forget_select_click();
                let t = Tool::Select(Way::Box);
                self.down(t, e, cx);
                self.up(e, cx);
                true
            }
            Plan::Pixels(layer_id) => self.pick_pixels_on(&layer_id, e, op, cx),
            Plan::Tiles(layer_id) => {
                self.set_pixel_selection(None, cx);
                self.pick_tile_on(layer_id, e, cx);
                true
            }
        }
    }

    /// Moves the layer list to this tile map and picks the tile under the pointer with the tile Select, as a click of its own would.
    fn pick_tile_on(&mut self, layer_id: String, e: &ToolPointer, cx: &mut Cx) {
        set_selection(cx.store, Vec::new());
        cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id)), tool: Some(TILE_SELECT.into()), ..Default::default() });
        self.live_changed = true;
        if let Some(t) = Tool::of(TILE_SELECT) {
            let plain = ToolPointer { shift: false, alt: false, modifier: false, ..*e };
            self.down(t, &plain, cx);
            self.up(&plain, cx);
        }
    }

    /// Picks the pixels you can see at the pointer on this pixel layer, moving the layer list there (and to the pixel Select) first when it is
    /// another layer. A pick on the layer you are on goes with the tool's own Add or Take away; on another layer it starts afresh.
    fn pick_pixels_on(&mut self, layer_id: &str, e: &ToolPointer, op: SelectOp, cx: &mut Cx) -> bool {
        let here = cx.store.ui().active_layer_id.as_deref() == Some(layer_id);
        if !here {
            self.set_pixel_selection(None, cx);
            set_selection(cx.store, Vec::new());
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id.to_string())), ..Default::default() });
            if cx.store.ui().active_layer_id.as_deref() != Some(layer_id) {
                return false;
            }
        }
        if !cx.store.ui().tool.starts_with("pixel-select") {
            cx.store.set_ui(UiPatch { tool: Some("pixel-select".into()), ..Default::default() });
        }
        if cx.choices.remembered_choice(PIXEL_PICK_CHOICE).is_none() {
            let _ = cx.choices.with_choice(PIXEL_PICK_CHOICE, |_| {}, &AskOpts { matters: None, gently: Some(Gently::Yes) });
        }
        let whole = cx.choices.current_choice(PIXEL_PICK_CHOICE).as_deref() != Some("piece");
        self.pick_pixels_here(e, if here { op } else { SelectOp::Replace }, whole, cx);
        true
    }

    /// Does what the plan says. True when the layer list moved, so the press should be run again on the new layer.
    pub(super) fn auto_layer_apply(&mut self, plan: Plan, e: &ToolPointer, cx: &mut Cx) -> bool {
        match plan {
            Plan::Normal => false,
            Plan::Pixels(layer_id) => {
                self.pick_pixels_on(&layer_id, e, SelectOp::Replace, cx);
                false
            }
            Plan::Tiles(layer_id) => {
                self.pick_tile_on(layer_id, e, cx);
                false
            }
            Plan::Stop(name) => {
                if !e.shift {
                    set_selection(cx.store, Vec::new());
                }
                self.hints.push(format!("That's on \"{name}\", which is locked. Unlock it in the timeline to select it."));
                self.live_changed = true;
                false
            }
            // Shift with something picked: the shape joins the pick, which now spans layers.
            Plan::Switch(layer_id, shape_id) if e.shift && (!cx.store.ui().selection.is_empty() || !cx.store.ui().elsewhere.is_empty()) => {
                self.span_toggle(&layer_id, &shape_id, cx);
                false
            }
            Plan::Switch(layer_id, _) => {
                // What was picked on the other layer does not carry over, so the click starts a pick of its own.
                set_selection(cx.store, Vec::new());
                cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id.clone())), ..Default::default() });
                self.live_changed = true;
                cx.store.ui().active_layer_id.as_deref() == Some(layer_id.as_str())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::draw::commands::SELECTION;
    use fl_doc::owners::Owners;
    use fl_pen::buttons::PointerType;
    use fl_pen::settings::PenSettings;
    use serde_json::json;

    fn rect(id: &str, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Value {
        json!({ "id": id, "type": "path", "paths": [{ "closed": true, "points": [{ "x": x0, "y": y0 }, { "x": x1, "y": y0 }, { "x": x1, "y": y1 }, { "x": x0, "y": y1 }] }], "fill": "#ff0000", "opacity": 1 })
    }

    fn layer(id: &str, drawing: &str) -> Value {
        json!({ "id": id, "name": id, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": format!("c{id}"), "start": 0, "length": 24, "drawingId": drawing }] })
    }

    /// A 100 by 100 page: square a on the lower layer, square b half over it on the upper one.
    fn doc_with(change: impl FnOnce(&mut Value)) -> Value {
        let mut doc = json!({
            "format": "frameling", "version": 5, "lineage": true, "id": "d", "name": "T", "width": 100, "height": 100, "fps": 12, "length": 24, "background": "#ffffff",
            "layers": [layer("low", "dl"), layer("high", "dh")],
            "drawings": {
                "dl": { "id": "dl", "kind": "vector", "shapes": [rect("a", (10.0, 10.0, 50.0, 50.0))] },
                "dh": { "id": "dh", "kind": "vector", "shapes": [rect("b", (30.0, 30.0, 70.0, 70.0))] }
            },
            "clips": [], "markers": [], "swatches": []
        });
        change(&mut doc);
        doc
    }

    fn look_at(doc: &Value, x: f64, y: f64, locked: Locked) -> Looked {
        look(doc, 0.0, &ShapeKinds::new(), x, y, 1.0, locked, &|_, _| false)
    }

    fn pick(layer: &str, shape: &str) -> Seen {
        Seen::Pick { layer_id: layer.into(), shape_id: shape.into() }
    }

    #[test]
    fn a_click_sees_the_topmost_thing_and_the_layer_it_is_on() {
        let doc = doc_with(|_| {});
        assert_eq!(look_at(&doc, 20.0, 20.0, Locked::Through).seen, pick("low", "a"));
        // Where they overlap the upper layer is in front.
        assert_eq!(look_at(&doc, 40.0, 40.0, Locked::Through).seen, pick("high", "b"));
        assert_eq!(look_at(&doc, 60.0, 60.0, Locked::Through).seen, pick("high", "b"));
        assert_eq!(look_at(&doc, 90.0, 90.0, Locked::Through).seen, Seen::Nothing);
    }

    #[test]
    fn what_you_cannot_see_is_never_picked() {
        let hidden = doc_with(|d| d["layers"][1]["visible"] = json!(false));
        assert_eq!(look_at(&hidden, 40.0, 40.0, Locked::Through).seen, pick("low", "a"));
        assert_eq!(look_at(&hidden, 60.0, 60.0, Locked::Through).seen, Seen::Nothing);
        let reference = doc_with(|d| d["layers"][1]["reference"] = json!(true));
        assert_eq!(look_at(&reference, 40.0, 40.0, Locked::Through).seen, pick("low", "a"));
        let mask = doc_with(|d| d["layers"][1]["mask"] = json!(true));
        assert_eq!(look_at(&mask, 40.0, 40.0, Locked::Through).seen, pick("low", "a"));
        let pixel = doc_with(|d| d["layers"][1]["kind"] = json!("pixel"));
        assert_eq!(look_at(&pixel, 40.0, 40.0, Locked::Through).seen, pick("low", "a"));
        // A layer in a folder that is switched off is hidden with it.
        let folded = doc_with(|d| {
            d["folders"] = json!({ "f1": { "id": "f1", "name": "F", "visible": false, "locked": false } });
            d["layers"][1]["folder"] = json!("f1");
        });
        assert_eq!(look_at(&folded, 40.0, 40.0, Locked::Through).seen, pick("low", "a"));
        let shown = doc_with(|d| {
            d["folders"] = json!({ "f1": { "id": "f1", "name": "F", "visible": true, "locked": false } });
            d["layers"][1]["folder"] = json!("f1");
        });
        assert_eq!(look_at(&shown, 40.0, 40.0, Locked::Through).seen, pick("high", "b"));
    }

    #[test]
    fn a_locked_layer_is_gone_through_or_stops_the_click_as_asked() {
        let locked = doc_with(|d| d["layers"][1]["locked"] = json!(true));
        let through = look_at(&locked, 40.0, 40.0, Locked::Through);
        assert_eq!(through.seen, pick("low", "a"));
        assert!(through.skipped_locked, "it says a locked layer was gone through");
        // Nothing underneath: nothing is picked, and it still says so.
        let alone = look_at(&locked, 60.0, 60.0, Locked::Through);
        assert_eq!((alone.seen, alone.skipped_locked), (Seen::Nothing, true));
        let stop = look_at(&locked, 40.0, 40.0, Locked::Stop);
        assert_eq!(stop.seen, Seen::Stopped { name: "high".into() });
        // A click that misses the locked layer's shapes is not stopped by it.
        assert_eq!(look_at(&locked, 20.0, 20.0, Locked::Stop).seen, pick("low", "a"));
        // A locked folder locks what is in it.
        let by_folder = doc_with(|d| {
            d["folders"] = json!({ "f1": { "id": "f1", "name": "F", "visible": true, "locked": true } });
            d["layers"][1]["folder"] = json!("f1");
        });
        assert_eq!(look_at(&by_folder, 40.0, 40.0, Locked::Stop).seen, Seen::Stopped { name: "high".into() });
    }

    #[test]
    fn the_options_are_on_unless_they_say_off() {
        assert!(is_on(None) && is_on(Some("on")) && is_on(Some("whatever")));
        assert!(!is_on(Some("off")));
        assert_eq!(Locked::of(None), Locked::Through);
        assert_eq!(Locked::of(Some("stop")), Locked::Stop);
        let p = SelPrefs::default();
        assert!(p.handles && p.auto_layer && p.locked == Locked::Through);
    }

    #[test]
    fn the_options_are_remembered_answers_that_start_on_and_the_three_questions_exist() {
        let c = choices();
        let p = SelPrefs::read(&c);
        assert_eq!(p, SelPrefs::default());
        c.set_choice(HANDLES_CHOICE, Some("off"));
        c.set_choice(AUTO_LAYER_CHOICE, Some("off"));
        c.set_choice(LOCKED_CHOICE, Some("stop"));
        assert_eq!(SelPrefs::read(&c), SelPrefs { handles: false, auto_layer: false, locked: Locked::Stop });
    }

    // ------------------------------------------------------------ the tool

    fn choices() -> Choices {
        let (_, defs) = crate::app::shell::data::load_catalogue();
        let c = Choices::new(Owners::new(), None);
        for d in defs {
            c.register_choice(d);
        }
        c
    }

    fn ptr(x: f64, y: f64, shift: bool) -> ToolPointer {
        ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None }
    }

    struct Run {
        store: Store,
        draw: Draw,
        choices: Choices,
        pen: PenSettings,
    }

    impl Run {
        fn new(doc: &Value, active: &str, selected: &[&str]) -> Run {
            let mut store = Store::new(doc.clone());
            store.set_ui(UiPatch { tool: Some("select".into()), active_layer_id: Some(Some(active.into())), selection: Some(selected.iter().map(|s| s.to_string()).collect()), ..Default::default() });
            let mut draw = Draw::new();
            draw.snap.snap_draw = false;
            Run { store, draw, choices: choices(), pen: PenSettings::default() }
        }

        fn off(self, id: &str) -> Run {
            self.choices.set_choice(id, Some("off"));
            self
        }

        fn cx(&mut self) -> (Cx<'_>, &mut Draw) {
            (Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false }, &mut self.draw)
        }

        /// A press, the pointer along the way, and the let go.
        fn drag(&mut self, from: (f64, f64), to: (f64, f64), shift: bool) {
            let (mut cx, draw) = self.cx();
            let t = Tool::of("select").unwrap();
            draw.down(t, &ptr(from.0, from.1, shift), &mut cx);
            for k in 1..=4 {
                let f = k as f64 / 4.0;
                draw.move_to(&ptr(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f, shift), &mut cx);
            }
            draw.up(&ptr(to.0, to.1, shift), &mut cx);
            drop(cx);
            self.settle();
        }

        fn click(&mut self, at: (f64, f64)) {
            self.drag(at, at, false);
        }

        fn settle(&mut self) {
            for _ in 0..3 {
                let (mut cx, draw) = self.cx();
                draw.frame(&mut cx);
            }
        }

        fn selection(&self) -> Vec<String> {
            self.store.ui().selection.clone()
        }

        fn active(&self) -> String {
            self.store.ui().active_layer_id.clone().unwrap_or_default()
        }

        fn bounds(&self, drawing: &str, id: &str) -> (f64, f64, f64, f64) {
            let shapes: Vec<Value> = self.store.doc()["drawings"][drawing]["shapes"].as_array().unwrap().iter().filter(|s| s["id"] == id).cloned().collect();
            let b = fl_doc::shape_geom::shapes_bounds(self.store.doc(), &self.draw.kinds, &shapes).expect("a box");
            (b.x, b.y, b.x + b.w, b.y + b.h)
        }

        fn enter(&mut self) {
            let (mut cx, draw) = self.cx();
            assert!(draw.xf_enter(&mut cx), "something was open to apply");
            drop(cx);
            self.settle();
        }
    }

    fn near(got: (f64, f64, f64, f64), want: (f64, f64, f64, f64)) {
        let d = (got.0 - want.0).abs().max((got.1 - want.1).abs()).max((got.2 - want.2).abs()).max((got.3 - want.3).abs());
        assert!(d < 0.01, "got {got:?}, want {want:?}");
    }

    #[test]
    fn a_click_on_something_on_another_layer_picks_it_and_the_layer_list_follows() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &[]);
        run.click((60.0, 60.0));
        assert_eq!((run.selection(), run.active()), (vec!["b".to_string()], "high".to_string()));
        // And back down to the layer below.
        run.click((20.0, 20.0));
        assert_eq!((run.selection(), run.active()), (vec!["a".to_string()], "low".to_string()));
        // Where they overlap, the one in front.
        run.click((40.0, 40.0));
        assert_eq!((run.selection(), run.active()), (vec!["b".to_string()], "high".to_string()));
        // Nothing there: nothing picked, and the layer stays.
        run.click((90.0, 90.0));
        assert_eq!((run.selection(), run.active()), (Vec::<String>::new(), "high".to_string()));
    }

    #[test]
    fn with_picking_from_any_layer_off_a_click_only_picks_from_the_layer_you_are_on() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &[]).off(AUTO_LAYER_CHOICE);
        run.click((60.0, 60.0));
        assert_eq!((run.selection(), run.active()), (Vec::<String>::new(), "low".to_string()));
        run.click((40.0, 40.0));
        assert_eq!((run.selection(), run.active()), (vec!["a".to_string()], "low".to_string()));
    }

    #[test]
    fn a_locked_layer_in_hand_never_stops_a_pick_on_another() {
        for kind in ["vector", "pixel", "tilemap"] {
            for auto in ["on", "off"] {
                let doc = doc_with(|d| {
                    d["layers"][0]["locked"] = json!(true);
                    if kind != "vector" {
                        d["layers"][0] = json!({ "id": "low", "name": "low", "kind": kind, "pixelSize": 1, "visible": true, "locked": true, "opacity": 1, "cels": [] });
                    }
                });
                let tool = match kind { "pixel" => "pixel-select", "tilemap" => TILE_SELECT, _ => "select" };
                let mut run = Run::new(&doc, "low", &[]);
                run.choices.set_choice(AUTO_LAYER_CHOICE, Some(auto));
                run.store.set_ui(UiPatch { tool: Some(tool.into()), ..Default::default() });
                // A press, a drag and the let go: the shape is picked and goes with the pointer, all in the one go.
                let (mut cx, draw) = run.cx();
                draw.down(Tool::of(tool).unwrap(), &ptr(60.0, 60.0, false), &mut cx);
                draw.move_to(&ptr(65.0, 60.0, false), &mut cx);
                draw.move_to(&ptr(70.0, 60.0, false), &mut cx);
                draw.up(&ptr(70.0, 60.0, false), &mut cx);
                drop(cx);
                run.settle();
                assert_eq!((run.selection(), run.active()), (vec!["b".to_string()], "high".to_string()), "{kind} {auto}");
                assert_eq!(run.store.ui().tool, "select");
                assert!(run.draw.hints.is_empty(), "{kind} {auto}: {:?}", run.draw.hints);
                near(run.bounds("dh", "b"), (40.0, 30.0, 80.0, 70.0));
            }
        }
    }

    #[test]
    fn hidden_layers_are_skipped_and_locked_ones_go_by_the_answer() {
        let mut run = Run::new(&doc_with(|d| d["layers"][1]["visible"] = json!(false)), "low", &[]);
        run.click((40.0, 40.0));
        assert_eq!((run.selection(), run.active()), (vec!["a".to_string()], "low".to_string()));
        let locked = doc_with(|d| d["layers"][1]["locked"] = json!(true));
        let mut run = Run::new(&locked, "low", &[]);
        run.click((40.0, 40.0));
        assert_eq!((run.selection(), run.active()), (vec!["a".to_string()], "low".to_string()), "the click went through the locked layer");
        // With the answer "stop" the click stops there and says why.
        let mut run = Run::new(&locked, "low", &["a"]);
        run.choices.set_choice(LOCKED_CHOICE, Some("stop"));
        run.click((40.0, 40.0));
        assert_eq!((run.selection(), run.active()), (Vec::<String>::new(), "low".to_string()));
        assert!(run.draw.hints.iter().any(|h| h.contains("locked")), "{:?}", run.draw.hints);
    }

    #[test]
    fn a_picked_shape_has_the_transform_handles_and_a_drag_of_one_waits_to_be_applied() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]);
        near(run.bounds("dl", "a"), (10.0, 10.0, 50.0, 50.0));
        // Drag the bottom right corner out: it is a Transform change, open, with the document as it was.
        run.drag((50.0, 50.0), (70.0, 70.0), false);
        assert!(run.draw.xf_dirty(), "a change is open");
        assert!(run.draw.holds_enter(), "Enter is for applying it, not for playing");
        near(run.bounds("dl", "a"), (10.0, 10.0, 50.0, 50.0));
        assert!(!run.store.can_undo());
        // Enter keeps it, as one step.
        run.enter();
        near(run.bounds("dl", "a"), (10.0, 10.0, 70.0, 70.0));
        assert!(!run.draw.xf_dirty());
        run.store.undo();
        near(run.bounds("dl", "a"), (10.0, 10.0, 50.0, 50.0));
        assert!(!run.store.can_undo(), "the whole change was one step");
    }

    #[test]
    fn the_handles_have_slant_squash_and_turn_too() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]);
        // The middle of the right side squashes the box sideways.
        run.drag((50.0, 30.0), (70.0, 30.0), false);
        run.enter();
        near(run.bounds("dl", "a"), (10.0, 10.0, 70.0, 50.0));
        // The round knob turns it: a quarter turn about the centre makes a wide box tall.
        let mut run = Run::new(&doc_with(|d| d["drawings"]["dl"]["shapes"][0] = rect("a", (10.0, 20.0, 50.0, 40.0))), "low", &["a"]);
        run.drag((30.0, 20.0 - 28.0), (30.0 + 28.0, 30.0), false);
        run.enter();
        let b = run.bounds("dl", "a");
        assert!((b.2 - b.0 - 20.0).abs() < 0.5 && (b.3 - b.1 - 40.0).abs() < 0.5, "turned a quarter: {b:?}");
    }

    #[test]
    fn clicking_away_applies_what_is_open_and_then_picks() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]);
        run.drag((50.0, 50.0), (60.0, 60.0), false);
        assert!(run.draw.xf_dirty());
        // A click on the other layer's shape: the change lands first, then the click picks it.
        run.click((69.0, 69.0));
        near(run.bounds("dl", "a"), (10.0, 10.0, 60.0, 60.0));
        assert_eq!((run.selection(), run.active()), (vec!["b".to_string()], "high".to_string()));
        assert!(!run.draw.xf_dirty());
    }

    #[test]
    fn then_you_can_transform_what_you_clicked_straight_away() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &[]);
        run.click((60.0, 60.0));
        assert_eq!(run.active(), "high");
        // b is 30..70: drag its far corner.
        run.drag((70.0, 70.0), (90.0, 90.0), false);
        run.enter();
        near(run.bounds("dh", "b"), (30.0, 30.0, 90.0, 90.0));
        near(run.bounds("dl", "a"), (10.0, 10.0, 50.0, 50.0));
    }

    #[test]
    fn with_the_handles_off_select_keeps_its_own_which_land_at_once() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]).off(HANDLES_CHOICE);
        run.drag((50.0, 50.0), (70.0, 70.0), false);
        assert!(!run.draw.xf_dirty(), "no Transform change is open");
        near(run.bounds("dl", "a"), (10.0, 10.0, 70.0, 70.0));
        assert!(run.store.can_undo());
    }

    #[test]
    fn the_middle_of_a_picked_shape_is_still_a_shape_to_drag_not_the_pivot() {
        let mut run = Run::new(&doc_with(|d| d["drawings"]["dh"]["shapes"][0] = rect("b", (60.0, 60.0, 90.0, 90.0))), "low", &["a"]);
        // The pivot sits at the middle (30, 30); with no change open a press there moves the shape the way Select always did.
        run.drag((30.0, 30.0), (40.0, 35.0), false);
        assert!(!run.draw.xf_dirty());
        // It moved (a little snapping may nudge it), and landed at once.
        let b = run.bounds("dl", "a");
        assert!(b.0 > 15.0 && b.2 - b.0 == 40.0 && run.store.can_undo(), "{b:?}");
    }

    #[test]
    fn picked_points_of_a_shape_keep_the_select_tools_own_handles() {
        let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]);
        {
            let (cx, draw) = run.cx();
            let mut parts = crate::app::draw::pick::PartMap::new();
            parts.insert("a".to_string(), Default::default());
            draw.sel.set_parts("dl", &["a".to_string()], parts);
            assert!(!draw.sel_xf_shown(cx.store), "just the bit picked: no Transform handles");
        }
        let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]);
        let (cx, draw) = run.cx();
        assert!(draw.sel_xf_shown(cx.store));
    }

    #[test]
    fn the_handles_are_the_select_tools_only_when_the_option_is_on() {
        for (tool, on, want) in [("select", true, true), ("select-lasso", true, true), ("select", false, false), ("brush", true, false)] {
            let mut run = Run::new(&doc_with(|_| {}), "low", &["a"]);
            run.store.set_ui(UiPatch { tool: Some(tool.into()), ..Default::default() });
            if !on {
                run.choices.set_choice(HANDLES_CHOICE, Some("off"));
            }
            run.settle();
            let (cx, draw) = run.cx();
            assert_eq!(draw.sel_xf_shown(cx.store), want, "{tool} on={on}");
        }
    }

    #[test]
    fn the_toggles_are_commands_in_the_palette() {
        let ids: Vec<&str> = SELECTION.iter().map(|(c, _)| *c).collect();
        let _ = ids;
        let json: Value = serde_json::from_str(include_str!("../../../../../data/registry/commands.json")).unwrap();
        for id in ["select.handles", "select.autoLayer"] {
            assert!(json.as_array().unwrap().iter().any(|c| c["id"] == id && c["hasChecked"] == true), "{id}");
        }
    }
}
