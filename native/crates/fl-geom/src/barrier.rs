//! Turns a drawing's vector shapes into the polygons that act as walls for the paint bucket (`src/geometry/barrier.ts`).
//!
//! - Brush strokes: the same outline the renderer paints, flattened the same way. That outline (perfect-freehand's) is
//!   not made here: it comes in as a function, so this file stays free of the brush.
//! - Path shapes: their stroke, at its real width. A path with a fill but no stroke still has a visible edge, so it gets
//!   a thin wall, and its inside stays open to be filled.
//! - Existing fills: a thin wall along their edge, except the ones that cover the click (`fills_around`), or every fill
//!   when `include_fills` says so.

use crate::hit::{flatten_sub_path, paths_bounds, point_in_paths};
use crate::js::{hypot, max, min};
use crate::raster::{FillRule, ring_area2};
use fl_format::types::{Points, Shape, StrokeShape, SubPath};

/// Gives a stroke's brush outline: perfect-freehand's points, as the renderer's `strokeOutlineWhole` returns them.
pub type OutlineFn<'a> = &'a dyn Fn(&StrokeShape) -> Vec<[f64; 2]>;

/// One shape's walls.
#[derive(Debug, Clone, PartialEq)]
pub struct BarrierPart {
    /// Flat document-coordinate rings that make up one shape.
    pub rings: Vec<Vec<f64>>,
    /// How the rings overlap.
    pub rule: FillRule,
}

/// What [`shapes_to_barrier`] is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BarrierOptions {
    /// Width of the wall for edges that have no stroke of their own, in document pixels.
    pub thin_width: f64,
    /// Treat every fill's edges as thin walls.
    pub include_fills: bool,
    /// Treat fills' edges as thin walls, except the fills that cover this point (the click).
    pub fills_around: Option<(f64, f64)>,
    /// Brush lines up to a few times `thin_width` wide get a centre line of that width added, so they do not drop out of a
    /// coarse mask.
    pub floor_strokes: bool,
}

/// Flattens perfect-freehand's outline the way `outlinePath` paints it (quadratic curves through the midpoints).
pub fn flatten_outline(points: &[[f64; 2]]) -> Vec<f64> {
    let n = points.len();
    let mut out: Vec<f64> = Vec::new();
    if n < 2 {
        return out;
    }
    if n < 4 {
        for p in points {
            out.push(p[0]);
            out.push(p[1]);
        }
        return out;
    }
    let mut cx = points[0][0];
    let mut cy = points[0][1];
    out.push(cx);
    out.push(cy);
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        let ex = (a[0] + b[0]) / 2.0;
        let ey = (a[1] + b[1]) / 2.0;
        let k = max(1.0, min(6.0, (hypot(ex - cx, ey - cy) / 4.0).ceil())) as i32;
        for j in 1..=k {
            let t = j as f64 / k as f64;
            let mt = 1.0 - t;
            out.push(mt * mt * cx + 2.0 * mt * t * a[0] + t * t * ex);
            out.push(mt * mt * cy + 2.0 * mt * t * a[1] + t * t * ey);
        }
        cx = ex;
        cy = ey;
    }
    out
}

fn circle(x: f64, y: f64, r: f64) -> Vec<f64> {
    let n = max(8.0, min(24.0, (r * 2.0).ceil())) as usize;
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let a = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
        out.push(x + a.cos() * r);
        out.push(y + a.sin() * r);
    }
    out
}

/// Every ring turned the same way, so a nonzero fill unions them instead of cancelling overlaps.
fn positive(ring: Vec<f64>) -> Vec<f64> {
    if ring_area2(&ring) >= 0.0 {
        return ring;
    }
    let mut out = Vec::with_capacity(ring.len());
    for i in (0..ring.len() >> 1).rev() {
        out.push(ring[2 * i]);
        out.push(ring[2 * i + 1]);
    }
    out
}

/// A polyline of `width` as rectangles per segment plus round joins, to be filled nonzero.
pub fn thick_polyline(ring: &[f64], closed: bool, width: f64) -> Vec<Vec<f64>> {
    let n = ring.len() >> 1;
    let mut rings: Vec<Vec<f64>> = Vec::new();
    let r = width / 2.0;
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let x0 = ring[2 * i];
        let y0 = ring[2 * i + 1];
        let j = (i + 1) % n;
        let x1 = ring[2 * j];
        let y1 = ring[2 * j + 1];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let l = hypot(dx, dy);
        if l < 1e-9 {
            continue;
        }
        let nx = (-dy / l) * r;
        let ny = (dx / l) * r;
        rings.push(positive(vec![x0 + nx, y0 + ny, x1 + nx, y1 + ny, x1 - nx, y1 - ny, x0 - nx, y0 - ny]));
    }
    // Round joins and caps only matter once the line is wide enough to show a notch.
    if width > 2.5 {
        for i in 0..n {
            rings.push(positive(circle(ring[2 * i], ring[2 * i + 1], r)));
        }
    }
    rings
}

fn path_walls(paths: &[SubPath], width: f64, out: &mut Vec<BarrierPart>) {
    let mut rings: Vec<Vec<f64>> = Vec::new();
    for sp in paths {
        let flat = flatten_sub_path(sp);
        if flat.len() >= 4 {
            rings.extend(thick_polyline(&flat, sp.closed, width));
        }
    }
    if !rings.is_empty() {
        out.push(BarrierPart { rings, rule: FillRule::NonZero });
    }
}

/// Whether a fill covers a point, the way it is painted (even-odd).
fn fill_covers(paths: &[SubPath], x: f64, y: f64) -> bool {
    let Some(b) = paths_bounds(paths) else { return false };
    if x < b.x0 || x > b.x1 || y < b.y0 || y > b.y1 {
        return false;
    }
    point_in_paths(paths, x, y)
}

/// The centre line of a stroke, as a flat ring of its points.
fn stroke_centre(s: &StrokeShape) -> Vec<f64> {
    match &s.points {
        Points::Objects(p) => p.iter().flat_map(|q| [q.x, q.y]).collect(),
        Points::Packed(v) => v.chunks_exact(3).flat_map(|q| [q[0], q[1]]).collect(),
    }
}

/// The walls of every shape that matters to the bucket. `outline` gives a stroke's brush outline.
pub fn shapes_to_barrier(shapes: &[Shape], opts: &BarrierOptions, outline: OutlineFn) -> Vec<BarrierPart> {
    let mut out: Vec<BarrierPart> = Vec::new();
    for s in shapes {
        match s {
            Shape::Stroke(s) => {
                if s.opacity <= 0.0 {
                    continue;
                }
                let flat = flatten_outline(&outline(s));
                if flat.len() >= 6 {
                    out.push(BarrierPart { rings: vec![flat], rule: FillRule::NonZero });
                }
                if opts.floor_strokes && s.brush.size < 4.0 * opts.thin_width {
                    let centre = stroke_centre(s);
                    if !centre.is_empty() {
                        // The renderer paints the line at its real width, so this only keeps the wall from vanishing in the mask.
                        let rings = thick_polyline(&centre, false, opts.thin_width);
                        if !rings.is_empty() {
                            out.push(BarrierPart { rings, rule: FillRule::NonZero });
                        }
                    }
                }
            }
            Shape::Path(s) => {
                if s.opacity <= 0.0 {
                    continue;
                }
                if let Some(st) = &s.stroke {
                    path_walls(&s.paths, max(st.width, opts.thin_width), &mut out);
                } else if s.fill.as_deref().is_some_and(|f| !f.is_empty()) {
                    path_walls(&s.paths, opts.thin_width, &mut out);
                }
            }
            Shape::Fill(s) => {
                if s.opacity <= 0.0 {
                    continue;
                }
                if opts.include_fills || opts.fills_around.is_some_and(|(x, y)| !fill_covers(&s.paths, x, y)) {
                    path_walls(&s.paths, opts.thin_width, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}
