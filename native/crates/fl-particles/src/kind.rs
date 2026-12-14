//! Particles as a kind of shape: its box, how it is moved, that it moves by itself, and how it looks at a frame
//! (`src/particles/kind.ts`). Registered for good with text's, so a drawing that holds an emitter looks right and exports whether
//! or not the Particles feature is on (that only hides the panel and the commands).

use fl_doc::shape_kinds::{ShapeBox, ShapeKind, ShapeKinds};
use fl_doc::symbols::{decompose, transform_matrix};
use fl_geom::matrix::multiply;
use serde_json::Value;

use crate::draw::pose_particles;
use crate::model::emitter_box;

/// `transformPlaced`: a shape that sits by a transform of its own, moved about by the matrix: the transform takes it.
fn transform_placed(s: &Value, m: &fl_doc::symbols::Mat) -> Value {
    let next = multiply(m, &transform_matrix(&s["transform"], (0.0, 0.0)));
    let mut out = s.clone();
    out["transform"] = decompose(&next, (0.0, 0.0));
    out
}

pub fn particles_kind() -> ShapeKind {
    ShapeKind {
        type_name: "particles".into(),
        bounds: Box::new(|s| {
            let b = emitter_box(s, 24.0);
            ShapeBox { x: b.x, y: b.y, w: b.w, h: b.h }
        }),
        transform: Box::new(transform_placed),
        own_box: Some(Box::new(|s| {
            let (b, m) = crate::model::emitter_own_box(s, 24.0);
            Some((ShapeBox { x: b.x, y: b.y, w: b.w, h: b.h }, m))
        })),
        moving: Some(Box::new(|_| true)),
        pose: Some(Box::new(|doc, s, local, env| {
            let sym = if s.get("sprite").and_then(Value::as_str) == Some("symbol") { s.get("symbolId").and_then(Value::as_str).and_then(|id| env.symbol(id)) } else { None };
            let length = sym.as_ref().map_or(1.0, |y| y.length);
            pose_particles(doc, s, local, &|f| sym.as_ref().and_then(|y| (y.at)(f)), length)
        })),
    }
}

/// Puts particles in a registry of shape kinds.
pub fn register(k: &mut ShapeKinds) {
    k.register(particles_kind());
}

/// A poser's kinds with text and particles in them: what the picture, the exports and the onion skins pose a drawing with.
pub fn kinds() -> fl_doc::pose::Kinds {
    let mut k = fl_text::kind::kinds();
    register(&mut k.shapes);
    k
}
