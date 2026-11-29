//! The parts of `src/timeline/edit-core.ts` the settlers use.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::doc::{BlobCopy, blob_key, uid};

/// `cloneDrawing`: a deep copy of a drawing under a new id (shapes get new ids too but keep their `origin`, pixels get
/// their own byte array, asked for in `copies`).
pub fn clone_drawing(src: &Value, copies: &mut Vec<BlobCopy>) -> Value {
    match src.get("kind").and_then(Value::as_str) {
        Some("pixel") => {
            let mut out = src.clone();
            let id = uid("p");
            let key = format!("drawing:{id}");
            if let Some(from) = src.get("pixels").and_then(blob_key) {
                copies.push(BlobCopy { to: key.clone(), from: Some(from.to_string()) });
            }
            out["id"] = Value::String(id);
            if src.get("pixels").is_some() {
                out["pixels"] = json!({"$blob": key});
            }
            out
        }
        Some("tilemap") => {
            let mut out = src.clone();
            out["id"] = Value::String(uid("t"));
            out
        }
        Some("camera") => json!({"id": uid("k"), "kind": "camera", "view": src.get("view").cloned().unwrap_or(Value::Null)}),
        _ => {
            let mut shapes = src.get("shapes").cloned().unwrap_or_else(|| Value::Array(Vec::new()));
            // Each copy remembers the shape it came from, so a selection can follow it from key to key.
            let mut renamed: HashMap<String, String> = HashMap::new();
            if let Value::Array(list) = &mut shapes {
                for s in list.iter_mut() {
                    let Value::Object(o) = s else { continue };
                    let was = o.get("id").cloned().unwrap_or(Value::Null);
                    if o.get("origin").is_none_or(Value::is_null) {
                        o.insert("origin".into(), was.clone());
                    }
                    let now = uid("s");
                    o.insert("id".into(), Value::String(now.clone()));
                    if let Value::String(w) = &was {
                        renamed.insert(w.clone(), now);
                    }
                }
                // Words on a curve follow the copy of their line, not the line they were copied from.
                for s in list.iter_mut() {
                    if s.get("type").and_then(Value::as_str) != Some("text") {
                        continue;
                    }
                    let Some(Value::Object(on)) = s.get_mut("onPath") else { continue };
                    if let Some(Value::String(from)) = on.get("source").cloned().filter(|v| v.as_str().is_some_and(|s| !s.is_empty())) {
                        on.insert("source".into(), Value::String(renamed.get(&from).cloned().unwrap_or(from)));
                    }
                }
            }
            // A bones layer's key keeps its pose.
            let mut out = json!({"id": uid("v"), "kind": "vector", "shapes": shapes});
            if let Some(pose) = src.get("pose").filter(|p| !p.is_null() && **p != Value::Bool(false)) {
                out["pose"] = pose.clone();
            }
            out
        }
    }
}
