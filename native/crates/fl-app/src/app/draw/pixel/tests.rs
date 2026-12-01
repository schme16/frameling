//! The pixel tools held to what today's TypeScript does (`native/goldens/pixel/scenes.json.gz`, written by `test/native/pixel.gen.test.ts`):
//! the pixels after every action, and what Undo and Redo hold.

use super::*;
use crate::app::files::b64;
use fl_doc::choices::Choices;
use fl_doc::doc::set_uid_source;
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use fl_pen::settings::PenSettings;
use fl_pixel::dither::DitherPattern;
use fl_pixel::ink::Symmetry;
use fl_pixel::px::BrushShape;
use serde_json::{json, Value};
use std::io::Read;

fn scenes() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixel/scenes.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/pixel.gen.test.ts)", path.display()));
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

fn choices() -> Choices {
    let (_, defs) = crate::app::shell::data::load_catalogue();
    let c = Choices::new(Owners::new(), None);
    for d in defs {
        c.register_choice(d);
    }
    c
}

pub(super) struct Run {
    pub store: Store,
    pub draw: Draw,
    pub choices: Choices,
    pub pen: PenSettings,
    now: std::rc::Rc<std::cell::Cell<f64>>,
    pub hints: Vec<String>,
}

impl Run {
    pub fn new(doc: &Value) -> Run {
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
        Run { store, draw, choices: choices(), pen: PenSettings::default(), now, hints: Vec::new() }
    }

    pub fn settle(&mut self) {
        let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
        self.draw.frame(&mut cx);
        self.hints.append(&mut self.draw.hints);
    }

    pub fn stroke(&mut self, tool: &str, ptrs: &[ToolPointer], cancel: bool) {
        let t = Tool::of(tool).unwrap();
        self.draw.px.clock_ms = Some(self.now.get());
        let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
        cx.store.set_ui_with(|ui| {
            ui.tool = tool.to_string();
            ui.zoom = 1.0;
        });
        self.draw.down(t, &ptrs[0], &mut cx);
        for p in &ptrs[1..ptrs.len() - 1] {
            self.draw.move_to(p, &mut cx);
        }
        if cancel {
            self.draw.cancel(&mut cx);
        } else {
            self.draw.up(ptrs.last().unwrap(), &mut cx);
        }
        self.hints.append(&mut self.draw.hints);
        self.settle();
        self.now.set(self.now.get() + 1000.0);
    }

    pub fn command(&mut self, id: &str) {
        use crate::app::draw::clip::ToolCmd;
        let cmd = match id {
            "pixel.flipH" => ToolCmd::Flip { horizontal: true },
            "pixel.flipV" => ToolCmd::Flip { horizontal: false },
            "select.invert" => ToolCmd::Invert,
            _ => crate::app::draw::commands::SELECTION.iter().find(|(c, _)| *c == id).unwrap_or_else(|| panic!("command {id}")).1.clone(),
        };
        self.draw.cmds.borrow_mut().push(cmd);
        self.settle();
    }

    /// What `snapshot` writes in the generator: the active layer's cels with each drawing's block and the whole grid.
    pub fn cels(&self) -> Value {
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
                    let p = block_placed(d, &self.store.blobs);
                    let grid = fill::place_on_grid(&p, gw, gh);
                    (json!({"x": p.x, "y": p.y, "width": p.width, "height": p.height, "pixels": b64::encode(&p.pixels)}), (p.width > 0).then(|| b64::encode(&grid)))
                });
                json!({"start": c["start"], "length": c["length"], "block": block.as_ref().map(|b| b.0.clone()), "grid": block.and_then(|b| b.1)})
            })
            .collect();
        json!(cels)
    }
}

fn labels(v: &[fl_doc::store::HistoryStep]) -> Vec<String> {
    v.iter().map(|s| s.label.clone()).collect()
}

pub(super) fn apply_settings(draw: &mut Draw, a: &Value) {
    let p = &a["patch"];
    let n = |k: &str| p.get(k).and_then(Value::as_f64);
    let t = |k: &str| p.get(k).and_then(Value::as_str);
    let o = &mut draw.px.opts;
    match a["do"].as_str().unwrap() {
        "toolSettings" => {
            if let Some(v) = n("pixelBrushSize") {
                o.brush_size = v;
            }
            if let Some(v) = t("pixelBrushShape") {
                o.brush_shape = BrushShape::of(v);
            }
            if let Some(v) = p.get("pixelPerfect").and_then(Value::as_bool) {
                o.perfect = v;
            }
            if let Some(v) = n("eraserPixelSize") {
                o.eraser_size = v;
            }
        }
        _ => {
            if let Some(v) = t("symmetry") {
                o.symmetry = Symmetry::of(v);
            }
            if p.get("axisX").is_some() {
                o.axis_x = n("axisX");
            }
            if p.get("axisY").is_some() {
                o.axis_y = n("axisY");
            }
            if let Some(v) = p.get("shadeLighter").and_then(Value::as_bool) {
                o.shade_lighter = v;
            }
            if let Some(v) = t("ditherPattern") {
                o.dither_pattern = DitherPattern::of(v).unwrap();
            }
            if let Some(v) = n("ditherSize") {
                o.dither_size = v;
            }
            if let Some(v) = n("spraySize") {
                o.spray_size = v;
            }
            if let Some(v) = p.get("shapeFilled").and_then(Value::as_bool) {
                o.shape_filled = v;
            }
        }
    }
}

#[test]
fn the_pixel_tools_make_the_same_pixels_and_steps_as_todays() {
    let scenes = scenes();
    assert!(scenes.len() > 20);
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
            let at = format!("{name} action {i} ({})", a["do"]);
            run.hints.clear();
            match a["do"].as_str().unwrap() {
                "stroke" | "cancel" => {
                    let ptrs: Vec<ToolPointer> = a["ptrs"].as_array().unwrap().iter().map(ptr).collect();
                    run.stroke(a["tool"].as_str().unwrap(), &ptrs, a["do"] == "cancel");
                }
                "cmd" => run.command(a["id"].as_str().unwrap()),
                "ui" => {
                    let p = &a["patch"];
                    run.store.set_ui(fl_doc::store::UiPatch { frame: p.get("frame").and_then(Value::as_f64), tool: p.get("tool").and_then(Value::as_str).map(String::from), ..Default::default() });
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
                "toolSettings" | "pixelSettings" => apply_settings(&mut run.draw, a),
                "fillOptions" => {
                    let p = &a["patch"];
                    if let Some(b) = p.get("allOfColour").and_then(Value::as_bool) {
                        run.draw.fill.all_of_colour = b;
                    }
                    if let Some(v) = p.get("tolerance").and_then(Value::as_f64) {
                        run.draw.fill.tolerance = v;
                    }
                }
                "choice" => run.choices.set_choice(a["id"].as_str().unwrap(), a["value"].as_str()),
                "undo" => {
                    run.store.undo();
                    run.settle();
                }
                "redo" => {
                    run.store.redo();
                    run.settle();
                }
                other => panic!("{other}"),
            }
            let want = &sc["after"][i];
            if std::env::var("PIXEL_DEBUG").is_ok_and(|v| name.starts_with(&v)) {
                eprintln!("{at}: got {}\n     want {}", run.cels(), want["cels"]);
            }
            let got = run.cels();
            let (gc, wc) = (got.as_array().unwrap(), want["cels"].as_array().unwrap());
            assert_eq!(gc.len(), wc.len(), "{at}: cels");
            for (k, (g, w)) in gc.iter().zip(wc).enumerate() {
                assert_eq!((&g["start"], &g["length"]), (&w["start"], &w["length"]), "{at}: cel {k} span");
                assert_eq!(g["block"].is_null(), w["block"].is_null(), "{at}: cel {k} has a drawing");
                if !w["block"].is_null() {
                    let (gb, wb) = (&g["block"], &w["block"]);
                    assert_eq!((&gb["x"], &gb["y"], &gb["width"], &gb["height"]), (&wb["x"], &wb["y"], &wb["width"], &wb["height"]), "{at}: cel {k} block box");
                    assert!(gb["pixels"] == wb["pixels"], "{at}: cel {k} pixels differ");
                }
            }
            let (done, undone) = run.store.history_list();
            assert_eq!(json!(labels(&done)), want["done"], "{at}: the steps done");
            assert_eq!(json!(labels(&undone)), want["undone"], "{at}: the steps undone");
            assert_eq!(run.store.can_undo(), want["canUndo"], "{at}");
            assert_eq!(run.store.can_redo(), want["canRedo"], "{at}");
            assert_eq!(json!(run.hints), want["hints"], "{at}: what the tool said");
            assert_eq!(run.store.ui().frame, want["frame"].as_f64().unwrap(), "{at}: frame");
            // The selection, and whether pixels are lifted.
            let sel = run.draw.px.selection();
            match (&sel, &want["selection"]) {
                (None, Value::Null) => {}
                (Some(m), w) if !w.is_null() => assert_eq!(b64::encode(&m.bits), w["bits"].as_str().unwrap(), "{at}: selection"),
                (g, w) => panic!("{at}: selection {:?} but wanted {w}", g.as_ref().map(|m| fl_pixel::mask::mask_count(m))),
            }
            assert_eq!(run.draw.px.is_floating(), want["floating"].as_bool().unwrap(), "{at}: lifted");
        }
        set_uid_source(None);
    }
}

fn first_pixel_scene() -> Value {
    scenes().into_iter().find(|s| s["doc"]["layers"].as_array().is_some_and(|l| l.iter().any(|x| x["kind"] == "pixel"))).expect("a scene with a pixel layer")
}

#[test]
fn typing_on_a_pixel_layer_floats_the_words_then_paints_them_in_one_step() {
    use crate::app::draw::pixel_text;
    use fl_text::pixel::{layout_pixel_text, DEFAULT_PIXEL_TEXT};
    let sc = first_pixel_scene();
    let mut run = Run::new(&sc["doc"]);
    let layer = sc["doc"]["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "pixel").unwrap().clone();
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(layer["id"].as_str().unwrap().to_string())), tool: Some("text".into()), ..Default::default() });
    run.store.set_ui_with(|ui| ui.color = "#ff0000".into());
    let ps = layer["pixelSize"].as_f64().unwrap_or(1.0).max(1.0);
    let at = |x: f64, y: f64| ToolPointer { x: x * ps + 0.5, y: y * ps + 0.5, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None };
    let before = run.store.history_steps();
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.down(Tool::Text, &at(3.0, 4.0), &mut cx);
        run.draw.up(&at(3.0, 4.0), &mut cx);
    }
    assert!(run.draw.text.pixel.is_some(), "a click starts floating words");
    let ctx = egui::Context::default();
    let feed = |run: &mut Run, events: Vec<egui::Event>| {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.text_events(&events, &ctx, &mut cx);
        run.settle();
    };
    feed(&mut run, vec![egui::Event::Text("Hi".into())]);
    assert_eq!(run.store.history_steps(), before, "floating words are not in the drawing yet");
    feed(&mut run, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: Some(egui::Key::Escape), pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
    assert!(run.draw.text.pixel.is_none());
    assert_eq!(run.store.undo_label(), Some("Type pixel text"));
    // Every pixel of H and i the font draws is red in the layer, at the cell clicked.
    let cels = run.cels();
    let grid = b64::decode(cels.as_array().unwrap().iter().rev().find_map(|c| c["grid"].as_str()).expect("a grid")).unwrap();
    let doc = run.store.doc();
    let (gw, _) = crate::app::draw::dab::pixel_grid(doc, &layer);
    let l = layout_pixel_text("Hi", &DEFAULT_PIXEL_TEXT);
    let mut painted = 0;
    for r in &l.rects {
        for x in 0..r.w {
            let (cx, cy) = (3 + r.x + x, 4 + r.y);
            let o = (cy as usize * gw + cx as usize) * 4;
            assert_eq!(&grid[o..o + 4], &[255, 0, 0, 255], "cell {cx},{cy}");
            painted += 1;
        }
    }
    assert!(painted > 8);
    let _ = pixel_text::style();
}
