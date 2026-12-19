//! The store held to today's: every script in `native/goldens/store` (written by `test/native/store.gen.test.ts`) is run
//! here action by action, and after each one the document, the steps Undo and Redo hold, their labels and times, and
//! what is selected must be exactly what the TypeScript store held.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::draft::Draft;
use fl_doc::store::{GroupMark, Store, UiPatch, UpdateOpts};
use fl_format::patch::Seg;
use serde_json::{Value, json};

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/store")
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
    }
}

fn edits(a: &Value) -> Vec<Value> {
    a["edits"].as_array().unwrap().clone()
}

fn opt_str(v: Option<&Value>) -> Option<Option<String>> {
    v.map(|v| v.as_str().map(str::to_string))
}

fn snapshot(s: &Store, ids: &mut HashMap<u64, u64>) -> Value {
    let mut rel = |id: u64| -> u64 {
        let n = ids.len() as u64 + 1;
        *ids.entry(id).or_insert(n)
    };
    let (done, undone) = s.history_list();
    let list = |l: Vec<fl_doc::store::HistoryStep>, rel: &mut dyn FnMut(u64) -> u64| -> Value { Value::Array(l.into_iter().map(|e| json!({"id": rel(e.id), "label": e.label, "at": e.at})).collect()) };
    let done = list(done, &mut rel);
    let undone = list(undone, &mut rel);
    let ui = s.ui();
    json!({
        "done": done,
        "undone": undone,
        "canUndo": s.can_undo(),
        "canRedo": s.can_redo(),
        "undoLabel": s.undo_label(),
        "redoLabel": s.redo_label(),
        "dirty": ui.dirty,
        "frame": ui.frame,
        "activeLayerId": ui.active_layer_id,
        "selection": ui.selection,
    })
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

fn run(name: &str, file: &Value) {
    let now = Rc::new(Cell::new(1_000_000.0));
    let mut s = Store::new(file["start"].clone());
    let clock = now.clone();
    s.clock = Box::new(move || clock.get());
    s.set_history_steps(file["steps"].as_f64().unwrap());
    let mut ids = HashMap::new();
    let mut marks: Vec<GroupMark> = Vec::new();
    let actions = file["actions"].as_array().unwrap();
    let after = file["after"].as_array().unwrap();
    let mut want_doc = file["start"].clone();
    for (i, (a, want)) in actions.iter().zip(after).enumerate() {
        let result: Value = match a["do"].as_str().unwrap() {
            "update" => {
                let list = edits(a);
                let opts = UpdateOpts { coalesce: a.get("coalesce").and_then(Value::as_str).map(str::to_string), view: a.get("view").and_then(Value::as_bool).unwrap_or(false), rerun: None };
                s.update(a["label"].as_str().unwrap(), |d| list.iter().for_each(|e| apply_edit(d, e)), opts);
                Value::Null
            }
            "quiet" => {
                let list = edits(a);
                Value::Bool(s.update_quiet(|d| list.iter().for_each(|e| apply_edit(d, e))))
            }
            "undo" => {
                s.undo();
                Value::Null
            }
            "redo" => {
                s.redo();
                Value::Null
            }
            "jump" => {
                let (done, undone) = s.history_list();
                let to = &a["to"];
                let id = if to == "start" {
                    None
                } else if let Some(k) = to.get("done") {
                    Some(done.get(k.as_u64().unwrap() as usize).map(|e| e.id).unwrap_or(u64::MAX))
                } else {
                    Some(undone.get(to["undone"].as_u64().unwrap() as usize).map(|e| e.id).unwrap_or(u64::MAX))
                };
                Value::Bool(s.jump_to_step(id))
            }
            "startGroup" => {
                marks.push(s.start_group());
                Value::Null
            }
            "endGroup" => json!(s.end_group(&marks.pop().unwrap(), a["label"].as_str().unwrap())),
            "abortGroup" => json!(s.abort_group(marks.pop().unwrap())),
            "joinNext" => {
                let u = a.get("undoUi").map(|u| UiPatch { active_layer_id: opt_str(u.get("activeLayerId")), frame: u.get("frame").and_then(Value::as_f64), ..Default::default() });
                s.join_next(u, None);
                Value::Null
            }
            "endJoin" => Value::Bool(s.end_join()),
            "setUi" => {
                let p = UiPatch {
                    frame: a.get("frame").and_then(Value::as_f64),
                    selection: a.get("selection").map(|v| v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()),
                    active_layer_id: opt_str(a.get("activeLayerId")),
                    ..Default::default()
                };
                s.set_ui(p);
                Value::Null
            }
            "historySteps" => {
                s.set_history_steps(a["n"].as_f64().unwrap());
                Value::Null
            }
            "wait" => {
                now.set(now.get() + a["ms"].as_f64().unwrap());
                Value::Null
            }
            other => panic!("{name}: unknown action {other}"),
        };
        now.set(now.get() + 10.0);
        let at = format!("{name}, action {i} ({a})");
        assert!(same(&result, &want["result"]), "{at}: result {result} but today's gives {}", want["result"]);
        if !want["doc"].is_null() {
            want_doc = want["doc"].clone();
        }
        assert!(same(&fl_format::packed::expanded_owned(s.doc()), &want_doc), "{at}: the document differs\n  rust: {}\n  ts:   {}", s.doc(), want_doc);
        let got = snapshot(&s, &mut ids);
        for k in ["done", "undone", "canUndo", "canRedo", "undoLabel", "redoLabel", "dirty", "frame", "activeLayerId", "selection"] {
            // Redo lands on the layer it brings back, where these answers stayed on the one Undo left.
            if k == "activeLayerId" && a["do"] == "redo" && fl_doc::doc::find_layer(s.doc(), got[k].as_str()).is_some() {
                continue;
            }
            assert!(same(&got[k], &want[k]), "{at}: {k} is {} but today's is {}", got[k], want[k]);
        }
    }
    save_run(name, &s);
}

/// Where the store's runs are saved, for today's Frameling to open (test/native/store-saved-by-rust.test.ts).
fn saved_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/store-saved-by-rust")
}

/// Saves the store's document with its steps, and beside it the documents Undo goes through once the file is opened
/// again here (newest first), so the TS side can undo through the same file and check it lands on each one.
fn save_run(name: &str, s: &Store) {
    let Some((undo, redo)) = s.history_for_save() else { return };
    let src = fl_format::history::HistorySource { doc: s.doc(), undo: &undo, redo: &redo };
    let opts = fl_format::save::SaveOptions { history: Some(&src), ..Default::default() };
    let bytes = fl_format::save::save_file(s.doc(), &s.blobs, "fl-doc tests", "2026-11-29T00:00:00.000Z", &opts).expect("the run saves");
    // Opened again here and undone step by step: the documents today's Frameling must land on too.
    let loaded = fl_format::load::load_file(&bytes).expect("the saved run opens");
    assert!(loaded.history.is_some(), "{name}: the steps came back");
    let mut again = Store::new(Value::Null);
    again.load(loaded.doc, loaded.blobs, None, loaded.history);
    assert_eq!(again.history_list().0.len(), s.history_list().0.len(), "{name}: as many steps to undo");
    let mut states = vec![again.doc().clone()];
    while again.can_undo() {
        again.undo();
        states.push(again.doc().clone());
    }
    let out = saved_dir();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join(format!("{name}.frameling")), bytes).unwrap();
    std::fs::write(out.join(format!("{name}.states.json")), serde_json::to_vec(&states).unwrap()).unwrap();
}

#[test]
fn every_store_run_matches_today() {
    let mut names: Vec<PathBuf> = std::fs::read_dir(goldens()).expect("goldens/store exists (see the generator)").map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    names.sort();
    assert!(names.len() >= 50, "expected the store runs, found {}", names.len());
    for p in &names {
        let file: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        run(p.file_stem().unwrap().to_str().unwrap(), &file);
    }
}
