//! The settlers held to today's: pairs (`src/timeline/pairs.ts`), a still gaining frames (`src/animation/settle.ts`) and
//! text on a path (`src/text/onPathSettle.ts`). The files in `native/goldens/settle` are written by
//! `test/native/settle.gen.test.ts`: scripts of edits run through today's store, and the pure functions called one by one.
//!
//! Documents, steps, labels and ids must match exactly. Curve numbers are rounded to two decimals by the maths itself,
//! so they match exactly too; the transform matrix is compared exactly as well (see `TRIG_TOLERANCE`).

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::doc::{set_uid_source, BlobCopy};
use fl_doc::draft::{produce, Draft};
use fl_doc::on_path::{curve_in_text_space, curve_of_shape, invert, same_curve, transform_matrix, Curve, SAME_EPS};
use fl_doc::settle::animation::{settle_animation, still_gained_frames};
use fl_doc::settle::pairs::{mirror_cels, settle_pairs};
use fl_doc::settle::path_text::settle_path_text;
use fl_doc::settle::add_app_settlers;
use fl_doc::store::{Before, SettleContext, Store, UpdateOpts};
use fl_format::load::{fnv1a, Blobs};
use fl_format::patch::{Op, Patch, Seg};
use serde_json::{json, Value};

/// How far a number from the trigonometry may be from today's. Zero: the same fdlibm gives the same bits.
const TRIG_TOLERANCE: f64 = 0.0;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/settle")
}

fn read(path: &PathBuf) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn files(prefix: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir()).expect("goldens/settle exists (see the generator)").map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_str().unwrap().starts_with(prefix)).collect();
    out.sort();
    out
}

fn name_of(p: &PathBuf) -> String {
    p.file_name().unwrap().to_str().unwrap().trim_end_matches(".json.gz").to_string()
}

/// A counter for ids, the same one the generator uses.
fn counting_ids() {
    let n = Rc::new(Cell::new(0u64));
    set_uid_source(Some(Box::new(move |prefix| {
        n.set(n.get() + 1);
        format!("{prefix}#{}", n.get())
    })));
}

/// `{ $fill: [length, seed] }` in a pixel drawing becomes a byte array in `blobs` and the placeholder in the document.
fn materialise(v: &mut Value, blobs: &mut Blobs) {
    match v {
        Value::Object(o) => {
            if o.get("kind").and_then(Value::as_str) == Some("pixel") {
                if let Some(Value::Object(fill)) = o.get("pixels") {
                    if let Some(Value::Array(a)) = fill.get("$fill") {
                        let (len, seed) = (a[0].as_u64().unwrap() as usize, a[1].as_u64().unwrap());
                        let id = o["id"].as_str().unwrap().to_string();
                        let bytes: Vec<u8> = (0..len as u64).map(|i| ((i * 31 + seed) & 255) as u8).collect();
                        let key = format!("drawing:{id}");
                        blobs.insert(key.clone(), bytes);
                        o.insert("pixels".into(), json!({"$blob": key}));
                    }
                }
            }
            o.values_mut().for_each(|x| materialise(x, blobs));
        }
        Value::Array(a) => a.iter_mut().for_each(|x| materialise(x, blobs)),
        _ => {}
    }
}

fn made(v: &Value, blobs: &mut Blobs) -> Value {
    let mut v = v.clone();
    materialise(&mut v, blobs);
    v
}

/// The document as the generator writes it: byte arrays as `{ bytes, fnv }`.
fn plain(v: &Value, blobs: &Blobs) -> Value {
    match v {
        Value::Object(o) if o.len() == 1 && o.contains_key("$blob") => {
            let bytes = blobs.get(o["$blob"].as_str().unwrap()).map(Vec::as_slice).unwrap_or(&[]);
            json!({"bytes": bytes.len(), "fnv": fnv1a(bytes)})
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), plain(x, blobs))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|x| plain(x, blobs)).collect()),
        _ => v.clone(),
    }
}

/// Numbers compared as numbers (the TS side writes 5, a Rust f64 is 5.0), within `tol`.
fn same_tol(a: &Value, b: &Value, tol: f64) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            x == y || (x - y).abs() <= tol
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_tol(p, q, tol)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_tol(v, w, tol))),
        _ => a == b,
    }
}

fn same(a: &Value, b: &Value) -> bool {
    same_tol(a, b, 0.0)
}

fn segs(p: &Value) -> Vec<Seg> {
    p.as_array().unwrap().iter().map(|s| match s {
        Value::Number(n) => Seg::Index(n.as_i64().unwrap()),
        Value::String(k) => Seg::Key(k.clone()),
        _ => panic!("odd path step {s}"),
    }).collect()
}

fn patches_of(v: &Value) -> Vec<Patch> {
    v.as_array().unwrap().iter().map(|p| Patch { op: Op::Replace, path: segs(&p["path"]), value: Some(Value::Null) }).collect()
}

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

fn apply_edit(d: &mut Draft, e: &Value, blobs: &mut Blobs) {
    let e = e.as_object().unwrap();
    if let Some(p) = e.get("set") {
        let p = segs(p);
        let (last, parent) = p.split_last().unwrap();
        let value = made(&e["value"], blobs);
        if let Some(v) = d.at(parent) {
            js_set(v, last, value);
        }
    } else if let Some(p) = e.get("del") {
        let p = segs(p);
        let (last, parent) = p.split_last().unwrap();
        if let Some(Value::Object(o)) = d.at(parent) {
            o.shift_remove(&last.as_key());
        }
    } else if let Some(p) = e.get("push") {
        let value = made(&e["value"], blobs);
        if let Some(Value::Array(a)) = d.at(&segs(p)) {
            a.push(value);
        }
    } else if let Some(p) = e.get("splice") {
        let insert: Vec<Value> = e.get("insert").and_then(Value::as_array).map(|l| l.iter().map(|x| made(x, blobs)).collect()).unwrap_or_default();
        if let Some(Value::Array(a)) = d.at(&segs(p)) {
            let at = (e["at"].as_u64().unwrap() as usize).min(a.len());
            let remove = (e["remove"].as_u64().unwrap() as usize).min(a.len() - at);
            a.splice(at..at + remove, insert);
        }
    }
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
    json!({"done": done, "undone": undone, "canUndo": s.can_undo(), "canRedo": s.can_redo(), "undoLabel": s.undo_label(), "redoLabel": s.redo_label(), "dirty": s.ui().dirty})
}

fn run_script(name: &str, file: &Value) {
    counting_ids();
    let now = Rc::new(Cell::new(1_000_000.0));
    let mut blobs = Blobs::new();
    let start = made(&file["start"], &mut blobs);
    let mut s = Store::new(start);
    s.blobs = blobs;
    add_app_settlers(&mut s);
    let clock = now.clone();
    s.clock = Box::new(move || clock.get());
    let mut ids = HashMap::new();
    let mut want_doc = plain(&fl_format::packed::expanded_owned(s.doc()), &s.blobs);
    for (i, (a, want)) in file["actions"].as_array().unwrap().iter().zip(file["after"].as_array().unwrap()).enumerate() {
        match a["do"].as_str().unwrap() {
            "update" => {
                let list = a["edits"].as_array().unwrap().clone();
                // The byte arrays an edit brings are made first, so the settlers can find them.
                let mut blobs = std::mem::take(&mut s.blobs);
                let mut seen = Blobs::new();
                for e in &list {
                    for k in ["value"] {
                        if let Some(v) = e.get(k) {
                            let _ = made(v, &mut seen);
                        }
                    }
                    if let Some(l) = e.get("insert").and_then(Value::as_array) {
                        l.iter().for_each(|x| drop(made(x, &mut seen)));
                    }
                }
                blobs.extend(seen);
                s.blobs = blobs;
                let mut scratch = Blobs::new();
                s.update(a["label"].as_str().unwrap(), |d| list.iter().for_each(|e| apply_edit(d, e, &mut scratch)), UpdateOpts::default());
            }
            "undo" => s.undo(),
            "redo" => s.redo(),
            other => panic!("{name}: unknown action {other}"),
        }
        now.set(now.get() + 10.0);
        let at = format!("{name}, action {i} ({a})");
        let got_doc = plain(&fl_format::packed::expanded_owned(s.doc()), &s.blobs);
        if !want["doc"].is_null() {
            want_doc = want["doc"].clone();
        }
        assert!(same(&got_doc, &want_doc), "{at}: the document differs\n  rust: {got_doc}\n  ts:   {want_doc}");
        let got = snapshot(&s, &mut ids);
        for k in ["done", "undone", "canUndo", "canRedo", "undoLabel", "redoLabel", "dirty"] {
            assert!(same(&got[k], &want[k]), "{at}: {k} is {} but today's is {}", got[k], want[k]);
        }
    }
    set_uid_source(None);
}

#[test]
fn every_script_matches_today() {
    let list = files("script-");
    assert!(list.len() >= 50, "expected the scripts, found {}", list.len());
    for p in &list {
        run_script(&name_of(p), &read(p));
    }
}

fn recipe_result(doc: &Value, recipe: Option<Box<dyn FnOnce(&mut Draft)>>) -> Option<Value> {
    let recipe = recipe?;
    let mut d = doc.clone();
    let _ = produce(&mut d, recipe);
    Some(d)
}

#[test]
fn still_gained_frames_matches_today() {
    let cases = read(&dir().join("pure-animation.json.gz"));
    let list = cases.as_array().unwrap();
    assert!(list.len() > 1000);
    let mut yes = 0;
    for c in list {
        if c.get("noContext").is_some() {
            // Without a context the TypeScript says no; the Rust one is always given one.
            assert_eq!(c["want"], json!(false));
            continue;
        }
        let (doc, before, patches) = (c["doc"].clone(), c["before"].clone(), patches_of(&c["patches"]));
        let got = still_gained_frames(&doc, &patches, || &before);
        assert_eq!(Value::Bool(got), c["want"], "still_gained_frames on {c}");
        yes += got as usize;
        let given = Before::given(before.clone());
        let copies = Default::default();
        let ctx = SettleContext { patches: &patches, before: &given, blob_copies: &copies };
        let recipe = settle_animation(&doc, &ctx);
        assert_eq!(recipe.is_none(), c["isNull"].as_bool().unwrap(), "settle_animation on {c}");
        match recipe_result(&doc, recipe) {
            Some(d) => assert!(same(&d, &c["settled"]), "settle_animation on {c}: got {d}"),
            None => assert!(c["settled"].is_null()),
        }
    }
    assert!(yes > 10, "the grid has real yeses ({yes})");
}

#[test]
fn mirror_cels_matches_today() {
    let cases = read(&dir().join("pure-mirror.json.gz"));
    let list = cases.as_array().unwrap();
    assert!(list.len() >= 25);
    for c in list {
        counting_ids();
        let name = c["name"].as_str().unwrap();
        let mut blobs = Blobs::new();
        let doc = made(&c["doc"], &mut blobs);
        let (lead, follow, was_lead, was_follow) = (made(&c["lead"], &mut blobs), made(&c["follow"], &mut blobs), made(&c["was"]["lead"], &mut blobs), made(&c["was"]["follow"], &mut blobs));
        let mut copies: Vec<BlobCopy> = Vec::new();
        let m = mirror_cels(&doc, &lead, &follow, &was_lead, &was_follow, &mut copies);
        copies.iter().for_each(|c| c.apply(&mut blobs));
        let got = plain(&json!({"cels": m.cels, "add": m.add}), &blobs);
        assert!(same(&got, &c["want"]), "{name}: rust {got}\n  ts   {}", c["want"]);
        set_uid_source(None);
    }
}

#[test]
fn settle_pairs_matches_today() {
    let cases = read(&dir().join("pure-pairs.json.gz"));
    let list = cases.as_array().unwrap();
    assert!(list.len() >= 6);
    for c in list {
        counting_ids();
        let name = c["name"].as_str().unwrap();
        let mut blobs = Blobs::new();
        let doc = made(&c["doc"], &mut blobs);
        let patches = patches_of(&c["patches"]);
        let given = Before::given(made(&c["before"], &mut blobs));
        let copies = Default::default();
        let ctx = SettleContext { patches: &patches, before: &given, blob_copies: &copies };
        let recipe = settle_pairs(&doc, &ctx);
        assert_eq!(recipe.is_some(), c["settled"].as_bool().unwrap(), "{name}: whether it settles");
        let got = recipe_result(&doc, recipe).unwrap_or_else(|| doc.clone());
        copies.borrow().iter().for_each(|c: &BlobCopy| c.apply(&mut blobs));
        let got = plain(&got, &blobs);
        assert!(same(&got, &c["want"]), "{name}: rust {got}\n  ts   {}", c["want"]);
        set_uid_source(None);
    }
}

#[test]
fn settle_path_text_matches_today() {
    let cases = read(&dir().join("pure-pathText.json.gz"));
    let list = cases.as_array().unwrap();
    assert!(list.len() >= 6);
    for c in list {
        let name = c["name"].as_str().unwrap();
        let mut blobs = Blobs::new();
        let doc = made(&c["doc"], &mut blobs);
        let patches = patches_of(&c["patches"]);
        let given = Before::given(doc.clone());
        let copies = Default::default();
        let ctx = SettleContext { patches: &patches, before: &given, blob_copies: &copies };
        let recipe = settle_path_text(&doc, &ctx);
        assert_eq!(recipe.is_some(), c["settled"].as_bool().unwrap(), "{name}: whether it settles");
        let got = recipe_result(&doc, recipe);
        match got {
            Some(d) => assert!(same(&plain(&d, &blobs), &c["want"]), "{name}: rust {d}\n  ts   {}", c["want"]),
            None => assert!(c["want"].is_null(), "{name}"),
        }
    }
}

fn mat_of(v: &Value) -> [f64; 6] {
    let a = v.as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}

#[test]
fn curves_match_today() {
    let groups = read(&dir().join("pure-curves.json.gz"));
    let mut seen = 0;
    for g in groups.as_array().unwrap() {
        let which = g["fn"].as_str().unwrap();
        for c in g["cases"].as_array().unwrap() {
            seen += 1;
            match which {
                "curveOfShape" => {
                    let got = curve_of_shape(&c["shape"]).map(|c| c.to_value());
                    let want = if c["want"].is_null() { None } else { Some(c["want"].clone()) };
                    assert!(got.as_ref().zip(want.as_ref()).is_none_or(|(a, b)| same(a, b)) && got.is_some() == want.is_some(), "curveOfShape on {}: got {got:?}", c["shape"]);
                }
                "curveInTextSpace" => {
                    let (curve, m) = (Curve::from_value(&c["curve"]), mat_of(&c["mat"]));
                    let got = curve_in_text_space(&curve, &m).to_value();
                    assert!(same(&got, &c["want"]), "curveInTextSpace on {c}: got {got}");
                    let inv = invert(&m);
                    assert!(same(&json!(inv), &c["inverse"]), "invert on {c}: got {inv:?}");
                }
                "transformMatrix" => {
                    let got = transform_matrix(&c["t"], (0.0, 0.0));
                    assert!(same_tol(&json!(got), &c["want"], TRIG_TOLERANCE), "transformMatrix on {c}: got {got:?}");
                }
                "sameCurve" => {
                    let got = same_curve(&Curve::from_value(&c["a"]), &Curve::from_value(&c["b"]), SAME_EPS);
                    assert_eq!(Value::Bool(got), c["want"], "sameCurve on {c}");
                }
                other => panic!("unknown {other}"),
            }
        }
    }
    assert!(seen > 200, "{seen} curve cases");
}
