//! What the golden tests share: the id counter, the document as plain JSON with pixel arrays as { bytes, fnv }, and a comparison that
//! says where two documents first differ.
#![allow(dead_code)]

use fl_format::blobs::Blobs;
use fl_format::load::fnv1a;
use serde_json::{Value, json};
use std::path::PathBuf;

pub fn goldens(dir: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/import").join(dir)
}

/// Ids come from a counter, `prefix` then 1, 2, 3 (`setUidSource((p) => p + ++n)`).
pub fn counter() {
    let n = std::cell::Cell::new(0u64);
    fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
        n.set(n.get() + 1);
        format!("{p}{}", n.get())
    })));
}

/// Blob placeholders become { bytes, fnv }, and every number goes through the same normalising as the reference.
pub fn plain(v: &Value, blobs: &Blobs) -> Value {
    match v {
        Value::Object(o) if o.len() == 1 && o.contains_key("$blob") => {
            let key = o["$blob"].as_str().unwrap();
            let bytes = blobs.get(key).map(|b| b.as_slice()).unwrap_or(&[]);
            json!({"bytes": bytes.len(), "fnv": fnv1a(bytes)})
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), plain(v, blobs))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|v| plain(v, blobs)).collect()),
        other => other.clone(),
    }
}

/// The first place two values differ, as a path, or None.
pub fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => {
                        if let Some(d) = first_diff(p, q, &format!("{path}.{k}")) {
                            return Some(d);
                        }
                    }
                    (p, q) => return Some(format!("{path}.{k}: native {:?} vs today {:?}", p.map(short), q.map(short))),
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: native has {} items, today {} ({} vs {})", x.len(), y.len(), short(a), short(b)));
            }
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| first_diff(p, q, &format!("{path}[{i}]")))
        }
        (Value::Number(x), Value::Number(y)) => {
            let (p, q) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            (p != q && (p - q).abs() > 1e-9 * p.abs().max(1.0)).then(|| format!("{path}: native {p} vs today {q}"))
        }
        _ => (a != b).then(|| format!("{path}: native {} vs today {}", short(a), short(b))),
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 200 { format!("{}...", &s[..200]) } else { s }
}
