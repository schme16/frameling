//! The timeline's editing, ported from `src/timeline` (`edit-core.ts`, `offset-core.ts`, `keys.ts`, `tidyEnd.ts`, `inout.ts`,
//! `frameClip.ts`, `ops.ts`) and the layer, folder and mask edits of `src/effects/edit.ts` and `src/core/pairs.ts`. No GPU and
//! no UI: every function works on a [`Draft`] (a recipe inside `Store::update`) and says what it did through what it returns.
//! The store-level wrappers with their undo labels and friendly refusals are in [`ops`].
//!
//! A recipe asks the draft for a place to change with `at`, which puts that place aside, so an edit costs what it touches. The
//! layer edits here work on one layer at a time (`with_layer`) and the drawings table by entry (`Draft::put_key`), never the
//! whole document.

pub mod edit;
pub mod anywhere;
pub mod blend;
pub mod convert;
pub mod effects_edit;
pub mod effects_list;
pub mod frame_clip;
pub mod ops;
pub mod offset_core;
pub mod pairs_edit;
pub mod pixels;
pub mod prop_keys;
pub mod refs;
pub mod retime;
pub mod motions;
pub mod marks_ops;
pub mod notes_ops;
pub mod record_ops;
pub mod symbol_ops;
pub mod symbols_make;
pub mod reference_ops;
pub mod tidy;
pub mod trim_ops;

use serde_json::{Map, Value};

use crate::doc::BlobCopy;
use crate::draft::Draft;
use crate::jv::{f, num};
use fl_format::patch::Seg;

pub const MAX_FPS: f64 = 120.0;
pub const MAX_LENGTH: f64 = 10000.0;

/// What a pure edit needs to know that the document does not say: the two behaviour choices the edit code reads, and a place
/// for the byte arrays a copied pixel drawing asks for (the store makes them when the change lands).
#[derive(Clone, Debug)]
pub struct Cx {
    /// `timeline.newKeyHold`: new drawings hold until the next one (the default), or for one frame.
    pub hold_until_next: bool,
    /// `draw.newLayerMode` is `merge`: new vector layers start in merge mode.
    pub new_layers_merge: bool,
    pub copies: Vec<BlobCopy>,
}

impl Default for Cx {
    fn default() -> Cx {
        Cx { hold_until_next: true, new_layers_merge: false, copies: Vec::new() }
    }
}

// ---------------------------------------------------------------- small readers and writers on cels and layers

pub fn start_of(c: &Value) -> f64 {
    f(c, "start")
}
pub fn length_of(c: &Value) -> f64 {
    f(c, "length")
}
/// `c.start + c.length`.
pub fn end_of(c: &Value) -> f64 {
    start_of(c) + length_of(c)
}

pub fn id_of(v: &Value) -> &str {
    v.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn set_num(v: &mut Value, key: &str, x: f64) {
    if let Value::Object(o) = v {
        o.insert(key.to_string(), num(x));
    }
}

pub fn set_val(v: &mut Value, key: &str, x: Value) {
    if let Value::Object(o) = v {
        o.insert(key.to_string(), x);
    }
}

/// `delete v[key]`.
pub fn del(v: &mut Value, key: &str) {
    if let Value::Object(o) = v {
        o.shift_remove(key);
    }
}

pub fn flag(v: &Value, key: &str) -> bool {
    crate::jv::has(v, key)
}

/// A layer's cels, mutable (made if the layer has none).
pub fn cels_mut(layer: &mut Value) -> &mut Vec<Value> {
    if !layer.get("cels").is_some_and(Value::is_array) {
        set_val(layer, "cels", Value::Array(Vec::new()));
    }
    match layer.get_mut("cels") {
        Some(Value::Array(a)) => a,
        _ => unreachable!("cels were just made"),
    }
}

pub fn cels_of(layer: &Value) -> &[Value] {
    crate::jv::list(layer, "cels")
}

/// A stable sort of cels by start (what `cels.sort((a, b) => a.start - b.start)` does).
pub fn sort_cels(cels: &mut [Value]) {
    cels.sort_by(|a, b| start_of(a).partial_cmp(&start_of(b)).unwrap_or(std::cmp::Ordering::Equal));
}

/// The index of the layer with this id.
pub fn layer_index(doc: &Value, id: &str) -> Option<usize> {
    crate::doc::layers(doc).iter().position(|l| id_of(l) == id)
}

pub fn layer_path(i: usize) -> Vec<Seg> {
    crate::path!["layers", i]
}

/// Changes one layer by id. The closure gets the layer to change; None when there is no such layer.
pub fn with_layer<R>(d: &mut Draft, id: &str, run: impl FnOnce(&mut Value) -> R) -> Option<R> {
    let i = layer_index(d.doc(), id)?;
    d.at(&layer_path(i)).map(run)
}

/// The document's length, as the draft has it now.
pub fn doc_length(d: &Draft) -> f64 {
    f(d.doc(), "length")
}

/// Drops the drawings nothing points at (`pruneDrawings`), entry by entry.
pub fn prune_drawings(d: &mut Draft) {
    for id in crate::doc::unused_drawings(d.doc()) {
        d.put_key(&crate::path!["drawings"], &id, None);
    }
}

/// Puts a drawing in the table (`doc.drawings[d.id] = d`).
pub fn add_drawing(d: &mut Draft, drawing: Value) {
    let id = id_of(&drawing).to_string();
    d.put_key(&crate::path!["drawings"], &id, Some(drawing));
}

pub fn object() -> Value {
    Value::Object(Map::new())
}

/// `s.trim()` as an owned string.
pub fn trim_js(s: &str) -> String {
    fl_format::load::js::trim(s).to_string()
}

/// `clipDirection`: the direction a clip says, forward when none is set.
pub fn clip_direction_word(c: &Value) -> &str {
    match c.get("direction").and_then(Value::as_str) {
        Some(w @ ("forward" | "reverse" | "pingpong" | "pingpong-reverse")) => w,
        _ => "forward",
    }
}

/// `cleanRepeat`: a repeat count as a whole number from 1 to 999, or None when it is not one.
pub fn clean_repeat_count(v: f64) -> Option<f64> {
    if !v.is_finite() {
        return None;
    }
    let n = fl_geom::js::round(v);
    (1.0..=999.0).contains(&n).then_some(n)
}
