//! Seams: the faint line between two shapes that share an edge.
//!
//! An edge pixel is covered by an engine as a share of the pixel, and a shape is laid on as that share of opacity. Two shapes
//! that meet on the line through a pixel, one covering `a` of it and the other `1 - a`, come out as `1 - a(1 - a)` of the pixel,
//! not all of it: up to a quarter of what is behind (the background) shows through along the join. Canvas2D has it, and so does
//! every engine tried in the bake-off except Skia on its GPU with 4x multisampling. Vello's own 16x multisampling does not help
//! (it works out each path's share on its own too).
//!
//! The fix, for opaque flat-colour fills that share an edge in one drawing: draw the drawing as one picture, and then lay a thin
//! band along each shared edge *under* it (destination-over), in the colour of the lower of the two shapes. Destination-over only
//! fills what is still empty, so a pixel the shapes cover fully (an edge on the pixel grid, the middle of a shape, every pixel
//! away from the edge) is not touched, byte for byte. And the colour is the right one, not just any: with the upper shape
//! covering `b` of the pixel and the lower `a = 1 - b`, the picture so far holds `b` of the upper and `a * a` of the lower, and
//! the empty `a * b` is the lower one's to claim, which makes `b` of the upper and `a` of the lower, exactly the pixel.
//!
//! Shared edges are found by lying the straight pieces the builder cuts curves into along their lines (to a thousandth of a pixel
//! and a hundred-thousandth of a radian) and looking for the stretches where the inside of one shape faces the inside of another.
//! So an edge that runs along only part of a neighbour's (a T, a brick wall, staggered tiles) gets a band along just the stretch they
//! share, and so does one that matches end to end. A gradient fill is the same: its band is painted with the lower shape's own
//! gradient, so it is the colour that shape has at that spot. And so is a group inside the drawing (a clipped, faded or blended
//! layer): each group is its own picture, with its bands under its own shapes.
//!
//! A see-through flat fill cannot have a band (under it a band would tint the whole stretch beside the edge, not only the pixel's
//! empty part), but a run of them one after another, all with the same see-through amount and none overlapping another's box, is
//! laid out as opaque shapes in a group faded by that amount, which is the same picture without the seam. Where shapes overlap, or
//! the amounts differ, or a gradient is see-through, nothing is added and the pixel is as it was before.

use std::collections::HashMap;

use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{BlendMode, Compose, Fill, Mix};

use kurbo::{BezPath, PathEl, Point, Shape};
use rayon::slice::ParallelSliceMut;

use crate::scene::{Op, Paint};

/// How far each side of a shared edge the band reaches, in pixels: more than the longest a pixel's corner can be from a line
/// through it (the square root of two), less than two so it stays near the line.
const REACH: f64 = 1.3;
/// How far the band runs on past each end of a stretch, so the bends of a flattened curve leave no gap.
const OVERRUN: f64 = 0.3;
/// The grid lines are matched on, in pixels, and the grid their directions are matched on, in radians.
const GRID: f64 = 1000.0;
const TURNS: f64 = 100_000.0;
/// The least a stretch two edges share may be, in pixels, to count.
const LEAST: f64 = 1e-3;
/// A run of see-through shapes is looked at only up to this many.
const MOST_RUN: usize = 4000;

/// A straight piece of one shape's outline, laid on its line.
struct Piece {
    /// The line it is on: its direction (turned to run left to right, or top to bottom when upright) and where it crosses.
    angle: i64,
    offset: i64,
    shape: usize,
    /// +1 when the shape's inside is on the left of the line as it runs in the direction above, -1 on the right.
    inside: i8,
    /// The stretch of the line the piece covers, as distances along the direction.
    t0: f64,
    t1: f64,
    /// The direction and the crossing, exactly.
    ux: f64,
    uy: f64,
    c: f64,
}

/// How a group of fills is closed up once its bands are made.
#[derive(Clone, Copy, PartialEq)]
enum Wrap {
    /// The group is already a layer of the drawing: the bands go in before its end.
    Inside,
    /// The drawing's own top level: all of it is made one picture first.
    Top,
    /// A run of see-through shapes made opaque: a layer faded by this much is opened before the first and closed after the last.
    Faded(f32),
}

struct Scope {
    /// The ops that are fills here, in order.
    fills: Vec<usize>,
    /// Where the bands go (before this op).
    close: usize,
    /// Where a wrapping layer opens (before this op).
    open: usize,
    wrap: Wrap,
    depth: usize,
}

fn opaque(p: &Paint) -> bool {
    match p {
        Paint::Solid(c) => c.components[3] >= 1.0,
        Paint::Gradient { gradient, .. } => !gradient.stops.is_empty() && gradient.stops.iter().all(|s| s.color.components[3] >= 1.0),
        Paint::Picture(_) => false,
    }
}

/// Adds a band under the shared edges of the opaque fills of ops `start..`, and in each group inside them: a group is its own
/// picture. Brush strokes, which are in `strokes` by op number, are left out: a freehand mark does not share an exact edge with
/// another, and 5,000 of them have a million pieces to look through. Nothing changes when no two fills share an edge.
pub fn fix(ops: &mut Vec<Op>, start: usize, strokes: &[usize]) {
    fix_as(ops, start, strokes, false)
}

/// What `fix` did before it looked along lines, into groups and at gradients and see-through runs: only the opaque flat fills at the
/// top of the drawing, and only edges that match end to end. Kept to measure the difference (`examples/seams-joins.rs`).
pub fn fix_legacy(ops: &mut Vec<Op>, start: usize, strokes: &[usize]) {
    fix_as(ops, start, strokes, true)
}

fn fix_as(ops: &mut Vec<Op>, start: usize, strokes: &[usize], legacy: bool) {
    let mut scopes: Vec<Scope> = vec![Scope { fills: Vec::new(), close: ops.len(), open: start, wrap: Wrap::Top, depth: 0 }];
    // The groups open now, as indexes into `scopes`, and the see-through run being collected in the innermost.
    let mut open: Vec<usize> = vec![0];
    let mut run: Vec<usize> = Vec::new();
    let mut run_alpha = 0f32;
    let mut run_scope = 0usize;
    let mut done_runs: Vec<(usize, Vec<usize>, f32)> = Vec::new();
    let end_run = |run: &mut Vec<usize>, scope: usize, alpha: f32, out: &mut Vec<(usize, Vec<usize>, f32)>| {
        if run.len() >= 2 {
            out.push((scope, std::mem::take(run), alpha));
        } else {
            run.clear();
        }
    };
    for (i, op) in ops.iter().enumerate().skip(start) {
        // A see-through flat fill of the same amount as the run so far carries on the run; anything else ends it.
        let faded = match op {
            Op::Fill { paint: Paint::Solid(c), .. } if c.components[3] < 1.0 && c.components[3] > 0.0 && strokes.binary_search(&i).is_err() => Some(c.components[3]),
            _ => None,
        };
        match faded {
            Some(a) if !run.is_empty() && (a - run_alpha).abs() < 1e-4 && run.len() < MOST_RUN => run.push(i),
            Some(a) => {
                end_run(&mut run, run_scope, run_alpha, &mut done_runs);
                run.push(i);
                run_alpha = a;
                run_scope = *open.last().unwrap();
            }
            None => end_run(&mut run, run_scope, run_alpha, &mut done_runs),
        }
        match op {
            Op::PushLayer { .. } | Op::PushPassLayer { .. } | Op::PushFx { .. } => {
                let depth = open.len();
                scopes.push(Scope { fills: Vec::new(), close: i, open: i, wrap: Wrap::Inside, depth });
                open.push(scopes.len() - 1);
            }
            Op::PopLayer => {
                if open.len() > 1 {
                    let n = open.pop().unwrap();
                    scopes[n].close = i;
                }
            }
            Op::Fill { paint, .. } if opaque(paint) && strokes.binary_search(&i).is_err() => scopes[*open.last().unwrap()].fills.push(i),
            Op::Fill { .. } | Op::Image { .. } | Op::Tooth { .. } => {}
        }
    }
    end_run(&mut run, run_scope, run_alpha, &mut done_runs);
    if legacy {
        scopes.truncate(1);
        scopes[0].fills.retain(|i| matches!(&ops[*i], Op::Fill { paint: Paint::Solid(_), .. }));
        done_runs.clear();
    }
    // A run of see-through fills is a group of its own, once it is shown to have no overlaps.
    for (parent, ids, alpha) in done_runs {
        if !apart(ops, &ids) {
            continue;
        }
        let depth = scopes[parent].depth + 1;
        scopes.push(Scope { fills: ids.clone(), close: ids[ids.len() - 1] + 1, open: ids[0], wrap: Wrap::Faded(alpha), depth });
    }
    // The bands of each group.
    let mut opens: Vec<(usize, usize, Op)> = Vec::new();
    let mut closes: Vec<(usize, usize, Vec<Op>)> = Vec::new();
    let mut opaque_again: Vec<usize> = Vec::new();
    for sc in &scopes {
        if sc.fills.len() < 2 {
            continue;
        }
        let Some(mut bands) = bands_for(ops, &sc.fills, matches!(sc.wrap, Wrap::Faded(_)), legacy) else { continue };
        match sc.wrap {
            Wrap::Inside => {}
            Wrap::Top => {
                bands.push(Op::PopLayer);
                opens.push((sc.open, sc.depth, Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: 1.0 }));
            }
            Wrap::Faded(a) => {
                bands.push(Op::PopLayer);
                opens.push((sc.open, sc.depth, Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: a }));
                opaque_again.extend(&sc.fills);
            }
        }
        closes.push((sc.close, sc.depth, bands));
    }
    if closes.is_empty() {
        return;
    }
    for i in opaque_again {
        if let Op::Fill { paint: Paint::Solid(c), .. } = &mut ops[i] {
            c.components[3] = 1.0;
        }
    }
    // Everything goes in at once, from the last place to the first: at one place, what closes comes first (the innermost first),
    // then what opens (the outermost first).
    closes.sort_by_key(|c| (c.0, std::cmp::Reverse(c.1)));
    opens.sort_by_key(|o| (o.0, o.1));
    let mut out: Vec<Op> = Vec::with_capacity(ops.len() + closes.iter().map(|c| c.2.len()).sum::<usize>() + opens.len());
    let (mut ci, mut oi) = (0usize, 0usize);
    let old = std::mem::take(ops);
    let n = old.len();
    for (i, op) in old.into_iter().enumerate() {
        while ci < closes.len() && closes[ci].0 == i {
            out.append(&mut closes[ci].2);
            ci += 1;
        }
        while oi < opens.len() && opens[oi].0 == i {
            out.push(opens[oi].2.clone());
            oi += 1;
        }
        out.push(op);
    }
    // What closes at the very end.
    while ci < closes.len() {
        debug_assert!(closes[ci].0 >= n);
        out.append(&mut closes[ci].2);
        ci += 1;
    }
    *ops = out;
}

/// Whether no two of these fills' boxes cover any area together (boxes that only touch are fine).
fn apart(ops: &[Op], ids: &[usize]) -> bool {
    let mut boxes: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(ids.len());
    for &i in ids {
        let Op::Fill { path, .. } = &ops[i] else { return false };
        let b = path.bounding_box();
        boxes.push((b.x0, b.y0, b.x1, b.y1));
    }
    // By left side, then each box against the ones that start before it ends.
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|a, b| boxes[*a].0.total_cmp(&boxes[*b].0));
    for (n, &a) in order.iter().enumerate() {
        for &b in &order[n + 1..] {
            if boxes[b].0 >= boxes[a].2 - LEAST {
                break;
            }
            let (ya, yb) = ((boxes[a].1, boxes[a].3), (boxes[b].1, boxes[b].3));
            if ya.1.min(yb.1) - ya.0.max(yb.0) > LEAST {
                return false;
            }
        }
    }
    true
}

/// The ops that lay the bands under a group's fills (None when none of them share an edge). `fade` says the fills are see-through
/// ones to be made opaque, which the caller does.
fn bands_for(ops: &[Op], fills: &[usize], fade: bool, exact: bool) -> Option<Vec<Op>> {
    // Every piece of every fill, in one list sorted by its line and where it lies on it, so the two sides of an edge are together.
    let mut pieces: Vec<Piece> = Vec::new();
    for (n, i) in fills.iter().enumerate() {
        let Op::Fill { path, .. } = &ops[*i] else { continue };
        collect_pieces(path, n, &mut pieces);
    }
    let order = |a: &Piece, b: &Piece| (a.angle, a.offset).cmp(&(b.angle, b.offset)).then(a.t0.total_cmp(&b.t0));
    if pieces.len() >= 100_000 {
        pieces.par_sort_by(order);
    } else {
        pieces.sort_by(order);
    }
    // Pairs of shapes that meet along an edge: one inside on each side of the same stretch of a line.
    let mut pairs: HashMap<(usize, usize), BezPath> = HashMap::new();
    for line in pieces.chunk_by(|p, q| (p.angle, p.offset) == (q.angle, q.offset)).filter(|l| l.len() > 1) {
        for (x, p) in line.iter().enumerate() {
            for q in &line[x + 1..] {
                if q.t0 >= p.t1 - LEAST {
                    break;
                }
                if p.shape == q.shape || p.inside == q.inside {
                    continue;
                }
                let (lo, hi) = (q.t0.max(p.t0), q.t1.min(p.t1));
                if hi - lo <= LEAST || (exact && ((p.t0 - q.t0).abs() > LEAST || (p.t1 - q.t1).abs() > LEAST)) {
                    continue;
                }
                let (a, b) = (p.at(lo), p.at(hi));
                let key = if p.shape < q.shape { (p.shape, q.shape) } else { (q.shape, p.shape) };
                add_band(pairs.entry(key).or_default(), a, b);
            }
        }
    }
    if pairs.is_empty() {
        return None;
    }
    // The bands, each painted as the lower shape is, in a fixed order. They are cut to the shapes that meet, all as one path (so a
    // shared edge is not an edge of it, and where four shapes meet the corner is whole): a band must not reach out past them into
    // the empty page, where destination-over would fill it in full.
    let mut keys: Vec<_> = pairs.keys().copied().collect();
    keys.sort_unstable();
    let mut members: Vec<usize> = keys.iter().flat_map(|k| [k.0, k.1]).collect();
    members.sort_unstable();
    members.dedup();
    let mut together = BezPath::new();
    for n in members {
        if let Op::Fill { path, .. } = &ops[fills[n]] {
            together.extend(path.iter());
        }
    }
    let mut bands = vec![Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Normal, Compose::DestOver), alpha: 1.0 }, Op::PushLayer { clip: Some(together), blend: BlendMode::default(), alpha: 1.0 }];
    for k in keys {
        let Op::Fill { paint, .. } = &ops[fills[k.0]] else { continue };
        let paint = match (paint, fade) {
            (Paint::Solid(c), true) => Paint::Solid(AlphaColor::<Srgb>::new([c.components[0], c.components[1], c.components[2], 1.0])),
            (p, _) => p.clone(),
        };
        bands.push(Op::Fill { path: pairs.remove(&k).unwrap().into(), rule: Fill::NonZero, paint });
    }
    bands.push(Op::PopLayer);
    bands.push(Op::PopLayer);
    Some(bands)
}

impl Piece {
    /// The point `t` along the line.
    fn at(&self, t: f64) -> Point {
        // The crossing is where the line meets its own normal (-uy, ux) at distance c from the origin.
        Point::new(-self.uy * self.c + self.ux * t, self.ux * self.c + self.uy * t)
    }
}

fn collect_pieces(path: &BezPath, shape: usize, out: &mut Vec<Piece>) {
    // Walk each outline; its signed area says which side its inside is on.
    let mut outline: Vec<Point> = Vec::new();
    let flush = |outline: &mut Vec<Point>, out: &mut Vec<Piece>| {
        if outline.len() >= 3 {
            let area: f64 = outline.iter().zip(outline.iter().cycle().skip(1)).map(|(p, q)| p.x * q.y - q.x * p.y).sum();
            if area.abs() > 1e-9 {
                // A positive sum has the inside on the left of each piece as walked (left of (dx, dy) is (-dy, dx)).
                let inside: i8 = if area > 0.0 { 1 } else { -1 };
                for (p, q) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                    let (mut dx, mut dy) = (q.x - p.x, q.y - p.y);
                    let len = dx.hypot(dy);
                    if len < 1.0 / GRID {
                        continue;
                    }
                    // Turned so it runs one way whichever way the piece was walked, with the inside's side turned with it.
                    let turned = dy < 0.0 || (dy == 0.0 && dx < 0.0);
                    if turned {
                        (dx, dy) = (-dx, -dy);
                    }
                    let (ux, uy) = (dx / len, dy / len);
                    let c = -uy * p.x + ux * p.y;
                    let (ta, tb) = (ux * p.x + uy * p.y, ux * q.x + uy * q.y);
                    out.push(Piece {
                        angle: (uy.atan2(ux) * TURNS).round() as i64,
                        offset: (c * GRID).round() as i64,
                        shape,
                        inside: if turned { -inside } else { inside },
                        t0: ta.min(tb),
                        t1: ta.max(tb),
                        ux,
                        uy,
                        c,
                    });
                }
            }
        }
        outline.clear();
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(&mut outline, out);
                outline.push(p);
            }
            PathEl::LineTo(p) => outline.push(p),
            PathEl::ClosePath => flush(&mut outline, out),
            // Curves are cut by the builder before this; one left over is not a straight piece to match.
            PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
                outline.clear();
                outline.push(p);
            }
        }
    }
    flush(&mut outline, out);
}

/// A thin rectangle along a stretch, a little past its ends.
fn add_band(path: &mut BezPath, a: Point, b: Point) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    if len < 1e-9 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy * REACH, ux * REACH);
    let (a, b) = (Point::new(a.x - ux * OVERRUN, a.y - uy * OVERRUN), Point::new(b.x + ux * OVERRUN, b.y + uy * OVERRUN));
    path.move_to((a.x + nx, a.y + ny));
    path.line_to((b.x + nx, b.y + ny));
    path.line_to((b.x - nx, b.y - ny));
    path.line_to((a.x - nx, a.y - ny));
    path.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, c: [f32; 4]) -> Op {
        let mut p = BezPath::new();
        p.move_to((x0, y0));
        p.line_to((x1, y0));
        p.line_to((x1, y1));
        p.line_to((x0, y1));
        p.close_path();
        Op::Fill { path: p.into(), rule: Fill::NonZero, paint: Paint::Solid(AlphaColor::new(c)) }
    }

    #[test]
    fn two_rects_that_share_an_edge_get_one_band_pair() {
        let mut ops = vec![rect(0.0, 0.0, 10.3, 10.0, [1.0, 0.0, 0.0, 1.0]), rect(10.3, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 1.0])];
        fix(&mut ops, 0, &[]);
        // [push, fill, fill, push(dest-over), push(clip), band, pop, pop, pop]
        assert_eq!(ops.len(), 9, "{ops:?}");
        let Op::Fill { paint: Paint::Solid(c), .. } = &ops[5] else { panic!("{ops:?}") };
        assert_eq!(c.components, [1.0, 0.0, 0.0, 1.0], "the lower shape's colour");
    }

    #[test]
    fn overlapping_apart_translucent_or_same_side_shapes_are_left_alone() {
        // Apart.
        let mut ops = vec![rect(0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 1.0]), rect(12.0, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 1.0])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
        // Touching but see-through.
        let mut ops = vec![rect(0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 1.0]), rect(10.0, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 0.5])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
        // The same rectangle twice (same side of every edge).
        let mut ops = vec![rect(0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 1.0]), rect(0.0, 0.0, 10.0, 10.0, [0.0, 0.0, 1.0, 1.0])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
    }

    #[test]
    fn brush_strokes_are_left_out_of_the_search() {
        let mut ops = vec![rect(0.0, 0.0, 10.3, 10.0, [1.0, 0.0, 0.0, 1.0]), rect(10.3, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 1.0])];
        fix(&mut ops, 0, &[1]);
        assert_eq!(ops.len(), 2);
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 9);
    }

    #[test]
    fn a_big_grid_is_paired_edge_by_edge() {
        // 170 x 170 rectangles: over a hundred thousand pieces, so the sort runs on many threads. Every neighbour pair is a band.
        let n = 170;
        let mut ops = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let (x, y) = (i as f64 * 17.37, j as f64 * 13.61);
                ops.push(rect(x, y, x + 17.37, y + 13.61, [(i % 2) as f32, (j % 2) as f32, 0.5, 1.0]));
            }
        }
        fix(&mut ops, 0, &[]);
        let pairs = 2 * n * (n - 1);
        assert_eq!(ops.len(), 1 + n * n + 2 + pairs + 3);
    }

    #[test]
    fn an_edge_along_only_part_of_a_neighbours_gets_a_band_just_there() {
        // A T: one tall rectangle on the left, two short ones stacked on the right (the second starts where the first ends).
        let mut ops = vec![rect(0.0, 0.0, 10.3, 20.0, [1.0, 0.0, 0.0, 1.0]), rect(10.3, 0.0, 20.0, 9.7, [0.0, 0.0, 1.0, 1.0]), rect(10.3, 9.7, 20.0, 20.0, [0.0, 1.0, 0.0, 1.0])];
        fix(&mut ops, 0, &[]);
        // [push, 3 fills, push(dest-over), push(clip), 3 bands, pop, pop, pop]: the tall one's colour under each short one, and the
        // upper short one's under the lower, along the stretch they share.
        assert_eq!(ops.len(), 1 + 3 + 2 + 3 + 3, "{ops:?}");
        let colours: Vec<[f32; 4]> = ops[6..9].iter().map(|o| if let Op::Fill { paint: Paint::Solid(c), .. } = o { c.components } else { panic!("{o:?}") }).collect();
        assert_eq!(colours, vec![[1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]]);
        // Two shapes that only touch at a corner have no shared stretch.
        let mut ops = vec![rect(0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 1.0]), rect(10.0, 10.0, 20.0, 20.0, [0.0, 0.0, 1.0, 1.0])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
    }

    #[test]
    fn a_slanted_edge_is_matched_whichever_way_each_shape_walks_it() {
        let tri = |pts: [(f64, f64); 3], c: [f32; 4]| {
            let mut p = BezPath::new();
            p.move_to(pts[0]);
            p.line_to(pts[1]);
            p.line_to(pts[2]);
            p.close_path();
            Op::Fill { path: p.into(), rule: Fill::NonZero, paint: Paint::Solid(AlphaColor::new(c)) }
        };
        let mut ops = vec![tri([(0.0, 0.0), (10.3, 0.0), (0.0, 10.3)], [1.0, 0.0, 0.0, 1.0]), tri([(10.3, 0.0), (0.0, 10.3), (10.3, 10.3)], [0.0, 0.0, 1.0, 1.0])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 9, "{ops:?}");
    }

    #[test]
    fn gradients_get_a_band_in_their_own_gradient_and_see_through_ones_do_not() {
        use vello::peniko::{Gradient, ColorStop, ColorStops};
        let grad = |x0: f64, x1: f64, a: f32| {
            let mut p = BezPath::new();
            p.move_to((x0, 0.0));
            p.line_to((x1, 0.0));
            p.line_to((x1, 10.0));
            p.line_to((x0, 10.0));
            p.close_path();
            let stops: Vec<ColorStop> = vec![ColorStop::from((0.0, AlphaColor::<Srgb>::new([1.0, 0.0, 0.0, a]))), ColorStop::from((1.0, AlphaColor::<Srgb>::new([0.0, 0.0, 1.0, a])))];
            let g = Gradient::new_linear(Point::new(x0, 0.0), Point::new(x1, 0.0)).with_stops(ColorStops::from(stops.as_slice()));
            Op::Fill { path: p.into(), rule: Fill::NonZero, paint: Paint::Gradient { gradient: g, transform: None } }
        };
        let mut ops = vec![grad(0.0, 10.3, 1.0), grad(10.3, 20.0, 1.0)];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 9);
        assert!(matches!(&ops[5], Op::Fill { paint: Paint::Gradient { .. }, .. }), "{ops:?}");
        let mut ops = vec![grad(0.0, 10.3, 0.5), grad(10.3, 20.0, 0.5)];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
    }

    #[test]
    fn a_group_is_its_own_picture_and_gets_its_bands_inside() {
        let mut ops = vec![
            Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: 0.5 },
            rect(0.0, 0.0, 10.3, 10.0, [1.0, 0.0, 0.0, 1.0]),
            rect(10.3, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 1.0]),
            Op::PopLayer,
        ];
        fix(&mut ops, 0, &[]);
        // [push(0.5), fill, fill, push(dest-over), push(clip), band, pop, pop, pop]: no wrapper round the group, the bands inside it.
        assert_eq!(ops.len(), 9, "{ops:?}");
        assert!(matches!(ops[3], Op::PushLayer { alpha, .. } if alpha == 1.0) && matches!(ops[8], Op::PopLayer), "{ops:?}");
        assert!(matches!(ops[0], Op::PushLayer { alpha, .. } if alpha == 0.5));
    }

    #[test]
    fn a_run_of_equally_see_through_shapes_that_do_not_overlap_becomes_one_faded_group() {
        let mut ops = vec![rect(0.0, 0.0, 10.3, 10.0, [1.0, 0.0, 0.0, 0.5]), rect(10.3, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 0.5])];
        fix(&mut ops, 0, &[]);
        // [push(0.5), fill, fill, push(dest-over), push(clip), band, pop, pop, pop] and both fills now opaque. (No wrapper of the
        // drawing's own: the faded group is the only thing with bands.)
        assert_eq!(ops.len(), 9, "{ops:?}");
        assert!(matches!(ops[0], Op::PushLayer { alpha, .. } if alpha == 0.5));
        assert!(matches!(&ops[1], Op::Fill { paint: Paint::Solid(c), .. } if c.components[3] == 1.0));
        // Overlapping boxes, or different amounts, are left as they are.
        let mut ops = vec![rect(0.0, 0.0, 12.0, 10.0, [1.0, 0.0, 0.0, 0.5]), rect(10.3, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 0.5])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
        let mut ops = vec![rect(0.0, 0.0, 10.3, 10.0, [1.0, 0.0, 0.0, 0.5]), rect(10.3, 0.0, 20.0, 10.0, [0.0, 0.0, 1.0, 0.4])];
        fix(&mut ops, 0, &[]);
        assert_eq!(ops.len(), 2);
    }
}
