//! Artboard actions on the store, each one undo step with today's label (`src/artboards/ops.ts`). Also keeps the view steady
//! when the open artboard changes (by a click, the panel, undo or redo), and remembers the frame, layer and selection each
//! artboard was left on.

use std::collections::HashMap;
use std::rc::Rc;

use fl_format::patch::Seg;
use serde_json::Value;

use super::*;
use crate::doc::find_layer;
use crate::draft::Draft;
use crate::select::existing_selection;
use crate::shape_kinds::ShapeKinds;
use crate::store::{Rerun, Store, UiPatch, UpdateOpts};
use crate::tl::effects_edit::{Drop, Node};
use crate::tl::MAX_FPS;

#[derive(Clone, Debug)]
struct Mem {
    frame: f64,
    layer: Option<String>,
    selection: Vec<String>,
}

#[derive(Clone, Debug)]
struct Seen {
    doc_id: String,
    active: String,
    x: f64,
    y: f64,
}

/// What the view remembers about the boards: the frame, layer and selection each was left on, and where the open one sat on the
/// pasteboard, so a change of the open board moves the view by the distance between them and nothing jumps.
#[derive(Default)]
pub struct BoardView {
    memory: HashMap<String, Mem>,
    seen: Option<Seen>,
}

impl BoardView {
    pub fn new() -> BoardView {
        BoardView::default()
    }

    /// For tests: forget what was seen.
    pub fn reset(&mut self) {
        self.seen = None;
        self.memory.clear();
    }

    /// `rememberedFrame`: the frame an artboard that isn't open was left on (for drawing it on the pasteboard).
    pub fn remembered_frame(&self, id: &str, length: f64) -> f64 {
        0f64.max((length - 1.0).min(self.memory.get(id).map_or(0.0, |m| m.frame)))
    }

    /// The frame each board was left on, by id (for drawing the boards that are not open).
    pub fn frames(&self) -> HashMap<String, f64> {
        self.memory.iter().map(|(k, m)| (k.clone(), m.frame)).collect()
    }

    /// `onStore`, and the memory of the open artboard's frame, layer and selection: call after any change of the store.
    pub fn sync(&mut self, s: &mut Store) {
        if s.nested_tag().is_some() {
            return;
        }
        let doc = s.doc();
        if !list(doc, "editing").is_empty() {
            return;
        }
        let a = active_artboard(doc);
        let (aid, ax, ay) = (s_or_empty(&a, "id").to_string(), f(&a, "x"), f(&a, "y"));
        let prev = self.seen.replace(Seen { doc_id: s_or_empty(doc, "id").to_string(), active: aid.clone(), x: ax, y: ay });
        let same_doc = prev.as_ref().is_some_and(|p| p.doc_id == s_or_empty(doc, "id"));
        match prev {
            Some(p) if same_doc && p.active != aid => {
                // The stage is now the other artboard: move the view by the distance between them so nothing jumps.
                let ui = s.ui();
                let old = find_artboard(doc, &p.active);
                let dx = (ax - old.as_ref().map_or(p.x, |o| f(o, "x"))) * ui.zoom;
                let dy = (ay - old.as_ref().map_or(p.y, |o| f(o, "y"))) * ui.zoom;
                let m = self.memory.get(&aid).cloned();
                let top = list(doc, "layers").last().map(|l| s_or_empty(l, "id").to_string());
                let layer = match &m {
                    Some(m) if m.layer.as_deref().is_some_and(|l| find_layer(doc, Some(l)).is_some()) => m.layer.clone(),
                    _ => top,
                };
                let frame = 0f64.max((f(doc, "length") - 1.0).min(m.as_ref().map_or(0.0, |m| m.frame)));
                // What was selected here when it was left comes back, for the shapes that are still there.
                let selection = match &m {
                    Some(m) if !m.selection.is_empty() => existing_selection(doc, layer.as_deref(), frame, &m.selection),
                    _ => vec![],
                };
                let (px, py) = (ui.pan_x + dx, ui.pan_y + dy);
                s.set_ui(UiPatch { frame: Some(frame), active_layer_id: Some(layer), selection: Some(selection), playing: Some(false), pan_x: Some(px), pan_y: Some(py), ..Default::default() });
            }
            _ if !same_doc => self.memory.clear(),
            _ => {}
        }
        // The open artboard's frame, layer and selection, kept up to date so going back finds them.
        let ui = s.ui();
        self.memory.insert(aid, Mem { frame: ui.frame, layer: ui.active_layer_id.clone(), selection: ui.selection.clone() });
    }

    /// Keeps the view where it is on screen after the open board moved on the pasteboard, by moving the view the same way.
    fn follow_open(&mut self, s: &mut Store, dx: f64, dy: f64) {
        let ui = s.ui();
        let (px, py) = (ui.pan_x + dx * ui.zoom, ui.pan_y + dy * ui.zoom);
        s.set_ui(UiPatch { pan_x: Some(px), pan_y: Some(py), ..Default::default() });
    }
}

fn is_top(s: &Store) -> bool {
    list(s.doc(), "editing").is_empty() && s.nested_tag().is_none()
}

/// The recipe that opens an artboard (the same one runs for Undo and Redo of a look).
fn go(to: String) -> Rc<dyn Fn(&mut Draft)> {
    Rc::new(move |d: &mut Draft| {
        let mut doc = d.doc().clone();
        // Only the places a switch touches are put aside.
        if switch_artboard(&mut doc, &to) {
            for k in ["width", "height", "background", "length", "fps", "layers", "clips", "markers", "flow", "audio", "guides", "inOut", "perspective", "artboards", "activeArtboard"] {
                d.put_key(&[], k, doc.get(k).cloned());
            }
        }
    })
}

/// The things the artboard actions do to the store. Each is one undo step.
pub struct BoardOps<'a> {
    pub store: &'a mut Store,
    pub view: &'a mut BoardView,
}

impl<'a> BoardOps<'a> {
    pub fn new(store: &'a mut Store, view: &'a mut BoardView) -> BoardOps<'a> {
        BoardOps { store, view }
    }

    fn update<R>(&mut self, label: &str, coalesce: Option<String>, recipe: impl FnOnce(&mut Value, &mut Vec<BlobCopy>) -> R) -> R {
        let mut out: Option<R> = None;
        let mut copies: Vec<BlobCopy> = Vec::new();
        let version = self.store.doc_version;
        self.store.update(label, |d| out = Some(recipe(d.root(), &mut copies)), UpdateOpts { coalesce, ..Default::default() });
        if self.store.doc_version != version {
            for c in copies {
                c.apply(&mut self.store.blobs);
            }
        }
        // Today's store tells the view after every change, so what it holds about the open board is up to date.
        self.view.sync(self.store);
        out.expect("the recipe ran")
    }

    /// `goToArtboard`: opens an artboard to draw on. A look, not an edit: it stays out of Undo's stops and the file isn't marked as
    /// changed. History keeps just the two ids and runs the switch again for Undo and Redo.
    pub fn go_to(&mut self, id: &str) {
        if !is_top(self.store) {
            return;
        }
        self.view.sync(self.store);
        let doc = self.store.doc();
        if active_id(doc) == id {
            return;
        }
        let Some(a) = find_artboard(doc, id) else { return };
        let name = s_or_empty(&a, "name").to_string();
        let from = active_id(doc);
        // Without the artboard list in place the first switch would also make it, which two ids can't take back.
        let plain = !list(doc, "artboards").is_empty() && has(doc, "activeArtboard");
        let redo = go(id.to_string());
        let opts = UpdateOpts { view: true, rerun: plain.then(|| Rerun { undo: go_box(from), redo: go_box(id.to_string()) }), ..Default::default() };
        self.store.update(&format!("Go to \"{name}\""), |d| redo(d), opts);
        self.view.sync(self.store);
    }

    /// `newArtboard`: adds an artboard beside the others (and opens it when `open`).
    pub fn new_artboard(&mut self, o: &NewBoard, open: bool) -> Option<String> {
        if !is_top(self.store) {
            return None;
        }
        self.view.sync(self.store);
        let id = self.update("New artboard", None, |d, _| add_artboard(d, o));
        self.view.sync(self.store);
        if open {
            self.go_to(&id);
        }
        Some(id)
    }

    /// `duplicateArtboardById`.
    pub fn duplicate(&mut self, id: Option<&str>) -> Option<String> {
        if !is_top(self.store) {
            return None;
        }
        let id = id.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        let r = self.update("Duplicate artboard", None, |d, c| duplicate_artboard(d, &id, c));
        self.view.sync(self.store);
        r
    }

    /// `deleteArtboardById`: false when it can't go (the last one stays; the caller says why).
    pub fn delete(&mut self, id: Option<&str>) -> bool {
        if !is_top(self.store) {
            return false;
        }
        self.view.sync(self.store);
        let doc = self.store.doc();
        if artboards_of(doc).len() < 2 {
            return false;
        }
        let id = id.map(str::to_string).unwrap_or_else(|| active_id(doc));
        let name = find_artboard(doc, &id).map(|a| s_or_empty(&a, "name").to_string()).unwrap_or_else(|| "artboard".into());
        let ok = self.update(&format!("Delete \"{name}\""), None, |d, _| delete_artboard(d, &id));
        self.view.sync(self.store);
        ok
    }

    pub fn rename(&mut self, id: &str, name: &str) {
        let n = fl_format::load::js::trim(name);
        if n.is_empty() || find_artboard(self.store.doc(), id).is_some_and(|a| s_or_empty(&a, "name") == n) {
            return;
        }
        self.update("Rename artboard", None, |d, _| rename_artboard(d, id, name));
    }

    pub fn set_export_name(&mut self, id: &str, name: &str) {
        self.update("Artboard export name", Some(format!("ab-export-{id}")), |d, _| set_export_name(d, id, name));
    }

    pub fn reorder(&mut self, id: &str, to: usize) {
        self.update("Reorder artboards", None, |d, _| reorder_artboard(d, id, to as f64));
    }

    /// Puts an artboard (the open one, when none is named) in a new folder, inside the one it is in.
    pub fn make_folder(&mut self, id: Option<&str>) -> Option<String> {
        if !is_top(self.store) {
            return None;
        }
        let id = id.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        self.update("Put artboard in a folder", None, |d, _| folders::make_folder(d, &[id]))
    }

    /// Puts a folder in a new folder of its own.
    pub fn wrap_folder(&mut self, folder: &str) -> Option<String> {
        self.update("Put the folder in a new folder", None, |d, _| folders::wrap_folder(d, folder))
    }

    pub fn ungroup_folder(&mut self, folder: &str) -> bool {
        self.update("Take artboards out of folder", None, |d, _| folders::ungroup_folder(d, folder))
    }

    pub fn rename_folder(&mut self, folder: &str, name: &str) -> bool {
        self.update("Rename folder", None, |d, _| folders::rename_folder(d, folder, name))
    }

    /// Moves an artboard or a folder in the list: what a drag in the panel does.
    pub fn move_node(&mut self, n: &Node, target: &Node, at: Drop) -> bool {
        self.update("Reorder artboards", None, |d, _| folders::move_node(d, n, target, at))
    }

    /// One place up or down the list, in and out of folders as they come.
    pub fn step_node(&mut self, n: &Node, up: bool) -> bool {
        self.update("Reorder artboards", None, |d, _| folders::step_node(d, n, up))
    }

    pub fn nest_node(&mut self, n: &Node) -> bool {
        self.update("Put in the folder next to it", None, |d, _| folders::nest_node(d, n))
    }

    pub fn outdent_node(&mut self, n: &Node) -> bool {
        self.update("Take out of its folder", None, |d, _| folders::outdent_node(d, n))
    }

    /// `moveArtboardTo`: moves an artboard on the pasteboard. Moving the open one moves the view with it, so it slides on screen.
    pub fn move_to(&mut self, id: &str, x: f64, y: f64, coalesce: Option<String>) {
        let doc = self.store.doc();
        let Some(a) = find_artboard(doc, id) else { return };
        if f(&a, "x") == round(x) && f(&a, "y") == round(y) {
            return;
        }
        let open = active_id(doc) == id;
        let (dx, dy) = (round(x) - f(&a, "x"), round(y) - f(&a, "y"));
        self.store.update(
            "Move artboard",
            |d| {
                ensure_in(d);
                if let Some(i) = list(d.doc(), "artboards").iter().position(|b| s_or_empty(b, "id") == id) {
                    if let Some(Value::Object(o)) = d.at(&[Seg::from("artboards"), Seg::from(i)]) {
                        o.insert("x".into(), num(round(x)));
                        o.insert("y".into(), num(round(y)));
                    }
                }
            },
            UpdateOpts { coalesce, ..Default::default() },
        );
        self.view.sync(self.store);
        if open {
            self.view.follow_open(self.store, dx, dy);
        }
    }

    pub fn set_background(&mut self, id: &str, color: Option<&str>) {
        let variation = find_artboard(self.store.doc(), id).is_some_and(|a| has(&a, "variationOf"));
        let col = color.map(str::to_string);
        self.update("Artboard background", Some(format!("ab-bg-{id}")), |d, _| {
            if variation {
                variation_ops::change_variation(d, id, &|c| crate::jv::with(c, "background", col.clone().map(Value::String).unwrap_or(Value::Null)));
            } else {
                set_artboard_background(d, id, col.as_deref());
            }
        });
    }

    pub fn set_rate(&mut self, id: &str, fps: f64) {
        self.update("Change artboard speed (frames per second)", Some(format!("ab-fps-{id}")), |d, _| set_artboard_rate(d, id, fps));
    }

    /// `sameSpeedForAll`: gives every artboard the speed of the open one. Originals first, so a variation that follows one follows it.
    pub fn same_speed_for_all(&mut self) -> f64 {
        let n = f(self.store.doc(), "fps");
        self.update("Give every artboard the same speed", None, |d, _| {
            let l = artboards_of(d).to_vec();
            for a in l.iter().filter(|a| !has(a, "variationOf")) {
                set_artboard_rate(d, s_or_empty(a, "id"), n);
            }
            for a in l.iter().filter(|a| has(a, "variationOf")) {
                set_artboard_rate(d, s_or_empty(a, "id"), n);
            }
        });
        n
    }

    /// `arrangeAll`: lines the boards up; the open one keeps its place on screen by the view moving.
    pub fn arrange_all(&mut self, columns: usize) {
        self.view.sync(self.store);
        self.update("Line up artboards", None, |d, _| arrange_artboards(d, columns));
    }

    /// `resizeArtboard`: makes an artboard a new size. The anchor says which side the drawing stays on; `at` is its new corner on the
    /// pasteboard (so dragging the left edge keeps the drawing where it is). Pixel and tile layers move by whole pixels and tiles, as
    /// the page size does.
    pub fn resize(&mut self, id: &str, w: f64, h: f64, anchor: &str, at: Option<(f64, f64)>, kinds: &ShapeKinds) -> Option<bool> {
        if !is_top(self.store) {
            return Some(false);
        }
        self.view.sync(self.store);
        let doc = self.store.doc();
        let a = find_artboard(doc, id)?;
        let (sw, sh) = size_of(doc, &a);
        let (w2, h2) = (1f64.max(round(w)), 1f64.max(round(h)));
        if w2 == sw && h2 == sh && at.is_none_or(|p| p.0 == f(&a, "x") && p.1 == f(&a, "y")) {
            return Some(false);
        }
        let open = active_id(doc) == id;
        let (nx, ny) = (round(at.map_or(f(&a, "x"), |p| p.0)), round(at.map_or(f(&a, "y"), |p| p.1)));
        let (ox, oy) = (f(&a, "x"), f(&a, "y"));
        let view = artboard_doc(doc, id);
        let reframe = list(doc, "artboards").iter().any(|b| s(b, "variationOf") == Some(id));
        let _ = reframe;
        let mut with_drawings = view.clone();
        if let Some(ds) = doc.get("drawings") {
            crate::jv::with(&with_drawings, "drawings", ds.clone()).clone_into(&mut with_drawings);
        }
        let (out, made) = if w2 == sw && h2 == sh {
            (with_drawings, Vec::new())
        } else {
            let r = crate::page_resize::resize_canvas_with(&with_drawings, kinds, w2, h2, anchor, &self.store.blobs);
            (r.doc, r.copies)
        };
        self.update("Artboard size", None, |d, copies| {
            copies.extend(made);
            ensure_artboards(d);
            let c = take_content(&out);
            let i = idx_of(d, id);
            let closed = i.is_some_and(|i| list(d, "artboards")[i].get("content").is_some_and(|c| truthy(Some(c))));
            if open || !closed {
                put_content(d, &c);
            } else if let Some(i) = i {
                set_key(&mut boards_mut(d)[i], "content", c);
            }
            if let (Some(Value::Object(od)), Some(Value::Object(nd))) = (out.get("drawings"), d.get_mut("drawings")) {
                for (k, v) in od {
                    if nd.get(k) != Some(v) {
                        nd.insert(k.clone(), v.clone());
                    }
                }
            }
            if let Some(i) = idx_of(d, id) {
                let b = &mut boards_mut(d)[i];
                set_key(b, "x", num(nx));
                set_key(b, "y", num(ny));
            }
        });
        if open && (nx != ox || ny != oy) {
            self.view.follow_open(self.store, nx - ox, ny - oy);
        }
        Some(true)
    }

    /// `makeVariationOf`: a linked copy of an artboard (of its original, for a variation), beside it and not opened.
    pub fn make_variation(&mut self, from: Option<&str>) -> Option<String> {
        if !is_top(self.store) || shared::why_no_variation(self.store.doc()).is_some() {
            return None;
        }
        self.view.sync(self.store);
        let from = from.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        find_artboard(self.store.doc(), &from)?;
        let id = self.update("Make a variation", None, |d, c| variation_ops::make_variation(d, &from, None, c));
        self.view.sync(self.store);
        id
    }

    /// `makeVariationOf` with a size preset: the linked copy starts as that cut, framed on the original (one undo step, as today's).
    pub fn make_variation_sized(&mut self, from: Option<&str>, size: (f64, f64), mode: fit::FitMode) -> Option<String> {
        if !is_top(self.store) || shared::why_no_variation(self.store.doc()).is_some() {
            return None;
        }
        self.view.sync(self.store);
        let from = from.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        find_artboard(self.store.doc(), &from)?;
        let id = self.update("Make a variation", None, |d, c| {
            let made = variation_ops::make_variation(d, &from, None, c)?;
            let _ = variation_ops::set_variation_size(d, &made, size.0, size.1, mode);
            Some(made)
        });
        self.view.sync(self.store);
        id
    }

    /// `sizeVariation` and the page size of an open variation: gives the variation another size, framed on its original. One undo step with
    /// `label`. Ok(false) when it isn't a variation; the error is the sentence for why not.
    pub fn size_variation(&mut self, id: Option<&str>, w: f64, h: f64, mode: fit::FitMode, label: &str) -> Result<bool, String> {
        let id = id.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        if find_artboard(self.store.doc(), &id).filter(|a| has(a, "variationOf")).is_none() {
            return Ok(false);
        }
        let mut res = Ok(true);
        self.update(label, None, |d, _| {
            res = variation_ops::set_variation_size(d, &id, w, h, mode);
        });
        res
    }

    /// `detachVariationById`: a plain artboard, keeping what it shows now.
    pub fn detach(&mut self, id: Option<&str>) -> bool {
        let id = id.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        let Some(a) = find_artboard(self.store.doc(), &id).filter(|a| has(a, "variationOf")) else { return false };
        let name = s_or_empty(&a, "name").to_string();
        self.update(&format!("Detach \"{name}\""), None, |d, _| variation_ops::detach_variation(d, &id));
        true
    }

    /// `resetVariationById`: back to the original, every change dropped (one step, the open one included).
    pub fn reset(&mut self, id: Option<&str>) -> bool {
        let id = id.map(str::to_string).unwrap_or_else(|| active_id(self.store.doc()));
        let Some(a) = find_artboard(self.store.doc(), &id).filter(|a| has(a, "variationOf")) else { return false };
        let open = !has(&a, "content");
        let orig = s_or_empty(&a, "variationOf").to_string();
        self.update("Reset variation to the original", None, |d, _| {
            if !open {
                return variation_ops::reset_variation(d, &id);
            }
            // The open one is set aside, reset and opened again, so the settler gives its keys their own drawings again.
            if !switch_artboard(d, &orig) {
                return false;
            }
            let ok = variation_ops::reset_variation(d, &id);
            switch_artboard(d, &id);
            ok
        });
        true
    }

    /// Frames on boards: the boards share one stack of layers (one undo step). The caller says what came of it.
    pub fn share_layers(&mut self, fresh: bool) -> shared::SharedChange {
        self.update("Share one stack of layers", None, |d, _| shared::share_layers(d, fresh))
    }

    /// Changes how the sprite is built, as one undo step. The caller says what came of it.
    pub fn change_way(&mut self, to: super::way::Way) -> super::way::Change {
        self.update("Change how this sprite is built", None, |d, copies| super::way::convert_way(d, to, copies))
    }

    pub fn unshare_layers(&mut self) -> shared::SharedChange {
        self.update("Give each board its own layers", None, |d, _| shared::unshare_layers(d))
    }
}

fn go_box(to: String) -> Box<dyn Fn(&mut Draft)> {
    let r = go(to);
    Box::new(move |d| r(d))
}

fn ensure_in(d: &mut Draft) {
    if list(d.doc(), "artboards").is_empty() {
        let mut doc = d.doc().clone();
        ensure_artboards(&mut doc);
        for k in ["artboards", "activeArtboard"] {
            d.put_key(&[], k, doc.get(k).cloned());
        }
    }
}

/// `setArtboardRate`: sets one artboard's speed (frames per second): the open one's is the document's own, the others' sit in their content.
pub fn set_artboard_rate(d: &mut Value, id: &str, fps: f64) {
    let n = 1f64.max(MAX_FPS.min(round(fps)));
    if !n.is_finite() || has(d, "sharedLayers") {
        return;
    }
    let Some(a) = find_artboard(d, id) else { return };
    if has(&a, "variationOf") {
        variation_ops::change_variation(d, id, &|c| crate::jv::with(c, "fps", num(n)));
    } else if let Some(i) = idx_of(d, id).filter(|i| list(d, "artboards")[*i].get("content").is_some_and(|c| truthy(Some(c)))) {
        set_key(boards_mut(d)[i].get_mut("content").unwrap(), "fps", num(n));
    } else {
        set_key(d, "fps", num(n));
    }
}
