//! The Transform box held to what today's TypeScript does (`native/goldens/transform/units.json.gz`, written by `test/native/transform.gen.test.ts`):
//! where each handle is, what a pointer lands on, and the matrix every drag makes, with Shift and Alt.

use super::maths::*;
use fl_doc::edit_ops::Rect;
use fl_geom::matrix::{apply, Matrix, IDENTITY};
use serde_json::{json, Value};
use std::io::Read;

fn golden() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/transform/units.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/transform.gen.test.ts)", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
    serde_json::from_str::<Value>(&text).expect("the golden is JSON")["box"].clone()
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number, not {v}"))
}

fn rect(v: &Value) -> Rect {
    Rect { x: n(&v["x"]), y: n(&v["y"]), w: n(&v["w"]), h: n(&v["h"]) }
}

fn matrix(v: &Value) -> Matrix {
    let a = v.as_array().unwrap();
    std::array::from_fn(|i| n(&a[i]))
}

fn pt(v: &Value) -> Pt {
    (n(&v["x"]), n(&v["y"]))
}

fn frames(g: &Value) -> Vec<Frame> {
    g["frames"].as_array().unwrap().iter().map(|f| Frame { r0: rect(&f["r0"]), m: matrix(&f["m"]), pivot: pt(&f["pivot"]), base: IDENTITY }).collect()
}

/// Equal to within a hair, scaled by the numbers' size.
fn near(a: f64, b: f64, at: &str) {
    assert!((a - b).abs() <= 1e-9 * 1f64.max(a.abs()).max(b.abs()), "{at}: got {a}, want {b}");
}

fn near_m(got: &Matrix, want: &Value, at: &str) {
    let w = matrix(want);
    for i in 0..6 {
        near(got[i], w[i], &format!("{at}[{i}]"));
    }
}

fn near_pt(got: Pt, want: &Value, at: &str) {
    near(got.0, n(&want["x"]), &format!("{at}.x"));
    near(got.1, n(&want["y"]), &format!("{at}.y"));
}

fn hit_word(h: Option<BoxHit>) -> Value {
    match h {
        None => Value::Null,
        Some(h) => json!(match h {
            BoxHit::Nw => "nw",
            BoxHit::Ne => "ne",
            BoxHit::Se => "se",
            BoxHit::Sw => "sw",
            BoxHit::N => "n",
            BoxHit::E => "e",
            BoxHit::S => "s",
            BoxHit::W => "w",
            BoxHit::Rotate => "rotate",
            BoxHit::Pivot => "pivot",
            BoxHit::Move => "move",
        }),
    }
}

#[test]
fn what_the_pointer_lands_on_is_what_todays_says() {
    let g = golden();
    let fs = frames(&g);
    let cases = g["hit"].as_array().unwrap();
    assert!(cases.len() > 500);
    for c in cases {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        let got = hit_word(hit_box(f, n(&c["x"]), n(&c["y"]), n(&c["zoom"])));
        assert_eq!(got, c["hit"], "frame {} at ({}, {}) zoom {}", c["f"], c["x"], c["y"], c["zoom"]);
    }
}

#[test]
fn every_stretch_and_slant_makes_todays_matrix() {
    let g = golden();
    let fs = frames(&g);
    for c in g["stretch"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        let h = Handle::of(c["handle"].as_str().unwrap()).unwrap();
        let got = stretch_box(f, h, pt(&c["p"]), c["shift"].as_bool().unwrap(), c["alt"].as_bool().unwrap());
        near_m(&got, &c["m"], &format!("stretch frame {} {} shift {} alt {}", c["f"], c["handle"], c["shift"], c["alt"]));
    }
    for c in g["skew"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        let h = Handle::of(c["handle"].as_str().unwrap()).unwrap();
        // The old answers came from a press exactly on the handle, so start there.
        let start = place(f, local_points(&f.r0).of(h));
        let got = skew_box(f, h, start, pt(&c["p"]), c["alt"].as_bool().unwrap(), c["snap"].as_bool().unwrap());
        near_m(&got, &c["m"], &format!("skew frame {} {} alt {} snap {}", c["f"], c["handle"], c["alt"], c["snap"]));
    }
}

#[test]
fn turning_moving_and_the_pivot_are_todays() {
    let g = golden();
    let fs = frames(&g);
    for c in g["turn"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        near_m(&turn_box(f, n(&c["start"]), pt(&c["p"]), c["snap"].as_bool().unwrap()), &c["m"], &format!("turn frame {} snap {}", c["f"], c["snap"]));
    }
    for c in g["move"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        let got = move_box(f, n(&c["dx"]), n(&c["dy"]));
        let want = if n(&c["dx"]) == 0.0 && n(&c["dy"]) == 0.0 { f.m } else { fl_geom::matrix::multiply(&fl_geom::matrix::translate(n(&c["dx"]), n(&c["dy"])), &f.m) };
        for i in 0..6 {
            near(got[i], want[i], "move");
        }
    }
    for c in g["pivot"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        near_pt(move_pivot(f, pt(&c["p"]), n(&c["zoom"]), c["cling"].as_bool().unwrap()), &c["at"], &format!("pivot frame {} {}", c["f"], c["p"]));
    }
}

#[test]
fn the_knob_corners_readout_and_inverse_are_todays() {
    let g = golden();
    let fs = frames(&g);
    for c in g["misc"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        let at = format!("frame {}", c["f"]);
        let (stem, knob) = rotate_knob(f, 1.0);
        near_pt(stem, &c["knob"]["stem"], &format!("{at} stem"));
        near_pt(knob, &c["knob"]["knob"], &format!("{at} knob"));
        near_pt(rotate_knob(f, 3.0).1, &c["knob3"]["knob"], &format!("{at} knob at zoom 3"));
        for (i, q) in corners(f).iter().enumerate() {
            near_pt(*q, &c["corners"][i], &format!("{at} corner {i}"));
        }
        near_pt(pivot_point(f), &c["pivotPoint"], &format!("{at} pivot"));
        // A flat turn is plus or minus a half turn, whichever sign a zero had in the file the matrix came from.
        let (a, w) = (box_angle(&f.m), n(&c["angle"]));
        near(a.sin().abs(), w.sin().abs(), &format!("{at} angle sin"));
        near(a.cos(), w.cos(), &format!("{at} angle cos"));
        let r = readout(f);
        for (k, v) in [("w", r.w), ("h", r.h), ("turn", r.turn), ("slant", r.slant)] {
            let w = n(&c["readout"][k]);
            // A flat turn is plus or minus 180, whichever sign a zero had.
            let v = if k == "turn" && (v.abs() - 180.0).abs() < 1e-9 && (w.abs() - 180.0).abs() < 1e-9 { w } else { v };
            near(v, w, &format!("{at} readout {k}"));
        }
        assert_eq!(is_identity(&f.m), c["identity"].as_bool().unwrap(), "{at}: identity");
    }
    for c in g["inverse"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        match (inverse(&f.m), &c["inv"]) {
            (None, Value::Null) => {}
            (Some(m), v) if !v.is_null() => near_m(&m, v, "inverse"),
            (got, want) => panic!("frame {}: inverse {got:?} against {want}", c["f"]),
        }
    }
    for c in g["toArt"].as_array().unwrap() {
        let f = &fs[c["f"].as_u64().unwrap() as usize];
        near_m(&to_art(&f.m, n(&c["size"])), &c["m"], "to art");
    }
    for c in g["arrow"].as_array().unwrap() {
        let got = arrow_step(c["key"].as_str().unwrap());
        match &c["step"] {
            Value::Null => assert_eq!(got, None),
            v => assert_eq!(got, Some((n(&v["dx"]), n(&v["dy"])))),
        }
    }
}

// ---------------------------------------------------------------- whole sessions, through the real store

mod scenes {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::draw::transform::XCmd;
    use crate::app::draw::{Cx, Draw, Tool};
    use crate::app::files::b64;
    use fl_doc::choices::Choices;
    use fl_doc::doc::set_uid_source;
    use fl_doc::owners::Owners;
    use fl_doc::store::{Store, UiPatch};
    use fl_pen::buttons::PointerType;
    use fl_pen::settings::PenSettings;
    use fl_pen::stream::ToolPointer;
    use serde_json::{json, Value};
    use std::io::Read;

    fn scenes() -> Vec<Value> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/draw/scenes-transform.json.gz");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/draw.gen.test.ts)", path.display()));
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
        serde_json::from_str::<Value>(&text).expect("the golden is JSON")["scenes"].as_array().expect("scenes").clone()
    }

    fn ptr(v: &Value) -> ToolPointer {
        let n = |k: &str| v.get(k).and_then(Value::as_f64);
        ToolPointer {
            x: n("x").unwrap(),
            y: n("y").unwrap(),
            pressure: n("pressure").unwrap(),
            has_pressure: v["hasPressure"].as_bool().unwrap(),
            shift: v["shift"].as_bool().unwrap(),
            alt: v["alt"].as_bool().unwrap(),
            modifier: v["mod"].as_bool().unwrap(),
            button: n("button").unwrap() as i32,
            pointer_type: PointerType::Mouse,
            time: n("time").unwrap(),
            tilt_x: n("tiltX"),
            tilt_y: n("tiltY"),
            twist: n("twist"),
        }
    }

    fn close(got: &Value, want: &Value, at: &str) {
        match (got, want) {
            (Value::Number(a), Value::Number(b)) => {
                let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
                assert!((a - b).abs() <= 1e-9 * 1f64.max(a.abs()).max(b.abs()), "{at}: got {a}, want {b}");
            }
            (Value::Array(a), Value::Array(b)) => {
                assert_eq!(a.len(), b.len(), "{at}: list length");
                for (i, (x, y)) in a.iter().zip(b).enumerate() {
                    close(x, y, &format!("{at}[{i}]"));
                }
            }
            (Value::Object(a), Value::Object(b)) => {
                let (mut ka, mut kb): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
                ka.sort();
                kb.sort();
                assert_eq!(ka, kb, "{at}: keys");
                for k in a.keys() {
                    close(&a[k], &b[k], &format!("{at}.{k}"));
                }
            }
            _ => assert_eq!(got, want, "{at}"),
        }
    }

    fn choices() -> Choices {
        let (_, defs) = crate::app::shell::data::load_catalogue();
        let c = Choices::new(Owners::new(), None);
        for d in defs {
            c.register_choice(d);
        }
        // The recorded scenes predate the selection tool's Transform handles and picking from any layer, which are on to begin with.
        c.set_choice(crate::app::draw::sel_xf::HANDLES_CHOICE, Some("off"));
        c.set_choice(crate::app::draw::sel_xf::AUTO_LAYER_CHOICE, Some("off"));
        c
    }

    struct Run {
        store: Store,
        draw: Draw,
        choices: Choices,
        pen: PenSettings,
        now: std::rc::Rc<std::cell::Cell<f64>>,
        hints: Vec<String>,
        says: Vec<String>,
    }

    impl Run {
        fn new(doc: &Value) -> Run {
            let mut store = Store::new(doc.clone());
            let now = std::rc::Rc::new(std::cell::Cell::new(1_000_000.0));
            let n = now.clone();
            store.clock = Box::new(move || n.get());
            store.set_ui_with(|ui| {
                ui.color = "#000000".into();
                ui.fill_color = Some("#ffc94a".into());
                ui.stroke_on = true;
            });
            let mut draw = Draw::new();
            draw.snap.snap_draw = false;
            // Today's goldens put an even brush's pointer pixel in its upper left; the app's own default is the lower right.
            draw.px.opts.even_anchor = fl_pixel::px::EvenAnchor::UpperLeft;
            Run { store, draw, choices: choices(), pen: PenSettings::default(), now, hints: Vec::new(), says: Vec::new() }
        }

        fn cx(&mut self, zoom: f64) -> (Cx<'_>, &mut Draw) {
            (Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom, camera: false }, &mut self.draw)
        }

        fn settle(&mut self) {
            let (mut cx, draw) = self.cx(1.0);
            draw.frame(&mut cx);
            self.hints.append(&mut self.draw.hints);
            self.says.append(&mut self.draw.says);
        }

        fn stroke(&mut self, tool: &str, ptrs: &[ToolPointer], zoom: f64, cancel: bool) {
            let t = Tool::of(tool).unwrap();
            self.draw.px.clock_ms = Some(self.now.get());
            // Putting a tool down lets what it held open land (the frame does that).
            if self.store.ui().tool != tool {
                self.store.set_ui(UiPatch { tool: Some(tool.to_string()), ..Default::default() });
                self.settle();
            }
            let (mut cx, draw) = self.cx(zoom);
            cx.store.set_ui_with(|ui| {
                ui.tool = tool.to_string();
                ui.zoom = zoom;
            });
            let swapped = crate::app::draw::old_order_for(cx.store, tool, false);
            draw.down(t, &ptrs[0], &mut cx);
            for p in &ptrs[1..ptrs.len() - 1] {
                draw.move_to(p, &mut cx);
            }
            if cancel {
                draw.cancel(&mut cx);
            } else {
                draw.up(ptrs.last().unwrap(), &mut cx);
            }
            if swapped {
                cx.store.set_ui_with(fl_doc::colour::swap_colours);
            }
            self.hints.append(&mut self.draw.hints);
            self.settle();
            self.now.set(self.now.get() + 1000.0);
        }

        /// The tool's own keys, as `onKey` takes them: Enter applies, Escape puts back, the arrows nudge.
        fn key(&mut self, key: &str, shift: bool) {
            self.store.set_ui(UiPatch { tool: Some("transform".into()), ..Default::default() });
            let step = if shift { 10.0 } else { 1.0 };
            let (mut cx, draw) = self.cx(1.0);
            match key {
                "Enter" => drop(draw.xf_enter(&mut cx)),
                "Escape" => drop(draw.xf_escape()),
                "ArrowLeft" => drop(draw.xf_nudge(-step, 0.0, &mut cx)),
                "ArrowRight" => drop(draw.xf_nudge(step, 0.0, &mut cx)),
                "ArrowUp" => drop(draw.xf_nudge(0.0, -step, &mut cx)),
                "ArrowDown" => drop(draw.xf_nudge(0.0, step, &mut cx)),
                _ => {}
            }
            self.hints.append(&mut self.draw.hints);
            self.settle();
        }

        fn command(&mut self, id: &str) {
            let cmd = match id {
                "transform.apply" => ToolCmd::Xform(XCmd::Apply),
                "transform.putBack" => ToolCmd::Xform(XCmd::PutBack),
                "transform.pivotMiddle" => {
                    // The command picks the tool first.
                    self.store.set_ui(UiPatch { tool: Some("transform".into()), ..Default::default() });
                    ToolCmd::Xform(XCmd::PivotMiddle)
                }
                // Undo while a transform is open puts it back first.
                "edit.undo" => {
                    if self.draw.xf_dirty() {
                        ToolCmd::Xform(XCmd::PutBack)
                    } else {
                        self.store.undo();
                        self.settle();
                        return;
                    }
                }
                _ => crate::app::draw::commands::SELECTION.iter().find(|(c, _)| *c == id).unwrap_or_else(|| panic!("command {id}")).1.clone(),
            };
            self.draw.cmds.borrow_mut().push(cmd);
            self.settle();
        }

        /// What the generator's snapshot writes of a pixel layer: its cels with each drawing's block and the whole grid.
        fn pixels(&self) -> Value {
            let doc = self.store.doc();
            let layers = doc["layers"].as_array().unwrap();
            let active = self.store.ui().active_layer_id.clone();
            let layer = layers.iter().find(|l| Some(l["id"].as_str().unwrap().to_string()) == active).unwrap_or_else(|| layers.last().unwrap());
            let (gw, gh) = crate::app::draw::dab::pixel_grid(doc, layer);
            let cels: Vec<Value> = layer["cels"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    let d = &doc["drawings"][c["drawingId"].as_str().unwrap()];
                    let block = (d["kind"] == "pixel").then(|| {
                        let p = crate::app::draw::pixel::block_placed(d, &self.store.blobs);
                        let grid = crate::app::draw::pixel::fill::place_on_grid(&p, gw, gh);
                        (json!({"x": p.x, "y": p.y, "width": p.width, "height": p.height, "pixels": b64::encode(&p.pixels)}), (p.width > 0).then(|| b64::encode(&grid)))
                    });
                    json!({"start": c["start"], "length": c["length"], "block": block.as_ref().map(|b| b.0.clone()), "grid": block.and_then(|b| b.1)})
                })
                .collect();
            json!(cels)
        }
    }

    #[test]
    fn whole_sessions_end_in_todays_documents_and_pixels() {
        // The recorded answers predate `axes`: turned shapes stay upright here, as they were when these were recorded.
        fl_doc::shape_geom::remember_axes(false);
        let scenes = scenes();
        assert!(scenes.len() > 15, "{} scenes", scenes.len());
        for sc in &scenes {
            let name = sc["name"].as_str().unwrap();
            let n = std::rc::Rc::new(std::cell::Cell::new(0u64));
            let c = n.clone();
            set_uid_source(Some(Box::new(move |p| {
                c.set(c.get() + 1);
                format!("{p}{}", c.get())
            })));
            let mut run = Run::new(&sc["doc"]);
            for (i, a) in sc["actions"].as_array().unwrap().iter().enumerate() {
                let at = format!("{name} action {i} ({} {})", a["do"], a.get("tool").or(a.get("key")).or(a.get("id")).unwrap_or(&Value::Null));
                run.hints.clear();
                run.says.clear();
                match a["do"].as_str().unwrap() {
                    "stroke" | "cancel" => {
                        let ptrs: Vec<ToolPointer> = a["ptrs"].as_array().unwrap().iter().map(ptr).collect();
                        let zoom = a.get("zoom").and_then(Value::as_f64).unwrap_or(1.0);
                        run.stroke(a["tool"].as_str().unwrap(), &ptrs, zoom, a["do"] == "cancel");
                    }
                    "xkey" => run.key(a["key"].as_str().unwrap(), a["shift"].as_bool().unwrap_or(false)),
                    "leave" => {
                        let (mut cx, draw) = run.cx(1.0);
                        draw.xf_land(&mut cx);
                        run.hints.append(&mut run.draw.hints);
                        run.settle();
                    }
                    "ui" => {
                        let p = &a["patch"];
                        run.store.set_ui(UiPatch {
                            frame: p.get("frame").and_then(Value::as_f64),
                            tool: p.get("tool").and_then(Value::as_str).map(String::from),
                            selection: p.get("selection").and_then(Value::as_array).map(|sel| sel.iter().filter_map(|v| v.as_str().map(String::from)).collect()),
                            ..Default::default()
                        });
                        run.store.set_ui_with(|ui| {
                            if let Some(c) = p.get("color").and_then(Value::as_str) {
                                ui.color = c.to_string();
                            }
                            if let Some(c) = p.get("fillColor") {
                                ui.fill_color = c.as_str().map(String::from);
                            }
                            if let Some(b) = p.get("strokeOn").and_then(Value::as_bool) {
                                ui.stroke_on = b;
                            }
                        });
                        run.settle();
                    }
                    "view" => {
                        if let Some(b) = a["patch"].get("snap").and_then(Value::as_bool) {
                            run.draw.snap.snap = b;
                        }
                    }
                    "choice" => run.choices.set_choice(a["id"].as_str().unwrap(), a["value"].as_str()),
                    "camera" => {
                        let say = crate::app::draw::gestures::camera::add_camera(&mut run.store);
                        run.says.extend(say.map(|s| s.text));
                    }
                    "undo" => {
                        run.store.undo();
                        run.settle();
                    }
                    "redo" => {
                        run.store.redo();
                        run.settle();
                    }
                    "cmd" => run.command(a["id"].as_str().unwrap()),
                    other => panic!("{other}"),
                }
                let want = &sc["after"][i];
                if !want["doc"].is_null() {
                    close(&fl_format::packed::expanded_owned(run.store.doc()), &want["doc"], &format!("{at}: doc"));
                }
                if !want["pixels"].is_null() {
                    let (got, w) = (run.pixels(), &want["pixels"]);
                    let (gc, wc) = (got.as_array().unwrap(), w["cels"].as_array().unwrap());
                    assert_eq!(gc.len(), wc.len(), "{at}: cels");
                    for (k, (g, w)) in gc.iter().zip(wc).enumerate() {
                        assert_eq!((&g["start"], &g["length"]), (&w["start"], &w["length"]), "{at}: cel {k} span");
                        assert_eq!(g["block"].is_null(), w["block"].is_null(), "{at}: cel {k} has a drawing");
                        if !w["block"].is_null() {
                            let (gb, wb) = (&g["block"], &w["block"]);
                            assert_eq!((&gb["x"], &gb["y"], &gb["width"], &gb["height"]), (&wb["x"], &wb["y"], &wb["width"], &wb["height"]), "{at}: cel {k} block box");
                            if gb["pixels"] != wb["pixels"] {
                                // The answers were recorded on Linux. Another system's maths library can round a sine a hair
                                // differently and move a pixel or two on an edge, so there a sliver is let through.
                                let (g, w) = (b64::decode(gb["pixels"].as_str().unwrap()).unwrap(), b64::decode(wb["pixels"].as_str().unwrap()).unwrap());
                                let off = g.chunks(4).zip(w.chunks(4)).filter(|(a, b)| a != b).count();
                                let total = (w.len() / 4).max(1);
                                let allowed = if cfg!(target_os = "linux") { 0 } else { total / 100 };
                                assert!(g.len() == w.len() && off <= allowed, "{at}: cel {k} pixels differ ({off} of {total})");
                            }
                        }
                    }
                    let sel = run.draw.px.selection();
                    match (&sel, &w["selection"]) {
                        (None, Value::Null) => {}
                        (Some(m), ws) if !ws.is_null() => {
                            // Exact on Linux, where it was recorded; a sliver elsewhere, as for the pixels above.
                            let w = b64::decode(ws["bits"].as_str().unwrap()).unwrap();
                            let off = m.bits.iter().zip(&w).filter(|(a, b)| a != b).count();
                            let allowed = if cfg!(target_os = "linux") { 0 } else { w.len() / 100 };
                            assert!(m.bits.len() == w.len() && off <= allowed, "{at}: pixel selection ({off} of {} differ)", w.len());
                        }
                        (g, ws) => panic!("{at}: pixel selection {:?} but wanted {ws}", g.as_ref().map(fl_pixel::mask::mask_count)),
                    }
                    assert_eq!(run.draw.px.is_floating(), w["floating"].as_bool().unwrap(), "{at}: lifted");
                }
                let (done, undone) = run.store.history_list();
                let labels = |v: &[fl_doc::store::HistoryStep]| v.iter().map(|s| s.label.clone()).collect::<Vec<_>>();
                assert_eq!(json!(labels(&done)), want["done"], "{at}: the steps done");
                assert_eq!(json!(labels(&undone)), want["undone"], "{at}: the steps undone");
                assert_eq!(run.store.can_undo(), want["canUndo"], "{at}");
                assert_eq!(run.store.can_redo(), want["canRedo"], "{at}");
                assert_eq!(json!(run.hints), want["hints"], "{at}: what the tool said");
                assert_eq!(json!(run.says), want["says"], "{at}: what the commands said");
                assert_eq!(json!(run.store.ui().selection), want["selection"], "{at}: selection");
                assert_eq!(run.store.ui().frame, want["frame"].as_f64().unwrap(), "{at}: frame");
                assert_eq!(run.draw.xf_dirty(), want["open"].as_bool().unwrap(), "{at}: something open");
            }
            set_uid_source(None);
        }
    }
}

fn skew_frame() -> Frame {
    frame_of(Rect { x: 100.0, y: 200.0, w: 80.0, h: 40.0 })
}

#[test]
fn a_skew_that_has_not_moved_changes_nothing_wherever_the_edge_was_pressed() {
    let f = skew_frame();
    // The top edge is grabbable along its length: far left, the middle, far right.
    for x in [105.0, 140.0, 175.0] {
        for h in Handle::EDGES {
            let start = match h {
                Handle::N => (x, 200.0),
                Handle::S => (x, 240.0),
                Handle::W => (100.0, 200.0 + (x - 100.0) / 2.0),
                _ => (180.0, 200.0 + (x - 100.0) / 2.0),
            };
            assert_eq!(skew_box(&f, h, start, start, false, false), f.m, "{h:?} pressed at {start:?}");
        }
    }
}

#[test]
fn a_skew_follows_how_far_the_pointer_moved_not_where_it_is() {
    let f = skew_frame();
    // Press the top edge well off its middle (x 110, middle is 140), drag 20 to the right.
    let m = skew_box(&f, Handle::N, (110.0, 201.0), (130.0, 201.0), false, false);
    // Bottom edge is the anchor and stays put; the top edge shifts by exactly the 20 moved.
    let bottom = apply(&m, 140.0, 240.0);
    let top = apply(&m, 140.0, 200.0);
    near(bottom.0, 140.0, "bottom x");
    near(bottom.1, 240.0, "bottom y");
    near(top.0, 160.0, "top x");
    near(top.1, 200.0, "top y");
    // The same move pressed on the middle gives the same skew.
    let m2 = skew_box(&f, Handle::N, (140.0, 200.0), (160.0, 200.0), false, false);
    for i in 0..6 {
        near(m[i], m2[i], "same skew");
    }
}

#[test]
fn skewing_a_side_edge_slides_it_up_and_down_and_the_pivot_stays_with_the_box() {
    let f = skew_frame();
    let m = skew_box(&f, Handle::E, (178.0, 210.0), (178.0, 230.0), false, false);
    let west = apply(&m, 100.0, 220.0);
    let east = apply(&m, 180.0, 220.0);
    near(west.1, 220.0, "west edge stays");
    near(east.1, 240.0, "east edge slid by 20");
    // The rotation point is kept in the box's own coordinates and the frame's pivot is not touched by a skew.
    assert_eq!(f.pivot, (140.0, 220.0));
}

#[test]
fn skewing_about_the_pivot_with_alt_keeps_the_pivot_still() {
    let mut f = skew_frame();
    f.pivot = (120.0, 210.0);
    let m = skew_box(&f, Handle::N, (140.0, 200.0), (170.0, 200.0), true, false);
    let p = apply(&m, 120.0, 210.0);
    near(p.0, 120.0, "pivot x");
    near(p.1, 210.0, "pivot y");
}

// ---------------------------------------------------------------- a box that lies along a turned item

/// A box 120 by 40 that sits turned 30 degrees about its top left, at (300, 200): what the frame of one turned item looks like.
fn turned_frame() -> (Frame, f64, f64) {
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let base: Matrix = [c, s, -s, c, 300.0, 200.0];
    (frame_turned(Rect { x: 0.0, y: 0.0, w: 120.0, h: 40.0 }, base), c, s)
}

#[test]
fn a_turned_frames_corners_and_knob_lie_along_its_own_sides() {
    let (f, c, s) = turned_frame();
    let q = corners(&f);
    near(q[0].0, 300.0, "nw x");
    near(q[0].1, 200.0, "nw y");
    near(q[1].0, 300.0 + 120.0 * c, "ne x");
    near(q[1].1, 200.0 + 120.0 * s, "ne y");
    // The knob is out past the middle of the top side, along the way that side faces (up and to the right of a clockwise turn).
    let (stem, knob) = rotate_knob(&f, 1.0);
    near(stem.0, 300.0 + 60.0 * c, "stem x");
    near(knob.0 - stem.0, s * 28.0, "knob out along the box's up, x");
    near(knob.1 - stem.1, -c * 28.0, "knob out along the box's up, y");
    let r = readout(&f);
    near(r.turn, 30.0, "turn");
    near(r.w, 120.0, "width");
    near(r.h, 40.0, "height");
}

#[test]
fn stretching_from_a_turned_edge_resizes_along_the_items_own_axis() {
    let (f, c, s) = turned_frame();
    let east = place(&f, (120.0, 20.0));
    // Drag the east handle 30 further along the box's own x: the width grows to 150, the height stays, the west side stays put.
    let to = (east.0 + 30.0 * c, east.1 + 30.0 * s);
    let m = stretch_box(&f, Handle::E, to, false, false);
    let moved = Frame { m, ..f };
    let q = corners(&moved);
    near(q[0].0, 300.0, "west stays x");
    near(q[0].1, 200.0, "west stays y");
    let side = |a: Pt, b: Pt| (b.0 - a.0).hypot(b.1 - a.1);
    near(side(q[0], q[1]), 150.0, "width");
    near(side(q[1], q[2]), 40.0, "height");
    near(readout(&moved).turn, 30.0, "still at 30");
    // The change itself is only the stretch, carried to the page: it is what lands on the item (not the whole placement).
    let on_item = apply(&m, q[0].0, q[0].1);
    near(on_item.0, q[0].0, "the fixed side is fixed in the change too");
    // Dragging across the box's own y does nothing to an east handle.
    let same = stretch_box(&f, Handle::E, (east.0 - 20.0 * s, east.1 + 20.0 * c), false, false);
    near(side(corners(&Frame { m: same, ..f })[0], corners(&Frame { m: same, ..f })[1]), 120.0, "width unchanged by a sideways pull");
}

#[test]
fn a_corner_stretch_of_a_turned_box_keeps_its_angle_and_shift_keeps_the_proportions() {
    let (f, c, s) = turned_frame();
    let se = place(&f, (120.0, 40.0));
    let to = (se.0 + 120.0 * c, se.1 + 120.0 * s);
    let m = stretch_box(&f, Handle::Se, to, true, false);
    let r = readout(&Frame { m, ..f });
    near(r.w, 240.0, "twice as wide");
    near(r.h, 80.0, "twice as tall");
    near(r.turn, 30.0, "same angle");
    near(r.slant, 0.0, "no slant added");
}

#[test]
fn skewing_a_turned_box_slides_along_its_own_side_and_keeps_its_angle() {
    let (f, c, s) = turned_frame();
    let top = place(&f, (60.0, 0.0));
    // Slide the top side 20 along its own direction.
    let m = skew_box(&f, Handle::N, top, (top.0 + 20.0 * c, top.1 + 20.0 * s), false, false);
    let moved = Frame { m, ..f };
    let r = readout(&moved);
    near(r.turn, 30.0, "angle kept");
    assert!(r.slant.abs() > 1.0, "a slant was made: {r:?}");
    // The bottom side did not move.
    let (sw, se) = (place(&moved, (0.0, 40.0)), place(&moved, (120.0, 40.0)));
    let (osw, ose) = (place(&f, (0.0, 40.0)), place(&f, (120.0, 40.0)));
    near(sw.0, osw.0, "sw x");
    near(se.1, ose.1, "se y");
}

#[test]
fn turning_a_turned_box_snaps_its_own_angle_and_a_move_keeps_its_shape() {
    let (f, c, s) = turned_frame();
    let centre = pivot_point(&f);
    let start = angle_from_pivot(&f, (centre.0 + 100.0, centre.1));
    // A pointer turn of 5 degrees with snapping lands the box back on 30, not 35.
    let to = (centre.0 + 100.0 * 5f64.to_radians().cos(), centre.1 + 100.0 * 5f64.to_radians().sin());
    let m = turn_box(&f, start, to, true);
    near(readout(&Frame { m, ..f }).turn, 30.0, "5 degrees snaps back to 30");
    let to = (centre.0 + 100.0 * 20f64.to_radians().cos(), centre.1 + 100.0 * 20f64.to_radians().sin());
    let m = turn_box(&f, start, to, true);
    near(readout(&Frame { m, ..f }).turn, 45.0, "a 20 degree pull lands on 45");
    // Moving carries the box without touching its angle.
    let moved = Frame { m: move_box(&f, 40.0, -10.0), ..f };
    near(readout(&moved).turn, 30.0, "angle");
    near(corners(&moved)[0].0, 340.0, "x");
    let _ = (c, s);
}
