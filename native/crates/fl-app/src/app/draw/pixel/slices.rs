//! The Slice tool on a pixel layer (`src/pixel/slices/tool.ts`, `state.ts`): drag on the layer to cut out a rectangle; drag it to move, its
//! edges to resize, the dashed lines of a 9-patch to move its borders, the cross of the pivot to move that. The edits are plain functions on
//! the store (`edit_slice`, `create_slice`, `delete_slice`), so the Slices panel and the commands use them too.
//!
//! Slices on every board are found, edited and deleted from the panel (`SliceOwner`); the canvas shows the open board's.

use super::super::{Cx, Draw};
use fl_doc::jv::{f_or, list, s};
use fl_doc::pixel_slices::{
    add_key_at, drag_slice, find_slice_any, fresh_slice_name, hit_slice, rect_between, remove_key_at, slice_at, slices_of, slices_value, stop_moving, write_slice_at, Grab, Rect, Slice, SliceOwner,
};
use fl_doc::store::{Store, UpdateOpts};
use fl_pen::stream::ToolPointer;
use std::cell::RefCell;
use std::rc::Rc;

/// A drag in progress: cutting out a new slice, or changing one.
pub enum SliceDrag {
    Make { from: (f64, f64), to: (f64, f64) },
    Edit { id: String, layer_id: String, start: Slice, grab: Grab, from: (f64, f64), now: Slice },
}

/// The slice picked (the one the panel edits and the tool handles), shared with the commands, and the drag.
#[derive(Default)]
pub struct SliceTool {
    pub picked: Rc<RefCell<Option<String>>>,
    pub drag: Option<SliceDrag>,
}

fn snap(p: (f64, f64)) -> (f64, f64) {
    (fl_pen::js_round(p.0), fl_pen::js_round(p.1))
}

/// The pixel layers whose slices count: pixel layers that are shown (a hidden layer's slices stay put but are not exported).
pub fn slice_layers(doc: &serde_json::Value) -> Vec<usize> {
    list(doc, "layers")
        .iter()
        .enumerate()
        .filter(|(_, l)| s(l, "kind") == Some("pixel") && !fl_doc::jv::has(l, "reference") && l.get("visible").and_then(|v| v.as_bool()).unwrap_or(true) && !list(l, "slices").is_empty())
        .map(|(i, _)| i)
        .collect()
}

/// The pixel layer the slices belong to now: the active one when it is a pixel layer (else the top one, as today's does).
pub fn slice_layer(store: &Store) -> Option<usize> {
    let doc = store.doc();
    let layers = list(doc, "layers");
    let i = store.ui().active_layer_id.as_deref().and_then(|id| layers.iter().position(|l| s(l, "id") == Some(id))).or(layers.len().checked_sub(1))?;
    (s(&layers[i], "kind") == Some("pixel")).then_some(i)
}

fn pixel_size(layer: &serde_json::Value) -> f64 {
    f_or(layer, "pixelSize", 1.0).max(1.0)
}

/// Where a slice is, on any board: the owner of its layer and the slice's place in it.
pub fn find_slice(doc: &serde_json::Value, id: &str) -> Option<(SliceOwner, usize)> {
    find_slice_any(doc, id)
}

fn put_slices(store: &mut Store, label: &str, owner: &SliceOwner, slices: Vec<Slice>, coalesce: Option<String>) {
    let value = slices_value(&slices);
    let path = owner.layer_path();
    store.update(label, move |d| {
        d.put_key(&path, "slices", value);
    }, UpdateOpts { coalesce, ..Default::default() });
}

/// Runs an edit on the slice with this id, on any board, as one undo step. A slice that changes between frames is edited as it looks at this
/// frame: a changed rectangle, middle or pivot goes into that frame's key, and name and colour stay the slice's own. On a board that is not
/// open there is no frame to key at, so it is edited at its first key. False when there is no such slice.
pub fn edit_slice(store: &mut Store, label: &str, id: &str, coalesce: Option<String>, f: impl FnOnce(&mut Slice)) -> bool {
    let Some((owner, si)) = find_slice(store.doc(), id) else { return false };
    let mut all = slices_of(owner.layer(store.doc()));
    let frame = if owner.open { store.ui().frame } else { 0.0 };
    let sl = &mut all[si];
    if sl.keys.as_ref().is_some_and(|k| !k.is_empty()) {
        let mut view = slice_at(sl, frame);
        view.keys = None;
        f(&mut view);
        sl.name = view.name.clone();
        sl.color = view.color.clone();
        write_slice_at(sl, frame, &view.g);
    } else {
        f(sl);
    }
    sl.tidy();
    put_slices(store, label, &owner, all, coalesce);
    true
}

/// Makes a slice on the active pixel layer and picks it.
pub fn create_slice(store: &mut Store, r: Rect, name: Option<&str>) -> Option<String> {
    let li = slice_layer(store)?;
    let owner = SliceOwner { board_id: String::new(), board_name: String::new(), open: true, board_idx: None, layer_idx: li };
    let mut all = slices_of(&list(store.doc(), "layers")[li]);
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| fresh_slice_name(&all, "Slice"));
    let made = Slice::made(fl_doc::doc::uid("sl"), name, r);
    let id = made.id.clone();
    all.push(made);
    put_slices(store, "Add slice", &owner, all, None);
    Some(id)
}

pub fn delete_slice(store: &mut Store, id: &str) -> bool {
    let Some((owner, si)) = find_slice(store.doc(), id) else { return false };
    let mut all = slices_of(owner.layer(store.doc()));
    all.remove(si);
    put_slices(store, "Delete slice", &owner, all, None);
    true
}

/// Keys belong to the open board's timeline: start one here, take this frame's away, or keep the slice in one place.
pub fn key_slice(store: &mut Store, id: &str, what: KeyWhat) -> bool {
    let Some((owner, si)) = find_slice(store.doc(), id) else { return false };
    if !owner.open {
        return false;
    }
    let frame = store.ui().frame;
    let mut all = slices_of(owner.layer(store.doc()));
    let (label, sl) = (
        match what {
            KeyWhat::Add => "Key slice at this frame",
            KeyWhat::Remove => "Remove slice key",
            KeyWhat::Stop => "Keep slice in one place",
        },
        &mut all[si],
    );
    match what {
        KeyWhat::Add => add_key_at(sl, frame),
        KeyWhat::Remove => remove_key_at(sl, frame),
        KeyWhat::Stop => stop_moving(sl, frame),
    }
    sl.tidy();
    put_slices(store, label, &owner, all, None);
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyWhat {
    Add,
    Remove,
    Stop,
}

impl SliceTool {
    pub fn picked_id(&self) -> Option<String> {
        self.picked.borrow().clone()
    }
    pub fn pick(&self, id: Option<String>) {
        *self.picked.borrow_mut() = id;
    }
}

impl Draw {
    pub(in crate::app::draw) fn slice_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(li) = slice_layer(cx.store) else {
            self.hints.push("Slices go on a pixel layer. Pick one first.".into());
            return;
        };
        let doc = cx.store.doc();
        let frame = cx.store.ui().frame;
        let layers = list(doc, "layers");
        let at = |l: usize| (e.x / pixel_size(&layers[l]), e.y / pixel_size(&layers[l]));
        // The active layer's slices first, then the other shown pixel layers' from the top: a slice can be picked wherever it is.
        let mut order = vec![li];
        order.extend(slice_layers(doc).into_iter().rev().filter(|x| *x != li));
        let mut found = None;
        for l in order {
            let ps = pixel_size(&layers[l]);
            let shown: Vec<Slice> = slices_of(&layers[l]).iter().map(|s| slice_at(s, frame)).collect();
            let q = at(l);
            if let Some((i, grab)) = hit_slice(&shown, q.0, q.1, 7.0 / cx.zoom / ps) {
                found = Some((l, shown[i].clone(), grab, q));
                break;
            }
        }
        self.live_changed = true;
        match found {
            Some((l, hit, grab, q)) => {
                self.slice.pick(Some(hit.id.clone()));
                self.slice.drag = Some(SliceDrag::Edit { id: hit.id.clone(), layer_id: s(&layers[l], "id").unwrap_or("").into(), start: hit.clone(), grab, from: snap(q), now: hit });
            }
            None => {
                self.slice.pick(None);
                let p = snap(at(li));
                self.slice.drag = Some(SliceDrag::Make { from: p, to: p });
            }
        }
    }

    pub(in crate::app::draw) fn slice_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = &mut self.slice.drag else { return };
        let layer_id = match d {
            SliceDrag::Edit { layer_id, .. } => Some(layer_id.clone()),
            SliceDrag::Make { .. } => None,
        };
        let layers = list(cx.store.doc(), "layers");
        let li = layer_id.and_then(|id| layers.iter().position(|l| s(l, "id") == Some(id.as_str()))).or_else(|| slice_layer(cx.store));
        let Some(li) = li else { return };
        let ps = pixel_size(&layers[li]);
        let p = snap((e.x / ps, e.y / ps));
        match d {
            SliceDrag::Make { to, .. } => *to = p,
            SliceDrag::Edit { start, grab, from, now, .. } => *now = drag_slice(start, *grab, p.0 - from.0, p.1 - from.1),
        }
        self.live_changed = true;
    }

    pub(in crate::app::draw) fn slice_up(&mut self, cx: &mut Cx) {
        let Some(d) = self.slice.drag.take() else { return };
        self.live_changed = true;
        match d {
            SliceDrag::Make { from, to } => {
                // A click without a drag makes nothing; a drag of at least one pixel makes a slice.
                if from != to {
                    if let Some(id) = create_slice(cx.store, rect_between(from, to), None) {
                        self.slice.pick(Some(id));
                    }
                }
            }
            SliceDrag::Edit { id, start, grab, now, .. } => {
                if now != start {
                    let label = match grab {
                        Grab::Body => "Move slice",
                        Grab::Pivot => "Move slice pivot",
                        _ => "Resize slice",
                    };
                    let g = now.g;
                    edit_slice(cx.store, label, &id, None, move |s| s.g = g);
                }
            }
        }
    }
}

use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::tool_options::ToolState;
use fl_doc::store::UiPatch;

/// `tools.slice`, `pixel.showSlices` and `pixel.deleteSlice` (`src/pixel/slices/index.ts`).
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<ToolState>>, picked: &Rc<RefCell<Option<String>>>) {
    let (st, st2, st3) = (store.clone(), store.clone(), store.clone());
    table.register(
        "tools.slice",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some("slice".into()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == "slice").unwrap_or(false))
        .enabled(move || st3.try_borrow().map(|s| super::super::on_pixel_layer(&s)).unwrap_or(true)),
    );
    let (ts, ts2) = (tools.clone(), tools.clone());
    table.register("pixel.showSlices", Handler::new(move || ts.borrow_mut().set_pixel(|p| p.show_slices = !p.show_slices)).checked(move || ts2.borrow().pixel.show_slices));
    let (st, st2, p, p2) = (store.clone(), store.clone(), picked.clone(), picked.clone());
    table.register(
        "pixel.deleteSlice",
        Handler::new(move || {
            let id = p.borrow().clone();
            if let (Some(id), Ok(mut s)) = (id, st.try_borrow_mut()) {
                delete_slice(&mut s, &id);
                *p.borrow_mut() = None;
            }
        })
        .enabled(move || p2.borrow().as_ref().is_some_and(|id| st2.try_borrow().map(|s| find_slice(s.doc(), id).is_some()).unwrap_or(false))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> Store {
        let mut l = fl_doc::doc::new_pixel_layer("Pixels", 2.0);
        l["id"] = json!("l1");
        let doc = json!({"format": "frameling", "version": 5, "id": "d1", "name": "t", "width": 64, "height": 64, "fps": 12, "length": 8, "background": "#ffffff",
            "layers": [l], "drawings": {}, "clips": [], "markers": [], "swatches": []});
        let mut s = Store::new(doc);
        s.set_ui_with(|ui| ui.active_layer_id = Some("l1".into()));
        s
    }

    #[test]
    fn a_slice_is_made_edited_keyed_and_deleted_as_undo_steps() {
        let mut st = store();
        let id = create_slice(&mut st, rect_between((2.0, 3.0), (10.0, 9.0)), None).unwrap();
        let l = &list(st.doc(), "layers")[0];
        assert_eq!(l["slices"][0]["name"], "Slice 1");
        assert_eq!((l["slices"][0]["x"].as_f64(), l["slices"][0]["w"].as_f64()), (Some(2.0), Some(8.0)));
        assert_eq!(st.undo_label(), Some("Add slice"));
        assert!(edit_slice(&mut st, "Rename slice", &id, None, |s| s.name = "Hero".into()));
        assert_eq!(list(st.doc(), "layers")[0]["slices"][0]["name"], "Hero");
        // A key at frame 4 makes it a slice that moves: an edit now goes into this frame's key.
        assert!(key_slice(&mut st, &id, KeyWhat::Add));
        st.set_ui_with(|ui| ui.frame = 4.0);
        assert!(key_slice(&mut st, &id, KeyWhat::Add));
        assert!(edit_slice(&mut st, "Move slice", &id, None, |s| s.g.r.x = 20.0));
        let sl = &list(st.doc(), "layers")[0]["slices"][0];
        assert_eq!(sl["x"].as_f64(), Some(2.0), "the first key stays where it was");
        assert_eq!(sl["keys"][1]["x"].as_f64(), Some(20.0));
        assert!(delete_slice(&mut st, &id));
        assert!(list(st.doc(), "layers")[0].get("slices").is_none(), "no empty list is kept");
        st.undo();
        assert_eq!(list(st.doc(), "layers")[0]["slices"].as_array().map(Vec::len), Some(1));
    }

    /// A sprite with two boards: "One" is open, "Two" keeps its layers aside, each with a slice on its pixel layer.
    fn two_boards() -> Store {
        let layer = |id: &str, slice: &str| serde_json::json!({"id": id, "name": id, "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [],
            "slices": [{"id": slice, "name": slice, "x": 1, "y": 1, "w": 4, "h": 4}]});
        let doc = serde_json::json!({"format": "frameling", "version": 5, "id": "d1", "name": "t", "width": 32, "height": 32, "fps": 12, "length": 4, "background": "#ffffff",
            "activeArtboard": "b1", "artboards": [{"id": "b1", "name": "One", "x": 0, "y": 0}, {"id": "b2", "name": "Two", "x": 40, "y": 0, "content": {"width": 32, "height": 32, "length": 4, "layers": [layer("p2", "far")]}}],
            "layers": [layer("p1", "near")], "drawings": {}, "clips": [], "markers": [], "swatches": []});
        Store::new(doc)
    }

    #[test]
    fn a_slice_on_a_board_that_is_not_open_is_found_edited_and_deleted_but_not_keyed() {
        let mut st = two_boards();
        assert!(find_slice(st.doc(), "far").is_some_and(|(o, i)| !o.open && i == 0));
        assert!(edit_slice(&mut st, "Rename slice", "far", None, |s| s.name = "Faraway".into()));
        let far = &st.doc()["artboards"][1]["content"]["layers"][0]["slices"][0];
        assert_eq!(far["name"], "Faraway");
        assert_eq!(list(st.doc(), "layers")[0]["slices"][0]["name"], "near", "the open board's slice is not touched");
        assert!(!key_slice(&mut st, "far", KeyWhat::Add), "keys belong to the open board's timeline");
        assert!(key_slice(&mut st, "near", KeyWhat::Add));
        assert!(delete_slice(&mut st, "far"));
        assert!(st.doc()["artboards"][1]["content"]["layers"][0].get("slices").is_none());
        assert_eq!(st.undo_label(), Some("Delete slice"));
        st.undo();
        assert_eq!(st.doc()["artboards"][1]["content"]["layers"][0]["slices"][0]["id"], "far");
    }
}
