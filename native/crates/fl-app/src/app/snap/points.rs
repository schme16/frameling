//! Line ends and path points as snap targets, and the pull the pen, pencil and brush use on a stroke's start and end
//! (`src/canvas/snapPoints.ts`). All pure apart from reading the document.
//!
//! A drawing can hold thousands of strokes, so the ends are kept in a grid of buckets (`PointIndex`): a question ("what is
//! near here?") looks at a handful of buckets, not at every point.

use super::lines::{Axis, SnapLine};
use super::model::SnapTarget;
use super::shapes::each_visible_shape;
use super::Pt;
use fl_doc::jv::{self, list, s};
use serde_json::Value;
use std::collections::HashSet;

/// Most points one index holds, so a crowded drawing never makes the first touch of a stroke slow.
pub const MAX_SNAP_POINTS: usize = 120_000;

fn pt_of(p: &Value) -> Pt {
    (jv::f(p, "x"), jv::f(p, "y"))
}

/// The places on a shape another line can meet: a stroke's two ends, every point of a path (`endsOf`). Stroke bodies are
/// not targets. Shapes of other kinds (text, fills, symbol instances) have none.
pub fn ends_of(sh: &Value, out: &mut Vec<Pt>) {
    match s(sh, "type") {
        Some("stroke") => {
            let pts = list(sh, "points");
            match pts.len() {
                0 => {}
                1 => out.push(pt_of(&pts[0])),
                n => {
                    out.push(pt_of(&pts[0]));
                    out.push(pt_of(&pts[n - 1]));
                }
            }
        }
        Some("path") => {
            for sp in list(sh, "paths") {
                for p in list(sp, "points") {
                    out.push(pt_of(p));
                }
            }
        }
        _ => {}
    }
}

/// Points in buckets: the nearest to a spot within a distance, looking only at the buckets around it.
pub struct PointIndex {
    xs: Vec<f64>,
    ys: Vec<f64>,
    min_x: f64,
    min_y: f64,
    cell: f64,
    cols: usize,
    rows: usize,
    /// Where each bucket's points start in `order` (one more than the buckets, so a bucket ends where the next starts).
    start: Vec<usize>,
    order: Vec<usize>,
}

impl PointIndex {
    pub fn new(points: &[Pt]) -> PointIndex {
        let n = points.len();
        let xs: Vec<f64> = points.iter().map(|p| p.0).collect();
        let ys: Vec<f64> = points.iter().map(|p| p.1).collect();
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for i in 0..n {
            let (x, y) = (xs[i], ys[i]);
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if y > max_y {
                max_y = y;
            }
        }
        if n == 0 {
            min_x = 0.0;
            min_y = 0.0;
            max_x = 0.0;
            max_y = 0.0;
        }
        let w = (max_x - min_x).max(1.0);
        let h = (max_y - min_y).max(1.0);
        // About one point to a bucket, and never more buckets than a few per point.
        let mut cell = ((w * h) / (n.max(1) as f64)).sqrt().max(4.0);
        while ((w / cell).floor() + 1.0) * ((h / cell).floor() + 1.0) > (4 * n + 16) as f64 {
            cell *= 1.5;
        }
        let cols = (w / cell).floor() as usize + 1;
        let rows = (h / cell).floor() as usize + 1;
        let mut ix = PointIndex { xs, ys, min_x, min_y, cell, cols, rows, start: vec![0; cols * rows + 1], order: vec![0; n] };
        let mut slot = vec![0usize; n];
        for i in 0..n {
            slot[i] = ix.bucket_of(ix.xs[i], ix.ys[i]);
            ix.start[slot[i] + 1] += 1;
        }
        for b in 0..cols * rows {
            ix.start[b + 1] += ix.start[b];
        }
        let mut fill = ix.start[..cols * rows].to_vec();
        for i in 0..n {
            ix.order[fill[slot[i]]] = i;
            fill[slot[i]] += 1;
        }
        ix
    }

    pub fn len(&self) -> usize {
        self.xs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.xs.is_empty()
    }

    fn col(&self, x: f64) -> usize {
        ((x - self.min_x) / self.cell).floor().max(0.0).min((self.cols - 1) as f64) as usize
    }
    fn row(&self, y: f64) -> usize {
        ((y - self.min_y) / self.cell).floor().max(0.0).min((self.rows - 1) as f64) as usize
    }
    fn bucket_of(&self, x: f64, y: f64) -> usize {
        self.row(y) * self.cols + self.col(x)
    }

    /// The nearest point within `tol` of (x, y), or None (the later one when two are as near).
    pub fn nearest(&self, x: f64, y: f64, tol: f64) -> Option<Pt> {
        let n = self.xs.len();
        if n == 0 {
            return None;
        }
        let mut best: Option<usize> = None;
        let mut bd = tol * tol;
        let (c0, c1) = (self.col(x - tol), self.col(x + tol));
        let (r0, r1) = (self.row(y - tol), self.row(y + tol));
        // Outside the points' box by more than the reach: nothing can be near.
        if x + tol < self.min_x || y + tol < self.min_y || x - tol > self.min_x + self.cols as f64 * self.cell || y - tol > self.min_y + self.rows as f64 * self.cell {
            return None;
        }
        let mut look = |i: usize| {
            let (dx, dy) = (self.xs[i] - x, self.ys[i] - y);
            let d = dx * dx + dy * dy;
            if d <= bd {
                bd = d;
                best = Some(i);
            }
        };
        if (c1 - c0 + 1) * (r1 - r0 + 1) > n {
            // A reach wider than the whole drawing is cheaper as one pass.
            for i in 0..n {
                look(i);
            }
        } else {
            for r in r0..=r1 {
                for c in c0..=c1 {
                    let b = r * self.cols + c;
                    for k in self.start[b]..self.start[b + 1] {
                        look(self.order[k]);
                    }
                }
            }
        }
        best.map(|i| (self.xs[i], self.ys[i]))
    }
}

/// The index of the ends and points of the other shapes on the visible vector layers (or the open layer only)
/// (`pointIndexFor`); shapes in `exclude` are left out.
pub fn point_index_for(doc: &Value, frame: f64, exclude: &[String], only_layer: Option<&str>) -> PointIndex {
    let skip: HashSet<&str> = exclude.iter().map(String::as_str).collect();
    let mut pts: Vec<Pt> = Vec::new();
    each_visible_shape(doc, frame, only_layer, |sh| {
        if skip.contains(s(sh, "id").unwrap_or("")) {
            return true;
        }
        ends_of(sh, &mut pts);
        pts.len() < MAX_SNAP_POINTS
    });
    PointIndex::new(&pts)
}

// ---------------------------------------------------------------- lines for a stroke's start and end

/// The lines a stroke's start or end can be pulled onto. Anything left out (None or false) is not a target.
pub struct DrawLines<'a> {
    pub width: f64,
    pub height: f64,
    pub page: bool,
    pub centre: bool,
    /// The drawing's guides (`{ id, axis, at }`).
    pub guides: Option<&'a [Value]>,
    /// The square grid's size.
    pub grid: Option<f64>,
    /// Lines a plugin offers (none yet).
    pub plugins: Option<(&'a [f64], &'a [f64])>,
}

/// The nearest line on each way within `tol`, with what each one is (`pullToLines`). The grid is worked out, not listed.
pub fn pull_to_lines(p: Pt, tol: f64, l: &DrawLines) -> (Pt, Vec<SnapLine>) {
    let mut lines = Vec::new();
    let mut out = [p.0, p.1];
    for (k, axis) in [(0usize, Axis::X), (1, Axis::Y)] {
        let v = if k == 0 { p.0 } else { p.1 };
        let span = if k == 0 { l.width } else { l.height };
        let mut bd = tol;
        let mut at: Option<f64> = None;
        let mut kind = SnapTarget::Guides;
        let mut consider = |c: f64, kd: SnapTarget| {
            let d = (c - v).abs();
            if d < bd || (at.is_none() && d <= bd) {
                bd = d;
                at = Some(c);
                kind = kd;
            }
        };
        if let Some(gs) = l.guides {
            let want = if k == 0 { "x" } else { "y" };
            for g in gs {
                if s(g, "axis") == Some(want) {
                    consider(jv::f(g, "at"), SnapTarget::Guides);
                }
            }
        }
        if l.page {
            consider(0.0, SnapTarget::Page);
            consider(span, SnapTarget::Page);
        }
        if l.centre {
            consider(span / 2.0, SnapTarget::Centre);
        }
        if let Some(pl) = l.plugins {
            for c in if k == 0 { pl.0 } else { pl.1 } {
                consider(*c, SnapTarget::Plugins);
            }
        }
        if let Some(g) = l.grid.filter(|g| *g > 0.0) {
            consider(span.min((fl_geom::js::round(v / g) * g).max(0.0)), SnapTarget::Grid);
        }
        if let Some(a) = at {
            out[k] = a;
            lines.push(SnapLine { axis, at: a, kind: Some(kind) });
        }
    }
    ((out[0], out[1]), lines)
}

/// The nearest of the candidates within `tol` (a stroke's own start is one, when it is closing a loop) (`nearestOf`).
pub fn nearest_of(p: Pt, tol: f64, cands: &[Option<Pt>]) -> Option<Pt> {
    let mut best = None;
    let mut bd = tol;
    for c in cands.iter().flatten() {
        let d = (c.0 - p.0).hypot(c.1 - p.1);
        if d <= bd {
            bd = d;
            best = Some(*c);
        }
    }
    best
}

/// Has a stroke gone far enough to be closing a loop on its own start? Only after it has travelled well past the pull
/// distance, so a short stroke or a dot never snaps to where it began (`farEnoughToClose`).
pub fn far_enough_to_close(travelled: f64, tol: f64) -> bool {
    travelled > tol * 6.0
}
