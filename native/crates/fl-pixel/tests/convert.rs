//! Turn into pixels and Turn into shapes held to today's TypeScript (`test/native/pixelrest3.gen.test.ts` writes
//! `native/goldens/pixelrest3/convert.json.gz`).

use base64::Engine as _;
use fl_pixel::convert::apply::*;
use fl_pixel::convert::raster::*;
use fl_pixel::convert::scope::*;
use fl_pixel::convert::separate::separate_colours;
use fl_pixel::convert::shapes::*;
use fl_pixel::convert::size::*;
use fl_pixel::convert::Way;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest3/convert.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Equal as documents, numbers within a hair (curve fits are arithmetic, and may land in the last digit).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            x == y || (x - y).abs() <= 1e-7 * 1f64.max(x.abs()).max(y.abs())
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn check(got: &Value, want: &Value, what: &str) {
    assert!(same(got, want), "{what}:\n got {got}\nwant {want}");
}

fn b64(t: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(t).unwrap()
}

fn counter() {
    let n = std::cell::Cell::new(0u32);
    fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
        n.set(n.get() + 1);
        format!("{p}{}", n.get())
    })));
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn sizes_are_todays() {
    let g = golden();
    let s = &g["sizes"];
    for c in s["clamp"].as_array().unwrap() {
        assert_eq!(clamp_pixel_size(c["n"].as_f64(), 3.0), f(&c["out"]), "clamp {}", c["n"]);
    }
    for c in s["grids"].as_array().unwrap() {
        let (w, h) = grid_of(f(&c["w"]), f(&c["h"]), f(&c["ps"]));
        check(&json!({"width": w, "height": h}), &c["out"], "grid");
    }
    for c in s["choices"].as_array().unwrap() {
        check(&json!(size_choices(f(&c["w"]), f(&c["h"]))), &c["out"], "choices");
    }
    for c in s["usual"].as_array().unwrap() {
        assert_eq!(usual_pixel_size(&c["doc"]), f(&c["size"]), "usual {}", c["doc"]);
        for e in c["edges"].as_array().unwrap() {
            assert_eq!(edges_for_pixels(&c["doc"], f(&e["ps"]), e["pref"].as_str().unwrap()), e["out"].as_str().unwrap(), "edges {e}");
        }
    }
    for c in s["words"].as_array().unwrap() {
        assert_eq!(bytes_words(f(&c["n"])), c["out"].as_str().unwrap(), "words {}", c["n"]);
    }
    for c in s["bytes"].as_array().unwrap() {
        assert_eq!(grid_bytes(f(&c["w"]), f(&c["h"]), f(&c["n"])), f(&c["out"]));
    }
}

fn bake_json(b: &Bake) -> Value {
    let mut v = json!({"start": b.start, "length": b.length, "frame": b.frame, "drawingId": b.drawing_id, "key": b.key});
    if let Some(o) = &b.offset {
        v["offset"] = o.clone();
    }
    v
}

#[test]
fn the_drawings_a_conversion_reaches_are_todays() {
    let g = golden();
    let layers = g["layers"].as_array().unwrap();
    assert!(g["scopes"].as_array().unwrap().len() > 150);
    for c in g["scopes"].as_array().unwrap() {
        let layer = layers.iter().find(|l| l["id"] == c["layer"]).unwrap();
        let clip = c["clip"].as_object().map(|o| (f(&o["start"]), f(&o["end"])));
        let bakes = bakes_for(layer, FramesWhere::of(c["where"].as_str().unwrap()), f(&c["frame"]), clip);
        let got: Vec<Value> = bakes.iter().map(bake_json).collect();
        check(&json!(got), &c["bakes"], &format!("bakes {} {} {}", c["layer"], c["where"], c["frame"]));
        assert_eq!(picture_count(&bakes) as f64, f(&c["count"]));
        assert_eq!(covers_layer(layer, &bakes), c["covers"].as_bool().unwrap());
    }
    let clips = g["clips"].as_array().unwrap();
    for c in g["arounds"].as_array().unwrap() {
        let got = clip_around(clips, f(&c["frame"]), c["clicked"].as_str());
        let want = c["out"].as_object().map(|o| (f(&o["start"]), f(&o["end"])));
        assert_eq!(got, want, "around {c}");
    }
    for a in g["arts"].as_array().unwrap() {
        assert_eq!(has_art(&a["doc"], &a["layer"]), a["out"].as_bool().unwrap(), "art {a}");
    }
}

fn trace_opts(o: &Value) -> TraceOptions {
    TraceOptions {
        colours: o["colours"].as_u64().unwrap() as usize,
        edges: if o["edges"] == "smooth" { Edges::Smooth } else { Edges::Hug },
        layering: if o["layering"] == "pieces" { Layering::Pieces } else { Layering::Stacked },
        split: if o["split"] == "blob" { Split::Blob } else { Split::Colour },
        smooth: f(&o["smooth"]),
        speck: f(&o["speck"]),
    }
}

/// The same pictures the TypeScript made (a seeded random there, so the golden carries the colours it separated into, and the shapes; the
/// pictures come back from the shapes' own record: see `grids`).
#[test]
fn colour_separation_and_tracing_are_todays() {
    let g = golden();
    assert!(g["traces"].as_array().unwrap().len() > 100);
    let grids = &g["grids"];
    let px_of = |name: &str| -> (usize, usize, Vec<u8>) {
        let gr = grids.as_array().unwrap().iter().find(|x| x["name"] == name).unwrap();
        (gr["w"].as_u64().unwrap() as usize, gr["h"].as_u64().unwrap() as usize, b64(gr["px"].as_str().unwrap()))
    };
    let option_sets = &g["optionSets"];
    for sep in g["seps"].as_array().unwrap() {
        let (w, h, px) = px_of(sep["grid"].as_str().unwrap());
        let r = separate_colours(&px, w, h, sep["max"].as_u64().unwrap() as usize, None);
        let got = json!({"colours": r.colours, "index": r.index, "counts": r.counts, "exact": r.exact, "distinct": r.distinct, "solid": r.solid});
        check(&got, &sep["out"], &format!("separate {}", sep["grid"]));
    }
    for t in g["traces"].as_array().unwrap() {
        let (w, h, px) = px_of(t["grid"].as_str().unwrap());
        let opts = trace_opts(&option_sets[t["opts"].as_u64().unwrap() as usize]);
        let mask: Vec<u8> = (0..w * h).map(|i| u8::from(((i % w) as f64) < w as f64 * 0.6)).collect();
        let mut n = 0;
        let mut ids = || {
            n += 1;
            format!("s{n}")
        };
        let r = pixels_to_shapes(&px, w, h, f(&t["scale"]), &opts, &mut ids, t["masked"].as_bool().unwrap().then_some(mask.as_slice()), None);
        let got = json!({"shapes": r.shapes, "colours": r.colours, "distinct": r.distinct, "exact": r.exact, "points": r.points, "solid": r.solid});
        check(&got, &t["out"], &format!("trace {} opts {} scale {} masked {}", t["grid"], t["opts"], t["scale"], t["masked"]));
    }
    for c in g["suggests"].as_array().unwrap() {
        let r = suggest_trace(f(&c["pixelSize"]), f(&c["width"]), f(&c["height"]), c["distinct"].as_u64().unwrap() as usize, c["pref"].as_str().unwrap());
        let got = json!({"colours": r.colours, "edges": if r.edges == Edges::Hug { "hug" } else { "smooth" }, "speck": r.speck, "photo": r.photo, "smooth": r.smooth});
        check(&got, &c["out"], &format!("suggest {c}"));
    }
    for c in g["advice"].as_array().unwrap() {
        let r = trace_advice(c["distinct"].as_u64().unwrap() as usize, c["exact"].as_bool().unwrap(), c["points"].as_u64().unwrap() as usize, c["shapes"].as_u64().unwrap() as usize);
        let got = r.map_or(Value::Null, |(level, words)| json!({"level": level, "words": words}));
        check(&got, &c["out"], &format!("advice {c}"));
    }
}

#[test]
fn the_pixel_steps_are_todays() {
    let g = golden();
    for c in g["hard"].as_array().unwrap() {
        let mut px = vec![10, 20, 30, f(&c["a"]) as u8, 1, 2, 3, f(&c["a"]) as u8];
        harden_edges(&mut px, 128);
        check(&json!(px), &c["out"], "harden");
    }
    for c in g["modes"].as_array().unwrap() {
        let (sw, sh, sub) = (f(&c["sw"]) as usize, f(&c["sh"]) as usize, f(&c["sub"]) as usize);
        let out = mode_pixels(&b64(c["px"].as_str().unwrap()), sw, sh, sub);
        assert_eq!(out, b64(c["out"].as_str().unwrap()), "mode {sub}");
    }
}

fn pic_of(v: &Value) -> Pic {
    Pic { x: f(&v["x"]), y: f(&v["y"]), width: f(&v["width"]), height: f(&v["height"]), pixels: v["pixels"].clone() }
}

#[test]
fn turning_shapes_into_pixels_changes_the_document_as_todays_does() {
    let g = golden();
    assert!(g["toPixels"].as_array().unwrap().len() >= 20);
    for c in g["toPixels"].as_array().unwrap() {
        let mut doc = g["doc"].clone();
        let layer = doc["layers"].as_array().unwrap().iter().find(|l| l["id"] == "v1").unwrap().clone();
        let bakes = bakes_for(&layer, FramesWhere::of(c["frames"].as_str().unwrap()), 1.0, None);
        let pictures: HashMap<String, Pic> = c["pictures"].as_array().unwrap().iter().map(|p| (p["key"].as_str().unwrap().to_string(), pic_of(p))).collect();
        let ids: Vec<String> = c["ids"].as_array().unwrap().iter().map(|i| i.as_str().unwrap().to_string()).collect();
        counter();
        let o = ToPixels { layer_id: "v1", bakes: &bakes, where_: Lands::of(c["where"].as_str().unwrap()), pixel_size: 2.0, pictures: &pictures, shape_ids: &ids, whole: c["whole"].as_bool() };
        let applied = apply_to_pixels(&mut doc, &o);
        fl_doc::doc::set_uid_source(None);
        let want = &c["applied"];
        assert_eq!(applied.is_some(), !want.is_null());
        if let Some(a) = &applied {
            assert_eq!(a.layer_id, want["layerId"].as_str().unwrap());
            assert_eq!(a.original.id(), want["original"].as_str().unwrap());
            assert_eq!(a.drawings as f64, f(&want["drawings"]));
            assert_eq!(done_words(Way::Pixels, a), c["words"].as_str().unwrap());
        }
        check(&doc, &c["doc"], &format!("to pixels {} {} {} {}", c["where"], c["frames"], c["ids"], c["whole"]));
    }
}

#[test]
fn turning_pixels_into_shapes_changes_the_document_as_todays_does() {
    let g = golden();
    assert!(g["toShapes"].as_array().unwrap().len() >= 12);
    let empty = Pic { x: 0.0, y: 0.0, width: 0.0, height: 0.0, pixels: json!("") };
    for c in g["toShapes"].as_array().unwrap() {
        let mut doc = g["doc"].clone();
        let layer = doc["layers"].as_array().unwrap().iter().find(|l| l["id"] == "p1").unwrap().clone();
        let bakes = bakes_for(&layer, FramesWhere::of(c["frames"].as_str().unwrap()), 1.0, None);
        let traced: HashMap<String, Vec<Value>> = c["traced"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_array().unwrap().clone())).collect();
        // What each original drawing is with the marked pixels cleared out of it: the app reads the bytes to make these, here they are today's.
        let cleared: HashMap<String, Pic> = c["cleared"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), pic_of(v))).collect();
        counter();
        let masked = c["masked"].as_bool().unwrap();
        let o = ToShapes { layer_id: "p1", bakes: &bakes, where_: Lands::of(c["where"].as_str().unwrap()), traced: &traced, cleared: &cleared, masked, empty: &empty, whole: c["whole"].as_bool() };
        let applied = apply_to_shapes(&mut doc, &o);
        fl_doc::doc::set_uid_source(None);
        let want = &c["applied"];
        assert_eq!(applied.is_some(), !want.is_null());
        if let Some(a) = &applied {
            assert_eq!(a.layer_id, want["layerId"].as_str().unwrap());
            assert_eq!(a.original.id(), want["original"].as_str().unwrap());
            assert_eq!(a.shape_ids, want["shapeIds"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect::<Vec<_>>());
            assert_eq!(done_words(Way::Shapes, a), c["words"].as_str().unwrap());
        }
        check(&doc, &c["doc"], &format!("to shapes {} {} {} {}", c["where"], c["frames"], c["masked"], c["whole"]));
    }
}
