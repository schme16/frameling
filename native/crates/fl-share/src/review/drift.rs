//! Did the drawing move under a note? (`src/review/drift.ts`) The reviewer's window writes a short signature of the frames and layers
//! it was looking at into each note, and the sharer's side compares it with the drawing as it is when the note arrives.

use serde_json::Value;

/// The words for the inbox when a note has drifted.
pub const DRIFT_NOTE: &str = "Frames have moved since, so this may be a frame off.";

fn js_number(v: Option<&Value>) -> String {
    match v.and_then(Value::as_f64) {
        Some(f) if f.fract() == 0.0 && f.abs() < 1e21 => format!("{}", f as i64),
        Some(f) => format!("{f}"),
        None => "undefined".into(),
    }
}

/// A short signature of the structure a note was written against: how many frames, and which layers in which order. Drawing on a
/// frame does not change it.
pub fn structure_sig(doc: &Value) -> String {
    let ids: Vec<&str> = doc.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(|l| l.get("id").and_then(Value::as_str)).collect()).unwrap_or_default();
    let length = js_number(doc.get("length"));
    let s = format!("{length}|{}", ids.join(","));
    let mut h: u32 = 2166136261;
    for u in s.encode_utf16() {
        h = (h ^ u as u32).wrapping_mul(16777619);
    }
    format!("{length}.{}", base36(h as u64))
}

fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut d = Vec::new();
    while n > 0 {
        d.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    d.reverse();
    String::from_utf8(d).unwrap()
}

/// True when the structure has changed since a note was written (no signature, or the same one, says no).
pub fn drift_of(sig: Option<&str>, doc: &Value) -> bool {
    sig.is_some_and(|s| !s.is_empty() && s != structure_sig(doc))
}
