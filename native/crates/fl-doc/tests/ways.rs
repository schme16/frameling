//! The four ways to build a sprite held to today's TypeScript (`test/native/pixelrest2.gen.test.ts` writes `native/goldens/pixelrest2/ways.json.gz`).

use fl_doc::boards::way::*;
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest2/ways.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Equal as documents, with numbers compared as numbers.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn counter() {
    let n = std::cell::Cell::new(0u32);
    fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
        n.set(n.get() + 1);
        format!("{p}{}", n.get())
    })));
}

fn first_diff(a: &Value, b: &Value, at: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) if !same(v, w) => return first_diff(v, w, &format!("{at}.{k}")),
                    None => return format!("{at}.{k} is extra"),
                    _ => {}
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{at}.{k} is missing")).unwrap_or_default()
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find(|(_, (p, q))| !same(p, q)).map(|(i, (p, q))| first_diff(p, q, &format!("{at}[{i}]"))).unwrap_or_default(),
        _ => format!("{at}: got {a}, want {b}"),
    }
}

#[test]
fn what_a_sprite_is_and_what_each_move_does_to_it_is_todays() {
    let g = golden();
    let mut moves = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let doc = &c["doc"];
        assert_eq!(way_of(doc).id(), c["way"].as_str().unwrap(), "{name}: way");
        assert_eq!(infer_way(doc).id(), c["inferred"].as_str().unwrap(), "{name}: inferred");
        assert_eq!(chip_label(doc), c["chip"].as_str().unwrap(), "{name}: chip");
        assert_eq!(total_frames(doc), c["frames"].as_f64().unwrap(), "{name}: frames");
        for (got, want) in way_choices(doc).iter().zip(c["choices"].as_array().unwrap()) {
            assert_eq!(got.way.id(), want["way"].as_str().unwrap());
            assert_eq!(got.detail, want["detail"].as_str().unwrap(), "{name}: detail of {}", got.way.id());
            assert_eq!(got.off.as_deref(), want["off"].as_str(), "{name}: off for {}", got.way.id());
            assert_eq!(got.current, want["current"].as_bool().unwrap());
        }
        for to in Way::ALL {
            let want = &c["results"][to.id()];
            let mut d = doc.clone();
            counter();
            let r = convert_way(&mut d, to, &mut Vec::new());
            fl_doc::doc::set_uid_source(None);
            let (ok, text) = match &r {
                Change::Ok(t) => (true, t.clone()),
                Change::Problem(t) => (false, t.clone()),
            };
            assert_eq!(ok, want["change"]["ok"].as_bool().unwrap(), "{name} -> {}: {text}", to.id());
            assert_eq!(text, want["change"][if ok { "note" } else { "problem" }].as_str().unwrap(), "{name} -> {}", to.id());
            assert!(same(&d, &want["doc"]), "{name} -> {}: {}", to.id(), first_diff(&d, &want["doc"], ""));
            moves += 1;
        }
    }
    assert!(moves >= 48);
}
