//! Lines that draw themselves between two keys: the trims of the shapes on one key blend into those on the next (the same
//! shape, found by its `origin`), at the eased progress the key's tween gives (`src/core/trimTween.ts`). Pure.
//!
//! A shape on only one of the two keys, or a key whose neighbour has no such shape, just holds its own trim.

use std::collections::HashMap;

use serde_json::Value;

use fl_format::types::Trim;
use fl_geom::trim::{lerp_trim, same_trim};

use crate::jv::{self, list, s, with, without};

/// A trim read from a value (None when there is none, or it is not one).
fn trim_value(v: Option<&Value>) -> Option<Trim> {
    v.filter(|v| jv::truthy(Some(v))).and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// `trimOf`: the trim a shape carries, if it can carry one (brush lines and path outlines).
pub fn trim_of(sh: &Value) -> Option<&Value> {
    match s(sh, "type") {
        Some("stroke") => sh.get("trim"),
        Some("path") => sh.get("stroke").and_then(|st| st.get("trim")),
        _ => None,
    }
    .filter(|t| jv::truthy(Some(t)))
}

/// `canTrim`: can this shape's line be trimmed? A path needs an outline; a brush line always has one.
pub fn can_trim(sh: &Value) -> bool {
    s(sh, "type") == Some("stroke") || (s(sh, "type") == Some("path") && jv::has(sh, "stroke"))
}

/// `withTrim`: the shape with another trim (taken off when it is the whole line). Gives the same shape when nothing changes.
pub fn with_trim(sh: &Value, trim: Option<&Trim>) -> Value {
    let put = |holder: &Value| -> Value {
        let bare = without(holder, "trim");
        match trim {
            Some(t) => with(&bare, "trim", serde_json::to_value(t).unwrap_or(Value::Null)),
            None => bare,
        }
    };
    if s(sh, "type") == Some("stroke") {
        if same_trim(trim_value(sh.get("trim")).as_ref(), trim) {
            return sh.clone();
        }
        return put(sh);
    }
    if s(sh, "type") == Some("path") {
        if let Some(st) = sh.get("stroke").filter(|st| jv::truthy(Some(st))) {
            if same_trim(trim_value(st.get("trim")).as_ref(), trim) {
                return sh.clone();
            }
            return with(sh, "stroke", put(st));
        }
    }
    sh.clone()
}

/// `shapeLine`: the key a shape is followed by from drawing key to drawing key.
pub fn shape_line(sh: &Value) -> &str {
    match s(sh, "origin") {
        Some(o) => o,
        None => s(sh, "id").unwrap_or(""),
    }
}

/// `hasTrim`: does any shape on this drawing carry a trim?
pub fn has_trim(d: &Value) -> bool {
    list(d, "shapes").iter().any(|sh| trim_of(sh).is_some())
}

/// `trimmedBetween`: the drawing `d` as it is `t` of the way to `to` (t already eased), with each trimmed line blended with
/// its partner on `to`. None when nothing changes, so the caller keeps the key's own drawing.
pub fn trimmed_between(d: &Value, to: &Value, t: f64) -> Option<Value> {
    if !has_trim(d) && !has_trim(to) {
        return None;
    }
    let mut partner: HashMap<&str, &Value> = HashMap::new();
    for sh in list(to, "shapes") {
        if can_trim(sh) {
            partner.insert(shape_line(sh), sh);
        }
    }
    let mut changed = false;
    let shapes: Vec<Value> = list(d, "shapes")
        .iter()
        .map(|sh| {
            if !can_trim(sh) {
                return sh.clone();
            }
            let Some(p) = partner.get(shape_line(sh)) else { return sh.clone() };
            let a = trim_value(trim_of(sh));
            let b = trim_value(trim_of(p));
            if same_trim(a.as_ref(), b.as_ref()) {
                return sh.clone();
            }
            changed = true;
            with_trim(sh, lerp_trim(a.as_ref(), b.as_ref(), t).as_ref())
        })
        .collect();
    changed.then(|| with(d, "shapes", Value::Array(shapes)))
}
