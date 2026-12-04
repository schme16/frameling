//! The follower on a motion path: positions and headings by distance along the line, exact for curves
//! (`src/core/motionPath.ts`). Each curve gets a length table made by adaptive subdivision (Gauss-Legendre per piece,
//! split until the two halves agree with the whole), so distance maps back to the curve by a short solve instead of
//! walking straight steps. Headings come from the curve's own tangent.

use fl_geom::js::hypot;
use fl_geom::jsmath::{atan2, cos, pow, sin};
use serde_json::Value;

const RAD: f64 = std::f64::consts::PI / 180.0;
// 5-point Gauss-Legendre on 0..1.
const GX: [f64; 5] = [0.04691007703066802, 0.23076534494715845, 0.5, 0.7692346550528415, 0.9530899229693319];
const GW: [f64; 5] = [0.11846344252809454, 0.23931433524968324, 0.28444444444444444, 0.23931433524968324, 0.11846344252809454];

/// A point on a path: where it is, and the two controls of the curve that arrives there (both, or none).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPoint {
    pub x: f64,
    pub y: f64,
    pub c1: Option<(f64, f64)>,
    pub c2: Option<(f64, f64)>,
}

impl PathPoint {
    /// A path point read from a value (`{ x, y, c1?, c2? }`).
    pub fn of(v: &Value) -> PathPoint {
        let g = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let c = |k: &str| v.get(k).filter(|c| crate::jv::truthy(Some(c))).map(|c| (g(c, "x"), g(c, "y")));
        PathPoint { x: g(v, "x"), y: g(v, "y"), c1: c("c1"), c2: c("c2") }
    }
}

/// The points of a motion path (`{ points, orient? }`).
pub fn points_of(p: &Value) -> Vec<PathPoint> {
    crate::jv::list(p, "points").iter().map(PathPoint::of).collect()
}

#[derive(Debug, Clone, Copy)]
struct Node {
    t: f64,
    /// Distance along this curve at `t`.
    s: f64,
}

#[derive(Debug, Clone)]
struct Curve {
    a: PathPoint,
    q: PathPoint,
    bez: bool,
    len: f64,
    /// Where this curve starts along the whole path.
    start: f64,
    nodes: Vec<Node>,
}

/// A path as curves with their lengths.
#[derive(Debug, Clone)]
pub struct PathTable {
    curves: Vec<Curve>,
    pub total: f64,
}

/// Where the follower is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Located {
    /// Index of the curve (it runs from points[curve] to points[curve + 1]).
    pub curve: usize,
    /// 0..1 along that curve's own parameter (a straight piece: along the line).
    pub t: f64,
    pub x: f64,
    pub y: f64,
    /// Heading in degrees.
    pub angle: f64,
}

fn bez_at(a: &PathPoint, q: &PathPoint, t: f64) -> (f64, f64) {
    let c1 = q.c1.unwrap();
    let c2 = q.c2.unwrap();
    let u = 1.0 - t;
    (
        u * u * u * a.x + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * q.x,
        u * u * u * a.y + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * q.y,
    )
}

fn bez_deriv(a: &PathPoint, q: &PathPoint, t: f64) -> (f64, f64) {
    let c1 = q.c1.unwrap();
    let c2 = q.c2.unwrap();
    let u = 1.0 - t;
    (
        3.0 * (u * u * (c1.0 - a.x) + 2.0 * u * t * (c2.0 - c1.0) + t * t * (q.x - c2.0)),
        3.0 * (u * u * (c1.1 - a.y) + 2.0 * u * t * (c2.1 - c1.1) + t * t * (q.y - c2.1)),
    )
}

fn speed(a: &PathPoint, q: &PathPoint, t: f64) -> f64 {
    let d = bez_deriv(a, q, t);
    hypot(d.0, d.1)
}

/// Length of the curve between two parameters.
fn gl(a: &PathPoint, q: &PathPoint, t0: f64, t1: f64) -> f64 {
    let h = t1 - t0;
    let mut sum = 0.0;
    for i in 0..5 {
        sum += GW[i] * speed(a, q, t0 + h * GX[i]);
    }
    sum * h
}

fn build_curve(a: PathPoint, q: PathPoint, start: f64) -> Curve {
    if !(q.c1.is_some() && q.c2.is_some()) {
        return Curve { a, q, bez: false, len: hypot(q.x - a.x, q.y - a.y), start, nodes: Vec::new() };
    }
    fn piece(a: &PathPoint, q: &PathPoint, nodes: &mut Vec<Node>, run: &mut f64, t0: f64, t1: f64, whole: f64, depth: u32) {
        let tm = (t0 + t1) / 2.0;
        let l1 = gl(a, q, t0, tm);
        let l2 = gl(a, q, tm, t1);
        if depth >= 16 || (l1 + l2 - whole).abs() <= 1e-9 * (1.0 + whole) {
            *run += l1 + l2;
            nodes.push(Node { t: t1, s: *run });
        } else {
            piece(a, q, nodes, run, t0, tm, l1, depth + 1);
            piece(a, q, nodes, run, tm, t1, l2, depth + 1);
        }
    }
    let mut nodes = vec![Node { t: 0.0, s: 0.0 }];
    let mut run = 0.0;
    // Start from eight pieces so a lucky single estimate can't pass a curve that wiggles.
    const N: usize = 8;
    for i in 0..N {
        let (t0, t1) = (i as f64 / N as f64, (i + 1) as f64 / N as f64);
        let whole = gl(&a, &q, t0, t1);
        piece(&a, &q, &mut nodes, &mut run, t0, t1, whole, 0);
    }
    Curve { a, q, bez: true, len: run, start, nodes }
}

/// `buildPathTable`.
pub fn build_path_table(points: &[PathPoint]) -> PathTable {
    let mut curves = Vec::new();
    let mut total = 0.0;
    for i in 1..points.len() {
        let c = build_curve(points[i - 1], points[i], total);
        total += c.len;
        curves.push(c);
    }
    PathTable { curves, total }
}

/// `tableOf`: the table for a motion path value (the TypeScript keeps it per path object; keep this one as long as the path does).
pub fn table_of(p: &Value) -> PathTable {
    build_path_table(&points_of(p))
}

/// The curve parameter `s` along a curve (0..len).
fn param_at(c: &Curve, s: f64) -> f64 {
    if !c.bez {
        return if c.len != 0.0 && !c.len.is_nan() { s / c.len } else { 0.0 };
    }
    let n = &c.nodes;
    let mut lo = 0usize;
    let mut hi = n.len() - 1;
    while hi - lo > 1 {
        let m = (lo + hi) >> 1;
        if n[m].s < s {
            lo = m;
        } else {
            hi = m;
        }
    }
    let a = n[lo];
    let b = n[hi];
    let span = b.s - a.s;
    if span <= 0.0 {
        return a.t;
    }
    // Newton from the straight guess, kept inside the piece.
    let mut t = a.t + ((s - a.s) / span) * (b.t - a.t);
    let mut tl = a.t;
    let mut th = b.t;
    for _ in 0..12 {
        let f = a.s + gl(&c.a, &c.q, a.t, t) - s;
        if f.abs() < 1e-10 {
            break;
        }
        if f > 0.0 {
            th = t;
        } else {
            tl = t;
        }
        let d = speed(&c.a, &c.q, t);
        let mut nt = if d > 1e-12 { t - f / d } else { (tl + th) / 2.0 };
        if nt <= tl || nt >= th {
            nt = (tl + th) / 2.0;
        }
        t = nt;
    }
    t
}

/// Heading (radians) of a curve at `t`, from its tangent; nudged inside when the tangent vanishes at a point.
fn heading_at(c: &Curve, t: f64) -> f64 {
    if !c.bez {
        return atan2(c.q.y - c.a.y, c.q.x - c.a.x);
    }
    let mut u = t;
    for k in 0..6 {
        let d = bez_deriv(&c.a, &c.q, u);
        if hypot(d.0, d.1) > 1e-9 {
            return atan2(d.1, d.0);
        }
        let step = 1e-4 * pow(10.0, k as f64);
        u = if u < 0.5 { u + step } else { u - step };
        u = fl_geom::js::clamp(u, 0.0, 1.0);
    }
    atan2(c.q.y - c.a.y, c.q.x - c.a.x)
}

fn pos_at(c: &Curve, t: f64) -> (f64, f64) {
    if c.bez { bez_at(&c.a, &c.q, t) } else { (c.a.x + (c.q.x - c.a.x) * t, c.a.y + (c.q.y - c.a.y) * t) }
}

/// `locate`: where the follower is after `s` of the line's length (`s` may run past either end: it keeps going straight
/// along the end's heading). `None` when the line has no length.
pub fn locate(tab: &PathTable, s: f64) -> Option<Located> {
    let curves = &tab.curves;
    let total = tab.total;
    if curves.is_empty() || !(total > 0.0) {
        return None;
    }
    if s <= 0.0 || s >= total {
        let first = s <= 0.0;
        let mut k = if first { 0 } else { curves.len() - 1 };
        // Skip zero-length pieces at the end we are leaving along.
        while curves[k].len <= 0.0 && k > 0 && k < curves.len() - 1 {
            if first { k += 1 } else { k -= 1 }
        }
        let c = &curves[k];
        let t = if first { 0.0 } else { 1.0 };
        let h = heading_at(c, t);
        let p = pos_at(c, t);
        let over = if first { s } else { s - total };
        return Some(Located { curve: k, t, x: p.0 + cos(h) * over, y: p.1 + sin(h) * over, angle: h / RAD });
    }
    let mut k = 0;
    while k < curves.len() - 1 && (curves[k].len <= 0.0 || curves[k].start + curves[k].len < s) {
        k += 1;
    }
    let c = &curves[k];
    let t = param_at(c, s - c.start);
    let p = pos_at(c, t);
    Some(Located { curve: k, t, x: p.0, y: p.1, angle: heading_at(c, t) / RAD })
}
