//! barrier.rs and fill.rs held to what today's TypeScript produces (native/goldens/geom/barrier and /fill). Masks are
//! compared exactly; the traced and fitted outlines within 1e-9. The brush outline is not ported: each golden case carries
//! the outline today's TypeScript gave for each of its strokes, and the tests hand it back.

mod common;
use common::*;
use fl_format::types::{Shape, StrokeShape, SubPath};
use fl_geom::barrier::*;
use fl_geom::bezier::V;
use fl_geom::fill::*;
use fl_geom::raster::FillRule;
use serde_json::{Value, json};
use std::collections::HashMap;

const TOL: f64 = 1e-9;

fn nums(j: &Value) -> Vec<f64> {
    j.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}
fn shapes(j: &Value) -> Vec<Shape> {
    serde_json::from_value(j.clone()).unwrap()
}
fn paths(j: &Value) -> Vec<SubPath> {
    serde_json::from_value(j.clone()).unwrap()
}
/// What the TypeScript brush gave for each stroke, by shape id.
fn outlines(j: &Value) -> HashMap<String, Vec<[f64; 2]>> {
    j.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect())).collect()
}
fn rect(j: &Value) -> Rect {
    Rect { x: j["x"].as_f64().unwrap(), y: j["y"].as_f64().unwrap(), width: j["width"].as_f64().unwrap(), height: j["height"].as_f64().unwrap() }
}
fn rule(r: FillRule) -> &'static str {
    if r == FillRule::EvenOdd { "evenodd" } else { "nonzero" }
}
fn j_parts(parts: &[BarrierPart]) -> Value {
    Value::Array(parts.iter().map(|p| json!({ "rings": p.rings, "rule": rule(p.rule) })).collect())
}
fn j_rect(r: Rect) -> Value {
    json!({ "x": r.x, "y": r.y, "width": r.width, "height": r.height })
}
fn j_stats(s: &FillStats) -> Value {
    json!({ "scale": s.scale, "width": s.width, "height": s.height, "radius": s.radius, "wanted": s.wanted })
}

#[test]
fn flatten_outline_matches() {
    let cs = cases("barrier", "flatten_outline");
    assert!(cs.len() >= 60);
    for (i, c) in cs.iter().enumerate() {
        let pts: Vec<[f64; 2]> = c["points"].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect();
        assert_close(&json!(flatten_outline(&pts)), &c["out"], TOL, &format!("flatten_outline case {i}"));
    }
}

#[test]
fn thick_polyline_matches() {
    let cs = cases("barrier", "thick_polyline");
    assert!(cs.len() >= 80);
    for (i, c) in cs.iter().enumerate() {
        let got = thick_polyline(&nums(&c["ring"]), c["closed"].as_bool().unwrap(), c["width"].as_f64().unwrap());
        assert_close(&json!(got), &c["out"], TOL, &format!("thick_polyline case {i}"));
    }
}

#[test]
fn shapes_to_barrier_matches() {
    let cs = cases("barrier", "shapes_to_barrier");
    assert!(cs.len() >= 60);
    let mut parts = 0;
    for (i, c) in cs.iter().enumerate() {
        let o = &c["opts"];
        let opts = BarrierOptions {
            thin_width: o["thinWidth"].as_f64().unwrap(),
            include_fills: o["includeFills"].as_bool().unwrap_or(false),
            fills_around: o.get("fillsAround").map(|a| (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap())),
            floor_strokes: o["floorStrokes"].as_bool().unwrap_or(false),
        };
        let ol = outlines(&c["outlines"]);
        let outline = |s: &StrokeShape| { let want = ol[&s.id].clone(); check_real_outline(s, &want); want };
        let got = shapes_to_barrier(&shapes(&c["shapes"]), &opts, &outline);
        parts += got.len();
        assert_close(&j_parts(&got), &c["out"], TOL, &format!("shapes_to_barrier case {i}"));
    }
    assert!(parts > 200);
}

#[test]
fn mask_scale_matches() {
    for (i, c) in cases("fill", "mask_scale").iter().enumerate() {
        let got = mask_scale(c["w"].as_f64().unwrap(), c["h"].as_f64().unwrap(), c["max"].as_f64().unwrap_or(DEFAULT_MAX_PIXELS));
        assert_close(&json!(got), &c["out"], TOL, &format!("mask_scale case {i}"));
    }
}

#[test]
fn rasterise_barrier_matches() {
    let cs = cases("fill", "rasterise_barrier");
    assert!(cs.len() >= 60);
    let mut set = 0;
    for (i, c) in cs.iter().enumerate() {
        let ol = outlines(&c["outlines"]);
        let outline = |s: &StrokeShape| { let want = ol[&s.id].clone(); check_real_outline(s, &want); want };
        let click = if c["click"].is_null() { None } else { Some((c["click"]["x"].as_f64().unwrap(), c["click"]["y"].as_f64().unwrap())) };
        let r = rasterise_barrier(&shapes(&c["shapes"]), rect(&c["bounds"]), c["scale"].as_f64().unwrap(), c["includeFills"].as_bool().unwrap(), click, &outline);
        assert_eq!((r.w, r.h), (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize), "size of case {i}");
        set += r.mask.iter().filter(|&&b| b != 0).count();
        assert_eq!(json!(r.mask), c["out"], "rasterise_barrier case {i}");
    }
    assert!(set > 1000);
}

#[test]
fn fill_region_matches() {
    let cs = cases("fill", "fill_region");
    assert!(cs.len() > 500);
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    for (i, c) in cs.iter().enumerate() {
        let o = &c["opts"];
        let f = &o["fit"];
        let opts = FillRegionOptions {
            gap: o["gap"].as_f64(),
            bounds: rect(&o["bounds"]),
            max_pixels: o["maxPixels"].as_f64(),
            include_fills: o["includeFills"].as_bool().unwrap(),
            fit: LoopOverride { simplify: f["simplify"].as_f64(), tolerance: f["tolerance"].as_f64(), corner_angle: f["cornerAngle"].as_f64(), dense: f["dense"].as_bool(), span: f["span"].as_f64() },
        };
        let ol = outlines(&c["outlines"]);
        let outline = |s: &StrokeShape| { let want = ol[&s.id].clone(); check_real_outline(s, &want); want };
        let click = V { x: c["click"]["x"].as_f64().unwrap(), y: c["click"]["y"].as_f64().unwrap() };
        let r = fill_region(&shapes(&c["shapes"]), click, &opts, &outline);
        *kinds.entry(r.kind()).or_default() += 1;
        let got = match &r {
            FillResult::Ok { paths, area, bbox, stats } => json!({ "kind": "ok", "paths": paths, "area": area, "box": j_rect(*bbox), "stats": j_stats(stats) }),
            other => json!({ "kind": other.kind(), "stats": j_stats(other.stats()) }),
        };
        assert_close(&got, &c["out"], TOL, &format!("fill_region case {i}"));
    }
    for k in ["ok", "leak", "cramped", "on-line", "outside"] {
        assert!(kinds.get(k).copied().unwrap_or(0) > 3, "{k} is covered: {kinds:?}");
    }
}

#[test]
fn paths_overlap_matches() {
    let cs = cases("fill", "paths_overlap");
    assert!(cs.len() >= 60);
    for (i, c) in cs.iter().enumerate() {
        let got = paths_overlap(&paths(&c["a"]), &paths(&c["b"]), rect(&c["bounds"]), c["maxPixels"].as_f64());
        assert_close(&json!(got), &c["out"], TOL, &format!("paths_overlap case {i}"));
    }
}
