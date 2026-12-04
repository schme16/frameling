//! hit.rs and pen.rs held to what today's TypeScript produces (native/goldens/geom/hit and /pen), numbers within 1e-9.

mod common;
use common::*;
use fl_geom::bezier::{V, sp_points};
use fl_geom::hit::*;
use fl_geom::pen::*;
use fl_format::types::SubPath;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn sp(j: &Value) -> SubPath {
    serde_json::from_value(j.clone()).unwrap()
}
fn anchor_from(j: &Value) -> Anchor {
    let h = |k: &str| if j[k].is_null() { None } else { Some(rv(&j[k])) };
    Anchor { x: j["x"].as_f64().unwrap(), y: j["y"].as_f64().unwrap(), hin: h("hin"), hout: h("hout") }
}
fn anchors(j: &Value) -> Vec<Anchor> {
    j.as_array().unwrap().iter().map(anchor_from).collect()
}
fn ja(a: &Anchor) -> Value {
    let mut o = json!({ "x": a.x, "y": a.y });
    if let Some(h) = a.hin {
        o["hin"] = jv(h);
    }
    if let Some(h) = a.hout {
        o["hout"] = jv(h);
    }
    o
}
fn jas(a: &[Anchor]) -> Value {
    Value::Array(a.iter().map(ja).collect())
}
fn pt(j: &Value) -> V {
    rv(j)
}

#[test]
fn flatten_sub_path_matches() {
    let cs = cases("hit", "flatten_sub_path");
    assert!(cs.len() > 20);
    for (i, c) in cs.iter().enumerate() {
        assert_close(&json!(flatten_sub_path(&sp(&c["sp"]))), &c["out"], TOL, &format!("flatten case {i}"));
    }
}

#[test]
fn paths_bounds_matches() {
    for (i, c) in cases("hit", "paths_bounds").iter().enumerate() {
        let paths: Vec<SubPath> = c["paths"].as_array().unwrap().iter().map(sp).collect();
        let got = match paths_bounds(&paths) {
            Some(b) => json!({ "x0": b.x0, "y0": b.y0, "x1": b.x1, "y1": b.y1 }),
            None => Value::Null,
        };
        assert_close(&got, &c["out"], TOL, &format!("bounds case {i}"));
    }
}

#[test]
fn point_in_paths_matches() {
    let cs = cases("hit", "point_in_paths");
    assert!(cs.len() > 40);
    for (i, c) in cs.iter().enumerate() {
        let paths: Vec<SubPath> = c["paths"].as_array().unwrap().iter().map(sp).collect();
        let got = point_in_paths(&paths, c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap());
        assert_eq!(json!(got), c["out"], "point_in_paths case {i}");
    }
}

#[test]
fn to_and_from_anchors_match() {
    for (i, c) in cases("pen", "to_anchors").iter().enumerate() {
        assert_close(&jas(&to_anchors(&sp(&c["sp"]))), &c["out"], TOL, &format!("to_anchors case {i}"));
    }
    for (i, c) in cases("pen", "from_anchors").iter().enumerate() {
        let got = from_anchors(&anchors(&c["anchors"]), c["closed"].as_bool().unwrap());
        assert_close(&serde_json::to_value(&got).unwrap(), &c["out"], TOL, &format!("from_anchors case {i}"));
        assert_eq!(sp_points(&got).len(), c["anchors"].as_array().unwrap().len());
    }
}

#[test]
fn misc_matches() {
    let cs = cases("pen", "misc");
    assert!(cs.len() > 40);
    for (i, c) in cs.iter().enumerate() {
        let what = format!("misc case {i} {}", c["fn"]);
        let a = if c["anchors"].is_array() { anchors(&c["anchors"]) } else { vec![] };
        let idx = c["i"].as_u64().unwrap_or(0) as usize;
        let got = match c["fn"].as_str().unwrap() {
            "isSmooth" => json!(is_smooth(&a[idx])),
            "handlesInLine" => json!(handles_in_line(&a[idx])),
            "segmentCount" => json!(segment_count(&a, c["closed"].as_bool().unwrap())),
            "segment" => jvs(&segment(&a, idx)),
            "dragHandles" => {
                let (hin, hout) = drag_handles(pt(&c["at"]), pt(&c["pointer"]));
                json!({ "hin": jv(hin), "hout": jv(hout) })
            }
            other => panic!("unknown {other}"),
        };
        assert_close(&got, &c["out"], TOL, &what);
    }
}

#[test]
fn nearest_on_path_matches() {
    let cs = cases("pen", "nearest_on_path");
    assert!(cs.len() > 20);
    for (i, c) in cs.iter().enumerate() {
        let got = match nearest_on_path(&anchors(&c["anchors"]), c["closed"].as_bool().unwrap(), pt(&c["p"])) {
            Some(n) => json!({ "seg": n.seg, "t": n.t, "dist": n.dist, "at": jv(n.at) }),
            None => Value::Null,
        };
        assert_close(&got, &c["out"], TOL, &format!("nearest case {i}"));
    }
}

#[test]
fn edits_match() {
    let cs = cases("pen", "edits");
    assert!(cs.len() > 40);
    for (i, c) in cs.iter().enumerate() {
        let what = format!("edit case {i} {}", c["fn"]);
        let a = anchors(&c["anchors"]);
        let idx = c["i"].as_u64().unwrap_or(0) as usize;
        let to = if c["to"].is_object() { pt(&c["to"]) } else { V::default() };
        let got = match c["fn"].as_str().unwrap() {
            "insertPoint" => insert_point(&a, c["seg"].as_u64().unwrap() as usize, c["t"].as_f64().unwrap()),
            "deletePoint" => delete_point(&a, idx),
            "toggleSmooth" => toggle_smooth(&a, idx, c["closed"].as_bool().unwrap()),
            "moveAnchor" => move_anchor(&a, idx, to),
            "moveHandle" => {
                let which = if c["which"] == "hin" { Handle::In } else { Handle::Out };
                move_handle(&a, idx, which, to, c["mirror"].as_bool().unwrap())
            }
            other => panic!("unknown {other}"),
        };
        assert_close(&jas(&got), &c["out"], TOL, &what);
    }
}
