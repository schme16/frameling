//! What is remembered between launches, held to today's (`test/native/commands2.gen.test.ts` writes `native/goldens/commands2/ui-memory.json.gz`).

use fl_doc::store::initial_ui;
use fl_doc::ui_memory::*;
use serde_json::{json, Value};
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/commands2").join(name);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Every number as a float, so 2 and 2.0 are the same.
fn norm(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), norm(v))).collect()),
        other => other.clone(),
    }
}

#[test]
fn reading_and_putting_back_match_todays() {
    let g = golden("ui-memory.json.gz");
    let base = initial_ui(&json!({"layers": []}));
    assert_eq!(norm(&remembered_of(&base)), norm(&g["cases"][0]["start"]), "a fresh UI is remembered as today's is");
    for (n, c) in g["cases"].as_array().unwrap().iter().enumerate() {
        let read = read_remembered(&c["raw"], &base);
        assert_eq!(norm(&read), norm(&c["read"]), "case {n} read {}", c["raw"]);
        for (keep, want) in [(true, "kept"), (false, "freshOnion")] {
            let mut ui = base.clone();
            apply_remembered(&mut ui, &read, keep);
            assert_eq!(norm(&remembered_of(&ui)), norm(&c[want]), "case {n} {want}");
        }
    }
}
