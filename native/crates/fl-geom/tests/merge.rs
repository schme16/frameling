//! merge.rs held to what today's TypeScript produces (native/goldens/geom/merge), numbers within 1e-9.

mod bool_common;
mod common;
use bool_common::*;
use common::*;
use fl_format::types::SubPath;
use fl_geom::merge::*;
use fl_geom::shape_util::Env;
use serde_json::{json, Value};
use std::collections::HashSet;

fn run<R>(c: &Value, ids: &Ids, f: impl FnOnce(&mut Env) -> R) -> R {
    let outlines = Outlines::of(&c["outlines"]);
    let outline = move |s: &fl_format::types::StrokeShape| outlines.get(s);
    let mut uid = |p: &str| ids.next(p);
    let mut env = Env { outline: &outline, uid: &mut uid };
    f(&mut env)
}

#[test]
fn flatten_and_area_of_paths_match() {
    let cs = cases("merge", "flatten_ring");
    assert!(cs.len() > 30);
    for (i, c) in cs.iter().enumerate() {
        let sp: SubPath = serde_json::from_value(c["sp"].clone()).unwrap();
        assert_close(&json!(flatten_ring(&sp)), &c["out"], TOL, &format!("flatten case {i}"));
    }
    for (i, c) in cases("merge", "area_of_paths").iter().enumerate() {
        assert_close(&jgeom(&area_of_paths(&paths(&c["paths"]), false)), &c["out"], TOL, &format!("area case {i}"));
    }
}

#[test]
fn line_area_matches() {
    let cs = cases("merge", "line_area");
    assert!(cs.len() > 50);
    for (i, c) in cs.iter().enumerate() {
        let ring: Vec<[f64; 2]> = serde_json::from_value(c["ring"].clone()).unwrap();
        let g = line_area(&ring, c["closed"].as_bool().unwrap(), c["width"].as_f64().unwrap(), &c["join"].as_str().unwrap().parse().unwrap(), &c["cap"].as_str().unwrap().parse().unwrap());
        assert_close(&jgeom(&g), &c["out"], TOL, &format!("line case {i}"));
    }
}

#[test]
fn polygon_and_sweep_match() {
    let cs = cases("merge", "polygon_and_sweep");
    for (i, c) in cs.iter().enumerate() {
        if c.get("pts").is_some() {
            let pts: Vec<(f64, f64)> = c["pts"].as_array().unwrap().iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
            assert_close(&jgeom(&polygon_geom(&pts)), &c["out"], TOL, &format!("polygon case {i}"));
        } else {
            let (a, b) = (&c["a"], &c["b"]);
            let g = sweep_geom((a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap()), (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap()), c["radius"].as_f64().unwrap());
            assert_close(&jgeom(&g), &c["sweep"], TOL, &format!("sweep case {i}"));
        }
    }
}

#[test]
fn shape_parts_and_boxes_match() {
    let ids = Ids::new();
    let cs = cases("merge", "shape_parts");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let it = item(shape(&c["shape"]));
        run(c, &ids, |env| {
            let parts = shape_parts(&it, env);
            let got: Vec<Value> = parts.iter().map(jpart).collect();
            assert_close(&Value::Array(got), &c["parts"], TOL, &format!("parts case {i}"));
            assert_close(&jbox(shape_box(&it, env)), &c["box"], TOL, &format!("box case {i}"));
            let areas: Vec<Value> = parts.iter().map(|p| json!([geom_area(&p.geom), jbox(geom_box(&p.geom))])).collect();
            assert_close(&Value::Array(areas), &c["areas"], TOL, &format!("areas case {i}"));
            assert_eq!(json!(mergeable(&it.shape)), c["mergeable"], "mergeable case {i}");
            assert_eq!(json!(rubbable(&it.shape)), c["rubbable"], "rubbable case {i}");
            assert_eq!(json!(fl_geom::boolean::combinable(&it.shape)), c["combinable"], "combinable case {i}");
            assert_close(&jgeom(&fl_geom::boolean::cover_of(&it, env)), &c["cover"], TOL, &format!("cover case {i}"));
        });
    }
}

#[test]
fn merge_shapes_match() {
    let ids = Ids::new();
    let cs = cases("merge", "merge_shapes");
    assert!(cs.len() >= 70);
    for (i, c) in cs.iter().enumerate() {
        ids.reset();
        let (have, incoming) = (items(&c["have"]), items(&c["incoming"]));
        let o = &c["opts"];
        let opts = MergeOptions { under: o["under"].as_bool().unwrap_or(false), at: o["at"].as_f64() };
        let r = run(c, &ids, |env| merge_shapes(&have, &incoming, &opts, env));
        let got = json!({ "shapes": jshapes(&r.shapes), "added": r.added });
        assert_close(&got, &c["out"], TOL, &format!("merge case {i}"));
    }
}

#[test]
fn place_moved_matches() {
    let ids = Ids::new();
    for (i, c) in cases("merge", "place_moved").iter().enumerate() {
        ids.reset();
        let (have, moved) = (items(&c["have"]), items(&c["moved"]));
        let r = run(c, &ids, |env| place_moved(&have, &moved, env));
        assert_close(&json!({ "shapes": jshapes(&r.shapes), "added": r.added }), &c["out"], TOL, &format!("place case {i}"));
    }
}

#[test]
fn area_operations_match() {
    let ids = Ids::new();
    let cs = cases("merge", "area_ops");
    assert!(cs.len() >= 70);
    for (i, c) in cs.iter().enumerate() {
        let have = items(&c["have"]);
        let area = geom(&c["area"]);
        let selected: HashSet<String> = strs(&c["selected"]).into_iter().collect();
        ids.reset();
        let (shapes, changed) = run(c, &ids, |env| erase_area(&have, &area, env));
        assert_close(&json!({ "shapes": jshapes(&shapes), "changed": changed }), &c["eraseArea"], TOL, &format!("eraseArea case {i}"));
        ids.reset();
        let (shapes, changed) = run(c, &ids, |env| erase_bits(&have, &area, env));
        assert_close(&json!({ "shapes": jshapes(&shapes), "changed": changed }), &c["eraseBits"], TOL, &format!("eraseBits case {i}"));
        ids.reset();
        let (shapes, lifted) = run(c, &ids, |env| cut_out(&have, &selected, &area, env));
        assert_close(&json!({ "shapes": jshapes(&shapes), "lifted": lifted }), &c["cutOut"], TOL, &format!("cutOut case {i}"));
        let (touch, inside): (Vec<bool>, Vec<bool>) = run(c, &ids, |env| have.iter().map(|s| (shape_touches_area(s, &area, env), shape_inside_area(s, &area, env))).unzip());
        assert_eq!(json!(touch), c["touches"], "touches case {i}");
        assert_eq!(json!(inside), c["inside"], "inside case {i}");
    }
}
