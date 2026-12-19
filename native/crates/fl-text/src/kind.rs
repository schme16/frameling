//! Text as a kind of shape: its box, how it is moved, whether it moves by itself and how it looks at a frame (`src/text/kind.ts`).
//! Registered for good, so a drawing that holds text looks right and exports whether or not the Text feature is on.

use fl_doc::shape_kinds::{ShapeBox, ShapeKind, ShapeKinds};
use fl_doc::symbols::{decompose, transform_matrix};
use fl_geom::matrix::multiply;
use serde_json::Value;

use crate::anim::is_animated;
use crate::draw::bounds;

/// `transformPlaced`: a shape that sits by a transform of its own, moved about by the matrix: the transform takes it.
fn transform_placed(s: &Value, m: &fl_doc::symbols::Mat) -> Value {
    let next = multiply(m, &transform_matrix(&s["transform"], (0.0, 0.0)));
    let mut out = s.clone();
    out["transform"] = decompose(&next, (0.0, 0.0));
    out
}

pub fn text_kind() -> ShapeKind {
    ShapeKind {
        type_name: "text".into(),
        bounds: Box::new(|s| {
            let b = bounds(s);
            ShapeBox { x: b.x, y: b.y, w: b.w, h: b.h }
        }),
        transform: Box::new(transform_placed),
        own_box: Some(Box::new(|s| {
            let b = crate::draw::prepared(s).layout.bbox;
            Some((ShapeBox { x: b.x, y: b.y, w: b.w, h: b.h }, crate::draw::text_matrix(s)))
        })),
        moving: Some(Box::new(is_animated)),
        pose: Some(Box::new(|_doc, s, local, _env| {
            if !is_animated(s) {
                return s.clone();
            }
            let mut out = s.clone();
            out["posedFrame"] = fl_doc::jv::num(local);
            out
        })),
    }
}

/// Puts text in a registry of shape kinds.
pub fn register(k: &mut ShapeKinds) {
    k.register(text_kind());
}

/// A poser's kinds with text in them: what the picture, the exports and the onion skins pose a drawing with.
pub fn kinds() -> fl_doc::pose::Kinds {
    let mut k = fl_doc::pose::Kinds::new();
    register(&mut k.shapes);
    k
}
