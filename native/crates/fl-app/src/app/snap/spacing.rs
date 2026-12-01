//! Equal gaps (`src/canvas/snapSpacing.ts`): where to put a box so the gap to a neighbour matches a gap already between two
//! other shapes, or so it sits in the middle of the gap between two. Pure.

use super::lines::Axis;
use super::Rect;

/// A gap to draw: it runs from `from` to `to` along `axis`, at `at` on the other axis, with its size as the label.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    pub axis: Axis,
    pub from: f64,
    pub to: f64,
    pub at: f64,
    pub label: f64,
}

/// Gaps this close (art pixels) count as the same size.
const SAME: f64 = 0.5;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < SAME
}

fn round1(v: f64) -> f64 {
    fl_geom::js::round(v * 10.0) / 10.0
}

#[derive(Debug, Clone)]
pub struct SpacingHit {
    /// How far to move along the axis.
    pub d: f64,
    pub gaps: Vec<Gap>,
}

fn pos(r: &Rect, axis: Axis) -> f64 {
    if axis == Axis::X { r.x } else { r.y }
}
fn size(r: &Rect, axis: Axis) -> f64 {
    if axis == Axis::X { r.w } else { r.h }
}

struct Pair {
    l: Rect,
    r: Rect,
    g: f64,
}

/// One axis. Only shapes that share the box's row (for x) or column (for y) count as neighbours. Returns the smallest
/// move for the box's start edge inside `tol`, or None (`spacingAxis`).
pub fn spacing_axis(m: &Rect, axis: Axis, others: &[Rect], tol: f64) -> Option<SpacingHit> {
    let cross = if axis == Axis::X { Axis::Y } else { Axis::X };
    let start = pos(m, axis);
    let len = size(m, axis);
    let mid = pos(m, cross) + size(m, cross) / 2.0;
    let mut row: Vec<Rect> = others.iter().filter(|r| pos(r, cross) < pos(m, cross) + size(m, cross) && pos(r, cross) + size(r, cross) > pos(m, cross)).copied().collect();
    row.sort_by(|p, q| pos(p, axis).partial_cmp(&pos(q, axis)).unwrap_or(std::cmp::Ordering::Equal));
    if row.is_empty() {
        return None;
    }
    let mut pairs: Vec<Pair> = Vec::new();
    for i in 0..row.len().saturating_sub(1) {
        let (l, r) = (row[i], row[i + 1]);
        let g = pos(&r, axis) - (pos(&l, axis) + size(&l, axis));
        if g > SAME {
            pairs.push(Pair { l, r, g });
        }
    }
    // Each distinct gap once, at its real size (gaps within half a pixel count as the same).
    let mut mates: Vec<(f64, usize)> = Vec::new();
    for (i, p) in pairs.iter().enumerate() {
        if !mates.iter().any(|m| near(m.0, p.g)) {
            mates.push((p.g, i));
        }
    }
    let gap = |from: f64, to: f64| Gap { axis, from, to, at: mid, label: round1(to - from) };
    let mut cands: Vec<(f64, Vec<Gap>)> = Vec::new();
    for r in &row {
        for (g, mi) in &mates {
            let mate = &pairs[*mi];
            let mate_gap = gap(pos(&mate.l, axis) + size(&mate.l, axis), pos(&mate.r, axis));
            let after = pos(r, axis) + size(r, axis) + g;
            cands.push((after, vec![gap(pos(r, axis) + size(r, axis), after), mate_gap]));
            let before = pos(r, axis) - g - len;
            cands.push((before, vec![gap(before + len, pos(r, axis)), mate_gap]));
        }
    }
    // Centred between two shapes, the same gap each side.
    for p in &pairs {
        if p.g <= len {
            continue;
        }
        let at = pos(&p.l, axis) + size(&p.l, axis) + (p.g - len) / 2.0;
        cands.push((at, vec![gap(pos(&p.l, axis) + size(&p.l, axis), at), gap(at + len, pos(&p.r, axis))]));
    }
    let mut best: Option<usize> = None;
    for (i, c) in cands.iter().enumerate() {
        if (c.0 - start).abs() <= tol && best.is_none_or(|b| (c.0 - start).abs() < (cands[b].0 - start).abs()) {
            best = Some(i);
        }
    }
    best.map(|b| SpacingHit { d: cands[b].0 - start, gaps: cands[b].1.clone() })
}

#[derive(Debug, Clone, Default)]
pub struct SpacingResult {
    pub x: Option<SpacingHit>,
    pub y: Option<SpacingHit>,
}

/// Both axes for a box (a point is a box with no size) (`spacingFor`).
pub fn spacing_for(b: &Rect, others: &[Rect], tol: f64) -> SpacingResult {
    if others.is_empty() {
        return SpacingResult::default();
    }
    SpacingResult { x: spacing_axis(b, Axis::X, others, tol), y: spacing_axis(b, Axis::Y, others, tol) }
}
