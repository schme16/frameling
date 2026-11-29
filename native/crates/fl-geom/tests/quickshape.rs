//! quickshape.rs held to what today's TypeScript produces (native/goldens/geom/quickshape), numbers within 1e-9.
//! The shape decisions (line, ellipse, rectangle, polygon, nothing) must be the same on every stroke.

mod common;
use common::*;
use fl_geom::quickshape::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn shape_from(j: &Value) -> QuickShape {
    let f = |k: &str| j[k].as_f64().unwrap();
    match j["kind"].as_str().unwrap() {
        "line" => QuickShape::Line { a: rv(&j["a"]), b: rv(&j["b"]) },
        "ellipse" => QuickShape::Ellipse { cx: f("cx"), cy: f("cy"), rx: f("rx"), ry: f("ry"), rot: f("rot") },
        "rect" => QuickShape::Rect { cx: f("cx"), cy: f("cy"), w: f("w"), h: f("h"), rot: f("rot") },
        "polygon" => QuickShape::Polygon { pts: rvs(&j["pts"]) },
        k => panic!("kind {k}"),
    }
}
fn jshape(q: &QuickShape) -> Value {
    match q {
        QuickShape::Line { a, b } => json!({ "kind": "line", "a": jv(*a), "b": jv(*b) }),
        QuickShape::Ellipse { cx, cy, rx, ry, rot } => json!({ "kind": "ellipse", "cx": cx, "cy": cy, "rx": rx, "ry": ry, "rot": rot }),
        QuickShape::Rect { cx, cy, w, h, rot } => json!({ "kind": "rect", "cx": cx, "cy": cy, "w": w, "h": h, "rot": rot }),
        QuickShape::Polygon { pts } => json!({ "kind": "polygon", "pts": jvs(pts) }),
    }
}

#[test]
fn recognise_shape_matches() {
    let cs = cases("quickshape", "recognise_shape");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let got = recognise_shape(&rvs(&c["pts"]), c["zoom"].as_f64().unwrap());
        let got = got.as_ref().map_or(Value::Null, jshape);
        assert_close(&got, &c["out"], TOL, &format!("recognise case {i}"));
    }
}

#[test]
fn resample_and_length_match() {
    for (i, c) in cases("quickshape", "resample").iter().enumerate() {
        let got = resample(&rvs(&c["pts"]), c["n"].as_u64().unwrap() as usize);
        assert_close(&jvs(&got), &c["out"], TOL, &format!("resample case {i}"));
    }
    for (i, c) in cases("quickshape", "path_length").iter().enumerate() {
        assert_close(&json!(path_length(&rvs(&c["pts"]))), &c["out"], TOL, &format!("length case {i}"));
    }
}

#[test]
fn naming_path_and_centre_match() {
    for (i, c) in cases("quickshape", "quick_name").iter().enumerate() {
        assert_eq!(json!(quick_name(&shape_from(&c["q"]))), c["out"], "name case {i}");
    }
    for (i, c) in cases("quickshape", "quick_path").iter().enumerate() {
        let got = serde_json::to_value(quick_path(&shape_from(&c["q"]))).unwrap();
        assert_close(&got, &c["out"], TOL, &format!("path case {i}"));
    }
    for (i, c) in cases("quickshape", "quick_centre").iter().enumerate() {
        assert_close(&jv(quick_centre(&shape_from(&c["q"]))), &c["out"], TOL, &format!("centre case {i}"));
    }
}

#[test]
fn drag_quick_matches() {
    let cs = cases("quickshape", "drag_quick");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let got = drag_quick(&shape_from(&c["q"]), rv(&c["from"]), rv(&c["to"]), c["even"].as_bool().unwrap());
        assert_close(&jshape(&got), &c["out"], TOL, &format!("drag case {i}"));
    }
}
