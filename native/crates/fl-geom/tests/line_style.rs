//! line_style.rs and width_edit.rs held to what today's TypeScript produces (native/goldens/geom/linestyle and widthedit),
//! numbers within 1e-9.

mod bool_common;
mod common;
use bool_common::*;
use common::*;
use fl_format::types::{ArrowHead, LineCap, PathShape, PathStroke, Shape, SubPath, WidthStop};
use fl_geom::bezier::V;
use fl_geom::line_style::*;
use fl_geom::width_edit::*;
use serde_json::{json, Value};
use std::collections::HashSet;

fn stroke(j: &Value) -> PathStroke {
    serde_json::from_value(j.clone()).unwrap_or_else(|e| panic!("stroke {j}: {e}"))
}
fn sub_path(j: &Value) -> SubPath {
    serde_json::from_value(j.clone()).unwrap()
}
fn stops(j: &Value) -> Option<Vec<WidthStop>> {
    if j.is_null() { None } else { Some(serde_json::from_value(j.clone()).unwrap()) }
}
fn jv2(v: V) -> Value {
    json!({ "x": v.x, "y": v.y })
}
macro_rules! field {
    ($j:expr, $k:expr) => {
        match $j.get($k) {
            None => Edit::Keep,
            Some(Value::Null) => Edit::Remove,
            Some(v) => Edit::Set(serde_json::from_value(v.clone()).unwrap()),
        }
    };
}
fn patch(j: &Value) -> StylePatch {
    StylePatch { dash: field!(j, "dash"), dash_offset: field!(j, "dashOffset"), arrow_start: field!(j, "arrowStart"), arrow_end: field!(j, "arrowEnd"), arrow_size: field!(j, "arrowSize"), widths: field!(j, "widths"), cap: field!(j, "cap"), trim: field!(j, "trim") }
}
fn jstroke(s: &PathStroke) -> Value {
    serde_json::to_value(s).unwrap()
}
fn jrun(r: &Run) -> Value {
    json!({ "pts": r.pts.iter().map(|p| jv2(*p)).collect::<Vec<_>>(), "at": r.at, "closed": r.closed, "total": r.total })
}
fn jhead(h: &Option<Head>) -> Value {
    match h {
        None => Value::Null,
        Some(h) => {
            let mut v = json!({ "kind": if h.kind == HeadKind::Fill { "fill" } else { "line" }, "paths": serde_json::to_value(&h.paths).unwrap() });
            if let Some(c) = &h.cap {
                v["cap"] = json!(c.as_str());
            }
            v
        }
    }
}
fn jpath(p: &PathShape) -> Value {
    serde_json::to_value(Shape::Path(p.clone())).unwrap()
}
fn jparts(p: &[StrokePart]) -> Value {
    Value::Array(p.iter().map(|x| json!({ "role": x.role, "shape": jpath(&x.shape) })).collect())
}
macro_rules! jopt {
    ($o:expr) => {
        serde_json::to_value($o).unwrap()
    };
}

#[test]
fn presets_and_kinds_match() {
    let c = &cases("linestyle", "presets")[0];
    for k in DASH_KINDS {
        let want = &c["dash"][k.key()];
        assert_eq!(want["label"], k.label());
        assert_eq!(want.get("dash").map(|d| serde_json::from_value::<Vec<f64>>(d.clone()).unwrap()), k.dash(), "dash {}", k.key());
        assert_eq!(want.get("cap").and_then(|c| c.as_str()), k.cap().as_ref().map(|c| c.as_str()), "cap {}", k.key());
    }
    for k in WIDTH_KINDS {
        let want = &c["width"][k.key()];
        assert_eq!(want["label"], k.label());
        assert_eq!(want.get("widths").map(|d| serde_json::from_value::<Vec<WidthStop>>(d.clone()).unwrap()), k.widths(), "widths {}", k.key());
    }
    for h in [ArrowHead::Triangle, ArrowHead::Open, ArrowHead::Dot, ArrowHead::Bar] {
        assert_eq!(c["heads"][h.as_str()], arrow_head_label(&h).unwrap());
    }
    assert_eq!(c["dot"], DOT);

    for (i, c) in cases("linestyle", "kinds").iter().enumerate() {
        if c.get("dash").is_some() {
            let d: Option<Vec<f64>> = serde_json::from_value(c["dash"].clone()).unwrap();
            assert_eq!(json!(dash_kind_of(d.as_deref()).map(|k| k.key())), c["out"], "dash kind {i}");
        } else if c.get("widths").is_some() {
            let w = stops(&c["widths"]);
            assert_eq!(json!(width_kind_of(w.as_deref()).map(|k| k.key())), c["wout"], "width kind {i}");
        } else if let Some(k) = c.get("dashKind") {
            let p = dash_patch(DashKind::from_key(k.as_str().unwrap()).unwrap());
            assert_eq!(p, patch(&c["patch"]), "dash patch {i}");
        } else {
            let p = width_patch(WidthKind::from_key(c["widthKind"].as_str().unwrap()).unwrap());
            assert_eq!(p, patch(&c["patch"]), "width patch {i}");
        }
    }
}

#[test]
fn stroke_functions_match() {
    let cs = cases("linestyle", "strokes");
    assert!(cs.len() >= 80);
    for (i, c) in cs.iter().enumerate() {
        let st = stroke(&c["st"]);
        let ch = &c["choice"];
        let s = |k: &str| ch.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
        let choice = LineStyleChoice { line_dash: s("lineDash"), line_width: s("lineWidth"), arrow_start: s("arrowStart"), arrow_end: s("arrowEnd") };
        assert_close(&jstroke(&stroke_with_style(&st, &choice)), &c["withStyle"], TOL, &format!("withStyle {i}"));
        for (j, p) in c["patches"].as_array().unwrap().iter().enumerate() {
            assert_close(&jstroke(&apply_patch(&st, &patch(&p["patch"]))), &p["out"], TOL, &format!("applyPatch {i}.{j}"));
        }
        assert_close(&json!(dash_px(Some(&st))), &c["dashPx"], TOL, &format!("dashPx {i}"));
        assert_close(&json!(dash_offset_px(&st)), &c["dashOffsetPx"], TOL, &format!("dashOffsetPx {i}"));
        assert_close(&json!(clean_widths(st.widths.as_deref())), &c["cleanWidths"], TOL, &format!("cleanWidths {i}"));
        assert_close(&jstroke(&clean_stroke_style(&st)), &c["clean"], TOL, &format!("clean {i}"));
        assert_eq!(json!(has_line_style(Some(&st))), c["has"], "has {i}");
        assert_close(&json!(style_reach(&st)), &c["reach"], TOL, &format!("reach {i}"));
        assert_close(&json!(head_length(&st)), &c["headLength"], TOL, &format!("headLength {i}"));
    }
}

#[test]
fn flatten_dashes_and_widths_match() {
    for (i, c) in cases("linestyle", "flatten").iter().enumerate() {
        assert_close(&jrun(&flatten(&sub_path(&c["sp"]))), &c["out"], TOL, &format!("flatten {i}"));
    }
    for (i, c) in cases("linestyle", "dash_windows").iter().enumerate() {
        let pattern: Vec<f64> = serde_json::from_value(c["pattern"].clone()).unwrap();
        let got = dash_windows(c["total"].as_f64().unwrap(), &pattern, c["offset"].as_f64().unwrap());
        assert_close(&json!(got.iter().map(|w| [w.0, w.1]).collect::<Vec<_>>()), &c["out"], TOL, &format!("dashWindows {i}"));
    }
    for (i, c) in cases("linestyle", "width_at").iter().enumerate() {
        let w = stops(&c["stops"]);
        let got: Vec<f64> = [-0.2, 0.0, 0.1, 0.3, 0.45, 0.5, 0.7, 0.99, 1.0, 1.5].iter().map(|&t| width_at(w.as_deref(), t)).collect();
        assert_close(&json!(got), &c["out"], TOL, &format!("widthAt {i}"));
    }
}

#[test]
fn line_area_styled_matches() {
    let cs = cases("linestyle", "line_area_styled");
    let mut some = 0;
    for (i, c) in cs.iter().enumerate() {
        let got = line_area_styled(&paths(&c["paths"]), &stroke(&c["st"]), c["bake"].as_bool().unwrap());
        some += got.is_some() as usize;
        assert_close(&jopt!(&got), &c["out"], TOL, &format!("lineAreaStyled {i}"));
    }
    assert!(some > 40, "only {some} areas");
}

#[test]
fn ends_and_heads_match() {
    for (i, c) in cases("linestyle", "ends_and_heads").iter().enumerate() {
        let sp = sub_path(&c["sp"]);
        let st = stroke(&c["st"]);
        assert_close(&jopt!(&trim_end(&sp, c["d"].as_f64().unwrap())), &c["trimEnd"], TOL, &format!("trimEnd {i}"));
        assert_close(&serde_json::to_value(reverse_path(&sp)).unwrap(), &c["reverse"], TOL, &format!("reverse {i}"));
        let heads: Vec<Value> = [ArrowHead::Triangle, ArrowHead::Open, ArrowHead::Dot, ArrowHead::Bar].iter().map(|h| jhead(&head_for(&sp, h, &st))).collect();
        assert_close(&Value::Array(heads), &c["heads"], TOL, &format!("headFor {i}"));
    }
}

#[test]
fn expand_stroke_matches() {
    let cs = cases("linestyle", "expand_stroke");
    assert!(cs.len() >= 120);
    let mut many = 0;
    for (i, c) in cs.iter().enumerate() {
        let Shape::Path(s) = shape(&c["shape"]) else { panic!("path") };
        let o = &c["opts"];
        let got = expand_stroke(&s, ExpandOptions { bake_dashes: o["bakeDashes"].as_bool().unwrap(), split: o["split"].as_bool().unwrap() });
        many += (got.len() > 1) as usize;
        assert_close(&jparts(&got), &c["out"], TOL, &format!("expandStroke {i}"));
    }
    assert!(many > 30, "only {many} expanded");
}

#[test]
fn restyle_matches() {
    for (i, c) in cases("linestyle", "restyle").iter().enumerate() {
        let list = shapes(&c["shapes"]);
        let ids: HashSet<String> = strs(&c["ids"]).into_iter().collect();
        let p = patch(&c["patch"]);
        let (out, changed, skipped) = restyle_shapes(&list, &ids, &|_| p.clone());
        assert_close(&json!({ "shapes": out, "changed": changed, "skipped": skipped }), &c["constant"], TOL, &format!("restyle const {i}"));
        let by_width = |st: &PathStroke| -> StylePatch {
            if st.width > 4.0 {
                StylePatch { dash: Edit::Remove, ..Default::default() }
            } else {
                StylePatch { widths: Edit::Set(vec![WidthStop { at: 0.0, w: 1.0, rest: Default::default() }, WidthStop { at: 1.0, w: 0.4, rest: Default::default() }]), ..Default::default() }
            }
        };
        let (out, changed, skipped) = restyle_shapes(&list, &ids, &by_width);
        assert_close(&json!({ "shapes": out, "changed": changed, "skipped": skipped }), &c["byWidth"], TOL, &format!("restyle width {i}"));
    }
    let _ = LineCap::Round;
}

fn jspot(s: &Spot) -> Value {
    json!({ "t": s.t, "x": s.x, "y": s.y, "nx": s.nx, "ny": s.ny })
}

#[test]
fn spots_match() {
    let cs = cases("widthedit", "spots");
    for (i, c) in cs.iter().enumerate() {
        let sp = sub_path(&c["sp"]);
        let p = rv_(&c["p"]);
        let near = nearest_spot(&sp, p);
        let want = &c["nearest"];
        match (&near, want.is_null()) {
            (None, true) => {}
            (Some((s, d)), false) => {
                let mut got = jspot(s);
                got["dist"] = json!(d);
                assert_close(&got, want, TOL, &format!("nearest {i}"));
            }
            _ => panic!("nearest {i}: got {near:?}, want {want}"),
        }
        let at: Vec<Value> = c["ts"].as_array().unwrap().iter().map(|t| spot_at(&sp, t.as_f64().unwrap()).map_or(Value::Null, |s| jspot(&s))).collect();
        assert_close(&Value::Array(at), &c["at"], TOL, &format!("spotAt {i}"));
        let w = stops(&c["stops"]);
        let line_width = c["lineWidth"].as_f64().unwrap();
        let hs: Vec<Value> = stop_handles(&sp, w.as_deref(), line_width).iter().map(|h| json!({ "index": h.index, "centre": jv2(h.centre), "left": jv2(h.left), "right": jv2(h.right), "w": h.w })).collect();
        assert_close(&Value::Array(hs), &c["handles"], TOL, &format!("handles {i}"));
        if let Some((s, _)) = near {
            let d = &c["drag"];
            assert_close(&json!(grab_offset(&s, p, 0.8, line_width)), &d["grab"], TOL, &format!("grab {i}"));
            assert_close(&json!(width_from_drag(&s, p, 0.4, line_width)), &d["w"], TOL, &format!("drag {i}"));
            assert_close(&json!(width_from_drag(&s, p, -3.0, 0.0)), &d["w0"], TOL, &format!("drag0 {i}"));
        }
    }
}

fn rv_(j: &Value) -> V {
    V { x: j["x"].as_f64().unwrap(), y: j["y"].as_f64().unwrap() }
}

#[test]
fn stop_edits_match() {
    let cs = cases("widthedit", "edits");
    assert!(cs.len() > 50);
    for (i, c) in cs.iter().enumerate() {
        let w = stops(&c["stops"]);
        let (t, wd) = (c["t"].as_f64().unwrap(), c["w"].as_f64().unwrap());
        let idx = |o: Option<usize>| json!(o.map_or(-1, |x| x as i64));
        let near: Vec<Value> = [0.015, 0.3, 1e-9].iter().map(|&tol| idx(stop_near(w.as_deref(), t, tol))).collect();
        assert_eq!(Value::Array(near), c["near"], "near {i}");
        assert_eq!(idx(stop_near(w.as_deref(), t, SAME_SPOT)), c["nearDefault"], "nearDefault {i}");
        assert_close(&json!(set_width_at(w.as_deref(), t, wd)), &c["set"], TOL, &format!("set {i}"));
        let (st, index) = add_stop_here(w.as_deref(), t);
        assert_close(&json!({ "stops": st, "index": index.map_or(-1, |x| x as i64) }), &c["add"], TOL, &format!("add {i}"));
        assert_eq!(json!(is_even(w.as_deref())), c["even"], "even {i}");
        let s = w.clone().unwrap_or_default();
        if !s.is_empty() {
            for m in c["move"].as_array().unwrap() {
                let k = m["i"].as_i64().unwrap();
                assert_close(&json!(move_stop(&s, k, wd, None)), &m["a"], TOL, &format!("move a {i} {k}"));
                assert_close(&json!(move_stop(&s, k, wd, Some(t))), &m["b"], TOL, &format!("move b {i} {k}"));
            }
            for m in c["remove"].as_array().unwrap() {
                let k = m["i"].as_i64().unwrap();
                assert_close(&json!(remove_stop(&s, k)), &m["out"], TOL, &format!("remove {i} {k}"));
            }
        }
    }
}
