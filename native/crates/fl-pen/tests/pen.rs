//! The pen code held to what today's TypeScript does (`test/native/pen.gen.test.ts` writes `native/goldens/pen/`). Numbers are
//! compared to 1e-12 where V8's maths and libm's can differ in the last digit, and exactly (the same bits) where it is plain
//! arithmetic.

use fl_pen::buttons::*;
use fl_pen::curve::*;
use fl_pen::dynamics::*;
use fl_pen::effect::*;
use fl_pen::filter::PenFilter;
use fl_pen::input::*;
use fl_pen::settings::*;
use fl_pen::stabilizer::{Sample, Stabilizer};
use fl_pen::stream::*;
use fl_pen::tilt::*;
use fl_pen::tool::*;
use fl_pen::touch::PenTracker;
use fl_pen::wobble::Wobble;
use serde_json::{Value, json};
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pen").join(format!("{name}.json.gz"));
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    a == b || (a - b).abs() <= tol * 1f64.max(a.abs()).max(b.abs())
}

/// Numbers within `tol`, everything else exactly. Says where the first difference is.
fn diff(got: &Value, want: &Value, tol: f64, at: &str) -> Option<String> {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if close(a, b, tol) { None } else { Some(format!("{at}: got {a}, want {b}")) }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{at}: got {} items, want {}", a.len(), b.len()));
            }
            a.iter().zip(b).enumerate().find_map(|(i, (x, y))| diff(x, y, tol, &format!("{at}[{i}]")))
        }
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys()) {
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => {
                        if let Some(d) = diff(x, y, tol, &format!("{at}.{k}")) {
                            return Some(d);
                        }
                    }
                    (Some(Value::Null), None) | (None, Some(Value::Null)) => {}
                    (x, y) => return Some(format!("{at}.{k}: got {}, want {}", x.map_or("nothing".into(), |v| v.to_string()), y.map_or("nothing".into(), |v| v.to_string()))),
                }
            }
            None
        }
        _ => if got == want { None } else { Some(format!("{at}: got {got}, want {want}")) },
    }
}

fn same(got: Value, want: &Value, tol: f64, what: &str) {
    if let Some(d) = diff(&got, want, tol, what) {
        panic!("{d}");
    }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}
fn opt(v: &Value) -> Option<f64> {
    v.as_f64()
}
fn curve(v: &Value) -> Curve {
    Curve { x1: f(&v["x1"]), y1: f(&v["y1"]), x2: f(&v["x2"]), y2: f(&v["y2"]) }
}
fn pt(v: &Value) -> PointerType {
    PointerType::from_name(v.as_str().unwrap())
}
fn jopt(x: Option<f64>) -> Value {
    x.map_or(Value::Null, |v| json!(v))
}

#[test]
fn the_pressure_curve() {
    let g = golden("curve");
    for c in g["at"].as_array().unwrap() {
        let cv = curve(&c["curve"]);
        for (i, o) in c["out"].as_array().unwrap().iter().enumerate() {
            // The t values are the same list for every curve: read them off the first one's mapped rows.
            let _ = (i, o);
        }
        // Inputs for `at` are the shared t list, which `mapped` carries as `raw`.
        let ts: Vec<f64> = g["mapped"][0]["raw"].as_array().unwrap().iter().map(f).collect();
        for (t, want) in ts.iter().zip(c["out"].as_array().unwrap()) {
            assert!(close(curve_at(&cv, *t), f(want), 1e-15), "curve_at({cv:?}, {t}) = {}, want {want}", curve_at(&cv, *t));
        }
    }
    for m in g["mapped"].as_array().unwrap() {
        let s = &m["shape"];
        let shape = PressureShape { curve: curve(&s["curve"]), min: f(&s["min"]), max: f(&s["max"]) };
        for (t, want) in m["raw"].as_array().unwrap().iter().zip(m["out"].as_array().unwrap()) {
            let got = map_pressure(f(t), &shape);
            assert!(close(got, f(want), 1e-15), "map_pressure({t}, {shape:?}) = {got}, want {want}");
        }
    }
    for c in g["cleaned"].as_array().unwrap() {
        let fallback = if c["fallback"].is_null() { NORMAL } else { curve(&c["fallback"]) };
        let got = clean_curve(&c["in"], fallback).to_json();
        same(got, &c["out"], 0.0, "clean_curve");
    }
    for r in g["ranges"].as_array().unwrap() {
        let a = r["in"].as_array().unwrap();
        let (lo, hi) = clean_range(&a[0], &a[1]);
        same(json!({ "min": lo, "max": hi }), &r["out"], 0.0, "clean_range");
    }
    for p in g["presets"].as_array().unwrap() {
        let c = curve(&p["curve"]);
        assert_eq!(is_plain_curve(&c), p["plain"].as_bool().unwrap(), "{c:?}");
        assert_eq!(preset_of(&c).map_or("custom", |p| p.name()), p["preset"].as_str().unwrap(), "{c:?}");
    }
    for (name, c) in [("soft", SOFT), ("normal", NORMAL), ("firm", FIRM)] {
        same(c.to_json(), &g["presetCurves"][name], 0.0, name);
    }
}

#[test]
fn the_tilt_maths() {
    for c in golden("tilt")["cases"].as_array().unwrap() {
        let (x, y) = (f(&c["x"]), f(&c["y"]));
        for (name, got) in [("alt", altitude_of(x, y)), ("az", azimuth_of(x, y)), ("lean", lean_of(x, y))] {
            assert!(close(got, f(&c[name]), 1e-12), "{name}({x}, {y}) = {got}, want {}", c[name]);
        }
    }
}

#[test]
fn the_settings_are_read_and_repaired_the_same_way() {
    let g = golden("settings");
    for c in g["cleaned"].as_array().unwrap() {
        let got = PenSettings::clean(&c["in"]).to_json();
        same(got, &c["out"], 0.0, &format!("clean_pen({})", c["in"]));
    }
    for c in g["flags"].as_array().unwrap() {
        let saved = if c["saved"] == "NaN" { None } else { Some(&c["saved"]) };
        let flag = Some(&c["flag"]);
        let (n, set) = stabilizer_for(saved, flag);
        same(json!({ "stabilizer": n, "stabSet": set }), &c["out"], 0.0, &format!("stabilizer_for({})", c));
    }
    same(PenSettings::default().to_json(), &g["defaults"], 0.0, "defaults");
    let names: Vec<&str> = g["penTools"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(names, PEN_TOOLS);
    // What we save reads back the same.
    for c in g["cleaned"].as_array().unwrap() {
        let s = PenSettings::clean(&c["in"]);
        assert_eq!(PenSettings::clean(&s.to_json()), s);
    }
}

fn pointer_like(e: &Value) -> PointerLike {
    PointerLike { is_down: e["type"] == "pointerdown", pointer_type: pt(&e["pointerType"]), pressure: f(&e["pressure"]), buttons: e["buttons"].as_u64().unwrap() as u32, tilt_x: opt(&e["tiltX"]), tilt_y: opt(&e["tiltY"]), twist: opt(&e["twist"]) }
}

#[test]
fn a_pointers_pen_fields() {
    let g = golden("input");
    let pens: Vec<PenDevice> = g["pens"].as_array().unwrap().iter().map(|p| PenSettings::clean(&json!({ "pen": p })).pen).collect();
    for c in g["cases"].as_array().unwrap() {
        let got = pen_fields(&pointer_like(&c["in"]), &pens[c["pen"].as_u64().unwrap() as usize]);
        let j = json!({ "pressure": got.pressure, "hasPressure": got.has_pressure, "tiltX": jopt(got.tilt_x), "tiltY": jopt(got.tilt_y), "twist": jopt(got.twist) });
        same(j, &c["out"], 0.0, &c["in"].to_string());
    }
}

fn host(v: &Value) -> PenHost {
    PenHost { swap_barrels: v["swapBarrels"].as_bool().unwrap(), user_swap: v["userSwap"].as_bool().unwrap() }
}

#[test]
fn what_a_press_means() {
    let g = golden("buttons");
    for c in g["press"].as_array().unwrap() {
        let e = PressLike { pointer_type: pt(&c["in"]["pointerType"]), button: c["in"]["button"].as_i64().unwrap() as i32, buttons: c["in"]["buttons"].as_u64().unwrap() as u32 };
        let extra = if c["extra"].is_null() { PressExtra::default() } else { PressExtra { eraser: c["extra"]["eraser"].as_bool().unwrap_or(false), swap_barrels: c["extra"]["swapBarrels"].as_bool() } };
        let got = pen_press(&e, extra, &host(&c["host"]));
        same(json!({ "eraser": got.eraser, "barrel1": got.barrel1, "barrel2": got.barrel2 }), &c["out"], 0.0, &c.to_string());
    }
    for c in g["meaning"].as_array().unwrap() {
        let e = PressLike { pointer_type: PointerType::Pen, button: c["in"]["button"].as_i64().unwrap() as i32, buttons: c["in"]["buttons"].as_u64().unwrap() as u32 };
        let s = PenButtonSettings { eraser_end: c["settings"]["eraserEnd"].as_bool().unwrap(), barrel1: BarrelAction::from_id(c["settings"]["barrel1"].as_str().unwrap()).unwrap(), barrel2: BarrelAction::from_id(c["settings"]["barrel2"].as_str().unwrap()).unwrap() };
        let got = meaning_of_press(&e, &s, c["eraser"].as_bool().unwrap(), &host(&c["host"]));
        same(json!({ "button": got.button, "eraser": got.eraser, "pick": got.pick }), &c["out"], 0.0, &c.to_string());
    }
    for c in g["bit"].as_array().unwrap() {
        assert_eq!(barrel_bits(c["button"].as_i64().unwrap() as i32, c["buttons"].as_u64().unwrap() as u32) as u64, c["out"].as_u64().unwrap());
    }
}

fn tool_like(e: &Value) -> ToolLike {
    ToolLike { pointer_type: pt(&e["pointerType"]), device_id: e["persistentDeviceId"].as_i64(), button: e["button"].as_i64().unwrap() as i32, buttons: e["buttons"].as_u64().unwrap() as u32 }
}

#[test]
fn which_end_of_the_pen_is_down() {
    for c in golden("tool")["cases"].as_array().unwrap() {
        let mut g = ToolGuess::new(c["enabled"].as_bool().unwrap());
        for (e, want) in c["events"].as_array().unwrap().iter().zip(c["steps"].as_array().unwrap()) {
            let e = tool_like(e);
            g.observe(&e);
            same(json!({ "eraser": g.is_eraser(&e), "tip": g.tip, "devices": g.devices, "bitSeen": g.bit_seen }), want, 0.0, &c.to_string());
        }
        g.reset();
        same(json!({ "tip": g.tip, "devices": g.devices, "bitSeen": g.bit_seen }), &c["afterReset"], 0.0, "reset");
    }
}

fn reading(p: &Value) -> PenReading {
    PenReading { pressure: f(&p["pressure"]), has_pressure: p["hasPressure"].as_bool().unwrap(), tilt_x: opt(&p["tiltX"]), tilt_y: opt(&p["tiltY"]) }
}

#[test]
fn what_pressure_and_tilt_do_to_a_mark() {
    for c in golden("dynamics")["cases"].as_array().unwrap() {
        let s = PenSettings::clean(&c["settings"]);
        let amount = s.pen.tilt_amount;
        for row in c["rows"].as_array().unwrap() {
            let e = reading(&row["ptr"]);
            for t in row["factors"].as_array().unwrap() {
                let tp = s.tool(t["tool"].as_str().unwrap()).unwrap();
                let got = json!({ "tool": t["tool"], "pressureSize": pressure_size(tp, &e), "tiltSize": tilt_size(tp, amount, &e), "size": size_factor(tp, amount, &e), "opacity": opacity_factor(tp, &e), "flow": flow_factor(tp, &e) });
                same(got, t, 1e-12, &row.to_string());
            }
        }
        for v in c["vectors"].as_array().unwrap() {
            let (id, name) = if v["id"] == "brush" { (VectorTool::Brush, "brush") } else { (VectorTool::Pencil, "pencil") };
            let tp = s.tool(name).unwrap();
            let first = (!v["first"].is_null()).then(|| PenReading { pressure: 0.5, has_pressure: true, tilt_x: v["first"]["tilt"].as_bool().unwrap().then_some(5.0), tilt_y: v["first"]["tilt"].as_bool().unwrap().then_some(5.0) });
            let d = VectorDynamics::new(id, tp, amount, f(&v["thinning"]), first.as_ref());
            assert!(close(d.thinning, f(&v["outThinning"]), 0.0), "thinning {name} {}", v["thinning"]);
            let rows = v["rows"].as_array().unwrap();
            let ptrs = c["rows"].as_array().unwrap();
            assert_eq!(rows.len(), ptrs.len());
            for (r, p) in rows.iter().zip(ptrs) {
                let e = reading(&p["ptr"]);
                let got = json!({ "width": d.width(&e), "opacity": jopt(d.opacity(&e)) });
                same(got, r, 1e-12, &format!("vector {name} {}", v["thinning"]));
            }
            assert_eq!(d.opacity(&PenReading { pressure: 0.5, has_pressure: true, tilt_x: None, tilt_y: None }).is_some(), v["hasOpacity"].as_bool().unwrap());
        }
    }
}

fn sample(v: &Value) -> Sample {
    Sample { x: f(&v["x"]), y: f(&v["y"]), pressure: f(&v["pressure"]) }
}
fn js(s: Sample) -> Value {
    json!({ "x": s.x, "y": s.y, "pressure": s.pressure })
}
fn mode(v: &Value) -> StabMode {
    StabMode::from_id(v.as_str().unwrap()).unwrap()
}
fn path(g: &Value, name: &Value) -> Vec<Sample> {
    g["paths"][name.as_str().unwrap()].as_array().unwrap().iter().map(sample).collect()
}
fn phases(v: &Value) -> [f64; 4] {
    let a = v.as_array().unwrap();
    [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
}
fn effect(v: &Value) -> Option<PenEffect> {
    (!v.is_null()).then(|| PenEffect { stabilizer: opt(&v["stabilizer"]), stab_mode: v["stabMode"].as_str().and_then(StabMode::from_id), wobble: opt(&v["wobble"]), size: opt(&v["size"]) })
}
fn tool_pen(v: &Value) -> ToolPen {
    ToolPen { size: v["size"].as_bool().unwrap(), opacity: v["opacity"].as_bool().unwrap(), flow: v["flow"].as_bool().unwrap(), tilt: v["tilt"].as_bool().unwrap(), stabilizer: f(&v["stabilizer"]), stab_mode: mode(&v["stabMode"]), stab_set: v["stabSet"].as_bool().unwrap() }
}

#[test]
fn the_stabilizer_the_wobble_and_the_filter() {
    let g = golden("stabilizer");
    for c in g["stab"].as_array().unwrap() {
        let pts = path(&g, &c["path"]);
        let mut s = Stabilizer::new(mode(&c["mode"]), f(&c["amount"]), f(&c["zoom"]));
        let start = s.start(pts[0]);
        let pushed: Vec<Value> = pts[1..].iter().map(|p| js(s.push(*p))).collect();
        let last = sample(&c["lift"]);
        let fin: Vec<Value> = s.finish(last).into_iter().map(js).collect();
        let want = |k: &str| c[k].clone();
        let tol = 1e-9;
        same(js(start), &want("start"), tol, "start");
        same(Value::Array(pushed), &want("pushed"), tol, &format!("{} {} {} {}", c["path"], c["mode"], c["amount"], c["zoom"]));
        same(js(s.position().unwrap()), &want("positionAfterFinish"), tol, "position");
        same(Value::Array(fin), &want("finish"), tol, "finish");
        same(js(s.position().unwrap()), &want("after"), tol, "after");
        assert_eq!(s.active(), c["active"].as_bool().unwrap());
    }
    let mut lazy = Stabilizer::new(StabMode::String, 40.0, 1.0);
    let out = vec![js(lazy.push(Sample { x: 1.0, y: 2.0, pressure: 0.5 })), js(lazy.push(Sample { x: 100.0, y: 2.0, pressure: 0.6 }))];
    same(Value::Array(out), &g["lazy"], 1e-12, "lazy");

    for c in g["wobble"].as_array().unwrap() {
        let pts = path(&g, &c["path"]);
        let ph = if c["phases"].is_null() { [0.0, 0.25, 0.5, 0.75] } else { phases(&c["phases"]) };
        let mut w = Wobble::new(f(&c["amount"]), f(&c["zoom"]), ph);
        let out: Vec<Value> = pts[..60.min(pts.len())].iter().map(|p| { let (x, y) = w.push(p.x, p.y); json!({ "x": x, "y": y }) }).collect();
        same(Value::Array(out), &c["out"], 1e-9, &format!("wobble {} {} {}", c["path"], c["amount"], c["zoom"]));
    }

    for c in g["effective"].as_array().unwrap() {
        let tp = tool_pen(&c["tp"]);
        let fx = effect(&c["fx"]);
        same(effective_tool_pen(&tp, fx.as_ref()).to_json(), &c["out"], 0.0, &c.to_string());
    }

    for c in g["filters"].as_array().unwrap() {
        let pts = path(&g, &c["path"]);
        let tp = tool_pen(&c["tp"]);
        let fx = effect(&c["fx"]);
        let mut fl = PenFilter::new(&tp, f(&c["zoom"]), pts[0], fx.as_ref(), phases(&c["phases"]));
        assert_eq!(fl.active(), c["active"].as_bool().unwrap(), "{}", c);
        let pushed: Vec<Value> = pts[1..].iter().map(|p| js(fl.push(*p))).collect();
        let (before, last) = fl.finish(sample(&c["up"]));
        let fin = json!({ "before": before.into_iter().map(js).collect::<Vec<_>>(), "last": js(last) });
        let label = format!("filter {} {} {}", c["path"], c["fx"], c["tp"]);
        same(Value::Array(pushed), &c["pushed"], 1e-9, &label);
        same(fin, &c["finish"], 1e-9, &label);
    }
}

#[test]
fn palm_rejection() {
    for c in golden("touch")["cases"].as_array().unwrap() {
        let palm = c["palmRejection"].as_bool().unwrap();
        let mut t = PenTracker::default();
        let mut out = Vec::new();
        for op in c["ops"].as_array().unwrap() {
            let (name, now) = (op[0].as_str().unwrap(), f(&op[1]));
            out.push(match name {
                "seen" => { t.seen(now); Value::Null }
                "down" => { t.down(now); Value::Null }
                "up" => { t.up(now); Value::Null }
                "left" => { t.left(now); Value::Null }
                "rejects" => json!(t.rejects_touch(palm, now)),
                _ => json!(t.active(now)),
            });
        }
        same(Value::Array(out), &c["out"], 0.0, &c.to_string());
    }
}

fn event(e: &Value, kind: Kind) -> PointerEvent {
    PointerEvent {
        kind,
        pointer_type: pt(&e["pointerType"]),
        button: e["button"].as_i64().unwrap() as i32,
        buttons: e["buttons"].as_u64().unwrap() as u32,
        pressure: f(&e["pressure"]),
        x: f(&e["x"]),
        y: f(&e["y"]),
        time: f(&e["time"]),
        tilt_x: opt(&e["tiltX"]),
        tilt_y: opt(&e["tiltY"]),
        twist: opt(&e["twist"]),
        device_id: e["persistentDeviceId"].as_i64(),
        shift: e["shift"].as_bool().unwrap_or(false),
        alt: e["alt"].as_bool().unwrap_or(false),
        modifier: e["mod"].as_bool().unwrap_or(false),
        coalesced: e["coalesced"].as_array().map(|a| a.iter().map(|c| event(c, Kind::Move)).collect()).unwrap_or_default(),
    }
}

fn ptr_json(p: &ToolPointer) -> Value {
    let mut o = json!({ "x": p.x, "y": p.y, "pressure": p.pressure, "hasPressure": p.has_pressure, "shift": p.shift, "alt": p.alt, "mod": p.modifier, "button": p.button, "pointerType": p.pointer_type.name(), "time": p.time });
    for (k, v) in [("tiltX", p.tilt_x), ("tiltY", p.tilt_y), ("twist", p.twist)] {
        if let Some(v) = v {
            o[k] = json!(v);
        }
    }
    o
}

fn meaning_json(m: &Option<PressMeaning>) -> Value {
    m.map_or(Value::Null, |m| json!({ "button": m.button, "eraser": m.eraser, "pick": m.pick }))
}

fn out_json(o: &Out) -> Value {
    match o {
        Out::Down { ptr, tool, restore, pick, right_click, filtered, meaning } => json!({ "call": "down", "ptr": ptr_json(ptr), "tool": tool, "restore": restore, "pick": pick, "rightClick": right_click, "backColour": right_click, "filter": filtered, "meaning": meaning_json(meaning) }),
        Out::Move { ptr, catch_up } => if *catch_up { json!({ "call": "move", "ptr": ptr_json(ptr), "catchUp": true }) } else { json!({ "call": "move", "ptr": ptr_json(ptr) }) },
        Out::Up { ptr, tool, restore } => json!({ "call": "up", "ptr": ptr_json(ptr), "tool": tool, "restore": restore }),
        Out::Cancel { tool, restore } => json!({ "call": "cancel", "tool": tool, "restore": restore }),
        Out::PanStart { button, meaning } => json!({ "call": "pan-start", "button": button, "meaning": meaning_json(meaning) }),
        Out::PanMove => json!({ "call": "pan-move" }),
        Out::PanEnd => json!({ "call": "pan-end" }),
        Out::Hover { ptr, hover_eraser } => json!({ "call": "hover", "ptr": ptr_json(ptr), "hoverEraser": hover_eraser }),
        Out::LostRelease => json!({ "call": "lost-release" }),
        Out::Ignored(why) => json!({ "call": "ignored", "why": why }),
    }
}

#[test]
fn whole_strokes_come_out_as_the_engine_gives_them() {
    let g = golden("streams");
    let mut total = 0;
    for c in g["cases"].as_array().unwrap() {
        let cfg = &c["cfg"];
        let pen = PenSettings::clean(&cfg["pen"]);
        let fx = effect(&cfg["fx"]);
        let tool = cfg["tool"].as_str().unwrap().to_string();
        let cx = Context {
            pen: &pen,
            host: PenHost::default(),
            tool: &tool,
            zoom: f(&cfg["zoom"]),
            effect: fx.as_ref(),
            hover_drag: cfg["hoverDrag"].as_bool().unwrap(),
            paint_wells: cfg["paintWells"].as_bool().unwrap(),
            hand: cfg["hand"].as_bool().unwrap(),
            alt_press: Default::default(),
            phases: phases(&cfg["phases"]),
        };
        let mut s = PenStream::new(cfg["guess"].as_bool().unwrap());
        let mut got: Vec<Value> = Vec::new();
        for e in c["events"].as_array().unwrap() {
            let kind = match e["type"].as_str().unwrap() {
                "down" => Kind::Down,
                "move" => Kind::Move,
                "up" => Kind::Up,
                "cancel" => Kind::Cancel,
                _ => Kind::Lost,
            };
            got.extend(s.event(&event(e, kind), &cx).iter().map(out_json));
            total += 1;
        }
        // The golden drops the `meaning: null` the TS leaves out for a mouse, and `restore: null`: diff() treats null as absent.
        same(Value::Array(got), &c["out"], 1e-9, c["name"].as_str().unwrap());
    }
    assert!(total > 500, "only {total} events");
}

// ---------------------------------------------------------------- Alt on a free tool

fn alt_event(kind: Kind, x: f64, y: f64, alt: bool) -> PointerEvent {
    PointerEvent { kind, pointer_type: PointerType::Mouse, button: 0, buttons: if kind == Kind::Up { 0 } else { 1 }, pressure: 0.5, x, y, time: 0.0, tilt_x: None, tilt_y: None, twist: None, device_id: None, shift: false, alt, modifier: false, coalesced: Vec::new() }
}

fn alt_run(tool: &str, alt_press: AltUse, zoom: f64, steps: &[PointerEvent]) -> Vec<Out> {
    let pen = PenSettings::default();
    let cx = Context { pen: &pen, host: PenHost::default(), tool, zoom, effect: None, hover_drag: false, paint_wells: false, hand: false, phases: [0.1, 0.2, 0.3, 0.4], alt_press };
    let mut s = PenStream::new(false);
    steps.iter().flat_map(|e| s.event(e, &cx)).collect()
}

fn calls(outs: &[Out]) -> Vec<String> {
    outs.iter().filter(|o| !matches!(o, Out::Ignored(_))).map(|o| match o {
        Out::Down { tool, ptr, .. } => format!("down {tool} alt={}", ptr.alt),
        Out::Move { .. } => "move".into(),
        Out::Up { tool, .. } => format!("up {tool}"),
        other => format!("{other:?}"),
    }).collect()
}

#[test]
fn an_alt_click_on_a_pixel_layer_picks_a_colour_with_the_eyedropper() {
    let outs = alt_run("pencil", AltUse::Pick, 1.0, &[alt_event(Kind::Down, 10.0, 10.0, true), alt_event(Kind::Move, 12.0, 11.0, true), alt_event(Kind::Up, 12.0, 11.0, true)]);
    // Alt is what asked for the pick, so the eyedropper does not also read "this layer only".
    assert_eq!(calls(&outs), ["down eyedropper alt=false", "up eyedropper"]);
}

#[test]
fn an_alt_click_elsewhere_is_the_tools_own_press() {
    let outs = alt_run("brush", AltUse::Turn, 1.0, &[alt_event(Kind::Down, 10.0, 10.0, true), alt_event(Kind::Up, 10.0, 10.0, true)]);
    // The brush's own steadying may walk a few steps to the lift; the press and the lift are the tool's own.
    let got = calls(&outs);
    assert_eq!((got.first().map(String::as_str), got.last().map(String::as_str)), (Some("down brush alt=true"), Some("up brush")));
}

#[test]
fn an_alt_drag_turns_the_view_and_the_tool_never_hears_of_it() {
    let outs = alt_run("pencil", AltUse::Pick, 1.0, &[alt_event(Kind::Down, 10.0, 10.0, true), alt_event(Kind::Move, 40.0, 10.0, true), alt_event(Kind::Move, 80.0, 10.0, true), alt_event(Kind::Up, 80.0, 10.0, true)]);
    assert!(calls(&outs).is_empty(), "{:?}", calls(&outs));
    // The slop is in screen pixels: the same wobble at 4x zoom is a turn, at 1x it is a click.
    let wobble = |zoom| alt_run("pencil", AltUse::Pick, zoom, &[alt_event(Kind::Down, 10.0, 10.0, true), alt_event(Kind::Move, 12.0, 10.0, true), alt_event(Kind::Up, 12.0, 10.0, true)]);
    assert_eq!(calls(&wobble(1.0)).len(), 2);
    assert!(calls(&wobble(4.0)).is_empty());
}

#[test]
fn a_tool_that_keeps_alt_for_itself_draws_at_once() {
    let outs = alt_run("rectangle", AltUse::Tool, 1.0, &[alt_event(Kind::Down, 10.0, 10.0, true), alt_event(Kind::Move, 30.0, 30.0, true), alt_event(Kind::Up, 30.0, 30.0, true)]);
    assert_eq!(calls(&outs), ["down rectangle alt=true", "move", "up rectangle"]);
}

fn pen_event(kind: Kind, pressure: f64, time: f64) -> PointerEvent {
    PointerEvent { kind, pointer_type: PointerType::Pen, button: 0, buttons: if kind == Kind::Up { 0 } else { 1 }, pressure, x: 10.0, y: 10.0, time, tilt_x: None, tilt_y: None, twist: None, device_id: None, shift: false, alt: false, modifier: false, coalesced: Vec::new() }
}

fn told(outs: &[Out]) -> Vec<f64> {
    outs.iter().filter_map(|o| match o { Out::Down { ptr, .. } | Out::Move { ptr, .. } => Some(ptr.pressure), _ => None }).collect()
}

#[test]
fn a_press_that_says_zero_and_a_move_right_after_that_still_says_zero_are_both_the_lightest_touch() {
    let pen = PenSettings::default();
    let cx = Context { pen: &pen, host: PenHost::default(), tool: "brush", zoom: 1.0, effect: None, hover_drag: false, paint_wells: false, hand: false, phases: [0.1, 0.2, 0.3, 0.4], alt_press: AltUse::Tool };
    // Within the settling time: the 0 is "not arrived yet".
    let mut s = PenStream::new(false);
    let outs: Vec<Out> = [pen_event(Kind::Down, 0.0, 1000.0), pen_event(Kind::Move, 0.0, 1010.0), pen_event(Kind::Move, 0.3, 1020.0)].iter().flat_map(|e| s.event(e, &cx)).collect();
    let p = told(&outs);
    assert_eq!(p.len(), 3);
    assert!((p[0] - TOUCH_DOWN_PRESSURE).abs() < 1e-9 && (p[1] - TOUCH_DOWN_PRESSURE).abs() < 1e-9, "{p:?}");
    // Long after the press a 0 is a pen with no pressure at all: a medium touch.
    let mut s = PenStream::new(false);
    let outs: Vec<Out> = [pen_event(Kind::Down, 0.0, 1000.0), pen_event(Kind::Move, 0.0, 1000.0 + SETTLE_MS + 5.0)].iter().flat_map(|e| s.event(e, &cx)).collect();
    assert!((told(&outs)[1] - 0.5).abs() < 1e-9);
}


#[test]
fn learned_pen_buttons_are_optional_and_survive_a_save_and_read() {
    // A file from before them reads as none, and writes back without the field.
    let old = PenSettings::clean(&json!({ "pen": { "barrel1": "pan" } }));
    assert!(old.learned.is_empty());
    assert!(old.to_json().get("learned").is_none());
    // What was learned is kept.
    let mut s = PenSettings::default();
    s.learned.button1 = Some("key:Alt".into());
    s.learned.button2 = Some("mouse:right".into());
    let back = PenSettings::clean(&s.to_json());
    assert_eq!(back.learned, s.learned);
    // Damaged entries come out as none rather than breaking the rest.
    let odd = PenSettings::clean(&json!({ "learned": { "button1": 7, "button2": "   " } }));
    assert!(odd.learned.is_empty());
}

#[test]
fn a_barrel_button_held_over_the_page_erases_or_pans_as_it_is_set() {
    // The pen path reads a learned key as the pen's own bit, so this is what it does with that bit.
    let mut pen = PenSettings::default();
    pen.pen.barrel2 = BarrelAction::Eraser;
    pen.pen.barrel1 = BarrelAction::Pan;
    let cx = Context { pen: &pen, host: PenHost::default(), tool: "brush", zoom: 1.0, effect: None, hover_drag: false, paint_wells: false, hand: false, phases: [0.1, 0.2, 0.3, 0.4], alt_press: AltUse::Tool };
    let press = |button: i32, buttons: u32| PointerEvent { kind: Kind::Down, pointer_type: PointerType::Pen, button, buttons, pressure: 0.5, x: 1.0, y: 1.0, time: 1000.0, tilt_x: None, tilt_y: None, twist: None, device_id: None, shift: false, alt: false, modifier: false, coalesced: vec![] };
    // The other button (the browser's bit 4, button 1) erases.
    let outs = PenStream::new(false).event(&press(1, 4), &cx);
    assert!(matches!(&outs[0], Out::Down { tool, .. } if tool == "eraser"), "{outs:?}");
    // The button nearest the tip (bit 2) pans, and nothing about it picks a colour.
    let outs = PenStream::new(false).event(&press(2, 2), &cx);
    assert!(matches!(&outs[0], Out::PanStart { .. }), "{outs:?}");
}
