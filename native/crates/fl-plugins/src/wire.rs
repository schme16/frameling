//! What crosses between a plugin's worker and the host. Messages are JSON; binary data (pixels, files, frames) is on the side and named in the
//! JSON, so a big export never goes through text. From the plugin, bytes arrive in the value as `{"$u8": "<base64>", "t": "Uint8Array"}`;
//! to the plugin, bytes go as `{"$buf": index, "t": "Uint8ClampedArray"}` with the arrays in `bufs`.

use base64::Engine as _;
use serde_json::{json, Value};

/// A message to the plugin.
#[derive(Clone, Debug, Default)]
pub struct Msg {
    pub value: Value,
    pub bufs: Vec<Vec<u8>>,
}

impl Msg {
    pub fn new(value: Value) -> Msg {
        Msg { value, bufs: Vec::new() }
    }

    /// Puts bytes on the side and gives back the place in the message that names them.
    pub fn bytes(&mut self, kind: &str, data: Vec<u8>) -> Value {
        self.bufs.push(data);
        json!({ "$buf": self.bufs.len() - 1, "t": kind })
    }
}

/// The bytes a value holds when it is a `$u8` (what a plugin sent as a typed array or an ArrayBuffer), or None.
pub fn bytes_of(v: &Value) -> Option<Vec<u8>> {
    let s = v.as_object()?.get("$u8")?.as_str()?;
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

/// What kind of typed array a `$u8` value was.
pub fn bytes_kind(v: &Value) -> Option<&str> {
    v.as_object()?.get("$u8")?;
    v.get("t")?.as_str()
}

/// Whether a value is a `$u8` of one of these kinds.
pub fn is_bytes_of(v: &Value, kinds: &[&str]) -> bool {
    v.get("$u8").is_some() && bytes_kind(v).is_some_and(|k| kinds.contains(&k))
}

/// A `$u8` for bytes made here (tests, and the host answering with bytes).
pub fn u8_value(kind: &str, data: &[u8]) -> Value {
    json!({ "$u8": base64::engine::general_purpose::STANDARD.encode(data), "t": kind })
}

/// Turns the placeholders a plugin's worker wrote (`{"$bytes": i, "t": ...}`) into `$u8` values holding the bytes.
pub fn adopt(v: &mut Value, bufs: &[Vec<u8>]) {
    match v {
        Value::Object(o) => {
            if let Some(i) = o.get("$bytes").and_then(Value::as_u64) {
                let t = o.get("t").and_then(Value::as_str).unwrap_or("Uint8Array").to_string();
                *v = u8_value(&t, bufs.get(i as usize).map(Vec::as_slice).unwrap_or(&[]));
                return;
            }
            for x in o.values_mut() {
                adopt(x, bufs);
            }
        }
        Value::Array(a) => {
            for x in a {
                adopt(x, bufs);
            }
        }
        _ => {}
    }
}

/// Every `$u8` in a value replaced by an empty list, for counting what a message costs without carrying its bytes along.
pub fn byte_len(v: &Value) -> usize {
    v.get("$u8").and_then(Value::as_str).map_or(0, |s| s.len() / 4 * 3)
}
