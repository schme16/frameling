//! Brushes made from a selection, on a vector layer (`src/brushes/stamps.ts`, `vectorStampFrom`): the selected shapes become one silhouette,
//! one unit across, that goes along a line in the brush's colour. Held to goldens from today's TypeScript (`goldens/pixelrest3/stamps.json.gz`).

use crate::bezier::{rdp, V};
use crate::js;
use crate::merge::{geom_box, shape_parts, union, Geom, Item};
use crate::shape_util::Env;
use crate::tip::{MAX_CUSTOM_POINTS, MAX_CUSTOM_RINGS, MAX_TILE_POINTS, MAX_TILE_RINGS};
use fl_format::types::Shape;

#[derive(Clone, Debug, PartialEq)]
pub struct VectorStamp {
    /// Each outline as a flat list of x, y.
    pub rings: Vec<Vec<f64>>,
    /// How big it was, longer side, in document pixels.
    pub side: f64,
    /// How many of the selected shapes can't be a stamp (text, particles, symbols) and were left out.
    pub skipped: usize,
}

/// True for the kinds of shape a stamp can be made from.
pub fn stampable(s: &Shape) -> bool {
    matches!(s, Shape::Stroke(_) | Shape::Fill(_) | Shape::Path(_))
}

fn simplify_ring(r: &[V], eps: f64) -> Vec<V> {
    let mut closed = r.to_vec();
    closed.push(r[0]);
    let mut s = rdp(&closed, eps);
    s.pop();
    s
}

/// The silhouette of the shapes as a stamp: every shape joined into one, outlines simplified until they fit the point limit, centred and scaled so
/// the longer side is 1. None when there is nothing to make it from.
pub fn vector_stamp_from(shapes: &[Item], for_tile: bool, env: &mut Env) -> Option<VectorStamp> {
    let (max_points, max_rings, digits) = if for_tile { (MAX_TILE_POINTS, MAX_TILE_RINGS, 10000.0) } else { (MAX_CUSTOM_POINTS, MAX_CUSTOM_RINGS, 1000.0) };
    let use_: Vec<&Item> = shapes.iter().filter(|s| stampable(&s.shape)).collect();
    let skipped = shapes.len() - use_.len();
    let mut geoms: Vec<Geom> = Vec::new();
    for s in &use_ {
        for p in shape_parts(s, env).iter() {
            geoms.push(p.geom.clone());
        }
    }
    if geoms.is_empty() {
        return None;
    }
    let all = if geoms.len() > 1 { union(&geoms[0], &geoms[1..])? } else { geoms[0].clone() };
    if all.is_empty() {
        return None;
    }
    let b = geom_box(&all)?;
    let (w, h) = (b.x1 - b.x0, b.y1 - b.y0);
    let side = w.max(h);
    if !(side > 0.0) {
        return None;
    }
    let (cx, cy) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    let mut rings: Vec<Vec<V>> = Vec::new();
    for poly in &all {
        for ring in poly {
            if ring.len() > 3 {
                rings.push(ring[..ring.len() - 1].iter().map(|p| V { x: (p[0] - cx) / side, y: (p[1] - cy) / side }).collect());
            }
        }
    }
    if rings.is_empty() {
        return None;
    }
    // Simplify, a little more each time, until it is small enough to keep in every line drawn with it.
    let mut eps = if for_tile { 0.0015 } else { 0.004 };
    let mut out = rings.clone();
    for _ in 0..14 {
        out = rings.iter().map(|r| simplify_ring(r, eps)).filter(|r| r.len() >= 3).collect();
        let total: usize = out.iter().map(Vec::len).sum();
        if out.len() <= max_rings && total <= max_points {
            break;
        }
        eps *= 1.5;
        // Too many rings: keep the biggest.
        if out.len() > max_rings {
            out.sort_by(|a, b| b.len().cmp(&a.len()));
            out.truncate(max_rings);
        }
    }
    while out.iter().map(Vec::len).sum::<usize>() > max_points && out.len() > 1 {
        out.pop();
    }
    let flat: Vec<Vec<f64>> = out.iter().map(|r| r.iter().flat_map(|p| [js::round(p.x * digits) / digits, js::round(p.y * digits) / digits]).collect()).collect();
    let points: usize = flat.iter().map(|r| r.len() / 2).sum();
    if flat.is_empty() || points > max_points {
        return None;
    }
    Some(VectorStamp { rings: flat, side, skipped })
}
