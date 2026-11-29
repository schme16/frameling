//! The outline of a brush stroke: perfect-freehand's `getStroke` (version 1.2.3, line for line) and the parts of
//! `src/core/render.ts` that feed it (`computeOutline`, `strokeOutline`, `strokeOutlineWhole`): trim handling, simulated
//! pressure, caps and tapers. The canvas side of render.ts (Path2D and caching) is not here; callers keep their own cache.
//!
//! Numbers follow JavaScript's own (`Math.hypot`, `Math.min`, `Math.sin`) so the polygons come out vertex for vertex.

use crate::js::{hypot, max, min, truthy};
use crate::trim::{trim_active, trim_stroke_points};
use fl_format::types::{BrushSettings, Points, StrokePoint, StrokeShape};

/// One outline vertex.
pub type Pt = [f64; 2];

const FIXED_PI: f64 = std::f64::consts::PI + 0.0001;
const START_CAP_SEGMENTS: f64 = 13.0;
const END_CAP_SEGMENTS: f64 = 29.0;
const CORNER_CAP_SEGMENTS: f64 = 13.0;
const END_NOISE_THRESHOLD: f64 = 3.0;
const RATE_OF_PRESSURE_CHANGE: f64 = 0.275;
const MIN_RADIUS: f64 = 0.01;
const DEFAULT_FIRST_PRESSURE: f64 = 0.25;
const DEFAULT_PRESSURE: f64 = 0.5;

/// Cap and taper for one end of the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndOptions {
    /// Taper length in pixels (0 = none).
    pub taper: f64,
    /// Round (true) or flat ends when not tapered.
    pub cap: bool,
}

/// `getStroke`'s options as Frameling passes them (easings are always the defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeOptions {
    /// The diameter at full pressure.
    pub size: f64,
    /// How much pressure thins the line.
    pub thinning: f64,
    /// Softens the outline's edges.
    pub smoothing: f64,
    /// Evens out the hand's wobble.
    pub streamline: f64,
    /// Make widths up from the speed.
    pub simulate_pressure: bool,
    /// The start of the line.
    pub start: EndOptions,
    /// The end of the line.
    pub end: EndOptions,
    /// The line is finished (use the last real point).
    pub last: bool,
}

impl StrokeOptions {
    /// What `computeOutline` asks for from a brush.
    pub fn from_brush(b: &BrushSettings, simulate_pressure: bool) -> Self {
        StrokeOptions {
            size: b.size,
            thinning: b.thinning,
            smoothing: b.smoothing,
            streamline: b.streamline,
            simulate_pressure,
            start: EndOptions { taper: b.taper_start, cap: b.cap_start },
            end: EndOptions { taper: b.taper_end, cap: b.cap_end },
            last: true,
        }
    }
}

/// A processed point of the line (perfect-freehand's `StrokePoint`).
#[derive(Debug, Clone, PartialEq)]
pub struct SPoint {
    /// Where.
    pub point: Pt,
    /// Its pressure.
    pub pressure: f64,
    /// The unit vector from here back to the previous point.
    pub vector: Pt,
    /// The distance from the previous point.
    pub distance: f64,
    /// The length of the line up to here.
    pub running_length: f64,
}

// ---- vector helpers (perfect-freehand's vec.ts)

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: Pt, c: f64) -> Pt {
    [a[0] * c, a[1] * c]
}
fn per(a: Pt) -> Pt {
    [a[1], -a[0]]
}
fn neg(a: Pt) -> Pt {
    [-a[0], -a[1]]
}
fn dpr(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn uni(a: Pt) -> Pt {
    let l = hypot(a[0], a[1]);
    [a[0] / l, a[1] / l]
}
fn dist(a: Pt, b: Pt) -> f64 {
    hypot(a[1] - b[1], a[0] - b[0])
}
fn dist2(a: Pt, b: Pt) -> f64 {
    let (x, y) = (a[0] - b[0], a[1] - b[1]);
    x * x + y * y
}
fn lrp(a: Pt, b: Pt, t: f64) -> Pt {
    add(a, mul(sub(b, a), t))
}
fn prj(a: Pt, b: Pt, c: f64) -> Pt {
    add(a, mul(b, c))
}
fn rot_around(a: Pt, c: Pt, r: f64) -> Pt {
    let (s, co) = (sin(r), cos(r));
    let (px, py) = (a[0] - c[0], a[1] - c[1]);
    [(px * co - py * s) + c[0], (px * s + py * co) + c[1]]
}

/// `Math.sin` as V8 gives it (fdlibm), which is not always libm's last digit.
fn sin(x: f64) -> f64 {
    libm::sin(x)
}
/// `Math.cos` as V8 gives it.
fn cos(x: f64) -> f64 {
    libm::cos(x)
}

// ---- getStrokePoints

/// `getStrokePoints` for `[x, y, pressure]` input; a pressure of NaN stands for "none given".
pub fn get_stroke_points(points: &[[f64; 3]], streamline: f64, size: f64, last: bool) -> Vec<SPoint> {
    if points.is_empty() {
        return Vec::new();
    }
    let t = 0.15 + (1.0 - streamline) * 0.85;
    let mut pts: Vec<[f64; 3]> = points.to_vec();
    // Two points get extra ones between them, to avoid dashes (pressure is lost on the way, as in the original).
    if pts.len() == 2 {
        let l = pts[1];
        pts.truncate(1);
        for i in 1..5 {
            let p = lrp([pts[0][0], pts[0][1]], [l[0], l[1]], i as f64 / 4.0);
            pts.push([p[0], p[1], f64::NAN]);
        }
    }
    if pts.len() == 1 {
        let p = add([pts[0][0], pts[0][1]], [1.0, 1.0]);
        pts.push([p[0], p[1], pts[0][2]]);
    }
    let valid = |p: f64| p >= 0.0;
    let mut out = vec![SPoint {
        point: [pts[0][0], pts[0][1]],
        pressure: if valid(pts[0][2]) { pts[0][2] } else { DEFAULT_FIRST_PRESSURE },
        vector: [1.0, 1.0],
        distance: 0.0,
        running_length: 0.0,
    }];
    let mut reached = false;
    let mut running = 0.0;
    let mut prev = out[0].clone();
    let maxi = pts.len() - 1;
    for i in 1..pts.len() {
        let point = if last && i == maxi { [pts[i][0], pts[i][1]] } else { lrp(prev.point, [pts[i][0], pts[i][1]], t) };
        if prev.point[0] == point[0] && prev.point[1] == point[1] {
            continue;
        }
        let distance = dist(point, prev.point);
        running += distance;
        if i < maxi && !reached {
            if running < size {
                continue;
            }
            reached = true;
        }
        prev = SPoint {
            point,
            pressure: if valid(pts[i][2]) { pts[i][2] } else { DEFAULT_PRESSURE },
            vector: uni(sub(prev.point, point)),
            distance,
            running_length: running,
        };
        out.push(prev.clone());
    }
    out[0].vector = if out.len() > 1 { out[1].vector } else { [0.0, 0.0] };
    out
}

// ---- getStrokeOutlinePoints

fn stroke_radius(size: f64, thinning: f64, pressure: f64) -> f64 {
    size * (0.5 - thinning * (0.5 - pressure))
}

fn simulate_pressure(prev: f64, distance: f64, size: f64) -> f64 {
    let sp = min(1.0, distance / size);
    let rp = min(1.0, 1.0 - sp);
    min(1.0, prev + (rp - prev) * (sp * RATE_OF_PRESSURE_CHANGE))
}

fn draw_dot(center: Pt, radius: f64) -> Vec<Pt> {
    let offset_point = add(center, [1.0, 1.0]);
    let start = prj(center, uni(per(sub(center, offset_point))), -radius);
    let mut pts = Vec::new();
    let step = 1.0 / START_CAP_SEGMENTS;
    let mut t = step;
    while t <= 1.0 {
        pts.push(rot_around(start, center, FIXED_PI * 2.0 * t));
        t += step;
    }
    pts
}

fn draw_round_start_cap(center: Pt, right: Pt, segments: f64) -> Vec<Pt> {
    let mut cap = Vec::new();
    let step = 1.0 / segments;
    let mut t = step;
    while t <= 1.0 {
        cap.push(rot_around(right, center, FIXED_PI * t));
        t += step;
    }
    cap
}

fn draw_flat_start_cap(center: Pt, left: Pt, right: Pt) -> Vec<Pt> {
    let corners = sub(left, right);
    let a = mul(corners, 0.5);
    let b = mul(corners, 0.51);
    vec![sub(center, a), sub(center, b), add(center, b), add(center, a)]
}

fn draw_round_end_cap(center: Pt, direction: Pt, radius: f64, segments: f64) -> Vec<Pt> {
    let mut cap = Vec::new();
    let start = prj(center, direction, radius);
    let step = 1.0 / segments;
    let mut t = step;
    while t < 1.0 {
        cap.push(rot_around(start, center, FIXED_PI * 3.0 * t));
        t += step;
    }
    cap
}

fn draw_flat_end_cap(center: Pt, direction: Pt, radius: f64) -> Vec<Pt> {
    vec![
        add(center, mul(direction, radius)),
        add(center, mul(direction, radius * 0.99)),
        sub(center, mul(direction, radius * 0.99)),
        sub(center, mul(direction, radius)),
    ]
}

fn initial_pressure(points: &[SPoint], simulate: bool, size: f64) -> f64 {
    let mut acc = points[0].pressure;
    for p in points.iter().take(10) {
        let mut pressure = p.pressure;
        if simulate {
            pressure = simulate_pressure(acc, p.distance, size);
        }
        acc = (acc + pressure) / 2.0;
    }
    acc
}

/// `getStrokeOutlinePoints`: the polygon around the processed points.
pub fn get_stroke_outline_points(points: &[SPoint], o: &StrokeOptions) -> Vec<Pt> {
    let size = o.size;
    if points.is_empty() || size <= 0.0 {
        return Vec::new();
    }
    let n = points.len();
    let total = points[n - 1].running_length;
    let taper_start = o.start.taper;
    let taper_end = o.end.taper;
    let min_distance = (size * o.smoothing).powi(2);
    let mut left: Vec<Pt> = Vec::new();
    let mut right: Vec<Pt> = Vec::new();
    let mut prev_pressure = initial_pressure(points, o.simulate_pressure, size);
    let mut radius = stroke_radius(size, o.thinning, points[n - 1].pressure);
    let mut first_radius: Option<f64> = None;
    let mut prev_vector = points[0].vector;
    let mut prev_left = points[0].point;
    let mut prev_right = prev_left;
    let mut temp_left = prev_left;
    let mut temp_right = prev_right;
    let mut prev_sharp = false;

    for i in 0..n {
        let mut pressure = points[i].pressure;
        let (point, vector, distance, running) = (points[i].point, points[i].vector, points[i].distance, points[i].running_length);
        let is_last = i == n - 1;
        if !is_last && total - running < END_NOISE_THRESHOLD {
            continue;
        }
        if o.thinning != 0.0 {
            if o.simulate_pressure {
                pressure = simulate_pressure(prev_pressure, distance, size);
            }
            radius = stroke_radius(size, o.thinning, pressure);
        } else {
            radius = size / 2.0;
        }
        if first_radius.is_none() {
            first_radius = Some(radius);
        }
        let taper_start_strength = if running < taper_start {
            let e = running / taper_start;
            e * (2.0 - e)
        } else {
            1.0
        };
        let taper_end_strength = if total - running < taper_end {
            let e = (total - running) / taper_end - 1.0;
            e * e * e + 1.0
        } else {
            1.0
        };
        radius = max(MIN_RADIUS, radius * min(taper_start_strength, taper_end_strength));

        let next_vector = if !is_last { points[i + 1].vector } else { points[i].vector };
        let next_dpr = if !is_last { dpr(vector, next_vector) } else { 1.0 };
        let prev_dpr = dpr(vector, prev_vector);
        let is_point_sharp = prev_dpr < 0.0 && !prev_sharp;
        let is_next_sharp = next_dpr < 0.0;

        if is_point_sharp || is_next_sharp {
            let offset = mul(per(prev_vector), radius);
            let step = 1.0 / CORNER_CAP_SEGMENTS;
            let mut t = 0.0;
            while t <= 1.0 {
                temp_left = rot_around(sub(point, offset), point, FIXED_PI * t);
                left.push(temp_left);
                temp_right = rot_around(add(point, offset), point, FIXED_PI * -t);
                right.push(temp_right);
                t += step;
            }
            prev_left = temp_left;
            prev_right = temp_right;
            if is_next_sharp {
                prev_sharp = true;
            }
            continue;
        }
        prev_sharp = false;

        if is_last {
            let offset = mul(per(vector), radius);
            left.push(sub(point, offset));
            right.push(add(point, offset));
            continue;
        }

        let offset = mul(per(lrp(next_vector, vector, next_dpr)), radius);
        temp_left = sub(point, offset);
        if i <= 1 || dist2(prev_left, temp_left) > min_distance {
            left.push(temp_left);
            prev_left = temp_left;
        }
        temp_right = add(point, offset);
        if i <= 1 || dist2(prev_right, temp_right) > min_distance {
            right.push(temp_right);
            prev_right = temp_right;
        }
        prev_pressure = pressure;
        prev_vector = vector;
    }

    let first_point = points[0].point;
    let last_point = if n > 1 { points[n - 1].point } else { add(points[0].point, [1.0, 1.0]) };
    let mut start_cap: Vec<Pt> = Vec::new();
    let mut end_cap: Vec<Pt> = Vec::new();
    let (ts, te) = (truthy(Some(taper_start)), truthy(Some(taper_end)));
    if n == 1 {
        if !(ts || te) || o.last {
            return draw_dot(first_point, first_radius.filter(|r| truthy(Some(*r))).unwrap_or(radius));
        }
    } else {
        if ts || (te && n == 1) {
            // The start is tapered: no cap.
        } else if o.start.cap {
            start_cap.extend(draw_round_start_cap(first_point, right.first().copied().unwrap_or([f64::NAN; 2]), START_CAP_SEGMENTS));
        } else {
            start_cap.extend(draw_flat_start_cap(first_point, left.first().copied().unwrap_or([f64::NAN; 2]), right.first().copied().unwrap_or([f64::NAN; 2])));
        }
        let direction = per(neg(points[n - 1].vector));
        if te || (ts && n == 1) {
            end_cap.push(last_point);
        } else if o.end.cap {
            end_cap.extend(draw_round_end_cap(last_point, direction, radius, END_CAP_SEGMENTS));
        } else {
            end_cap.extend(draw_flat_end_cap(last_point, direction, radius));
        }
    }
    right.reverse();
    let mut out = left;
    out.extend(end_cap);
    out.extend(right);
    out.extend(start_cap);
    out
}

/// `getStroke`: the outline of `[x, y, pressure]` points.
pub fn get_stroke(points: &[[f64; 3]], o: &StrokeOptions) -> Vec<Pt> {
    get_stroke_outline_points(&get_stroke_points(points, o.streamline, o.size, o.last), o)
}

// ---- render.ts

/// A stroke's points as a list, whether the file packed them or not.
pub fn stroke_point_list(p: &Points<StrokePoint>) -> Vec<StrokePoint> {
    match p {
        Points::Objects(v) => v.clone(),
        Points::Packed(v) => v.chunks_exact(3).map(|c| StrokePoint { x: c[0], y: c[1], p: c[2], rest: Default::default() }).collect(),
    }
}

/// `computeOutline`: the filled outline of a stroke, worked out fresh. With a trim only the part that shows is outlined,
/// and where the window cuts the line the end is a round pen tip, not a taper. `whole` ignores the trim.
pub fn compute_outline(s: &StrokeShape, whole: bool) -> Vec<Pt> {
    compute_outline_with(s, &s.brush, whole)
}

/// `computeOutline({ ...s, brush })`: the outline of the stroke's line as if it had another brush (what a tip asks for).
pub fn compute_outline_with(s: &StrokeShape, brush: &BrushSettings, whole: bool) -> Vec<Pt> {
    let mut b = brush.clone();
    let all = stroke_point_list(&s.points);
    let mut points = all.clone();
    if !whole && trim_active(s.trim.as_ref()) {
        let Some(cut) = trim_stroke_points(&all, s.trim.as_ref()) else { return Vec::new() };
        points = cut.points;
        if cut.cut_start {
            b.taper_start = 0.0;
            b.cap_start = true;
        }
        if cut.cut_end {
            b.taper_end = 0.0;
            b.cap_end = true;
        }
    }
    // Every point at the middle means nothing varied, so widths come from the speed instead. A pen's own widths stand.
    let simulate = s.real_pressure != Some(true) && all.iter().all(|p| p.p == 0.5);
    let input: Vec<[f64; 3]> = points.iter().map(|p| [p.x, p.y, p.p]).collect();
    get_stroke(&input, &StrokeOptions::from_brush(&b, simulate))
}

/// `strokeOutline`: the filled outline polygon of a brush stroke, in document pixels. The cache is the caller's job.
pub fn stroke_outline(s: &StrokeShape) -> Vec<Pt> {
    compute_outline(s, false)
}

/// `strokeOutlineWhole`: the whole line's outline, whatever its trim hides (for picking, bounds and editing).
pub fn stroke_outline_whole(s: &StrokeShape) -> Vec<Pt> {
    if !trim_active(s.trim.as_ref()) { stroke_outline(s) } else { compute_outline(s, true) }
}
