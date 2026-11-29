//! Fits a few cubic beziers to a dense closed outline (Schneider's curve fitting, as in Paper.js and Inkscape), so a
//! brush stroke's outline needs a handful of points instead of one per sampled pen position. Pure. A port of
//! `src/export/curve-fit.ts`, expression for expression so the numbers are the same.

use crate::js::{hypot, max, min};

/// A point.
pub type Pt = [f64; 2];

/// A cubic: start, first handle, second handle, end.
pub type Cubic = [Pt; 4];

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: Pt, k: f64) -> Pt {
    [a[0] * k, a[1] * k]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: Pt) -> f64 {
    hypot(a[0], a[1])
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-12 { [a[0] / l, a[1] / l] } else { [0.0, 0.0] }
}

fn at(c: &Cubic, t: f64) -> Pt {
    let s = 1.0 - t;
    let a = s * s * s;
    let b = 3.0 * s * s * t;
    let d = 3.0 * s * t * t;
    let e = t * t * t;
    [a * c[0][0] + b * c[1][0] + d * c[2][0] + e * c[3][0], a * c[0][1] + b * c[1][1] + d * c[2][1] + e * c[3][1]]
}

fn d1(c: &Cubic, t: f64) -> Pt {
    let s = 1.0 - t;
    [
        3.0 * (s * s * (c[1][0] - c[0][0]) + 2.0 * s * t * (c[2][0] - c[1][0]) + t * t * (c[3][0] - c[2][0])),
        3.0 * (s * s * (c[1][1] - c[0][1]) + 2.0 * s * t * (c[2][1] - c[1][1]) + t * t * (c[3][1] - c[2][1])),
    ]
}

fn d2(c: &Cubic, t: f64) -> Pt {
    let s = 1.0 - t;
    [
        6.0 * (s * (c[2][0] - 2.0 * c[1][0] + c[0][0]) + t * (c[3][0] - 2.0 * c[2][0] + c[1][0])),
        6.0 * (s * (c[2][1] - 2.0 * c[1][1] + c[0][1]) + t * (c[3][1] - 2.0 * c[2][1] + c[1][1])),
    ]
}

fn chord_params(pts: &[Pt]) -> Vec<f64> {
    let mut u = vec![0.0];
    for i in 1..pts.len() {
        let last = u[i - 1];
        u.push(last + len(sub(pts[i], pts[i - 1])));
    }
    let end = u[u.len() - 1];
    let total = if end != 0.0 && !end.is_nan() { end } else { 1.0 };
    u.into_iter().map(|x| x / total).collect()
}

fn generate(pts: &[Pt], u: &[f64], t1: Pt, t2: Pt) -> Cubic {
    let first = pts[0];
    let last = pts[pts.len() - 1];
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..pts.len() {
        let s = 1.0 - u[i];
        let b0 = s * s * s;
        let b1 = 3.0 * s * s * u[i];
        let b2 = 3.0 * s * u[i] * u[i];
        let b3 = u[i] * u[i] * u[i];
        let a1 = mul(t1, b1);
        let a2 = mul(t2, b2);
        c00 += dot(a1, a1);
        c01 += dot(a1, a2);
        c11 += dot(a2, a2);
        let tmp = sub(pts[i], add(mul(first, b0 + b1), mul(last, b2 + b3)));
        x0 += dot(a1, tmp);
        x1 += dot(a2, tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let seg = len(sub(last, first));
    let mut al1 = if det.abs() > 1e-12 { (x0 * c11 - x1 * c01) / det } else { 0.0 };
    let mut al2 = if det.abs() > 1e-12 { (c00 * x1 - c01 * x0) / det } else { 0.0 };
    let eps = 1e-6 * seg;
    if al1 < eps || al2 < eps {
        al1 = seg / 3.0;
        al2 = al1;
    }
    [first, add(first, mul(t1, al1)), add(last, mul(t2, al2)), last]
}

fn newton(c: &Cubic, p: Pt, u: f64) -> f64 {
    let q = sub(at(c, u), p);
    let q1 = d1(c, u);
    let q2 = d2(c, u);
    let den = dot(q1, q1) + dot(q, q2);
    if den.abs() < 1e-12 { u } else { u - dot(q, q1) / den }
}

/// The biggest distance from the curve to a point, and which point it is.
fn worst(pts: &[Pt], c: &Cubic, u: &[f64]) -> (f64, usize) {
    let mut err = 0.0;
    let mut split = pts.len() / 2;
    for i in 1..pts.len().saturating_sub(1) {
        let d = len(sub(at(c, u[i]), pts[i]));
        if d >= err {
            err = d;
            split = i;
        }
    }
    (err, split)
}

fn fit(pts: &[Pt], t1: Pt, t2: Pt, tol: f64, out: &mut Vec<Cubic>) {
    if pts.len() == 2 {
        let d = len(sub(pts[1], pts[0])) / 3.0;
        out.push([pts[0], add(pts[0], mul(t1, d)), add(pts[1], mul(t2, d)), pts[1]]);
        return;
    }
    let mut u = chord_params(pts);
    let mut c = generate(pts, &u, t1, t2);
    let mut w = worst(pts, &c, &u);
    if w.0 <= tol {
        out.push(c);
        return;
    }
    if w.0 < tol * 8.0 {
        for _ in 0..4 {
            u = u.iter().enumerate().map(|(i, &x)| min(1.0, max(0.0, newton(&c, pts[i], x)))).collect();
            c = generate(pts, &u, t1, t2);
            w = worst(pts, &c, &u);
            if w.0 <= tol {
                out.push(c);
                return;
            }
        }
    }
    let s = w.1;
    let mid = unit(sub(pts[s - 1], pts[s + 1]));
    fit(&pts[..=s], t1, mid, tol, out);
    fit(&pts[s..], mul(mid, -1.0), t2, tol, out);
}

/// Cubics through the closed polyline `all` (the last point joins the first), each within `tol` of the points.
/// Handles are continuous at the joins, including where the loop closes.
pub fn fit_closed(all: &[Pt], tol: f64) -> Vec<Cubic> {
    let mut pts: Vec<Pt> = all.iter().enumerate().filter(|&(i, &q)| i == 0 || len(sub(q, all[i - 1])) > 1e-6).map(|(_, &q)| q).collect();
    while pts.len() > 1 && len(sub(pts[0], pts[pts.len() - 1])) <= 1e-6 {
        pts.pop();
    }
    let n = pts.len();
    if n < 4 {
        return Vec::new();
    }
    let mut closed = pts.clone();
    closed.push(pts[0]);
    let t1 = unit(sub(pts[1], pts[n - 1]));
    let mut out = Vec::new();
    fit(&closed, t1, mul(t1, -1.0), tol, &mut out);
    out
}

/// Samples a closed quadratic spline through the midpoints of `p` (as the canvas draws brush outlines), about `step` apart.
pub fn sample_midpoint_spline(p: &[Pt], step: f64, cap: f64) -> Vec<Pt> {
    let n = p.len();
    let mut out = Vec::new();
    for k in 0..n {
        let a = if k == 0 { [(p[n - 1][0] + p[0][0]) / 2.0, (p[n - 1][1] + p[0][1]) / 2.0] } else { [(p[k - 1][0] + p[k][0]) / 2.0, (p[k - 1][1] + p[k][1]) / 2.0] };
        let c = [p[k][0], p[k][1]];
        let nx = p[(k + 1) % n];
        let b = [(p[k][0] + nx[0]) / 2.0, (p[k][1] + nx[1]) / 2.0];
        let l = len(sub(c, a)) + len(sub(b, c));
        let steps = max(3.0, min(cap, (l / step).ceil())) as usize;
        for i in 0..steps {
            let t = i as f64 / steps as f64;
            let s = 1.0 - t;
            out.push([s * s * a[0] + 2.0 * s * t * c[0] + t * t * b[0], s * s * a[1] + 2.0 * s * t * c[1] + t * t * b[1]]);
        }
    }
    out
}
