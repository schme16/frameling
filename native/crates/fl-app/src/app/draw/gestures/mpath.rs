//! The "Path to follow" tool (`src/symbols/canvas.ts`): draw the line the in-betweens travel along. The line is made simpler as it
//! lands. The change to the in-betweens is `Ops::set_motion_path`, which the host runs (it has the timeline's hub) with what the tool left
//! in `Draw::paths_drawn`.

use super::ui::ToWin;
use crate::app::draw::{Cx, Draw};
use eframe::egui::{self, Color32, Stroke};
use fl_doc::tl::symbol_ops::simplify;
use fl_pen::stream::ToolPointer;
use serde_json::{json, Value};

#[derive(Default)]
pub struct MotionPath {
    drawing: Option<Vec<(f64, f64)>>,
}

impl MotionPath {
    pub fn pressed(&self) -> bool {
        self.drawing.is_some()
    }
}

impl Draw {
    pub(super) fn mpath_down(&mut self, e: &ToolPointer) {
        self.gest.mpath.drawing = Some(vec![(e.x, e.y)]);
    }

    pub(super) fn mpath_move(&mut self, e: &ToolPointer) {
        if let Some(d) = self.gest.mpath.drawing.as_mut() {
            d.push((e.x, e.y));
            self.live_changed = true;
        }
    }

    pub(super) fn mpath_up(&mut self, cx: &mut Cx) {
        let Some(pts) = self.gest.mpath.drawing.take() else { return };
        self.live_changed = true;
        if pts.len() < 2 {
            return;
        }
        let vals: Vec<Value> = pts.iter().map(|p| json!({"x": fl_doc::jv::num(p.0), "y": fl_doc::jv::num(p.1)})).collect();
        self.paths_drawn.push(simplify(&vals, 1.5 / cx.zoom));
    }

    pub(super) fn mpath_cancel(&mut self) {
        self.gest.mpath.drawing = None;
        self.live_changed = true;
    }

    pub(super) fn mpath_paint(&self, painter: &egui::Painter, to: ToWin, ink: Color32) {
        let Some(d) = self.gest.mpath.drawing.as_ref().filter(|d| d.len() >= 2) else { return };
        let pts: Vec<egui::Pos2> = d.iter().map(|p| to(*p)).collect();
        painter.extend(egui::Shape::dashed_line(&pts, Stroke::new(2.0, ink), 6.0, 4.0));
    }
}

/// The motion trail: where the first symbol of the key under the playhead sits on each frame of its in-betweens, and the route itself drawn
/// evenly in time without easing, so a motion path shows as a smooth curve (`trailPoints`).
pub struct Trail {
    pub pts: Vec<(f64, f64)>,
    pub line: Vec<(f64, f64)>,
    pub current: f64,
}

pub fn trail_points(store: &fl_doc::store::Store) -> Option<Trail> {
    use fl_doc::doc::{cel_at, find_layer};
    use fl_doc::jv::{f, list, s, s_or_empty};
    use fl_doc::pose::instance_at;
    use fl_doc::symbols::{is_instance, next_key, pair_instances, tween_instance};
    let (doc, ui) = (store.doc(), store.ui());
    let layer = find_layer(doc, ui.active_layer_id.as_deref())?;
    let ci = cel_at(layer, ui.frame)?;
    let cel = &list(layer, "cels")[ci];
    let tween = cel.get("tween").filter(|t| fl_doc::jv::truthy(Some(t)))?;
    let nk = next_key(layer, ci)?;
    let d = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector"))?;
    let d = &*d;
    let first = list(d, "shapes").iter().find(|x| is_instance(x))?;
    let xy = |v: &Value| (f(&v["transform"], "x"), f(&v["transform"], "y"));
    let mut pts = Vec::new();
    let (start, length) = (f(cel, "start"), f(cel, "length"));
    let mut fr = start;
    while fr <= start + length {
        let at = if fr < start + length { instance_at(doc, layer, fr, s_or_empty(first, "id")) } else { None };
        if let Some(a) = at {
            pts.push(xy(&a));
        } else if let Some(n) = cel_at(layer, fr) {
            // The end key: its own first instance.
            let nd = fl_format::packed::drawing(doc, s_or_empty(&list(layer, "cels")[n], "drawingId")).filter(|d| s(d, "kind") == Some("vector"));
            if let Some(sh) = nd.as_deref().and_then(|d| list(d, "shapes").iter().find(|x| is_instance(x))) {
                pts.push(xy(sh));
            }
        }
        fr += 1.0;
    }
    let nd = fl_format::packed::drawing(doc, s_or_empty(&list(layer, "cels")[nk], "drawingId")).filter(|d| s(d, "kind") == Some("vector"));
    let to_shapes: Vec<&Value> = nd.as_deref().map(|d| list(d, "shapes").iter().filter(|x| is_instance(x)).collect()).unwrap_or_default();
    let to = pair_instances(&[first], &to_shapes).first().copied().flatten().and_then(|i| to_shapes.get(i).copied());
    let line: Vec<(f64, f64)> = (0..=64).map(|k| xy(&tween_instance(first, to, tween, k as f64 / 64.0))).collect();
    Some(Trail { pts, line, current: ui.frame - start })
}

impl Draw {
    pub(super) fn trail_paint(&self, painter: &egui::Painter, to: ToWin, store: &fl_doc::store::Store, ink: Color32) {
        if store.ui().playing {
            return;
        }
        let Some(t) = trail_points(store).filter(|t| t.pts.len() >= 2) else { return };
        let route: Vec<egui::Pos2> = t.line.iter().map(|p| to(*p)).collect();
        painter.extend(egui::Shape::dashed_line(&route, Stroke::new(1.5, ink.gamma_multiply(0.55)), 4.0, 4.0));
        let last = t.pts.len() - 1;
        for (i, p) in t.pts.iter().enumerate() {
            let end = i == 0 || i == last;
            let now = i as f64 == t.current;
            let (r, fill) = if end { (4.5, ink) } else if now { (4.0, Color32::from_rgb(0xff, 0xc9, 0x4a)) } else { (2.5, Color32::WHITE) };
            painter.circle(to(*p), r, fill, Stroke::new(1.2, ink));
        }
    }
}
