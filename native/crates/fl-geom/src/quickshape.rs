//! Hold still at the end of a stroke and it becomes the nearest clean shape: a line, a circle or ellipse, a rectangle,
//! or a triangle or other plain polygon. Pure geometry. A port of `src/geometry/quickshape.ts`.
//!
//! The point of the rules is the other direction: a stroke that is NOT meant to be a shape must be left alone. So
//! every shape has to fit tightly, a stroke that fits none of them comes back `None`, and short strokes, arcs, wiggles
//! and loops that don't close are never touched.

use crate::bezier::{V, path_point, rdp, sub_path, vec2};
use crate::js::{hypot, max, max_of, min, min_of, round};
use fl_format::types::{PathPoint, SubPath};

/// A point of a stroke.
pub type QPt = V;

/// A clean shape a stroke was tidied into.
#[derive(Debug, Clone, PartialEq)]
pub enum QuickShape {
    /// A straight line.
    Line { a: QPt, b: QPt },
    /// A circle or ellipse, turned by `rot` radians.
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64, rot: f64 },
    /// A rectangle, turned by `rot` radians.
    Rect { cx: f64, cy: f64, w: f64, h: f64, rot: f64 },
    /// A triangle or other plain polygon.
    Polygon { pts: Vec<QPt> },
}

/// How strict each fit is. Fractions are of the shape's own size, so a big circle and a small one are judged the same.
pub mod fit {
    /// A stroke shorter than this on screen (pixels) is never tidied: a dot, a tick, a hair.
    pub const MIN_LENGTH_SCREEN: f64 = 48.0;
    /// At least this many points, so one jump of the pen can't count as a shape.
    pub const MIN_POINTS: usize = 6;
    /// A closed stroke ends within this fraction of its length of where it began.
    pub const CLOSED_GAP: f64 = 0.2;
    /// A line: chord over length at least this.
    pub const LINE_STRAIGHT: f64 = 0.93;
    /// A line: rms stray from the chord.
    pub const LINE_RMS: f64 = 0.016;
    /// A line: furthest stray from the chord.
    pub const LINE_MAX: f64 = 0.045;
    /// An ellipse: rms distance from the fitted outline, as a fraction of the radius.
    pub const ELLIPSE_RMS: f64 = 0.07;
    /// An ellipse: furthest distance.
    pub const ELLIPSE_MAX: f64 = 0.18;
    /// A rectangle: rms distance from the nearest side as a fraction of its size.
    pub const RECT_RMS: f64 = 0.05;
    /// A rectangle: furthest distance.
    pub const RECT_MAX: f64 = 0.14;
    /// A rectangle: how close the pen came to each corner.
    pub const RECT_CORNER: f64 = 0.28;
    /// A polygon: no more than this many corners.
    pub const POLYGON_CORNERS: usize = 6;
    /// A polygon: no side shorter than this fraction of the size.
    pub const POLYGON_MIN_SIDE: f64 = 0.14;
    /// A polygon: every point this near a side.
    pub const POLYGON_MAX: f64 = 0.045;
    /// Close enough to be exactly round or square.
    pub const EVEN_WITHIN: f64 = 0.09;
    /// Close enough to be level or upright, in degrees.
    pub const LEVEL_WITHIN_DEG: f64 = 4.0;
}

fn dist(a: QPt, b: QPt) -> f64 {
    hypot(b.x - a.x, b.y - a.y)
}

/// Points a little apart (repeats dropped).
fn dedupe(pts: &[QPt]) -> Vec<QPt> {
    let mut out: Vec<QPt> = Vec::new();
    for p in pts {
        let keep = match out.last() {
            None => true,
            Some(l) => (l.x - p.x).abs() > 1e-6 || (l.y - p.y).abs() > 1e-6,
        };
        if keep {
            out.push(*p);
        }
    }
    out
}

/// How long the path is.
pub fn path_length(pts: &[QPt]) -> f64 {
    let mut l = 0.0;
    for i in 1..pts.len() {
        l += dist(pts[i - 1], pts[i]);
    }
    l
}

/// `n` points evenly spaced along the path, first and last included.
pub fn resample(pts: &[QPt], n: usize) -> Vec<QPt> {
    let total = path_length(pts);
    if pts.len() < 2 || total <= 0.0 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    let mut seg = 1usize;
    let mut acc = 0.0;
    for k in 1..n.saturating_sub(1) {
        let target = (total * k as f64) / (n - 1) as f64;
        while seg < pts.len() - 1 && acc + dist(pts[seg - 1], pts[seg]) < target {
            acc += dist(pts[seg - 1], pts[seg]);
            seg += 1;
        }
        let a = pts[seg - 1];
        let b = pts[seg];
        let f = (target - acc) / max(1e-9, dist(a, b));
        out.push(V { x: a.x + (b.x - a.x) * min(1.0, f), y: a.y + (b.y - a.y) * min(1.0, f) });
    }
    out.push(pts[pts.len() - 1]);
    out
}

fn rms(xs: &[f64]) -> f64 {
    let mut s = 0.0;
    for b in xs {
        s += b * b;
    }
    (s / max(1.0, xs.len() as f64)).sqrt()
}

// ---------------------------------------------------------------- line

fn fit_line(pts: &[QPt], length: f64) -> Option<QuickShape> {
    let first = pts[0];
    let last = pts[pts.len() - 1];
    let chord = dist(first, last);
    if chord < 1e-6 || chord / length < fit::LINE_STRAIGHT {
        return None;
    }
    // Distance of every point from the line through the two ends: a pen that bowed out in the middle shows up here.
    let dx = (last.x - first.x) / chord;
    let dy = (last.y - first.y) / chord;
    let d: Vec<f64> = pts.iter().map(|p| ((p.x - first.x) * dy - (p.y - first.y) * dx).abs()).collect();
    if rms(&d) / chord > fit::LINE_RMS || max_of(&d) / chord > fit::LINE_MAX {
        return None;
    }
    // Level or upright when close to it.
    let a = first;
    let mut b = last;
    let deg = ((last.y - first.y).atan2(last.x - first.x) * 180.0) / std::f64::consts::PI;
    let near = |target: f64| (((deg - target + 540.0) % 360.0) - 180.0).abs() <= fit::LEVEL_WITHIN_DEG;
    if near(0.0) || near(180.0) {
        b = V { x: b.x, y: a.y };
    } else if near(90.0) || near(-90.0) {
        b = V { x: a.x, y: b.y };
    }
    Some(QuickShape::Line { a, b })
}

// ---------------------------------------------------------------- closed shapes

/// `p` turned by `ang` about `c`.
pub fn rot(p: QPt, c: QPt, ang: f64) -> QPt {
    let s = ang.sin();
    let co = ang.cos();
    let x = p.x - c.x;
    let y = p.y - c.y;
    V { x: c.x + x * co - y * s, y: c.y + x * s + y * co }
}

#[derive(Debug, Clone, Copy)]
struct BoxFit {
    ang: f64,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
}

/// The tightest box around the points when turned by `ang`.
fn box_at(pts: &[QPt], ang: f64) -> BoxFit {
    let o = V { x: 0.0, y: 0.0 };
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &p in pts {
        let r = rot(p, o, -ang);
        x0 = min(x0, r.x);
        x1 = max(x1, r.x);
        y0 = min(y0, r.y);
        y1 = max(y1, r.y);
    }
    let mid = rot(V { x: (x0 + x1) / 2.0, y: (y0 + y1) / 2.0 }, o, ang);
    BoxFit { ang, cx: mid.x, cy: mid.y, w: x1 - x0, h: y1 - y0 }
}

struct Fit {
    err: f64,
    max: f64,
    shape: QuickShape,
}

fn fit_ellipse(pts: &[QPt]) -> Option<Fit> {
    let mut best: Option<Fit> = None;
    let mut deg = 0.0;
    while deg < 180.0 {
        let b = box_at(pts, (deg * std::f64::consts::PI) / 180.0);
        deg += 5.0;
        let rx = b.w / 2.0;
        let ry = b.h / 2.0;
        if rx < 1.0 || ry < 1.0 {
            continue;
        }
        let c = V { x: b.cx, y: b.cy };
        let dev: Vec<f64> = pts
            .iter()
            .map(|&p| {
                let r = rot(p, c, -b.ang);
                (hypot((r.x - c.x) / rx, (r.y - c.y) / ry) - 1.0).abs()
            })
            .collect();
        let err = rms(&dev);
        if best.as_ref().is_none_or(|bb| err < bb.err) {
            best = Some(Fit { err, max: max_of(&dev), shape: QuickShape::Ellipse { cx: b.cx, cy: b.cy, rx, ry, rot: b.ang } });
        }
    }
    let mut best = best?;
    if best.err > fit::ELLIPSE_RMS || best.max > fit::ELLIPSE_MAX {
        return None;
    }
    let QuickShape::Ellipse { cx, cy, rx, ry, rot: er } = best.shape else { unreachable!() };
    // Round enough to be a circle.
    if (rx - ry).abs() / max(rx, ry) < fit::EVEN_WITHIN {
        let r = (rx + ry) / 2.0;
        best.shape = QuickShape::Ellipse { cx, cy, rx: r, ry: r, rot: 0.0 };
    } else {
        let d = ((er * 180.0) / std::f64::consts::PI) % 180.0;
        if min(d, 180.0 - d) < fit::LEVEL_WITHIN_DEG {
            best.shape = QuickShape::Ellipse { cx, cy, rx, ry, rot: 0.0 };
        }
    }
    Some(best)
}

fn fit_rect(pts: &[QPt]) -> Option<Fit> {
    let mut best: Option<(f64, f64, BoxFit)> = None;
    // Rectangles repeat every quarter turn.
    let mut deg = -45.0;
    while deg < 45.0 {
        let b = box_at(pts, (deg * std::f64::consts::PI) / 180.0);
        deg += 3.0;
        if b.w < 1.0 || b.h < 1.0 {
            continue;
        }
        let size = (b.w * b.h).sqrt();
        let c = V { x: b.cx, y: b.cy };
        let dev: Vec<f64> = pts
            .iter()
            .map(|&p| {
                let r = rot(p, c, -b.ang);
                let x = (r.x - c.x).abs();
                let y = (r.y - c.y).abs();
                min(b.w / 2.0 - x, b.h / 2.0 - y) / size
            })
            .collect();
        let err = rms(&dev);
        if best.as_ref().is_none_or(|bb| err < bb.0) {
            let abs: Vec<f64> = dev.iter().map(|d| d.abs()).collect();
            best = Some((err, max_of(&abs), b));
        }
    }
    let (err, mx, b) = best?;
    if err > fit::RECT_RMS || mx > fit::RECT_MAX {
        return None;
    }
    // The pen has to have gone round all four corners, or it is a "U" or a bracket, not a rectangle.
    let size = (b.w * b.h).sqrt();
    let c = V { x: b.cx, y: b.cy };
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = rot(V { x: c.x + (sx * b.w) / 2.0, y: c.y + (sy * b.h) / 2.0 }, c, b.ang);
        let ds: Vec<f64> = pts.iter().map(|&p| dist(p, corner)).collect();
        if min_of(&ds) > fit::RECT_CORNER * size {
            return None;
        }
    }
    let (mut w, mut h) = (b.w, b.h);
    let mut ang = b.ang;
    if (w - h).abs() / max(w, h) < fit::EVEN_WITHIN {
        w = (w + h) / 2.0;
        h = w;
    }
    if ((ang * 180.0) / std::f64::consts::PI).abs() < fit::LEVEL_WITHIN_DEG + 1.0 {
        ang = 0.0;
    }
    Some(Fit { err, max: mx, shape: QuickShape::Rect { cx: b.cx, cy: b.cy, w, h, rot: ang } })
}

fn fit_polygon(pts: &[QPt], diag: f64) -> Option<QuickShape> {
    let mut lp: Vec<V> = pts.to_vec();
    lp.push(pts[0]);
    let eps = fit::POLYGON_MAX * diag * 0.9;
    let mut simple = rdp(&lp, eps);
    simple.pop();
    // The pen began part way along a side, so the loop's first point may not be a corner: drop any point on a straight run.
    let mut i = 0;
    while i < simple.len() && simple.len() > 3 {
        let n = simple.len();
        let a = simple[(i + n - 1) % n];
        let b = simple[i];
        let c = simple[(i + 1) % n];
        let hl = hypot(c.x - a.x, c.y - a.y);
        let l = if hl == 0.0 || hl.is_nan() { 1.0 } else { hl };
        if ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / l < eps {
            simple.remove(i);
        } else {
            i += 1;
        }
    }
    let k = simple.len();
    if !(3..=fit::POLYGON_CORNERS).contains(&k) {
        return None;
    }
    for i in 0..k {
        if dist(simple[i], simple[(i + 1) % k]) < fit::POLYGON_MIN_SIDE * diag {
            return None;
        }
    }
    // Every point of the stroke has to lie close to a side.
    for &p in pts {
        let mut near = f64::INFINITY;
        for i in 0..k {
            let a = simple[i];
            let b = simple[(i + 1) % k];
            let l2 = (b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y);
            let t = max(0.0, min(1.0, ((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / max(1e-9, l2)));
            near = min(near, hypot(p.x - (a.x + t * (b.x - a.x)), p.y - (a.y + t * (b.y - a.y))));
        }
        if near > fit::POLYGON_MAX * diag {
            return None;
        }
    }
    Some(QuickShape::Polygon { pts: simple })
}

// ---------------------------------------------------------------- the whole thing

/// The clean shape a stroke is trying to be, or `None` when it isn't clearly one. `zoom` turns document pixels into
/// screen pixels, so "too short" means short as the hand sees it.
pub fn recognise_shape(points: &[QPt], zoom: f64) -> Option<QuickShape> {
    let pts = dedupe(points);
    if pts.len() < fit::MIN_POINTS {
        return None;
    }
    let length = path_length(&pts);
    if length * zoom < fit::MIN_LENGTH_SCREEN {
        return None;
    }
    let even = resample(&pts, 80);
    let gap = dist(pts[0], pts[pts.len() - 1]);
    if gap / length > fit::CLOSED_GAP {
        // Open: a line, or nothing. Arcs, hooks and wiggles stay as drawn.
        return fit_line(&even, length);
    }
    let bx = box_at(&even, 0.0);
    let diag = hypot(bx.w, bx.h);
    if diag < 1e-6 {
        return None;
    }
    let e = fit_ellipse(&even);
    let r = fit_rect(&even);
    match (e, r) {
        (Some(e), Some(r)) => Some(if e.err <= r.err { e.shape } else { r.shape }),
        (Some(e), None) => Some(e.shape),
        (None, Some(r)) => Some(r.shape),
        (None, None) => fit_polygon(&even, diag),
    }
}

/// The shape's name in plain words.
pub fn quick_name(q: &QuickShape) -> String {
    match q {
        QuickShape::Line { .. } => "a straight line".into(),
        QuickShape::Ellipse { rx, ry, .. } => if rx == ry { "a circle" } else { "an ellipse" }.into(),
        QuickShape::Rect { w, h, .. } => if w == h { "a square" } else { "a rectangle" }.into(),
        QuickShape::Polygon { pts } => if pts.len() == 3 { "a triangle".into() } else { format!("a {}-sided shape", pts.len()) },
    }
}

const KAPPA: f64 = 0.5522847498307936;

/// The shape as a path, curves and all.
pub fn quick_path(q: &QuickShape) -> SubPath {
    match q {
        QuickShape::Line { a, b } => sub_path(vec![path_point(a.x, a.y), path_point(b.x, b.y)], false),
        QuickShape::Polygon { pts } => sub_path(pts.iter().map(|p| path_point(p.x, p.y)).collect(), true),
        QuickShape::Rect { cx, cy, w, h, rot: r } => {
            let c = V { x: *cx, y: *cy };
            let at = |x: f64, y: f64| rot(V { x, y }, c, *r);
            let hw = w / 2.0;
            let hh = h / 2.0;
            let pts = [at(c.x - hw, c.y - hh), at(c.x + hw, c.y - hh), at(c.x + hw, c.y + hh), at(c.x - hw, c.y + hh)];
            sub_path(pts.iter().map(|p| path_point(p.x, p.y)).collect(), true)
        }
        QuickShape::Ellipse { cx, cy, rx, ry, rot: r } => {
            let c = V { x: *cx, y: *cy };
            let at = |x: f64, y: f64| rot(V { x, y }, c, *r);
            let kx = KAPPA * rx;
            let ky = KAPPA * ry;
            let pt = |x: f64, y: f64, c1: (f64, f64), c2: (f64, f64)| -> PathPoint {
                let p = at(x, y);
                let a = at(c1.0, c1.1);
                let b = at(c2.0, c2.1);
                PathPoint { x: p.x, y: p.y, c1: Some(vec2(a.x, a.y)), c2: Some(vec2(b.x, b.y)), rest: Default::default() }
            };
            let (cx, cy) = (c.x, c.y);
            sub_path(
                vec![
                    pt(cx + rx, cy, (cx + kx, cy - ry), (cx + rx, cy - ky)),
                    pt(cx, cy + ry, (cx + rx, cy + ky), (cx + kx, cy + ry)),
                    pt(cx - rx, cy, (cx - kx, cy + ry), (cx - rx, cy + ky)),
                    pt(cx, cy - ry, (cx - rx, cy - ky), (cx - kx, cy - ry)),
                ],
                true,
            )
        }
    }
}

// ---------------------------------------------------------------- dragging to change it

/// The line with its far end following the pen (even: in 45 degree steps).
fn drag_line_end(a: QPt, to: QPt, even: bool) -> QuickShape {
    let mut b = to;
    if even {
        let dx = to.x - a.x;
        let dy = to.y - a.y;
        let step = std::f64::consts::PI / 4.0;
        let ang = round(dy.atan2(dx) / step) * step;
        let len = hypot(dx, dy);
        b = V { x: a.x + ang.cos() * len, y: a.y + ang.sin() * len };
    }
    QuickShape::Line { a, b }
}

/// The centre the shape grows and shrinks about.
pub fn quick_centre(q: &QuickShape) -> QPt {
    match q {
        QuickShape::Line { a, b } => V { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 },
        QuickShape::Polygon { pts } => {
            let n = pts.len() as f64;
            V { x: pts.iter().fold(0.0, |a, p| a + p.x) / n, y: pts.iter().fold(0.0, |a, p| a + p.y) / n }
        }
        QuickShape::Ellipse { cx, cy, .. } | QuickShape::Rect { cx, cy, .. } => V { x: *cx, y: *cy },
    }
}

/// The shape changed by dragging: a line's far end follows the pen; any other shape grows or shrinks about its centre by
/// how much further (or nearer) the pen is than where it was when the shape appeared. `even` makes it round, square or
/// a 45 degree line.
pub fn drag_quick(q: &QuickShape, from: QPt, to: QPt, even: bool) -> QuickShape {
    if let QuickShape::Line { a, .. } = q {
        return drag_line_end(*a, to, even);
    }
    let c = quick_centre(q);
    let d0 = max(1.0, dist(c, from));
    let k = max(0.1, dist(c, to) / d0);
    match q {
        QuickShape::Polygon { pts } => QuickShape::Polygon { pts: pts.iter().map(|p| V { x: c.x + (p.x - c.x) * k, y: c.y + (p.y - c.y) * k }).collect() },
        QuickShape::Ellipse { cx, cy, rx, ry, rot } => {
            let (rx, ry) = (rx * k, ry * k);
            if even { QuickShape::Ellipse { cx: *cx, cy: *cy, rx: max(rx, ry), ry: max(rx, ry), rot: 0.0 } } else { QuickShape::Ellipse { cx: *cx, cy: *cy, rx, ry, rot: *rot } }
        }
        QuickShape::Rect { cx, cy, w, h, rot } => {
            let (w, h) = (w * k, h * k);
            if even { QuickShape::Rect { cx: *cx, cy: *cy, w: max(w, h), h: max(w, h), rot: *rot } } else { QuickShape::Rect { cx: *cx, cy: *cy, w, h, rot: *rot } }
        }
        QuickShape::Line { .. } => unreachable!(),
    }
}
