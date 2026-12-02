//! The open drawing as a plugin sees it (`document.get()`): the document with the bytes of every pixel drawing on the side, as typed arrays
//! (`Uint8ClampedArray`, as today's Frameling gives them), and without the notes and marks other people keep on the canvas.

use fl_format::blobs::Blobs;
use serde_json::Value;

use crate::wire::Msg;

/// The document a plugin may see, with its pixel drawings' bytes attached.
pub fn for_plugin(doc: &Value, blobs: &Blobs) -> Msg {
    let mut msg = Msg::new(Value::Null);
    let mut out = fl_format::packed::expanded_owned(doc);
    if let Value::Object(o) = &mut out {
        // Notes and marks leave with `withoutNotes`.
        o.shift_remove("notes");
        o.shift_remove("marks");
        if let Some(Value::Object(ds)) = o.get_mut("drawings") {
            for d in ds.values_mut() {
                if d.get("kind") != Some(&Value::String("pixel".into())) {
                    continue;
                }
                let key = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str).map(str::to_string);
                let bytes = key.as_deref().and_then(|k| blobs.get(k)).cloned().unwrap_or_default();
                let place = msg.bytes("Uint8ClampedArray", bytes);
                d["pixels"] = place;
            }
        }
    }
    msg.value = out;
    msg
}
