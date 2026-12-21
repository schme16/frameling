//! Moving several layers together on the canvas: with two or more layers picked in the list and nothing selected on them, a drag moves all of
//! their art as one, and so do the arrow keys.
//!
//! - The Transform tool shows one box round the lot, and a drag anywhere in it moves them.
//! - Select moves them when the press lands on the art of any of them. A press on an empty spot, or a click that goes nowhere, does what it
//!   always did, so a box can still be dragged and one shape can still be picked.
//!
//! - Shapes picked on several layers at once (a Select pick that spans layers, `elsewhere`) work the same way, with just those shapes
//!   moving: a drag from any of them, the arrow keys, or the box's handles.
//! - Transform's box has handles too: a corner or side stretches the lot, the knob turns it. Pixel layers are picked again the way the
//!   Transform tool picks them (`transform.resample`), and tile layers only ever move, by whole tiles.
//!
//! While the pointer is down the document is only lent the move, as offsets on the keys of this frame (cheap, whatever is on the layers) in an
//! undo group that is thrown away. Letting go moves the real shapes and pixels, layer by layer, in one undo step: the same edit the tools make,
//! so a held or shared drawing does what was answered for those.

use super::dab::{block_of, pixel_grid};
use super::transform::maths::{angle_from_pivot, corners, frame_of, hit_box, stretch_box, turn_box, BoxHit, Frame, Handle};
use super::transform::{arrow_for, RESAMPLE_CHOICE};
use super::edit::{edit_active_drawing, next_question, prepare, Answers, EditCx, EditOpts, EditResult};
use super::hit::HitIndex;
use super::pick::{transform_picked, PartMap};
use super::sel_xf::{block_seen, layer_locked, layer_shows};
use super::select::{Cursor, Way, HIT_TOL};
use super::{Cx, Draw, Tool};
use crate::app::snap::{move_pulls, snap_move_with, MovePulls, SnapCx, SnapShow};
use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use fl_doc::folders::folder_chain;
use fl_doc::jv::{self, f_or, list, s};
use fl_doc::offset::{can_offset, Offset};
use fl_doc::path;
use fl_doc::pose::{cel_offset_at, shown_drawing};
use fl_doc::shape_geom::{carry_repeat, shapes_bounds};
use fl_doc::shape_kinds::ShapeBox;
use fl_doc::store::{GroupMark, Store, UiPatch};
use fl_doc::tl::ops::{Behave, Ops};
use fl_doc::edit_ops::Rect;
use fl_doc::store::UpdateOpts;
use fl_geom::matrix::{apply, multiply, translate, Matrix, IDENTITY};
use fl_pixel::mask::Box4;
use fl_pixel::resample::{resample_pixels, Img, Resample};
use fl_pen::stream::ToolPointer;
use fl_pixel::px::doc_to_pixel;
use serde_json::{json, Value};
use std::cell::{OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

/// A drag shorter than this (screen pixels) is still a click.
const DRAG_PX: f64 = 3.0;
/// The name of the undo step.
const LABEL: &str = "Move layers";
/// Said when Transform is pressed outside the box.
const OUTSIDE: &str = "Drag inside the box to move the picked layers together. To work on one layer, click it in the layer list.";

/// What a picked layer holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Holds {
    Shapes,
    Pixels,
    /// A tile map: it only ever moves, by whole tiles.
    Tiles,
}

/// One picked layer that moves.
struct Item {
    id: String,
    holds: Holds,
    /// The smallest move that keeps it on its grid, across and down, in document pixels: an art pixel, a tile, or 1 for shapes.
    step: (f64, f64),
    /// A tile map's first tile corner on the page.
    origin: (f64, f64),
    /// Just these shapes go, for a pick that spans layers (everything on the layer otherwise).
    only: Option<Rc<HashSet<String>>>,
    /// The box round its art on this frame, where it shows.
    b: ShapeBox,
    /// Where its key already sits.
    offset: Option<Offset>,
    hits: OnceCell<HitIndex>,
}

/// The picked layers, sorted into what moves and what can't.
pub(super) struct Picked {
    items: Vec<Item>,
    /// The layers that stay, with why, for the words after a move.
    left: Vec<String>,
}

type Key = (u64, u64, u64, Option<String>, Vec<String>, Vec<String>, Vec<(String, Vec<String>)>);

/// What a drag shows changing on one drawing.
struct Was {
    id: String,
    d: Value,
    /// The layer's offset on this frame.
    o: (f64, f64),
    only: Option<Rc<HashSet<String>>>,
}

/// What a drag on the box does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Move,
    Stretch(Handle),
    /// Turning, from this angle round the middle.
    Turn(f64),
}

/// What lands: a move, or a stretch or a turn (a matrix on the page).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Change {
    By(f64, f64),
    Matrix(Matrix),
}

struct Drag {
    how: How,
    /// The box as it was when the pointer went down.
    f0: Frame,
    /// The stretch or turn so far.
    m: Matrix,
    /// What the layers held when the drag began, to show the change on.
    was: Vec<Was>,
    tool: Tool,
    press: ToolPointer,
    picked: Rc<Picked>,
    frame: f64,
    bounds: ShapeBox,
    pulls: Option<MovePulls>,
    /// The open undo group, once the pointer has gone far enough to be a drag.
    mark: Option<GroupMark>,
    by: (f64, f64),
}

/// A move let go of on a frame with a question to answer first (a held frame, an in-between, a drawing shown elsewhere too): it lands once
/// the answer is in, the same answer for every layer.
struct Waiting {
    picked: Rc<Picked>,
    change: Change,
    coalesce: Option<&'static str>,
    /// What the document was, so a move whose ground has changed is dropped.
    at: (u64, u64, u64),
    got: Answers,
    asking: Option<(&'static str, Rc<RefCell<Option<String>>>)>,
}

/// What moving several layers remembers between frames.
#[derive(Default)]
pub struct Many {
    drag: Option<Drag>,
    cache: RefCell<Option<(Key, Rc<Picked>)>>,
    waiting: Option<Waiting>,
    /// A click is being handed on to the tool, so it is not taken again.
    pass: bool,
}

impl Many {
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }
}

fn union(boxes: impl Iterator<Item = ShapeBox>) -> Option<ShapeBox> {
    boxes.reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        ShapeBox { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
    })
}

/// How far the layers go for a pointer that went (dx, dy): straight with `straight`, and in whole art pixels of the coarsest pixel layer, so
/// they all keep their places next to each other.
pub fn whole_steps(dx: f64, dy: f64, step: Option<(f64, f64)>, straight: bool) -> (f64, f64) {
    let (dx, dy) = match straight {
        true if dx.abs() > dy.abs() => (dx, 0.0),
        true => (0.0, dy),
        false => (dx, dy),
    };
    match step {
        Some((kx, ky)) => ((dx / kx + 0.5).floor() * kx, (dy / ky + 0.5).floor() * ky),
        None => (dx, dy),
    }
}

/// Are the arrow keys for the picked layers: several picked and nothing selected on them, or shapes picked on several, and a tool in hand
/// that moves things?
pub fn takes_arrows(store: &Store) -> bool {
    let ui = store.ui();
    matches!(ui.tool.as_str(), "transform" | "select" | "pixel-select") && ((ui.selection.is_empty() && fl_doc::layer_picks::several(store.doc(), ui)) || spans(store).is_some())
}

/// The shapes picked on each layer, when a pick spans layers (the active layer's from `selection`, the others' from `elsewhere`). None when
/// it doesn't, or the layer picks have moved on from it.
pub fn spans(store: &Store) -> Option<Vec<(String, Vec<String>)>> {
    let ui = store.ui();
    if ui.elsewhere.is_empty() {
        return None;
    }
    let picks = fl_doc::layer_picks::picked(store.doc(), ui);
    let mut out = Vec::new();
    if let (Some(a), false) = (&ui.active_layer_id, ui.selection.is_empty()) {
        out.push((a.clone(), ui.selection.clone()));
    }
    for (l, ids) in &ui.elsewhere {
        if !picks.contains(l) {
            return None;
        }
        out.push((l.clone(), ids.clone()));
    }
    Some(out)
}

impl Picked {
    fn step(&self) -> Option<(f64, f64)> {
        self.items.iter().filter(|i| i.holds != Holds::Shapes).map(|i| i.step).reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
    }

    fn frame(&self) -> Option<Frame> {
        self.bounds().map(|b| frame_of(Rect { x: b.x, y: b.y, w: b.w, h: b.h }))
    }

    fn bounds(&self) -> Option<ShapeBox> {
        union(self.items.iter().map(|i| i.b))
    }
}

impl Draw {
    /// The picked layers, when they are what a drag would move: several, nothing selected on them, nothing else open.
    pub(super) fn many_picked(&self, store: &Store) -> Option<Rc<Picked>> {
        if self.many.pass || self.many.waiting.is_some() || !takes_arrows(store) || self.px.sel.is_some() || self.px.is_floating() || self.xf.session().is_some() || self.text.active() || self.sel.lasso_open() {
            return None;
        }
        let ui = store.ui();
        let key: Key = (store.doc_version, store.loads, ui.frame.to_bits(), ui.active_layer_id.clone(), ui.layer_picks.clone(), ui.selection.clone(), ui.elsewhere.clone());
        if let Some((k, p)) = self.many.cache.borrow().as_ref() {
            if *k == key {
                return (!p.items.is_empty()).then(|| p.clone());
            }
        }
        let p = Rc::new(self.sort_picked(store));
        *self.many.cache.borrow_mut() = Some((key, p.clone()));
        (!p.items.is_empty()).then_some(p)
    }

    fn sort_picked(&self, store: &Store) -> Picked {
        let (doc, frame) = (store.doc(), store.ui().frame);
        let spans = spans(store);
        let ids = match &spans {
            Some(sp) => sp.iter().map(|(l, _)| l.clone()).collect(),
            None => fl_doc::layer_picks::picked(doc, store.ui()),
        };
        let mut out = Picked { items: Vec::new(), left: Vec::new() };
        for l in list(doc, "layers").iter().filter(|l| ids.iter().any(|i| s(l, "id") == Some(i))) {
            let only = spans.as_ref().and_then(|sp| sp.iter().find(|(id, _)| s(l, "id") == Some(id))).map(|(_, ids)| Rc::new(ids.iter().cloned().collect::<HashSet<String>>()));
            let name = s(l, "name").unwrap_or("");
            let hidden = !jv::has(l, "visible") || (jv::has(l, "folder") && folder_chain(doc.get("folders"), s(l, "folder")).iter().any(|fo| !jv::has(fo, "visible")));
            let tiles = s(l, "kind") == Some("tilemap");
            if !can_offset(l) && !tiles {
                let what = if s(l, "kind") == Some("camera") { "a camera" } else { "bones" };
                out.left.push(format!("\"{name}\" ({what})"));
                continue;
            }
            if layer_locked(doc, l) {
                out.left.push(format!("\"{name}\" (locked)"));
                continue;
            }
            if hidden {
                out.left.push(format!("\"{name}\" (hidden)"));
                continue;
            }
            // A layer with nothing on this frame has nothing to move, which needs no words.
            let Some(d) = shown_drawing(doc, l, frame) else { continue };
            let ps = f_or(l, "pixelSize", 1.0).max(1.0);
            let holds = match s(l, "kind") {
                Some("pixel") => Holds::Pixels,
                Some("tilemap") => Holds::Tiles,
                _ => Holds::Shapes,
            };
            let (step, origin) = match holds {
                Holds::Pixels => ((ps, ps), (0.0, 0.0)),
                Holds::Tiles => {
                    let (tw, th) = fl_doc::tiles::model::tile_size(doc);
                    ((tw * ps, th * ps), fl_doc::doc::tile_origin(doc, ps))
                }
                Holds::Shapes => ((1.0, 1.0), (0.0, 0.0)),
            };
            let b = match holds {
                // A pick that spans layers is shapes only.
                Holds::Pixels | Holds::Tiles if only.is_some() => None,
                Holds::Pixels => {
                    let (w, h) = (f_or(&d, "width", 0.0), f_or(&d, "height", 0.0));
                    (w > 0.0 && h > 0.0).then(|| ShapeBox { x: f_or(&d, "x", 0.0) * ps, y: f_or(&d, "y", 0.0) * ps, w: w * ps, h: h * ps })
                }
                Holds::Tiles => tiles_box(&d, step, origin),
                Holds::Shapes => {
                    let mine: Vec<Value> = list(&d, "shapes").iter().filter(|sh| picks(&only, sh)).cloned().collect();
                    // An emitter's own box is only where its particles start: the box goes round the ones you can see on this frame.
                    let run = fl_doc::doc::cel_at(l, frame).map_or(0.0, |ci| frame - f_or(&list(l, "cels")[ci], "start", 0.0) + fl_doc::pose::run_from(&list(l, "cels")[ci]));
                    let sprays = mine.iter().filter(|sh| s(sh, "type") == Some("particles")).filter_map(|sh| spray_box(doc, sh, run));
                    union(shapes_bounds(doc, &self.kinds, &mine).into_iter().chain(sprays))
                }
            };
            let Some(b) = b else { continue };
            let offset = cel_offset_at(l, frame);
            let (ox, oy) = offset.map_or((0.0, 0.0), |o| (o.x, o.y));
            out.items.push(Item { id: s(l, "id").unwrap_or("").to_string(), holds, step, origin, only, b: ShapeBox { x: b.x + ox, y: b.y + oy, ..b }, offset, hits: OnceCell::new() });
        }
        out
    }

    /// Does the point land on art you can see on one of these layers?
    fn many_hit(&self, store: &Store, p: &Picked, x: f64, y: f64, tol: f64) -> bool {
        let (doc, frame) = (store.doc(), store.ui().frame);
        p.items.iter().any(|i| {
            if x < i.b.x - tol || y < i.b.y - tol || x > i.b.x + i.b.w + tol || y > i.b.y + i.b.h + tol {
                return false;
            }
            let Some(l) = fl_doc::doc::find_layer(doc, Some(&i.id)).filter(|l| layer_shows(doc, l)) else { return false };
            let Some(d) = shown_drawing(doc, l, frame) else { return false };
            let (x, y) = i.offset.map_or((x, y), |o| (x - o.x, y - o.y));
            match i.holds {
                Holds::Pixels => {
                    let c = doc_to_pixel(x, y, i.step.0);
                    return block_seen(&block_of(Some(&d), &store.blobs, false).0, c.x, c.y);
                }
                Holds::Tiles => return tile_at(&d, i.step, i.origin, x, y).is_some_and(|c| c != 0),
                Holds::Shapes => {}
            }
            let shapes = list(&d, "shapes");
            i.hits.get_or_init(|| HitIndex::new(doc, &self.kinds, shapes)).top_at(shapes, doc, &self.kinds, x, y, tol).is_some_and(|k| picks(&i.only, &shapes[k]))
        })
    }

    /// Would a press here pick up the layers?
    fn many_grabs(&self, t: Tool, e: &ToolPointer, store: &Store, zoom: f64) -> Option<(Rc<Picked>, ShapeBox)> {
        if !matches!(t, Tool::Transform | Tool::Select(Way::Box)) {
            return None;
        }
        let p = self.many_picked(store)?;
        let b = p.bounds()?;
        let tol = HIT_TOL / zoom;
        let hit = match t {
            Tool::Transform => p.frame().is_some_and(|f| hit_box(&f, e.x, e.y, zoom).is_some()),
            // With a key held Select is adding to a pick or drawing a lasso. A pick that spans layers has the box's handles as well.
            _ => !e.shift && !e.alt && !e.modifier && (self.many_hit(store, &p, e.x, e.y, tol) || (spans(store).is_some() && p.frame().is_some_and(|f| hit_box(&f, e.x, e.y, zoom).is_some_and(|h| h != BoxHit::Move && h != BoxHit::Pivot)))),
        };
        hit.then_some((p, b))
    }

    /// The pen came down. True when it picked the layers up.
    pub(super) fn many_down(&mut self, t: Tool, e: &ToolPointer, cx: &mut Cx) -> bool {
        let Some((picked, bounds)) = self.many_grabs(t, e, cx.store, cx.zoom) else {
            // Outside the box there is nothing of theirs to press on.
            if t == Tool::Transform && self.many_picked(cx.store).is_some() {
                self.hints.push(OUTSIDE.into());
                return true;
            }
            return false;
        };
        let f0 = picked.frame().unwrap_or_else(|| frame_of(Rect { x: bounds.x, y: bounds.y, w: bounds.w, h: bounds.h }));
        // Select only ever moves; Transform's handles stretch and turn.
        let handles = t == Tool::Transform || spans(cx.store).is_some();
        let how = match (handles, hit_box(&f0, e.x, e.y, cx.zoom)) {
            (true, Some(BoxHit::Rotate)) => How::Turn(angle_from_pivot(&f0, (e.x, e.y))),
            (true, Some(h)) => h.handle().map_or(How::Move, How::Stretch),
            _ => How::Move,
        };
        let pulls = (how == How::Move && picked.step().is_none()).then(|| self.many_pulls(cx.store, &picked));
        let was = self.many_was(cx.store, &picked, how);
        self.many.drag = Some(Drag { how, f0, m: IDENTITY, was, tool: t, press: *e, picked, frame: cx.store.ui().frame, bounds, pulls, mark: None, by: (0.0, 0.0) });
        self.live_changed = true;
        true
    }

    /// What the layers hold that a drag shows changing as it goes: the tile maps for a move (their keys can't be lent a place), and the shapes
    /// for a stretch or a turn. Each drawing once. Pixel layers show their box until the pointer lets go.
    fn many_was(&self, store: &Store, picked: &Picked, how: How) -> Vec<Was> {
        let (doc, frame) = (store.doc(), store.ui().frame);
        let mut out: Vec<Was> = Vec::new();
        for i in &picked.items {
            let wanted = match how {
                How::Move => i.holds == Holds::Tiles,
                _ => i.holds == Holds::Shapes,
            };
            let Some(d) = wanted.then(|| fl_doc::doc::find_layer(doc, Some(&i.id)).and_then(|l| shown_drawing(doc, l, frame))).flatten() else { continue };
            let id = s(&d, "id").unwrap_or("").to_string();
            if out.iter().any(|w| w.id == id) {
                continue;
            }
            let o = i.offset.map_or((0.0, 0.0), |o| (o.x, o.y));
            out.push(Was { id, d: d.into_owned(), o, only: i.only.clone() });
        }
        out
    }

    /// What the box pulls onto: the page, guides and grid, and (with All layers on) the shapes of the layers that stay behind.
    fn many_pulls(&self, store: &Store, picked: &Picked) -> MovePulls {
        let doc = store.doc();
        let frame = store.ui().frame;
        let mut rest = serde_json::Map::new();
        for (k, v) in doc.as_object().into_iter().flatten() {
            if !matches!(k.as_str(), "layers" | "drawings" | "symbols" | "artboards") {
                rest.insert(k.clone(), v.clone());
            }
        }
        let (mut layers, mut drawings) = (Vec::new(), serde_json::Map::new());
        if self.snap.snap_all_layers {
            for l in list(doc, "layers").iter().filter(|l| !picked.items.iter().any(|i| s(l, "id") == Some(&i.id))) {
                let Some(d) = shown_drawing(doc, l, frame).filter(|d| s(d, "kind") == Some("vector")) else { continue };
                drawings.insert(s(&d, "id").unwrap_or("").to_string(), d.into_owned());
                layers.push(l.clone());
            }
            rest.insert("symbols".into(), doc.get("symbols").cloned().unwrap_or(Value::Null));
        }
        rest.insert("layers".into(), Value::Array(layers));
        rest.insert("drawings".into(), Value::Object(drawings));
        let rest = Value::Object(rest);
        move_pulls(&SnapCx::new(&rest, frame, &[], None, &self.snap).with_kinds(&self.kinds), false)
    }

    pub(super) fn many_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(g) = self.many.drag.as_mut() else { return };
        let (dx, dy) = (e.x - g.press.x, e.y - g.press.y);
        if g.mark.is_none() {
            if dx.hypot(dy) * cx.zoom < DRAG_PX {
                return;
            }
            g.mark = Some(cx.store.start_group());
        }
        if g.how != How::Move {
            let p = (e.x, e.y);
            let m = match g.how {
                How::Stretch(h) => stretch_box(&g.f0, h, p, e.shift, e.alt),
                How::Turn(start) => turn_box(&g.f0, start, p, e.shift),
                How::Move => IDENTITY,
            };
            self.live_changed = true;
            if m == g.m {
                return;
            }
            g.m = m;
            let next: Vec<(String, Value)> = g.was.iter().map(|w| (w.id.clone(), Value::Array(shapes_through(cx.store.doc(), &self.kinds, &w.d, &on_art(&m, w.o), &w.only)))).collect();
            cx.store.update(LABEL, |d| {
                for (id, shapes) in next {
                    d.put_key(&path!["drawings", &id], "shapes", Some(shapes));
                }
            }, UpdateOpts { coalesce: Some("move-layers-live".into()), ..Default::default() });
            return;
        }
        let mut by = whole_steps(dx, dy, g.picked.step(), e.shift);
        let mut show = SnapShow::default();
        if let Some(p) = g.pulls.as_ref().filter(|_| !e.modifier) {
            let (d, seen) = snap_move_with(p, self.snap.snap_distance, Some(g.bounds), by.0, by.1, cx.zoom);
            by = if e.shift { (if by.0 == 0.0 { 0.0 } else { d.0 }, if by.1 == 0.0 { 0.0 } else { d.1 }) } else { d };
            show = seen;
        }
        self.snap_show = show;
        self.live_changed = true;
        if by == g.by {
            return;
        }
        g.by = by;
        let to: Vec<(String, Offset)> = g
            .picked
            .items
            .iter()
            .map(|i| {
                let (ox, oy) = i.offset.map_or((0.0, 0.0), |o| (o.x, o.y));
                (i.id.clone(), Offset { x: ox + by.0, y: oy + by.1 })
            })
            .collect();
        Ops::new(cx.store, Behave::default()).lend_layer_offsets(&to, g.frame, LABEL, Some("move-layers-live".into()));
        // Tile maps can't be lent a place, so they are moved by whole tiles as they go.
        let tiles: Vec<(String, Value)> = g
            .was
            .iter()
            .map(|w| {
                let step = g.picked.items.iter().find(|i| i.holds == Holds::Tiles).map_or((1.0, 1.0), |i| i.step);
                (w.id.clone(), moved_tiles(&w.d, by, step)["cells"].clone())
            })
            .collect();
        if !tiles.is_empty() {
            cx.store.update(LABEL, |d| {
                for (id, cells) in tiles {
                    d.put_key(&path!["drawings", &id], "cells", Some(cells));
                }
            }, UpdateOpts { coalesce: Some("move-layers-live".into()), ..Default::default() });
        }
    }



    pub(super) fn many_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.many_move(e, cx);
        let Some(g) = self.many.drag.take() else { return };
        self.snap_show = SnapShow::default();
        self.live_changed = true;
        let Some(mark) = g.mark else {
            // A click that went nowhere is the tool's own click. Transform has nothing to click on a pixel layer.
            let vector = fl_doc::doc::find_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).is_some_and(|l| s(l, "kind") == Some("vector"));
            if vector {
                self.many.pass = true;
                self.down(g.tool, &g.press, cx);
                self.up(e, cx);
                self.many.pass = false;
            }
            return;
        };
        cx.store.abort_group(mark);
        let change = match g.how {
            How::Move => Change::By(g.by.0, g.by.1),
            _ => Change::Matrix(g.m),
        };
        if change != Change::By(0.0, 0.0) && change != Change::Matrix(IDENTITY) {
            self.many_ask(g.picked, change, None, cx);
        }
    }

    /// The press was called off: the layers are where they were.
    pub(super) fn many_cancel(&mut self, cx: &mut Cx) {
        let Some(g) = self.many.drag.take() else { return };
        if let Some(mark) = g.mark {
            cx.store.abort_group(mark);
        }
        self.snap_show = SnapShow::default();
        self.live_changed = true;
    }

    /// The arrow keys: every layer goes that many pixels (art pixels when a pixel layer is among them). Keys pressed close together are one
    /// undo step.
    pub(super) fn many_nudge(&mut self, dx: f64, dy: f64, cx: &mut Cx) -> bool {
        let Some(p) = self.many_picked(cx.store) else { return false };
        let k = p.step().unwrap_or((1.0, 1.0));
        self.many_ask(p, Change::By(dx * k.0, dy * k.1), Some("move-layers"), cx);
        true
    }

    fn many_ask(&mut self, picked: Rc<Picked>, change: Change, coalesce: Option<&'static str>, cx: &mut Cx) {
        let at = (cx.store.doc_version, cx.store.loads, cx.store.ui().frame.to_bits());
        self.many.waiting = Some(Waiting { picked, change, coalesce, at, got: Answers::new(), asking: None });
        self.many_pump(cx);
    }

    /// Goes as far as the answers allow: asks the next question, or lands the move. Called each frame while one is out.
    pub(super) fn many_pump(&mut self, cx: &mut Cx) {
        let Some(mut w) = self.many.waiting.take() else { return };
        if w.at != (cx.store.doc_version, cx.store.loads, cx.store.ui().frame.to_bits()) {
            return;
        }
        loop {
            if let Some((q, slot)) = &w.asking {
                let Some(v) = slot.borrow_mut().take() else { break };
                w.got.insert(q.to_string(), v);
                w.asking = None;
            }
            let Some(q) = self.many_question(&w, cx.store) else {
                return self.many_land(&w.picked, w.change, w.coalesce, &w.got, cx);
            };
            let slot: Rc<RefCell<Option<String>>> = Rc::default();
            let s = slot.clone();
            if cx.choices.choose(q, move |v| *s.borrow_mut() = Some(v)).is_err() {
                w.got.insert(q.to_string(), String::new());
            } else {
                w.asking = Some((q, slot));
            }
        }
        self.many.waiting = Some(w);
    }

    /// The first question any of the layers has that is not answered yet.
    fn many_question(&self, w: &Waiting, store: &mut Store) -> Option<&'static str> {
        let was = store.ui().clone();
        let q = w.picked.items.iter().filter(|i| lands(i, w.change)).find_map(|i| {
            store.set_ui(UiPatch { active_layer_id: Some(Some(i.id.clone())), ..Default::default() });
            let prep = prepare(store, &opts_for(i, None)).ok()?;
            next_question(store, &prep, &w.got)
        });
        store.set_ui(UiPatch { active_layer_id: Some(was.active_layer_id), layer_picks: Some(was.layer_picks), selection: Some(was.selection), elsewhere: Some(was.elsewhere), ..Default::default() });
        q
    }

    /// Moves (or stretches or turns) the art of every layer, as one undo step.
    fn many_land(&mut self, p: &Picked, change: Change, coalesce: Option<&str>, got: &Answers, cx: &mut Cx) {
        let before = cx.store.ui().clone();
        let mark = coalesce.is_none().then(|| cx.store.start_group());
        let how = Resample::of(cx.choices.current_choice(RESAMPLE_CHOICE).as_deref().unwrap_or("crisp"));
        // Two of the layers may show one drawing: it changes once.
        let moved: Rc<RefCell<HashSet<String>>> = Rc::default();
        let mut why: Option<EditResult> = None;
        let mut stayed: Vec<String> = Vec::new();
        for i in &p.items {
            if !lands(i, change) {
                let name = fl_doc::doc::find_layer(cx.store.doc(), Some(&i.id)).and_then(|l| s(l, "name")).unwrap_or("").to_string();
                stayed.push(format!("\"{name}\" (tiles only move)"));
                continue;
            }
            let Some(next) = self.landed(cx, i, change, how, before.frame) else { continue };
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(i.id.clone())), ..Default::default() });
            let once = moved.clone();
            let mut ecx = EditCx { choices: cx.choices, tracing: &mut self.tracing, answers: Some(got) };
            let r = edit_active_drawing(cx.store, &mut ecx, LABEL, opts_for(i, coalesce), move |d, t| {
                if once.borrow_mut().insert(t.drawing_id.clone()) {
                    for (k, v) in next {
                        d.put_key(&path!["drawings", &t.drawing_id], k, v);
                    }
                }
            });
            if r != EditResult::Ok {
                why = Some(r);
            }
        }
        // A pick that spans layers stays picked, to go on working on; whole layers leave nothing selected.
        let keep = !before.elsewhere.is_empty();
        cx.store.set_ui(UiPatch {
            active_layer_id: Some(before.active_layer_id),
            layer_picks: Some(before.layer_picks),
            selection: Some(if keep { before.selection } else { Vec::new() }),
            elsewhere: Some(before.elsewhere),
            ..Default::default()
        });
        if let Some(mark) = mark {
            cx.store.end_group(&mark, LABEL);
        }
        self.live_changed = true;
        stayed.extend(p.left.iter().cloned());
        if let Some(w) = why.and_then(EditResult::hint) {
            self.hints.push(w.into());
        } else if !stayed.is_empty() {
            self.hints.push(format!("Stayed where they were: {}.", stayed.join(", ")));
        }
    }

    /// The fields of a layer's drawing after the change, worked out before the edit (pixels go in as a new blob first).
    fn landed(&self, cx: &mut Cx, i: &Item, change: Change, how: Resample, frame: f64) -> Option<Vec<(&'static str, Option<Value>)>> {
        let doc = cx.store.doc();
        let l = fl_doc::doc::find_layer(doc, Some(&i.id))?;
        let d = shown_drawing(doc, l, frame)?;
        let o = i.offset.map_or((0.0, 0.0), |o| (o.x, o.y));
        Some(match (i.holds, change) {
            (Holds::Shapes, Change::By(dx, dy)) => vec![("shapes", Some(Value::Array(shapes_through(doc, &self.kinds, &d, &translate(dx, dy), &i.only))))],
            (Holds::Shapes, Change::Matrix(m)) => vec![("shapes", Some(Value::Array(shapes_through(doc, &self.kinds, &d, &on_art(&m, o), &i.only))))],
            (Holds::Tiles, Change::By(dx, dy)) => vec![("cells", moved_tiles(&d, (dx, dy), i.step).get("cells").cloned())],
            (Holds::Tiles, Change::Matrix(_)) => return None,
            (Holds::Pixels, Change::By(dx, dy)) => {
                let (w, h) = pixel_grid(doc, l);
                let (ox, oy) = ((dx / i.step.0).round() as i64, (dy / i.step.1).round() as i64);
                let mut copies = Vec::new();
                let mut out = fl_doc::page_resize::regrid_pixels(&d, &cx.store.blobs, w as i64, h as i64, ox, oy, &mut copies);
                // Words kept as words go along: they are placed on the layer, not on the block.
                if let Some(words) = out.get_mut("texts").and_then(Value::as_array_mut) {
                    for t in words {
                        t["x"] = json!(f_or(t, "x", 0.0) as i64 + ox);
                        t["y"] = json!(f_or(t, "y", 0.0) as i64 + oy);
                    }
                }
                let next = ["x", "y", "width", "height", "pixels", "texts"].map(|k| (k, out.get(k).cloned())).to_vec();
                drop(d);
                for c in copies {
                    c.apply(&mut cx.store.blobs);
                }
                next
            }
            (Holds::Pixels, Change::Matrix(m)) => {
                let (gw, gh) = pixel_grid(doc, l);
                let block = super::pixel::block_placed(&d, &cx.store.blobs);
                if block.width == 0 || block.height == 0 {
                    return None;
                }
                let grid = super::pixel::fill::place_on_grid(&block, gw, gh);
                let b = Box4 { x0: block.x, y0: block.y, x1: block.x + block.width as i64 - 1, y1: block.y + block.height as i64 - 1 };
                let art = super::transform::maths::to_art(&on_art(&m, o), i.step.0);
                let pixels = resample_pixels(&Img { width: gw, height: gh, pixels: grid }, b, &art, how, None);
                let placed = super::dab::session::trim_pixels(pixels, gw, gh, 0, 0);
                // Words kept as words go where their anchor is carried.
                let words = d.get("texts").and_then(Value::as_array).map(|ws| {
                    let ws: Vec<Value> = ws
                        .iter()
                        .map(|t| {
                            let (x, y) = apply(&art, f_or(t, "x", 0.0), f_or(t, "y", 0.0));
                            let mut t = t.clone();
                            t["x"] = json!(x.round() as i64);
                            t["y"] = json!(y.round() as i64);
                            t
                        })
                        .collect();
                    Value::Array(ws)
                });
                drop(d);
                let key = format!("stroke:{}", fl_doc::doc::uid("s"));
                let (x, y, w, h) = (placed.x, placed.y, placed.width, placed.height);
                cx.store.blobs.insert(key.clone(), Arc::new(placed.pixels));
                vec![
                    ("x", (x != 0).then(|| json!(x))),
                    ("y", (y != 0).then(|| json!(y))),
                    ("width", Some(json!(w))),
                    ("height", Some(json!(h))),
                    ("pixels", Some(json!({"$blob": key}))),
                    ("texts", words),
                ]
            }
        })
    }

    /// The arrow over the layers, when a press would pick them up.
    pub(super) fn many_hover(&self, t: Tool, e: &ToolPointer, cx: &Cx) -> Option<Cursor> {
        let (p, _) = self.many_grabs(t, e, cx.store, cx.zoom)?;
        if t != Tool::Transform {
            return Some(Cursor::Move);
        }
        let f = p.frame()?;
        Some(match hit_box(&f, e.x, e.y, cx.zoom)? {
            BoxHit::Rotate => Cursor::Grab,
            h => h.handle().map_or(Cursor::Move, |h| arrow_for(&f, h, false)),
        })
    }

    /// Is the tool in hand working on several layers at once (so on the page, not on the picked layer's own art)?
    pub fn works_on_page(&self, store: &Store) -> bool {
        self.many.busy() || self.many.waiting.is_some() || self.many_picked(store).is_some()
    }

    /// How many layers the Transform tool's box is round (0 when it is not round layers).
    pub fn many_count(&self, store: &Store) -> usize {
        self.many_picked(store).map_or(0, |p| p.items.len())
    }

    /// One box round the lot and a thin one round each layer: always with Transform, with its handles, and while they are dragged with Select.
    pub fn many_paint(&self, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, store: &Store, ink: Color32, tool: &str) {
        let spanning = spans(store).is_some();
        let (picked, m) = match &self.many.drag {
            Some(g) if g.mark.is_some() => (g.picked.clone(), if g.how == How::Move { translate(g.by.0, g.by.1) } else { g.m }),
            _ if tool == "transform" || spanning => match self.many_picked(store) {
                Some(p) => (p, IDENTITY),
                None => return,
            },
            _ => return,
        };
        let quad = |b: &ShapeBox| {
            let f = frame_of(Rect { x: b.x, y: b.y, w: b.w, h: b.h });
            corners(&Frame { m, ..f }).iter().map(|p| to_win(*p)).collect::<Vec<Pos2>>()
        };
        if picked.items.len() > 1 {
            for i in &picked.items {
                painter.add(Shape::closed_line(quad(&i.b), Stroke::new(1.0, ink.gamma_multiply(0.5))));
            }
        }
        let Some(f) = picked.frame() else { return };
        let f = Frame { m, ..f };
        if tool == "transform" || spanning {
            super::transform::paint::paint_box(painter, to_win, &f, zoom, ink, false);
        } else {
            let q: Vec<Pos2> = corners(&f).iter().map(|p| to_win(*p)).collect();
            painter.add(Shape::closed_line(q.clone(), Stroke::new(3.0, Color32::from_white_alpha(204))));
            painter.add(Shape::closed_line(q, Stroke::new(1.25, ink)));
        }
    }
}

/// Shapes put through a matrix, the way the Transform tool puts them (with `only`, just those; the rest stay as they are).
fn shapes_through(doc: &Value, kinds: &fl_doc::shape_kinds::ShapeKinds, d: &Value, m: &Matrix, only: &Option<Rc<HashSet<String>>>) -> Vec<Value> {
    list(d, "shapes").iter().map(|sh| if picks(only, sh) { carry_repeat(&transform_picked(doc, kinds, sh, m, &PartMap::new()), m) } else { sh.clone() }).collect()
}

/// Is this shape among those that go?
fn picks(only: &Option<Rc<HashSet<String>>>, sh: &Value) -> bool {
    only.as_ref().is_none_or(|o| s(sh, "id").is_some_and(|id| o.contains(id)))
}

impl Draw {
    /// Shift+click on a shape on another layer: it joins the pick (with the rest of its group), or leaves it when it was in.
    pub(super) fn span_toggle(&mut self, layer_id: &str, shape_id: &str, cx: &mut Cx) {
        let (doc, ui) = (cx.store.doc(), cx.store.ui());
        let Some(l) = fl_doc::doc::find_layer(doc, Some(layer_id)).filter(|l| spannable(doc, l)) else { return };
        let Some(d) = shown_drawing(doc, l, ui.frame) else { return };
        let family = super::pick::with_groups(list(&d, "shapes"), &[shape_id.to_string()]);
        let mut elsewhere = ui.elsewhere.clone();
        match elsewhere.iter_mut().find(|(l, _)| l == layer_id) {
            Some((_, ids)) if ids.iter().any(|i| i == shape_id) => ids.retain(|i| !family.contains(i)),
            Some((_, ids)) => ids.extend(family.into_iter().filter(|f| !ids.contains(f)).collect::<Vec<_>>()),
            None => elsewhere.push((layer_id.to_string(), family)),
        }
        drop(d);
        set_spans(cx.store, elsewhere);
        self.live_changed = true;
    }

    /// Delete with shapes picked on several layers: they all go, layer by layer, in one undo step. False when the pick is on one layer.
    pub(super) fn many_delete(&mut self, cx: &mut Cx, label: &str) -> bool {
        let Some(sp) = spans(cx.store) else { return false };
        let was = cx.store.ui().active_layer_id.clone();
        let mark = cx.store.start_group();
        for (layer, ids) in sp {
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer)), selection: Some(ids), ..Default::default() });
            self.delete_selected(cx, label);
        }
        cx.store.set_ui(UiPatch { active_layer_id: Some(was), selection: Some(Vec::new()), layer_picks: Some(Vec::new()), ..Default::default() });
        cx.store.end_group(&mark, label);
        self.live_changed = true;
        true
    }

    /// A box or lasso let go of: it picks what it covers on the other layers you can see and work on too (whole shapes), on top of what
    /// Shift kept (`before`). Only with picking from any layer on.
    pub(super) fn span_area(&mut self, cx: &mut Cx, area: &super::pick::Area, before: Vec<(String, Vec<String>)>) {
        if !self.sel.prefs.auto_layer {
            return;
        }
        let (doc, ui) = (cx.store.doc(), cx.store.ui());
        let mut elsewhere = before;
        for l in list(doc, "layers") {
            let Some(id) = s(l, "id").filter(|id| ui.active_layer_id.as_deref() != Some(*id) && spannable(doc, l)) else { continue };
            let Some(d) = shown_drawing(doc, l, ui.frame).filter(|d| s(d, "kind") == Some("vector")) else { continue };
            // The shapes sit on the layer, which its key may have moved.
            let o = cel_offset_at(l, ui.frame).map_or((0.0, 0.0), |o| (o.x, o.y));
            let here = match area {
                super::pick::Area::Box(b) => super::pick::Area::Box(ShapeBox { x: b.x - o.0, y: b.y - o.1, ..*b }),
                super::pick::Area::Lasso(p) => super::pick::Area::Lasso(p.iter().map(|q| (q.0 - o.0, q.1 - o.1)).collect()),
            };
            let shapes = list(&d, "shapes");
            let got = super::pick::pick_scoped(doc, &self.kinds, shapes, &here, super::pick::Scope::Whole, false, None).ids;
            if got.is_empty() {
                continue;
            }
            let got = super::pick::with_groups(shapes, &got);
            match elsewhere.iter_mut().find(|(x, _)| x == id) {
                Some((_, ids)) => ids.extend(got.into_iter().filter(|g| !ids.contains(g)).collect::<Vec<_>>()),
                None => elsewhere.push((id.to_string(), got)),
            }
        }
        if !elsewhere.is_empty() {
            set_spans(cx.store, elsewhere);
            self.live_changed = true;
        }
    }
}

/// Can a pick that spans layers take shapes from this layer: a vector layer you can see, not locked, not a mask, not tied to bones?
fn spannable(doc: &Value, l: &Value) -> bool {
    s(l, "kind").unwrap_or("vector") == "vector" && !jv::has(l, "mask") && can_offset(l) && layer_shows(doc, l) && !layer_locked(doc, l)
}

/// Puts the shapes picked on other layers in place, with the layer picks to match (the active layer and each layer with something on it).
fn set_spans(store: &mut Store, elsewhere: Vec<(String, Vec<String>)>) {
    let elsewhere: Vec<(String, Vec<String>)> = elsewhere.into_iter().filter(|(_, ids)| !ids.is_empty()).collect();
    let active = store.ui().active_layer_id.clone();
    let picks: Vec<String> = if elsewhere.is_empty() { Vec::new() } else { active.into_iter().chain(elsewhere.iter().map(|(l, _)| l.clone())).collect() };
    store.set_ui(UiPatch { layer_picks: Some(picks), elsewhere: Some(elsewhere), ..Default::default() });
}

/// The box round the particles of an emitter you can see `local` frames into its run (as the renderer leaves out ones too faint or small
/// to show). None when there are none.
fn spray_box(doc: &Value, sh: &Value, local: f64) -> Option<ShapeBox> {
    let p = fl_particles::model::Params::of(sh);
    let t = local.max(0.0) / f_or(doc, "fps", 24.0).max(1.0);
    let seen = fl_particles::model::particles_at(&p, t).into_iter().filter(|q| q.alpha * p.opacity > 0.003 && q.size > 0.01);
    union(seen.map(|q| ShapeBox { x: q.x - q.size / 2.0, y: q.y - q.size / 2.0, w: q.size, h: q.size }))
}

/// Does this layer take this change? Tile maps only move.
fn lands(i: &Item, change: Change) -> bool {
    i.holds != Holds::Tiles || matches!(change, Change::By(..))
}

/// The edit's options for a layer of this kind.
fn opts_for<'a>(i: &Item, coalesce: Option<&'a str>) -> EditOpts<'a> {
    EditOpts { coalesce, pixel: i.holds == Holds::Pixels, tilemap: i.holds == Holds::Tiles, ..Default::default() }
}

/// A matrix on the page as it works on a layer's own art, for a layer whose key is moved by `o`.
fn on_art(m: &Matrix, o: (f64, f64)) -> Matrix {
    if o == (0.0, 0.0) {
        return *m;
    }
    multiply(&translate(-o.0, -o.1), &multiply(m, &translate(o.0, o.1)))
}

/// The box round a tile map's tiles, on the page.
fn tiles_box(d: &Value, step: (f64, f64), origin: (f64, f64)) -> Option<ShapeBox> {
    let cols = f_or(d, "columns", 0.0).max(1.0) as usize;
    let at: Vec<(usize, usize)> = list(d, "cells").iter().enumerate().filter(|(_, c)| c.as_f64().unwrap_or(0.0) != 0.0).map(|(i, _)| (i % cols, i / cols)).collect();
    let (c0, c1) = (at.iter().map(|a| a.0).min()?, at.iter().map(|a| a.0).max()?);
    let (r0, r1) = (at.iter().map(|a| a.1).min()?, at.iter().map(|a| a.1).max()?);
    Some(ShapeBox { x: origin.0 + c0 as f64 * step.0, y: origin.1 + r0 as f64 * step.1, w: (c1 - c0 + 1) as f64 * step.0, h: (r1 - r0 + 1) as f64 * step.1 })
}

/// The tile under a point on the page (0 for an empty cell), or none off the map.
fn tile_at(d: &Value, step: (f64, f64), origin: (f64, f64), x: f64, y: f64) -> Option<u64> {
    let (cols, rows) = (f_or(d, "columns", 0.0) as i64, f_or(d, "rows", 0.0) as i64);
    let (c, r) = (((x - origin.0) / step.0).floor() as i64, ((y - origin.1) / step.1).floor() as i64);
    (c >= 0 && r >= 0 && c < cols && r < rows).then(|| list(d, "cells").get((r * cols + c) as usize).and_then(Value::as_f64).unwrap_or(0.0) as u64)
}

/// A tile map moved by `by` (document pixels), in whole tiles; tiles pushed off the map are dropped.
fn moved_tiles(d: &Value, by: (f64, f64), step: (f64, f64)) -> Value {
    let (ox, oy) = ((by.0 / step.0).round() as i64, (by.1 / step.1).round() as i64);
    fl_doc::page_resize::regrid_tiles(d, f_or(d, "columns", 0.0) as i64, f_or(d, "rows", 0.0) as i64, ox, oy)
}

#[cfg(test)]
mod tests {
    use super::super::clip::ToolCmd;
    use super::*;
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;
    use fl_pen::buttons::PointerType;
    use fl_pen::settings::PenSettings;

    fn rect(id: &str, x: f64, y: f64) -> Value {
        let p = |x: f64, y: f64| json!({"x": x, "y": y});
        json!({"id": id, "type": "path", "fill": "#333333", "opacity": 1, "paths": [{"closed": true, "points": [p(x, y), p(x + 20.0, y), p(x + 20.0, y + 20.0), p(x, y + 20.0)]}]})
    }

    fn layer(id: &str, kind: &str, drawing: &str) -> Value {
        let mut l = json!({"id": id, "name": id, "kind": kind, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": format!("c-{id}"), "start": 0, "length": 1, "drawingId": drawing}]});
        if kind == "pixel" {
            l["pixelSize"] = json!(4);
        }
        l
    }

    /// Two vector layers (squares at 10,10 and 60,60), and a pixel layer with a 2 by 2 block at cell 25,5 on 4 pixel squares (100,20).
    fn doc() -> Value {
        json!({"id": "doc", "width": 200, "height": 200, "fps": 12, "length": 1, "drawings": {
            "d1": {"id": "d1", "kind": "vector", "shapes": [rect("r1", 10.0, 10.0)]},
            "d2": {"id": "d2", "kind": "vector", "shapes": [rect("r2", 60.0, 60.0)]},
            "p1": {"id": "p1", "kind": "pixel", "x": 25, "y": 5, "width": 2, "height": 2, "pixels": {"$blob": "b1"}},
        }, "layers": [layer("a", "vector", "d1"), layer("b", "vector", "d2"), layer("p", "pixel", "p1")]})
    }

    struct Run {
        store: Store,
        draw: Draw,
        choices: Choices,
        pen: PenSettings,
        now: Rc<std::cell::Cell<f64>>,
    }

    fn ptr(x: f64, y: f64) -> ToolPointer {
        ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None }
    }

    impl Run {
        fn new(doc: Value, tool: &str, picks: &[&str]) -> Run {
            let mut store = Store::new(doc);
            store.blobs.insert("b1".to_string(), vec![255u8; 16]);
            let now = Rc::new(std::cell::Cell::new(1_000_000.0));
            let n = now.clone();
            store.clock = Box::new(move || n.get());
            store.set_ui(UiPatch { tool: Some(tool.into()), active_layer_id: Some(Some(picks[0].into())), layer_picks: Some(picks.iter().map(|s| s.to_string()).collect()), selection: Some(Vec::new()), ..Default::default() });
            let mut draw = Draw::new();
            draw.snap.snap = false;
            let (_, defs) = crate::app::shell::data::load_catalogue();
            let choices = Choices::new(Owners::new(), None);
            for d in defs {
                choices.register_choice(d);
            }
            Run { store, draw, choices, pen: PenSettings::default(), now }
        }

        fn with<R>(&mut self, f: impl FnOnce(&mut Draw, &mut Cx) -> R) -> R {
            let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
            f(&mut self.draw, &mut cx)
        }

        fn down(&mut self, x: f64, y: f64) {
            let t = Tool::of(&self.store.ui().tool).unwrap();
            self.with(|d, cx| d.down(t, &ptr(x, y), cx));
        }

        fn drag(&mut self, from: (f64, f64), to: (f64, f64)) {
            self.down(from.0, from.1);
            for k in 1..=4 {
                let f = k as f64 / 4.0;
                // A slow hand: longer between moves than steps join in.
                self.now.set(self.now.get() + 2000.0);
                self.with(|d, cx| d.move_to(&ptr(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f), cx));
            }
            self.with(|d, cx| d.up(&ptr(to.0, to.1), cx));
            self.with(|d, cx| d.frame(cx));
        }

        fn corner(&self, d: &str) -> (f64, f64) {
            let p = &self.store.doc()["drawings"][d]["shapes"][0]["paths"][0]["points"][0];
            (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())
        }

        fn steps(&self) -> usize {
            self.store.history_list().0.len()
        }
    }

    #[test]
    fn transform_moves_every_picked_layer_as_one_undo_step() {
        let mut r = Run::new(doc(), "transform", &["a", "b"]);
        let before = r.store.doc().clone();
        // The middle of the box, where neither layer has anything.
        r.drag((45.0, 45.0), (52.0, 48.0));
        assert_eq!((r.corner("d1"), r.corner("d2")), ((17.0, 13.0), (67.0, 63.0)));
        assert_eq!(r.steps(), 1, "one step, however slow the hand");
        assert_eq!(r.store.undo_label(), Some(LABEL));
        assert!(r.store.doc()["layers"].as_array().unwrap().iter().all(|l| l["cels"][0].get("offset").is_none()), "the art itself moved, the keys stay where they were");
        assert_eq!(r.store.ui().layer_picks, ["a", "b"], "still picked, for another go");
        assert_eq!(r.store.ui().active_layer_id.as_deref(), Some("a"));
        r.store.undo();
        assert_eq!(r.store.doc(), &before);
    }

    #[test]
    fn a_drag_shows_the_layers_on_the_way_and_calling_it_off_leaves_no_trace() {
        let mut r = Run::new(doc(), "transform", &["a", "b"]);
        let before = r.store.doc().clone();
        r.down(45.0, 45.0);
        r.with(|d, cx| d.move_to(&ptr(65.0, 45.0), cx));
        let at = |r: &Run, i: usize| cel_offset_at(&r.store.doc()["layers"][i], 0.0).map(|o| (o.x, o.y));
        assert_eq!((at(&r, 0), at(&r, 1)), (Some((20.0, 0.0)), Some((20.0, 0.0))));
        assert!(r.with(|d, cx| d.cancel_press(cx)));
        assert_eq!(r.store.doc(), &before);
        assert_eq!(r.steps(), 0);
    }

    #[test]
    fn with_pixels_among_them_they_all_go_by_whole_art_pixels_and_pixels_stop_at_the_page_edge() {
        let mut r = Run::new(doc(), "transform", &["a", "p"]);
        r.drag((50.0, 20.0), (59.0, 20.0));
        assert_eq!(r.corner("d1"), (18.0, 10.0), "9 pixels is nearest to two art pixels of 4");
        assert_eq!(r.store.doc()["drawings"]["p1"]["x"], json!(27));
        // Off the top: the block's first row is cut, and Undo has it back.
        r.drag((50.0, 20.0), (50.0, -4.0));
        let p = &r.store.doc()["drawings"]["p1"];
        assert_eq!((p.get("y"), &p["height"]), (None, &json!(1)), "{p}");
        r.store.undo();
        assert_eq!(r.store.doc()["drawings"]["p1"]["height"], json!(2));
    }

    #[test]
    fn select_moves_them_from_any_of_their_art_and_works_as_ever_from_an_empty_spot() {
        let mut r = Run::new(doc(), "select", &["a", "b"]);
        r.drag((70.0, 70.0), (75.0, 70.0));
        assert_eq!((r.corner("d1"), r.corner("d2")), ((15.0, 10.0), (65.0, 60.0)));
        // From a spot between them: a box to select with.
        r.drag((5.0, 5.0), (45.0, 45.0));
        assert_eq!(r.corner("d1"), (15.0, 10.0));
        assert_eq!(r.store.ui().selection, ["r1"]);
        // With a shape selected, a drag is that shape's.
        r.drag((25.0, 20.0), (35.0, 20.0));
        assert_eq!((r.corner("d1"), r.corner("d2")), ((25.0, 10.0), (65.0, 60.0)));
    }

    #[test]
    fn a_press_outside_the_box_says_where_to_drag_and_moves_nothing() {
        let mut r = Run::new(doc(), "transform", &["a", "b"]);
        r.drag((150.0, 150.0), (170.0, 150.0));
        assert_eq!((r.corner("d1"), r.steps()), ((10.0, 10.0), 0));
        assert_eq!(r.draw.hints, [OUTSIDE]);
    }

    #[test]
    fn a_click_still_picks_one_shape() {
        let mut r = Run::new(doc(), "select", &["a", "b"]);
        r.drag((20.0, 20.0), (20.0, 20.0));
        assert_eq!(r.store.ui().selection, ["r1"]);
        assert_eq!(r.steps(), 0);
    }

    #[test]
    fn on_a_held_frame_the_hold_stays_whole_until_it_lands_and_undo_goes_all_the_way_back() {
        let mut d = doc();
        for i in 0..3 {
            d["layers"][i]["cels"][0]["length"] = json!(24);
        }
        d["length"] = json!(24);
        let mut r = Run::new(d, "transform", &["a", "b"]);
        r.store.set_ui(UiPatch { frame: Some(9.0), ..Default::default() });
        let before = r.store.doc().clone();
        r.down(45.0, 45.0);
        r.with(|d, cx| d.move_to(&ptr(65.0, 45.0), cx));
        assert_eq!(r.store.doc()["layers"][0]["cels"].as_array().unwrap().len(), 1, "not cut while it is only on its way");
        r.with(|d, cx| d.up(&ptr(65.0, 45.0), cx));
        // The usual answer for a held drawing: this frame gets its own.
        assert_eq!(r.store.doc()["layers"][0]["cels"].as_array().unwrap().len(), 2);
        assert_eq!(r.corner("d1"), (10.0, 10.0));
        for _ in 0..3 {
            r.now.set(r.now.get() + 350.0);
            r.with(|d, cx| d.run_cmd(ToolCmd::Nudge { dx: -10.0, dy: 0.0 }, cx));
        }
        assert_eq!(r.steps(), 2, "the drag, and the arrow keys");
        r.store.undo();
        r.store.undo();
        assert_eq!(r.store.doc(), &before);
    }

    #[test]
    fn a_held_frame_asks_once_for_all_of_them_and_the_move_lands_with_the_answer() {
        let mut d = doc();
        for i in 0..3 {
            d["layers"][i]["cels"][0]["length"] = json!(24);
        }
        d["length"] = json!(24);
        let mut r = Run::new(d, "transform", &["a", "b"]);
        r.store.set_ui(UiPatch { frame: Some(9.0), ..Default::default() });
        let out: Rc<RefCell<Vec<fl_doc::choices::Reply>>> = Rc::default();
        let o = out.clone();
        r.choices.set_asker(Some(Rc::new(move |_, reply| o.borrow_mut().push(reply))));
        r.drag((45.0, 45.0), (65.0, 45.0));
        assert_eq!((out.borrow().len(), r.steps()), (1, 0), "asked, and nothing moved yet");
        let ask = out.borrow_mut().pop().unwrap();
        ask(Some(fl_doc::choices::Answer { value: "edit-held".into(), remember: false }));
        r.with(|d, cx| d.frame(cx));
        assert!(out.borrow().is_empty(), "once, not once a layer");
        assert_eq!((r.corner("d1"), r.corner("d2"), r.steps()), ((30.0, 10.0), (80.0, 60.0), 1));
        assert_eq!(r.store.doc()["layers"][0]["cels"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_new_key_cut_from_a_hold_carries_its_emitters_on() {
        let mut d = doc();
        for i in 0..3 {
            d["layers"][i]["cels"][0]["length"] = json!(24);
        }
        d["length"] = json!(24);
        // Only "a" has an emitter, so only its new key says how far it had run.
        d["drawings"]["d1"]["shapes"].as_array_mut().unwrap().push(json!({"id": "e1", "type": "particles", "x": 20, "y": 20}));
        let mut r = Run::new(d, "transform", &["a", "b"]);
        r.choices.set_choice("draw.heldFrame", Some("new-key"));
        r.store.set_ui(UiPatch { frame: Some(9.0), ..Default::default() });
        r.drag((45.0, 45.0), (65.0, 45.0));
        let cels = r.store.doc()["layers"][0]["cels"].clone();
        assert_eq!((cels[1]["start"].clone(), cels[1]["runFrom"].clone()), (json!(9), json!(9)), "{cels}");
        assert!(cels[0].get("runFrom").is_none());
        let plain = r.store.doc()["layers"][1]["cels"].clone();
        assert!(plain[1].get("runFrom").is_none(), "{plain}");
    }

    /// Layer "a" has a second square far off at 150,150 that is never picked.
    fn spread() -> Value {
        let mut d = doc();
        d["drawings"]["d1"]["shapes"].as_array_mut().unwrap().push(rect("r3", 150.0, 150.0));
        d
    }

    fn click(r: &mut Run, x: f64, y: f64, shift: bool) {
        let t = Tool::of(&r.store.ui().tool).unwrap();
        let p = ToolPointer { shift, ..ptr(x, y) };
        r.with(|d, cx| {
            d.down(t, &p, cx);
            d.up(&p, cx);
            d.frame(cx);
        });
    }

    fn at(r: &Run, d: &str, i: usize) -> (f64, f64) {
        let p = &r.store.doc()["drawings"][d]["shapes"][i]["paths"][0]["points"][0];
        (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())
    }

    #[test]
    fn a_box_picks_shapes_on_every_layer_and_a_drag_from_any_of_them_moves_just_those() {
        let mut r = Run::new(spread(), "select", &["a"]);
        r.drag((0.0, 0.0), (100.0, 100.0));
        assert_eq!(r.store.ui().selection, ["r1"]);
        assert_eq!(r.store.ui().elsewhere, [("b".to_string(), vec!["r2".to_string()])]);
        assert_eq!(r.store.ui().layer_picks, ["a", "b"]);
        // A drag from the square on the other layer takes both.
        r.drag((70.0, 70.0), (80.0, 75.0));
        assert_eq!((at(&r, "d1", 0), at(&r, "d2", 0), at(&r, "d1", 1)), ((20.0, 15.0), (70.0, 65.0), (150.0, 150.0)));
        assert_eq!(r.steps(), 1);
        assert_eq!(r.store.ui().elsewhere.len(), 1, "still picked, for another go");
        // The arrow keys too.
        r.with(|d, cx| d.many_nudge(1.0, 0.0, cx));
        assert_eq!((at(&r, "d1", 0), at(&r, "d2", 0), at(&r, "d1", 1)), ((21.0, 15.0), (71.0, 65.0), (150.0, 150.0)));
        // A click on nothing lets go of the lot, layer picks and all.
        click(&mut r, 120.0, 20.0, false);
        assert!(r.store.ui().elsewhere.is_empty() && r.store.ui().selection.is_empty());
        assert!(r.store.ui().layer_picks.is_empty());
    }

    #[test]
    fn shift_click_adds_a_shape_from_another_layer_and_takes_it_off_again() {
        let mut r = Run::new(spread(), "select", &["a"]);
        click(&mut r, 15.0, 15.0, false);
        assert_eq!(r.store.ui().selection, ["r1"]);
        click(&mut r, 65.0, 65.0, true);
        assert_eq!(r.store.ui().active_layer_id.as_deref(), Some("a"), "the layer you're on stays");
        assert_eq!(r.store.ui().elsewhere, [("b".to_string(), vec!["r2".to_string()])]);
        // Shift+click on the layer you're on adds there and keeps the other layer's.
        click(&mut r, 155.0, 155.0, true);
        assert_eq!(r.store.ui().selection, ["r1", "r3"]);
        assert_eq!(r.store.ui().elsewhere.len(), 1);
        click(&mut r, 65.0, 65.0, true);
        assert!(r.store.ui().elsewhere.is_empty());
        assert!(r.store.ui().layer_picks.is_empty());
    }

    #[test]
    fn the_box_goes_round_the_sparks_you_can_see_not_just_their_emitter() {
        let mut d = doc();
        d["length"] = json!(24);
        d["layers"][1]["cels"][0]["length"] = json!(24);
        // A burst from a point at 100,100 that flies out a long way.
        d["drawings"]["d2"]["shapes"] = json!([{"id": "e", "type": "particles", "transform": {"x": 100, "y": 100, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0},
            "seed": 3, "emitter": "point", "rate": 0, "burst": 30, "life": 3, "variance": 0.2, "speed": 200, "direction": 0, "spread": 180, "gravity": 0,
            "wind": 0, "drag": 0, "sizeStart": 6, "sizeEnd": 6, "colorStart": "#ffffff", "colorEnd": "#ffffff", "opacityStart": 1, "opacityEnd": 1, "sprite": "dot", "opacity": 1}]);
        let mut r = Run::new(d, "transform", &["a", "b"]);
        let at0 = r.draw.many_picked(&r.store).unwrap().bounds().unwrap();
        r.store.set_ui(UiPatch { frame: Some(6.0), ..Default::default() });
        let later = r.draw.many_picked(&r.store).unwrap().bounds().unwrap();
        // Half a second in at 12 a second, flying 200 a second: about 100 out from the middle every way.
        assert!(later.w > at0.w + 60.0 && later.x < 30.0, "{at0:?} {later:?}");
    }

    #[test]
    fn delete_takes_the_shapes_picked_on_every_layer_in_one_step() {
        let mut r = Run::new(spread(), "select", &["a"]);
        r.drag((0.0, 0.0), (100.0, 100.0));
        r.with(|d, cx| d.delete_selected(cx, "Delete"));
        let ids = |r: &Run, d: &str| list(&r.store.doc()["drawings"][d], "shapes").iter().map(|x| s(x, "id").unwrap_or("").to_string()).collect::<Vec<_>>();
        assert_eq!((ids(&r, "d1"), ids(&r, "d2")), (vec!["r3".to_string()], vec![]));
        assert_eq!(r.store.ui().active_layer_id.as_deref(), Some("a"));
        assert!(r.store.ui().elsewhere.is_empty() && r.store.ui().layer_picks.is_empty());
        r.store.undo();
        assert_eq!((ids(&r, "d1").len(), ids(&r, "d2").len()), (2, 1));
    }

    #[test]
    fn locked_and_hidden_layers_are_left_out_of_a_box() {
        let mut d = spread();
        d["layers"][1]["locked"] = json!(true);
        let mut r = Run::new(d, "select", &["a"]);
        r.drag((0.0, 0.0), (100.0, 100.0));
        assert!(r.store.ui().elsewhere.is_empty());
        let mut d = spread();
        d["layers"][1]["visible"] = json!(false);
        let mut r = Run::new(d, "select", &["a"]);
        r.drag((0.0, 0.0), (100.0, 100.0));
        assert!(r.store.ui().elsewhere.is_empty());
    }

    #[test]
    fn transform_stretches_just_the_shapes_picked_across_layers() {
        let mut r = Run::new(spread(), "select", &["a"]);
        r.drag((0.0, 0.0), (100.0, 100.0));
        r.store.set_ui(UiPatch { tool: Some("transform".into()), ..Default::default() });
        assert_eq!(r.store.ui().elsewhere.len(), 1, "changing tool keeps the pick");
        // The box is round the two squares: 10,10 to 80,80.
        r.drag((80.0, 80.0), (150.0, 150.0));
        assert!(near(at(&r, "d1", 0), (10.0, 10.0)) && near(at(&r, "d2", 0), (110.0, 110.0)), "{:?}", at(&r, "d2", 0));
        assert_eq!(at(&r, "d1", 1), (150.0, 150.0));
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn a_corner_of_the_box_stretches_every_layer_from_the_far_corner() {
        let mut r = Run::new(doc(), "transform", &["a", "b"]);
        // The box is 10,10 to 80,80: the bottom right corner, dragged twice as far out.
        r.drag((80.0, 80.0), (150.0, 150.0));
        assert!(near(r.corner("d1"), (10.0, 10.0)) && near(r.corner("d2"), (110.0, 110.0)), "{:?} {:?}", r.corner("d1"), r.corner("d2"));
        assert_eq!(r.steps(), 1);
        r.store.undo();
        assert_eq!((r.corner("d1"), r.corner("d2")), ((10.0, 10.0), (60.0, 60.0)));
    }

    #[test]
    fn the_knob_turns_every_layer_round_the_middle_of_the_box() {
        let mut r = Run::new(doc(), "transform", &["a", "b"]);
        let f = r.draw.many_picked(&r.store).unwrap().frame().unwrap();
        let knob = super::super::transform::maths::rotate_knob(&f, 1.0).1;
        // From straight above the middle (45, 45) to straight right of it: a quarter turn clockwise.
        let reach = 45.0 - knob.1;
        r.drag(knob, (45.0 + reach, 45.0));
        assert!(near(r.corner("d1"), (80.0, 10.0)), "{:?}", r.corner("d1"));
        assert!(near(r.corner("d2"), (30.0, 60.0)), "{:?}", r.corner("d2"));
    }

    #[test]
    fn pixels_are_stretched_with_the_shapes() {
        let mut d = doc();
        // On the art pixel grid (4), so twice the size is exactly twice the pixels.
        d["drawings"]["d1"]["shapes"][0] = rect("r1", 8.0, 8.0);
        d["width"] = json!(400);
        let mut r = Run::new(d, "transform", &["a", "p"]);
        // The box is 8,8 to 108,28.
        r.drag((108.0, 28.0), (208.0, 48.0));
        let p = &r.store.doc()["drawings"]["p1"];
        assert_eq!((&p["width"], &p["height"]), (&json!(4), &json!(4)), "{p}");
        assert!(near(r.corner("d1"), (8.0, 8.0)));
        assert_eq!((&p["x"], &p["y"]), (&json!(48), &json!(8)));
    }

    #[test]
    fn tiles_move_with_the_others_by_whole_tiles_and_stay_put_for_a_stretch() {
        let mut d = doc();
        d["tileset"] = json!({"tileWidth": 16, "tileHeight": 16, "tiles": []});
        d["drawings"]["t1"] = json!({"id": "t1", "kind": "tilemap", "columns": 12, "rows": 12, "cells": (0..144).map(|i| if i == 0 { 1 } else { 0 }).collect::<Vec<i32>>()});
        let mut l = layer("t", "tilemap", "t1");
        l["pixelSize"] = json!(1);
        d["layers"].as_array_mut().unwrap().push(l);
        let mut r = Run::new(d, "select", &["a", "t"]);
        r.drag((20.0, 20.0), (40.0, 20.0));
        // 20 across is nearer one tile (16) than two.
        assert_eq!(r.corner("d1"), (26.0, 10.0));
        let cells = r.store.doc()["drawings"]["t1"]["cells"].clone();
        assert_eq!((cells[0].clone(), cells[1].clone()), (json!(0), json!(1)));
        r.store.set_ui(UiPatch { tool: Some("transform".into()), ..Default::default() });
        r.draw.hints.clear();
        // The box is 16,0 to 46,30 now: its bottom right corner.
        let f = r.draw.many_picked(&r.store).unwrap().frame().unwrap();
        let se = super::super::transform::maths::corners(&f)[2];
        r.drag(se, (se.0 + 30.0, se.1 + 30.0));
        assert_eq!(r.store.doc()["drawings"]["t1"]["cells"][1], json!(1), "tiles don't stretch");
        assert_eq!(r.draw.hints, ["Stayed where they were: \"t\" (tiles only move)."]);
    }

    #[test]
    fn locked_and_hidden_layers_stay_and_it_says_so() {
        let mut d = doc();
        d["layers"][1]["locked"] = json!(true);
        d["layers"][2]["visible"] = json!(false);
        let mut r = Run::new(d, "transform", &["a", "b", "p"]);
        r.drag((20.0, 20.0), (25.0, 20.0));
        assert_eq!((r.corner("d1"), r.corner("d2")), ((15.0, 10.0), (60.0, 60.0)));
        assert_eq!(r.draw.hints, ["Stayed where they were: \"b\" (locked), \"p\" (hidden)."]);
    }

    #[test]
    fn a_drawing_two_of_the_layers_show_moves_once() {
        let mut d = doc();
        d["layers"][1]["cels"][0]["drawingId"] = json!("d1");
        let mut r = Run::new(d, "transform", &["a", "b"]);
        r.choices.set_choice("draw.sharedDrawing", Some("all"));
        r.drag((20.0, 20.0), (25.0, 20.0));
        let ids: Vec<String> = (0..2).map(|i| r.store.doc()["layers"][i]["cels"][0]["drawingId"].as_str().unwrap().to_string()).collect();
        assert!(ids.iter().all(|i| r.corner(i) == (15.0, 10.0)), "{ids:?}");
    }

    #[test]
    fn the_arrow_keys_move_them_all_and_join_into_one_step() {
        for tool in ["transform", "select"] {
            let mut r = Run::new(doc(), tool, &["a", "b"]);
            for _ in 0..3 {
                r.now.set(r.now.get() + 50.0);
                r.with(|d, cx| d.run_cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 }, cx));
            }
            assert_eq!((r.corner("d1"), r.corner("d2")), ((13.0, 10.0), (63.0, 60.0)), "{tool}");
            assert_eq!(r.steps(), 1, "{tool}");
        }
    }

    /// The pen's point on the page, as the canvas hands it to the tool (through `canvas::tool_lens`).
    fn on_page(r: &Run, x: f64, y: f64) -> (f64, f64) {
        let lens = crate::app::canvas::tool_lens(&r.store, false, r.draw.works_on_page(&r.store));
        crate::app::canvas::art_of_page(lens.as_ref(), (x, y))
    }

    #[test]
    fn a_drawing_moved_with_its_key_is_picked_and_drawn_on_where_you_see_it() {
        let mut d = doc();
        d["layers"][0]["cels"][0]["offset"] = json!({"x": 50, "y": 0});
        let mut r = Run::new(d, "select", &["a"]);
        let p = on_page(&r, 70.0, 15.0);
        r.drag(p, p);
        assert_eq!(r.store.ui().selection, ["r1"], "picked where it shows");
        r.store.set_ui(UiPatch { selection: Some(Vec::new()), ..Default::default() });
        let p = on_page(&r, 20.0, 15.0);
        r.drag(p, p);
        assert!(r.store.ui().selection.is_empty(), "nothing where it was drawn");
        // Dragging it 10 across moves the art 10 across, from where it shows.
        let (a, b) = (on_page(&r, 70.0, 15.0), on_page(&r, 80.0, 15.0));
        r.drag(a, b);
        assert_eq!(r.corner("d1"), (20.0, 10.0));
    }

    #[test]
    fn several_layers_work_on_the_page_whatever_the_active_one_is_moved_by() {
        let mut d = doc();
        d["layers"][0]["cels"][0]["offset"] = json!({"x": 50, "y": 0});
        let mut r = Run::new(d, "transform", &["a", "b"]);
        assert_eq!(on_page(&r, 70.0, 45.0), (70.0, 45.0));
        let (a, b) = (on_page(&r, 70.0, 45.0), on_page(&r, 75.0, 45.0));
        r.drag(a, b);
        assert_eq!((r.corner("d1"), r.corner("d2")), ((15.0, 10.0), (65.0, 60.0)));
    }

    #[test]
    fn one_layer_picked_is_the_tools_as_it_was() {
        let mut r = Run::new(doc(), "transform", &["a"]);
        assert!(r.draw.many_picked(&r.store).is_none());
        r.drag((20.0, 20.0), (25.0, 20.0));
        assert_eq!(r.corner("d2"), (60.0, 60.0));
    }

    #[test]
    fn moving_a_held_drawing_without_redrawing_carries_its_emitters_on() {
        let mut d = doc();
        d["layers"][0]["cels"][0]["length"] = json!(24);
        d["length"] = json!(24);
        d["drawings"]["d1"]["shapes"].as_array_mut().unwrap().push(json!({"id": "e1", "type": "particles", "x": 20, "y": 20}));
        let mut r = Run::new(d, "brush", &["a"]);
        r.store.set_ui(UiPatch { frame: Some(9.0), ..Default::default() });
        Ops::new(&mut r.store, Behave::default()).nudge_picked(1.0, 0.0);
        let cels = r.store.doc()["layers"][0]["cels"].clone();
        assert_eq!(cels[1]["runFrom"], json!(9), "{cels}");
    }

    #[test]
    fn moving_drawings_without_redrawing_goes_for_every_picked_layer() {
        let mut r = Run::new(doc(), "brush", &["a", "b"]);
        let mut ops = Ops::new(&mut r.store, Behave::default());
        ops.nudge_picked(1.0, 0.0);
        ops.nudge_picked(1.0, 0.0);
        let at = |r: &Run, i: usize| cel_offset_at(&r.store.doc()["layers"][i], 0.0).map(|o| (o.x, o.y));
        assert_eq!((at(&r, 0), at(&r, 1), at(&r, 2)), (Some((2.0, 0.0)), Some((2.0, 0.0)), None));
        assert_eq!(r.steps(), 1);
        Ops::new(&mut r.store, Behave::default()).reset_picked_offsets();
        assert_eq!((at(&r, 0), at(&r, 1)), (None, None));
    }
}
