//! Response curves for the pixel brush's pen routes (`src/dab/curve.ts`): a short list of points joined smoothly (monotone
//! cubic), the first at input 0 and the last at 1.

use crate::{clamp01, r3};
use serde_json::Value;

pub const MAX_CURVE_POINTS: usize = 8;
pub const MIN_GAP: f64 = 0.02;
pub const LUT_SIZE: usize = 256;

/// A curve and the table it is looked up in (a float32 table, as the TypeScript keeps).
#[derive(Clone, Debug)]
pub struct Curve {
    pub points: Vec<[f64; 2]>,
    lut: Vec<f32>,
}

impl PartialEq for Curve {
    fn eq(&self, o: &Curve) -> bool {
        self.points == o.points
    }
}

impl Curve {
    pub fn new(points: Vec<[f64; 2]>) -> Curve {
        let mut c = Curve { points, lut: Vec::new() };
        let lut: Vec<f32> = (0..=LUT_SIZE).map(|i| curve_at(&c.points, i as f64 / LUT_SIZE as f64) as f32).collect();
        c.lut = lut;
        c
    }

    /// Through the curve with a lookup and a blend between the two nearest entries (`shape`).
    pub fn shape(&self, x: f64) -> f64 {
        let l = &self.lut;
        let f = clamp01(x) * LUT_SIZE as f64;
        let i = f as usize;
        if i >= LUT_SIZE {
            return l[LUT_SIZE] as f64;
        }
        l[i] as f64 + (l[i + 1] as f64 - l[i] as f64) * (f - i as f64)
    }
}

pub fn is_straight(p: &[[f64; 2]]) -> bool {
    p.len() == 2 && p[0][1] == 0.0 && p[1][1] == 1.0
}

/// Drops the least useful points until at most `max` remain (`thin`).
pub fn thin(points: &[[f64; 2]], max: usize) -> Vec<[f64; 2]> {
    let mut p = points.to_vec();
    while p.len() > max.max(2) {
        let mut at = 1;
        let mut least = f64::INFINITY;
        for i in 1..p.len() - 1 {
            let (a, b) = (p[i - 1], p[i + 1]);
            let t = (p[i][0] - a[0]) / (b[0] - a[0]).max(1e-9);
            let d = (p[i][1] - (a[1] + (b[1] - a[1]) * t)).abs();
            if d < least {
                least = d;
                at = i;
            }
        }
        p.remove(at);
    }
    p
}

/// A curve read from saved data, or None when it is not one worth keeping (`cleanCurve`).
pub fn clean_curve(raw: Option<&Value>) -> Option<Curve> {
    let arr = raw?.as_array()?;
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for q in arr {
        let Some(q) = q.as_array() else { continue };
        if q.len() < 2 {
            continue;
        }
        let (Some(x), Some(y)) = (q[0].as_f64(), q[1].as_f64()) else { continue };
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        pts.push([clamp01(x), clamp01(y)]);
    }
    if pts.len() < 2 {
        return None;
    }
    pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    let n = pts.len();
    pts[0][0] = 0.0;
    pts[n - 1][0] = 1.0;
    let mut kept = vec![pts[0]];
    for i in 1..n {
        if i == n - 1 {
            while kept.len() > 1 && 1.0 - kept[kept.len() - 1][0] < MIN_GAP {
                kept.pop();
            }
            kept.push(pts[i]);
        } else if pts[i][0] - kept[kept.len() - 1][0] >= MIN_GAP {
            kept.push(pts[i]);
        }
    }
    if kept.len() < 2 {
        return None;
    }
    let rounded: Vec<[f64; 2]> = kept.iter().map(|q| [r3(q[0]), r3(q[1])]).collect();
    let out = thin(&rounded, MAX_CURVE_POINTS);
    if is_straight(&out) { None } else { Some(Curve::new(out)) }
}

pub fn same_curve(a: Option<&Curve>, b: Option<&Curve>) -> bool {
    let sa = a.is_none_or(|c| is_straight(&c.points));
    let sb = b.is_none_or(|c| is_straight(&c.points));
    if sa || sb {
        return sa && sb;
    }
    let (a, b) = (&a.unwrap().points, &b.unwrap().points);
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6)
}

/// The slope at each point for a smooth monotone curve (Fritsch and Carlson).
fn slopes(p: &[[f64; 2]]) -> Vec<f64> {
    let n = p.len();
    let d: Vec<f64> = (0..n - 1).map(|i| (p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0])).collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) / 2.0 };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
            continue;
        }
        let a = m[i] / d[i];
        let b = m[i + 1] / d[i];
        let s = a * a + b * b;
        if s > 9.0 {
            let t = 3.0 / s.sqrt();
            m[i] = t * a * d[i];
            m[i + 1] = t * b * d[i];
        }
    }
    m
}

/// The curve's height at `x`, worked out directly (`curveAt`).
pub fn curve_at(c: &[[f64; 2]], x: f64) -> f64 {
    let v = clamp01(x);
    let n = c.len();
    if n < 2 {
        return v;
    }
    let m = slopes(c);
    let mut i = 0;
    while i < n - 2 && v > c[i + 1][0] {
        i += 1;
    }
    let h = c[i + 1][0] - c[i][0];
    let t = (v - c[i][0]) / h;
    let t2 = t * t;
    let t3 = t2 * t;
    let y = (2.0 * t3 - 3.0 * t2 + 1.0) * c[i][1] + (t3 - 2.0 * t2 + t) * h * m[i] + (-2.0 * t3 + 3.0 * t2) * c[i + 1][1] + (t3 - t2) * h * m[i + 1];
    clamp01(y)
}
