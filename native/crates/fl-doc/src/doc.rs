//! Small readers on the plain document, from `src/core/doc.ts`.

use serde_json::Value;

/// A number at `key`, 0 when missing.
pub fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// The document's layers, bottom first.
pub fn layers(doc: &Value) -> &[Value] {
    doc.get("layers").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// `findLayer`.
pub fn find_layer<'a>(doc: &'a Value, id: Option<&str>) -> Option<&'a Value> {
    let id = id.filter(|s| !s.is_empty())?;
    layers(doc).iter().find(|l| l.get("id").and_then(Value::as_str) == Some(id))
}

/// `celAt`: the index of the cel showing at `frame` on a layer (cels are kept sorted by start).
pub fn cel_at(layer: &Value, frame: f64) -> Option<usize> {
    let cels = layer.get("cels").and_then(Value::as_array)?;
    for (i, c) in cels.iter().enumerate() {
        let (start, length) = (num(c, "start"), num(c, "length"));
        if frame >= start && frame < start + length {
            return Some(i);
        }
        if start > frame {
            break;
        }
    }
    None
}

/// The id of the top layer, if any.
pub fn top_layer_id(doc: &Value) -> Option<String> {
    layers(doc).last().and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string)
}
