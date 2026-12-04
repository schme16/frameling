//! boolean.rs held to what today's TypeScript produces (native/goldens/geom/boolean), numbers within 1e-9.

mod bool_common;
mod common;
use bool_common::*;
use common::*;
use fl_geom::boolean::*;
use fl_geom::merge::item;
use fl_geom::shape_util::Env;
use serde_json::{json, Value};
use std::collections::HashSet;

#[test]
fn ring_to_sub_path_matches() {
    let cs = cases("boolean", "ring_to_sub_path");
    assert!(cs.len() >= 60);
    let mut some = 0;
    for (i, c) in cs.iter().enumerate() {
        let ring: Vec<[f64; 2]> = serde_json::from_value(c["ring"].clone()).unwrap();
        let got = ring_to_sub_path(&ring, c["fit"].as_f64(), c["flat"].as_f64());
        if got.is_some() {
            some += 1;
        }
        assert_close(&serde_json::to_value(&got).unwrap(), &c["out"], TOL, &format!("ring case {i}"));
    }
    assert!(some > 40);
}

#[test]
fn geom_to_sub_paths_matches() {
    for (i, c) in cases("boolean", "geom_to_sub_paths").iter().enumerate() {
        let o = &c["opts"];
        let opts = SubPathOptions { min_area: o["minArea"].as_f64(), fit: o["fit"].as_f64(), flat: o["flat"].as_f64() };
        assert_close(&serde_json::to_value(geom_to_sub_paths(&geom(&c["geom"]), &opts)).unwrap(), &c["out"], TOL, &format!("sub paths case {i}"));
    }
}

#[test]
fn wear_look_and_looks_differ_match() {
    for (i, c) in cases("boolean", "wear_look").iter().enumerate() {
        let got = wear_look(&shape(&c["look"]), paths(&c["paths"]));
        assert_close(&serde_json::to_value(fl_format::types::Shape::Path(got)).unwrap(), &c["out"], TOL, &format!("wear case {i}"));
    }
    let cs = cases("boolean", "looks_differ");
    let mut yes = 0;
    for (i, c) in cs.iter().enumerate() {
        let ids: HashSet<String> = strs(&c["ids"]).into_iter().collect();
        let got = looks_differ(&items(&c["shapes"]), &ids);
        yes += got as usize;
        assert_eq!(json!(got), c["out"], "looks case {i}");
    }
    assert!(yes > 5 && yes < cs.len());
}

#[test]
fn combine_shapes_match() {
    let ids = Ids::new();
    let cs = cases("boolean", "combine_shapes");
    assert!(cs.len() >= 120);
    let mut worked = 0;
    for (i, c) in cs.iter().enumerate() {
        ids.reset();
        let shapes = items(&c["shapes"]);
        let sel: HashSet<String> = strs(&c["ids"]).into_iter().collect();
        let op = COMBINE_OPS.iter().copied().find(|o| o.key() == c["op"].as_str().unwrap()).unwrap();
        let look = if c["look"] == "top" { LookFrom::Top } else { LookFrom::Bottom };
        let outlines = Outlines::of(&c["outlines"]);
        let outline = move |s: &fl_format::types::StrokeShape| outlines.get(s);
        let mut uid = |p: &str| ids.next(p);
        let mut env = Env { outline: &outline, uid: &mut uid };
        let got = match combine_shapes(&shapes, &sel, op, look, &mut env) {
            Err(p) => json!(p.key()),
            Ok(r) => {
                worked += 1;
                json!({ "shapes": jshapes(&r.shapes), "ids": r.ids, "used": r.used, "skipped": r.skipped })
            }
        };
        assert_close(&got, &c["out"], TOL, &format!("combine case {i} ({} {})", c["op"], c["look"]));
    }
    assert!(worked > 40, "only {worked} combinations made a shape");
    let _ = item;
    let _: Value = json!(null);
}
