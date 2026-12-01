//! "Other shapes" as snap targets (`src/canvas/snapShapes.ts`): the edges, the middle and the corner points of every other
//! shape on the visible vector layers, and their boxes for equal gaps.

use super::Rect;
use fl_doc::doc::layers;
use fl_doc::jv::{self, list, s};
use fl_doc::pose::shown_drawing;
use fl_doc::shape_geom::shape_bounds;
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::Value;
use std::collections::HashSet;

/// Most shapes looked at, so a crowded drawing never makes dragging sluggish.
pub const MAX_SNAP_SHAPES: usize = 300;

/// Lines at the edges and middle of shapes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapeLines {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

/// Every shape on the visible vector layers at `frame` (bones layers have no shapes to snap to), or on one layer only
/// (`visibleShapes`). `each` says whether to go on; a shape is only borrowed, so a big drawing is not copied.
pub fn each_visible_shape(doc: &Value, frame: f64, only_layer: Option<&str>, mut each: impl FnMut(&Value) -> bool) {
    let only = only_layer.filter(|l| !l.is_empty());
    for l in layers(doc) {
        if s(l, "kind") != Some("vector") || !jv::has(l, "visible") || jv::has(l, "rig") {
            continue;
        }
        if only.is_some() && s(l, "id") != only {
            continue;
        }
        let Some(d) = shown_drawing(doc, l, frame) else { continue };
        if s(&d, "kind") != Some("vector") {
            continue;
        }
        for sh in list(&d, "shapes") {
            if !each(sh) {
                return;
            }
        }
    }
}

fn r2(v: f64) -> f64 {
    fl_geom::js::round(v * 100.0) / 100.0
}

/// A number as a `Set` key (zero is one value whichever way it is signed).
fn key(v: f64) -> u64 {
    if v == 0.0 { 0 } else if v.is_nan() { f64::NAN.to_bits() } else { v.to_bits() }
}

fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

/// What the other shapes offer: lines and boxes.
#[derive(Debug, Clone, Default)]
pub struct OtherShapes {
    pub lines: ShapeLines,
    pub boxes: Vec<Rect>,
}

/// What the other shapes offer, kept in step with `shapeLines` and `shapeBoxes` (shapes in `exclude` are skipped).
/// `only_layer` limits it to one layer (None: every visible vector layer).
pub fn other_shapes(doc: &Value, kinds: &ShapeKinds, frame: f64, exclude: &[String], only_layer: Option<&str>) -> OtherShapes {
    let skip: HashSet<&str> = exclude.iter().map(String::as_str).collect();
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    let mut seen_x: HashSet<u64> = HashSet::new();
    let mut seen_y: HashSet<u64> = HashSet::new();
    let mut boxes: Vec<Rect> = Vec::new();
    let mut n = 0usize;
    let mut add = |xs: &mut Vec<f64>, ys: &mut Vec<f64>, x: f64, y: f64| {
        if seen_x.insert(key(x)) {
            xs.push(x);
        }
        if seen_y.insert(key(y)) {
            ys.push(y);
        }
    };
    each_visible_shape(doc, frame, only_layer, |sh| {
        if skip.contains(s(sh, "id").unwrap_or("")) {
            return true;
        }
        // The lines look at the first few shapes whatever they are; the boxes at the first few that have a size.
        n += 1;
        let for_lines = n <= MAX_SNAP_SHAPES;
        let for_boxes = boxes.len() < MAX_SNAP_SHAPES;
        if !for_lines && !for_boxes {
            return false;
        }
        let b = shape_bounds(doc, kinds, sh);
        if !(truthy(b.w) || truthy(b.h)) {
            return true;
        }
        if for_lines {
            for (x, y) in [(b.x, b.y), (b.x + b.w / 2.0, b.y + b.h / 2.0), (b.x + b.w, b.y + b.h)] {
                add(&mut xs, &mut ys, r2(x), r2(y));
            }
            if s(sh, "type") == Some("path") {
                for sp in list(sh, "paths") {
                    for p in list(sp, "points") {
                        add(&mut xs, &mut ys, r2(jv::f(p, "x")), r2(jv::f(p, "y")));
                    }
                }
            }
        }
        if for_boxes {
            boxes.push(b);
        }
        true
    });
    OtherShapes { lines: ShapeLines { x: xs, y: ys }, boxes }
}
