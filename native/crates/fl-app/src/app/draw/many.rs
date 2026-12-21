//! Moving several layers together on the canvas: with two or more layers picked in the list and nothing selected on them, a drag moves all of
//! their art as one, and so do the arrow keys.
//!
//! - The Transform tool shows one box round the lot, and a drag anywhere in it moves them.
//! - Select moves them when the press lands on the art of any of them. A press on an empty spot, or a click that goes nowhere, does what it
//!   always did, so a box can still be dragged and one shape can still be picked.
//!
//! While the pointer is down the document is only lent the move, as offsets on the keys of this frame (cheap, whatever is on the layers) in an
//! undo group that is thrown away. Letting go moves the real shapes and pixels, layer by layer, in one undo step: the same edit the tools make,
//! so a held or shared drawing does what was answered for those.

use super::dab::{block_of, pixel_grid};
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
use fl_geom::matrix::translate;
use fl_pen::stream::ToolPointer;
use fl_pixel::px::doc_to_pixel;
use serde_json::{json, Value};
use std::cell::{OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// A drag shorter than this (screen pixels) is still a click.
const DRAG_PX: f64 = 3.0;
/// The name of the undo step.
const LABEL: &str = "Move layers";
/// Said when Transform is pressed outside the box.
const OUTSIDE: &str = "Drag inside the box to move the picked layers together. To work on one layer, click it in the layer list.";

/// One picked layer that moves.
struct Item {
    id: String,
    pixel: bool,
    /// Document pixels to an art pixel (1 on a vector layer).
    step: f64,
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

type Key = (u64, u64, u64, Option<String>, Vec<String>);

struct Drag {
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
    by: (f64, f64),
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
pub fn whole_steps(dx: f64, dy: f64, step: Option<f64>, straight: bool) -> (f64, f64) {
    let (dx, dy) = match straight {
        true if dx.abs() > dy.abs() => (dx, 0.0),
        true => (0.0, dy),
        false => (dx, dy),
    };
    match step {
        Some(k) => ((dx / k + 0.5).floor() * k, (dy / k + 0.5).floor() * k),
        None => (dx, dy),
    }
}

/// Are the arrow keys for the picked layers: several picked, nothing selected on them, and a tool in hand that moves things?
pub fn takes_arrows(store: &Store) -> bool {
    let ui = store.ui();
    matches!(ui.tool.as_str(), "transform" | "select" | "pixel-select") && ui.selection.is_empty() && fl_doc::layer_picks::several(store.doc(), ui)
}

impl Picked {
    fn step(&self) -> Option<f64> {
        self.items.iter().filter(|i| i.pixel).map(|i| i.step).reduce(f64::max)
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
        let key: Key = (store.doc_version, store.loads, ui.frame.to_bits(), ui.active_layer_id.clone(), ui.layer_picks.clone());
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
        let ids = fl_doc::layer_picks::picked(doc, store.ui());
        let mut out = Picked { items: Vec::new(), left: Vec::new() };
        for l in list(doc, "layers").iter().filter(|l| ids.iter().any(|i| s(l, "id") == Some(i))) {
            let name = s(l, "name").unwrap_or("");
            let hidden = !jv::has(l, "visible") || (jv::has(l, "folder") && folder_chain(doc.get("folders"), s(l, "folder")).iter().any(|fo| !jv::has(fo, "visible")));
            if !can_offset(l) {
                let what = match s(l, "kind") {
                    Some("camera") => "a camera",
                    Some("tilemap") => "tiles",
                    _ => "bones",
                };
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
            let pixel = s(l, "kind") == Some("pixel");
            let step = if pixel { f_or(l, "pixelSize", 1.0).max(1.0) } else { 1.0 };
            let b = if pixel {
                let (w, h) = (f_or(&d, "width", 0.0), f_or(&d, "height", 0.0));
                (w > 0.0 && h > 0.0).then(|| ShapeBox { x: f_or(&d, "x", 0.0) * step, y: f_or(&d, "y", 0.0) * step, w: w * step, h: h * step })
            } else {
                shapes_bounds(doc, &self.kinds, list(&d, "shapes"))
            };
            let Some(b) = b else { continue };
            let offset = cel_offset_at(l, frame);
            let (ox, oy) = offset.map_or((0.0, 0.0), |o| (o.x, o.y));
            out.items.push(Item { id: s(l, "id").unwrap_or("").to_string(), pixel, step, b: ShapeBox { x: b.x + ox, y: b.y + oy, ..b }, offset, hits: OnceCell::new() });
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
            if i.pixel {
                let c = doc_to_pixel(x, y, i.step);
                return block_seen(&block_of(Some(&d), &store.blobs, false).0, c.x, c.y);
            }
            let shapes = list(&d, "shapes");
            i.hits.get_or_init(|| HitIndex::new(doc, &self.kinds, shapes)).top_at(shapes, doc, &self.kinds, x, y, tol).is_some()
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
            Tool::Transform => e.x >= b.x - tol && e.y >= b.y - tol && e.x <= b.x + b.w + tol && e.y <= b.y + b.h + tol,
            // With a key held Select is adding to a pick or drawing a lasso.
            _ => !e.shift && !e.alt && !e.modifier && self.many_hit(store, &p, e.x, e.y, tol),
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
        let pulls = picked.step().is_none().then(|| self.many_pulls(cx.store, &picked));
        self.many.drag = Some(Drag { tool: t, press: *e, picked, frame: cx.store.ui().frame, bounds, pulls, mark: None, by: (0.0, 0.0) });
        self.live_changed = true;
        true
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
        if g.by != (0.0, 0.0) {
            self.many_ask(g.picked, g.by, None, cx);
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
        let k = p.step().unwrap_or(1.0);
        self.many_ask(p, (dx * k, dy * k), Some("move-layers"), cx);
        true
    }

    fn many_ask(&mut self, picked: Rc<Picked>, by: (f64, f64), coalesce: Option<&'static str>, cx: &mut Cx) {
        let at = (cx.store.doc_version, cx.store.loads, cx.store.ui().frame.to_bits());
        self.many.waiting = Some(Waiting { picked, by, coalesce, at, got: Answers::new(), asking: None });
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
                return self.many_land(&w.picked, w.by, w.coalesce, &w.got, cx);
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
        let q = w.picked.items.iter().find_map(|i| {
            store.set_ui(UiPatch { active_layer_id: Some(Some(i.id.clone())), ..Default::default() });
            let prep = prepare(store, &EditOpts { pixel: i.pixel, ..Default::default() }).ok()?;
            next_question(store, &prep, &w.got)
        });
        store.set_ui(UiPatch { active_layer_id: Some(was.active_layer_id), layer_picks: Some(was.layer_picks), selection: Some(was.selection), ..Default::default() });
        q
    }

    /// Moves the art of every layer by `by` document pixels, as one undo step.
    fn many_land(&mut self, p: &Picked, by: (f64, f64), coalesce: Option<&str>, got: &Answers, cx: &mut Cx) {
        let before = cx.store.ui().clone();
        let mark = coalesce.is_none().then(|| cx.store.start_group());
        let m = translate(by.0, by.1);
        // Two of the layers may show one drawing: it moves once.
        let moved: Rc<RefCell<HashSet<String>>> = Rc::default();
        let mut why: Option<EditResult> = None;
        for i in &p.items {
            let next: Vec<(&str, Option<Value>)> = {
                let doc = cx.store.doc();
                let Some(l) = fl_doc::doc::find_layer(doc, Some(&i.id)) else { continue };
                let Some(d) = shown_drawing(doc, l, before.frame) else { continue };
                if i.pixel {
                    let (w, h) = pixel_grid(doc, l);
                    let (ox, oy) = ((by.0 / i.step).round() as i64, (by.1 / i.step).round() as i64);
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
                } else {
                    let shapes = list(&d, "shapes").iter().map(|sh| carry_repeat(&transform_picked(doc, &self.kinds, sh, &m, &PartMap::new()), &m)).collect();
                    vec![("shapes", Some(Value::Array(shapes)))]
                }
            };
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(i.id.clone())), ..Default::default() });
            let once = moved.clone();
            let mut ecx = EditCx { choices: cx.choices, tracing: &mut self.tracing, answers: Some(got) };
            let r = edit_active_drawing(cx.store, &mut ecx, LABEL, EditOpts { coalesce, pixel: i.pixel, ..Default::default() }, move |d, t| {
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
        cx.store.set_ui(UiPatch { active_layer_id: Some(before.active_layer_id), layer_picks: Some(before.layer_picks), selection: Some(Vec::new()), ..Default::default() });
        if let Some(mark) = mark {
            cx.store.end_group(&mark, LABEL);
        }
        self.live_changed = true;
        if let Some(w) = why.and_then(EditResult::hint) {
            self.hints.push(w.into());
        } else if !p.left.is_empty() {
            self.hints.push(format!("Stayed where they were: {}.", p.left.join(", ")));
        }
    }

    /// The arrow over the layers, when a press would pick them up.
    pub(super) fn many_hover(&self, t: Tool, e: &ToolPointer, cx: &Cx) -> Option<Cursor> {
        self.many_grabs(t, e, cx.store, cx.zoom).map(|_| Cursor::Move)
    }

    /// How many layers the Transform tool's box is round (0 when it is not round layers).
    pub fn many_count(&self, store: &Store) -> usize {
        self.many_picked(store).map_or(0, |p| p.items.len())
    }

    /// One box round the lot and a thin one round each layer: always with Transform, and while they are dragged with Select.
    pub fn many_paint(&self, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, store: &Store, ink: Color32, tool: &str) {
        let (picked, by) = match &self.many.drag {
            Some(g) if g.mark.is_some() => (g.picked.clone(), g.by),
            _ if tool == "transform" => match self.many_picked(store) {
                Some(p) => (p, (0.0, 0.0)),
                None => return,
            },
            _ => return,
        };
        let quad = |b: &ShapeBox| {
            let (x, y) = (b.x + by.0, b.y + by.1);
            vec![to_win((x, y)), to_win((x + b.w, y)), to_win((x + b.w, y + b.h)), to_win((x, y + b.h))]
        };
        if picked.items.len() > 1 {
            for i in &picked.items {
                painter.add(Shape::closed_line(quad(&i.b), Stroke::new(1.0, ink.gamma_multiply(0.5))));
            }
        }
        if let Some(b) = picked.bounds() {
            painter.add(Shape::closed_line(quad(&b), Stroke::new(3.0, Color32::from_white_alpha(204))));
            painter.add(Shape::closed_line(quad(&b), Stroke::new(1.25, ink)));
        }
    }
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

    #[test]
    fn one_layer_picked_is_the_tools_as_it_was() {
        let mut r = Run::new(doc(), "transform", &["a"]);
        assert!(r.draw.many_picked(&r.store).is_none());
        r.drag((20.0, 20.0), (25.0, 20.0));
        assert_eq!(r.corner("d2"), (60.0, 60.0));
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
