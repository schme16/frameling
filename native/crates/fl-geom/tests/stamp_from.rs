//! Brushes made from a selection on a vector layer, held to today's TypeScript (`test/native/pixelrest3.gen.test.ts` writes
//! `native/goldens/pixelrest3/stamps.json.gz`).

use fl_format::types::Shape;
use fl_geom::merge::item;
use fl_geom::outline::stroke_outline_whole;
use fl_geom::shape_util::Env;
use fl_geom::stamp_from::vector_stamp_from;
use serde_json::Value;
use std::io::Read;

fn golden() -> Vec<Value> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest3/stamps.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_stamp_from_shapes_is_what_todays_makes() {
    let cases = golden();
    assert!(cases.len() > 20);
    let mut made = 0;
    for (n, c) in cases.iter().enumerate() {
        let shapes: Vec<_> = c["shapes"].as_array().unwrap().iter().map(|s| item(serde_json::from_value::<Shape>(s.clone()).unwrap_or_else(|e| panic!("case {n}: {e}")))).collect();
        let outline = |s: &fl_format::types::StrokeShape| stroke_outline_whole(s);
        let mut uid = |p: &str| format!("{p}-x");
        let mut env = Env { outline: &outline, uid: &mut uid };
        let got = vector_stamp_from(&shapes, c["forTile"].as_bool().unwrap(), &mut env);
        match (&got, c["out"].as_object()) {
            (None, None) => {}
            (Some(g), Some(w)) => {
                made += 1;
                assert_eq!(g.skipped as u64, w["skipped"].as_u64().unwrap(), "case {n}: skipped");
                assert!((g.side - w["side"].as_f64().unwrap()).abs() < 1e-9, "case {n}: side {} vs {}", g.side, w["side"]);
                let rings = w["rings"].as_array().unwrap();
                assert_eq!(g.rings.len(), rings.len(), "case {n}: rings");
                for (a, b) in g.rings.iter().zip(rings) {
                    let b: Vec<f64> = b.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                    assert_eq!(a.len(), b.len(), "case {n}: points");
                    for (x, y) in a.iter().zip(&b) {
                        assert!((x - y).abs() < 1e-9, "case {n}: {x} vs {y}");
                    }
                }
            }
            (g, w) => panic!("case {n}: got {g:?}, want {w:?}"),
        }
    }
    assert!(made >= 10, "{made} stamps were made");
}
