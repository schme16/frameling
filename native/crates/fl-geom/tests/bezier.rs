//! bezier.rs and matrix.rs held to what today's TypeScript produces (native/goldens/geom/bezier and /matrix).
//! Numbers within 1e-9 relative. The JavaScript `Math.hypot`, `acos`, `cos` and `sin` are matched as far as Rust's
//! libm allows; every golden here agrees well inside that.

mod common;
use common::*;
use fl_geom::bezier::*;
use fl_geom::matrix::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

#[test]
fn rdp_matches() {
    let cs = cases("bezier", "rdp");
    assert!(cs.len() > 60);
    for (i, c) in cs.iter().enumerate() {
        let got = rdp(&rvs(&c["pts"]), c["eps"].as_f64().unwrap());
        assert_close(&jvs(&got), &c["out"], TOL, &format!("rdp case {i}"));
    }
}

#[test]
fn fit_curve_matches() {
    let cs = cases("bezier", "fit_curve");
    assert!(cs.len() > 100);
    for (i, c) in cs.iter().enumerate() {
        let got = fit_curve(&rvs(&c["pts"]), c["tol"].as_f64().unwrap(), rv(&c["t1"]), rv(&c["t2"]));
        let got = Value::Array(got.iter().map(jcubic).collect());
        assert_close(&got, &c["out"], TOL, &format!("fit_curve case {i}"));
    }
}

#[test]
fn eval_cubic_matches() {
    for (i, c) in cases("bezier", "eval_cubic").iter().enumerate() {
        let b = rvs(&c["b"]);
        let got = eval_cubic(&[b[0], b[1], b[2], b[3]], c["t"].as_f64().unwrap());
        assert_close(&jv(got), &c["out"], TOL, &format!("eval_cubic case {i}"));
    }
}

#[test]
fn find_corners_matches() {
    let cs = cases("bezier", "find_corners");
    assert!(cs.len() > 20);
    for (i, c) in cs.iter().enumerate() {
        let got = find_corners(&rvs(&c["p"]), c["angle"].as_f64().unwrap(), 4);
        assert_eq!(json!(got), c["out"], "find_corners case {i}");
    }
}

#[test]
fn fit_closed_loop_matches() {
    let cs = cases("bezier", "fit_closed_loop");
    assert!(cs.len() > 100);
    let mut some = 0;
    for (i, c) in cs.iter().enumerate() {
        let o = &c["opts"];
        let opts = if o.is_null() {
            DEFAULT_LOOP
        } else {
            LoopOptions {
                simplify: o["simplify"].as_f64().unwrap(),
                tolerance: o["tolerance"].as_f64().unwrap(),
                corner_angle: o["cornerAngle"].as_f64().unwrap(),
                dense: o["dense"].as_bool().unwrap_or(false),
                span: o["span"].as_f64(),
            }
        };
        let got = fit_closed_loop(&rvs(&c["loop"]), &opts);
        some += got.is_some() as usize;
        let got = match got {
            Some(sp) => serde_json::to_value(sp).unwrap(),
            None => Value::Null,
        };
        assert_close(&got, &c["out"], TOL, &format!("fit_closed_loop case {i}"));
    }
    assert!(some > 100);
}

#[test]
fn sample_sub_path_matches() {
    let cs = cases("bezier", "sample_sub_path");
    assert!(cs.len() > 5);
    for (i, c) in cs.iter().enumerate() {
        let sp: fl_format::types::SubPath = serde_json::from_value(c["sp"].clone()).unwrap();
        let got = sample_sub_path(&sp, c["per"].as_u64().unwrap() as usize);
        assert_close(&jvs(&got), &c["out"], TOL, &format!("sample_sub_path case {i}"));
    }
}

#[test]
fn matrix_matches() {
    let cs = cases("matrix", "matrix");
    assert!(cs.len() > 400);
    for (i, c) in cs.iter().enumerate() {
        let what = format!("matrix case {i} {}", c["fn"]);
        let x = c["x"].as_f64();
        let (cx, cy) = (c["cx"].as_f64().unwrap_or(0.0), c["cy"].as_f64().unwrap_or(0.0));
        let got = match c["fn"].as_str().unwrap() {
            "multiply" => jmat(&multiply(&rmat(&c["a"]), &rmat(&c["b"]))),
            "about" => jmat(&about(&rmat(&c["m"]), cx, cy)),
            "apply" => {
                let (px, py) = apply(&rmat(&c["m"]), c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap());
                json!({ "x": px, "y": py })
            }
            "matrixScale" => json!(matrix_scale(&rmat(&c["m"]))),
            "flips" => json!(flips(&rmat(&c["m"]))),
            "translate" => jmat(&translate(x.unwrap(), c["y"].as_f64().unwrap())),
            "scaleBy" => jmat(&scale_by(x.unwrap(), c["y"].as_f64().unwrap())),
            "scaleAbout" => jmat(&scale_about(x.unwrap(), c["y"].as_f64().unwrap(), cx, cy)),
            "rotateBy" => jmat(&rotate_by(x.unwrap())),
            "rotateAbout" => jmat(&rotate_about(x.unwrap(), cx, cy)),
            other => panic!("unknown {other}"),
        };
        assert_close(&got, &c["out"], TOL, &what);
    }
}

#[test]
fn identity_is_multiplicative_identity() {
    let m = [2.0, 0.5, -1.0, 3.0, 4.0, 5.0];
    assert_eq!(multiply(&IDENTITY, &m), m);
    assert_eq!(multiply(&m, &IDENTITY), m);
}
