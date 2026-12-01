//! The clone stamp held to what today's TypeScript does (`test/native/pixelrest2.gen.test.ts` writes `native/goldens/pixelrest2/clone.json.gz`):
//! the places it copies from, and whole strokes through the dab engine with the clone pick.

use fl_dab::path::Pt as DabPt;
use fl_dab::retouch::{choose_source, clone_pick, copied_from, preview_spot, stroke_offset, CloneAim, Pt};
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use serde_json::Value;
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest2").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn pt(v: &Value) -> Option<Pt> {
    (!v.is_null()).then(|| Pt { x: v["x"].as_f64().unwrap(), y: v["y"].as_f64().unwrap() })
}

fn unb64(s: &str) -> Vec<u8> {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for c in s.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | A.iter().position(|a| *a == c).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

#[test]
fn the_places_it_copies_from_are_todays() {
    let g = golden("clone");
    let aims = g["aims"].as_array().unwrap();
    assert!(aims.len() > 60);
    for a in aims {
        let aim = CloneAim { source: pt(&a["aim"]["source"]), offset: pt(&a["aim"]["offset"]) };
        let (hover, aligned) = (pt(&a["hover"]).unwrap(), a["aligned"].as_bool().unwrap());
        assert_eq!(stroke_offset(&aim, hover, aligned), pt(&a["offset"]), "offset {a}");
        assert_eq!(preview_spot(&aim, hover, aligned), pt(&a["preview"]), "preview {a}");
        if !a["copied"].is_null() {
            assert_eq!(copied_from(hover, Pt { x: 3.0, y: -2.0 }), pt(&a["copied"]).unwrap());
        }
        if let (Some(s), true) = (aim.source, aim.offset.is_none()) {
            assert_eq!(choose_source(Pt { x: s.x + 0.4, y: s.y + 0.9 }).source, Some(s));
        }
    }
}

#[test]
fn every_clone_stroke_leaves_the_pictures_it_left() {
    let g = golden("clone");
    for c in g["cases"].as_array().unwrap() {
        let id = c["id"].as_str().unwrap();
        let (w, h) = (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize);
        let brush = DabBrush::clean(&c["brush"]);
        let base = unb64(c["base"].as_str().unwrap());
        let seen = c["seen"].as_str().map(unb64);
        let src = seen.unwrap_or_else(|| base.clone());
        let read: Box<dyn Fn(i64, i64) -> [u8; 4]> = Box::new(move |x, y| {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                return [0; 4];
            }
            let i = (y as usize * w + x as usize) * 4;
            [src[i], src[i + 1], src[i + 2], src[i + 3]]
        });
        let mut p = DabParams::new(brush.clone(), [0, 0, 0, 255], EdgeMode::Smooth);
        p.seed = Some(7.0);
        p.pick = Some(clone_pick(read, pt(&c["offset"]).unwrap()));
        let mut stroke = DabStroke::new(BufferSurface::new(base, w, h), p);
        for q in c["points"].as_array().unwrap() {
            stroke.move_to(DabPt { x: q["x"].as_f64().unwrap(), y: q["y"].as_f64().unwrap() }, brush.size, brush.flow, &Default::default());
        }
        stroke.finish();
        let got = stroke.into_surface().pixels;
        let want = unb64(c["pixels"].as_str().unwrap());
        let worst = got.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        let differ = got.chunks(4).zip(want.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(worst <= 1 && differ == 0, "{id}: {differ} pixels differ, worst {worst}");
    }
}

fn bytes4(v: &Value) -> [u8; 4] {
    let a = v.as_array().unwrap();
    [a[0].as_u64().unwrap() as u8, a[1].as_u64().unwrap() as u8, a[2].as_u64().unwrap() as u8, a[3].as_u64().unwrap() as u8]
}

fn reader(px: Vec<u8>, w: usize, h: usize) -> Box<dyn Fn(i64, i64) -> [u8; 4]> {
    Box::new(move |x, y| {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0; 4];
        }
        let i = (y as usize * w + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    })
}

#[test]
fn the_blur_and_sharpen_maths_are_todays() {
    use fl_dab::retouch::{blur_at, blur_radius, sharpen_gain, sharpen_of, sharpen_radius};
    let g = golden("blur");
    for m in g["maths"].as_array().unwrap() {
        let a = m["amount"].as_f64().unwrap();
        assert_eq!(blur_radius(a) as f64, m["radius"].as_f64().unwrap(), "radius {a}");
        assert!((sharpen_gain(a) - m["gain"].as_f64().unwrap()).abs() < 1e-12, "gain {a}");
        assert_eq!(sharpen_radius(a) as f64, m["reach"].as_f64().unwrap(), "reach {a}");
    }
    // The patch the blurs read from is the first case's own base.
    let first = &g["cases"][0];
    let (w, h) = (first["w"].as_u64().unwrap() as usize, first["h"].as_u64().unwrap() as usize);
    let read = reader(unb64(first["base"].as_str().unwrap()), w, h);
    for b in g["blurs"].as_array().unwrap() {
        let got = blur_at(&*read, w as i64, h as i64, b["x"].as_i64().unwrap(), b["y"].as_i64().unwrap(), b["r"].as_i64().unwrap());
        assert_eq!(got, bytes4(&b["out"]), "blur {b}");
    }
    for s in g["sharpens"].as_array().unwrap() {
        assert_eq!(sharpen_of(&bytes4(&s["was"]), &bytes4(&s["mean"]), s["gain"].as_f64().unwrap()), bytes4(&s["out"]), "sharpen {s}");
    }
}

#[test]
fn every_blur_and_sharpen_stroke_leaves_the_pictures_it_left() {
    use fl_dab::retouch::{blur_pick, sharpen_pick};
    let g = golden("blur");
    for c in g["cases"].as_array().unwrap() {
        let id = c["id"].as_str().unwrap();
        let (w, h) = (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize);
        let brush = DabBrush::clean(&c["brush"]);
        let base = unb64(c["base"].as_str().unwrap());
        let amount = c["amount"].as_f64().unwrap();
        let read = reader(base.clone(), w, h);
        let mut p = DabParams::new(brush.clone(), [0, 0, 0, 255], EdgeMode::Smooth);
        p.seed = Some(7.0);
        p.pick = Some(if c["kind"] == "blur" { blur_pick(read, w as i64, h as i64, amount) } else { sharpen_pick(read, w as i64, h as i64, amount) });
        let mut stroke = DabStroke::new(BufferSurface::new(base, w, h), p);
        for q in c["points"].as_array().unwrap() {
            stroke.move_to(DabPt { x: q["x"].as_f64().unwrap(), y: q["y"].as_f64().unwrap() }, brush.size, brush.flow, &Default::default());
        }
        stroke.finish();
        let got = stroke.into_surface().pixels;
        let want = unb64(c["pixels"].as_str().unwrap());
        let worst = got.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        let differ = got.chunks(4).zip(want.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(worst <= 1 && differ == 0, "{id}: {differ} pixels differ, worst {worst}");
    }
}
