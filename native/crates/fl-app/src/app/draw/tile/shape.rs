//! The Collision tool: draws the shape a tile blocks things with, on the tile while it is open on the canvas (`src/tiles/shapeTool.ts`). Drag for
//! a box, or click corners for a many-sided shape (click the first corner again, or press Enter, to close it). Drag a corner to move it, drag
//! inside the picked shape to move the whole shape, Delete removes it. It switches on by itself when you press Box or Shape in the Tileset panel,
//! so it has no place on the tool rail.

use super::super::{Cx, Draw};
use fl_doc::tiles::shapes::*;
use fl_pen::stream::ToolPointer;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    Box { from: Pt, to: Pt },
    Corner { index: usize, corner: usize, at: Pt },
    Move { index: usize, from: Pt, shape: Shape },
}

#[derive(Default)]
pub struct ShapeState {
    /// The corners of a many-sided shape placed so far.
    pub draft: Vec<Pt>,
    pub drag: Option<Drag>,
    /// The picked shape, if any.
    pub selected: Option<usize>,
    /// The tile the picked shape and the half-made one belong to. A different tile starts clean.
    for_tile: u32,
    /// True while corners are being placed, so Undo takes the last one back first.
    pub draft_open: Rc<Cell<bool>>,
}

impl ShapeState {
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    pub fn drag_open(&self) -> bool {
        self.drag.is_some()
    }
}

fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    lo.max(hi.min(n))
}

fn snap(x: f64, y: f64, tw: f64, th: f64) -> Pt {
    (clamp(fl_doc::tiles::cells::js_round(x), 0.0, tw), clamp(fl_doc::tiles::cells::js_round(y), 0.0, th))
}

fn near(a: Pt, b: Pt, zoom: f64) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) * zoom <= 8.0
}

/// A shape with one corner moved. A box moves the corner and keeps the opposite one fixed.
fn corner_moved(s: &Shape, corner: usize, to: Pt, tw: f64, th: f64) -> Shape {
    match s {
        Shape::Polygon(p) => Shape::Polygon(p.iter().enumerate().map(|(i, q)| if i == corner { to } else { *q }).collect()),
        Shape::Box { .. } => {
            let opp = shape_points(s)[(corner + 2) % 4];
            box_from_corners(opp.0, opp.1, to.0, to.1, tw, th)
        }
    }
}

/// Which corner (of which shape) is under a point. The index of a corner is its place in `shape_points`.
fn corner_at(shapes: &[Shape], p: Pt, zoom: f64) -> Option<(usize, usize)> {
    for i in (0..shapes.len()).rev() {
        for (c, q) in shape_points(&shapes[i]).iter().enumerate() {
            if near(*q, p, zoom) {
                return Some((i, c));
            }
        }
    }
    None
}

impl Draw {
    fn coll_size(&self, cx: &Cx) -> (f64, f64) {
        self.tile.tiles.borrow().with_root(cx.store, |r| r.get("tileset").filter(|t| t.is_object()).map(|t| (fl_doc::jv::f_or(t, "tileWidth", 16.0), fl_doc::jv::f_or(t, "tileHeight", 16.0)))).unwrap_or((16.0, 16.0))
    }

    /// The tile open on the canvas; a different one than before starts the picked shape and the half-made one clean.
    fn coll_sync(&mut self, cx: &Cx) -> u32 {
        let key = self.tile.tiles.borrow().editing_key(cx.store);
        let st = &mut self.tile.shape;
        if key != st.for_tile {
            st.for_tile = key;
            st.selected = None;
            st.draft.clear();
            st.drag = None;
        }
        st.draft_open.set(!st.draft.is_empty());
        key
    }

    pub fn coll_props(&self, store: &fl_doc::store::Store, key: u32) -> Vec<Shape> {
        let t = self.tile.tiles.borrow();
        shapes_of(t.tile_props(store, key).get("collision"))
    }

    fn coll_close_draft(&mut self, key: u32, cx: &mut Cx) {
        let poly = Shape::Polygon(std::mem::take(&mut self.tile.shape.draft));
        self.tile.shape.draft_open.set(false);
        if valid_shape(&poly) {
            self.tile.tiles.borrow_mut().add_shape(cx.store, key, poly);
            self.tile.shape.selected = Some(self.coll_props(cx.store, key).len().max(1) - 1);
        } else {
            self.hints.push("A shape needs at least three corners that are not in a line.".into());
        }
        self.tile.marks_changed = true;
    }

    pub(super) fn coll_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let key = self.coll_sync(cx);
        if key == 0 {
            return self.hints.push("Open a tile first: double-click it in the Tileset panel, then draw its shape.".into());
        }
        let (tw, th) = self.coll_size(cx);
        let p = snap(e.x, e.y, tw, th);
        let shapes = self.coll_props(cx.store, key);
        if !self.tile.shape.draft.is_empty() {
            let st = &mut self.tile.shape;
            if st.draft.len() >= 3 && near(st.draft[0], p, cx.zoom) {
                self.coll_close_draft(key, cx);
            } else if !st.draft.iter().any(|q| *q == p) {
                st.draft.push(p);
                st.draft_open.set(true);
            }
            self.tile.marks_changed = true;
            return;
        }
        if let Some((index, corner)) = corner_at(&shapes, (e.x, e.y), cx.zoom) {
            self.tile.shape.selected = Some(index);
            self.tile.shape.drag = Some(Drag::Corner { index, corner, at: shape_points(&shapes[index])[corner] });
            return;
        }
        if let Some(sel) = self.tile.shape.selected.filter(|i| *i < shapes.len() && shape_has(&shapes[*i], e.x, e.y)) {
            self.tile.shape.drag = Some(Drag::Move { index: sel, from: p, shape: shapes[sel].clone() });
            return;
        }
        if self.tile.tiles.borrow().ui.shape_mode == fl_doc::tiles::ui::ShapeMode::Polygon {
            self.tile.shape.draft = vec![p];
            self.tile.shape.draft_open.set(true);
            self.tile.marks_changed = true;
            return;
        }
        self.tile.shape.drag = Some(Drag::Box { from: p, to: p });
    }

    pub(super) fn coll_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let (tw, th) = self.coll_size(cx);
        let p = snap(e.x, e.y, tw, th);
        let key = self.tile.tiles.borrow().editing_key(cx.store);
        let orig = match &self.tile.shape.drag {
            Some(Drag::Move { index, .. }) => self.coll_props(cx.store, key).get(*index).cloned(),
            _ => None,
        };
        match self.tile.shape.drag.as_mut() {
            Some(Drag::Box { to, .. }) => *to = p,
            Some(Drag::Corner { at, .. }) => *at = p,
            Some(Drag::Move { from, shape, .. }) => {
                if let Some(o) = orig {
                    *shape = move_shape(&o, p.0 - from.0, p.1 - from.1, tw, th);
                }
            }
            None => {}
        }
        self.tile.marks_changed = true;
    }

    pub(super) fn coll_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let key = self.coll_sync(cx);
        let Some(d) = self.tile.shape.drag.take() else { return };
        if key == 0 {
            return;
        }
        let (tw, th) = self.coll_size(cx);
        let shapes = self.coll_props(cx.store, key);
        match d {
            Drag::Box { from, to } => {
                if from == to {
                    // A click with no drag picks the shape under it.
                    self.tile.shape.selected = (0..shapes.len()).rev().find(|i| shape_has(&shapes[*i], e.x, e.y));
                } else {
                    self.tile.tiles.borrow_mut().add_shape(cx.store, key, box_from_corners(from.0, from.1, to.0, to.1, tw, th));
                    self.tile.shape.selected = Some(self.coll_props(cx.store, key).len().max(1) - 1);
                }
            }
            Drag::Corner { index, corner, .. } => {
                let next = shapes.get(index).map(|s| corner_moved(s, corner, snap(e.x, e.y, tw, th), tw, th));
                if let Some(next) = next.filter(|n| Some(n) != shapes.get(index)) {
                    let all = shapes.iter().enumerate().map(|(i, s)| if i == index { next.clone() } else { s.clone() }).collect();
                    self.tile.tiles.borrow_mut().set_shapes(cx.store, key, all, "Move a shape corner");
                }
            }
            Drag::Move { index, shape, .. } => {
                if Some(&shape) != shapes.get(index) {
                    let all = shapes.iter().enumerate().map(|(i, s)| if i == index { shape.clone() } else { s.clone() }).collect();
                    self.tile.tiles.borrow_mut().set_shapes(cx.store, key, all, "Move a collision shape");
                }
            }
        }
        self.tile.marks_changed = true;
    }

    pub(super) fn coll_cancel(&mut self) {
        self.tile.shape.draft.clear();
        self.tile.shape.drag = None;
        self.tile.shape.draft_open.set(false);
    }

    /// A key the Collision tool takes: Enter closes a shape with three corners or more, Backspace takes a corner back, and Delete or Backspace
    /// removes the picked shape. True when it did something.
    pub fn tile_key(&mut self, key: &str, cx: &mut Cx) -> bool {
        let k = self.coll_sync(cx);
        if k == 0 {
            return false;
        }
        let draft = self.tile.shape.draft.len();
        if key == "Enter" && draft >= 3 {
            self.coll_close_draft(k, cx);
            return true;
        }
        if key == "Backspace" && draft > 0 {
            self.tile.shape.draft.pop();
            self.tile.shape.draft_open.set(!self.tile.shape.draft.is_empty());
            self.tile.marks_changed = true;
            return true;
        }
        if (key == "Delete" || key == "Backspace") && draft == 0 {
            let shapes = self.coll_props(cx.store, k);
            if let Some(sel) = self.tile.shape.selected.filter(|i| *i < shapes.len()) {
                let rest = shapes.iter().enumerate().filter(|(i, _)| *i != sel).map(|(_, s)| s.clone()).collect();
                self.tile.tiles.borrow_mut().set_shapes(cx.store, k, rest, "Remove a collision shape");
                self.tile.shape.selected = None;
                self.tile.marks_changed = true;
                return true;
            }
        }
        false
    }
}
