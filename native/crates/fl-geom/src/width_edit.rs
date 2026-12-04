//! The width tool's maths: where along a line a pointer is, how the line's width stops are added, moved and taken away,
//! and how far to drag for how fat (`src/geometry/widthEdit.ts`).

use crate::bezier::V;
use crate::js;
use crate::line_style::{clean_widths, flatten, width_at, Run};
use fl_format::types::{SubPath, WidthStop};

/// The thinnest a line may be made, as a share of its width.
pub const MIN_WIDTH: f64 = 0.05;
/// The fattest (matches `clean_widths`).
pub const MAX_WIDTH: f64 = 8.0;

/// A place on a line: how far along (0 start to 1 end), the point there, and the unit normal (the line's left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// How far along.
    pub t: f64,
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// Normal, across.
    pub nx: f64,
    /// Normal, down.
    pub ny: f64,
}

/// The nearest place on a subpath to `p`, and how far away it is. None for a subpath that is a single point.
pub fn nearest_spot(sp: &SubPath, p: V) -> Option<(Spot, f64)> {
    let run = flatten(sp);
    let n = run.pts.len();
    if n < 2 || !(run.total > 0.0) {
        return None;
    }
    let mut best: Option<(Spot, f64)> = None;
    let segs = if run.closed { n } else { n - 1 };
    for i in 0..segs {
        let a = run.pts[i];
        let b = run.pts[(i + 1) % n];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let l2 = dx * dx + dy * dy;
        if l2 < 1e-12 {
            continue;
        }
        let f = js::max(0.0, js::min(1.0, ((p.x - a.x) * dx + (p.y - a.y) * dy) / l2));
        let x = a.x + dx * f;
        let y = a.y + dy * f;
        let dist = js::hypot(p.x - x, p.y - y);
        if best.is_none_or(|(_, bd)| dist < bd) {
            let l = l2.sqrt();
            best = Some((Spot { t: (run.at[i] + f * l) / run.total, x, y, nx: -dy / l, ny: dx / l }, dist));
        }
    }
    best
}

/// The place `t` of the way along a subpath, with its normal.
pub fn spot_at(sp: &SubPath, t: f64) -> Option<Spot> {
    spot_on_run(&flatten(sp), t)
}

fn spot_on_run(run: &Run, t: f64) -> Option<Spot> {
    let n = run.pts.len();
    if n < 2 || !(run.total > 0.0) {
        return None;
    }
    let d = js::min(1.0, js::max(0.0, t)) * run.total;
    let segs = if run.closed { n } else { n - 1 };
    for i in 0..segs {
        let a = run.pts[i];
        let b = run.pts[(i + 1) % n];
        let start = run.at[i];
        let end = if i + 1 < n { run.at[i + 1] } else { run.total };
        if d > end && i < segs - 1 {
            continue;
        }
        let l = js::hypot(b.x - a.x, b.y - a.y);
        if l < 1e-9 {
            continue;
        }
        let f = if end - start < 1e-9 { 0.0 } else { js::min(1.0, js::max(0.0, (d - start) / (end - start))) };
        return Some(Spot { t: js::min(1.0, js::max(0.0, t)), x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f, nx: -(b.y - a.y) / l, ny: (b.x - a.x) / l });
    }
    None
}

fn clamp_w(w: f64) -> f64 {
    js::min(MAX_WIDTH, js::max(MIN_WIDTH, w))
}

/// Two stops closer than this (as a share of the line) are the same stop.
pub const SAME_SPOT: f64 = 0.015;

/// The index of the stop within `tol` of `t`, or None.
pub fn stop_near(stops: Option<&[WidthStop]>, t: f64, tol: f64) -> Option<usize> {
    let s = clean_widths(stops).unwrap_or_default();
    let mut best: Option<usize> = None;
    let mut bd = tol;
    for (i, x) in s.iter().enumerate() {
        let d = (x.at - t).abs();
        if d <= bd {
            bd = d;
            best = Some(i);
        }
    }
    best
}

fn stop(at: f64, w: f64) -> WidthStop {
    WidthStop { at, w, rest: Default::default() }
}

fn bare(x: &WidthStop) -> WidthStop {
    x.clone()
}

/// A line with no width stops yet is the same width all the way: two stops at its ends, so one more can be put in.
fn seeded(stops: Option<&[WidthStop]>) -> Vec<WidthStop> {
    clean_widths(stops).unwrap_or_else(|| vec![stop(0.0, 1.0), stop(1.0, 1.0)])
}

/// The stops with the width at `t` set to `w` (times the line's width): an existing stop there is changed, otherwise a
/// new one goes in. Everything else stays, so the line only changes around that place.
pub fn set_width_at(stops: Option<&[WidthStop]>, t: f64, w: f64) -> Vec<WidthStop> {
    let mut s: Vec<WidthStop> = seeded(stops).iter().map(bare).collect();
    let at = js::min(1.0, js::max(0.0, t));
    match stop_near(Some(&s), at, SAME_SPOT) {
        Some(i) => s[i].w = clamp_w(w),
        None => {
            s.push(stop(at, clamp_w(w)));
            s.sort_by(|a, b| (a.at - b.at).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
        }
    }
    s
}

/// Adds a stop at `t` that keeps the line looking just as it did there, ready to be dragged. Returns the stops and the
/// new one's index.
pub fn add_stop_here(stops: Option<&[WidthStop]>, t: f64) -> (Vec<WidthStop>, Option<usize>) {
    let have = clean_widths(stops);
    let at = js::min(1.0, js::max(0.0, t));
    if let Some(existing) = stop_near(have.as_deref(), at, SAME_SPOT) {
        return (have.unwrap().iter().map(bare).collect(), Some(existing));
    }
    let next = set_width_at(stops, at, clamp_w(width_at(have.as_deref(), at)));
    let index = stop_near(Some(&next), at, 1e-9);
    (next, index)
}

/// The stops with stop `i` given a new width, and (when `t` is given) slid along the line, never past its neighbours.
pub fn move_stop(stops: &[WidthStop], i: i64, w: f64, t: Option<f64>) -> Vec<WidthStop> {
    let mut s: Vec<WidthStop> = stops.iter().map(bare).collect();
    if i < 0 || i as usize >= s.len() {
        return s;
    }
    let i = i as usize;
    s[i].w = clamp_w(w);
    if let Some(t) = t {
        let lo = if i > 0 { s[i - 1].at + 0.005 } else { 0.0 };
        let hi = if i < s.len() - 1 { s[i + 1].at - 0.005 } else { 1.0 };
        // The two ends of a line stay at its ends.
        if i != 0 && i != s.len() - 1 {
            s[i].at = js::min(hi, js::max(lo, t));
        }
    }
    s
}

/// The stops without stop `i`. A line left with nothing but its own width goes back to having none (None).
pub fn remove_stop(stops: &[WidthStop], i: i64) -> Option<Vec<WidthStop>> {
    let s: Vec<WidthStop> = stops.iter().enumerate().filter(|(k, _)| *k as i64 != i).map(|(_, x)| bare(x)).collect();
    if is_even(Some(&s)) { None } else { Some(s) }
}

/// Are these stops the same as no stops: every one is the line's own width?
pub fn is_even(stops: Option<&[WidthStop]>) -> bool {
    match clean_widths(stops) {
        None => true,
        Some(s) => s.iter().all(|x| (x.w - 1.0).abs() < 1e-6),
    }
}

/// Dragging the edge of a line: how many times the line's width it should be now, from where the pointer is. `grab` is
/// how far inside (or outside) the edge the pointer took hold, so the edge doesn't jump when the drag starts.
pub fn width_from_drag(spot: &Spot, p: V, grab: f64, line_width: f64) -> f64 {
    let across = ((p.x - spot.x) * spot.nx + (p.y - spot.y) * spot.ny).abs();
    clamp_w(((across + grab) * 2.0) / js::max(0.01, line_width))
}

/// How far the pointer is from the edge it took hold of, to hand to [`width_from_drag`].
pub fn grab_offset(spot: &Spot, p: V, w: f64, line_width: f64) -> f64 {
    let across = ((p.x - spot.x) * spot.nx + (p.y - spot.y) * spot.ny).abs();
    (w * line_width) / 2.0 - across
}

/// Where a stop's two edge handles sit on a subpath: the stop's index, the point on the line, and the two edges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StopHandle {
    /// The stop's index.
    pub index: usize,
    /// The point on the line.
    pub centre: V,
    /// The left edge.
    pub left: V,
    /// The right edge.
    pub right: V,
    /// The stop's width.
    pub w: f64,
}

/// The handles for every stop on a subpath.
pub fn stop_handles(sp: &SubPath, stops: Option<&[WidthStop]>, line_width: f64) -> Vec<StopHandle> {
    let Some(s) = clean_widths(stops) else { return Vec::new() };
    let run = flatten(sp);
    let mut out: Vec<StopHandle> = Vec::new();
    for (index, x) in s.iter().enumerate() {
        let Some(spot) = spot_on_run(&run, x.at) else { continue };
        let r = (x.w * line_width) / 2.0;
        out.push(StopHandle { index, centre: V { x: spot.x, y: spot.y }, left: V { x: spot.x + spot.nx * r, y: spot.y + spot.ny * r }, right: V { x: spot.x - spot.nx * r, y: spot.y - spot.ny * r }, w: x.w });
    }
    out
}
