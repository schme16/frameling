//! Flattening and point tests for subpaths, in document coordinates (`src/geometry/hit.ts`).

use crate::bezier::sp_points;
use crate::js::hypot;
use fl_format::types::SubPath;

/// A closed subpath as a flat `[x0, y0, x1, y1, ...]` ring, with curves cut into short straight pieces.
pub fn flatten_sub_path(sp: &SubPath) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    let pts = sp_points(sp);
    let n = pts.len();
    if n == 0 {
        return out;
    }
    out.push(pts[0].x);
    out.push(pts[0].y);
    let seg = |out: &mut Vec<f64>, a: usize, b: usize| {
        let p = &pts[a];
        let q = &pts[b];
        if let (Some(c1), Some(c2)) = (&q.c1, &q.c2) {
            let l = hypot(c1.x - p.x, c1.y - p.y) + hypot(c2.x - c1.x, c2.y - c1.y) + hypot(q.x - c2.x, q.y - c2.y);
            let k = ((l / 3.0).ceil().min(48.0)).max(2.0) as usize;
            for j in 1..k {
                let t = j as f64 / k as f64;
                let mt = 1.0 - t;
                let w0 = mt * mt * mt;
                let w1 = 3.0 * mt * mt * t;
                let w2 = 3.0 * mt * t * t;
                let w3 = t * t * t;
                out.push(w0 * p.x + w1 * c1.x + w2 * c2.x + w3 * q.x);
                out.push(w0 * p.y + w1 * c1.y + w2 * c2.y + w3 * q.y);
            }
        }
        if b != 0 {
            out.push(q.x);
            out.push(q.y);
        }
    };
    for i in 1..n {
        seg(&mut out, i - 1, i);
    }
    if sp.closed {
        seg(&mut out, n - 1, 0);
    }
    out
}

/// Even-odd point test over several subpaths, the way fills are painted.
pub fn point_in_paths(paths: &[SubPath], x: f64, y: f64) -> bool {
    let mut inside = false;
    for sp in paths {
        let r = flatten_sub_path(sp);
        let n = r.len() >> 1;
        if n < 3 {
            continue;
        }
        let mut px = r[2 * n - 2];
        let mut py = r[2 * n - 1];
        for i in 0..n {
            let cx = r[2 * i];
            let cy = r[2 * i + 1];
            if (cy > y) != (py > y) && x < ((px - cx) * (y - cy)) / (py - cy) + cx {
                inside = !inside;
            }
            px = cx;
            py = cy;
        }
    }
    inside
}

/// A box from its corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

/// Bounding box of the flattened subpaths, or `None` when empty.
pub fn paths_bounds(paths: &[SubPath]) -> Option<Bounds> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for sp in paths {
        let r = flatten_sub_path(sp);
        for c in r.chunks_exact(2) {
            if c[0] < x0 {
                x0 = c[0];
            }
            if c[0] > x1 {
                x1 = c[0];
            }
            if c[1] < y0 {
                y0 = c[1];
            }
            if c[1] > y1 {
                y1 = c[1];
            }
        }
    }
    if x0 == f64::INFINITY { None } else { Some(Bounds { x0, y0, x1, y1 }) }
}
