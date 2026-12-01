//! The gradient wells' pure parts held to what today's TypeScript does (`goldens/gradient-wells`, from `test/native/gradient-wells.gen.test.ts`).

use fl_doc::gradient::*;
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/gradient-wells/gradient-wells.json.gz");
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut s = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
    serde_json::from_str(&s).unwrap()
}

/// Numbers compared as numbers (1 and 1.0 are the same), objects key by key.
fn same(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1e-9 * x.abs().max(1.0), "{at}: {x} vs {y}");
        }
        (Value::Object(x), Value::Object(y)) => {
            assert_eq!(x.len(), y.len(), "{at}: keys {:?} vs {:?}", x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>());
            for (k, v) in x {
                same(v, &y[k], &format!("{at}/{k}"));
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                same(p, q, &format!("{at}/{i}"));
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

#[test]
fn a_style_is_laid_over_a_box_the_same() {
    let rows = golden()["placed"].as_array().unwrap().clone();
    assert!(rows.len() > 800);
    for (i, c) in rows.iter().enumerate() {
        let st = &c["style"];
        // The golden's stops can hold odd positions on purpose; they are read the way the style reader keeps them.
        let style = Style { kind: st["kind"].as_str().unwrap().into(), stops: st["stops"].as_array().unwrap().iter().map(|x| Stop { at: x["at"].as_f64().unwrap(), color: x["color"].as_str().unwrap().into() }).collect(), angle: st["angle"].as_f64().unwrap() };
        let b = &c["box"];
        let out = place_gradient(&style, (b["x0"].as_f64().unwrap(), b["y0"].as_f64().unwrap(), b["x1"].as_f64().unwrap(), b["y1"].as_f64().unwrap()));
        same(&out, &c["out"], &format!("placed {i}"));
    }
}

#[test]
fn a_placed_gradient_gives_its_style_back() {
    for (i, c) in golden()["styles"].as_array().unwrap().iter().enumerate() {
        let out = style_of(&c["g"]).to_json();
        same(&out, &c["out"], &format!("style {i}"));
    }
}

#[test]
fn what_shapes_hold_is_read_the_same() {
    for (i, c) in golden()["shared"].as_array().unwrap().iter().enumerate() {
        let list: Vec<Option<&Value>> = c["list"].as_array().unwrap().iter().map(|g| (!g.is_null()).then_some(g)).collect();
        let out = &c["out"];
        match shared_paint(&list) {
            SharedPaint::None => assert_eq!(out["state"], "none", "{i}"),
            SharedPaint::Plain => assert_eq!(out["state"], "plain", "{i}"),
            SharedPaint::Same(s) => {
                assert_eq!(out["state"], "same", "{i}");
                same(&s.to_json(), &out["style"], &format!("shared {i}"));
            }
            SharedPaint::Differ(n) => {
                assert_eq!(out["state"], "differ", "{i}");
                assert_eq!(n as u64, out["count"].as_u64().unwrap());
            }
        }
    }
    for c in golden()["colourLists"].as_array().unwrap() {
        let list: Vec<String> = c["list"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().into()).collect();
        match (shared_colour(&list), &c["out"]) {
            (SharedColour::None, o) => assert_eq!(o["state"], "none"),
            (SharedColour::Same(col), o) => assert_eq!((o["state"].as_str(), o["color"].as_str()), (Some("same"), Some(col.as_str()))),
            (SharedColour::Differ(n), o) => assert_eq!((o["state"].as_str(), o["count"].as_u64()), (Some("differ"), Some(n as u64))),
        }
    }
}

#[test]
fn the_colours_and_kind_make_the_same_key() {
    for (i, c) in golden()["keys"].as_array().unwrap().iter().enumerate() {
        assert_eq!(stops_key(&c["g"]), c["out"].as_str().unwrap(), "key {i}");
    }
}

#[test]
fn the_helpers_for_a_first_gradient_agree() {
    let g = golden();
    for c in g["starters"].as_array().unwrap() {
        let base = c["base"].as_str().unwrap();
        for (stops, other) in [(&c["out"], "#ffffff"), (&c["other"], "#000000")] {
            let mine = stops_json(&starter_stops(base, other));
            same(&mine, stops, "starter");
        }
    }
    for c in g["lighter"].as_array().unwrap() {
        assert_eq!(lighter(c["c"].as_str().unwrap()), c["out"].as_str().unwrap(), "lighter of {}", c["c"]);
    }
    for c in g["firsts"].as_array().unwrap() {
        let stops = sorted_stops(c["stops"].as_array().unwrap());
        assert_eq!(first_color(&stops), c["out"].as_str().unwrap());
    }
}
