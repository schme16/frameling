//! The Transform box on screen (`overlay` in `src/transform/tool.ts`): the box in white then ink so it reads on any art, a thin box round each shape
//! when several are picked, the four corners and four sides, the turn knob on its stem, and the pivot as a ring with a dot so it doesn't look like a
//! handle.

use super::maths::{corners, local_points, pivot_point, place, rotate_knob, Pt};
use crate::app::draw::Draw;
use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use fl_doc::store::Store;

fn poly(painter: &egui::Painter, pts: &[Pos2], stroke: Stroke) {
    painter.add(Shape::closed_line(pts.to_vec(), stroke));
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}

impl Draw {
    /// The box, its handles and the pivot, over the page. Nothing when nothing is selected.
    pub fn xf_paint(&self, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, store: &Store, ink: Color32) {
        // Shapes picked on several layers have one box round the lot (see many.rs).
        if super::super::many::spans(store).is_some() {
            return;
        }
        let Some(f) = self.xf_shown_frame(store) else { return };
        // Several shapes each get a thin box of their own, so you can see what is in.
        let picked: Vec<serde_json::Value> = match self.xf_picked() {
            Some(p) => p.to_vec(),
            None if self.xf.session().is_none() && !self.xf_selection_is_pixel(store) => self.xf_picked_now(store),
            None => Vec::new(),
        };
        if picked.len() > 1 {
            for sh in &picked {
                let c: Vec<Pos2> = fl_doc::shape_geom::shape_quad(store.doc(), &self.kinds, sh).iter().map(|p| to_win(fl_geom::matrix::apply(&f.m, p.0, p.1))).collect();
                poly(painter, &c, Stroke::new(1.0, with_alpha(ink, 0.5)));
            }
        }
        paint_box(painter, to_win, &f, zoom, ink, store.ui().tool == "transform" || self.xf.session().is_some());
    }

    /// The box where the shapes are on screen: while they are dragged with Select, it goes with them.
    pub(in crate::app::draw) fn xf_shown_frame(&self, store: &Store) -> Option<super::maths::Frame> {
        let f = self.xf_current_frame(store)?;
        if let Some(t) = self.xf_tried_frame(store) {
            return Some(t);
        }
        Some(match self.select_dragged() {
            Some(m) if self.xf.session().is_none() => super::maths::Frame { m, ..f },
            _ => f,
        })
    }

    /// The box round the picked text in the font being tried in the font list.
    fn xf_tried_frame(&self, store: &Store) -> Option<super::maths::Frame> {
        let look = self.text.trying.as_ref().filter(|_| self.xf.session().is_none())?;
        let (_, shapes) = crate::app::draw::text_ops::tried(store, look)?;
        let sel = &store.ui().selection;
        let picked: Vec<serde_json::Value> = shapes.into_iter().filter(|v| sel.iter().any(|i| Some(i.as_str()) == fl_doc::jv::s(v, "id"))).collect();
        let (b, base) = fl_doc::shape_geom::turned_selection_box(store.doc(), &self.kinds, &picked).or_else(|| Some((fl_doc::shape_geom::shapes_bounds(store.doc(), &self.kinds, &picked)?, fl_geom::matrix::IDENTITY)))?;
        Some(super::maths::frame_turned(fl_doc::edit_ops::Rect { x: b.x, y: b.y, w: b.w, h: b.h }, base))
    }

    fn xf_selection_is_pixel(&self, store: &Store) -> bool {
        self.xf_selection_box(store).is_some_and(|b| b.pixel)
    }

    /// The shapes picked right now (when no session holds them).
    fn xf_picked_now(&self, store: &Store) -> Vec<serde_json::Value> {
        crate::app::draw::select::vector_drawing(store).map(|d| crate::app::draw::select::selected_on(&d, &store.ui().selection)).unwrap_or_default()
    }
}

/// The Transform box: its outline in white then ink so it reads on any art, the eight handles, the turn knob on its stem, and (with
/// `pivot`) the turning point.
pub fn paint_box(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, f: &super::maths::Frame, zoom: f64, ink: Color32, pivot: bool) {
    let f = *f;
    let q: Vec<Pos2> = corners(&f).iter().map(|p| to_win(*p)).collect();
    poly(painter, &q, Stroke::new(3.0, Color32::from_white_alpha(204)));
    poly(painter, &q, Stroke::new(1.25, ink));
    // Handles: four corners, four sides, the turn knob on its stem, and the pivot.
    let (stem, knob) = rotate_knob(&f, zoom);
    let (stem, knob) = (to_win(stem), to_win(knob));
    painter.line_segment([stem, knob], Stroke::new(1.25, ink));
    let l = local_points(&f.r0);
    let mids: [Pt; 4] = [l.n, l.e, l.s, l.w];
    let square = |p: Pos2, size: f32| {
        let r = egui::Rect::from_center_size(p, egui::vec2(size, size));
        painter.rect_filled(r, 0.0, Color32::WHITE);
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, ink), egui::StrokeKind::Middle);
    };
    for p in &q {
        square(*p, 8.0);
    }
    for m in mids {
        square(to_win(place(&f, m)), 6.0);
    }
    painter.circle_filled(knob, 5.0, Color32::WHITE);
    painter.circle_stroke(knob, 5.0, Stroke::new(1.25, ink));
    // The pivot: a ring with a dot, so it does not look like a handle. The selection tool shows it once a change is open, so the middle
    // of a shape stays a shape to drag.
    if pivot {
        let pv = to_win(pivot_point(&f));
        painter.circle_filled(pv, 5.0, Color32::from_white_alpha(230));
        painter.circle_stroke(pv, 5.0, Stroke::new(1.5, ink));
        painter.circle_filled(pv, 1.6, ink);
    }
}
