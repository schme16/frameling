//! The dab engine held to what today's TypeScript does (`test/native/dab.gen.test.ts` writes `native/goldens/dab/`).
//!
//! Dab lists are compared to 1e-9 (V8's `hypot` and libm's can differ in the last digit, and a dab's place is what the rest builds on).
//! Pixels are compared channel by channel: every case's worst channel difference and how many pixels differ must be within
//! `tolerance(case)`, which is the agreed limit; most cases are exact.

use fl_dab::blend::{BRUSH_BLENDS, blend_paint};
use fl_dab::colour::{hsl_to_rgb, mix_rgb, pick_up, rgb_to_hsl, shift_colour};
use fl_dab::curve::{Curve, curve_at};
use fl_dab::dynamics::{Inputs, clean_routes, effects_of};
use fl_dab::paper::{PaperKind, paper_tile};
use fl_dab::path::{DabPath, Pt};
use fl_dab::rng::Rng;
use fl_dab::sense::SpeedMeter;
use fl_dab::soft::{EdgeMode, Mirror};
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke, MirrorLines};
use fl_dab::texture::{TexturePicture, clean_dual, clean_grain, dual_tile, grain_tile, grain_tile_from_picture, scale_tile};
use fl_dab::dynamics::Sense;
use serde_json::Value;
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/dab").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    a == b || (a - b).abs() <= tol * 1f64.max(a.abs()).max(b.abs())
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn opt(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn fnv(a: &[u8]) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for b in a {
        h = (h ^ *b as u32).wrapping_mul(0x01000193);
    }
    h
}

fn b64(s: &str) -> Vec<u8> {
    fl_dab::packed::atob(s).unwrap()
}

#[test]
fn the_curve_lookup() {
    let g = golden("units");
    let ts: Vec<f64> = g["curveTs"].as_array().unwrap().iter().map(f).collect();
    for c in g["curve"].as_array().unwrap() {
        let pts: Vec<[f64; 2]> = c["points"].as_array().unwrap().iter().map(|p| [f(&p[0]), f(&p[1])]).collect();
        let curve = Curve::new(pts.clone());
        for (i, t) in ts.iter().enumerate() {
            assert!(close(curve_at(&pts, *t), f(&c["at"][i]), 1e-12), "curve_at {pts:?} {t}");
            // The lookup table is a float32 one, as the TypeScript's is, so the two agree to the same bits.
            assert!(close(curve.shape(*t), f(&c["shape"][i]), 1e-12), "shape {pts:?} {t}: {} vs {}", curve.shape(*t), c["shape"][i]);
        }
    }
}

#[test]
fn routes_and_effects() {
    let g = golden("units");
    for q in g["routes"].as_array().unwrap() {
        let got = clean_routes(Some(&q["in"]));
        let want = q["out"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{}", q["in"]);
        for (a, b) in got.iter().zip(want) {
            assert_eq!(a.from.name(), b["from"].as_str().unwrap());
            assert_eq!(a.to.name(), b["to"].as_str().unwrap());
            assert!(close(a.amount, f(&b["amount"]), 1e-12));
            assert_eq!(a.invert, b["invert"].as_bool().unwrap());
            match (&a.curve, b["curve"].as_array()) {
                (None, None) => {}
                (Some(c), Some(p)) => {
                    assert_eq!(c.points.len(), p.len());
                    for (x, y) in c.points.iter().zip(p) {
                        assert!(close(x[0], f(&y[0]), 1e-12) && close(x[1], f(&y[1]), 1e-12));
                    }
                }
                other => panic!("curve differs: {other:?}"),
            }
        }
    }
    let e = &g["effects"];
    let routes = clean_routes(Some(&serde_json::to_value(e["routes"].clone()).unwrap().as_array().map(|a| Value::Array(a.clone())).unwrap()));
    assert_eq!(routes.len(), 9);
    let mut rg = Rng::new(123.0);
    for (inp, want) in e["inputs"].as_array().unwrap().iter().zip(e["out"].as_array().unwrap()) {
        let i = Inputs { pressure: opt(&inp["pressure"]), tilt: opt(&inp["tilt"]), twist: opt(&inp["twist"]), speed: opt(&inp["speed"]), heading: opt(&inp["heading"]), travelled: opt(&inp["travelled"]) };
        let got = effects_of(&routes, &i, 150.0, &mut rg);
        for (name, v) in [("size", got.size), ("flow", got.flow), ("opacity", got.opacity), ("angle", got.angle), ("scatter", got.scatter), ("mix", got.mix), ("hue", got.hue), ("sat", got.sat), ("light", got.light)] {
            assert!(close(v, f(&want[name]), 1e-12), "{name}: {v} vs {}", want[name]);
        }
    }
}

#[test]
fn papers_dots_and_tiles() {
    let g = golden("units");
    for p in g["papers"].as_array().unwrap() {
        let kind = PaperKind::parse(Some(&p["paper"])).unwrap();
        let t = paper_tile(kind);
        assert_eq!(fnv(&t) as f64, f(&p["hash"]), "paper {}", p["paper"]);
        for (i, want) in [0usize, 1, 255, 256, 257, 4095, 30000, 65535].iter().zip(p["sample"].as_array().unwrap()) {
            assert_eq!(t[*i] as f64, f(want));
        }
    }
    for d in g["dual"].as_array().unwrap() {
        let dual = clean_dual(Some(&d["dual"])).unwrap();
        assert_eq!(fnv(&dual_tile(&dual)) as f64, f(&d["hash"]), "dual {}", d["dual"]);
    }
    let threads = TexturePicture { side: f(&g["pictures"]["threads"]["side"]) as usize, data: g["pictures"]["threads"]["data"].as_str().unwrap().to_string() };
    let want = |name: &str| f(g["tiles"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["hash"].clone().as_f64().map(Value::from).as_ref().unwrap());
    assert_eq!(fnv(&grain_tile_from_picture(&threads, false, false)) as f64, want("picture grain"));
    assert_eq!(fnv(&grain_tile_from_picture(&threads, true, true)) as f64, want("picture grain inverted as is"));
    let grain = |j: &str| clean_grain(Some(&serde_json::from_str::<Value>(j).unwrap())).unwrap();
    assert_eq!(fnv(&grain_tile(&grain(r#"{"paper":"medium","depth":1,"scale":2.5,"moving":false,"smooth":true}"#), None, false)) as f64, want("smooth paper x2.5"));
    assert_eq!(fnv(&grain_tile(&grain(r#"{"paper":"fine","depth":1,"scale":0.5,"moving":false,"smooth":true}"#), None, false)) as f64, want("smooth paper x0.5"));
    assert_eq!(fnv(&grain_tile(&grain(r#"{"depth":1,"scale":1.3,"moving":false,"smooth":true}"#), Some(PaperKind::Rough), false)) as f64, want("smooth paper x1.3 sheet"));
    assert_eq!(fnv(&scale_tile("k", &paper_tile(PaperKind::Laid), 4.0, true)) as f64, want("scaled x4"));
}

#[test]
fn colour_maths() {
    let g = golden("units");
    let c = &g["colour"];
    for q in c["hsl"].as_array().unwrap() {
        let rgb = q["rgb"].as_array().unwrap();
        let (h, s, l) = rgb_to_hsl(f(&rgb[0]), f(&rgb[1]), f(&rgb[2]));
        let w = q["hsl"].as_array().unwrap();
        assert!(close(h, f(&w[0]), 1e-12) && close(s, f(&w[1]), 1e-12) && close(l, f(&w[2]), 1e-12));
    }
    for q in c["back"].as_array().unwrap() {
        let h = q["hsl"].as_array().unwrap();
        let o = hsl_to_rgb(f(&h[0]), f(&h[1]), f(&h[2]));
        let w = q["rgb"].as_array().unwrap();
        assert_eq!([o[0], o[1], o[2]], [f(&w[0]), f(&w[1]), f(&w[2])], "hsl {h:?}");
    }
    for q in c["shift"].as_array().unwrap() {
        let (rgb, by) = (q["rgb"].as_array().unwrap(), q["by"].as_array().unwrap());
        let o = shift_colour(f(&rgb[0]), f(&rgb[1]), f(&rgb[2]), f(&by[0]), f(&by[1]), f(&by[2]));
        let w = q["out"].as_array().unwrap();
        assert_eq!([o[0], o[1], o[2]], [f(&w[0]), f(&w[1]), f(&w[2])], "shift {rgb:?} {by:?}");
    }
    for q in c["mix"].as_array().unwrap() {
        let (a, b) = (q["a"].as_array().unwrap(), q["b"].as_array().unwrap());
        let o = mix_rgb(&[f(&a[0]), f(&a[1]), f(&a[2])], &[f(&b[0]), f(&b[1]), f(&b[2])], f(&q["t"]));
        let w = q["out"].as_array().unwrap();
        assert_eq!([o[0], o[1], o[2]], [f(&w[0]), f(&w[1]), f(&w[2])]);
    }
    for q in c["pick"].as_array().unwrap() {
        let u = q["under"].as_array().unwrap();
        let mut load = [200.0, 30.0, 40.0];
        pick_up(&mut load, &[f(&u[0]) as u8, f(&u[1]) as u8, f(&u[2]) as u8, f(&u[3]) as u8], 0.25);
        let w = q["out"].as_array().unwrap();
        for i in 0..3 {
            assert!(close(load[i], f(&w[i]), 1e-12));
        }
    }
}

#[test]
fn every_blend_mode_matches() {
    let g = golden("units");
    let modes = g["blend"].as_array().unwrap();
    assert_eq!(modes.len(), BRUSH_BLENDS.len());
    for m in modes {
        let (_, mode) = BRUSH_BLENDS.iter().find(|(n, _)| *n == m["mode"].as_str().unwrap()).unwrap();
        for q in m["out"].as_array().unwrap() {
            let arr = |k: &str| -> Vec<f64> { q[k].as_array().unwrap().iter().map(f).collect() };
            let (base, paint) = (arr("base"), arr("paint"));
            let mut out = [0u8; 4];
            blend_paint(*mode, &[base[0] as u8, base[1] as u8, base[2] as u8, base[3] as u8], &[paint[0], paint[1], paint[2], paint[3]], f(&q["cov"]), &mut out);
            let want: Vec<u8> = arr("out").iter().map(|v| *v as u8).collect();
            assert_eq!(out.to_vec(), want, "{} base {base:?} paint {paint:?} cov {}", m["mode"], q["cov"]);
        }
    }
}

#[test]
fn the_speed_meter() {
    let g = golden("units");
    let mut m = SpeedMeter::new();
    for q in g["speeds"].as_array().unwrap() {
        let got = m.push(f(&q["x"]), f(&q["y"]), f(&q["t"]));
        assert!(close(got, f(&q["out"]), 1e-12), "{got} vs {}", q["out"]);
    }
}

// ---------------------------------------------------------------- whole strokes

/// How far a case's pixels may be from today's: the worst channel difference, and how many pixels may differ at all.
/// Most are exact. See the comment on each exception.
fn tolerance(id: &str) -> (u8, usize) {
    let _ = id;
    (0, 0)
}

fn sense_of(v: &Value) -> Sense {
    Sense { pressure: opt(&v["pressure"]), tilt: opt(&v["tilt"]), twist: opt(&v["twist"]), speed: opt(&v["speed"]), heading: None, travelled: None }
}

fn colour4(v: &Value) -> [f64; 4] {
    let a = v.as_array().unwrap();
    [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
}

struct Outcome {
    id: String,
    diff_max: u8,
    diff_count: usize,
    dab_worst: f64,
}

fn run_case(c: &Value) -> Outcome {
    let id = c["id"].as_str().unwrap().to_string();
    let brush = DabBrush::clean(&c["brush"]);
    let seed = f(&c["seed"]);
    let (w, h) = (f(&c["w"]) as usize, f(&c["h"]) as usize);
    let pts: Vec<(Pt, f64, f64, Sense)> = c["points"].as_array().unwrap().iter().map(|p| (Pt { x: f(&p["x"]), y: f(&p["y"]) }, f(&p["size"]), f(&p["flow"]), sense_of(&p["sense"]))).collect();
    // The dabs.
    let mut path = DabPath::new(brush.clone(), Rng::new(seed));
    let mut dabs = Vec::new();
    for (p, size, flow, sense) in &pts {
        dabs.extend(path.to(*p, *size, *flow, sense));
    }
    dabs.extend(path.end());
    let want = c["dabs"].as_array().unwrap();
    assert_eq!(dabs.len(), want.len(), "{id}: how many dabs");
    let mut dab_worst = 0f64;
    for (i, (d, wnt)) in dabs.iter().zip(want).enumerate() {
        let got = [("x", d.x), ("y", d.y), ("size", d.size), ("angle", d.angle), ("flow", d.flow), ("at", d.at), ("mix", d.mix), ("hue", d.hue), ("sat", d.sat), ("light", d.light)];
        for (k, v) in got {
            let wv = opt(&wnt[k]).unwrap_or(0.0);
            let err = (v - wv).abs() / 1f64.max(v.abs()).max(wv.abs());
            dab_worst = dab_worst.max(err);
            assert!(err <= 1e-9, "{id}: dab {i} {k}: {v} vs {wv}");
        }
        assert_eq!(d.cap.is_some(), !wnt["cap"].is_null(), "{id}: dab {i} cap presence");
        if let Some(cap) = d.cap {
            assert!(close(cap, f(&wnt["cap"]), 1e-9), "{id}: dab {i} cap");
        }
    }
    // The pixels.
    let base = c["base"].as_str().map(b64);
    let pixels = base.clone().unwrap_or_else(|| vec![0; w * h * 4]);
    let edge = if c["edge"] == "crisp" { EdgeMode::Crisp } else { EdgeMode::Smooth };
    let colour = colour4(&c["colour"]);
    let mut p = DabParams::new(brush, [colour[0] as u8, colour[1] as u8, colour[2] as u8, colour[3] as u8], edge);
    // The TypeScript hands the back colour in unrounded (a share of the way to white), so that is how it goes in.
    p.back = c["back"].as_array().map(|_| colour4(&c["back"]));
    p.sheet = c["sheet"].as_str().and_then(|s| PaperKind::parse(Some(&Value::from(s))));
    p.seed = Some(seed);
    p.wrap = c["wrap"].as_bool().unwrap_or(false);
    if let Some(m) = c["mirror"].as_object() {
        let mode = match m["mode"].as_str().unwrap() {
            "h" => Mirror::H,
            "v" => Mirror::V,
            _ => Mirror::Both,
        };
        p.mirror = Some(MirrorLines { mode, ax2: f(&m["ax2"]), ay2: f(&m["ay2"]) });
    }
    let mut stroke = DabStroke::new(BufferSurface::new(pixels, w, h), p);
    for (pt, size, flow, sense) in &pts {
        stroke.move_to(*pt, *size, *flow, sense);
    }
    stroke.finish();
    let got = stroke.into_surface().pixels;
    let want = b64(c["pixels"].as_str().unwrap());
    assert_eq!(got.len(), want.len());
    let (mut diff_max, mut diff_count) = (0u8, 0usize);
    for (a, b) in got.chunks(4).zip(want.chunks(4)) {
        let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
        if d > 0 {
            diff_count += 1;
            diff_max = diff_max.max(d);
        }
    }
    Outcome { id, diff_max, diff_count, dab_worst }
}

#[test]
fn every_stroke_lays_the_same_dabs_and_pixels() {
    let g = golden("cases");
    let cases = g["cases"].as_array().unwrap();
    let mut bad = Vec::new();
    let (mut exact, mut worst_dab) = (0, 0f64);
    let mut report = Vec::new();
    for c in cases {
        let o = run_case(c);
        let (max, count) = tolerance(&o.id);
        worst_dab = worst_dab.max(o.dab_worst);
        if o.diff_count == 0 {
            exact += 1;
        } else {
            report.push(format!("{}: {} pixels differ, worst channel {}", o.id, o.diff_count, o.diff_max));
        }
        if o.diff_max > max || o.diff_count > count {
            bad.push(format!("{}: {} pixels differ (allowed {count}), worst channel {} (allowed {max})", o.id, o.diff_count, o.diff_max));
        }
    }
    eprintln!("{} cases, {exact} exact, worst dab error {worst_dab:e}", cases.len());
    for r in &report {
        eprintln!("  {r}");
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
