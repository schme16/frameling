//! Edit points (`src/tools/points.ts`): change the points and curve handles of a shape. Click a shape to see its points. Drag a point to
//! move it, drag a handle to bend the curve (Alt bends one side only), click the line between two points to add one, Alt+click a point to
//! switch it between a sharp corner and a smooth curve, and Delete to take the chosen point away. Works on pen paths, shapes, clean pencil
//! lines and paint (fills).

use super::ui::{self, ToWin, GRAB_PX};
use crate::app::draw::hit::HitIndex;
use crate::app::draw::pending::Then;
use crate::app::draw::{active_drawing, Cx, Draw};
use eframe::egui::{self, Color32};
use fl_doc::jv::{list, s};
use fl_doc::store::{Store, UiPatch};
use fl_format::types::SubPath;
use fl_geom::bezier::V;
use fl_geom::pen::{delete_point, from_anchors, handles_in_line, insert_point, move_anchor, move_handle, nearest_on_path, to_anchors, toggle_smooth, Anchor, Handle};
use fl_pen::stream::ToolPointer;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Point,
    In,
    Out,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Picked {
    sub: usize,
    i: usize,
}

pub(super) struct Drag {
    part: Part,
    sub: usize,
    i: usize,
    key: String,
    mirror: bool,
}

#[derive(Default)]
pub struct Points {
    pub(super) target: Option<String>,
    pub(super) picked: Option<Picked>,
    drag: Option<Drag>,
    count: u64,
}

impl Points {
    pub fn pressed(&self) -> bool {
        self.drag.is_some()
    }

    /// What the options panel shows for the chosen point: is it smooth, and can it be deleted.
    pub fn picked_point(&self, store: &Store) -> Option<(bool, bool)> {
        let t = self.target_shape(store)?;
        let p = self.picked?;
        let sp = sub_of(&t, p.sub)?;
        let a = *to_anchors(&sp).get(p.i)?;
        Some((a.hin.is_some() || a.hout.is_some(), fl_geom::bezier::sp_points(&sp).len() > min_points(&sp)))
    }

    fn target_shape(&self, store: &Store) -> Option<Value> {
        let ui = store.ui();
        let d = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"))?;
        let d = &*d;
        let shapes = list(d, "shapes");
        if let Some(by_id) = self.target.as_deref().and_then(|id| shapes.iter().find(|x| s(x, "id") == Some(id))).filter(|x| editable(x)) {
            return Some(by_id.clone());
        }
        shapes.iter().find(|x| ui.selection.iter().any(|i| s(x, "id") == Some(i.as_str())) && editable(x)).cloned()
    }
}

fn editable(v: &Value) -> bool {
    matches!(s(v, "type"), Some("path" | "fill"))
}

fn sub_of(t: &Value, sub: usize) -> Option<SubPath> {
    serde_json::from_value(t.get("paths")?.get(sub)?.clone()).ok()
}

fn subs_of(t: &Value) -> Vec<SubPath> {
    list(t, "paths").iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect()
}

/// The least points a subpath can keep: two for a line, three for a closed shape.
fn min_points(sp: &SubPath) -> usize {
    if sp.closed {
        3
    } else {
        2
    }
}

enum Hit {
    Part(Part, usize, usize),
    Segment { sub: usize, seg: usize, t: f64 },
}

fn hit_target(pts: &Points, subs: &[SubPath], p: (f64, f64), zoom: f64) -> Option<Hit> {
    let tol = GRAB_PX / zoom;
    let d = |q: V| (q.x - p.0).hypot(q.y - p.1);
    // Handles of the chosen point first (they sit on top), then points, then the lines between.
    if let Some(pk) = pts.picked {
        if let Some(sp) = subs.get(pk.sub) {
            if let Some(a) = to_anchors(sp).get(pk.i) {
                if a.hout.is_some_and(|h| d(h) <= tol) {
                    return Some(Hit::Part(Part::Out, pk.sub, pk.i));
                }
                if a.hin.is_some_and(|h| d(h) <= tol) {
                    return Some(Hit::Part(Part::In, pk.sub, pk.i));
                }
            }
        }
    }
    let mut best: Option<Hit> = None;
    let mut bd = tol;
    for (sub, sp) in subs.iter().enumerate() {
        for (i, a) in to_anchors(sp).iter().enumerate() {
            let dd = d(V { x: a.x, y: a.y });
            if dd <= bd {
                bd = dd;
                best = Some(Hit::Part(Part::Point, sub, i));
            }
        }
    }
    if best.is_some() {
        return best;
    }
    let mut bd = tol;
    for (sub, sp) in subs.iter().enumerate() {
        if let Some(n) = nearest_on_path(&to_anchors(sp), sp.closed, V { x: p.0, y: p.1 }) {
            if n.dist <= tol && (best.is_none() || n.dist < bd) {
                bd = n.dist;
                best = Some(Hit::Segment { sub, seg: n.seg, t: n.t });
            }
        }
    }
    best
}

impl Draw {
    /// Writes new anchors for one subpath of the target, one undo step per gesture (`key`).
    fn points_write(&mut self, cx: &mut Cx, id: &str, sub: usize, anchors: &[Anchor], closed: bool, label: &str, key: Option<&str>) {
        let sp = crate::app::draw::stroke::norm(serde_json::to_value(from_anchors(anchors, closed)).expect("a subpath is JSON"));
        let id = id.to_string();
        self.change_with(cx, label, key, Then::Nothing, move |shapes| {
            if let Some(sh) = shapes.iter_mut().find(|x| s(x, "id") == Some(id.as_str()) && editable(x)) {
                if let Some(slot) = sh.get_mut("paths").and_then(|p| p.get_mut(sub)) {
                    *slot = sp;
                    // Edited by hand: no longer the shape that was turned.
                    fl_doc::shape_geom::set_axes(sh, None);
                }
            }
        });
    }

    pub(super) fn points_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if !self.gest_can_edit(cx.store, "Edit points") {
            return;
        }
        self.gest.points.count += 1;
        let key = format!("points-{}", self.gest.points.count);
        let target = self.gest.points.target_shape(cx.store);
        let hit = target.as_ref().and_then(|t| hit_target(&self.gest.points, &subs_of(t), (e.x, e.y), cx.zoom));
        if let (Some(t), Some(hit)) = (&target, hit) {
            let id = s(t, "id").unwrap_or("").to_string();
            self.gest.points.target = Some(id.clone());
            match hit {
                Hit::Segment { sub, seg, t: at } => {
                    // A click on the line adds a point there, ready to drag.
                    if let Some(sp) = sub_of(t, sub) {
                        let next = insert_point(&to_anchors(&sp), seg, at);
                        self.points_write(cx, &id, sub, &next, sp.closed, "Add point", Some(&key));
                        self.gest.points.picked = Some(Picked { sub, i: seg + 1 });
                        self.gest.points.drag = Some(Drag { part: Part::Point, sub, i: seg + 1, key, mirror: true });
                    }
                }
                Hit::Part(Part::Point, sub, i) if e.alt => {
                    self.gest.points.picked = Some(Picked { sub, i });
                    self.points_toggle_smooth(cx);
                }
                Hit::Part(part, sub, i) => {
                    if part == Part::Point {
                        self.gest.points.picked = Some(Picked { sub, i });
                    }
                    let anchors = sub_of(t, sub).map(|sp| to_anchors(&sp)).unwrap_or_default();
                    let mirror = !e.alt && anchors.get(i).is_some_and(handles_in_line);
                    self.gest.points.drag = Some(Drag { part, sub, i, key, mirror });
                }
            }
            self.live_changed = true;
            return;
        }
        // Not on the shape being edited: pick up whichever shape is under the pointer.
        let (doc, ui) = (cx.store.doc(), cx.store.ui());
        let shapes: Vec<Value> = active_drawing(doc, ui.active_layer_id.as_deref(), ui.frame).as_deref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").to_vec()).unwrap_or_default();
        let under = HitIndex::new(doc, &self.kinds, &shapes).top_at(&shapes, doc, &self.kinds, e.x, e.y, 4.0 / cx.zoom).map(|i| shapes[i].clone());
        match under {
            Some(u) if editable(&u) => {
                let id = s(&u, "id").unwrap_or("").to_string();
                self.gest.points.target = Some(id.clone());
                self.gest.points.picked = None;
                cx.store.set_ui(UiPatch { selection: Some(vec![id]), ..Default::default() });
            }
            other => {
                if let Some(u) = other {
                    if s(&u, "type") == Some("stroke") {
                        // A brush line has hundreds of points, so it is turned into a shape with a few before it can be bent by them.
                        cx.store.set_ui(UiPatch { selection: Some(vec![s(&u, "id").unwrap_or("").to_string()]), ..Default::default() });
                        self.says.push("Brush lines are made of many tiny points. Turn this one into an editable line to bend it by a few smooth ones.".into());
                        self.offers.push(("Turn into an editable line".into(), "arrange.strokeToLine".into()));
                    } else {
                        self.hints.push("That one has no points to edit. Edit points works on shapes, pen and clean pencil lines, and paint.".into());
                    }
                }
                self.gest.points.target = None;
                self.gest.points.picked = None;
            }
        }
        self.live_changed = true;
    }

    pub(super) fn points_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = self.gest.points.drag.as_ref() else { return };
        let (part, sub, i, key, mirror) = (d.part, d.sub, d.i, d.key.clone(), d.mirror);
        let Some(t) = self.gest.points.target_shape(cx.store) else { return };
        let Some(sp) = sub_of(&t, sub) else { return };
        let anchors = to_anchors(&sp);
        if i >= anchors.len() {
            return;
        }
        let to = V { x: e.x, y: e.y };
        let (next, label) = match part {
            Part::Point => (move_anchor(&anchors, i, to), "Move point"),
            Part::In => (move_handle(&anchors, i, Handle::In, to, mirror && !e.alt), "Bend curve"),
            Part::Out => (move_handle(&anchors, i, Handle::Out, to, mirror && !e.alt), "Bend curve"),
        };
        let id = s(&t, "id").unwrap_or("").to_string();
        self.points_write(cx, &id, sub, &next, sp.closed, label, Some(&key));
        self.live_changed = true;
    }

    pub(super) fn points_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.points.drag.is_some() {
            self.points_move(e, cx);
        }
        self.gest.points.drag = None;
        self.live_changed = true;
    }

    pub(super) fn points_cancel(&mut self) {
        self.gest.points.drag = None;
        self.live_changed = true;
    }

    /// Switches the chosen point between a corner and a smooth curve (Alt+click, and the options).
    pub fn points_toggle_smooth(&mut self, cx: &mut Cx) {
        let Some(t) = self.gest.points.target_shape(cx.store) else { return };
        let Some(p) = self.gest.points.picked else { return };
        let Some(sp) = sub_of(&t, p.sub) else { return };
        let next = toggle_smooth(&to_anchors(&sp), p.i, sp.closed);
        let id = s(&t, "id").unwrap_or("").to_string();
        self.points_write(cx, &id, p.sub, &next, sp.closed, "Change point", None);
        self.live_changed = true;
    }

    /// Takes the chosen point away (Delete); a line keeps two points and a closed shape three.
    pub fn points_delete(&mut self, cx: &mut Cx) -> bool {
        let Some(t) = self.gest.points.target_shape(cx.store) else { return false };
        let Some(p) = self.gest.points.picked else { return false };
        let Some(sp) = sub_of(&t, p.sub) else { return false };
        if fl_geom::bezier::sp_points(&sp).len() <= min_points(&sp) {
            self.hints.push(if sp.closed { "A closed shape needs at least three points." } else { "A line needs at least two points." }.into());
            return true;
        }
        let next = delete_point(&to_anchors(&sp), p.i);
        let id = s(&t, "id").unwrap_or("").to_string();
        self.points_write(cx, &id, p.sub, &next, sp.closed, "Delete point", None);
        self.gest.points.picked = Some(Picked { sub: p.sub, i: p.i.saturating_sub(1) });
        self.live_changed = true;
        true
    }

    /// Delete or Backspace with a point chosen takes it away. False when there is none (the keys mean the selection's, then).
    pub fn points_key_delete(&mut self, cx: &mut Cx) -> bool {
        if super::Kind::of(cx.store.ui().tool.as_str()) != Some(super::Kind::Points) || self.gest.points.target_shape(cx.store).is_none() || self.gest.points.picked.is_none() {
            return false;
        }
        self.points_delete(cx)
    }

    /// Escape lets go of the chosen point, then of the shape.
    pub fn points_key_escape(&mut self, cx: &mut Cx) -> bool {
        if super::Kind::of(cx.store.ui().tool.as_str()) != Some(super::Kind::Points) || self.gest.points.target_shape(cx.store).is_none() {
            return false;
        }
        if self.gest.points.picked.take().is_none() {
            self.gest.points.target = None;
            cx.store.set_ui(UiPatch { selection: Some(Vec::new()), ..Default::default() });
        }
        self.live_changed = true;
        true
    }

    /// The tool was put down.
    pub(super) fn points_left(&mut self) {
        self.gest.points = Points::default();
    }

    pub(super) fn points_paint(&self, painter: &egui::Painter, to: ToWin, store: &Store, ink: Color32) {
        let Some(t) = self.gest.points.target_shape(store) else { return };
        let subs = subs_of(&t);
        for sp in &subs {
            ui::guide(painter, to, &fl_geom::hit::flatten_sub_path(sp), sp.closed, ink);
        }
        let picked = self.gest.points.picked;
        for (sub, sp) in subs.iter().enumerate() {
            let anchors = to_anchors(sp);
            let n = anchors.len();
            for (i, a) in anchors.iter().enumerate() {
                let on = picked.is_some_and(|p| p.sub == sub && p.i == i);
                // Handles show on the chosen point and on the sides of its neighbours that face it.
                let near = picked.is_some_and(|p| p.sub == sub && (p.i.abs_diff(i) == 1 || (sp.closed && p.i.abs_diff(i) == n - 1)));
                let shown = if on {
                    *a
                } else if near {
                    let p = picked.expect("near implies picked");
                    Anchor { x: a.x, y: a.y, hout: if (p.i + n - i) % n == 1 { a.hout } else { None }, hin: if (i + n - p.i) % n == 1 { a.hin } else { None } }
                } else {
                    fl_geom::pen::anchor(a.x, a.y)
                };
                ui::anchor(painter, to, &shown, ink, on, true, false, false);
            }
        }
    }
}
