//! Small things the shape code shares: the keys every kind of shape has, JavaScript-style truthiness for the odd
//! optional string, `cloneEffects` and `gradientKey`, and where outlines and ids come from (`Env`).
//!
//! Ported from `src/effects/shapeFx.ts` (`shapeEffects`, `cloneEffects`), `src/core/gradient.ts` (`gradientKey`) and the
//! two outside needs of `src/geometry/merge.ts`: `strokeOutlineWhole` (the stroke outline, ported elsewhere, so it is
//! handed in) and `uid` (made injectable here, so ids can be steady in tests).

use crate::js;
use fl_format::types::{Ext, Gradient, Id, LayerEffect, Shape, StrokeShape};

/// A closed ring or open line of `[x, y]` points.
pub type Outline = Vec<[f64; 2]>;

/// What the geometry needs from outside: a brush stroke's whole outline, and new ids.
pub struct Env<'a> {
    /// `strokeOutlineWhole` (`src/core/render.ts`): the outline of a stroke, ignoring any trim.
    pub outline: &'a dyn Fn(&StrokeShape) -> Outline,
    /// `uid(prefix)` (`src/core/doc.ts`).
    pub uid: &'a mut dyn FnMut(&str) -> Id,
}

impl<'a> Env<'a> {
    /// A new id wearing `prefix`.
    pub fn uid(&mut self, prefix: &str) -> Id {
        (self.uid)(prefix)
    }
}

/// An id source that counts: `prefix` then 1, 2, 3 ... The golden writers stub `uid` with the same scheme.
#[derive(Debug, Default, Clone)]
pub struct Counter {
    /// How many ids have been handed out.
    pub n: u64,
}

impl Counter {
    /// The next id.
    pub fn next(&mut self, prefix: &str) -> Id {
        self.n += 1;
        format!("{prefix}{}", self.n)
    }
}

macro_rules! each_shape {
    ($s:expr, $x:ident => $body:expr) => {
        match $s {
            Shape::Stroke($x) => $body,
            Shape::Fill($x) => $body,
            Shape::Path($x) => $body,
            Shape::Instance($x) => $body,
            Shape::Text($x) => $body,
            Shape::Particles($x) => $body,
        }
    };
}

/// The shape's id.
pub fn shape_id(s: &Shape) -> &str {
    each_shape!(s, x => x.id.as_str())
}
/// Sets the shape's id.
pub fn set_shape_id(s: &mut Shape, id: Id) {
    each_shape!(s, x => x.id = id)
}
/// The shape it was copied from.
pub fn shape_origin(s: &Shape) -> Option<&Id> {
    each_shape!(s, x => x.origin.as_ref())
}
/// The group it is in.
pub fn shape_group(s: &Shape) -> Option<&Id> {
    each_shape!(s, x => x.group.as_ref())
}
/// Takes the shape out of its group.
pub fn clear_group(s: &mut Shape) {
    each_shape!(s, x => x.group = None)
}
/// The shape's own effects (`shapeEffects`).
pub fn shape_effects(s: &Shape) -> Option<&Vec<LayerEffect>> {
    each_shape!(s, x => x.effects.as_ref())
}
/// The data kept for features and plugins.
pub fn shape_ext(s: &Shape) -> Option<&Ext> {
    each_shape!(s, x => x.ext.as_ref())
}

/// JavaScript truthiness of an optional string: present and not empty.
pub fn truthy_str(s: Option<&str>) -> bool {
    matches!(s, Some(t) if !t.is_empty())
}

/// Does the shape have effects (`shapeEffects(s)?.length`)?
pub fn has_effects(s: &Shape) -> bool {
    shape_effects(s).is_some_and(|e| !e.is_empty())
}

/// `cloneEffects`: a copy of a non-empty list, otherwise nothing.
pub fn clone_effects(list: Option<&Vec<LayerEffect>>) -> Option<Vec<LayerEffect>> {
    match list {
        Some(l) if !l.is_empty() => Some(l.clone()),
        _ => None,
    }
}

/// `gradientKey`: the same colours as a steady string, for telling apart two paints.
pub fn gradient_key(g: Option<&Gradient>) -> String {
    let Some(g) = g else { return String::new() };
    let r = |v: f64| js::num_to_string(js::round(v * 10.0) / 10.0);
    let stops: Vec<String> = g.stops.iter().map(|s| format!("{}={}", js::num_to_string(s.at), s.color.to_lowercase())).collect();
    format!("{}:{}:{},{}>{},{}", g.kind.as_str(), stops.join(","), r(g.from.x), r(g.from.y), r(g.to.x), r(g.to.y))
}
