//! Turns a traced pixel loop into a smooth vector outline: corner detection, Ramer-Douglas-Peucker simplification,
//! then Schneider's cubic bezier fitting ("An Algorithm for Automatically Fitting Digitized Curves", Graphics Gems).
//! Pure maths on points. A port of `src/geometry/bezier.ts`, step for step.

use crate::js::{clamp, hypot, truthy};
use fl_format::types::{PathPoint, Points, Rest, SubPath, Vec2};

/// A point or a vector.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct V {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
}

/// A cubic bezier: start, two controls, end.
pub type Cubic = [V; 4];

/// Shorthand for building a [`V`].
pub const fn v(x: f64, y: f64) -> V {
    V { x, y }
}

/// A document `Vec2` from two numbers.
pub fn vec2(x: f64, y: f64) -> Vec2 {
    Vec2 { x, y, rest: Rest::new() }
}

/// A plain path point (no curve controls).
pub fn path_point(x: f64, y: f64) -> PathPoint {
    PathPoint { x, y, c1: None, c2: None, rest: Rest::new() }
}

/// A subpath from its points.
pub fn sub_path(points: Vec<PathPoint>, closed: bool) -> SubPath {
    SubPath { points: Points::Objects(points), closed, rest: Rest::new() }
}

/// The points of a subpath. A subpath still holding packed numbers (not yet unpacked by the loader) reads as empty.
pub fn sp_points(sp: &SubPath) -> &[PathPoint] {
    match &sp.points {
        Points::Objects(p) => p,
        Points::Packed(_) => &[],
    }
}

/// `a + b`.
pub fn add(a: V, b: V) -> V {
    V { x: a.x + b.x, y: a.y + b.y }
}
/// `a - b`.
pub fn sub(a: V, b: V) -> V {
    V { x: a.x - b.x, y: a.y - b.y }
}
/// `a * k`.
pub fn mul(a: V, k: f64) -> V {
    V { x: a.x * k, y: a.y * k }
}
/// Dot product.
pub fn dot(a: V, b: V) -> f64 {
    a.x * b.x + a.y * b.y
}
/// Length, worked out the way JavaScript's `Math.hypot` does.
pub fn len(a: V) -> f64 {
    hypot(a.x, a.y)
}
/// The unit vector, or zero when it is too short.
pub fn norm(a: V) -> V {
    let l = len(a);
    if l > 1e-12 { V { x: a.x / l, y: a.y / l } } else { V { x: 0.0, y: 0.0 } }
}

/// A point on the cubic at `t`.
pub fn eval_cubic(b: &Cubic, t: f64) -> V {
    let mt = 1.0 - t;
    let a = mt * mt * mt;
    let bb = 3.0 * mt * mt * t;
    let c = 3.0 * mt * t * t;
    let d = t * t * t;
    V { x: a * b[0].x + bb * b[1].x + c * b[2].x + d * b[3].x, y: a * b[0].y + bb * b[1].y + c * b[2].y + d * b[3].y }
}
fn eval_d1(b: &Cubic, t: f64) -> V {
    let mt = 1.0 - t;
    V {
        x: 3.0 * mt * mt * (b[1].x - b[0].x) + 6.0 * mt * t * (b[2].x - b[1].x) + 3.0 * t * t * (b[3].x - b[2].x),
        y: 3.0 * mt * mt * (b[1].y - b[0].y) + 6.0 * mt * t * (b[2].y - b[1].y) + 3.0 * t * t * (b[3].y - b[2].y),
    }
}
fn eval_d2(b: &Cubic, t: f64) -> V {
    let mt = 1.0 - t;
    V {
        x: 6.0 * mt * (b[2].x - 2.0 * b[1].x + b[0].x) + 6.0 * t * (b[3].x - 2.0 * b[2].x + b[1].x),
        y: 6.0 * mt * (b[2].y - 2.0 * b[1].y + b[0].y) + 6.0 * t * (b[3].y - 2.0 * b[2].y + b[1].y),
    }
}

// ---------------------------------------------------------------- Ramer-Douglas-Peucker

/// Simplifies an open polyline, keeping its ends, so no dropped point is further than `eps` from the result.
pub fn rdp(pts: &[V], eps: f64) -> Vec<V> {
    let n = pts.len();
    if n < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack: Vec<usize> = vec![0, n - 1];
    while let Some(hi) = stack.pop() {
        let lo = stack.pop().unwrap();
        let a = pts[lo];
        let b = pts[hi];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let l2 = dx * dx + dy * dy;
        let mut worst: i64 = -1;
        let mut wd = eps;
        for i in lo + 1..hi {
            let p = pts[i];
            let d = if l2 < 1e-18 {
                hypot(p.x - a.x, p.y - a.y)
            } else {
                let t = clamp(((p.x - a.x) * dx + (p.y - a.y) * dy) / l2, 0.0, 1.0);
                hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
            };
            if d > wd {
                wd = d;
                worst = i as i64;
            }
        }
        if worst >= 0 {
            let w = worst as usize;
            keep[w] = true;
            stack.extend([lo, w, w, hi]);
        }
    }
    (0..n).filter(|&i| keep[i]).map(|i| pts[i]).collect()
}

// ---------------------------------------------------------------- Schneider

fn chord_param(d: &[V]) -> Vec<f64> {
    let mut u = vec![0.0];
    for i in 1..d.len() {
        let last = u[i - 1];
        u.push(last + len(sub(d[i], d[i - 1])));
    }
    let t = u[u.len() - 1];
    let total = if t == 0.0 || t.is_nan() { 1.0 } else { t };
    u.iter().map(|x| x / total).collect()
}

fn generate_bezier(d: &[V], u: &[f64], t1: V, t2: V) -> Cubic {
    let first = d[0];
    let last = d[d.len() - 1];
    let n = d.len();
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..n {
        let t = u[i];
        let mt = 1.0 - t;
        let b0 = mt * mt * mt;
        let b1 = 3.0 * mt * mt * t;
        let b2 = 3.0 * mt * t * t;
        let b3 = t * t * t;
        let a1 = mul(t1, b1);
        let a2 = mul(t2, b2);
        c00 += dot(a1, a1);
        c01 += dot(a1, a2);
        c11 += dot(a2, a2);
        let tmp = sub(d[i], add(mul(first, b0 + b1), mul(last, b2 + b3)));
        x0 += dot(a1, tmp);
        x1 += dot(a2, tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let det_x = c00 * x1 - c01 * x0;
    let det_y = x0 * c11 - x1 * c01;
    let mut alpha1 = if det.abs() < 1e-12 { 0.0 } else { det_y / det };
    let mut alpha2 = if det.abs() < 1e-12 { 0.0 } else { det_x / det };
    let seg = len(sub(last, first));
    let mut path = 0.0;
    for i in 1..n {
        path += len(sub(d[i], d[i - 1]));
    }
    let eps = 1e-6 * seg;
    // Near-singular fits give handles far longer than the curve itself; fall back to the usual third-of-the-way guess.
    if alpha1 < eps || alpha2 < eps || alpha1 > path || alpha2 > path {
        let a = (if seg > 1e-9 { seg } else { path }) / 3.0;
        alpha1 = a;
        alpha2 = a;
    }
    [first, add(first, mul(t1, alpha1)), add(last, mul(t2, alpha2)), last]
}

fn reparam(b: &Cubic, d: &[V], u: &[f64]) -> Vec<f64> {
    d.iter()
        .enumerate()
        .map(|(i, &p)| {
            let mut t = u[i];
            let q = sub(eval_cubic(b, t), p);
            let q1 = eval_d1(b, t);
            let q2 = eval_d2(b, t);
            let num = dot(q, q1);
            let den = dot(q1, q1) + dot(q, q2);
            if den.abs() < 1e-12 {
                return t;
            }
            t -= num / den;
            clamp(t, 0.0, 1.0)
        })
        .collect()
}

fn max_error(b: &Cubic, d: &[V], u: &[f64]) -> (f64, usize) {
    let mut err = 0.0;
    let mut at = d.len() / 2;
    for i in 1..d.len().saturating_sub(1) {
        let p = eval_cubic(b, u[i]);
        let dx = p.x - d[i].x;
        let dy = p.y - d[i].y;
        let e = dx * dx + dy * dy;
        if e >= err {
            err = e;
            at = i;
        }
    }
    (err, at)
}

fn fit_cubic(d: &[V], t1: V, t2: V, error: f64, out: &mut Vec<Cubic>) {
    let n = d.len();
    if n == 2 {
        let dist = len(sub(d[1], d[0])) / 3.0;
        out.push([d[0], add(d[0], mul(t1, dist)), add(d[1], mul(t2, dist)), d[1]]);
        return;
    }
    let mut u = chord_param(d);
    let mut b = generate_bezier(d, &u, t1, t2);
    let (err, mut at) = max_error(&b, d, &u);
    if err < error {
        out.push(b);
        return;
    }
    if err < error * 16.0 {
        for _ in 0..20 {
            u = reparam(&b, d, &u);
            b = generate_bezier(d, &u, t1, t2);
            let m = max_error(&b, d, &u);
            if m.0 < error {
                out.push(b);
                return;
            }
            at = m.1;
        }
    }
    at = at.min(n - 2).max(1);
    let tc = norm(sub(d[at - 1], d[at + 1]));
    fit_cubic(&d[..at + 1], t1, tc, error, out);
    fit_cubic(&d[at..], mul(tc, -1.0), t2, error, out);
}

/// Fits cubic beziers through an open polyline with end tangents (unit vectors pointing into the curve).
pub fn fit_curve(pts: &[V], tol: f64, t1: V, t2: V) -> Vec<Cubic> {
    let mut out = Vec::new();
    if pts.len() < 2 {
        return out;
    }
    fit_cubic(pts, t1, t2, tol * tol, &mut out);
    out
}

// ---------------------------------------------------------------- closed loops

/// What [`fit_closed_loop`] is told.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopOptions {
    /// RDP tolerance, in the loop's own units.
    pub simplify: f64,
    /// Largest distance from the traced loop the fitted curve may stray.
    pub tolerance: f64,
    /// Turn sharper than this many degrees over a few samples counts as a corner.
    pub corner_angle: f64,
    /// Fit the curves to every traced point, not just the ones that survive simplifying. Slower, but a long edge can't
    /// bow between two kept points.
    pub dense: bool,
    /// A cheaper answer than `dense`: a stretch whose fit strays more than twice `tolerance` from its simplified
    /// polyline is fitted again with points added along it at least this often.
    pub span: Option<f64>,
}

/// How far `p` is from the segment `a` to `b`.
fn dist_to_segment(p: V, a: V, b: V) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 { 0.0 } else { clamp(((p.x - a.x) * dx + (p.y - a.y) * dy) / l2, 0.0, 1.0) };
    hypot(p.x - (a.x + dx * t), p.y - (a.y + dy * t))
}

/// True when any of the curves strays more than `limit` from the polyline. The curves follow the polyline in order, so
/// each sample looks at the segment the last one was near first, and only searches the whole line when that is not close.
fn strays(curves: &[Cubic], line: &[V], limit: f64) -> bool {
    let mut at = 1usize;
    for c in curves {
        for k in 1..8 {
            let q = eval_cubic(c, k as f64 / 8.0);
            let mut found = false;
            let hi = (line.len() - 1).min(at + 2);
            let mut j = at;
            while j <= hi && !found {
                if dist_to_segment(q, line[j - 1], line[j]) <= limit {
                    at = j;
                    found = true;
                }
                j += 1;
            }
            if found {
                continue;
            }
            let mut j = 1;
            while j < line.len() && !found {
                if dist_to_segment(q, line[j - 1], line[j]) <= limit {
                    at = j;
                    found = true;
                }
                j += 1;
            }
            if !found {
                return true;
            }
        }
    }
    false
}

/// `pts` with extra points along any segment longer than `span`.
fn densify(pts: &[V], span: f64) -> Vec<V> {
    let mut out = vec![pts[0]];
    for i in 1..pts.len() {
        let a = pts[i - 1];
        let b = pts[i];
        let n = (len(sub(b, a)) / span).ceil();
        let mut k = 1.0;
        while k < n {
            out.push(V { x: a.x + ((b.x - a.x) * k) / n, y: a.y + ((b.y - a.y) * k) / n });
            k += 1.0;
        }
        out.push(b);
    }
    out
}

/// The options the app uses unless told otherwise.
pub const DEFAULT_LOOP: LoopOptions = LoopOptions { simplify: 0.7, tolerance: 1.0, corner_angle: 58.0, dense: false, span: None };

impl Default for LoopOptions {
    fn default() -> Self {
        DEFAULT_LOOP
    }
}

/// Indexes where a closed loop turns sharply (`k` is 4 in the app).
pub fn find_corners(p: &[V], angle_deg: f64, k: usize) -> Vec<usize> {
    let n = p.len();
    if n < 3 * k {
        return Vec::new();
    }
    let mut ang = vec![0.0f64; n];
    for i in 0..n {
        let a = sub(p[i], p[(i + n - k) % n]);
        let b = sub(p[(i + k) % n], p[i]);
        let la = len(a);
        let lb = len(b);
        ang[i] = if la < 1e-9 || lb < 1e-9 { 0.0 } else { clamp(dot(a, b) / (la * lb), -1.0, 1.0).acos() * (180.0 / std::f64::consts::PI) };
    }
    let mut corners = Vec::new();
    for i in 0..n {
        if ang[i] < angle_deg {
            continue;
        }
        let mut best = true;
        let mut j = -(k as i64);
        while j <= k as i64 && best {
            if j != 0 {
                let o = ((i as i64 + j + n as i64) % n as i64) as usize;
                if ang[o] > ang[i] || (ang[o] == ang[i] && j < 0) {
                    best = false;
                }
            }
            j += 1;
        }
        if best {
            corners.push(i);
        }
    }
    corners
}

/// Tangent at index `i` looking `dir` (+1 forward, -1 backward) over a few samples.
fn tangent_at(p: &[V], i: usize, dir: i64, k: usize) -> V {
    let n = p.len() as i64;
    let at = (i as i64 + dir * (k as i64).min(n - 1) + n * 4) % n;
    norm(sub(p[at as usize], p[i]))
}

/// Fits a closed loop of points with cubic beziers, splitting at corners. The result starts at the first corner (or
/// point 0), and the curve that closes the loop is stored on the first point, the way the canvas path builder reads it.
pub fn fit_closed_loop(lp: &[V], opts: &LoopOptions) -> Option<SubPath> {
    // Drop repeated points first.
    let mut p: Vec<V> = Vec::new();
    for &q in lp {
        let keep = match p.last() {
            None => true,
            Some(l) => (l.x - q.x).abs() > 1e-9 || (l.y - q.y).abs() > 1e-9,
        };
        if keep {
            p.push(q);
        }
    }
    while p.len() > 1 && (p[0].x - p[p.len() - 1].x).abs() < 1e-9 && (p[0].y - p[p.len() - 1].y).abs() < 1e-9 {
        p.pop();
    }
    let n = p.len();
    if n < 3 {
        return None;
    }
    let corners = find_corners(&p, opts.corner_angle, 4);
    // Each chain is an open run of the loop from one split to the next, with end tangents taken from the raw points.
    // The flag says the cubic is a straight edge (its controls sit on its ends).
    let mut cubics: Vec<(Cubic, bool)> = Vec::new();
    let mut chain = |from: usize, count: usize, t1: V, t2: V| {
        // `count` points from index `from` going forward and wrapping
        let pts: Vec<V> = (0..count).map(|j| p[(from + j) % n]).collect();
        let simple = rdp(&pts, opts.simplify);
        if simple.len() == 2 {
            cubics.push(([simple[0], simple[0], simple[1], simple[1]], true));
            return;
        }
        if opts.dense {
            cubics.extend(fit_curve(&pts, opts.tolerance, t1, t2).into_iter().map(|c| (c, false)));
            return;
        }
        let mut fitted: Vec<(Cubic, bool)> = fit_curve(&simple, opts.tolerance, t1, t2).into_iter().map(|c| (c, false)).collect();
        if let Some(span) = opts.span.filter(|_| truthy(opts.span)) {
            let plain: Vec<Cubic> = fitted.iter().map(|c| c.0).collect();
            if strays(&plain, &simple, opts.tolerance * 2.0) {
                // Two or three points is a straight edge with at most a jog in it: keep it straight. A longer stretch is a curve.
                if simple.len() <= 3 {
                    fitted = (1..simple.len()).map(|i| ([simple[i - 1], simple[i - 1], simple[i], simple[i]], true)).collect();
                } else {
                    fitted = fit_curve(&densify(&simple, span), opts.tolerance, t1, t2).into_iter().map(|c| (c, false)).collect();
                }
            }
        }
        cubics.extend(fitted);
    };
    if corners.is_empty() {
        // A smooth loop: cut it at point 0 and half way round, with the same centred tangent either side of each cut.
        let half = n / 2;
        let k = (n / 4).min(4).max(1);
        let tc_a = norm(sub(p[k % n], p[(n - k) % n]));
        let tc_b = norm(sub(p[(half + k) % n], p[(half + n - k) % n]));
        chain(0, half + 1, tc_a, mul(tc_b, -1.0));
        chain(half, n - half + 1, tc_b, mul(tc_a, -1.0));
    } else {
        for c in 0..corners.len() {
            let a = corners[c];
            let b = corners[(c + 1) % corners.len()];
            let m = (b + n - a) % n;
            let count = (if m == 0 { n } else { m }) + 1;
            let t1 = tangent_at(&p, a, 1, 4);
            let t2 = tangent_at(&p, b, -1, 4);
            chain(a, count, t1, t2);
        }
    }
    if cubics.is_empty() {
        return None;
    }
    let mut pts: Vec<PathPoint> = vec![path_point(cubics[0].0[0].x, cubics[0].0[0].y)];
    for i in 0..cubics.len() {
        let ([_, c1, c2, e], straight) = cubics[i];
        let last = i == cubics.len() - 1;
        if last {
            // Closes back on the start: the arriving curve lives on point 0.
            if !straight {
                pts[0].c1 = Some(vec2(c1.x, c1.y));
                pts[0].c2 = Some(vec2(c2.x, c2.y));
            }
        } else {
            let mut pt = path_point(e.x, e.y);
            if !straight {
                pt.c1 = Some(vec2(c1.x, c1.y));
                pt.c2 = Some(vec2(c2.x, c2.y));
            }
            pts.push(pt);
        }
    }
    Some(sub_path(pts, true))
}

/// Points along a subpath's curves, for tests and hit checks (`per` samples per segment).
pub fn sample_sub_path(sp: &SubPath, per: usize) -> Vec<V> {
    let mut out = Vec::new();
    let pts = sp_points(sp);
    let n = pts.len();
    let segs = if sp.closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let a = &pts[i];
        let b = &pts[(i + 1) % n];
        if let (Some(c1), Some(c2)) = (&b.c1, &b.c2) {
            let cub: Cubic = [v(a.x, a.y), v(c1.x, c1.y), v(c2.x, c2.y), v(b.x, b.y)];
            for j in 0..per {
                out.push(eval_cubic(&cub, j as f64 / per as f64));
            }
        } else {
            out.push(v(a.x, a.y));
        }
    }
    if !sp.closed && n > 0 {
        out.push(v(pts[n - 1].x, pts[n - 1].y));
    }
    out
}
