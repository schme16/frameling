//! How points and handles look over the page, shared by the Pen, Edit points and the other point tools so they read as one family
//! (`src/tools/point-handles.ts`): square points, round handle ends, sizes in screen pixels so they stay the same size at any zoom.

use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use fl_geom::pen::Anchor;

/// Point size and how close a click has to be to grab something, in screen pixels.
pub const POINT_PX: f32 = 7.0;
pub const GRAB_PX: f64 = 8.0;

pub type ToWin<'a> = &'a dyn Fn((f64, f64)) -> Pos2;

/// A point of the outline; `big` for the first one, `hot` for a ring round a point a click would close on or pick up.
pub fn point(painter: &egui::Painter, to: ToWin, p: (f64, f64), ink: Color32, on: bool, big: bool, hot: bool) {
    let s = if big { 1.4 } else { 1.0 } * POINT_PX;
    let c = to(p);
    let r = egui::Rect::from_center_size(c, egui::vec2(s, s));
    painter.rect(r, 0.0, if on { ink } else { Color32::WHITE }, Stroke::new(1.5, ink), egui::StrokeKind::Middle);
    if hot {
        painter.circle_stroke(c, s * 1.1, Stroke::new(1.5, ink.gamma_multiply(0.5)));
    }
}

pub fn handle(painter: &egui::Painter, to: ToWin, from: (f64, f64), at: (f64, f64), ink: Color32, on: bool) {
    let (a, b) = (to(from), to(at));
    painter.line_segment([a, b], Stroke::new(1.0, ink));
    painter.circle(b, 3.5, if on { ink } else { Color32::WHITE }, Stroke::new(1.0, ink));
}

/// A thin outline of a path, so the line being made shows even where it has no colour. `flat` is x, y, x, y, in page pixels.
pub fn guide(painter: &egui::Painter, to: ToWin, flat: &[f64], closed: bool, ink: Color32) {
    let pts: Vec<Pos2> = flat.chunks_exact(2).map(|c| to((c[0], c[1]))).collect();
    if pts.len() < 2 {
        return;
    }
    let st = Stroke::new(1.25, ink);
    painter.add(if closed { Shape::closed_line(pts, st) } else { Shape::line(pts, st) });
}

/// An anchor's handles and the point itself.
pub fn anchor(painter: &egui::Painter, to: ToWin, a: &Anchor, ink: Color32, on: bool, handles: bool, hot: bool, big: bool) {
    if handles {
        if let Some(h) = a.hin {
            handle(painter, to, (a.x, a.y), (h.x, h.y), ink, false);
        }
        if let Some(h) = a.hout {
            handle(painter, to, (a.x, a.y), (h.x, h.y), ink, false);
        }
    }
    point(painter, to, (a.x, a.y), ink, on, big, hot);
}

/// A dashed line between two page points (the next piece of a path, or a box's edge).
pub fn dashed(painter: &egui::Painter, to: ToWin, pts: &[(f64, f64)], ink: Color32) {
    let w: Vec<Pos2> = pts.iter().map(|p| to(*p)).collect();
    painter.extend(Shape::dashed_line(&w, Stroke::new(1.0, ink), 4.0, 3.0));
}
