//! Holds the Rust loader to the reference outputs in native/goldens/file: every case is loaded and compared with what the
//! TypeScript loader produced (numbers as f64, key order ignored). Regenerate them with
//! `NATIVE_GOLDENS=1 npx vitest run test/native/goldens.gen.test.ts`.

use fl_format::load::load_file;
use serde_json::Value;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/file")
}

/// The JSON pointer of the first difference, or None when equal.
fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if x == y { None } else { Some(format!("{path}: rust {x} vs golden {y}")) }
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_diff(v, w, &format!("{path}/{k}")) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{path}/{k}: only in rust ({})", short(v))),
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{path}/{k}: only in golden ({})", short(&y[k])))
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_diff(v, w, &format!("{path}/{i}")) {
                    return Some(d);
                }
            }
            if x.len() != y.len() { Some(format!("{path}: length rust {} vs golden {}", x.len(), y.len())) } else { None }
        }
        _ => if a == b { None } else { Some(format!("{path}: rust {} vs golden {}", short(a), short(b))) },
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 200 { format!("{}...", &s[..200]) } else { s }
}

#[test]
fn every_golden_loads_the_same() {
    let d = dir();
    let index: Vec<String> = serde_json::from_slice(&std::fs::read(d.join("index.json")).unwrap()).unwrap();
    assert!(index.len() >= 35, "index.json lists {} cases", index.len());
    let mut failures = Vec::new();
    for name in &index {
        let bytes = std::fs::read(d.join(format!("{name}.frameling"))).unwrap();
        let golden: Value = serde_json::from_slice(&std::fs::read(d.join(format!("{name}.loaded.json"))).unwrap()).unwrap();
        let ours = match load_file(&bytes) {
            Ok(l) => l.to_plain(),
            Err(e) => serde_json::json!({ "error": e.message }),
        };
        // A refusal case that loads fine in the reference is written as { "error": null }.
        match first_diff(&ours, &golden, "") {
            None => eprintln!("ok   {name}"),
            Some(diff) => {
                eprintln!("FAIL {name}: {diff}");
                failures.push(format!("{name}: {diff}"));
            }
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n{}", failures.len(), index.len(), failures.join("\n"));
}

/// The comparison must notice a difference: two different cases never compare equal.
#[test]
fn comparison_notices_differences() {
    let d = dir();
    let load = |name: &str| -> Value { serde_json::from_slice(&std::fs::read(d.join(format!("{name}.loaded.json"))).unwrap()).unwrap() };
    let (a, b) = (load("template-blink"), load("template-walk-cycle"));
    assert!(first_diff(&a, &b, "").is_some());
    let mut c = a.clone();
    c["doc"]["layers"][0]["cels"][0]["start"] = serde_json::json!(41);
    assert_eq!(first_diff(&a, &c, "").unwrap().split(':').next().unwrap(), "/doc/layers/0/cels/0/start");
}

const WHEN: &str = "2026-11-29T00:00:00.000Z";

/// Where the files the Rust writer saves go, for the TypeScript side to open (test/native/saved-by-rust.test.ts).
fn saved_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/saved-by-rust")
}

/// Saving a loaded document writes what today's Frameling writes for it (doc.json, the manifest, the same entries),
/// and opening the result gives back the document that was saved.
#[test]
fn every_golden_saves_the_same() {
    use fl_format::save::{files_to_save, zip_entries, SaveOptions};
    let d = dir();
    let out = saved_dir();
    std::fs::create_dir_all(&out).unwrap();
    let index: Vec<String> = serde_json::from_slice(&std::fs::read(d.join("index.json")).unwrap()).unwrap();
    let (mut failures, mut cases, mut exact) = (Vec::new(), 0, 0);
    for name in &index {
        let Ok(saved) = std::fs::read(d.join(format!("{name}.saved.json"))) else { continue };
        cases += 1;
        let golden: Value = serde_json::from_slice(&saved).unwrap();
        let loaded = load_file(&std::fs::read(d.join(format!("{name}.frameling"))).unwrap()).unwrap();
        let files = match files_to_save(&loaded.doc, &loaded.blobs, "goldens", WHEN, &SaveOptions::default()) {
            Ok(f) => f,
            Err(e) => {
                failures.push(format!("{name}: refused: {}", e.message));
                continue;
            }
        };
        let get = |n: &str| files.iter().find(|e| e.name == n).map(|e| e.bytes.clone()).unwrap_or_default();
        let doc_json = get("doc.json");
        let want = golden["docJson"].as_str().unwrap();
        if doc_json == want.as_bytes() {
            exact += 1;
        }
        let ours: Value = serde_json::from_slice(&doc_json).unwrap();
        let theirs: Value = serde_json::from_str(want).unwrap();
        if let Some(diff) = first_diff(&ours, &theirs, "/doc.json") {
            failures.push(format!("{name}: {diff}"));
            continue;
        }
        let manifest: Value = serde_json::from_slice(&get("manifest.json")).unwrap();
        if let Some(diff) = first_diff(&manifest, &golden["manifest"], "/manifest") {
            failures.push(format!("{name}: {diff}"));
            continue;
        }
        let mut a: Vec<String> = files.iter().map(|e| e.name.clone()).collect();
        let mut b: Vec<String> = golden["entries"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        a.sort();
        b.sort();
        if a != b {
            failures.push(format!("{name}: entries rust {a:?} vs golden {b:?}"));
            continue;
        }
        // Open what we wrote: the same document comes back.
        let bytes = zip_entries(&files, WHEN).unwrap();
        std::fs::write(out.join(format!("{name}.frameling")), &bytes).unwrap();
        let again = load_file(&bytes).map(|l| l.to_plain()).unwrap_or_else(|e| serde_json::json!({ "error": e.message }));
        let first: Value = serde_json::from_slice(&std::fs::read(d.join(format!("{name}.loaded.json"))).unwrap()).unwrap();
        if let Some(diff) = first_diff(&again["doc"], &first["doc"], "/reloaded") {
            failures.push(format!("{name}: {diff}"));
        }
    }
    eprintln!("{exact} of {cases} doc.json files are byte for byte the same as today's");
    assert!(cases >= 30, "only {cases} save cases");
    assert_eq!(exact, cases, "doc.json text differs from today's (key order?) in {} cases", cases - exact);
    assert!(failures.is_empty(), "{} of {cases} cases differ:\n{}", failures.len(), failures.join("\n"));
}
