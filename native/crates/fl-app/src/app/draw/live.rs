//! The picture of what is being drawn: the stroke in progress as a tiny document of its own (one layer, one drawing, the one
//! stroke), so the renderer's own code draws it, the same outline the finished stroke will have. The canvas draws it on top of the
//! page every frame without building the page's picture again.

use serde_json::{json, Value};

/// A one-frame document the size of `doc`'s page holding just these shapes, for the renderer.
pub fn shapes_doc(doc: &Value, shapes: Vec<Value>) -> Value {
    let n = |k: &str, d: f64| doc.get(k).and_then(Value::as_f64).unwrap_or(d);
    json!({
        "format": "frameling", "version": 5, "id": "live", "name": "live", "width": n("width", 1.0), "height": n("height", 1.0), "fps": 12, "length": 1,
        "background": "", "layers": [{"id": "live", "name": "live", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "live"}]}],
        "drawings": {"live": {"id": "live", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []
    })
}
