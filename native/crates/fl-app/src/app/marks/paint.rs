//! One mark drawn with egui (`MarkShape.tsx`), in window pixels, with a thin halo behind it so it reads on any picture. Used over the canvas,
//! in the second window and in the capture view. Never part of the picture an export makes.

use eframe::egui::{epaint::EllipseShape, vec2, Align2, Color32, FontId, Painter, Pos2, Shape, Stroke};
use fl_doc::jv::{s, s_or_empty};
use fl_doc::marks::{arrow_head, colour_bytes, halo_for, head_length, pts_of, smooth_segments, text_size, Seg, DEFAULT_COLOR, DEFAULT_W, HEAD_SPREAD};
use serde_json::Value;

/// Art pixels to window pixels.
pub type To<'a> = &'a dyn Fn([f64; 2]) -> Pos2;

fn colour_of(m: &Value) -> Color32 {
    let c = colour_bytes(s(m, "color").unwrap_or(DEFAULT_COLOR)).or_else(|| colour_bytes(DEFAULT_COLOR)).unwrap_or([255, 59, 92, 255]);
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// A line of the given thickness with round ends, so a thick pen reads as a pen.
fn line(painter: &Painter, pts: Vec<Pos2>, width: f32, colour: Color32) {
    if pts.len() < 2 {
        return;
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    painter.add(Shape::line(pts, Stroke::new(width, colour)));
    if width >= 3.0 {
        painter.circle_filled(a, width / 2.0, colour);
        painter.circle_filled(b, width / 2.0, colour);
    }
}

/// A scribble's smooth line as points: the curves between midpoints, flattened.
fn smooth_points(pts: &[f64], to: To) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::new();
    let mut at = Pos2::ZERO;
    for seg in smooth_segments(pts) {
        match seg {
            Seg::Move(x, y) => {
                at = to([x, y]);
                out.push(at);
            }
            Seg::Line(x, y) => {
                at = to([x, y]);
                out.push(at);
            }
            Seg::Quad(cx, cy, x, y) => {
                let (c, e) = (to([cx, cy]), to([x, y]));
                for i in 1..=6 {
                    let t = i as f32 / 6.0;
                    let u = 1.0 - t;
                    out.push(Pos2::new(u * u * at.x + 2.0 * u * t * c.x + t * t * e.x, u * u * at.y + 2.0 * u * t * c.y + t * t * e.y));
                }
                at = e;
            }
        }
    }
    out
}

/// One mark. `zoom` is window pixels per art pixel (words and rings scale with the page; the line's thickness does not).
pub fn mark(painter: &Painter, m: &Value, to: To, zoom: f64, ghost: bool) {
    let color = colour_of(m);
    let w = m.get("w").and_then(Value::as_f64).unwrap_or(DEFAULT_W) as f32;
    let h = halo_for(s(m, "color").unwrap_or(DEFAULT_COLOR)).rgba();
    let halo = Color32::from_rgba_unmultiplied(h[0], h[1], h[2], h[3]);
    let fade = |c: Color32| if ghost { c.gamma_multiply(0.85) } else { c };
    let (color, halo) = (fade(color), fade(halo));
    let p = pts_of(m);
    match s_or_empty(m, "kind") {
        "circle" if p.len() >= 4 => {
            let c = to([(p[0] + p[2]) / 2.0, (p[1] + p[3]) / 2.0]);
            let r = vec2(((p[2] - p[0]).abs() * zoom / 2.0).max(0.5) as f32, ((p[3] - p[1]).abs() * zoom / 2.0).max(0.5) as f32);
            painter.add(Shape::Ellipse(EllipseShape::stroke(c, r, Stroke::new(w + 3.0, halo))));
            painter.add(Shape::Ellipse(EllipseShape::stroke(c, r, Stroke::new(w, color))));
        }
        "arrow" if p.len() >= 4 => {
            let (a, b) = (to([p[0], p[1]]), to([p[2], p[3]]));
            let mut parts = vec![vec![a, b]];
            if let Some(hd) = arrow_head(a.x as f64, a.y as f64, b.x as f64, b.y as f64, head_length(w as f64), HEAD_SPREAD) {
                parts.push(vec![Pos2::new(hd[0] as f32, hd[1] as f32), b, Pos2::new(hd[2] as f32, hd[3] as f32)]);
            }
            for (width, c) in [(w + 3.0, halo), (w, color)] {
                for pts in &parts {
                    line(painter, pts.clone(), width, c);
                }
            }
        }
        "scribble" if p.len() >= 2 => {
            let pts = smooth_points(&p, to);
            let pts = if pts.len() == 2 && pts[0] == pts[1] { vec![pts[0], pts[0] + vec2(0.01, 0.0)] } else { pts };
            line(painter, pts.clone(), w + 3.0, halo);
            line(painter, pts, w, color);
        }
        "text" if p.len() >= 2 => {
            let size = (text_size(m) * zoom) as f32;
            let at = to([p[0], p[1]]);
            let font = FontId::proportional(size.max(1.0));
            let ring = (size / 8.0).max(2.0) / 2.0;
            for (i, l) in s_or_empty(m, "text").split('\n').enumerate() {
                let y = at.y + i as f32 * size * 1.25;
                let l = if l.is_empty() { " " } else { l };
                // The halo: the words again, a little off in every direction, behind the words.
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    painter.text(Pos2::new(at.x + a.cos() * ring, y + a.sin() * ring), Align2::LEFT_TOP, l, font.clone(), halo);
                }
                painter.text(Pos2::new(at.x, y), Align2::LEFT_TOP, l, font.clone(), color);
            }
        }
        _ => {}
    }
}

/// Every mark in the list, in order (the last drawn on top).
pub fn all(painter: &Painter, marks: &[Value], to: To, zoom: f64, ghost: bool) {
    for m in marks {
        mark(painter, m, to, zoom, ghost);
    }
}

/// Where the words box goes and how it looks while you type: the top left of the words, and the type size in window pixels.
pub fn typing_place(m: &Value, to: To, zoom: f64) -> (Pos2, f32, Color32) {
    let p = pts_of(m);
    let at = to([p.first().copied().unwrap_or(0.0), p.get(1).copied().unwrap_or(0.0)]);
    (at, ((text_size(m) * zoom) as f32).max(11.0), colour_of(m))
}
