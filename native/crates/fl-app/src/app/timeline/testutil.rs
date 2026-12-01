//! Reading the timeline goldens (`native/goldens/timeline`, written by `test/native/timeline.gen.test.ts`) and the documents they
//! ran over.

use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn goldens() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens")
}

pub fn gunzip(path: &std::path::Path) -> Value {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/timeline.gen.test.ts)", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
    serde_json::from_str(&text).expect("the golden is JSON")
}

/// One golden file of the timeline's (`rows`, `layout`, `tracks`, `shared`, `pure`).
pub fn golden(name: &str) -> Value {
    gunzip(&goldens().join("timeline").join(format!("{name}.json.gz")))
}

/// A document the goldens ran over: the extra ones the generator made, or one of the pose goldens' documents.
pub fn doc(name: &str) -> Value {
    if name == "extras" {
        let all = golden("docs");
        return all["docs"].as_array().unwrap().iter().find(|d| d["name"] == name).unwrap()["doc"].clone();
    }
    gunzip(&goldens().join("pose").join(format!("doc-{name}.json.gz")))["doc"].clone()
}

/// A number the way the generator writes it: plain, or the text "Infinity", "-Infinity" or "NaN".
pub fn n(v: &Value) -> f64 {
    match v {
        Value::Number(x) => x.as_f64().unwrap(),
        Value::String(s) => match s.as_str() {
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            "NaN" => f64::NAN,
            other => panic!("not a number: {other}"),
        },
        Value::Null => f64::NAN,
        other => panic!("not a number: {other}"),
    }
}

/// Equal to within `tol`, scaled by the numbers' size (NaN equals NaN).
pub fn assert_close(what: &str, got: f64, want: f64, tol: f64) {
    if (got.is_nan() && want.is_nan()) || got == want {
        return;
    }
    let scale = 1.0f64.max(got.abs()).max(want.abs());
    assert!((got - want).abs() <= tol * scale, "{what}: got {got}, want {want}");
}

/// A Rust number as the generator writes it.
pub fn num(x: f64) -> Value {
    if x.is_finite() { serde_json::Number::from_f64(x).map(Value::Number).unwrap() } else { Value::String(if x.is_nan() { "NaN".into() } else if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }) }
}

/// Two values are the same, numbers by value (so 3 and 3.0 are one number).
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

pub fn assert_same(what: &str, got: &Value, want: &Value) {
    assert!(same(got, want), "{what}:\n got  {got}\n want {want}");
}
