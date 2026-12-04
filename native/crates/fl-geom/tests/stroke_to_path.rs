//! stroke_to_path.rs held to what today's TypeScript produces (native/goldens/geom/stroketopath), numbers within 1e-9.
//! The stroke outline and the two curve fitters are handed back from what the golden recorded.

mod bool_common;
mod common;
use bool_common::*;
use common::*;
use fl_format::types::Shape;
use fl_geom::shape_util::Env;
use fl_geom::stroke_to_path::*;
use serde_json::{json, Value};
use std::collections::HashSet;

fn num(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().unwrap(),
        _ => v.as_f64().unwrap(),
    }
}
fn pts(j: &Value) -> Vec<Pt> {
    j.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect()
}
fn same(a: &[Pt], b: &[Pt]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| close(p[0], q[0], TOL) && close(p[1], q[1], TOL))
}

#[test]
fn stray_matches() {
    for (i, c) in cases("stroketopath", "stray").iter().enumerate() {
        assert_close(&json!(stray_for(num(&c["smoothness"]), c["size"].as_f64().unwrap())), &c["out"], TOL, &format!("stray {i}"));
    }
}

#[test]
fn turning_strokes_matches() {
    let cs = cases("stroketopath", "turn");
    assert!(cs.len() >= 40);
    let (mut changed_total, mut singles) = (0, 0);
    for (i, c) in cs.iter().enumerate() {
        let list = items(&c["shapes"]);
        let sel: HashSet<String> = strs(&c["ids"]).into_iter().collect();
        let smoothness = c["smoothness"].as_f64().unwrap();
        let outlines = Outlines::of(&c["outlines"]);
        let outline = move |s: &fl_format::types::StrokeShape| outlines.get(s);
        let mut uid = |p: &str| p.to_string();
        let env = Env { outline: &outline, uid: &mut uid };
        let calls: Vec<(Vec<Pt>, Vec<Pt>, f64, Vec<Cubic>)> = c["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| (pts(&k["outline"]), pts(&k["sampled"]), k["stray"].as_f64().unwrap(), k["cubics"].as_array().unwrap().iter().map(|cu| std::array::from_fn(|n| [cu[n][0].as_f64().unwrap(), cu[n][1].as_f64().unwrap()])).collect()))
            .collect();
        // Hands back what the TypeScript's own sampler and fitter gave for exactly these arguments.
        let sample = |o: &[Pt], step: f64| -> Vec<Pt> {
            assert_eq!(step, 0.75);
            let want = calls.iter().find(|k| same(&k.0, o)).unwrap_or_else(|| panic!("case {i}: sampler asked for an outline the golden did not record")).1.clone();
            assert!(same(&fl_geom::curve_fit::sample_midpoint_spline(o, step, 60.0), &want), "case {i}: the real sampler differs from the recorded one");
            want
        };
        let fit = |p: &[Pt], tol: f64| -> Vec<Cubic> {
            let want = calls.iter().find(|k| same(&k.1, p) && close(k.2, tol, TOL)).unwrap_or_else(|| panic!("case {i}: fitter asked for points or a tolerance the golden did not record")).3.clone();
            let got = fl_geom::curve_fit::fit_closed(p, tol);
            assert!(got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| (0..4).all(|n| close(g[n][0], w[n][0], TOL) && close(g[n][1], w[n][1], TOL))), "case {i}: the real fitter differs from the recorded one");
            want
        };
        let cf = CurveFit { sample_midpoint_spline: &sample, fit_closed: &fit };

        if !c["single"].is_null() || list.iter().any(|s| matches!(s.shape, Shape::Stroke(_))) {
            if let Some(Shape::Stroke(st)) = list.iter().map(|s| &s.shape).find(|s| matches!(s, Shape::Stroke(_))) {
                let got = stroke_to_path(st, smoothness, &env, &cf);
                singles += got.is_some() as usize;
                let got = got.map(Shape::Path);
                assert_close(&serde_json::to_value(&got).unwrap(), &c["single"], TOL, &format!("strokeToPath {i}"));
            }
        }
        let (out, changed) = turn_strokes(&list, &sel, smoothness, &env, &cf);
        changed_total += changed;
        assert_close(&json!({ "shapes": jshapes(&out), "changed": changed }), &c["turned"], TOL, &format!("turnStrokes {i}"));
        let counts: Vec<usize> = list.iter().map(|s| point_count(&s.shape)).collect();
        assert_eq!(json!(counts), c["counts"], "pointCount {i}");
    }
    assert!(changed_total > 20 && singles > 15, "changed {changed_total}, singles {singles}");
}
