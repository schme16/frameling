//! morph.rs held to what today's TypeScript produces (native/goldens/geom/morph). The distance transform keeps its
//! f32 rounding, so it is compared exactly, as is everything else here (integers).

mod common;
use common::*;
use fl_geom::morph::*;
use serde_json::{Value, json};

fn bytes(j: &Value) -> Vec<u8> {
    j.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect()
}
fn dims(c: &Value) -> (usize, usize) {
    (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize)
}

#[test]
fn distance_transform_matches() {
    for (i, c) in cases("morph", "distance_transform").iter().enumerate() {
        let (w, h) = dims(c);
        let got = distance_transform(&bytes(&c["mask"]), w, h);
        let got: Vec<f64> = got.iter().map(|&v| v as f64).collect();
        assert_close(&json!(got), &c["out"], 1e-12, &format!("distance case {i}"));
    }
}

#[test]
fn dilate_matches() {
    let cs = cases("morph", "dilate");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let (w, h) = dims(c);
        let got = dilate(&bytes(&c["mask"]), w, h, c["r"].as_f64().unwrap());
        assert_eq!(json!(got), c["out"], "dilate case {i}");
    }
}

#[test]
fn disc_table_matches() {
    for (i, c) in cases("morph", "disc_table").iter().enumerate() {
        assert_eq!(json!(disc_table(c["r"].as_f64().unwrap())), c["out"], "disc_table case {i}");
    }
}

#[test]
fn stamp_spans_matches() {
    for (i, c) in cases("morph", "stamp_spans").iter().enumerate() {
        let (w, h) = dims(c);
        let spans: Vec<i32> = c["spans"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
        let mut dst = vec![0u8; w * h];
        stamp_spans(&mut dst, w, h, &spans, c["count"].as_u64().unwrap() as usize, c["r"].as_f64().unwrap());
        assert_eq!(json!(dst), c["out"], "stamp case {i}");
    }
}
