//! Repeats as the plain shapes they are drawn and exported as (`src/core/repeats.ts`, with `src/canvas/repeatMove.ts`): a
//! shape with a `repeat` is followed by its copies, made here when the picture is posed (the same way tipped lines are),
//! so the canvas, onion skin, GIF, video and sprite sheet all see them without knowing. The copies are never stored,
//! can't be clicked and aren't snap targets.
//!
//! The helpers the TypeScript has the renderer register (move a shape about by a matrix, find its middle) are the two
//! functions at the bottom, `move_for_repeat` and `shape_centre`, and are always in place here.

use std::borrow::Cow;

use serde_json::Value;

use fl_format::types::Repeat;
use fl_geom::bezier::v;
use fl_geom::matrix::Matrix;
use fl_geom::repeat::repeat_matrices;

use crate::jv::{self, list, s, with, without};
use crate::shape_geom::{rect_centre, shape_bounds, transform_shape, Pt};
use crate::shape_kinds::ShapeKinds;
use crate::symbols::{is_posed, mul};

/// `canRepeat`: shapes that can carry a repeat: the drawn kinds, text and symbols.
pub fn can_repeat(sh: &Value) -> bool {
    matches!(s(sh, "type"), Some("stroke") | Some("fill") | Some("path") | Some("instance") | Some("text"))
}

fn has_repeat(sh: &Value) -> bool {
    sh.get("repeat").is_some() && jv::has(sh, "repeat") && can_repeat(sh)
}

/// Where the copies of an upright ring turn about: the middle of everything in the shape's group that repeats, or the shape alone.
fn pivot_of(doc: &Value, kinds: &ShapeKinds, sh: &Value, all: &[Value]) -> Pt {
    let group = s(sh, "group").filter(|g| !g.is_empty());
    let Some(group) = group else { return shape_centre(doc, kinds, sh) };
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mates: Vec<&Value> = all.iter().filter(|o| s(o, "group") == Some(group) && has_repeat(o)).collect();
    let pool: Vec<&Value> = if mates.is_empty() { vec![sh] } else { mates };
    for o in pool {
        let b = shape_centre(doc, kinds, o);
        x0 = fl_geom::js::min(x0, b.0);
        y0 = fl_geom::js::min(y0, b.1);
        x1 = fl_geom::js::max(x1, b.0);
        y1 = fl_geom::js::max(y1, b.1);
    }
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

/// `copyAs`: a copy as its own plain shape: a new id, and none of what ties it to the original (group, where it came
/// from, a repeat of its own).
pub fn copy_as(moved: &Value, id: &str) -> Value {
    let copy = with(moved, "id", Value::String(id.to_string()));
    without(&without(&without(&copy, "origin"), "group"), "repeat")
}

/// `repeatCopies`: the copies a shape's repeat makes (not the shape itself), or none. `all` is the shapes it sits among
/// (a ring that stays upright turns about the middle of its group).
pub fn repeat_copies(doc: &Value, kinds: &ShapeKinds, sh: &Value, all: &[Value]) -> Vec<Value> {
    if !has_repeat(sh) {
        return Vec::new();
    }
    let r = &sh["repeat"];
    let pivot = if s(r, "kind") == Some("ring") && r.get("turn") == Some(&Value::Bool(false)) { pivot_of(doc, kinds, sh, all) } else { (0.0, 0.0) };
    let Ok(typed) = serde_json::from_value::<Repeat>(r.clone()) else { return Vec::new() };
    let ms = repeat_matrices(&typed, v(pivot.0, pivot.1));
    let id = s(sh, "id").unwrap_or("");
    (1..ms.len()).map(|i| copy_as(&move_for_repeat(doc, kinds, sh, &ms[i]), &format!("{id}~r{i}"))).collect()
}

/// `withRepeats`, giving the new drawing only when there is one: every shape that repeats followed by its copies. None
/// for a drawing with none (it stays as it is).
pub fn expand_repeats(doc: &Value, kinds: &ShapeKinds, d: &Value) -> Option<Value> {
    if s(d, "kind") != Some("vector") {
        return None;
    }
    let shapes = list(d, "shapes");
    if !shapes.iter().any(has_repeat) {
        return None;
    }
    let mut out: Vec<Value> = Vec::new();
    for sh in shapes {
        out.push(sh.clone());
        if has_repeat(sh) {
            out.extend(repeat_copies(doc, kinds, sh, shapes));
        }
    }
    Some(with(d, "shapes", Value::Array(out)))
}

/// `withRepeats`: the drawing with every shape that repeats followed by its copies. A drawing with none comes back as it is.
pub fn with_repeats<'a>(doc: &Value, kinds: &ShapeKinds, d: &'a Value) -> Cow<'a, Value> {
    match expand_repeats(doc, kinds, d) {
        Some(v) => Cow::Owned(v),
        None => Cow::Borrowed(d),
    }
}

/// `drawingRepeats`: true when the drawing has a shape that repeats.
pub fn drawing_repeats(d: Option<&Value>) -> bool {
    d.is_some_and(|d| s(d, "kind") == Some("vector") && list(d, "shapes").iter().any(has_repeat))
}

// ---------------------------------------------------------------- src/canvas/repeatMove.ts

/// `moveForRepeat`: the shape moved about by a matrix (same id); a symbol already posed for the frame moves its drawn
/// matrix too.
pub fn move_for_repeat(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix) -> Value {
    let t = transform_shape(doc, kinds, sh, m);
    if !is_posed(sh) {
        return t;
    }
    let posed = &sh["posed"];
    let matrix = mul(m, &jv::mat_of(posed.get("matrix")).unwrap_or([f64::NAN; 6]));
    with(&t, "posed", with(posed, "matrix", jv::mat_value(&matrix)))
}

/// `shapeCentre`: the middle of the shape's box.
pub fn shape_centre(doc: &Value, kinds: &ShapeKinds, sh: &Value) -> Pt {
    rect_centre(&shape_bounds(doc, kinds, sh))
}
