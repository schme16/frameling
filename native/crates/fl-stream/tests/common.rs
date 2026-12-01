//! Shared by the golden tests: reading a golden and comparing JSON with a tolerance for numbers.
#![allow(dead_code)]

use serde_json::Value;
use std::io::Read;

pub fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/stream").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    a == b || (a - b).abs() <= tol * 1f64.max(a.abs()).max(b.abs())
}

/// Numbers within `tol`, everything else exactly. Says where the first difference is.
pub fn diff(got: &Value, want: &Value, tol: f64, at: &str) -> Option<String> {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if close(a, b, tol) { None } else { Some(format!("{at}: got {a}, want {b}")) }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{at}: length {} but wanted {}", a.len(), b.len()));
            }
            a.iter().zip(b).enumerate().find_map(|(i, (x, y))| diff(x, y, tol, &format!("{at}[{i}]")))
        }
        (Value::Object(a), Value::Object(b)) => {
            for k in b.keys() {
                if !a.contains_key(k) {
                    return Some(format!("{at}.{k}: missing"));
                }
            }
            for k in a.keys() {
                if !b.contains_key(k) {
                    return Some(format!("{at}.{k}: not wanted ({})", a[k]));
                }
            }
            b.keys().find_map(|k| diff(&a[k], &b[k], tol, &format!("{at}.{k}")))
        }
        _ if got == want => None,
        _ => Some(format!("{at}: got {got}, want {want}")),
    }
}

/// Fails with the first difference and the case it came from.
pub fn same(got: &Value, want: &Value, tol: f64, what: &str, case: &Value) {
    if let Some(d) = diff(got, want, tol, what) {
        panic!("{d}\n  case: {}", case.to_string().chars().take(400).collect::<String>());
    }
}
