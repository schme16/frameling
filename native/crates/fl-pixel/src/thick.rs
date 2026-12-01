//! Thick pixel outlines: the same clean shapes with the pixel brush stamped along the edge (`src/pixel/thick.ts`). Pure.

use crate::px::{brush_offsets, BrushShape};
use crate::raster::{plot_ellipse, plot_line, plot_polygon, plot_rect, plot_rect_inside, px, Plot, Pt, Px};
use fl_pen::js_round;
use std::collections::HashSet;

pub const MIN_OUTLINE: i64 = 1;
pub const MAX_OUTLINE: i64 = 16;
pub const DEFAULT_OUTLINE: i64 = 2;
/// How pointed a corner may get before it is rounded.
pub const MITER_LIMIT: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thickness {
    pub size: i64,
    pub shape: BrushShape,
}

/// Keeps a saved or typed thickness to a whole number between the limits.
pub fn clamp_outline(v: Option<f64>) -> i64 {
    let n = match v {
        Some(v) if v.is_finite() => js_round(v) as i64,
        _ => DEFAULT_OUTLINE,
    };
    n.clamp(MIN_OUTLINE, MAX_OUTLINE)
}

/// The thickness to draw with, or none for the classic outline.
pub fn outline_thickness(on: bool, size: f64, shape: BrushShape) -> Option<Thickness> {
    let n = 1.0f64.max(js_round(size)) as i64;
    (on && n > 1).then_some(Thickness { size: n, shape })
}

/// How far the brush reaches before and after its centre pixel.
pub fn brush_reach(size: i64) -> (i64, i64) {
    let n = size.max(1);
    let before = (n - 1) / 2;
    (before, n - 1 - before)
}

/// Collects the cells of an edge, then stamps the brush on each once.
struct Stamper {
    offsets: Vec<Px>,
    seen: HashSet<(i64, i64)>,
    cells: Vec<Px>,
}

impl Stamper {
    fn new(t: Thickness) -> Stamper {
        Stamper { offsets: brush_offsets(t.size as f64, t.shape), seen: HashSet::new(), cells: Vec::new() }
    }

    fn edge(&mut self, x: i64, y: i64) {
        if self.seen.insert((x, y)) {
            self.cells.push(px(x, y));
        }
    }

    fn flush(&self, plot: Plot) {
        for c in &self.cells {
            for o in &self.offsets {
                plot(c.x + o.x, c.y + o.y);
            }
        }
    }
}

pub fn plot_thick_line(x0: i64, y0: i64, x1: i64, y1: i64, t: Option<Thickness>, plot: Plot) {
    let Some(t) = t else { return plot_line(x0, y0, x1, y1, plot) };
    let mut s = Stamper::new(t);
    plot_line(x0, y0, x1, y1, &mut |x, y| s.edge(x, y));
    s.flush(plot);
}

/// The box the brush centres travel round, so its outer edge sits on the dragged box. None when too small for the brush.
pub fn inset_box(x0: i64, y0: i64, x1: i64, y1: i64, size: i64) -> Option<(i64, i64, i64, i64)> {
    let (before, after) = brush_reach(size);
    let (ax, bx) = (x0.min(x1) + before, x0.max(x1) - after);
    let (ay, by) = (y0.min(y1) + before, y0.max(y1) - after);
    (ax <= bx && ay <= by).then_some((ax, ay, bx, by))
}

pub fn plot_thick_rect(x0: i64, y0: i64, x1: i64, y1: i64, t: Option<Thickness>, edge: Plot, mut fill: Option<Plot>) {
    let Some(t) = t else {
        if let Some(f) = fill.as_mut() {
            plot_rect_inside(x0, y0, x1, y1, f);
        }
        return plot_rect(x0, y0, x1, y1, false, edge);
    };
    let Some(b) = inset_box(x0, y0, x1, y1, t.size) else { return plot_rect(x0, y0, x1, y1, true, edge) };
    if let Some(f) = fill.as_mut() {
        plot_rect_inside(x0, y0, x1, y1, f);
    }
    let mut s = Stamper::new(t);
    plot_rect(b.0, b.1, b.2, b.3, false, &mut |x, y| s.edge(x, y));
    s.flush(edge);
}

pub fn plot_thick_ellipse(x0: i64, y0: i64, x1: i64, y1: i64, t: Option<Thickness>, edge: Plot, fill: Option<Plot>) {
    let Some(t) = t else { return plot_ellipse(x0, y0, x1, y1, edge, fill) };
    let Some(b) = inset_box(x0, y0, x1, y1, t.size) else {
        // Too small for the brush: solid in the edge colour (edge and fill both take the edge colour, in the order they come).
        let cells = std::cell::RefCell::new(Vec::new());
        plot_ellipse(x0, y0, x1, y1, &mut |x, y| cells.borrow_mut().push((x, y)), Some(&mut |x, y| cells.borrow_mut().push((x, y))));
        for (x, y) in cells.into_inner() {
            edge(x, y);
        }
        return;
    };
    let mut s = Stamper::new(t);
    plot_ellipse(b.0, b.1, b.2, b.3, &mut |x, y| s.edge(x, y), fill);
    s.flush(edge);
}

/// A polygon or path in pixel units: a steady-width stroke with pointed corners, the fill painted underneath.
pub fn plot_thick_polygon(pts: &[Pt], closed: bool, t: Option<Thickness>, edge: Plot, mut fill: Option<Plot>) {
    let Some(t) = t else { return plot_polygon(pts, closed, Some(edge), fill) };
    if let (Some(f), true) = (fill.as_mut(), closed) {
        plot_polygon(pts, closed, None, Some(f));
    }
    plot_corner_stroke(pts, closed, t.size as f64, edge, MITER_LIMIT);
}

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 != 0.0 { 0f64.max(1f64.min(((px - ax) * dx + (py - ay) * dy) / len2)) } else { 0.0 };
    fl_dab::hypot(px - (ax + t * dx), py - (ay + t * dy))
}

fn inside_convex(x: f64, y: f64, poly: &[Pt]) -> bool {
    let (mut pos, mut neg) = (false, false);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let c = (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
        if c > 1e-9 {
            pos = true;
        } else if c < -1e-9 {
            neg = true;
        }
        if pos && neg {
            return false;
        }
    }
    true
}

/// A polygon's edge as a stroke of one steady width, cut into pixels: every pixel whose middle is within half the width of the edge.
pub fn plot_corner_stroke(pts: &[Pt], closed: bool, size: f64, plot: Plot, limit: f64) {
    let n = 1.0f64.max(js_round(size));
    let mut q: Vec<Pt> = Vec::new();
    for p in pts {
        let c = Pt { x: p.x + 0.0001, y: p.y + 0.00013 };
        if q.last().is_none_or(|l| l.x != c.x || l.y != c.y) {
            q.push(c);
        }
    }
    if closed && q.len() > 1 && q[0].x == q[q.len() - 1].x && q[0].y == q[q.len() - 1].y {
        q.pop();
    }
    let r = n / 2.0;
    let mut seen: HashSet<i64> = HashSet::new();
    let mut cells: Vec<Px> = Vec::new();
    let mut take = |x: i64, y: i64| {
        let k = (x + 100000) * 200003 + (y + 100000);
        if seen.insert(k) {
            cells.push(px(x, y));
        }
    };
    let mut cover = |x0: f64, y0: f64, x1: f64, y1: f64, inside: &dyn Fn(f64, f64) -> bool| {
        for y in (y0 - 0.5).floor() as i64..=(y1 + 0.5).ceil() as i64 {
            for x in (x0 - 0.5).floor() as i64..=(x1 + 0.5).ceil() as i64 {
                if inside(x as f64 + 0.5, y as f64 + 0.5) {
                    take(x, y);
                }
            }
        }
    };
    if q.len() == 1 {
        let c = q[0];
        cover(c.x - r, c.y - r, c.x + r, c.y + r, &|cx, cy| fl_dab::hypot(cx - c.x, cy - c.y) < r);
    }
    let segs = if closed && q.len() > 2 { q.len() } else { q.len().saturating_sub(1) };
    for i in 0..segs {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        cover(a.x.min(b.x) - r, a.y.min(b.y) - r, a.x.max(b.x) + r, a.y.max(b.y) + r, &|cx, cy| dist_to_segment(cx, cy, a.x, a.y, b.x, b.y) < r);
    }
    // Pointed corners: the wedge a miter join adds beyond the round one.
    let corners = if closed { q.len() as i64 } else { q.len() as i64 - 2 };
    let mut k = 0;
    while k < corners && q.len() > 2 {
        let i = if closed { k as usize } else { k as usize + 1 };
        k += 1;
        let a = q[(i + q.len() - 1) % q.len()];
        let v = q[i];
        let b = q[(i + 1) % q.len()];
        let (mut d1, mut d2) = (Pt { x: v.x - a.x, y: v.y - a.y }, Pt { x: b.x - v.x, y: b.y - v.y });
        let (l1, l2) = (fl_dab::hypot(d1.x, d1.y), fl_dab::hypot(d2.x, d2.y));
        if l1 == 0.0 || l2 == 0.0 {
            continue;
        }
        d1.x /= l1;
        d1.y /= l1;
        d2.x /= l2;
        d2.y /= l2;
        let cross = d1.x * d2.y - d1.y * d2.x;
        let dot = d1.x * d2.x + d1.y * d2.y;
        if cross.abs() < 1e-9 {
            continue;
        }
        let side = if cross > 0.0 { -1.0 } else { 1.0 };
        let n1 = Pt { x: -d1.y * side, y: d1.x * side };
        let n2 = Pt { x: -d2.y * side, y: d2.x * side };
        let bis = Pt { x: n1.x + n2.x, y: n1.y + n2.y };
        let bl = fl_dab::hypot(bis.x, bis.y);
        if bl < 1e-9 {
            continue;
        }
        let cos_half = bl / 2.0;
        let ratio = 1.0 / cos_half;
        if ratio > limit || dot > 0.9999 {
            continue;
        }
        let tip = Pt { x: v.x + (bis.x / bl) * (r / cos_half), y: v.y + (bis.y / bl) * (r / cos_half) };
        let wedge = [v, Pt { x: v.x + n1.x * r, y: v.y + n1.y * r }, tip, Pt { x: v.x + n2.x * r, y: v.y + n2.y * r }];
        let xs = wedge.map(|p| p.x);
        let ys = wedge.map(|p| p.y);
        let min = |a: &[f64; 4]| a.iter().cloned().fold(f64::INFINITY, f64::min);
        let max = |a: &[f64; 4]| a.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        cover(min(&xs), min(&ys), max(&xs), max(&ys), &|cx, cy| inside_convex(cx, cy, &wedge));
    }
    for c in cells {
        plot(c.x, c.y);
    }
}
