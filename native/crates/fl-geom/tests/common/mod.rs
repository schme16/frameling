//! Shared by the golden tests: loading `native/goldens/geom/<area>/<name>.json.gz` and comparing JSON with a number tolerance.
#![allow(dead_code)]

use fl_geom::bezier::{Cubic, V};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Where the goldens live.
pub fn golden_dir(area: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom").join(area)
}

/// The `cases` array of one golden file.
pub fn cases(area: &str, name: &str) -> Vec<Value> {
    use std::io::Read;
    let path = golden_dir(area).join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    match v["cases"].take() {
        Value::Array(a) => a,
        _ => panic!("{}: no cases", path.display()),
    }
}

/// Equal within `tol` relative (and `tol` absolute near zero).
pub fn close(a: f64, b: f64, tol: f64) -> bool {
    a == b || (a - b).abs() <= tol * 1f64.max(a.abs()).max(b.abs())
}

/// Compares two JSON values: numbers within `tol`, everything else exactly. Returns where they first differ.
pub fn diff(got: &Value, want: &Value, tol: f64, at: &str) -> Option<String> {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if close(a, b, tol) { None } else { Some(format!("{at}: got {a}, want {b}")) }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{at}: got {} items, want {}", a.len(), b.len()));
            }
            a.iter().zip(b).enumerate().find_map(|(i, (x, y))| diff(x, y, tol, &format!("{at}[{i}]")))
        }
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys()) {
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => {
                        if let Some(d) = diff(x, y, tol, &format!("{at}.{k}")) {
                            return Some(d);
                        }
                    }
                    _ => return Some(format!("{at}.{k}: present on one side only")),
                }
            }
            None
        }
        _ => if got == want { None } else { Some(format!("{at}: got {got}, want {want}")) },
    }
}

/// Fails the test with the first difference.
pub fn assert_close(got: &Value, want: &Value, tol: f64, what: &str) {
    if let Some(d) = diff(got, want, tol, what) {
        panic!("{d}");
    }
}

/// `{ x, y }` to a [`V`].
pub fn rv(j: &Value) -> V {
    V { x: j["x"].as_f64().unwrap(), y: j["y"].as_f64().unwrap() }
}
/// A list of `{ x, y }`.
pub fn rvs(j: &Value) -> Vec<V> {
    j.as_array().unwrap().iter().map(rv).collect()
}
/// A [`V`] as `{ x, y }`.
pub fn jv(p: V) -> Value {
    json!({ "x": p.x, "y": p.y })
}
/// A list of [`V`].
pub fn jvs(p: &[V]) -> Value {
    Value::Array(p.iter().map(|&q| jv(q)).collect())
}
/// A cubic as four `{ x, y }`.
pub fn jcubic(c: &Cubic) -> Value {
    Value::Array(c.iter().map(|&q| jv(q)).collect())
}
/// A list of six numbers.
pub fn jmat(m: &[f64; 6]) -> Value {
    json!(m)
}
/// Six numbers to a matrix.
pub fn rmat(j: &Value) -> [f64; 6] {
    let a = j.as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}

/// The wiring check: the outline a golden recorded for a stroke is also what fl-geom's own outline gives for the very
/// stroke the geometry asked about, so these tests prove the real outline gives the same results, not just the lookup.
pub fn check_real_outline(s: &fl_format::types::StrokeShape, want: &[[f64; 2]]) {
    let got = fl_geom::outline::stroke_outline_whole(s);
    assert_eq!(got.len(), want.len(), "stroke {}: real outline has {} points, recorded {}", s.id, got.len(), want.len());
    for (k, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(close(g[0], w[0], 1e-9) && close(g[1], w[1], 1e-9), "stroke {} point {k}: real {g:?}, recorded {w:?}", s.id);
    }
}
