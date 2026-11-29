//! regions.rs held to what today's TypeScript produces (native/goldens/geom/regions), numbers within 1e-9.

mod bool_common;
mod common;
use bool_common::*;
use common::*;
use fl_geom::merge::BBox;
use fl_geom::regions::*;
use fl_geom::shape_util::{shape_id, Env};
use serde_json::{json, Value};

fn plan_of(c: &Value) -> BuildPlan {
    let ids = |j: &Value| j.as_array().unwrap().iter().filter_map(|v| v.as_u64().map(|x| x as usize)).collect::<Vec<_>>();
    BuildPlan { join: ids(&c["join"]), remove: ids(&c["remove"]) }
}

#[test]
fn regions_match() {
    let ids = Ids::new();
    let cs = cases("regions", "regions");
    assert!(cs.len() >= 60);
    let (mut regions, mut built) = (0, 0);
    for (i, c) in cs.iter().enumerate() {
        ids.reset();
        let shapes = items(&c["shapes"]);
        let outlines = Outlines::of(&c["outlines"]);
        let outline = move |s: &fl_format::types::StrokeShape| outlines.get(s);
        let mut uid = |p: &str| ids.next(p);
        let mut env = Env { outline: &outline, uid: &mut uid };
        let a = build_regions(&shapes, &mut env);
        let got: Vec<Value> = a.regions.iter().map(|r| json!({ "id": r.id, "members": r.members, "geom": jgeom(&r.geom), "box": jbox(Some(r.bbox)), "area": r.area })).collect();
        regions += got.len();
        assert_close(&Value::Array(got), &c["regions"], TOL, &format!("regions case {i}"));
        let kept: Vec<&str> = a.shapes.iter().map(|s| shape_id(&s.shape)).collect();
        assert_eq!(json!(kept), c["kept"], "kept case {i}");

        let probes: Vec<(f64, f64)> = c["probes"].as_array().unwrap().iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
        let at: Vec<Value> = probes
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let near = match k % 3 {
                    0 => Some(k % a.regions.len().max(1)),
                    _ => None,
                };
                json!(region_at(&a, p.0, p.1, near))
            })
            .collect();
        assert_eq!(Value::Array(at), c["at"], "regionAt case {i}");
        let cluster: Vec<Value> = probes[..4].iter().map(|p| json!(cluster_at(&shapes, p.0, p.1, &mut env).iter().map(|s| shape_id(&s.shape).to_string()).collect::<Vec<_>>())).collect();
        assert_eq!(Value::Array(cluster), c["cluster"], "cluster case {i}");

        for (j, p) in c["plans"].as_array().unwrap().iter().enumerate() {
            let plan = plan_of(p);
            // Ids past the end of the list (the 99) came through the JSON as numbers too.
            assert_eq!(json!(plans_nothing(&a, &plan)), p["nothing"], "nothing case {i} plan {j}");
            let mut jj: Vec<usize> = Vec::new();
            for &x in &plan.join {
                if a.regions.get(x).is_some() && !jj.contains(&x) {
                    jj.push(x);
                }
            }
            if !jj.is_empty() {
                assert_eq!(json!(look_matters(&a, &jj)), p["matters"], "matters case {i} plan {j}");
            }
            for (name, look) in [("dragged", BuildLook::Dragged), ("bottom", BuildLook::Bottom)] {
                let n = std::cell::Cell::new(0);
                let mut new_id = || {
                    n.set(n.get() + 1);
                    format!("n{}", n.get())
                };
                let got = match apply_build(&shapes, &a, &plan, look, &mut new_id) {
                    None => json!("nothing"),
                    Some(r) => {
                        built += 1;
                        json!({ "shapes": jshapes(&r.shapes), "made": r.made, "ids": r.ids, "joined": r.joined, "removed": r.removed })
                    }
                };
                assert_close(&got, &p[name], TOL, &format!("build case {i} plan {j} {name}"));
            }
        }
    }
    assert!(regions > 100 && built > 100, "regions {regions}, built {built}");
    let _ = BBox { x0: 0.0, y0: 0.0, x1: 0.0, y1: 0.0 };
}

#[test]
fn along_and_point_in_geom_match() {
    for (i, c) in cases("regions", "along").iter().enumerate() {
        let (a, b) = (&c["a"], &c["b"]);
        let cap = c["cap"].as_u64().map(|x| x as usize).unwrap_or(96);
        let got = along((a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap()), (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap()), c["step"].as_f64().unwrap(), cap);
        let got: Vec<Value> = got.iter().map(|p| json!({ "x": p.0, "y": p.1 })).collect();
        assert_close(&Value::Array(got), &c["out"], TOL, &format!("along case {i}"));
    }
    for (i, c) in cases("regions", "point_in_geom").iter().enumerate() {
        let g = geom(&c["geom"]);
        let got: Vec<bool> = c["pts"].as_array().unwrap().iter().map(|p| point_in_geom(&g, p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
        assert_eq!(json!(got), c["out"], "pointInGeom case {i}");
    }
}
