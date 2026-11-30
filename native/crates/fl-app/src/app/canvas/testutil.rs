//! Reading the canvas goldens (`native/goldens/canvas/*.json.gz`, written by `test/native/canvas.gen.test.ts`).

use serde_json::Value;
use std::io::Read;

/// The `cases` of one golden file.
pub fn golden(name: &str) -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/canvas").join(format!("{name}.json.gz"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/canvas.gen.test.ts)", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
    let v: Value = serde_json::from_str(&text).expect("the golden is JSON");
    v["cases"].as_array().expect("the golden has cases").clone()
}

/// A number from a golden: plain, or the text "Infinity", "-Infinity" or "NaN" the generator writes for what JSON cannot hold.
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

/// Equal to within `tol`, scaled by the numbers' size (NaN equals NaN, infinities their own sign).
pub fn assert_close(what: &str, got: f64, want: f64, tol: f64) {
    if got.is_nan() && want.is_nan() {
        return;
    }
    if got == want {
        return;
    }
    let scale = 1.0f64.max(got.abs()).max(want.abs());
    assert!((got - want).abs() <= tol * scale, "{what}: got {got}, want {want}");
}
