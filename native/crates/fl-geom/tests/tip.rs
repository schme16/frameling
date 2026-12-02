//! tip.rs and color.rs held to what today's TypeScript produces (native/goldens/geom/tip), numbers within 1e-9.

mod common;
use common::*;
use fl_format::types::{BrushSettings, BrushTip};
use fl_geom::color::*;
use fl_geom::tip::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn tip(j: &Value) -> Option<BrushTip> {
    if j.is_null() { None } else { Some(serde_json::from_value(j.clone()).unwrap()) }
}
macro_rules! j {
    ($e:expr) => {
        serde_json::to_value(&$e).unwrap()
    };
}

#[test]
fn starting_drawings_match() {
    let c = &cases("tip", "starts")[0];
    assert_close(&j!(start_ribbon()), &c["ribbon"], TOL, "ribbon");
    assert_close(&j!(start_link()), &c["link"], TOL, "link");
    assert_close(&j!(start_vine()), &c["vine"], TOL, "vine");
    let b = start_battlements();
    assert_close(&json!({ "sides": b.sides, "end": b.end, "inner": b.inner, "outer": b.outer }), &c["battlements"], TOL, "battlements");
}

#[test]
fn defaults_and_resolving_match() {
    for (i, c) in cases("tip", "defaults").iter().enumerate() {
        let kind = c["kind"].as_str().unwrap().parse().unwrap();
        assert_close(&j!(default_tip(&kind)), &c["out"], TOL, &format!("default {i}"));
    }
    let cs = cases("tip", "resolve");
    assert!(cs.len() >= 160);
    for (i, c) in cs.iter().enumerate() {
        let r = resolve_tip(&tip(&c["tip"]).unwrap());
        let got = json!({
            "kind": r.kind, "amount": r.amount, "grain": r.grain, "shape": r.shape, "spacing": r.spacing, "jitter": r.jitter, "angle": r.angle,
            "scatter": r.scatter, "custom": r.custom, "seed": r.seed, "turn": r.turn, "fixedSize": r.fixed_size, "gapVary": r.gap_vary,
            "roundness": r.roundness, "nibAngle": r.nib_angle, "fit": r.fit, "pieces": r.pieces, "count": r.count, "stiffness": r.stiffness,
            "body": r.body, "tone": r.tone,
        });
        assert_close(&got, &c["out"], TOL, &format!("resolve {i}"));
    }
}

#[test]
fn brush_questions_match() {
    for (i, c) in cases("tip", "brush_queries").iter().enumerate() {
        let b: BrushSettings = serde_json::from_value(c["brush"].clone()).unwrap();
        assert_close(&json!(tip_reach(&b)), &c["reach"], TOL, &format!("reach {i}"));
        assert_eq!(json!(tip_name(b.tip.as_ref())), c["name"], "name {i}");
        assert_eq!(json!(is_grainy(&b)), c["grainy"], "grainy {i}");
        assert_eq!(json!(is_dry(&b)), c["dry"], "dry {i}");
        assert_close(&j!(plain_brush(&b)), &c["plain"], TOL, &format!("plain {i}"));
        assert_close(&j!(brush_for_line(&b, 77.0 + i as f64)), &c["forLine"], TOL, &format!("forLine {i}"));
        if let Some(t) = &b.tip {
            assert_close(&j!(with_seed(t, 5.0 + i as f64)), &c["withSeed"], TOL, &format!("withSeed {i}"));
        }
    }
}

#[test]
fn reading_tips_matches() {
    let cs = cases("tip", "read");
    assert!(cs.len() > 400);
    let mut kept = 0;
    for (i, c) in cs.iter().enumerate() {
        let got = read_tip(&c["raw"]).map_or(Value::Null, |t| j!(t));
        if !got.is_null() {
            kept += 1;
        }
        assert_close(&got, &c["out"], TOL, &format!("read {i}"));
    }
    assert!(kept > 300);
}

#[test]
fn same_tip_matches() {
    let cs = cases("tip", "same_tip");
    assert!(cs.len() > 900);
    for (i, c) in cs.iter().enumerate() {
        let (a, b) = (tip(&c["a"]), tip(&c["b"]));
        assert_eq!(json!(same_tip(a.as_ref(), b.as_ref())), c["out"], "same {i}");
    }
}

#[test]
fn colours_match() {
    let cs = cases("tip", "color");
    assert!(cs.len() > 200);
    for (i, c) in cs.iter().enumerate() {
        let a = c["a"].as_str().unwrap();
        if c["fn"] == "parse" {
            assert_close(&parse_hex(a).map_or(Value::Null, |v| json!(v)), &c["out"], 0.0, &format!("parse {i}"));
        } else {
            assert_eq!(json!(mix(a, c["b"].as_str().unwrap(), c["t"].as_f64().unwrap())), c["out"], "mix {i}");
        }
    }
}

// ---- the shapes

use fl_format::types::{Shape, StrokeShape};
use fl_geom::outline::compute_outline_with;
use fl_geom::tip_shapes::tip_shapes;
use fl_geom::tips::{stroke_parts, with_tips};

fn shapes(v: Option<Vec<Shape>>) -> Value {
    v.map_or(Value::Null, |v| j!(v))
}

#[test]
fn tip_shapes_match() {
    let cs = cases("tip", "tip_shapes");
    assert!(cs.len() >= 240);
    let outline_of = |s: &StrokeShape, b: &BrushSettings| compute_outline_with(s, b, false);
    let mut by_kind = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for (i, c) in cs.iter().enumerate() {
        let s: StrokeShape = serde_json::from_value(c["stroke"].clone()).unwrap();
        let got = shapes(tip_shapes(&s, &outline_of));
        let e = by_kind.entry(s.brush.tip.as_ref().unwrap().kind.as_str().to_owned()).or_default();
        e.0 += 1;
        if !got.is_null() {
            e.1 += 1;
        }
        assert_close(&got, &c["out"], TOL, &format!("shapes case {i} ({})", s.brush.tip.as_ref().unwrap().kind.as_str()));
    }
    eprintln!("(cases, with shapes) by kind: {by_kind:?}");
    assert!(by_kind.values().all(|v| v.1 >= 5));
}

#[test]
fn tips_core_matches() {
    let cs = cases("tip", "tips_core");
    assert!(cs.len() >= 40);
    let outline_of = |s: &StrokeShape, b: &BrushSettings| compute_outline_with(s, b, false);
    for (i, c) in cs.iter().enumerate() {
        let s: StrokeShape = serde_json::from_value(c["stroke"].clone()).unwrap();
        assert_close(&shapes(stroke_parts(&s, &outline_of)), &c["parts"], TOL, &format!("parts case {i}"));
        let drawing: Vec<Shape> = serde_json::from_value(c["drawing"].clone()).unwrap();
        let got = with_tips(&drawing, &outline_of);
        assert_eq!(json!(got.is_none()), c["same"], "same case {i}");
        assert_close(&got.map_or_else(|| j!(drawing), |v| j!(v)), &c["withTips"], TOL, &format!("withTips case {i}"));
    }
}

#[test]
fn the_grain_of_a_paper_brush_follows_its_size_and_a_brush_with_no_size_to_follow_does_not() {
    use fl_geom::tip::grain_follow;
    assert_eq!(grain_follow(30.0, Some(30.0)), 1.0);
    assert_eq!(grain_follow(60.0, Some(30.0)), 2.0);
    assert_eq!(grain_follow(3.0, Some(30.0)), 0.25);
    assert_eq!(grain_follow(900.0, Some(30.0)), 4.0);
    assert_eq!(grain_follow(30.0, None), 1.0);
}
