//! Points and handles: the pen tool and Edit points work on outlines as a list of anchors, each with an optional
//! handle going in (towards the previous point) and coming out (towards the next). The document stores the same curve
//! as subpath points with `c1`/`c2` on the point a curve arrives at; these convert between the two and do the edits.
//! A port of `src/geometry/pen.ts`.

use crate::bezier::{V, path_point, sp_points, sub_path, vec2};
use crate::js::hypot;
use fl_format::types::{PathPoint, SubPath};

/// One point of an outline with its handles.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Anchor {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// Handle on the side of the previous point.
    pub hin: Option<V>,
    /// Handle on the side of the next point.
    pub hout: Option<V>,
}

/// An anchor with no handles.
pub const fn anchor(x: f64, y: f64) -> Anchor {
    Anchor { x, y, hin: None, hout: None }
}

fn near(a: V, bx: f64, by: f64) -> bool {
    (a.x - bx).abs() < 1e-6 && (a.y - by).abs() < 1e-6
}

/// A subpath as anchors. Handles that sit on their own point count as no handle.
pub fn to_anchors(sp: &SubPath) -> Vec<Anchor> {
    let pts = sp_points(sp);
    let mut out: Vec<Anchor> = pts.iter().map(|p| anchor(p.x, p.y)).collect();
    let n = pts.len();
    for i in 0..n {
        let q = &pts[i];
        let (Some(c1), Some(c2)) = (&q.c1, &q.c2) else { continue };
        if i == 0 && !sp.closed {
            continue;
        }
        let pi = (i + n - 1) % n;
        let prev = out[pi];
        if !near(V { x: c1.x, y: c1.y }, prev.x, prev.y) {
            out[pi].hout = Some(V { x: c1.x, y: c1.y });
        }
        if !near(V { x: c2.x, y: c2.y }, q.x, q.y) {
            out[i].hin = Some(V { x: c2.x, y: c2.y });
        }
    }
    out
}

/// Anchors back to a subpath. A segment with a handle at either end becomes a curve.
pub fn from_anchors(anchors: &[Anchor], closed: bool) -> SubPath {
    let n = anchors.len();
    let points: Vec<PathPoint> = anchors
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let mut p = path_point(a.x, a.y);
            if i == 0 && !closed {
                return p;
            }
            let prev = &anchors[(i + n - 1) % n];
            if prev.hout.is_some() || a.hin.is_some() {
                let c1 = prev.hout.unwrap_or(V { x: prev.x, y: prev.y });
                let c2 = a.hin.unwrap_or(V { x: a.x, y: a.y });
                p.c1 = Some(vec2(c1.x, c1.y));
                p.c2 = Some(vec2(c2.x, c2.y));
            }
            p
        })
        .collect();
    sub_path(points, closed)
}

/// A corner has no handles; a smooth point has handles in a straight line through it.
pub fn is_smooth(a: &Anchor) -> bool {
    a.hin.is_some() || a.hout.is_some()
}

fn cubic_at(p0: V, p1: V, p2: V, p3: V, t: f64) -> V {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    V { x: a * p0.x + b * p1.x + c * p2.x + d * p3.x, y: a * p0.y + b * p1.y + c * p2.y + d * p3.y }
}

/// The four points of segment `i` (from anchor i to the next).
pub fn segment(anchors: &[Anchor], i: usize) -> [V; 4] {
    let a = &anchors[i];
    let b = &anchors[(i + 1) % anchors.len()];
    let pa = V { x: a.x, y: a.y };
    let pb = V { x: b.x, y: b.y };
    [pa, a.hout.unwrap_or(pa), b.hin.unwrap_or(pb), pb]
}

/// How many segments a path has.
pub fn segment_count(anchors: &[Anchor], closed: bool) -> usize {
    if anchors.len() < 2 { 0 } else if closed { anchors.len() } else { anchors.len() - 1 }
}

/// Where on the outline is nearest to a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearest {
    /// Which segment.
    pub seg: usize,
    /// How far along it, 0 to 1.
    pub t: f64,
    /// How far away the outline is.
    pub dist: f64,
    /// The nearest point itself.
    pub at: V,
}

/// The point on the outline nearest to `p`: which segment, how far along it (0 to 1), and how far away.
pub fn nearest_on_path(anchors: &[Anchor], closed: bool, p: V) -> Option<Nearest> {
    let mut best: Option<Nearest> = None;
    let segs = segment_count(anchors, closed);
    for s in 0..segs {
        let [a, b, c, d] = segment(anchors, s);
        let steps = 32.0;
        let mut bt = 0.0;
        let mut bd = f64::INFINITY;
        for k in 0..=32 {
            let q = cubic_at(a, b, c, d, k as f64 / steps);
            let dd = hypot(q.x - p.x, q.y - p.y);
            if dd < bd {
                bd = dd;
                bt = k as f64 / steps;
            }
        }
        // A few rounds of narrowing in on the nearest spot.
        let mut lo = f64::max(0.0, bt - 1.0 / steps);
        let mut hi = f64::min(1.0, bt + 1.0 / steps);
        for _ in 0..12 {
            let m1 = lo + (hi - lo) / 3.0;
            let m2 = hi - (hi - lo) / 3.0;
            let q1 = cubic_at(a, b, c, d, m1);
            let q2 = cubic_at(a, b, c, d, m2);
            if hypot(q1.x - p.x, q1.y - p.y) < hypot(q2.x - p.x, q2.y - p.y) {
                hi = m2;
            } else {
                lo = m1;
            }
        }
        let t = (lo + hi) / 2.0;
        let at = cubic_at(a, b, c, d, t);
        let dist = hypot(at.x - p.x, at.y - p.y);
        if best.is_none_or(|b| dist < b.dist) {
            best = Some(Nearest { seg: s, t, dist, at });
        }
    }
    best
}

/// Adds a point on segment `seg` at `t`, without changing the outline's shape (de Casteljau).
pub fn insert_point(anchors: &[Anchor], seg: usize, t: f64) -> Vec<Anchor> {
    let mut out: Vec<Anchor> = anchors.to_vec();
    let i = seg;
    let j = (seg + 1) % out.len();
    let curved = out[i].hout.is_some() || out[j].hin.is_some();
    let [p0, p1, p2, p3] = segment(&out, seg);
    let lerp = |u: V, v: V| V { x: u.x + (v.x - u.x) * t, y: u.y + (v.y - u.y) * t };
    let q0 = lerp(p0, p1);
    let q1 = lerp(p1, p2);
    let q2 = lerp(p2, p3);
    let r0 = lerp(q0, q1);
    let r1 = lerp(q1, q2);
    let s = lerp(r0, r1);
    let mut mid = anchor(s.x, s.y);
    if curved {
        out[i].hout = Some(q0);
        out[j].hin = Some(q2);
        mid.hin = Some(r0);
        mid.hout = Some(r1);
    }
    out.insert(i + 1, mid);
    out
}

/// Takes a point out. The neighbours keep their own handles, so the outline stays as close as it can.
pub fn delete_point(anchors: &[Anchor], i: usize) -> Vec<Anchor> {
    anchors.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, a)| *a).collect()
}

/// Corner to smooth (handles along the line through its neighbours, a third of the way to each), or smooth to corner
/// (handles taken away).
pub fn toggle_smooth(anchors: &[Anchor], i: usize, closed: bool) -> Vec<Anchor> {
    let mut out: Vec<Anchor> = anchors.to_vec();
    let a = out[i];
    if is_smooth(&a) {
        out[i].hin = None;
        out[i].hout = None;
        return out;
    }
    let n = out.len();
    let prev = if i > 0 || closed { Some(out[(i + n - 1) % n]) } else { None };
    let next = if i + 1 < n || closed { Some(out[(i + 1) % n]) } else { None };
    let from = prev.unwrap_or(a);
    let to = next.unwrap_or(a);
    let mut dx = to.x - from.x;
    let mut dy = to.y - from.y;
    let len = hypot(dx, dy);
    if len < 1e-9 {
        return out;
    }
    dx /= len;
    dy /= len;
    let lin = prev.map_or(0.0, |p| hypot(a.x - p.x, a.y - p.y) / 3.0);
    let lout = next.map_or(0.0, |q| hypot(q.x - a.x, q.y - a.y) / 3.0);
    if prev.is_some() && lin > 0.0 {
        out[i].hin = Some(V { x: a.x - dx * lin, y: a.y - dy * lin });
    }
    if next.is_some() && lout > 0.0 {
        out[i].hout = Some(V { x: a.x + dx * lout, y: a.y + dy * lout });
    }
    out
}

/// Moves a point, its handles coming along.
pub fn move_anchor(anchors: &[Anchor], i: usize, to: V) -> Vec<Anchor> {
    let mut out: Vec<Anchor> = anchors.to_vec();
    let a = out[i];
    let dx = to.x - a.x;
    let dy = to.y - a.y;
    out[i] = Anchor {
        x: to.x,
        y: to.y,
        hin: a.hin.map(|h| V { x: h.x + dx, y: h.y + dy }),
        hout: a.hout.map(|h| V { x: h.x + dx, y: h.y + dy }),
    };
    out
}

/// Which handle of an anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// The one on the side of the previous point.
    In,
    /// The one on the side of the next point.
    Out,
}

/// Moves one handle. With `mirror` (a smooth point), the other handle turns to stay in line, keeping its own length;
/// without it the point becomes a corner with two independent handles.
pub fn move_handle(anchors: &[Anchor], i: usize, which: Handle, to: V, mirror: bool) -> Vec<Anchor> {
    let mut out: Vec<Anchor> = anchors.to_vec();
    let a = &mut out[i];
    match which {
        Handle::In => a.hin = Some(to),
        Handle::Out => a.hout = Some(to),
    }
    let other = match which {
        Handle::In => a.hout,
        Handle::Out => a.hin,
    };
    if let (true, Some(o)) = (mirror, other) {
        let len = hypot(o.x - a.x, o.y - a.y);
        let dx = a.x - to.x;
        let dy = a.y - to.y;
        let d = hypot(dx, dy);
        if d > 1e-9 {
            let h = V { x: a.x + (dx / d) * len, y: a.y + (dy / d) * len };
            match which {
                Handle::In => a.hout = Some(h),
                Handle::Out => a.hin = Some(h),
            }
        }
    }
    out
}

/// Are a smooth point's two handles in a straight line (so dragging one should turn the other)?
pub fn handles_in_line(a: &Anchor) -> bool {
    let (Some(hin), Some(hout)) = (a.hin, a.hout) else { return false };
    let ax = hin.x - a.x;
    let ay = hin.y - a.y;
    let bx = hout.x - a.x;
    let by = hout.y - a.y;
    let la = hypot(ax, ay);
    let lb = hypot(bx, by);
    if la < 1e-6 || lb < 1e-6 {
        return true;
    }
    (ax * bx + ay * by) / (la * lb) < -0.995
}

/// A pen drag: handles pulled out symmetrically from the point, the out handle following the pointer. Returns `(hin, hout)`.
pub fn drag_handles(at: V, pointer: V) -> (V, V) {
    (V { x: 2.0 * at.x - pointer.x, y: 2.0 * at.y - pointer.y }, pointer)
}
