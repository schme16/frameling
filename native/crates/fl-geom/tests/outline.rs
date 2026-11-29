//! outline.rs held to what today's TypeScript and perfect-freehand produce (native/goldens/geom/outline).
//! The polygons are compared vertex for vertex; they came out bit for bit the same where the maths allows, else 1e-9.

mod common;
use common::*;
use fl_format::types::StrokeShape;
use fl_geom::outline::*;
use serde_json::{Value, json};

const TOL: f64 = 1e-9;

fn pts(v: &[Pt]) -> Value {
    Value::Array(v.iter().map(|p| json!([p[0], p[1]])).collect())
}

#[test]
fn stroke_outlines_match() {
    let cs = cases("outline", "stroke_outline");
    assert!(cs.len() >= 300);
    let mut exact = 0;
    for (i, c) in cs.iter().enumerate() {
        let s: StrokeShape = serde_json::from_value(c["stroke"].clone()).unwrap();
        let got = pts(&stroke_outline(&s));
        assert_close(&got, &c["outline"], TOL, &format!("outline case {i}"));
        if got == c["outline"] {
            exact += 1;
        }
        assert_close(&pts(&stroke_outline_whole(&s)), &c["whole"], TOL, &format!("whole case {i}"));
    }
    eprintln!("stroke outlines: {exact} of {} bit for bit", cs.len());
}

#[test]
fn get_stroke_matches() {
    let cs = cases("outline", "get_stroke");
    assert!(cs.len() >= 80);
    for (i, c) in cs.iter().enumerate() {
        let input: Vec<[f64; 3]> = c["input"].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap()]).collect();
        let o = &c["options"];
        let opts = StrokeOptions {
            size: o["size"].as_f64().unwrap(),
            thinning: o["thinning"].as_f64().unwrap(),
            smoothing: o["smoothing"].as_f64().unwrap(),
            streamline: o["streamline"].as_f64().unwrap(),
            simulate_pressure: o["simulatePressure"].as_bool().unwrap(),
            start: EndOptions { taper: o["start"]["taper"].as_f64().unwrap(), cap: o["start"]["cap"].as_bool().unwrap() },
            end: EndOptions { taper: o["end"]["taper"].as_f64().unwrap(), cap: o["end"]["cap"].as_bool().unwrap() },
            last: o["last"].as_bool().unwrap(),
        };
        let sp = get_stroke_points(&input, opts.streamline, opts.size, opts.last);
        let want = c["points"].as_array().unwrap();
        assert_eq!(sp.len(), want.len(), "points case {i}");
        for (k, (g, w)) in sp.iter().zip(want).enumerate() {
            let got = json!({ "point": g.point, "pressure": g.pressure, "vector": g.vector, "distance": g.distance, "runningLength": g.running_length });
            assert_close(&got, w, TOL, &format!("points case {i}[{k}]"));
        }
        assert_close(&pts(&get_stroke(&input, &opts)), &c["outline"], TOL, &format!("get_stroke case {i}"));
    }
}
