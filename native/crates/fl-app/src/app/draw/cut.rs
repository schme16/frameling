//! A box or lasso drawn over part of a merged shape (`pickPart` and `pendingCut` in `src/tools/select.ts` and `merge-mode.ts`): on a
//! merge layer it picks just that part. Nothing in the document changes until the part is moved, deleted or changed. Until then this holds
//! the drawing as it would be once cut (`shapes`, the outside pieces and the lifted ones in their places) and the pieces that would
//! lift out (`lifted`). It only counts while the drawing and the selection are the ones it was made for.

use super::pick::Area;
use super::select::{set_selection, vector_drawing};
use super::shapes::{with_env, Shapes};
use super::{Cx, Draw};
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_geom::merge::{cut_out, mergeable, polygon_geom, shape_inside_area};
use fl_geom::shape_util::shape_id;
use serde_json::Value;
use std::collections::HashSet;

pub struct PendingCut {
    drawing_id: String,
    version: u64,
    selection: Vec<String>,
    /// The whole drawing as it would be once cut.
    pub shapes: Vec<Value>,
    /// The pieces that lift out, as the selection.
    pub lifted: Vec<Value>,
}

impl PendingCut {
    /// The drawing's shapes without the lifted pieces: the page while the pieces are being moved.
    pub fn page(&self) -> Vec<Value> {
        let ids: HashSet<&str> = self.lifted.iter().filter_map(|v| s(v, "id")).collect();
        self.shapes.iter().filter(|v| !s(v, "id").is_some_and(|i| ids.contains(i))).cloned().collect()
    }
}

impl Draw {
    /// The cut, if it still matches the active drawing and selection.
    pub(super) fn pending_cut(&self, store: &Store) -> Option<&PendingCut> {
        let c = self.sel.cut.as_ref()?;
        let d = vector_drawing(store)?;
        (c.version == store.doc_version && c.drawing_id == s(&d, "id").unwrap_or("") && c.selection == store.ui().selection).then_some(c)
    }

    /// `selectedShapes`: the selected shapes of the active drawing, back to front; part of a merged shape picked with a box counts as that part.
    pub(super) fn selected_now(&self, store: &Store) -> Vec<Value> {
        match self.pending_cut(store) {
            Some(c) => c.lifted.clone(),
            None => super::clip::selected_shapes(store),
        }
    }

    /// The end of a box or lasso on a merge layer: when it covers only part of a picked shape, that part is cut out and picked.
    pub(super) fn pick_part(&mut self, cx: &mut Cx, area: &Area) {
        self.sel.cut = None;
        let geom = match area {
            Area::Box(b) if b.w < 1.0 || b.h < 1.0 => return,
            Area::Box(b) => polygon_geom(&[(b.x, b.y), (b.x + b.w, b.y), (b.x + b.w, b.y + b.h), (b.x, b.y + b.h)]),
            Area::Lasso(pts) => polygon_geom(pts),
        };
        let selection = cx.store.ui().selection.clone();
        if selection.is_empty() || geom.is_empty() {
            return;
        }
        let Some(d) = vector_drawing(cx.store) else { return };
        let (did, shapes) = (s(&d, "id").unwrap_or("").to_string(), list(&d, "shapes").to_vec());
        let sel: HashSet<String> = selection.iter().cloned().collect();
        let have = {
            let cache = self.items.borrow();
            match Shapes::read(&shapes, &cache) {
                Some(h) => h,
                None => return,
            }
        };
        // Only worth it when some loose shape pokes out of the area.
        let pokes = with_env(|env| have.items.iter().any(|it| sel.contains(shape_id(&it.shape)) && mergeable(&it.shape) && !shape_inside_area(it, &geom, env)));
        if !pokes {
            return;
        }
        let (cut, lifted_ids) = with_env(|env| cut_out(&have.items, &sel, &geom, env));
        let values = have.settle(&cut, &mut self.items.borrow_mut());
        let lifted: HashSet<&str> = lifted_ids.iter().map(String::as_str).collect();
        let pieces: Vec<Value> = values.iter().filter(|v| s(v, "id").is_some_and(|i| lifted.contains(i))).cloned().collect();
        if pieces.is_empty() {
            set_selection(cx.store, Vec::new());
            return;
        }
        // The selection names the shapes the part comes from, so it still reads right everywhere else.
        self.sel.cut = Some(PendingCut { drawing_id: did, version: cx.store.doc_version, selection, shapes: values, lifted: pieces });
    }

    /// Delete with part of a shape picked: only the part goes, and the rest of the shape stays with a hole where it was.
    pub(super) fn delete_cut(&mut self, cx: &mut Cx, label: &str) -> bool {
        let Some(c) = self.pending_cut(cx.store) else { return false };
        let ids: HashSet<String> = c.lifted.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let next: Vec<Value> = c.shapes.iter().filter(|v| !s(v, "id").is_some_and(|i| ids.contains(i))).cloned().collect();
        self.sel.cut = None;
        self.set_shapes(cx, label, next, super::pending::Then::Select(Vec::new()));
        true
    }
}
