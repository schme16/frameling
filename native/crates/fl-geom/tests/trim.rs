//! trim.rs held to what today's TypeScript produces (native/goldens/geom/trim), numbers within 1e-9.

mod common;
use common::*;
use fl_format::types::{StrokePoint, SubPath, Trim, TrimOrder};
use fl_geom::trim::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn trim(j: &Value) -> Option<Trim> {
    if j.is_null() { None } else { Some(serde_json::from_value(j.clone()).unwrap()) }
}
fn jtrim(t: &Option<Trim>) -> Value {
    t.as_ref().map_or(Value::Null, |t| serde_json::to_value(t).unwrap())
}
fn paths(j: &Value) -> Vec<SubPath> {
    j.as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}
fn points(j: &Value) -> Vec<StrokePoint> {
    j.as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

#[test]
fn active_and_words_match() {
    let cs = cases("trim", "trim_active");
    assert!(cs.len() > 30);
    for (i, c) in cs.iter().enumerate() {
        assert_eq!(json!(trim_active(trim(&c["t"]).as_ref())), c["out"], "active case {i}");
    }
    for (i, c) in cases("trim", "trim_words").iter().enumerate() {
        assert_eq!(json!(trim_words(trim(&c["t"]).as_ref())), c["out"], "words case {i}");
    }
}

#[test]
fn clean_and_make_match() {
    for (i, c) in cases("trim", "clean_trim").iter().enumerate() {
        assert_close(&jtrim(&clean_trim(&c["raw"])), &c["out"], TOL, &format!("clean case {i}"));
    }
    for (i, c) in cases("trim", "make_trim").iter().enumerate() {
        let order = c["order"].as_str().map(|s| s.parse::<TrimOrder>().unwrap());
        let got = make_trim(c["start"].as_f64().unwrap(), c["end"].as_f64().unwrap(), c["offset"].as_f64().unwrap(), order.as_ref());
        assert_close(&jtrim(&got), &c["out"], TOL, &format!("make case {i}"));
    }
}

#[test]
fn same_and_lerp_match() {
    let cs = cases("trim", "same_and_lerp");
    assert!(cs.len() > 30);
    for (i, c) in cs.iter().enumerate() {
        let (a, b) = (trim(&c["a"]), trim(&c["b"]));
        assert_eq!(json!(same_trim(a.as_ref(), b.as_ref())), c["same"], "same case {i}");
        let ts = [0.0, 0.25, 0.5, 1.0];
        for (k, want) in c["lerp"].as_array().unwrap().iter().enumerate() {
            let t = if c["lerp"].as_array().unwrap().len() == 4 { ts[k] } else { 0.5 };
            if a.is_none() && b.is_none() {
                assert!(lerp_trim(None, None, t).is_none());
                continue;
            }
            assert_close(&jtrim(&lerp_trim(a.as_ref(), b.as_ref(), t)), want, TOL, &format!("lerp case {i}.{k}"));
        }
    }
}

#[test]
fn windows_match() {
    let cs = cases("trim", "trim_windows");
    assert!(cs.len() > 60);
    for (i, c) in cs.iter().enumerate() {
        let t = trim(&c["t"]).unwrap();
        let got: Vec<Value> = trim_windows(&t, c["closed"].as_bool().unwrap()).iter().map(|&(a, b)| json!([a, b])).collect();
        assert_close(&Value::Array(got), &c["out"], TOL, &format!("windows case {i}"));
    }
}

#[test]
fn trim_sub_paths_matches() {
    let cs = cases("trim", "trim_sub_paths");
    assert!(cs.len() > 300);
    for (i, c) in cs.iter().enumerate() {
        let ps = paths(&c["paths"]);
        let t = trim(&c["trim"]);
        let got = trim_sub_paths(&ps, t.as_ref());
        assert_close(&serde_json::to_value(&*got).unwrap(), &c["out"], TOL, &format!("trim_sub_paths case {i}"));
    }
}

#[test]
fn outline_length_matches() {
    for (i, c) in cases("trim", "outline_length").iter().enumerate() {
        assert_close(&json!(outline_length(&paths(&c["paths"]))), &c["out"], TOL, &format!("outline case {i}"));
    }
}

#[test]
fn trim_stroke_points_matches() {
    let cs = cases("trim", "trim_stroke_points");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let pts = points(&c["points"]);
        let got = match trim_stroke_points(&pts, trim(&c["trim"]).as_ref()) {
            None => Value::Null,
            Some(t) => json!({ "points": serde_json::to_value(&t.points).unwrap(), "cutStart": t.cut_start, "cutEnd": t.cut_end }),
        };
        assert_close(&got, &c["out"], TOL, &format!("stroke points case {i}"));
    }
    for (i, c) in cases("trim", "points_length").iter().enumerate() {
        assert_close(&json!(points_length(&points(&c["points"]))), &c["out"], TOL, &format!("length case {i}"));
    }
}
