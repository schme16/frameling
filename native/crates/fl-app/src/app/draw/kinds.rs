//! The kinds of shape beyond the drawing basics, as the tools know them (`src/particles/kind.ts`, `src/text/kind.ts`): the box each
//! takes up and how it is moved about. An emitter is a box round its centre; text is `fl-text`'s: its true box, from the layout.

use fl_doc::jv::f;
use fl_doc::shape_kinds::{ShapeBox, ShapeKind, ShapeKinds};
use fl_doc::symbols::{apply_mat, decompose, transform_matrix, Mat};
use fl_geom::matrix::multiply;
use serde_json::Value;

/// `emitterBox`: the box round an emitter, never smaller than `min` across.
fn emitter_box(s: &Value) -> ShapeBox {
    let min = 24.0;
    let m: Mat = transform_matrix(&s["transform"], (0.0, 0.0));
    let width = if s.get("emitter").and_then(Value::as_str) == Some("point") { 0.0 } else { f(s, "width") };
    let height = if s.get("emitter").and_then(Value::as_str) == Some("area") { f(s, "height") } else { 0.0 };
    let (hw, hh) = (f64::max(min, width) / 2.0, f64::max(min, height) / 2.0);
    let pts = [(-hw, -hh), (hw, -hh), (-hw, hh), (hw, hh)].map(|(x, y)| apply_mat(&m, x, y));
    box_of(&pts)
}

fn box_of(pts: &[(f64, f64)]) -> ShapeBox {
    let (x0, y0) = pts.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let (x1, y1) = pts.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    ShapeBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/// `transformPlaced`: a shape that sits by a transform of its own, moved about by the matrix: the transform takes it.
fn transform_placed(s: &Value, m: &Mat) -> Value {
    let next = multiply(m, &transform_matrix(&s["transform"], (0.0, 0.0)));
    let mut out = s.clone();
    out["transform"] = decompose(&next, (0.0, 0.0));
    out
}

pub fn kinds() -> ShapeKinds {
    let mut k = ShapeKinds::new();
    k.register(ShapeKind { type_name: "particles".into(), bounds: Box::new(emitter_box), transform: Box::new(transform_placed), moving: Some(Box::new(|_| true)), pose: None });
    fl_text::kind::register(&mut k);
    k
}
