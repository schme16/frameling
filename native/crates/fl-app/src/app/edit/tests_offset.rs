//! Offset path held to what today's TypeScript makes (`native/goldens/geom/editops/offset`, from `test/native/editops.gen.test.ts`).

use super::offset_path::*;
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;

fn close(got: &Value, want: &Value, at: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= 1e-6 * 1f64.max(a.abs()).max(b.abs()), "{at}: got {a}, want {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: list length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                close(x, y, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut ka: Vec<_> = a.keys().collect();
            let mut kb: Vec<_> = b.keys().collect();
            ka.sort();
            kb.sort();
            assert_eq!(ka, kb, "{at}: keys");
            for k in a.keys() {
                close(&a[k], &b[k], &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{at}"),
    }
}

#[test]
fn growing_and_shrinking_shapes_makes_todays_shapes() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/editops/offset.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert!(cases.len() >= 36);
    let mut made_some = 0;
    for (i, c) in cases.iter().enumerate() {
        let shapes: Vec<Value> = c["shapes"].as_array().unwrap().clone();
        let ids: HashSet<String> = c["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let d = c["d"].as_f64().unwrap();
        let corners = if c["corners"] == "sharp" { Corners::Sharp } else { Corners::Round };
        let n = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let count = n.clone();
        fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
            count.set(count.get() + 1);
            format!("{p}u{}", count.get())
        })));
        let keep = if c["keep"].as_str() == Some("copy") { super::offset_path::Keep::Copy } else { super::offset_path::Keep::Replace };
        let got = super::offset_path::offset_shapes(&shapes, &ids, d, corners, keep);
        fl_doc::doc::set_uid_source(None);
        match (&c["out"], got) {
            (Value::String(w), Err(p)) => assert_eq!(*w == "gone", p == Problem::Gone, "case {i}: problem"),
            (Value::Object(w), Ok(o)) => {
                made_some += 1;
                assert_eq!(o.made as u64, w["made"].as_u64().unwrap(), "case {i}: made");
                assert_eq!(o.gone as u64, w["gone"].as_u64().unwrap(), "case {i}: gone");
                assert_eq!(o.skipped as u64, w["skipped"].as_u64().unwrap(), "case {i}: skipped");
                close(&Value::Array(o.shapes), &w["shapes"], &format!("case {i}"));
                assert_eq!(serde_json::json!(o.ids), w["ids"], "case {i}: the shapes to pick");
            }
            (w, g) => panic!("case {i}: want {w}, got ok={}", g.is_ok()),
        }
    }
    assert!(made_some > 10);
}
