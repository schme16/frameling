//! A brush stroke as a shape with a few smooth points, so it can be reshaped with Edit points (`src/geometry/strokeToPath.ts`).
//! The stroke's own outline is fitted with cubic curves; the Smoothness chosen is how far the curves may stray from it.
//!
//! The outline, the midpoint spline sampler and the closed-loop curve fitter come from other ports (`strokeOutlineWhole`
//! in `src/core/render.ts`, `sampleMidpointSpline` and `fitClosed` in `src/export/curve-fit.ts`), so they are handed in.

use crate::bezier::path_point;
use crate::js;
use crate::merge::{item, Item};
use crate::shape_util::*;
use fl_format::types::{PathPoint, PathShape, Points, Shape, StrokeShape, SubPath, Vec2};
use std::collections::HashSet;

/// A point as `[x, y]`.
pub type Pt = [f64; 2];
/// A cubic: start, first handle, second handle, end.
pub type Cubic = [Pt; 4];

/// The curve-fitting pieces from `src/export/curve-fit.ts`.
pub struct CurveFit<'a> {
    /// `sampleMidpointSpline(outline, step)`.
    pub sample_midpoint_spline: &'a dyn Fn(&[Pt], f64) -> Vec<Pt>,
    /// `fitClosed(points, tolerance)`.
    pub fit_closed: &'a dyn Fn(&[Pt], f64) -> Vec<Cubic>,
}

/// The smoothest setting is this fraction of the brush width: past that a line stops looking like the one drawn.
const MAX_STRAY: f64 = 0.35;
/// The least a curve may stray, so even "closest" has a handful of points to work with rather than hundreds.
const MIN_STRAY: f64 = 0.05;

/// How far (document pixels) the curves may stray from the drawn outline, for a Smoothness from 0 (closest) to 1 (smoothest).
pub fn stray_for(smoothness: f64, brush_size: f64) -> f64 {
    let s = js::max(0.0, js::min(1.0, if smoothness.is_finite() { smoothness } else { 0.0 }));
    js::max(MIN_STRAY, brush_size * MAX_STRAY * s * s)
}

/// Cubics to path points: each point keeps the curve that arrives at it, and the first holds the one that closes the loop.
fn points_of(c: &[Cubic]) -> Vec<PathPoint> {
    let n = c.len();
    c.iter()
        .enumerate()
        .map(|(k, cu)| {
            let prev = &c[(k + n - 1) % n];
            let mut p = path_point(cu[0][0], cu[0][1]);
            p.c1 = Some(Vec2 { x: prev[1][0], y: prev[1][1], rest: Default::default() });
            p.c2 = Some(Vec2 { x: prev[2][0], y: prev[2][1], rest: Default::default() });
            p
        })
        .collect()
}

/// The stroke as a filled shape with curves, keeping its id, lineage, group, colour and see-through. None when the
/// outline is too small to fit. A short stroke or a dot comes out as the few points it needs.
pub fn stroke_to_path(s: &StrokeShape, smoothness: f64, env: &Env, fit: &CurveFit) -> Option<PathShape> {
    let outline = (env.outline)(s);
    if outline.len() < 4 {
        return None;
    }
    let sampled = (fit.sample_midpoint_spline)(&outline, 0.75);
    let cubics = (fit.fit_closed)(&sampled, stray_for(smoothness, s.brush.size));
    if cubics.len() < 2 {
        return None;
    }
    let sp: SubPath = crate::bezier::sub_path(points_of(&cubics), true);
    let mut out = crate::line_style::new_path(s.id.clone(), vec![sp], Some(s.color.clone()), None, s.opacity);
    if truthy_str(s.origin.as_deref()) {
        out.origin = s.origin.clone();
    }
    if truthy_str(s.group.as_deref()) {
        out.group = s.group.clone();
    }
    if let Some(e) = &s.ext {
        out.ext = Some(e.clone());
    }
    if s.effects.as_ref().is_some_and(|e| !e.is_empty()) {
        out.effects = clone_effects(s.effects.as_ref());
    }
    Some(out)
}

/// How many points a shape has to edit.
pub fn point_count(s: &Shape) -> usize {
    match s {
        Shape::Path(p) => p.paths.iter().map(|sp| crate::bezier::sp_points(sp).len()).sum(),
        Shape::Stroke(st) => match &st.points {
            Points::Objects(p) => p.len(),
            Points::Packed(_) => 0,
        },
        _ => 0,
    }
}

/// The shapes with every brush stroke among `ids` turned into a curve shape; the rest as they were. `changed` says how many were.
pub fn turn_strokes(shapes: &[Item], ids: &HashSet<String>, smoothness: f64, env: &Env, fit: &CurveFit) -> (Vec<Item>, usize) {
    let mut changed = 0;
    let out = shapes
        .iter()
        .map(|s| {
            let Shape::Stroke(st) = &s.shape else { return s.clone() };
            if !ids.contains(&st.id) {
                return s.clone();
            }
            match stroke_to_path(st, smoothness, env, fit) {
                None => s.clone(),
                Some(p) => {
                    changed += 1;
                    item(Shape::Path(p))
                }
            }
        })
        .collect();
    (out, changed)
}
