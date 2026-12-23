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
        let loaded = load_file(&bytes);
        // The undo and redo steps the file carried, as they came back.
        let steps_golden = std::fs::read(d.join(format!("{name}.history.json"))).ok().map(|b| serde_json::from_slice::<Value>(&b).unwrap());
        let steps_ours = loaded.as_ref().ok().and_then(|l| l.history.as_ref().map(|h| {
            let list = |v: &[fl_format::history::Step]| Value::Array(v.iter().map(|s| fl_format::history::step_to_plain(s, &l.blobs)).collect());
            serde_json::json!({ "undo": list(&h.undo), "redo": list(&h.redo) })
        }));
        let steps_diff = match (&steps_ours, &steps_golden) {
            (Some(a), Some(b)) => first_diff(a, b, "/history"),
            (None, None) => None,
            (a, _) => Some(format!("/history: rust {} steps, golden {}", if a.is_some() { "has" } else { "has no" }, if a.is_some() { "has none" } else { "has some" })),
        };
        let ours = match loaded {
            Ok(l) => l.to_plain(),
            Err(e) => serde_json::json!({ "error": e.message }),
        };
        // A refusal case that loads fine in the reference is written as { "error": null }.
        match first_diff(&ours, &golden, "").or(steps_diff) {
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

/// The text of `doc.json` inside a `.frameling`.
fn doc_json_of(file: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    let mut out = Vec::new();
    z.by_name("doc.json").unwrap().read_to_end(&mut out).unwrap();
    out
}

/// Saving a loaded document writes what the reference writer wrote for it (the same values in doc.json, the manifest, the same
/// entries), and opening the result gives back the document that was saved. The fields of doc.json are in the file's own order
/// (`load/order.rs`), so saving what was just opened changes nothing: the second save of every case is the first, byte for byte.
#[test]
fn every_golden_saves_the_same() {
    use fl_format::save::{files_to_save, zip_entries, SaveOptions};
    let d = dir();
    let out = saved_dir();
    std::fs::create_dir_all(&out).unwrap();
    let index: Vec<String> = serde_json::from_slice(&std::fs::read(d.join("index.json")).unwrap()).unwrap();
    let (mut failures, mut cases, mut as_filed) = (Vec::new(), 0, 0);
    for name in &index {
        let Ok(saved) = std::fs::read(d.join(format!("{name}.saved.json"))) else { continue };
        cases += 1;
        let golden: Value = serde_json::from_slice(&saved).unwrap();
        let file = std::fs::read(d.join(format!("{name}.frameling"))).unwrap();
        let loaded = load_file(&file).unwrap();
        // Steps go back in the way the store holds them.
        let stacks = loaded.history.as_ref().map(|h| h.as_stacks(fl_format::history::DEFAULT_HISTORY_STEPS));
        let source = stacks.as_ref().map(|(undo, redo)| fl_format::history::HistorySource { doc: &loaded.doc, undo, redo });
        let opts = SaveOptions { history: source.as_ref(), ..SaveOptions::default() };
        let files = match files_to_save(&loaded.doc, &loaded.blobs, "goldens", WHEN, &opts) {
            Ok(f) => f,
            Err(e) => {
                failures.push(format!("{name}: refused: {}", e.message));
                continue;
            }
        };
        let get = |n: &str| files.iter().find(|e| e.name == n).map(|e| e.bytes.clone()).unwrap_or_default();
        let doc_json = get("doc.json");
        let want = golden["docJson"].as_str().unwrap();
        // A file that needed no mending is written back as it was.
        if doc_json == doc_json_of(&file) {
            as_filed += 1;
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
        let steps = files.iter().find(|e| e.name == "history/steps.json").map(|e| String::from_utf8(e.bytes.clone()).unwrap());
        if steps.as_deref() != golden["historySteps"].as_str() {
            let (a, b) = (steps.unwrap_or_default(), golden["historySteps"].as_str().unwrap_or("").to_string());
            let at = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            failures.push(format!("{name}: history/steps.json differs at byte {at}: rust …{}… vs golden …{}…", &a[at.saturating_sub(40)..(at + 60).min(a.len())], &b[at.saturating_sub(40)..(at + 60).min(b.len())]));
            continue;
        }
        let data = files.iter().find(|e| e.name == "history/data.bin").map(|e| serde_json::json!({ "bytes": e.bytes.len(), "fnv": fl_format::load::fnv1a(&e.bytes) }));
        if data.as_ref() != golden.get("historyData") {
            failures.push(format!("{name}: history/data.bin rust {data:?} vs golden {:?}", golden.get("historyData")));
            continue;
        }
        // Open what we wrote: the same document comes back.
        let bytes = zip_entries(&files, WHEN).unwrap();
        std::fs::write(out.join(format!("{name}.frameling")), &bytes).unwrap();
        // Saved again straight after opening: the same file.
        match load_file(&bytes) {
            Ok(l) => {
                let stacks = l.history.as_ref().map(|h| h.as_stacks(fl_format::history::DEFAULT_HISTORY_STEPS));
                let source = stacks.as_ref().map(|(undo, redo)| fl_format::history::HistorySource { doc: &l.doc, undo, redo });
                let opts = SaveOptions { history: source.as_ref(), ..SaveOptions::default() };
                match files_to_save(&l.doc, &l.blobs, "goldens", WHEN, &opts) {
                    Ok(second) => {
                        if let Some(e) = files.iter().find(|e| second.iter().find(|s| s.name == e.name).map(|s| &s.bytes) != Some(&e.bytes)) {
                            let theirs = second.iter().find(|s| s.name == e.name).map(|s| s.bytes.clone()).unwrap_or_default();
                            let at = e.bytes.iter().zip(&theirs).position(|(x, y)| x != y).unwrap_or(e.bytes.len().min(theirs.len()));
                            let show = |v: &[u8]| String::from_utf8_lossy(&v[at.saturating_sub(60)..(at + 80).min(v.len())]).into_owned();
                            failures.push(format!("{name}: saved again, {} changed at byte {at}: first …{}… then …{}…", e.name, show(&e.bytes), show(&theirs)));
                        } else if second.len() != files.len() {
                            failures.push(format!("{name}: saved again, {} entries became {}", files.len(), second.len()));
                        }
                    }
                    Err(e) => failures.push(format!("{name}: the second save was refused: {}", e.message)),
                }
            }
            Err(e) => failures.push(format!("{name}: what was saved would not open: {}", e.message)),
        }
        let again = load_file(&bytes).map(|l| l.to_plain()).unwrap_or_else(|e| serde_json::json!({ "error": e.message }));
        let first: Value = serde_json::from_slice(&std::fs::read(d.join(format!("{name}.loaded.json"))).unwrap()).unwrap();
        if let Some(diff) = first_diff(&again["doc"], &first["doc"], "/reloaded") {
            failures.push(format!("{name}: {diff}"));
        }
    }
    eprintln!("{as_filed} of {cases} doc.json files were written back exactly as the file had them");
    assert!(cases >= 30, "only {cases} save cases");
    assert!(failures.is_empty(), "{} of {cases} cases differ:\n{}", failures.len(), failures.join("\n"));
}

/// The save report says how much history went into the file: all of it when it fits, and nothing when none was asked for.
#[test]
fn the_save_report_counts_the_history() {
    use fl_format::save::{files_to_save_report, SaveOptions};
    let d = dir();
    let index: Vec<String> = serde_json::from_slice(&std::fs::read(d.join("index.json")).unwrap()).unwrap();
    let mut with_history = 0;
    for name in &index {
        let Ok(bytes) = std::fs::read(d.join(format!("{name}.frameling"))) else { continue };
        let Ok(loaded) = load_file(&bytes) else { continue };
        let Some(h) = loaded.history.as_ref() else { continue };
        with_history += 1;
        let (undo, redo) = h.as_stacks(fl_format::history::DEFAULT_HISTORY_STEPS);
        let source = fl_format::history::HistorySource { doc: &loaded.doc, undo: &undo, redo: &redo };
        let (_, report) = files_to_save_report(&loaded.doc, &loaded.blobs, "goldens", WHEN, &SaveOptions { history: Some(&source), ..SaveOptions::default() }).unwrap();
        let got = report.history.unwrap_or_else(|| panic!("{name}: no report"));
        assert_eq!((got.kept_undo + got.kept_redo + got.dropped), undo.len() + redo.len(), "{name}");
        // None asked for: nothing reported.
        let (_, plain) = files_to_save_report(&loaded.doc, &loaded.blobs, "goldens", WHEN, &SaveOptions::default()).unwrap();
        assert!(plain.history.is_none(), "{name}");
    }
    assert!(with_history > 0, "no golden has history to check");
}
