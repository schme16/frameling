//! When does a timeline question make a difference (`src/timeline/matters.ts`)? Plain maths on the document, so the answer is
//! the same for the commands, the grid and the tests. When every answer would do the same thing, Frameling just does it and
//! asks nothing.

use fl_doc::doc::{blob_key, cel_at};
use fl_doc::jv::{f, list, s};
use fl_format::load::Blobs;
use serde_json::Value;

/// The bytes of a pixel or tile array: a blob the document points at, or the numbers themselves (in a test file).
fn any_nonzero(v: Option<&Value>, blobs: &Blobs, from: usize, step: usize) -> bool {
    match v {
        Some(Value::Array(a)) => a.iter().skip(from).step_by(step).any(|x| x.as_f64().is_some_and(|n| n != 0.0)),
        Some(other) => match blob_key(other).and_then(|k| blobs.get(k)) {
            Some(bytes) => bytes.iter().skip(from).step_by(step).any(|&b| b != 0),
            None => false,
        },
        None => false,
    }
}

/// Whether a drawing has nothing in it: no shapes, no painted pixel, no tile, no pose. A camera key is never blank.
pub fn drawing_is_blank(d: Option<&Value>, blobs: &Blobs) -> bool {
    let Some(d) = d else { return true };
    match s(d, "kind") {
        Some("camera") => false,
        Some("vector") => list(d, "shapes").is_empty() && !d.get("pose").is_some_and(|p| fl_doc::jv::truthy(Some(p))) && !d.get("kept").and_then(Value::as_array).is_some_and(|k| !k.is_empty()),
        Some("pixel") => !any_nonzero(d.get("pixels"), blobs, 3, 4) && !fl_doc::jv::has(d, "ext"),
        _ => !any_nonzero(d.get("cells"), blobs, 0, 1) && !fl_doc::jv::has(d, "ext"),
    }
}

/// "Start blank or as a copy" only differs when there is a drawing with something in it to copy.
pub fn new_key_matters(doc: &Value, layer_id: &str, frame: f64, blobs: &Blobs) -> bool {
    let Some(layer) = list(doc, "layers").iter().find(|l| s(l, "id") == Some(layer_id)) else { return false };
    if s(layer, "kind") == Some("camera") {
        return false;
    }
    let Some(i) = cel_at(layer, frame) else { return false };
    let drawing_id = s(&list(layer, "cels")[i], "drawingId").unwrap_or("");
    !drawing_is_blank(fl_format::packed::drawing(doc, drawing_id).as_deref(), blobs)
}

/// "Every layer or just this one" only differs when there is another layer to leave out.
pub fn frame_scope_matters(doc: &Value) -> bool {
    list(doc, "layers").len() > 1
}

/// "Move the drawings after it later, or cover them" only differs when the drawing, placed at `start` for `length` frames,
/// runs into another one on the layer.
pub fn hold_longer_matters(cels: &[Value], placed_id: &str, start: f64, length: f64) -> bool {
    let end = start + 1.0f64.max(fl_geom::js::round(length));
    cels.iter().any(|c| s(c, "id") != Some(placed_id) && f(c, "start") >= start && f(c, "start") < end)
}
