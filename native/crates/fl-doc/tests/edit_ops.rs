//! edit_ops.rs held to what today's TypeScript gives (native/goldens/geom/editops), numbers within 1e-9.

use fl_doc::edit_ops::*;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

const TOL: f64 = 1e-9;

fn cases(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/editops").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    match serde_json::from_str::<Value>(&text).unwrap()["cases"].take() {
        Value::Array(a) => a,
        _ => panic!("no cases"),
    }
}

/// A number, or one of the words the golden writer uses for the ones JSON cannot hold.
fn num(v: &Value) -> f64 {
    match v {
        Value::String(s) => match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => panic!("not a number: {other}"),
        },
        v => v.as_f64().unwrap_or_else(|| panic!("not a number: {v}")),
    }
}

fn opt(v: &Value) -> Option<f64> {
    if v.is_null() { None } else { Some(num(v)) }
}

fn close(got: f64, want: f64, what: &str) {
    assert!(got == want || (got.is_nan() && want.is_nan()) || (got - want).abs() <= TOL * 1f64.max(got.abs()).max(want.abs()), "{what}: got {got}, want {want}");
}

fn rect(v: &Value) -> Rect {
    Rect { x: num(&v["x"]), y: num(&v["y"]), w: num(&v["w"]), h: num(&v["h"]) }
}

fn boxes(v: &Value) -> Vec<Boxed> {
    v.as_array().unwrap().iter().map(|b| Boxed { id: b["id"].as_str().unwrap().into(), bbox: rect(&b["box"]) }).collect()
}

fn same_shifts(got: &[(String, Shift)], want: &Value, what: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{what}: how many");
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g.0, w["id"].as_str().unwrap(), "{what}: id");
        close(g.1.dx, num(&w["dx"]), &format!("{what} dx"));
        close(g.1.dy, num(&w["dy"]), &format!("{what} dy"));
    }
}

fn same_matrix(got: Option<[f64; 6]>, want: &Value, what: &str) {
    match (got, want) {
        (None, Value::Null) => {}
        (Some(g), Value::Array(w)) => {
            for i in 0..6 {
                close(g[i], num(&w[i]), &format!("{what}[{i}]"));
            }
        }
        (g, w) => panic!("{what}: got {g:?}, want {w}"),
    }
}

#[test]
fn units_match() {
    for (i, c) in cases("units").iter().enumerate() {
        let (v, unit, dpi) = (num(&c["v"]), c["unit"].as_str().unwrap(), num(&c["dpi"]));
        let w = format!("units case {i}");
        close(clean_dpi(Some(dpi)), num(&c["clean"]), &w);
        close(px_to(v, unit, dpi), num(&c["px_to"]), &format!("{w} px_to"));
        close(to_px(v, unit, dpi), num(&c["to_px"]), &format!("{w} to_px"));
        close(round_in(v, unit), num(&c["round"]), &format!("{w} round"));
        assert_eq!(show_number(px_to(v, unit, dpi), unit), c["show"].as_str().unwrap(), "{w} show");
        assert_eq!(format_length(v, unit, dpi), c["length"].as_str().unwrap(), "{w} length");
    }
}

#[test]
fn align_matches() {
    for (i, c) in cases("align").iter().enumerate() {
        let bs = boxes(&c["boxes"]);
        let kind = AlignKind::of(c["kind"].as_str().unwrap()).unwrap();
        let wanted = if c["wanted"] == "page" { AlignTo::Page } else { AlignTo::Selection };
        let to = align_target(bs.len(), wanted);
        assert_eq!(to == AlignTo::Page, c["to"] == "page", "align case {i}: target");
        let union = union_box(&bs);
        assert_eq!(union.is_some(), !c["union"].is_null());
        let target = if to == AlignTo::Page { Rect { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 } } else { union.unwrap() };
        same_shifts(&align_shifts(&bs, kind, target), &c["shifts"], &format!("align case {i}"));
    }
}

#[test]
fn spread_matches() {
    for (i, c) in cases("spread").iter().enumerate() {
        let bs = boxes(&c["boxes"]);
        let axis = if c["axis"] == "across" { Axis::Across } else { Axis::Down };
        same_shifts(&spread_shifts(&bs, axis, opt(&c["gap"])), &c["shifts"], &format!("spread case {i}"));
        let g = gaps_of(&bs, axis);
        let want = c["gaps"].as_array().unwrap();
        assert_eq!(g.len(), want.len());
        for (a, b) in g.iter().zip(want) {
            close(*a, num(b), "gap");
        }
    }
}

#[test]
fn numbers_match() {
    for (i, c) in cases("numbers").iter().enumerate() {
        let b = rect(&c["box"]);
        let w = format!("numbers case {i}");
        same_matrix(move_box_to(b, opt(&c["x"]), opt(&c["y"])), &c["move"], &format!("{w} move"));
        same_matrix(size_box_to(b, opt(&c["w"]), opt(&c["h"]), c["keep"].as_bool().unwrap()), &c["size"], &format!("{w} size"));
        let pivot = if c["pivot"].is_null() { None } else { Some((num(&c["pivot"]["x"]), num(&c["pivot"]["y"]))) };
        same_matrix(turn_box_by(b, num(&c["deg"]), pivot), &c["turn"], &format!("{w} turn"));
        same_matrix(slant_box_by(b, num(&c["deg"]), pivot, c["axis"] == "x"), &c["slant"], &format!("{w} slant"));
    }
}

#[test]
fn anchors_and_page_sizes_match() {
    for (i, c) in cases("anchor").iter().enumerate() {
        let (ow, oh, nw, nh) = (num(&c["ow"]), num(&c["oh"]), num(&c["nw"]), num(&c["nh"]));
        let (dx, dy) = anchor_offset(ow, oh, nw, nh, c["anchor"].as_str().unwrap());
        close(dx, num(&c["offset"]["dx"]), &format!("anchor case {i} dx"));
        close(dy, num(&c["offset"]["dy"]), &format!("anchor case {i} dy"));
        close(clamp_size(num(&c["v"])), num(&c["clamp"]), &format!("clamp case {i}"));
    }
}
