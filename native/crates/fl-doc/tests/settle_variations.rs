//! The variations settler and guard held to today's: every script in `native/goldens/settle-variations` (written by
//! `test/native/settle-variations.gen.test.ts`) is run here action by action on a store with the settler and guard
//! installed, and after each one the document, the steps Undo and Redo hold and the sentence of a refused change must be
//! exactly what the TypeScript store held.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::draft::Draft;
use fl_doc::store::{Store, UpdateOpts};
use fl_doc::variations;
use fl_format::patch::Seg;
use fl_format::variations::switch_artboard;
use serde_json::{Value, json};

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/settle-variations")
}

fn segs(p: &Value) -> Vec<Seg> {
    p.as_array().unwrap().iter().map(|s| match s {
        Value::Number(n) => Seg::Index(n.as_i64().unwrap()),
        Value::String(k) => Seg::Key(k.clone()),
        _ => panic!("odd path step {s}"),
    }).collect()
}

/// `parent[key] = value` the way JavaScript does it, on an object or an array.
fn js_set(parent: &mut Value, key: &Seg, value: Value) {
    match parent {
        Value::Object(o) => {
            o.insert(key.as_key(), value);
        }
        Value::Array(a) => {
            let i = key.index().expect("an index into a list");
            if i >= a.len() {
                a.resize(i + 1, Value::Null);
            }
            a[i] = value;
        }
        _ => {}
    }
}

fn apply_edit(d: &mut Draft, e: &Value) {
    let e = e.as_object().unwrap();
    if let Some(p) = e.get("set") {
        let p = segs(p);
        let (last, parent) = p.split_last().unwrap();
        if let Some(v) = d.at(parent) {
            js_set(v, last, e["value"].clone());
        }
    } else if let Some(p) = e.get("del") {
        let p = segs(p);
        let (last, parent) = p.split_last().unwrap();
        if let Some(Value::Object(o)) = d.at(parent) {
            o.shift_remove(&last.as_key());
        }
    } else if let Some(p) = e.get("push") {
        if let Some(Value::Array(a)) = d.at(&segs(p)) {
            a.push(e["value"].clone());
        }
    } else if let Some(p) = e.get("splice") {
        if let Some(Value::Array(a)) = d.at(&segs(p)) {
            let at = (e["at"].as_u64().unwrap() as usize).min(a.len());
            let remove = (e["remove"].as_u64().unwrap() as usize).min(a.len() - at);
            let insert: Vec<Value> = e.get("insert").and_then(Value::as_array).cloned().unwrap_or_default();
            a.splice(at..at + remove, insert);
        }
    } else if let Some(id) = e.get("switch") {
        if let Value::Object(doc) = d.root() {
            switch_artboard(doc, id.as_str().unwrap());
        }
    } else {
        panic!("odd edit {e:?}");
    }
}

/// Numbers compared as numbers (the TS side writes 5, a Rust f64 is 5.0).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// Where two documents first differ, for the message.
fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return format!("{path}/{k} only in rust: {}", v.to_string().chars().take(300).collect::<String>()),
                    Some(w) if !same(v, w) => return first_diff(v, w, &format!("{path}/{k}")),
                    _ => {}
                }
            }
            for (k, w) in y {
                if !x.contains_key(k) {
                    return format!("{path}/{k} only in ts: {}", w.to_string().chars().take(300).collect::<String>());
                }
            }
            String::new()
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return format!("{path} has {} items in rust, {} in ts", x.len(), y.len());
            }
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if !same(v, w) {
                    return first_diff(v, w, &format!("{path}/{i}"));
                }
            }
            String::new()
        }
        _ => format!("{path}: rust {}, ts {}", a.to_string().chars().take(300).collect::<String>(), b.to_string().chars().take(300).collect::<String>()),
    }
}

fn steps(s: &Store, ids: &mut HashMap<u64, u64>) -> (Value, Value) {
    let (done, undone) = s.history_list();
    let mut list = |l: Vec<fl_doc::store::HistoryStep>| -> Value {
        Value::Array(l.into_iter().map(|e| {
            let n = ids.len() as u64 + 1;
            let id = *ids.entry(e.id).or_insert(n);
            json!({"id": id, "label": e.label, "at": e.at})
        }).collect())
    };
    let done = list(done);
    let undone = list(undone);
    (done, undone)
}

fn run(name: &str, file: &Value, mutate: bool) {
    let now = Rc::new(Cell::new(1_000_000.0));
    let mut s = Store::new(file["start"].clone());
    let clock = now.clone();
    s.clock = Box::new(move || clock.get());
    if !mutate {
        variations::install(&mut s);
    }
    let mut ids = HashMap::new();
    let mut want_doc = file["start"].clone();
    for (i, (a, want)) in file["actions"].as_array().unwrap().iter().zip(file["after"].as_array().unwrap()).enumerate() {
        match a["do"].as_str().unwrap() {
            "update" => {
                let list = a["edits"].as_array().unwrap().clone();
                s.update(a["label"].as_str().unwrap(), |d| list.iter().for_each(|e| apply_edit(d, e)), UpdateOpts::default());
            }
            "undo" => {
                s.undo();
            }
            "redo" => {
                s.redo();
            }
            "wait" => now.set(now.get() + a["ms"].as_f64().unwrap()),
            other => panic!("{name}: unknown action {other}"),
        }
        now.set(now.get() + 10.0);
        let blocked = s.take_blocked();
        let at = format!("{name}, action {i} ({a})");
        if !want["doc"].is_null() {
            want_doc = want["doc"].clone();
        }
        assert!(same(s.doc(), &want_doc), "{at}: the document differs at {}", first_diff(s.doc(), &want_doc, ""));
        let (done, undone) = steps(&s, &mut ids);
        assert!(same(&done, &want["done"]), "{at}: the steps to undo are {done} but today's are {}", want["done"]);
        assert!(same(&undone, &want["undone"]), "{at}: the steps to redo are {undone} but today's are {}", want["undone"]);
        assert_eq!(s.can_undo(), want["canUndo"].as_bool().unwrap(), "{at}: can undo");
        assert_eq!(s.can_redo(), want["canRedo"].as_bool().unwrap(), "{at}: can redo");
        assert_eq!(blocked.as_deref(), want["blocked"].as_str(), "{at}: the refusal");
    }
}

fn read(p: &PathBuf) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(p).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn files() -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(goldens()).expect("goldens/settle-variations exists (see the generator)").map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().ends_with(".json.gz")).collect();
    names.sort();
    names
}

#[test]
fn every_variations_run_matches_today() {
    let names = files();
    assert!(names.len() >= 48, "expected the variations runs, found {}", names.len());
    for p in &names {
        run(p.file_name().unwrap().to_str().unwrap().trim_end_matches(".json.gz"), &read(p), false);
    }
}

/// Without the settler and guard the runs must NOT match: the goldens really do depend on them.
#[test]
fn the_runs_need_the_settler() {
    let mut failed = 0;
    let names = files();
    for p in &names {
        let file = read(p);
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if std::panic::catch_unwind(|| run(&name, &file, true)).is_err() {
            failed += 1;
        }
    }
    assert!(failed >= names.len() - 2, "only {failed} of {} runs depend on the settler", names.len());
}
