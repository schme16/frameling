//! Is a point on a shape (`hitShape`, `topShapeAt`, `src/canvas/geometry.ts`), for the eraser that takes whole lines and for picking
//! shapes with the selection tools. Brush strokes, fills and paths are hit on their line or their ground; a symbol on its box (turned
//! with it), an emitter on its box, and text on its box (see `kinds.rs`).

use fl_format::types::{Shape, SubPath};
use fl_geom::hit::flatten_sub_path;
use fl_geom::outline::{stroke_outline, stroke_point_list};

type Ring = Vec<[f64; 2]>;

fn ring_of(sp: &SubPath) -> Ring {
    flatten_sub_path(sp).chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 != 0.0 { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// Distance from a point to a polyline (or to the closed loop of it).
pub fn dist_to_polyline(pts: &[[f64; 2]], x: f64, y: f64, closed: bool) -> f64 {
    let n = pts.len();
    match n {
        0 => return f64::INFINITY,
        1 => return (x - pts[0][0]).hypot(y - pts[0][1]),
        _ => {}
    }
    let last = if closed { n } else { n - 1 };
    (0..last).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        dist_to_segment(x, y, a[0], a[1], b[0], b[1])
    }).fold(f64::INFINITY, f64::min)
}

/// Even-odd containment across any number of rings (so holes work).
pub fn point_in_rings(rings: &[&[[f64; 2]]], x: f64, y: f64) -> bool {
    let mut inside = false;
    for ring in rings {
        let n = ring.len();
        let mut j = n.wrapping_sub(1);
        for i in 0..n {
            let (a, b) = (ring[i], ring[j]);
            if (a[1] > y) != (b[1] > y) && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

fn bounds(pts: &[[f64; 2]]) -> Option<(f64, f64, f64, f64)> {
    let first = pts.first()?;
    Some(pts.iter().fold((first[0], first[1], first[0], first[1]), |b, p| (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]))))
}

/// Is the point on the shape? `tol` is how far off still counts, in document pixels. Unfilled outlines only hit on their line.
pub fn hit_shape(s: &Shape, x: f64, y: f64, tol: f64) -> bool {
    match s {
        Shape::Stroke(st) => {
            let o = stroke_outline(st);
            let pts: Ring = stroke_point_list(&st.points).iter().map(|p| [p.x, p.y]).collect();
            let b = bounds(&o).or_else(|| bounds(&pts).map(|b| (b.0 - st.brush.size / 2.0, b.1 - st.brush.size / 2.0, b.2 + st.brush.size / 2.0, b.3 + st.brush.size / 2.0)));
            let Some(b) = b else { return false };
            if !(x >= b.0 - tol && x <= b.2 + tol && y >= b.1 - tol && y <= b.3 + tol) {
                return false;
            }
            if o.len() > 2 && point_in_rings(&[&o], x, y) {
                return true;
            }
            if !o.is_empty() {
                return dist_to_polyline(&o, x, y, true) <= tol;
            }
            dist_to_polyline(&pts, x, y, false) <= tol + st.brush.size / 2.0
        }
        Shape::Fill(f) => hit_rings(&f.paths, true, 0.0, x, y, tol),
        Shape::Path(p) => hit_rings(&p.paths, p.fill.is_some(), p.stroke.as_ref().map_or(0.0, |s| s.width / 2.0), x, y, tol),
        _ => false,
    }
}

fn hit_rings(paths: &[SubPath], filled: bool, half: f64, x: f64, y: f64, tol: f64) -> bool {
    let rings: Vec<(Ring, bool)> = paths.iter().map(|p| (ring_of(p), p.closed)).collect();
    let all: Ring = rings.iter().flat_map(|r| r.0.iter().copied()).collect();
    let Some(b) = bounds(&all) else { return false };
    let g = half + tol;
    if !(x >= b.0 - g && x <= b.2 + g && y >= b.1 - g && y <= b.3 + g) {
        return false;
    }
    if filled {
        let refs: Vec<&[[f64; 2]]> = rings.iter().map(|r| r.0.as_slice()).collect();
        if point_in_rings(&refs, x, y) {
            return true;
        }
    }
    rings.iter().any(|(pts, closed)| dist_to_polyline(pts, x, y, *closed) <= g)
}

// ---------------------------------------------------------------- the whole drawing

use fl_doc::jv::{f, s as sv};
use fl_doc::shape_geom::{inflate_rect, instance_bounds, shape_bounds, symbol_bounds};
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use fl_doc::symbols::{apply_mat, invert, origin_of, symbol_content, transform_matrix};
use serde_json::Value;
use std::cell::OnceCell;

fn contains(r: &ShapeBox, x: f64, y: f64) -> bool {
    x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
}

/// `hitInstance`: a symbol is hit on the box round what it holds, turned and scaled as it is.
fn hit_instance(doc: &Value, kinds: &ShapeKinds, sh: &Value, x: f64, y: f64, tol: f64) -> bool {
    let sid = sv(sh, "symbolId").unwrap_or("");
    let (c, r) = (symbol_content(doc, sid), symbol_bounds(doc, kinds, sid));
    let (Some(c), Some(r)) = (c, r) else { return contains(&inflate_rect(&instance_bounds(doc, kinds, sh), tol), x, y) };
    let m = transform_matrix(&sh["transform"], origin_of(c.def));
    let p = apply_mat(&invert(&m), x, y);
    let t = &sh["transform"];
    let k = 1e-6f64.max(f(t, "scaleX").abs().min(f(t, "scaleY").abs()));
    contains(&inflate_rect(&r, tol / k), p.0, p.1)
}

/// A box that holds the shape, cheap to make (a stroke's outline is worked out only for the few a click is near, not for every one of
/// thousands): the points, with the line's width all round. The exact test is the shape's own.
fn rough_box(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> ShapeBox {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut take = |p: &Value| {
        if let (Some(x), Some(y)) = (p.get("x").and_then(Value::as_f64), p.get("y").and_then(Value::as_f64)) {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    };
    let grow = match sv(sh, "type") {
        Some("stroke") => {
            sh["points"].as_array().into_iter().flatten().for_each(&mut take);
            let b = &sh["brush"];
            f(b, "size") * 1.5 + b["tip"]["size"].as_f64().unwrap_or(0.0) + 2.0
        }
        Some("fill" | "path") => {
            for sp in sh["paths"].as_array().into_iter().flatten() {
                for p in sp["points"].as_array().into_iter().flatten() {
                    take(p);
                    take(&p["c1"]);
                    take(&p["c2"]);
                }
            }
            sh["stroke"]["width"].as_f64().unwrap_or(0.0) * 1.5 + 2.0
        }
        _ => return shape_bounds(doc, kinds, sh),
    };
    if x0 > x1 {
        return shape_bounds(doc, kinds, sh);
    }
    ShapeBox { x: x0 - grow, y: y0 - grow, w: x1 - x0 + grow * 2.0, h: y1 - y0 + grow * 2.0 }
}

/// The shapes of one drawing, back to front, with the box of each worked out once, for the clicks, hovers and boxes of the selection tools.
pub struct HitIndex {
    boxes: Vec<ShapeBox>,
    typed: Vec<OnceCell<Option<Shape>>>,
}

impl HitIndex {
    pub fn new(doc: &Value, kinds: &ShapeKinds, shapes: &[Value]) -> HitIndex {
        HitIndex { boxes: shapes.iter().map(|s| rough_box(doc, kinds, s)).collect(), typed: shapes.iter().map(|_| OnceCell::new()).collect() }
    }

    /// A box that holds shape `i` (not its exact one), to rule shapes out before the exact test.
    pub fn rough(&self, i: usize) -> ShapeBox {
        self.boxes[i]
    }

    /// Is the point on shape `i`? `tol` is how far off still counts, in document pixels (screen pixels over the zoom).
    pub fn hit(&self, shapes: &[Value], doc: &Value, kinds: &ShapeKinds, i: usize, x: f64, y: f64, tol: f64) -> bool {
        if !contains(&inflate_rect(&self.boxes[i], tol), x, y) {
            return false;
        }
        let sh = &shapes[i];
        match sv(sh, "type") {
            Some("instance") => hit_instance(doc, kinds, sh, x, y, tol),
            Some("stroke" | "fill" | "path") => self.typed[i].get_or_init(|| serde_json::from_value(sh.clone()).ok()).as_ref().is_some_and(|t| hit_shape(t, x, y, tol)),
            // An emitter (and text, by its box) is hit anywhere in its box.
            _ => kinds.kind_of(sh).is_some(),
        }
    }

    /// The topmost shape under a point (shapes are listed back to front).
    pub fn top_at(&self, shapes: &[Value], doc: &Value, kinds: &ShapeKinds, x: f64, y: f64, tol: f64) -> Option<usize> {
        (0..shapes.len()).rev().find(|&i| self.hit(shapes, doc, kinds, i, x, y, tol))
    }
}
