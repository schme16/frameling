//! The per-pixel media held to what today's TypeScript does (`test/native/media.gen.test.ts` writes `native/goldens/media/`).
//!
//! Numbers are compared to 1e-12 (relative), pixels byte by byte: every case must come out exact.

use fl_dab::paper::PaperKind;
use fl_dab::soft::{EdgeMode, Mirror};
use fl_dab::stroke::{BufferSurface, MirrorLines};
use fl_format::types::StrokePoint;
use fl_media::dry::{self, deposit, medium_info, medium_of, pigment_at, pit_depth, streak_at, DryParams, DryStroke, MEDIA, PAPERS};
use fl_media::settings::{clean_dry, clean_soft};
use fl_media::sheet::{self, PaperFacts, PaperGroupMode, PaperState, SavedAnswer, Where};
use fl_media::soft::{self, palette_picker, Pt, Setup, SmudgeStroke, SoftKind, SoftParams, SoftStroke};
use fl_media::tooth::{self, ToothParams, View, WidthLaw};
use serde_json::Value;
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/media").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-12 * 1f64.max(a.abs()).max(b.abs())
}

/// Two JSON values are the same when every number is (28 and 28.0 are).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn arr<'a>(v: &'a Value) -> &'a Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}

fn px4(v: &Value) -> [u8; 4] {
    let a = arr(v);
    [f(&a[0]) as u8, f(&a[1]) as u8, f(&a[2]) as u8, f(&a[3]) as u8]
}

fn b64(s: &str) -> Vec<u8> {
    fl_dab::packed::atob(s).unwrap()
}

fn paper(v: &Value) -> PaperKind {
    PaperKind::parse(Some(v)).unwrap_or_else(|| panic!("paper {v}"))
}

fn kind(v: &Value) -> SoftKind {
    SoftKind::of(v.as_str().unwrap()).unwrap()
}

// ---------------------------------------------------------------- the soft maths

#[test]
fn the_soft_maths() {
    let g = golden("units");
    let s = &g["soft"];
    for r in arr(&s["falls"]) {
        let r: Vec<f64> = arr(r).iter().map(f).collect();
        assert!(close(soft::falloff(r[0], r[1], r[2], r[3]), r[4]), "falloff {r:?}");
    }
    for r in arr(&s["steps"]) {
        assert!(close(soft::dab_step(f(&r[0])), f(&r[1])), "dab step {r}");
    }
    for r in arr(&s["builds"]) {
        let r: Vec<f64> = arr(r).iter().map(f).collect();
        assert!(close(soft::build_up(r[0], r[1]), r[2]) && close(soft::hold_at(r[0], r[1]), r[3]), "build {r:?}");
    }
    for r in arr(&s["thresholds"]) {
        let r: Vec<f64> = arr(r).iter().map(f).collect();
        let (x, y) = (r[0] as i64, r[1] as i64);
        assert!(close(fl_dab::soft::threshold(x, y), r[2]));
        assert_eq!([soft::crispen(0.5, x, y), soft::crispen(0.03, x, y), soft::crispen(0.97, x, y)], [r[3], r[4], r[5]], "crispen {r:?}");
    }
    for c in arr(&s["colour"]) {
        let (base, col) = (px4(&c["base"]), px4(&c["colour"]));
        let mut out = [9u8; 4];
        let changed = soft::soft_color(kind(&c["kind"]), &base, &col, f(&c["cov"]), &mut out);
        assert_eq!(changed, c["changed"].as_bool().unwrap(), "{c}");
        if changed {
            assert_eq!(out, px4(&c["out"]), "{c}");
        }
    }
    for c in arr(&s["mixes"]) {
        let (a, b, t) = (px4(&c["a"]), px4(&c["b"]), f(&c["t"]));
        let mut o = [0u8; 4];
        soft::mix_pixels(&a, &b, t, &mut o);
        assert_eq!(o, px4(&c["mix"]), "mix {c}");
        soft::pick_pixel(&a, &b, t, 3, 5, &mut o);
        assert_eq!(o, px4(&c["pick"]), "pick {c}");
        let bf = [b[0] as f64, b[1] as f64, b[2] as f64, b[3] as f64];
        fl_dab::soft::mix_towards(&a, &bf, t, &mut o);
        assert_eq!(o, px4(&c["towards"]), "towards {c}");
    }
    for c in arr(&s["direct"]) {
        let (b, cov) = (px4(&c["base"]), f(&c["cov"]));
        let mut o = [0u8; 4];
        soft::erase_out(&b, cov, &mut o);
        assert_eq!(o, px4(&c["erase"]));
        soft::multiply_over(&b, &[200, 120, 40, 255], cov, &mut o);
        assert_eq!(o, px4(&c["multiply"]));
        fl_dab::soft::paint_over(&b, &[200.0, 120.0, 40.0, 255.0], cov, &mut o);
        assert_eq!(o, px4(&c["over"]));
    }
    for c in arr(&s["edges"]) {
        let (mode, why) = soft::edge_for(c["locked"].as_bool().unwrap(), c["pixelPerfect"].as_bool().unwrap(), c["crispAnswer"] == "crisp");
        let want = &c["out"];
        assert_eq!(mode == EdgeMode::Crisp, want["mode"] == "crisp", "{c}");
        assert_eq!(why, want["why"].as_str(), "{c}");
    }
    for c in arr(&s["mirrors"]) {
        let mode = match c["mode"].as_str().unwrap() {
            "h" => Mirror::H,
            "v" => Mirror::V,
            "both" => Mirror::Both,
            _ => Mirror::Off,
        };
        let got = fl_dab::soft::mirror_centres(mode, f(&c["ax2"]), f(&c["ay2"]), f(&c["cx"]), f(&c["cy"]));
        let want: Vec<(f64, f64)> = arr(&c["out"]).iter().map(|p| (f(&p["x"]), f(&p["y"]))).collect();
        assert_eq!(got, want);
    }
    for c in arr(&s["dabs"]) {
        let mut got: Vec<(i64, i64, f64)> = Vec::new();
        soft::each_dab_pixel(f(&c["cx"]), f(&c["cy"]), f(&c["d"]), f(&c["h"]), f(&c["e"]), |x, y, v| got.push((x, y, v)));
        let want = arr(&c["emits"]);
        assert_eq!(got.len(), want.len(), "pixels a dab reaches {c}");
        for (g, w) in got.iter().zip(want) {
            assert!(g.0 as f64 == f(&w[0]) && g.1 as f64 == f(&w[1]) && close(g.2, f(&w[2])), "{g:?} {w}");
        }
    }
}

#[test]
fn the_saved_settings_are_cleaned_as_before() {
    let g = golden("units");
    for c in arr(&g["soft"]["settings"]["soft"]) {
        let got = clean_soft(&c["raw"]).to_json();
        assert!(same(&got, &c["out"]), "soft {}: {got}", c["raw"]);
    }
    let d = fl_media::settings::SoftSettings::default().to_json();
    assert!(same(&d["tools"], &g["soft"]["settings"]["defaults"]["tools"]), "{d}");
    for c in arr(&g["soft"]["settings"]["dry"]) {
        let got = clean_dry(&c["raw"]).to_json();
        assert!(same(&got, &c["out"]), "dry {}: {got}", c["raw"]);
    }
}

// ---------------------------------------------------------------- the dry maths

#[test]
fn the_dry_maths() {
    let g = golden("units");
    let d = &g["dry"];
    assert_eq!(arr(&d["media"]).len(), MEDIA.len());
    for (m, w) in MEDIA.iter().zip(arr(&d["media"])) {
        assert_eq!(m.name, w["id"].as_str().unwrap());
        assert_eq!(m.label, w["label"].as_str().unwrap());
        assert_eq!(m.hint, w["hint"].as_str().unwrap());
        for (a, k) in [(m.size, "size"), (m.hardness, "hardness"), (m.press, "press"), (m.tooth, "tooth"), (m.soft, "soft"), (m.ceiling, "ceiling"), (m.lift, "lift"), (m.streak, "streak")] {
            assert_eq!(a, f(&w[k]), "{} {k}", m.name);
        }
    }
    for (p, w) in PAPERS.iter().zip(arr(&d["papers"])) {
        assert_eq!(p.id.name(), w["id"].as_str().unwrap());
        assert_eq!((p.label, p.hint, p.tooth), (w["label"].as_str().unwrap(), w["hint"].as_str().unwrap(), f(&w["tooth"])));
    }
    for r in arr(&d["pits"]) {
        let r: Vec<f64> = arr(r).iter().map(f).collect();
        assert!(close(pit_depth(r[0], r[1], r[2]), r[3]), "{r:?}");
    }
    for r in arr(&d["deposits"]) {
        let m = medium_of(r[0].as_str().unwrap()).unwrap();
        assert!(close(deposit(f(&r[1]), f(&r[2]), f(&r[3]), &dry::Soft::from(&m)), f(&r[4])), "{r}");
    }
    for r in arr(&d["pigments"]) {
        let m = medium_of(r[0].as_str().unwrap()).unwrap();
        assert!(close(pigment_at(&m, paper(&r[1]), f(&r[2]), f(&r[3]), f(&r[4])), f(&r[5])), "{r}");
    }
    for r in arr(&d["streaks"]) {
        assert!(close(streak_at(f(&r[0]), f(&r[1]) as i32), f(&r[2])), "streak {r}");
    }
}

#[test]
fn the_paper_heights() {
    let g = golden("units");
    // The paper under a page point (heights per paper, in the order of the papers).
    let want = arr(&g["dry"]["heights"]);
    let mut i = 0;
    for p in PAPERS.iter() {
        for (x, y) in [(0i64, 0i64), (255, 255), (256, 0), (-1, -1), (-257, 300), (100, 17), (12345, -999)] {
            let w = &want[i];
            assert_eq!((f(&w[0]) as i64, f(&w[1]) as i64), (x, y));
            assert!(close(dry::paper_height(p.id, x, y), f(&w[2])), "{} {x} {y}", p.id.name());
            i += 1;
        }
    }
}

// ---------------------------------------------------------------- paper tooth

fn view(v: &Value) -> View {
    View { a: f(&v["a"]), b: f(&v["b"]), c: f(&v["c"]), d: f(&v["d"]), e: f(&v["e"]), f: f(&v["f"]) }
}

fn points(v: &Value) -> Vec<StrokePoint> {
    arr(v).iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()
}

fn law(v: &Value) -> WidthLaw {
    WidthLaw { size: f(&v["size"]), thinning: f(&v["thinning"]), streamline: f(&v["streamline"]), simulate: v["simulate"].as_bool().unwrap(), taper_start: f(&v["taperStart"]), taper_end: f(&v["taperEnd"]) }
}

fn params_json(p: &ToothParams) -> Vec<f64> {
    vec![p.press, p.hardness, p.tooth, p.soft, p.ceiling, p.streak, PAPERS.iter().position(|x| x.id == p.paper).unwrap() as f64, p.grain, p.seed as f64]
}

#[test]
fn the_paper_tooth_settings() {
    let g = golden("units");
    for c in arr(&g["tooth"]["params"]) {
        let p = tooth::tooth_params(&c["v"]);
        let o = &c["out"];
        let want = vec![f(&o["press"]), f(&o["hardness"]), f(&o["tooth"]), f(&o["soft"]), f(&o["ceiling"]), f(&o["streak"]), PAPERS.iter().position(|x| x.id.name() == o["paper"].as_str().unwrap()).unwrap() as f64, f(&o["grain"]), f(&o["seed"])];
        assert_eq!(params_json(&p), want, "{}", c["v"]);
    }
    for c in arr(&g["tooth"]["values"]) {
        let m = medium_of(c["id"].as_str().unwrap()).unwrap();
        assert!(same(&tooth::tooth_values(&m, 1.0, 0.0, None, PaperKind::Medium), &c["a"]), "{}", m.name);
        assert!(same(&tooth::tooth_values(&m, 2.0, 5.0, Some(0.2), PaperKind::Rough), &c["b"]), "{}", m.name);
        assert!(same(&tooth::tooth_values(&m, 1.0, 0.0, None, PaperKind::Laid), &c["c"]), "{}", m.name);
    }
    for c in arr(&g["tooth"]["inverses"]) {
        let inv = tooth::invert(&view(&c["view"]));
        let w = view(&c["inv"]);
        assert!(close(inv.a, w.a) && close(inv.b, w.b) && close(inv.c, w.c) && close(inv.d, w.d) && close(inv.e, w.e) && close(inv.f, w.f), "{c}");
    }
    let tile = fl_dab::paper::paper_tile(PaperKind::Medium);
    for r in arr(&g["tooth"]["atPoints"]) {
        assert!(close(tooth::paper_at_point(&tile, f(&r[0]), f(&r[1])), f(&r[2])), "{r}");
    }
}

#[test]
fn the_width_law_and_the_dabs_of_a_line() {
    let g = golden("units");
    let t = &g["tooth"];
    for c in arr(&t["radii"]) {
        let pts = points(&c["points"]);
        let l = law(&c["law"]);
        let raw: Vec<[f64; 3]> = pts.iter().map(|p| [p.x, p.y, p.p]).collect();
        let sp = fl_geom::outline::get_stroke_points(&raw, l.streamline, l.size, true);
        let got = tooth::radii_of(&sp, &l);
        let want = arr(&c["radii"]);
        assert_eq!(got.len(), want.len());
        for (a, b) in got.iter().zip(want) {
            assert!(close(*a, f(b)), "radius {} {a} {b}", c["name"]);
        }
    }
    let mut n = 0;
    for c in arr(&t["dabLists"]) {
        let name = c["name"].as_str().unwrap();
        let pts = points(&t["lines"][name]);
        let l = law(&t["laws"][t["lawOf"][name].as_str().unwrap()]);
        let got = tooth::stroke_dabs(&pts, &l, f(&c["press"]), &view(&t["views"][c["view"].as_str().unwrap()]));
        let want = arr(&c["dabs"]);
        assert_eq!(got.len(), want.len(), "dabs of {name} in {}", c["view"]);
        for (a, b) in got.iter().zip(want) {
            // V8's hypot and ours can differ in the last digit, and a dab's place is what the rest builds on.
            for (x, k) in [(a.x, "x"), (a.y, "y"), (a.r, "r"), (a.s, "s"), (a.dx, "dx"), (a.dy, "dy")] {
                assert!((x - f(&b[k])).abs() <= 1e-9 * 1f64.max(x.abs()), "{name} {} {k}: {x} {}", c["view"], b[k]);
            }
        }
        n += 1;
    }
    assert!(n > 20);
}

#[test]
fn pictures_of_a_line_are_the_same_pixels() {
    let g = golden("units");
    let t = &g["tooth"];
    let mut worst = 0u32;
    let mut n = 0;
    for c in arr(&t["pictures"]) {
        let name = c["name"].as_str().unwrap();
        let pts = points(&t["lines"][name]);
        let l = law(&t["laws"][t["lawOf"][name].as_str().unwrap()]);
        let v = view(&t["views"][c["view"].as_str().unwrap()]);
        let p = tooth::tooth_params(&c["v"]);
        let clip = c["clip"].as_object().map(|o| (f(&o["w"]) as u32, f(&o["h"]) as u32));
        let dabs = tooth::stroke_dabs(&pts, &l, p.press, &v);
        let got = tooth::tooth_stroke(&dabs, &p, [180, 40, 90], 0.9, &v, clip);
        match (&got, &c["picture"]) {
            (None, Value::Null) => {}
            (Some(pic), want) if !want.is_null() => {
                assert_eq!((pic.x as f64, pic.y as f64, pic.w as f64, pic.h as f64), (f(&want["x"]), f(&want["y"]), f(&want["w"]), f(&want["h"])), "box of {name} in {} {}", c["view"], c["v"]);
                let bytes = b64(want["data"].as_str().unwrap());
                let diffs = pic.data.iter().zip(&bytes).filter(|(a, b)| a != b).count();
                let max = pic.data.iter().zip(&bytes).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs()).max().unwrap_or(0);
                worst = worst.max(max);
                assert_eq!(diffs, 0, "{diffs} bytes differ (worst {max}) for {name} in {} {} clip {}", c["view"], c["v"], c["clip"]);
            }
            (a, b) => panic!("{name} {}: ours {} theirs {}", c["view"], a.is_some(), !b.is_null()),
        }
        n += 1;
    }
    assert!(n > 30, "{n} pictures");
    assert_eq!(worst, 0);
}

#[test]
fn paper_on_a_picture() {
    let g = golden("units");
    for c in arr(&g["tooth"]["bytesCases"]) {
        let (w, h) = (f(&c["w"]) as usize, f(&c["h"]) as usize);
        let mut bytes = b64(c["src"].as_str().unwrap());
        let p = tooth::tooth_params(&c["v"]);
        tooth::tooth_bytes(&mut bytes, w, h, &p, &view(&g["tooth"]["views"][c["view"].as_str().unwrap()]));
        assert_eq!(bytes, b64(c["out"].as_str().unwrap()), "{} {}", c["view"], c["v"]);
    }
}

// ---------------------------------------------------------------- the sheet's paper

fn state(sheet: &Value, own: &Value) -> PaperState {
    PaperState { sheet: paper(sheet), own: own.as_str().map(|_| paper(own)) }
}

fn state_json(s: &PaperState) -> Value {
    match s.own {
        Some(o) => serde_json::json!({"sheet": s.sheet.name(), "own": o.name()}),
        None => serde_json::json!({"sheet": s.sheet.name()}),
    }
}

#[test]
fn the_paper_group_and_the_papers_in_play() {
    let g = golden("units");
    let s = &g["sheet"];
    for c in arr(&s["group"]) {
        let facts = PaperFacts { tool: c["tool"].as_str().unwrap(), grain_on: c["grainOn"].as_bool().unwrap(), tip_kind: c["tipKind"].as_str(), tip_dry: c["tipDry"].as_bool().unwrap() };
        let want = match c["out"].as_str().unwrap() {
            "on" => PaperGroupMode::On,
            "off" => PaperGroupMode::Off,
            _ => PaperGroupMode::None,
        };
        assert_eq!(sheet::paper_group_mode(&facts), want, "{c}");
    }
    for c in arr(&s["now"]) {
        let (sh, own) = (paper(&c["sheet"]), c["own"].as_str().map(|_| paper(&c["own"])));
        let n = sheet::paper_now(sh, own);
        assert_eq!(n.paper.name(), c["out"]["paper"].as_str().unwrap());
        assert_eq!(n.source == sheet::Source::Brush, c["out"]["source"] == "brush");
        assert_eq!(n.differs, c["out"]["differs"].as_bool().unwrap());
        assert_eq!(sheet::paper_said(&n, sh), c["said"].as_str().unwrap());
        assert_eq!(sheet::effective_paper(sh, own).name(), c["effective"].as_str().unwrap());
        let st = PaperState { sheet: sh, own };
        assert_eq!(state_json(&sheet::pin_brush(st)), c["pin"]);
        assert_eq!(state_json(&sheet::unpin_brush(st)), c["unpin"]);
        assert_eq!(sheet::saved_paper_differs(sh, own), c["saved"][0].as_bool().unwrap());
        assert_eq!(sheet::sheet_after_using(sh, own, SavedAnswer::Sheet).name(), c["saved"][1].as_str().unwrap());
        assert_eq!(sheet::sheet_after_using(sh, own, SavedAnswer::Keep).name(), c["saved"][2].as_str().unwrap());
    }
    for c in arr(&s["picks"]) {
        let st = state(&c["sheet"], &c["own"]);
        let at = if c["where"] == "sheet" { Where::Sheet } else { Where::Brush };
        assert!(same(&state_json(&sheet::pick_paper(st, paper(&c["picked"]), at)), &c["out"]), "{c}");
        assert_eq!(sheet::pick_needs_answer(st, paper(&c["picked"])), c["needs"].as_bool().unwrap());
    }
}

// ---------------------------------------------------------------- whole strokes

fn palette_colours(v: &Value) -> Vec<[u8; 4]> {
    arr(v).iter().map(|h| fl_doc_parse_hex(h.as_str().unwrap())).collect()
}

fn fl_doc_parse_hex(s: &str) -> [u8; 4] {
    let t = s.trim_start_matches('#');
    let n = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap();
    [n(0), n(2), n(4), if t.len() >= 8 { n(6) } else { 255 }]
}

fn base_of(c: &Value) -> Vec<u8> {
    let (w, h) = (f(&c["w"]) as usize, f(&c["h"]) as usize);
    let mut px = vec![0u8; w * h * 4];
    if c["base"].as_bool().unwrap() {
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                if (x as f64) < w as f64 * 0.12 {
                    continue;
                }
                let band = (y / 10) % 3;
                px[i] = if band == 0 { 240 } else if band == 1 { 70 + (x % 60) * 2 } else { 30 } as u8;
                px[i + 1] = if band == 0 { 220 - (y % 30) } else if band == 1 { 160 } else { 90 + ((x + y) % 80) } as u8;
                px[i + 2] = if band == 0 { 90 } else if band == 1 { 200 - (x % 50) } else { 220 } as u8;
                px[i + 3] = if y % 17 < 3 { 140 } else { 255 };
            }
        }
    }
    px
}

fn run_case(c: &Value) -> Vec<u8> {
    let (w, h) = (f(&c["w"]) as usize, f(&c["h"]) as usize);
    let surface = BufferSurface::new(base_of(c), w, h);
    let mirror = match c["mirror"].as_str() {
        Some(m) => Some(MirrorLines { mode: match m { "h" => Mirror::H, "v" => Mirror::V, _ => Mirror::Both }, ax2: w as f64, ay2: h as f64 }),
        None => None,
    };
    let locked = c["locked"].as_bool().unwrap_or(false);
    let setup = Setup { mirror, wrap: c["wrap"].as_bool().unwrap_or(false), snap: if locked { palette_picker(&palette_colours(&c["palette"])) } else { None } };
    let colour = px4(&c["colour"]);
    let edge = if c["edge"] == "crisp" { EdgeMode::Crisp } else { EdgeMode::Smooth };
    let hardness = f(&c["hardness"]);
    let moves = arr(&c["moves"]);
    if c["family"] == "soft" {
        let k = kind(&c["kind"]);
        let p = SoftParams { kind: k, color: colour, hardness, edge };
        if k == SoftKind::Smudge {
            let mut s = SmudgeStroke::new(surface, p, f(&c["size"]) * 2.0);
            for m in moves.iter().filter(|m| m.get("hold").is_none()) {
                s.move_to(Pt { x: f(&m["x"]), y: f(&m["y"]) }, f(&m["size"]), f(&m["strength"]));
            }
            s.into_surface().pixels
        } else {
            let mut s = SoftStroke::new(surface, p, setup);
            for m in moves {
                if m.get("hold").is_some() {
                    s.hold(f(&m["size"]), f(&m["strength"]));
                } else {
                    s.move_to(Pt { x: f(&m["x"]), y: f(&m["y"]) }, f(&m["size"]), f(&m["strength"]));
                }
            }
            s.into_surface().pixels
        }
    } else {
        let p = DryParams { medium: medium_info(medium_of(c["kind"].as_str().unwrap()).unwrap().id), paper: paper(&c["paper"]), color: colour, hardness, edge, grain: 1.0, seed: Some(c["seed"].as_f64().unwrap_or(7.0) as i32) };
        let mut s = DryStroke::new(surface, p, setup);
        for m in moves.iter().filter(|m| m.get("hold").is_none()) {
            s.move_to(Pt { x: f(&m["x"]), y: f(&m["y"]) }, f(&m["size"]), f(&m["strength"]));
        }
        s.into_surface().pixels
    }
}

#[test]
fn every_stroke_comes_out_the_same_pixels() {
    let g = golden("cases");
    let mut failures = Vec::new();
    let mut n = 0;
    for c in arr(&g["cases"]) {
        let got = run_case(c);
        let want = b64(c["out"].as_str().unwrap());
        let diffs = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        let max = got.iter().zip(&want).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs()).max().unwrap_or(0);
        if diffs > 0 {
            failures.push(format!("{}: {diffs} bytes differ, worst {max}", c["id"]));
        }
        n += 1;
    }
    assert!(n > 60, "{n} strokes");
    assert!(failures.is_empty(), "{} of {n} strokes differ:\n{}", failures.len(), failures.join("\n"));
}
