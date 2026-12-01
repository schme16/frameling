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
//! Only shared edges are found, by comparing the straight pieces the builder cuts curves into end to end (to a thousandth of a
//! pixel). Where one shape's edge meets the middle of another's (a T), or shapes overlap, or either is see-through or a gradient,
//! nothing is added and the pixel is as it was before.

use std::collections::HashMap;

use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{BlendMode, Compose, Fill, Mix};

use kurbo::{BezPath, PathEl, Point};
use rayon::slice::ParallelSliceMut;

use crate::scene::{Op, Paint};

/// How far each side of a shared edge the band reaches, in pixels: more than the longest a pixel's corner can be from a line
/// through it (the square root of two), less than two so it stays near the line.
const REACH: f64 = 1.3;
/// How far the band runs on past each end of a piece, so the bends of a flattened curve leave no gap.
const OVERRUN: f64 = 0.3;
/// The grid shared points are matched on, in pixels.
const GRID: f64 = 1000.0;

type Key = (i64, i64);

fn snap(p: Point) -> Key {
    ((p.x * GRID).round() as i64, (p.y * GRID).round() as i64)
}

/// A straight piece of one shape's outline, as seen by the shape (which way it runs and which side its inside is on).
struct Piece {
    /// The piece by its end points, the smaller first, so the two sides of an edge land together.
    key: (Key, Key),
    shape: usize,
    /// +1 when the shape's inside is on the left of the piece as walked, -1 on the right.
    inside: i8,
    /// The piece as walked, and whether that is the canonical direction (the smaller end first).
    a: Point,
    b: Point,
    forward: bool,
}

/// Adds a band under the shared edges of the opaque flat fills of ops `start..` (their top level only: fills inside a nested
/// layer are left alone, and so are the brush strokes, which are in `strokes` by op number: a freehand mark does not share an
/// exact edge with another, and 5,000 of them have a million pieces to look through). Nothing changes when no two of them share
/// an edge.
pub fn fix(ops: &mut Vec<Op>, start: usize, strokes: &[usize]) {
    // The fills to look at: opaque, flat colour, straight pieces, not inside a nested layer.
    let mut fills: Vec<(usize, [f32; 4])> = Vec::new();
    let mut depth = 0usize;
    for (i, op) in ops.iter().enumerate().skip(start) {
        match op {
            Op::PushLayer { .. } | Op::PushPassLayer { .. } | Op::PushFx { .. } => depth += 1,
            Op::PopLayer => depth = depth.saturating_sub(1),
            Op::Fill { paint: Paint::Solid(c), .. } if depth == 0 && c.components[3] >= 1.0 && strokes.binary_search(&i).is_err() => fills.push((i, c.components)),
            Op::Fill { .. } | Op::Image { .. } | Op::Tooth { .. } => {}
        }
    }
    if fills.len() < 2 {
        return;
    }
    // Every piece of every fill, in one list sorted by its end points, so the two sides of an edge are next to each other.
    let mut pieces: Vec<Piece> = Vec::new();
    for (n, (i, _)) in fills.iter().enumerate() {
        let Op::Fill { path, .. } = &ops[*i] else { continue };
        collect_pieces(path, n, &mut pieces);
    }
    // A stable sort keeps the pieces of one edge in the order of their shapes.
    if pieces.len() >= 100_000 {
        pieces.par_sort_by_key(|p| p.key);
    } else {
        pieces.sort_by_key(|p| p.key);
    }
    // Pairs of shapes that meet along an edge: one inside on each side of the same piece.
    let mut pairs: HashMap<(usize, usize), BezPath> = HashMap::new();
    for edge in pieces.chunk_by(|p, q| p.key == q.key).filter(|e| e.len() > 1) {
        for (x, p) in edge.iter().enumerate() {
            for q in &edge[x + 1..] {
                if p.shape == q.shape || p.inside * dir(p) == q.inside * dir(q) {
                    continue;
                }
                let (lo, hi) = if p.shape < q.shape { (p.shape, q.shape) } else { (q.shape, p.shape) };
                add_band(pairs.entry((lo, hi)).or_default(), p.a, p.b);
            }
        }
    }
    if pairs.is_empty() {
        return;
    }
    // The bands, each in the colour of the lower shape, in a fixed order. They are cut to the shapes that meet, all as one path
    // (so a shared edge is not an edge of it, and where four shapes meet the corner is whole): a band must not reach out past
    // them into the empty page, where destination-over would fill it in full.
    let mut keys: Vec<_> = pairs.keys().copied().collect();
    keys.sort_unstable();
    let mut members: Vec<usize> = keys.iter().flat_map(|k| [k.0, k.1]).collect();
    members.sort_unstable();
    members.dedup();
    let mut together = BezPath::new();
    for n in members {
        if let Op::Fill { path, .. } = &ops[fills[n].0] {
            together.extend(path.iter());
        }
    }
    let mut bands = vec![Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Normal, Compose::DestOver), alpha: 1.0 }, Op::PushLayer { clip: Some(together), blend: BlendMode::default(), alpha: 1.0 }];
    for k in keys {
        let c = fills[k.0].1;
        bands.push(Op::Fill { path: pairs.remove(&k).unwrap().into(), rule: Fill::NonZero, paint: Paint::Solid(AlphaColor::<Srgb>::new(c)) });
    }
    bands.push(Op::PopLayer);
    bands.push(Op::PopLayer);
    // The drawing is one picture, and the bands go on under it.
    bands.push(Op::PopLayer);
    ops.extend(bands);
    ops.insert(start, Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: 1.0 });
}

/// +1 when the piece is held in its canonical direction, -1 when reversed (so sides can be compared in one frame).
fn dir(p: &Piece) -> i8 {
    if p.forward { 1 } else { -1 }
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
                    let (ka, kb) = (snap(*p), snap(*q));
                    if ka == kb {
                        continue;
                    }
                    let forward = ka < kb;
                    let key = if forward { (ka, kb) } else { (kb, ka) };
                    out.push(Piece { key, shape, inside, a: *p, b: *q, forward });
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

/// A thin rectangle along a piece, a little past its ends.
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
}
