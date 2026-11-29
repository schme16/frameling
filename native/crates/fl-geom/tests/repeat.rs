//! repeat.rs held to what today's TypeScript produces (native/goldens/geom/repeat), numbers within 1e-9.

mod common;
use common::*;
use fl_format::types::{Repeat, Shape};
use fl_geom::repeat::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn rep(j: &Value) -> Option<Repeat> {
    if j.is_null() { None } else { Some(serde_json::from_value(j.clone()).unwrap()) }
}
fn jrep(r: &Option<Repeat>) -> Value {
    r.as_ref().map_or(Value::Null, |r| serde_json::to_value(r).unwrap())
}
fn f(j: &Value, k: &str) -> f64 {
    j[k].as_f64().unwrap()
}
fn jms(ms: &[[f64; 6]]) -> Value {
    Value::Array(ms.iter().map(jmat).collect())
}

#[test]
fn reflections_match() {
    let cs = cases("repeat", "reflect");
    for (i, c) in cs.iter().enumerate() {
        let what = format!("reflect case {i} {}", c["fn"]);
        let got = match c["fn"].as_str().unwrap() {
            "reflectX" => jmat(&reflect_x(f(c, "v"))),
            "reflectY" => jmat(&reflect_y(f(c, "v"))),
            "reflectThrough" => jmat(&reflect_through(f(c, "x"), f(c, "y"))),
            "reflectAcross" => jmat(&reflect_across(f(c, "x"), f(c, "y"), f(c, "angle"))),
            "axisReflections" => jms(&axis_reflections(c["h"].as_bool().unwrap(), c["v"].as_bool().unwrap(), f(c, "ax"), f(c, "ay"))),
            o => panic!("{o}"),
        };
        assert_close(&got, &c["out"], TOL, &what);
    }
}

#[test]
fn sizes_match() {
    let cs = cases("repeat", "sizes");
    assert!(cs.len() > 40);
    for (i, c) in cs.iter().enumerate() {
        let what = format!("sizes case {i} {}", c["fn"]);
        let got = match c["fn"].as_str().unwrap() {
            "gridSize" => {
                let (cols, rows) = grid_size(f(c, "cols"), f(c, "rows"));
                json!({ "cols": cols, "rows": rows })
            }
            "ringStep" => json!(ring_step(f(c, "count"), f(c, "sweep"))),
            "ringCount" => json!(ring_count(f(c, "count"))),
            "repeatCount" => json!(repeat_count(&rep(&c["r"]).unwrap())),
            o => panic!("{o}"),
        };
        assert_close(&got, &c["out"], TOL, &what);
    }
}

#[test]
fn mirror_line_and_angle_match() {
    for (i, c) in cases("repeat", "mirror_line").iter().enumerate() {
        let Some(Repeat::Mirror(m)) = rep(&c["r"]) else { panic!() };
        let (a, b) = mirror_line(&m, f(c, "len"));
        assert_close(&json!({ "a": jv(a), "b": jv(b) }), &c["out"], TOL, &format!("mirror_line case {i}"));
    }
    for (i, c) in cases("repeat", "line_angle").iter().enumerate() {
        assert_close(&json!(line_angle(rv(&c["a"]), rv(&c["b"]))), &c["out"], TOL, &format!("line_angle case {i}"));
    }
}

#[test]
fn repeat_matrices_match() {
    let cs = cases("repeat", "repeat_matrices");
    assert!(cs.len() > 30);
    for (i, c) in cs.iter().enumerate() {
        assert_close(&jms(&repeat_matrices(&rep(&c["r"]).unwrap(), rv(&c["pivot"]))), &c["out"], TOL, &format!("matrices case {i}"));
    }
}

#[test]
fn clean_and_same_match() {
    let cs = cases("repeat", "clean_repeat");
    assert!(cs.len() > 30);
    for (i, c) in cs.iter().enumerate() {
        assert_close(&jrep(&clean_repeat(&c["raw"])), &c["out"], TOL, &format!("clean case {i}"));
    }
    for (i, c) in cases("repeat", "same_repeat").iter().enumerate() {
        assert_eq!(json!(same_repeat(rep(&c["a"]).as_ref(), rep(&c["b"]).as_ref())), c["out"], "same case {i}");
    }
}

fn hid(s: &str) -> HandleId {
    match s {
        "step" => HandleId::Step,
        "centre" => HandleId::Centre,
        "point" => HandleId::Point,
        "end" => HandleId::End,
        o => panic!("{o}"),
    }
}
fn hname(h: HandleId) -> &'static str {
    match h {
        HandleId::Step => "step",
        HandleId::Centre => "centre",
        HandleId::Point => "point",
        HandleId::End => "end",
    }
}

#[test]
fn handles_and_drags_match() {
    for (i, c) in cases("repeat", "repeat_handles").iter().enumerate() {
        let got: Vec<Value> = repeat_handles(&rep(&c["r"]).unwrap(), rv(&c["from"]), f(c, "reach")).iter().map(|(h, at)| json!({ "id": hname(*h), "at": jv(*at) })).collect();
        assert_close(&Value::Array(got), &c["out"], TOL, &format!("handles case {i}"));
    }
    let cs = cases("repeat", "drag_repeat");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let got = drag_repeat(&rep(&c["r"]).unwrap(), hid(c["id"].as_str().unwrap()), rv(&c["to"]), rv(&c["from"]), c["steps"].as_bool().unwrap());
        assert_close(&jrep(&Some(got)), &c["out"], TOL, &format!("drag case {i}"));
    }
}

#[test]
fn transform_matches() {
    let cs = cases("repeat", "transform_repeat");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let got = transform_repeat(&rep(&c["r"]).unwrap(), &rmat(&c["m"]));
        assert_close(&jrep(&Some(got)), &c["out"], TOL, &format!("transform case {i}"));
    }
}

#[test]
fn copy_as_strips_what_ties_a_copy_to_its_original() {
    let cs = cases("repeat", "copy_as");
    assert!(!cs.is_empty());
    for (i, c) in cs.iter().enumerate() {
        let shape: Shape = serde_json::from_value(c["shape"].clone()).unwrap();
        let got = copy_as(&shape, c["id"].as_str().unwrap().to_owned());
        assert_close(&serde_json::to_value(&got).unwrap(), &c["out"], TOL, &format!("copy_as case {i}"));
    }
}
