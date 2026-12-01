//! A file saved by one app opens in the other, the same (`test/native/save-roundtrip.test.ts` is the other half).
//!
//! - `opens_what_electron_saved`: today's TypeScript saved every example drawing into `native/target/saved-by-electron`, with what
//!   its own loader reads back from it; each is opened here and held to that.
//! - `saved_by_the_app`: every example is saved through the app's own Save (copy, worker, atomic write) into
//!   `native/target/saved-by-app`, for today's loader to open.
//!
//! Both skip when the folder they need is not there yet (run the vitest file first).

use super::saver::{Job, Outcome, Purpose, Worker};
use super::snapshot::{Progress, SLICE, SnapJob};
use super::templates;
use fl_doc::store::Store;
use fl_format::load::{Blobs, fnv1a, load_file};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

fn target() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target")
}

/// The document with each pixel placeholder as its length and checksum, the way the TypeScript test writes it.
fn plain(doc: &Value, blobs: &Blobs) -> Value {
    match doc {
        Value::Object(m) if m.len() == 1 && m.contains_key("$blob") => {
            let bytes = &blobs[m["$blob"].as_str().unwrap()];
            json!({"bytes": bytes.len(), "fnv": fnv1a(bytes)})
        }
        Value::Object(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), plain(v, blobs))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|v| plain(v, blobs)).collect()),
        v => v.clone(),
    }
}

/// Equal, with numbers compared as numbers (1 and 1.0 are the same here, as in JavaScript).
fn same(a: &Value, b: &Value, at: &str) -> Result<(), String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => Ok(()),
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => same(p, q, &format!("{at}.{k}"))?,
                    _ => return Err(format!("{at}.{k} is only on one side")),
                }
            }
            Ok(())
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().try_for_each(|(i, (p, q))| same(p, q, &format!("{at}[{i}]"))),
        _ if a == b => Ok(()),
        _ => Err(format!("{at}: {a} against {b}")),
    }
}

#[test]
fn opens_what_electron_saved() {
    let dir = target().join("saved-by-electron");
    let Ok(rd) = std::fs::read_dir(&dir) else { return eprintln!("skipped: run `npx vitest run test/native/save-roundtrip.test.ts` first") };
    let mut n = 0;
    for e in rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "frameling")) {
        let path = e.path();
        let loaded = load_file(&std::fs::read(&path).unwrap()).unwrap_or_else(|p| panic!("{} would not open: {}", path.display(), p.message));
        let expected: Value = serde_json::from_str(&std::fs::read_to_string(path.with_extension("expected.json")).unwrap()).unwrap();
        if let Err(why) = same(&plain(&loaded.doc, &loaded.blobs), &expected, "doc") {
            panic!("{} opens differently from today's loader: {why}", path.display());
        }
        n += 1;
    }
    assert!(n >= 20, "only {n} files were checked");
}

#[test]
fn saved_by_the_app() {
    let dir = target().join("saved-by-app");
    std::fs::create_dir_all(&dir).unwrap();
    for t in templates::all() {
        let (doc, blobs) = t.make();
        let mut store = Store::new(doc.clone());
        store.load(doc, blobs, None, None);
        let mut job = SnapJob::begin(&store, false, 0);
        let snap = loop {
            if let Progress::Done(s) = job.step(&store, SLICE) {
                break *s;
            }
        };
        let path = dir.join(format!("{}.frameling", t.id));
        let job = Job { purpose: Purpose::Save { path: Some(path.clone()), suggested: t.id.clone(), start_dir: dir.clone(), old_path: None }, snap, plain: false, app: "round trip".into() };
        let w = Worker::start(job, || {});
        let out = loop {
            if let Some(o) = w.poll() {
                break o;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(matches!(out, Outcome::Saved { .. }), "{}: {out:?}", t.id);
        // And it opens again here, the same.
        let again = load_file(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(again.doc["name"], store.doc()["name"], "{}", t.id);
    }
}
