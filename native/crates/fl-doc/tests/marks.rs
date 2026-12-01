//! marks.rs held to what today's TypeScript gives (native/goldens/geom/marks), numbers within 1e-9.

use fl_doc::marks::*;
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;

const TOL: f64 = 1e-9;

fn cases(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/marks").join(format!("{name}.json.gz"));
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

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

fn jn(xs: Vec<f64>) -> Value {
    Value::Array(xs.into_iter().map(fl_doc::jv::num).collect())
}

#[test]
fn make_mark_matches() {
    for (i, c) in cases("make_mark").iter().enumerate() {
        let s = &c["spec"];
        let pts = nums(&s["pts"]);
        let got = make_mark(&NewMark {
            id: s["id"].as_str().unwrap(),
            kind: s["kind"].as_str().unwrap(),
            pts: &pts,
            color: s["color"].as_str(),
            w: s["w"].as_f64(),
            text: s["text"].as_str(),
            pin: s["pin"].as_str().unwrap(),
            frame: s["frame"].as_f64().unwrap(),
            layer: s["layer"].as_str(),
            board: s["board"].as_str(),
        });
        same(&got, &c["out"], &format!("make_mark {i}"));
    }
}

#[test]
fn worth_keeping_matches() {
    for (i, c) in cases("worth_keeping").iter().enumerate() {
        assert_eq!(worth_keeping(c["kind"].as_str().unwrap(), &nums(&c["pts"]), c["minLen"].as_f64().unwrap()), c["out"].as_bool().unwrap(), "case {i}");
    }
}

#[test]
fn arrow_head_matches() {
    for (i, c) in cases("arrow_head").iter().enumerate() {
        let g = |k: &str| c[k].as_f64().unwrap();
        let got = arrow_head(g("x1"), g("y1"), g("x2"), g("y2"), g("len"), g("spread")).map_or(Value::Null, |h| jn(h.to_vec()));
        same(&got, &c["out"], &format!("arrow_head {i}"));
    }
}

#[test]
fn the_smoothed_line_and_the_thinned_one_match() {
    for (i, c) in cases("simplify").iter().enumerate() {
        let pts = nums(&c["pts"]);
        same(&jn(simplify(&pts, c["tol"].as_f64().unwrap())), &c["out"], &format!("simplify {i}"));
        assert_eq!(smooth_path(&pts), c["smooth"].as_str().unwrap(), "smooth {i}");
    }
    for (i, c) in cases("cap_points").iter().enumerate() {
        same(&jn(cap_points(&nums(&c["pts"]), c["max"].as_u64().unwrap() as usize)), &c["out"], &format!("cap {i}"));
    }
}

#[test]
fn what_a_click_lands_on_matches() {
    for (i, c) in cases("hit").iter().enumerate() {
        let marks: Vec<Value> = c["marks"].as_array().unwrap().clone();
        let (x, y, tol) = (c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), c["tol"].as_f64().unwrap());
        let hits: Vec<Value> = marks.iter().map(|m| json!(hit_mark(m, x, y, tol))).collect();
        same(&Value::Array(hits), &c["hit"], &format!("hit {i}"));
        let at = mark_at(&marks, x, y, tol).map_or(Value::Null, |m| m["id"].clone());
        assert_eq!(at, c["at"], "mark_at {i}");
    }
}

#[test]
fn text_boxes_and_halos_match() {
    for (i, c) in cases("text").iter().enumerate() {
        let m = &c["mark"];
        same(&json!(text_size(m)), &c["size"], &format!("size {i}"));
        let b = text_box(m, text_size(m));
        same(&json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h}), &c["box"], &format!("box {i}"));
    }
    for c in cases("halo") {
        assert_eq!(halo_for(c["color"].as_str().unwrap()).css(), c["out"].as_str().unwrap(), "{}", c["color"]);
    }
}

#[test]
fn which_marks_show_where_matches() {
    for (i, c) in cases("visible").iter().enumerate() {
        let frame = c["frame"].as_f64().unwrap();
        let ids: Vec<Value> = visible_marks(&c["doc"], frame).iter().map(|m| m["id"].clone()).collect();
        assert_eq!(Value::Array(ids), c["visible"], "visible {i}");
        let (all, here) = count_marks(&c["doc"], frame);
        assert_eq!(json!({"all": all, "here": here}), c["count"], "count {i}");
    }
}
