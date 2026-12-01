//! record_motion.rs held to what today's TypeScript gives (native/goldens/geom/record), numbers within 1e-9.

use fl_doc::record_motion::*;
use fl_geom::bezier::V;
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;

const TOL: f64 = 1e-9;

fn cases(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/record").join(format!("{name}.json.gz"));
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
            assert!(a == b || (a - b).abs() <= TOL * 1f64.max(a.abs()).max(b.abs()), "{what}: got {a}, want {b}");
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{what}: keys {a:?} vs {b:?}");
            for (k, x) in a {
                same(x, b.get(k).unwrap_or_else(|| panic!("{what}: no {k}")), &format!("{what}.{k}"));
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

fn samples(v: &Value) -> Vec<Sample> {
    v.as_array().unwrap().iter().map(|s| Sample { t: s["t"].as_f64().unwrap(), x: s["x"].as_f64().unwrap(), y: s["y"].as_f64().unwrap() }).collect()
}

fn points(v: &Value) -> Vec<V> {
    v.as_array().unwrap().iter().map(|s| V { x: s["x"].as_f64().unwrap(), y: s["y"].as_f64().unwrap() }).collect()
}

fn jv(vs: &[V]) -> Value {
    Value::Array(vs.iter().map(|p| json!({"x": fl_doc::jv::num(p.x), "y": fl_doc::jv::num(p.y)})).collect())
}

#[test]
fn the_drag_is_read_once_per_frame() {
    for (i, c) in cases("resample").iter().enumerate() {
        same(&jv(&resample(&samples(&c["samples"]), c["fps"].as_f64().unwrap())), &c["out"], &format!("resample {i}"));
    }
}

#[test]
fn tolerance_and_stage_scale_match() {
    for (i, c) in cases("tolerance").iter().enumerate() {
        same(&json!(tolerance_for(c["detail"].as_f64().unwrap(), c["scale"].as_f64().unwrap())), &c["out"], &format!("tolerance {i}"));
    }
    for c in cases("stage_scale") {
        same(&json!(stage_scale(c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap())), &c["out"], "stage scale");
    }
}

#[test]
fn the_plan_matches() {
    for (i, c) in cases("plan").iter().enumerate() {
        let keep = if c["keep"] == "path" { Keep::Path } else { Keep::Keys };
        let got = plan_move(&samples(&c["samples"]), c["fps"].as_f64().unwrap(), c["detail"].as_f64().unwrap(), keep, c["scale"].as_f64().unwrap()).map_or(Value::Null, |p| p.to_json());
        same(&got, &c["out"], &format!("plan {i}"));
    }
}

#[test]
fn thinning_the_path_and_the_easing_match() {
    for (i, c) in cases("thin").iter().enumerate() {
        let pts = points(&c["pts"]);
        let tol = c["tol"].as_f64().unwrap();
        let keys: Vec<Value> = thin_keys(&pts, tol).iter().map(|k| json!({"frame": fl_doc::jv::num(k.frame), "x": fl_doc::jv::num(k.x), "y": fl_doc::jv::num(k.y), "ease": k.ease})).collect();
        same(&Value::Array(keys), &c["keys"], &format!("keys {i}"));
        let path = fit_path(&pts, tol).map_or(Value::Null, |p| Value::Array(p.iter().map(PathPt::to_json).collect()));
        same(&path, &c["path"], &format!("path {i}"));
        let progress = progress_of(&pts);
        same(&Value::Array(progress.iter().map(|&p| fl_doc::jv::num(p)).collect()), &c["progress"], &format!("progress {i}"));
        same(&fit_ease(&progress), &c["ease"], &format!("ease {i}"));
    }
}
