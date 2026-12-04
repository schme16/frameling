//! offset.rs held to what today's TypeScript gives (native/goldens/geom/offset), numbers within 1e-9.

use fl_doc::offset::*;
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;

const TOL: f64 = 1e-9;

fn cases(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/offset").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    match serde_json::from_str::<Value>(&text).unwrap()["cases"].take() {
        Value::Array(a) => a,
        _ => panic!("no cases"),
    }
}

fn off(j: &Value) -> Option<Offset> {
    if j.is_null() { None } else { Some(Offset { x: j["x"].as_f64().unwrap(), y: j["y"].as_f64().unwrap() }) }
}
fn joff(o: Option<Offset>) -> Value {
    o.map_or(Value::Null, |o| json!({ "x": o.x, "y": o.y }))
}
fn same(got: &Value, want: &Value, what: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!(a == b || (a - b).abs() <= TOL * 1f64.max(a.abs()).max(b.abs()), "{what}: got {a}, want {b}");
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{what}: keys");
            for (k, x) in a {
                same(x, &b[k], &format!("{what}.{k}"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{what}: length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                same(x, y, &format!("{what}[{i}]"));
            }
        }
        _ => assert_eq!(got, want, "{what}"),
    }
}

#[test]
fn clean_offset_matches() {
    let cs = cases("clean_offset");
    assert!(cs.len() >= 100);
    for (i, c) in cs.iter().enumerate() {
        same(&joff(clean_offset(&c["v"])), &c["out"], &format!("clean_offset case {i}"));
    }
}

#[test]
fn add_mix_snap_match() {
    for (i, c) in cases("add_offsets").iter().enumerate() {
        same(&joff(add_offsets(off(&c["a"]), off(&c["b"]))), &c["out"], &format!("add_offsets case {i}"));
    }
    for (i, c) in cases("mix_offsets").iter().enumerate() {
        same(&joff(mix_offsets(off(&c["a"]), off(&c["b"]), c["t"].as_f64().unwrap())), &c["out"], &format!("mix_offsets case {i}"));
    }
    for (i, c) in cases("snap_offset").iter().enumerate() {
        same(&joff(snap_offset(off(&c["o"]), c["pixelSize"].as_f64().unwrap())), &c["out"], &format!("snap_offset case {i}"));
    }
}

#[test]
fn matrix_and_cel_match() {
    for (i, c) in cases("matrix").iter().enumerate() {
        let o = off(&c["o"]);
        assert_eq!(is_moved(o), c["moved"].as_bool().unwrap(), "is_moved case {i}");
        same(&offset_matrix(o).map_or(Value::Null, |m| json!(m)), &c["out"], &format!("matrix case {i}"));
    }
    for (i, c) in cases("offset_of").iter().enumerate() {
        let cel = if c["cel"].is_null() { None } else { Some(&c["cel"]) };
        same(&joff(offset_of(cel)), &c["out"], &format!("offset_of case {i}"));
    }
}

#[test]
fn can_offset_matches() {
    for (i, c) in cases("can_offset").iter().enumerate() {
        assert_eq!(can_offset(&c["layer"]), c["out"].as_bool().unwrap(), "can_offset case {i}");
    }
}

#[test]
fn uses_cel_offsets_and_version_match() {
    let cs = cases("uses_cel_offsets");
    assert!(cs.len() >= 80);
    for (i, c) in cs.iter().enumerate() {
        assert_eq!(uses_cel_offsets(&c["doc"]), c["uses"].as_bool().unwrap(), "uses_cel_offsets case {i}");
        assert_eq!(version_for(&c["doc"]) as u64, c["version"].as_u64().unwrap(), "version_for case {i}");
    }
}
