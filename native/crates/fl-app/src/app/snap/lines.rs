//! Lines to pull onto, and the pulling (`src/canvas/snap.ts`): a point pulled onto the nearest lines, a box pulled by its
//! left, middle or right edge, and the little edits on a drawing's guides.

use super::model::SnapTarget;
use super::{Pt, Rect};
use fl_doc::jv;
use serde_json::Value;

/// Lines to pull onto, by what each one is (so a snap can say what it landed on).
#[derive(Debug, Clone, Default)]
pub struct SnapTargets {
    /// Up-and-down lines, by x.
    pub x: Vec<f64>,
    /// Sideways lines, by y.
    pub y: Vec<f64>,
    pub kx: Vec<SnapTarget>,
    pub ky: Vec<SnapTarget>,
}

/// A line a snap landed on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapLine {
    pub axis: Axis,
    pub at: f64,
    pub kind: Option<SnapTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

/// An empty set of lines to add to.
pub fn no_targets() -> SnapTargets {
    SnapTargets::default()
}

/// Adds lines of one kind.
pub fn add_lines(t: &mut SnapTargets, kind: SnapTarget, x: &[f64], y: &[f64]) {
    t.x.extend_from_slice(x);
    t.y.extend_from_slice(y);
    t.kx.extend(x.iter().map(|_| kind));
    t.ky.extend(y.iter().map(|_| kind));
}

impl SnapTargets {
    pub fn is_empty(&self) -> bool {
        self.x.is_empty() && self.y.is_empty()
    }
}

/// Index of the nearest target within `tol` (the later one when two are as near), or None.
fn nearest_at(v: f64, targets: &[f64], tol: f64) -> Option<usize> {
    let mut best = None;
    let mut bd = tol;
    for (i, t) in targets.iter().enumerate() {
        let d = (t - v).abs();
        if d <= bd {
            bd = d;
            best = Some(i);
        }
    }
    best
}

fn line_of(axis: Axis, t: &SnapTargets, i: usize) -> SnapLine {
    let (at, kind) = match axis {
        Axis::X => (t.x[i], t.kx.get(i).copied()),
        Axis::Y => (t.y[i], t.ky.get(i).copied()),
    };
    SnapLine { axis, at, kind }
}

/// A point pulled onto the nearest lines, each way on its own (`snapPoint`).
pub fn snap_point(p: Pt, t: &SnapTargets, tol: f64) -> (Pt, Vec<SnapLine>) {
    let ix = nearest_at(p.0, &t.x, tol);
    let iy = nearest_at(p.1, &t.y, tol);
    let mut lines = Vec::new();
    if let Some(i) = ix {
        lines.push(line_of(Axis::X, t, i));
    }
    if let Some(i) = iy {
        lines.push(line_of(Axis::Y, t, i));
    }
    ((ix.map_or(p.0, |i| t.x[i]), iy.map_or(p.1, |i| t.y[i])), lines)
}

/// The best nudge (smallest) that puts one of `edges` on a target.
fn best_nudge(edges: [f64; 3], targets: &[f64], tol: f64) -> Option<(f64, usize)> {
    let mut best: Option<(f64, usize)> = None;
    for e in edges {
        let Some(i) = nearest_at(e, targets, tol) else { continue };
        let d = targets[i] - e;
        if best.is_none_or(|b| d.abs() < b.0.abs()) {
            best = Some((d, i));
        }
    }
    best
}

/// A box being moved by (dx, dy): its left, middle or right (and top, middle or bottom) pulled onto the nearest target
/// (`snapBox`). Returns the snapped move and the lines it landed on.
pub fn snap_box(b: &Rect, mut dx: f64, mut dy: f64, t: &SnapTargets, tol: f64) -> (f64, f64, Vec<SnapLine>) {
    let mut lines = Vec::new();
    let nx = best_nudge([b.x + dx, b.x + b.w / 2.0 + dx, b.x + b.w + dx], &t.x, tol);
    let ny = best_nudge([b.y + dy, b.y + b.h / 2.0 + dy, b.y + b.h + dy], &t.y, tol);
    if let Some((d, i)) = nx {
        dx += d;
        lines.push(line_of(Axis::X, t, i));
    }
    if let Some((d, i)) = ny {
        dy += d;
        lines.push(line_of(Axis::Y, t, i));
    }
    (dx, dy, lines)
}

/// Where a guide dragged to `at` ends up: None when it was dropped back on the ruler or off the page side (`guideDrop`).
pub fn guide_drop(at: f64, on_ruler: bool) -> Option<f64> {
    if on_ruler || !at.is_finite() {
        return None;
    }
    Some(fl_geom::js::round(at * 100.0) / 100.0)
}

/// The guides with one added, moved (same id) or taken away (`at` None) (`withGuide`).
pub fn with_guide(guides: &[Value], g: &Value, at: Option<f64>) -> Vec<Value> {
    let id = jv::s(g, "id");
    let mut rest: Vec<Value> = guides.iter().filter(|x| jv::s(x, "id") != id).cloned().collect();
    if let Some(at) = at {
        rest.push(jv::with(g, "at", jv::num(at)));
    }
    rest
}
