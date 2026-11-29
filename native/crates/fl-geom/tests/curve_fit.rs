//! curve_fit.rs held to what today's TypeScript produces (native/goldens/geom/curvefit), numbers within 1e-9.

mod common;
use common::*;
use fl_geom::curve_fit::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn pts(j: &Value) -> Vec<Pt> {
    j.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect()
}
fn jpts(p: &[Pt]) -> Value {
    Value::Array(p.iter().map(|q| json!([q[0], q[1]])).collect())
}
fn jcubics(c: &[Cubic]) -> Value {
    Value::Array(c.iter().map(|q| Value::Array(q.iter().map(|p| json!([p[0], p[1]])).collect())).collect())
}

#[test]
fn sampling_and_fitting_match() {
    let cs = cases("curvefit", "sample_midpoint_spline");
    assert!(cs.len() >= 40);
    let mut fitted = 0;
    for (i, c) in cs.iter().enumerate() {
        let got = sample_midpoint_spline(&pts(&c["outline"]), c["step"].as_f64().unwrap(), c["cap"].as_f64().unwrap());
        assert_close(&jpts(&got), &c["out"], TOL, &format!("sample case {i}"));
        // Fit the golden's own samples, so a sampling difference cannot hide in a fit.
        let dense = pts(&c["out"]);
        for (k, f) in c["fits"].as_array().unwrap().iter().enumerate() {
            let out = fit_closed(&dense, f["tol"].as_f64().unwrap());
            assert_close(&jcubics(&out), &f["out"], TOL, &format!("fit case {i}.{k}"));
            fitted += 1;
        }
    }
    assert!(fitted >= 120);
}

#[test]
fn hand_made_outlines_match() {
    let cs = cases("curvefit", "fit_closed");
    assert!(cs.len() >= 30);
    for (i, c) in cs.iter().enumerate() {
        let out = fit_closed(&pts(&c["pts"]), c["tol"].as_f64().unwrap());
        assert_close(&jcubics(&out), &c["out"], TOL, &format!("fit case {i}"));
    }
}
