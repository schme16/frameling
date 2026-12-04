//! page_resize.rs held to what today's TypeScript gives (native/goldens/geom/pageresize), numbers within 1e-9.

use fl_doc::page_resize::*;
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn cases() -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/pageresize/resize.json.gz");
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    match serde_json::from_str::<Value>(&text).unwrap()["cases"].take() {
        Value::Array(a) => a,
        _ => panic!("no cases"),
    }
}

fn same(got: &Value, want: &Value, what: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!(a == b || (a - b).abs() <= 1e-9 * 1f64.max(a.abs()).max(b.abs()), "{what}: got {a}, want {b}");
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut ka: Vec<_> = a.keys().collect();
            let mut kb: Vec<_> = b.keys().collect();
            ka.sort();
            kb.sort();
            assert_eq!(ka, kb, "{what}: keys");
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
fn resizing_the_canvas_and_scaling_the_artwork_match() {
    let kinds = ShapeKinds::new();
    let cs = cases();
    assert!(cs.len() > 20);
    for (i, c) in cs.iter().enumerate() {
        let (w, h) = (c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap());
        assert!(!has_pixel_art(&c["doc"]));
        let r = resize_canvas(&c["doc"], &kinds, w, h, c["anchor"].as_str().unwrap());
        same(&r.doc, &c["canvas"]["doc"], &format!("canvas case {i}"));
        assert_eq!(r.cropped, c["canvas"]["notes"].as_array().unwrap().iter().any(|n| n == "cropped"), "canvas case {i}: cropped note");
        let r = scale_artwork(&c["doc"], &kinds, w, h);
        same(&r.doc, &c["scale"]["doc"], &format!("scale case {i}"));
    }
}
