//! The slice model held to today's TypeScript (`test/native/pixelrest2.gen.test.ts` writes `native/goldens/pixelrest2/slices.json.gz`).

use fl_doc::pixel_slices::*;
use serde_json::{json, Value};
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest2/slices.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn sl(v: &Value) -> Slice {
    Slice::from_value(v)
}

/// Equal as documents, with numbers compared as numbers (1 and 1.0 are the same pixel).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn check(got: &Value, want: &Value, what: &str) {
    assert!(same(got, want), "{what}:\n got {got}\nwant {want}");
}

fn grab_of(w: &str) -> Grab {
    [Grab::Body, Grab::N, Grab::S, Grab::E, Grab::W, Grab::Ne, Grab::Nw, Grab::Se, Grab::Sw, Grab::Pivot, Grab::Cl, Grab::Cr, Grab::Ct, Grab::Cb].into_iter().find(|g| g.word() == w).unwrap()
}

fn geom_of(v: &Value) -> Geometry {
    Slice::from_value(v).g
}

#[test]
fn slices_are_tidied_and_named_the_way_todays_are() {
    let g = golden();
    for (m, t) in g["messy"].as_array().unwrap().iter().zip(g["tidied"].as_array().unwrap()) {
        let mut s = sl(m);
        s.tidy();
        check(&s.to_value(), t, "tidy");
    }
    for n in g["names"].as_array().unwrap() {
        let name = n["name"].as_str().unwrap();
        assert_eq!(slice_color(name, None), n["colour"].as_str().unwrap(), "colour of {name}");
        let existing = [Slice::made("1".into(), "Slice 1".into(), Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }), Slice::made("2".into(), "slice 3".into(), Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })];
        assert_eq!(fresh_slice_name(&existing, "Slice"), n["fresh"].as_str().unwrap());
    }
    for c in g["colours"].as_array().unwrap() {
        assert_eq!(slice_color("Hero", c["colour"].as_str()), c["out"].as_str().unwrap(), "{c}");
    }
    for r in g["rects"].as_array().unwrap() {
        let (a, b) = (r["a"].as_array().unwrap(), r["b"].as_array().unwrap());
        let got = rect_between((a[0].as_f64().unwrap(), a[1].as_f64().unwrap()), (b[0].as_f64().unwrap(), b[1].as_f64().unwrap()));
        let want = &r["r"];
        assert_eq!((got.x, got.y, got.w, got.h), (want["x"].as_f64().unwrap(), want["y"].as_f64().unwrap(), want["w"].as_f64().unwrap(), want["h"].as_f64().unwrap()), "{r}");
    }
}

#[test]
fn keys_between_frames_do_what_todays_do() {
    let g = golden();
    for run in g["runs"].as_array().unwrap() {
        let mut s = sl(&run["base"]);
        for step in run["steps"].as_array().unwrap() {
            let what = step["what"].as_str().unwrap();
            let arg = step["arg"].as_f64().unwrap();
            match what {
                "addKeyAt" | "addKeyAt twice" => {
                    add_key_at(&mut s, if what == "addKeyAt" { arg } else { 2.0 });
                    if what == "addKeyAt twice" {
                        add_key_at(&mut s, 5.0);
                    }
                }
                "writeSliceAt" if arg == 4.0 => write_slice_at(&mut s, 4.0, &geom_of(&json!({"x": 7, "y": 6, "w": 8, "h": 9, "pivot": {"x": 8, "y": 14}}))),
                "writeSliceAt" | "writeSliceAt same" => write_slice_at(&mut s, 10.0, &geom_of(&json!({"x": 20, "y": 6, "w": 8, "h": 9}))),
                "removeKeyAt" | "removeKeyAt nothing" => remove_key_at(&mut s, arg),
                "stopMoving" => stop_moving(&mut s, arg),
                other => panic!("{other}"),
            }
            check(&s.to_value(), &step["slice"], what);
            for (i, f) in [0.0, 3.0, 6.0, 9.0].iter().enumerate() {
                check(&slice_at(&s, *f).to_value(), &step["at"][i], &format!("{what}: slice at {f}"));
                let key = key_at(&s, *f).map(|k| {
                    let mut m = Slice::made("k".into(), "k".into(), k.g.r);
                    m.g = k.g;
                    let mut v = m.to_value();
                    let o = v.as_object_mut().unwrap();
                    o.remove("id");
                    o.remove("name");
                    o.insert("frame".into(), json!(k.frame));
                    Value::Object(o.clone())
                });
                check(&key.unwrap_or(Value::Null), &step["key"][i], &format!("{what}: key at {f}"));
            }
        }
    }
}

#[test]
fn nine_patch_borders_move_and_drags_are_todays() {
    let g = golden();
    for n in g["nine"].as_array().unwrap() {
        let (w, h) = (n["w"].as_f64().unwrap(), n["h"].as_f64().unwrap());
        let mut s = Slice::made("n".into(), "Nine".into(), Rect { x: 3.0, y: 4.0, w, h });
        let d = default_borders(w, h);
        assert_eq!([d.left, d.top, d.right, d.bottom], [n["defaults"]["left"].as_f64().unwrap(), n["defaults"]["top"].as_f64().unwrap(), n["defaults"]["right"].as_f64().unwrap(), n["defaults"]["bottom"].as_f64().unwrap()]);
        set_borders(&mut s.g, d);
        let mut got = s.to_value();
        got["id"] = json!("n");
        check(&got, &n["slice"], "set borders");
        let b = borders(&s.g).unwrap();
        assert_eq!(b.left, n["got"]["left"].as_f64().unwrap());
        let mut wild = s.clone();
        set_borders(&mut wild.g, Borders { left: -4.0, top: 99.0, right: 3.5, bottom: 2.5 });
        check(&wild.to_value(), &n["wild"], "wild borders");
    }
    let mut moved = sl(&g["tidied"][3]);
    move_geometry(&mut moved.g, 5.0, -3.0);
    check(&moved.to_value(), &g["moved"], "moved");
    let list: Vec<Slice> = g["list"].as_array().unwrap().iter().map(sl).collect();
    let mut count = 0;
    for d in g["drags"].as_array().unwrap() {
        let out = drag_slice(&sl(&d["start"]), grab_of(d["grab"].as_str().unwrap()), d["dx"].as_f64().unwrap(), d["dy"].as_f64().unwrap());
        check(&out.to_value(), &d["out"], &format!("drag {} {} {}", d["start"]["name"], d["grab"], d["dx"]));
        count += 1;
    }
    assert!(count > 100);
    for h in g["hits"].as_array().unwrap() {
        let got = hit_slice(&list, h["x"].as_f64().unwrap(), h["y"].as_f64().unwrap(), h["reach"].as_f64().unwrap());
        match (&h["hit"], got) {
            (Value::Null, None) => {}
            (w, Some((i, grab))) => assert!(w["i"].as_u64().unwrap() as usize == i && w["grab"].as_str().unwrap() == grab.word(), "hit at {h}: got {i} {}", grab.word()),
            (w, None) => panic!("hit at {h}: wanted {w}, got none"),
        }
    }
}
