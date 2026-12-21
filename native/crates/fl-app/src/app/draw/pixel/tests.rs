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
    /// The recorded sessions were made with the old order of the colour boxes for shapes and the bucket: swap round those tools.
    pub old_order: bool,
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
        // Today's goldens put an even brush's pointer pixel in its upper left; the app's own default is the lower right.
        draw.px.opts.even_anchor = fl_pixel::px::EvenAnchor::UpperLeft;
        Run { store, draw, choices: choices(), pen: PenSettings::default(), now, hints: Vec::new(), old_order: true }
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
        let swapped = self.old_order && crate::app::draw::old_order_for(cx.store, tool, self.draw.px.opts.paint_wells);
        self.draw.down(t, &ptrs[0], &mut cx);
        for p in &ptrs[1..ptrs.len() - 1] {
            self.draw.move_to(p, &mut cx);
        }
        if cancel {
            self.draw.cancel(&mut cx);
        } else {
            self.draw.up(ptrs.last().unwrap(), &mut cx);
        }
        if swapped {
            cx.store.set_ui_with(fl_doc::colour::swap_colours);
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
            if let Some(v) = t("gradientDither") {
                o.gradient_dither = fl_pixel::dither::GradientDither::of(v).unwrap();
            }
            if let Some(v) = t("gradientColours") {
                o.gradient_colours = v.to_string();
            }
            if let Some(v) = t("gradientShape") {
                o.gradient_shape = v.to_string();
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
                "tile" => run.draw.px.opts.tile_mode = a["on"].as_bool().unwrap(),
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

#[test]
fn the_brush_size_follows_a_zoomed_camera() {
    let doc = json!({
        "width": 100, "height": 100, "length": 10,
        "layers": [
            {"id": "p", "kind": "pixel", "pixelSize": 1, "visible": true, "cels": []},
            {"id": "c", "kind": "camera", "visible": true, "cels": [{"id": "k1", "start": 0, "length": 10, "drawingId": "kd"}]},
        ],
        "drawings": {"kd": {"id": "kd", "kind": "camera", "view": {"x": 50, "y": 50, "zoom": 2, "rotation": 0}}},
    });
    assert_eq!(camera_size_factor(&doc, 0.0, Some("p"), false), 1.0, "not looking through the camera");
    let through = camera_size_factor(&doc, 0.0, Some("p"), true);
    assert!((through - 0.5).abs() < 1e-9, "a camera at 2x makes a size of 10 come out as 5 on the stage: {through}");
    assert!((camera_size_factor(&doc, 3.0, None, true) - 0.5).abs() < 1e-9);
    let mut hidden = doc.clone();
    hidden["layers"][1]["visible"] = json!(false);
    assert_eq!(camera_size_factor(&hidden, 0.0, Some("p"), true), 1.0, "a hidden camera does nothing");
    assert_eq!(fl_pixel::px::pixel_size_through_camera(10.0, through), 5);
}

#[test]
fn a_block_built_whole_says_which_rectangles_changed() {
    use crate::app::draw::dab::session::{diff_rects, Block, Placed};
    let (w, h) = (200usize, 70usize);
    let old = Block { x: 3, y: 4, width: w, height: h, pixels: std::sync::Arc::new(vec![0u8; w * h * 4]) };
    let mut new = Placed { x: 3, y: 4, width: w, height: h, pixels: vec![0u8; w * h * 4], changed: None };
    assert_eq!(diff_rects(&old, &new), Some(vec![]), "nothing differs");
    for (x, y) in [(5usize, 6usize), (9, 8), (150, 66)] {
        new.pixels[(y * w + x) * 4 + 3] = 255;
    }
    assert_eq!(diff_rects(&old, &new), Some(vec![[5, 6, 10, 9], [150, 66, 151, 67]]), "one box in each 64 pixel cell that changed");
    new.width = 199;
    assert_eq!(diff_rects(&old, &new), None, "a block of another size is sent whole");
}

#[test]
fn the_bucket_and_the_gradient_land_blocks_that_say_what_changed() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 64, "height": 64, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    run.old_order = false;
    run.store.set_ui_with(|ui| {
        ui.color = "#ffc94a".into();
        ui.stroke_on = false;
        ui.fill_color = Some("#102030".into());
    });
    // A rectangle outline (colour B, with colour A none) gives the drawing something; its blob is the one the next blocks should grow from.
    run.stroke("rect", &[mk(4.5, 4.5, 0.0), mk(30.5, 30.5, 8.0), mk(30.5, 30.5, 12.0)], false);
    let links = |r: &Run| r.store.blobs.links().0.len();
    let before = links(&run);
    run.store.set_ui_with(|ui| ui.stroke_on = true);
    run.stroke("fill", &[mk(10.5, 10.5, 0.0), mk(10.5, 10.5, 4.0)], false);
    assert!(links(&run) > before, "the bucket's block is linked to the one it replaces");
    // The first gradient covers the whole grid, so the block grows and goes whole; the second one has the same box to compare with.
    run.store.set_ui_with(|ui| ui.fill_color = Some("#ffffff".into()));
    run.stroke("gradient", &[mk(0.5, 0.5, 0.0), mk(20.5, 5.5, 8.0), mk(40.5, 10.5, 12.0)], false);
    let before = links(&run);
    run.stroke("gradient", &[mk(0.5, 0.5, 0.0), mk(20.5, 5.5, 8.0), mk(30.5, 40.5, 12.0)], false);
    assert!(links(&run) > before, "the gradient's block is linked too");
}

#[test]
fn lines_from_all_layers_wall_the_bucket_in() {
    // A vector layer with a ring of line art (four thin bars), a pixel layer under the bucket.
    let bar = |id: &str, (x0, y0, x1, y1): (f64, f64, f64, f64)| json!({ "id": id, "type": "path", "paths": [{ "closed": true, "points": [{ "x": x0, "y": y0 }, { "x": x1, "y": y0 }, { "x": x1, "y": y1 }, { "x": x0, "y": y1 }] }], "fill": "#000000", "opacity": 1 });
    let shapes = [bar("a", (8.0, 8.0, 40.0, 11.0)), bar("b", (8.0, 37.0, 40.0, 40.0)), bar("c", (8.0, 8.0, 11.0, 40.0)), bar("d", (37.0, 8.0, 40.0, 40.0))];
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 64, "height": 64, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [
            {"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []},
            {"id": "l2", "name": "Lines", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 4, "drawingId": "d1"}]},
        ],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    let layer = doc["layers"][0].clone();
    let w = fill::walls_for(run.store.doc(), &run.store.blobs, &layer, 0.0).expect("the lines are walls");
    assert_eq!(w.len(), 64 * 64);
    assert_eq!((w[9 * 64 + 20], w[24 * 64 + 24], w[50 * 64 + 50]), (1, 0, 0), "on a line, inside the ring, outside it");
    let mut empty = doc.clone();
    empty["layers"][1]["visible"] = json!(false);
    assert!(fill::walls_for(&empty, &run.store.blobs, &layer, 0.0).is_none(), "no other layer, no walls");
    // The bucket inside the ring stays inside it; on the line it says so.
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    run.store.set_ui_with(|ui| ui.active_layer_id = Some("l1".into()));
    run.draw.fill.all_layers = true;
    run.stroke("fill", &[mk(24.5, 24.5, 0.0), mk(24.5, 24.5, 4.0)], false);
    let cels = run.cels();
    let grid = base64_grid(&cels[0]["grid"]);
    assert_eq!((grid[(24 * 64 + 24) * 4 + 3], grid[(50 * 64 + 50) * 4 + 3]), (255, 0), "filled inside the ring only");
    run.hints.clear();
    run.stroke("fill", &[mk(20.5, 9.5, 0.0), mk(20.5, 9.5, 4.0)], false);
    assert_eq!(run.hints, vec![crate::app::draw::bucket::ON_LINE.to_string()]);
}

fn base64_grid(v: &Value) -> Vec<u8> {
    crate::app::files::b64::decode(v.as_str().unwrap()).unwrap()
}

#[test]
fn grow_shrink_and_feather_work_on_the_pixel_selection() {
    use crate::app::edit::cmds::{EdgeWay, EditCmd};
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    run.stroke("pixel-select", &[mk(10.5, 10.5, 0.0), mk(20.5, 20.5, 8.0), mk(20.5, 20.5, 12.0)], false);
    let count = |r: &Run| fl_pixel::mask::mask_count(&r.draw.px.selection().unwrap());
    assert_eq!(count(&run), 121);
    let edge = |run: &mut Run, way, px| {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.run_cmd(crate::app::draw::clip::ToolCmd::Edit(EditCmd::Edge { way, px }), &mut cx);
    };
    edge(&mut run, EdgeWay::Grow, 2.0);
    assert!(count(&run) > 121 && count(&run) < 17 * 17 + 1, "a box grows into a rounded box: {}", count(&run));
    edge(&mut run, EdgeWay::Shrink, 2.0);
    assert!(count(&run) >= 121 - 20, "and back");
    edge(&mut run, EdgeWay::Feather, 4.0);
    assert!(run.draw.px.selection().unwrap().soft.is_some(), "the edge is soft");
    edge(&mut run, EdgeWay::Shrink, 50.0);
    assert!(run.draw.says.iter().any(|m| m.starts_with("Shrinking by 50")), "{:?}", run.draw.says);
}

fn first_pixel_scene() -> Value {
    scenes().into_iter().find(|s| s["doc"]["layers"].as_array().is_some_and(|l| l.iter().any(|x| x["kind"] == "pixel"))).expect("a scene with a pixel layer")
}

#[test]
fn pixel_text_is_kept_as_words_typed_into_again_then_turned_into_pixels() {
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
    let lid = layer["id"].as_str().unwrap().to_string();
    let kept = |run: &Run| {
        let ui = run.store.ui();
        crate::app::draw::edit::active_drawing_plain(run.store.doc(), Some(lid.as_str()), ui.frame).map(fl_text::pixel::kept_texts).unwrap_or_default()
    };
    let k = kept(&run);
    assert_eq!(k.len(), 1, "the words are kept on the drawing as words");
    assert_eq!((k[0].text.as_str(), k[0].x, k[0].y, k[0].color.as_str()), ("Hi", 3, 4, "#ff0000"));
    // A click on them opens them for typing again, with the caret where the click was.
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.down(Tool::Text, &at(5.0, 6.0), &mut cx);
        run.draw.up(&at(5.0, 6.0), &mut cx);
    }
    assert!(run.draw.text.pixel.as_ref().is_some_and(|s| s.editing.is_some() && s.text == "Hi"), "a click on kept words opens them");
    assert!(matches!(run.draw.live_with(&run.store, &|_| true), Some(crate::app::draw::Live::TextOut { .. })), "the page is drawn without them while they are typed");
    feed(&mut run, vec![egui::Event::Key { key: egui::Key::End, physical_key: Some(egui::Key::End), pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }, egui::Event::Text("!".into())]);
    feed(&mut run, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: Some(egui::Key::Escape), pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
    assert_eq!(run.store.undo_label(), Some("Change pixel text"));
    assert_eq!(kept(&run).iter().map(|k| k.text.clone()).collect::<Vec<_>>(), vec!["Hi!".to_string()], "the same words, changed, not a second copy");
    run.store.undo();
    run.settle();
    assert_eq!(kept(&run)[0].text, "Hi", "one undo takes the change back");
    // Turn into pixels paints them in and they stop being words.
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.pixel_text_bake(&mut cx);
    }
    run.settle();
    assert_eq!(run.store.undo_label(), Some("Turn pixel text into pixels"));
    assert!(kept(&run).is_empty());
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

fn blank_pixel_doc() -> Value {
    json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []})
}

fn at(x: f64, y: f64, t: f64) -> ToolPointer {
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None }
}

#[test]
fn a_pixel_selection_is_saved_by_name_and_brought_back() {
    use crate::app::edit::saved::{saved_list, How};
    let mut run = Run::new(&blank_pixel_doc());
    run.stroke("pixel-select", &[at(10.5, 10.5, 0.0), at(20.5, 20.5, 8.0), at(20.5, 20.5, 12.0)], false);
    let count = |r: &Run| r.draw.px.selection().map_or(0, |m| fl_pixel::mask::mask_count(&m));
    assert_eq!(count(&run), 121);
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.save_pixel_selection(&mut cx, "  Roof  tiles ");
    }
    let list = saved_list(run.store.doc());
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["kind"], "pixels");
    assert_eq!(list[0]["name"], "Roof tiles");
    assert_eq!(run.store.undo_label(), Some("Save selection"));
    let id = list[0]["id"].as_str().unwrap().to_string();
    // A second one of the same name is told apart; the box is let go and comes back as it was.
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.save_pixel_selection(&mut cx, "Roof tiles");
        run.draw.set_pixel_selection(None, &mut cx);
    }
    assert_eq!(saved_list(run.store.doc())[1]["name"], "Roof tiles 2");
    assert_eq!(count(&run), 0);
    let load = |run: &mut Run, how| {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.load_pixel_selection(&mut cx, &id, how);
    };
    load(&mut run, How::Replace);
    assert_eq!(count(&run), 121);
    load(&mut run, How::Subtract);
    assert_eq!(count(&run), 0, "taking it from itself leaves nothing");
    assert!(run.draw.says.iter().any(|m| m == "Nothing is left selected."), "{:?}", run.draw.says);
    // With nothing selected there is nothing to keep.
    run.draw.says.clear();
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.save_pixel_selection(&mut cx, "");
    }
    assert!(run.draw.says.iter().any(|m| m.starts_with("Select something first")), "{:?}", run.draw.says);
}

#[test]
fn the_magnetic_lasso_clings_to_the_edge_of_what_is_drawn() {
    // A solid box of pixels, drawn straight into the document, then traced roughly by clicks a little way outside it.
    let mut run = Run::new(&blank_pixel_doc());
    run.stroke("pixel-select", &[at(10.5, 10.5, 0.0), at(19.5, 17.5, 8.0), at(19.5, 17.5, 12.0)], false);
    {
        // Fill the selection with colour by painting a big brush stroke inside it (painting stays inside the selection).
        run.store.set_ui_with(|ui| ui.color = "#cc3333".into());
        run.stroke("pixel-brush", &[at(4.5, 14.5, 0.0), at(16.5, 14.5, 8.0), at(26.5, 14.5, 16.0), at(26.5, 14.5, 20.0)], false);
    }
    run.draw.px.sel = None;
    run.stroke("pixel-select-magnetic", &[at(8.2, 8.3, 0.0), at(8.2, 8.3, 4.0)], false);
    for (x, y) in [(20.8, 8.4), (20.7, 19.7)] {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.down(Tool::of("pixel-select-magnetic").unwrap(), &at(x, y, 0.0), &mut cx);
    }
    let on_edge = |p: &(f64, f64)| p.0.fract() == 0.0 && p.1.fract() == 0.0;
    let pts = match run.draw.px.sg.as_ref() {
        Some(super::select::Gesture::Lasso { pts, mag: Some(_), .. }) => pts.clone(),
        _ => panic!("a magnetic trace is open"),
    };
    assert!(pts.len() >= 3 && pts.iter().all(on_edge), "{pts:?}");
    // Enter is the lasso's while it is open, so it must not also play the animation; once closed it is the animation's again.
    assert!(run.draw.holds_enter());
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        assert!(run.draw.psel_close_open(&mut cx));
    }
    assert!(!run.draw.holds_enter());
    assert!(run.draw.px.selection().is_some(), "closing picks what it covers");
}

#[test]
fn a_brush_made_from_the_selection_paints_the_picture() {
    let mut run = Run::new(&blank_pixel_doc());
    run.store.set_ui_with(|ui| ui.color = "#3366cc".into());
    run.stroke("pixel-brush", &[at(10.5, 10.5, 0.0), at(18.5, 10.5, 8.0), at(18.5, 10.5, 12.0)], false);
    run.stroke("pixel-select", &[at(8.5, 8.5, 0.0), at(20.5, 12.5, 8.0), at(20.5, 12.5, 12.0)], false);
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.make_pixel_brush(&mut cx);
    }
    run.settle();
    let (stamp, size) = run.draw.brush_made.clone().expect("a brush was made from the picture");
    assert_eq!(stamp["keep"], false, "one colour in it: it paints in the colour that is picked");
    assert_eq!(stamp["colours"].as_array().map(Vec::len), Some(1));
    assert_eq!(size as u64, stamp["w"].as_u64().unwrap().max(stamp["h"].as_u64().unwrap()));
    assert_eq!(run.store.ui().tool, "brush");
    // Nothing is picked: a plain word says so.
    run.draw.brush_made = None;
    run.draw.says.clear();
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.set_pixel_selection(None, &mut cx);
        run.draw.make_pixel_brush(&mut cx);
    }
    assert!(run.draw.says.iter().any(|m| m.starts_with("Select some pixels first")), "{:?}", run.draw.says);
}

#[test]
fn pixel_words_are_highlighted_from_just_outside_either_end() {
    let sc = first_pixel_scene();
    let layer = sc["doc"]["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "pixel").unwrap().clone();
    let ps = layer["pixelSize"].as_f64().unwrap_or(1.0).max(1.0);
    let at = |x: f64, y: f64, t: f64| ToolPointer { x: x * ps + 0.5, y: y * ps + 0.5, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let ctx = egui::Context::default();
    let mut run = Run::new(&sc["doc"]);
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(layer["id"].as_str().unwrap().to_string())), tool: Some("text".into()), ..Default::default() });
    let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
    run.draw.down(Tool::Text, &at(10.0, 10.0, 0.0), &mut cx);
    run.draw.up(&at(10.0, 10.0, 5.0), &mut cx);
    run.draw.text_events(&[egui::Event::Text("Hi".into())], &ctx, &mut cx);
    let b = run.draw.text.pixel.as_ref().unwrap().layout().box_;
    let (left, right, y) = (10.0 + b.x as f64, 10.0 + (b.x + b.w) as f64, 12.0);
    let give = 15.0 / ps;
    for (t, from, to, ends) in [(1000.0, right + give, left - give, (2, 0)), (3000.0, left - give, right + give, (0, 2))] {
        run.draw.down(Tool::Text, &at(from, y, t), &mut cx);
        run.draw.move_to(&at((from + to) / 2.0, y, t + 50.0), &mut cx);
        run.draw.move_to(&at(to, y, t + 100.0), &mut cx);
        run.draw.up(&at(to, y, t + 110.0), &mut cx);
        let s = run.draw.text.pixel.as_ref().expect("still typing into the same words");
        assert_eq!((s.start, s.end, s.text.as_str()), (ends.0, ends.1, "Hi"));
    }
}

#[test]
fn a_click_away_from_pixel_text_finishes_it_and_starts_new_words_only_when_the_choice_says_so() {
    let sc = first_pixel_scene();
    let layer = sc["doc"]["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "pixel").unwrap().clone();
    let ps = layer["pixelSize"].as_f64().unwrap_or(1.0).max(1.0);
    let at = |x: f64, y: f64| ToolPointer { x: x * ps + 0.5, y: y * ps + 0.5, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None };
    let ctx = egui::Context::default();
    for (answer, again) in [(None, false), (Some("finish"), false), (Some("new"), true)] {
        let mut run = Run::new(&sc["doc"]);
        run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(layer["id"].as_str().unwrap().to_string())), tool: Some("text".into()), ..Default::default() });
        run.store.set_ui_with(|ui| ui.color = "#ff0000".into());
        run.choices.set_choice("text.pixelClickAway", answer);
        {
            let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
            run.draw.down(Tool::Text, &at(3.0, 4.0), &mut cx);
            run.draw.up(&at(3.0, 4.0), &mut cx);
            run.draw.text_events(&[egui::Event::Text("Hi".into())], &ctx, &mut cx);
            // A click well away from the words.
            run.draw.down(Tool::Text, &at(30.0, 20.0), &mut cx);
            run.draw.up(&at(30.0, 20.0), &mut cx);
        }
        let ses = run.draw.text.pixel.as_ref();
        assert_eq!(ses.is_some(), again, "choice {answer:?}");
        if let Some(s) = ses {
            assert_eq!((s.at, s.text.as_str()), ((30, 20), ""), "new words start where the click landed");
        }
        assert_eq!(run.store.undo_label(), Some("Type pixel text"), "the first words were painted either way");
    }
}

// fb-brush-anchor: a 2x2 pencil puts the pointer's pixel in its lower right quarter (as Aseprite and Piskel do), unless the setting says the old way.
#[test]
fn a_two_by_two_pencil_reaches_up_and_left_of_the_pointer_pixel() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 16, "height": 16, "fps": 12, "length": 2, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let painted = |anchor: fl_pixel::px::EvenAnchor, tool: &str, size: f64| {
        let mut run = Run::new(&doc);
        run.store.set_ui_with(|ui| ui.active_layer_id = Some("l1".into()));
        run.draw.px.opts.brush_size = size;
        run.draw.px.opts.even_anchor = anchor;
        run.draw.px.opts.perfect = false;
        run.stroke(tool, &[mk(8.5, 8.5, 0.0), mk(8.5, 8.5, 4.0)], false);
        let grid = base64_grid(&run.cels()[0]["grid"]);
        let mut on: Vec<(usize, usize)> = (0..16 * 16).filter(|i| grid[i * 4 + 3] > 0).map(|i| (i % 16, i / 16)).collect();
        on.sort();
        on
    };
    use fl_pixel::px::EvenAnchor::{LowerRight, UpperLeft};
    assert_eq!(painted(LowerRight, "pencil", 2.0), vec![(7, 7), (7, 8), (8, 7), (8, 8)], "the pointer's pixel (8, 8) is the lower right one");
    assert_eq!(painted(UpperLeft, "pencil", 2.0), vec![(8, 8), (8, 9), (9, 8), (9, 9)], "the old way: it is the upper left one");
    assert_eq!(painted(LowerRight, "pencil", 3.0), painted(UpperLeft, "pencil", 3.0), "an odd brush is centred either way");
    assert_eq!(painted(LowerRight, "pencil", 3.0).len(), 9);
}

// The pencil's tip: a square one paints the whole block of pixels, a round one rounds the corners off a bigger size.
#[test]
fn a_square_pencil_paints_a_square_block_and_a_round_one_rounds_the_corners() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 16, "height": 16, "fps": 12, "length": 2, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let painted = |shape: BrushShape, size: f64| {
        let mut run = Run::new(&doc);
        run.store.set_ui_with(|ui| ui.active_layer_id = Some("l1".into()));
        run.draw.px.opts.brush_size = size;
        run.draw.px.opts.brush_shape = shape;
        run.draw.px.opts.perfect = false;
        run.stroke("pencil", &[mk(8.5, 8.5, 0.0), mk(8.5, 8.5, 4.0)], false);
        let grid = base64_grid(&run.cels()[0]["grid"]);
        (0..16 * 16).filter(|i| grid[i * 4 + 3] > 0).map(|i| (i % 16, i / 16)).collect::<Vec<(usize, usize)>>()
    };
    let square = painted(BrushShape::Square, 5.0);
    assert_eq!(square.len(), 25, "a 5 pixel square tip covers every pixel of its 5 by 5 block");
    let (xs, ys): (Vec<usize>, Vec<usize>) = square.iter().cloned().unzip();
    assert_eq!((xs.iter().min(), xs.iter().max(), ys.iter().min(), ys.iter().max()), (Some(&6), Some(&10), Some(&6), Some(&10)));
    let round = painted(BrushShape::Round, 5.0);
    assert!(round.len() < 25 && round.len() > 12, "{} pixels", round.len());
    assert!(!round.contains(&(6, 6)) && square.contains(&(6, 6)), "the round tip leaves the corner out");
    assert_eq!(painted(BrushShape::Round, 1.0), painted(BrushShape::Square, 1.0), "a one pixel tip is a pixel either way");
}

// fb-recolour-bucket: with "Fill all of this colour" on, Shift reaches every frame of the layer, Ctrl every pixel layer on the frame, both
// together all of both; a plain click stays on this layer and this frame.
#[test]
fn the_recolour_bucket_reaches_other_frames_and_layers_with_shift_and_ctrl() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 64, "height": 64, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [
            {"id": "l1", "name": "A", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []},
            {"id": "l2", "name": "B", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []},
            {"id": "l3", "name": "C (locked)", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": true, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64, shift: bool, ctrl: bool| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift, alt: false, modifier: ctrl, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let at = |run: &mut Run, layer: &str, frame: f64| run.store.set_ui_with(|ui| {
        ui.active_layer_id = Some(layer.into());
        ui.frame = frame;
    });
    // A red pixel at (4, 4) on A frame 0 and 1, B frame 0, and the locked C frame 0 (made before it was locked).
    let setup = || {
        let mut run = Run::new(&doc);
        run.store.set_ui_with(|ui| ui.color = "#ff0000".into());
        for (layer, frame) in [("l1", 0.0), ("l1", 1.0), ("l2", 0.0), ("l3", 0.0)] {
            if layer == "l3" {
                run.store.update("unlock", |d| { d.put_key(&fl_doc::path!["layers", 2usize], "locked", Some(json!(false))); }, Default::default());
            }
            at(&mut run, layer, frame);
            run.stroke("pencil", &[mk(4.5, 4.5, 0.0, false, false), mk(4.5, 4.5, 4.0, false, false)], false);
            if layer == "l3" {
                run.store.update("lock", |d| { d.put_key(&fl_doc::path!["layers", 2usize], "locked", Some(json!(true))); }, Default::default());
            }
        }
        run
    };
    let pixel = |run: &Run, layer: usize, frame: f64| -> [u8; 4] {
        let doc = run.store.doc();
        let l = &doc["layers"][layer];
        let Some(c) = l["cels"].as_array().unwrap().iter().find(|c| frame >= c["start"].as_f64().unwrap() && frame < c["start"].as_f64().unwrap() + c["length"].as_f64().unwrap()) else { return [0; 4] };
        let d = &doc["drawings"][c["drawingId"].as_str().unwrap()];
        let grid = fill::place_on_grid(&block_placed(d, &run.store.blobs), 64, 64);
        let i = (4 * 64 + 4) * 4;
        [grid[i], grid[i + 1], grid[i + 2], grid[i + 3]]
    };
    let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
    let swap = |shift: bool, ctrl: bool, all: bool| {
        let mut run = setup();
        run.old_order = false;
        run.draw.fill.all_of_colour = all;
        // The bucket pours colour A.
        run.store.set_ui_with(|ui| ui.color = "#0000ff".into());
        at(&mut run, "l1", 0.0);
        run.stroke("fill", &[mk(4.5, 4.5, 0.0, shift, ctrl), mk(4.5, 4.5, 4.0, shift, ctrl)], false);
        let got = [pixel(&run, 0, 0.0), pixel(&run, 0, 1.0), pixel(&run, 1, 0.0), pixel(&run, 2, 0.0)];
        let undo_steps = run.store.history_list().0.len();
        (got, undo_steps)
    };
    let base_steps = { let run = setup(); run.store.history_list().0.len() };
    // Plain: this layer, this frame. The clicked pixel is a single red one, so the other copies stay red.
    let (g, steps) = swap(false, false, true);
    assert_eq!(g, [blue, red, red, red], "plain");
    assert_eq!(steps, base_steps + 1);
    let (g, steps) = swap(true, false, true);
    assert_eq!(g, [blue, blue, red, red], "Shift: every frame of this layer");
    assert_eq!(steps, base_steps + 1, "one undo step");
    let (g, _) = swap(false, true, true);
    assert_eq!(g, [blue, red, blue, red], "Ctrl: every pixel layer on this frame, not the locked one");
    let (g, _) = swap(true, true, true);
    assert_eq!(g, [blue, blue, blue, red], "both: every layer and every frame, the locked layer left alone");
    // The keys only mean this when the bucket is set to recolour a whole colour.
    let (g, _) = swap(true, true, false);
    assert_eq!(g[1..], [red, red, red], "with the option off the other frames and layers are left alone");
}

// fb-flip-selection: Flip left-right and Flip up-down turn only the selected pixels over, and everything outside the selection stays put.
#[test]
fn flip_turns_only_the_selected_pixels() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    run.draw.px.opts.perfect = false;
    run.store.set_ui_with(|ui| ui.color = "#ff0000".into());
    run.stroke("pencil", &[mk(11.5, 12.5, 0.0), mk(11.5, 12.5, 4.0)], false);
    run.store.set_ui_with(|ui| ui.color = "#0000ff".into());
    run.stroke("pencil", &[mk(30.5, 12.5, 0.0), mk(30.5, 12.5, 4.0)], false);
    let on = |run: &Run| -> Vec<(usize, usize, [u8; 3])> {
        let grid = base64_grid(&run.cels()[0]["grid"]);
        (0..40 * 40).filter(|i| grid[i * 4 + 3] > 0).map(|i| (i % 40, i / 40, [grid[i * 4], grid[i * 4 + 1], grid[i * 4 + 2]])).collect()
    };
    assert_eq!(on(&run), vec![(11, 12, [255, 0, 0]), (30, 12, [0, 0, 255])]);
    // Select the box x 10 to 14, y 10 to 14, which holds only the red pixel, then flip it across.
    run.stroke("pixel-select", &[mk(10.5, 10.5, 0.0), mk(14.5, 14.5, 8.0), mk(14.5, 14.5, 12.0)], false);
    run.command("pixel.flipH");
    assert_eq!(on(&run), vec![(13, 12, [255, 0, 0]), (30, 12, [0, 0, 255])], "the red pixel went to the other side of the box, the blue one did not move");
    run.command("pixel.flipV");
    assert_eq!(on(&run), vec![(13, 12, [255, 0, 0]), (30, 12, [0, 0, 255])], "up-down around the box's middle row leaves a pixel on that row where it was");
}

/// Sarah's report: a paste on a pixel layer couldn't be undone. While it floats, Undo puts it back, and the drawing is as it was.
#[test]
fn undo_puts_back_a_floating_paste() {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::edit::{FloatingPixels, UndoHooks};
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    run.stroke("pixel-brush", &[mk(5.5, 5.5, 0.0), mk(15.5, 5.5, 8.0), mk(15.5, 5.5, 12.0)], false);
    run.stroke("pixel-select", &[mk(2.5, 2.5, 0.0), mk(20.5, 10.5, 8.0), mk(20.5, 10.5, 12.0)], false);
    let hooks = UndoHooks::default();
    hooks.plug(std::rc::Rc::new(FloatingPixels { open: run.draw.px.float_open.clone(), cmds: run.draw.cmds.clone() }));
    let push = |run: &mut Run, c: ToolCmd| {
        run.draw.cmds.borrow_mut().push(c);
        run.settle();
    };
    push(&mut run, ToolCmd::Copy);
    let (steps, cels) = (run.store.history_list().0.len(), run.cels());
    push(&mut run, ToolCmd::Paste);
    assert!(run.draw.px.is_floating(), "the paste floats, ready to drag");
    assert!(hooks.pending(), "Undo has the paste to take back");
    assert!(hooks.take_back());
    run.settle();
    assert!(!run.draw.px.is_floating(), "Undo put the paste back");
    assert!(!hooks.pending());
    assert_eq!(run.store.history_list().0.len(), steps, "the stroke before the paste is still there");
    assert_eq!(run.cels(), cels, "the drawing is as it was");
    // A paste that has been put down is a step of its own, so the store's Undo takes it.
    push(&mut run, ToolCmd::Paste);
    push(&mut run, ToolCmd::Nudge { dx: 0.0, dy: 3.0 });
    assert!(hooks.pending(), "a moved paste is taken back too");
    push(&mut run, ToolCmd::SelectNone);
    assert!(!hooks.pending());
    assert_eq!(run.store.history_list().0.len(), steps + 1);
    assert_eq!(run.store.undo_label(), Some("Paste"));
}

// The two colour boxes: the pencil paints with colour A, and a right-click paints that one stroke with colour B and puts the pair back.
#[test]
fn the_pencil_paints_with_a_and_a_right_click_paints_with_b() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 16, "height": 16, "fps": 12, "length": 2, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let colour_at = |run: &Run, x: usize, y: usize| {
        let grid = base64_grid(&run.cels()[0]["grid"]);
        let i = (y * 16 + x) * 4;
        [grid[i], grid[i + 1], grid[i + 2], grid[i + 3]]
    };
    let mut run = Run::new(&doc);
    run.draw.px.opts.paint_wells = true;
    run.draw.px.opts.perfect = false;
    run.store.set_ui_with(|ui| {
        ui.active_layer_id = Some("l1".into());
        ui.color = "#ff0000".into();
        ui.fill_color = Some("#0000ff".into());
        ui.stroke_on = true;
    });
    run.stroke("pencil", &[mk(3.5, 3.5, 0.0), mk(3.5, 3.5, 4.0)], false);
    assert_eq!(colour_at(&run, 3, 3), [255, 0, 0, 255], "the pencil paints with A");
    // The right button: B stands in for A for one stroke.
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        assert!(run.draw.pixel_swap("pencil", &mut cx), "colour B is set, so the right-click paints with it");
    }
    run.stroke("pencil", &[mk(9.5, 9.5, 0.0), mk(9.5, 9.5, 4.0)], false);
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.px.swapped = true;
        run.draw.pixel_unswap(&mut cx);
    }
    assert_eq!(colour_at(&run, 9, 9), [0, 0, 255, 255], "the right-click stroke is B");
    assert_eq!(colour_at(&run, 3, 3), [255, 0, 0, 255], "the first stroke is still A");
    let ui = run.store.ui();
    assert_eq!((ui.color.as_str(), ui.fill_color.as_deref()), ("#ff0000", Some("#0000ff")), "the pair is back as it was");
}

// A rectangle in the Pixel workspace is made like a Vector one: filled with colour A and outlined with colour B, and either can be none.
#[test]
fn a_pixel_rectangle_is_filled_with_a_and_outlined_with_b() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 16, "height": 16, "fps": 12, "length": 2, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let colour_at = |run: &Run, x: usize, y: usize| {
        let grid = base64_grid(&run.cels()[0]["grid"]);
        let i = (y * 16 + x) * 4;
        [grid[i], grid[i + 1], grid[i + 2], grid[i + 3]]
    };
    let draw = |a_on: bool, b: Option<&str>, tool: &str| {
        let mut run = Run::new(&doc);
        run.draw.px.opts.paint_wells = true;
        run.store.set_ui_with(|ui| {
            ui.active_layer_id = Some("l1".into());
            ui.color = "#ff0000".into();
            ui.fill_color = b.map(str::to_string);
            ui.stroke_on = a_on;
        });
        run.stroke(tool, &[mk(2.5, 2.5, 0.0), mk(10.5, 10.5, 8.0), mk(10.5, 10.5, 12.0)], false);
        run
    };
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    for tool in ["rect", "ellipse"] {
        let run = draw(true, Some("#0000ff"), tool);
        assert_eq!(colour_at(&run, 6, 6), RED, "{tool}: the inside is A");
        assert_eq!(colour_at(&run, 6, 2), BLUE, "{tool}: the edge is B");
    }
    let run = draw(true, Some("#0000ff"), "rect");
    assert_eq!(colour_at(&run, 2, 2), BLUE, "the corner is B");
    assert_eq!(colour_at(&run, 10, 6), BLUE, "the far edge is B");
    // B is none: a solid shape in A. A is none: just the outline, in B.
    let run = draw(true, None, "rect");
    assert_eq!((colour_at(&run, 6, 6), colour_at(&run, 2, 2)), (RED, RED), "with B none the shape is all A");
    let run = draw(false, Some("#0000ff"), "rect");
    assert_eq!((colour_at(&run, 6, 6)[3], colour_at(&run, 2, 2)), (0, BLUE), "with A none only the outline, in B, is drawn");
    // A line is still A.
    let run = draw(true, Some("#0000ff"), "line");
    assert_eq!(colour_at(&run, 6, 6), RED, "a line is drawn in A");
}

// The bucket with colour A set to none pours clear: a patch of paint goes back to see-through.
#[test]
fn the_bucket_with_a_set_to_none_clears_the_patch() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 8, "height": 8, "fps": 12, "length": 2, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    for wells in [false, true] {
        let mut run = Run::new(&doc);
        run.old_order = false;
        run.draw.px.opts.paint_wells = wells;
        run.store.set_ui_with(|ui| {
            ui.active_layer_id = Some("l1".into());
            ui.color = "#ff0000".into();
            ui.stroke_on = false;
        });
        run.store.set_ui_with(|ui| ui.stroke_on = true);
        run.stroke("fill", &[mk(3.5, 3.5, 10.0), mk(3.5, 3.5, 14.0)], false);
        // A cel wiped clean keeps no grid at all, which is as clear as it gets.
        let alpha = |run: &Run| run.cels()[0]["grid"].as_str().map(|_| base64_grid(&run.cels()[0]["grid"]).chunks(4).map(|p| p[3]).collect::<Vec<_>>()).unwrap_or_default();
        assert!(!alpha(&run).is_empty() && alpha(&run).iter().all(|a| *a == 255), "the red fill covers the frame (wells {wells})");
        run.store.set_ui_with(|ui| ui.stroke_on = false);
        run.stroke("fill", &[mk(3.5, 3.5, 20.0), mk(3.5, 3.5, 24.0)], false);
        assert!(alpha(&run).iter().all(|a| *a == 0), "none pours clear (wells {wells})");
    }
}

// With the pencil or the brush, a right drag rubs out at the tool's own size whatever colour B is, and a right-click that does not move
// paints nothing and asks for the right-click menu.
#[test]
fn a_right_drag_with_the_pencil_rubs_out_and_a_right_click_asks_for_the_menu() {
    use fl_pen::stream::Out;
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 16, "height": 16, "fps": 12, "length": 2, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mk = |x: f64, y: f64, t: f64| ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 2, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None };
    let colour_at = |run: &Run, x: usize, y: usize| {
        let grid = base64_grid(&run.cels()[0]["grid"]);
        let i = (y * 16 + x) * 4;
        [grid[i], grid[i + 1], grid[i + 2], grid[i + 3]]
    };
    let mut run = Run::new(&doc);
    run.draw.px.opts.paint_wells = true;
    run.draw.px.opts.perfect = false;
    run.store.set_ui_with(|ui| {
        ui.active_layer_id = Some("l1".into());
        ui.color = "#ff0000".into();
        ui.fill_color = Some("#0000ff".into());
        ui.stroke_on = true;
    });
    // A red line along row 5, with the left button.
    let left = |x: f64, t: f64| ToolPointer { button: 0, ..mk(x, 5.5, t) };
    run.stroke("pencil", &[left(1.5, 0.0), left(8.5, 1.0), left(14.5, 2.0)], false);
    assert_eq!(colour_at(&run, 6, 5), [255, 0, 0, 255]);
    let mut feed = |run: &mut Run, outs: Vec<Out>| {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 10.0, camera: false };
        run.draw.apply(&outs, &mut cx);
    };
    let down = |p: ToolPointer| Out::Down { ptr: p, tool: "pencil".into(), restore: None, pick: false, right_click: true, filtered: false, meaning: None };
    // A right-click that does not move: nothing painted (B is not used), and the menu is asked for.
    feed(&mut run, vec![down(mk(6.5, 5.5, 3.0)), Out::Move { ptr: mk(6.52, 5.5, 3.1), catch_up: false }, Out::Up { ptr: mk(6.52, 5.5, 3.2), tool: "pencil".into(), restore: None }]);
    assert!(std::mem::take(&mut run.draw.right_menu), "a click asks for the menu");
    assert_eq!(colour_at(&run, 6, 5), [255, 0, 0, 255], "a click paints nothing");
    // A right drag across the line: it is rubbed out, though colour B is blue.
    feed(&mut run, vec![down(mk(4.5, 5.5, 4.0)), Out::Move { ptr: mk(7.5, 5.5, 4.1), catch_up: false }, Out::Move { ptr: mk(10.5, 5.5, 4.2), catch_up: false }, Out::Up { ptr: mk(10.5, 5.5, 4.3), tool: "pencil".into(), restore: None }]);
    assert!(!run.draw.right_menu, "a drag is not a click");
    for x in 4..=10 {
        assert_eq!(colour_at(&run, x, 5)[3], 0, "pixel {x} is rubbed out");
    }
    assert_eq!(colour_at(&run, 2, 5), [255, 0, 0, 255], "the rest of the line stays");
    assert_eq!(colour_at(&run, 13, 5), [255, 0, 0, 255]);
    let ui = run.store.ui();
    assert_eq!((ui.color.as_str(), ui.fill_color.as_deref()), ("#ff0000", Some("#0000ff")), "A and B are as they were");
}

/// Two pixel layers: a line painted on the lower one (l1) at y = 10, one on the upper one (l2) at y = 30, and a second line on l1 at y = 20.
fn two_painted_layers() -> Run {
    let mut doc = blank_pixel_doc();
    doc["layers"].as_array_mut().unwrap().push(json!({"id": "l2", "name": "Top", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}));
    let mut run = Run::new(&doc);
    for (layer, y) in [("l1", 10.5), ("l2", 30.5), ("l1", 20.5)] {
        run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(layer.into())), ..Default::default() });
        run.stroke("pencil", &[at(5.5, y, 0.0), at(15.5, y, 8.0), at(15.5, y, 12.0)], false);
    }
    run
}

fn seen_on(run: &Run, layer: &str) -> usize {
    let doc = run.store.doc();
    let l = doc["layers"].as_array().unwrap().iter().find(|l| l["id"] == layer).unwrap();
    let d = &doc["drawings"][l["cels"][0]["drawingId"].as_str().unwrap()];
    block_placed(d, &run.store.blobs).pixels.chunks(4).filter(|p| p[3] != 0).count()
}

fn picked(run: &Run) -> usize {
    run.draw.px.selection().map_or(0, |m| fl_pixel::mask::mask_count(&m))
}

#[test]
fn a_click_with_select_picks_the_pixels_you_can_see_and_the_layer_list_follows() {
    let mut run = two_painted_layers();
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l1"));
    // On the lower layer's line while the upper one is active: everything on the lower layer is picked.
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("l2".into())), ..Default::default() });
    run.stroke("pixel-select", &[at(10.5, 10.5, 0.0), at(10.5, 10.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l1"));
    assert!(seen_on(&run, "l1") > 0);
    assert_eq!(picked(&run), seen_on(&run, "l1"));
    // Back up on the upper layer's line.
    run.stroke("pixel-select", &[at(10.5, 30.5, 0.0), at(10.5, 30.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l2"));
    assert_eq!(picked(&run), seen_on(&run, "l2"));
    // Empty page lets go, as it always did, and leaves the layer alone.
    run.stroke("pixel-select", &[at(35.5, 35.5, 0.0), at(35.5, 35.5, 12.0)], false);
    assert_eq!(picked(&run), 0);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l2"));
}

#[test]
fn a_locked_layer_in_hand_never_stops_a_pick_on_another() {
    let change = |run: &mut Run, layer: &str, key: &str, on: bool| {
        let mut doc = run.store.doc().clone();
        doc["layers"].as_array_mut().unwrap().iter_mut().find(|l| l["id"] == layer).unwrap()[key] = json!(on);
        let blobs = run.store.blobs.clone();
        *run = Run::new(&doc);
        run.store.blobs = blobs;
        run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(layer.into())), tool: Some("pixel-select".into()), ..Default::default() });
    };
    for (key, shut) in [("locked", true), ("visible", false)] {
        for auto in ["on", "off"] {
            // On the shut upper layer, a click on the lower one's line picks it.
            let mut run = two_painted_layers();
            change(&mut run, "l2", key, shut);
            run.choices.set_choice(crate::app::draw::sel_xf::AUTO_LAYER_CHOICE, Some(auto));
            run.stroke("pixel-select", &[at(10.5, 10.5, 0.0), at(10.5, 10.5, 12.0)], false);
            assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l1"), "{key} {auto}");
            assert!(run.hints.is_empty() && run.draw.hints.is_empty(), "{:?}", run.hints);
            if auto == "on" {
                assert_eq!(picked(&run), seen_on(&run, "l1"));
            }
        }
    }
    // A drag that begins on the lower layer's line draws its box there.
    let mut run = two_painted_layers();
    change(&mut run, "l2", "locked", true);
    run.stroke("pixel-select", &[at(10.5, 10.5, 0.0), at(14.5, 14.5, 8.0), at(14.5, 14.5, 12.0)], false);
    assert_eq!((run.store.ui().active_layer_id.as_deref(), picked(&run)), (Some("l1"), 25));
    // The wand picks there too.
    let mut run = two_painted_layers();
    change(&mut run, "l2", "locked", true);
    run.stroke("pixel-select-wand", &[at(10.5, 10.5, 0.0), at(10.5, 10.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l1"));
    assert!(picked(&run) > 0);
    // Nothing there but the page: the layer stays, and it says why nothing happens.
    let mut run = two_painted_layers();
    change(&mut run, "l2", "locked", true);
    run.stroke("pixel-select", &[at(35.5, 35.5, 0.0), at(35.5, 35.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l2"));
    assert!(run.hints.iter().chain(&run.draw.hints).any(|h| h.contains("locked")));
}

#[test]
fn a_click_picks_just_the_piece_when_asked_and_a_drag_still_draws_a_box() {
    let mut run = two_painted_layers();
    run.choices.set_choice(crate::app::draw::sel_xf::PIXEL_PICK_CHOICE, Some("piece"));
    run.stroke("pixel-select", &[at(10.5, 20.5, 0.0), at(10.5, 20.5, 12.0)], false);
    let piece = picked(&run);
    assert!(piece > 0 && piece < seen_on(&run, "l1"), "only the line at y = 20: {piece} of {}", seen_on(&run, "l1"));
    // A drag over the pixels is a box, not a pick.
    run.stroke("pixel-select", &[at(2.5, 2.5, 0.0), at(6.5, 6.5, 8.0), at(6.5, 6.5, 12.0)], false);
    assert_eq!(picked(&run), 25);
}

#[test]
fn with_picking_from_any_layer_off_a_click_just_lets_go() {
    let mut run = two_painted_layers();
    run.choices.set_choice(crate::app::draw::sel_xf::AUTO_LAYER_CHOICE, Some("off"));
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("l2".into())), ..Default::default() });
    run.stroke("pixel-select", &[at(10.5, 10.5, 0.0), at(10.5, 10.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l2"));
    assert_eq!(picked(&run), 0);
}

#[test]
fn a_click_on_a_tile_goes_to_its_tile_map_and_the_tile_select() {
    // A 64 x 32 stage of 16-pixel tiles under a pixel layer with a line at y = 4.
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 64, "height": 32, "fps": 12, "length": 4, "background": "#ffffff",
        "tileset": {"tileWidth": 16, "tileHeight": 16, "tiles": []},
        "layers": [
            {"id": "map", "name": "Floor", "kind": "tilemap", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "cm", "start": 0, "length": 4, "drawingId": "dm"}]},
            {"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}
        ],
        "drawings": {"dm": {"id": "dm", "kind": "tilemap", "columns": 4, "rows": 2, "cells": [1, 0, 0, 0, 0, 0, 0, 0]}},
        "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("l1".into())), ..Default::default() });
    run.stroke("pencil", &[at(2.5, 4.5, 0.0), at(12.5, 4.5, 8.0), at(12.5, 4.5, 12.0)], false);
    // The line is in front of the tile, so it wins where it is.
    run.stroke("pixel-select", &[at(6.5, 4.5, 0.0), at(6.5, 4.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("l1"));
    assert!(picked(&run) > 0);
    // Below the line, the tile shows: the layer list and the tool go to the tile map.
    run.stroke("pixel-select", &[at(6.5, 12.5, 0.0), at(6.5, 12.5, 12.0)], false);
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some("map"));
    assert_eq!(run.store.ui().tool, "tile-select");
    assert_eq!(picked(&run), 0, "the pixels let go");
}

/// A small pixel layer with a red line painted under the words "Hi" at 10, 10.
fn words_run() -> Run {
    let mut run = Run::new(&blank_pixel_doc());
    run.store.set_ui_with(|ui| ui.color = "#ff0000".into());
    run.stroke("pencil", &[at(10.5, 12.5, 0.0), at(20.5, 12.5, 8.0), at(20.5, 12.5, 12.0)], false);
    let mut doc = run.store.doc().clone();
    let k = fl_text::pixel::KeptText { id: "t1".into(), text: "Hi".into(), x: 10, y: 10, color: "#0000ff".into(), style: fl_text::pixel::DEFAULT_PIXEL_TEXT, parts: Vec::new() };
    for (_, d) in doc["drawings"].as_object_mut().unwrap() {
        d["texts"] = json!([k.to_json()]);
    }
    let blobs = run.store.blobs.clone();
    run = Run::new(&doc);
    run.store.blobs = blobs;
    run
}

fn the_drawing(run: &Run) -> &Value {
    run.store.doc()["drawings"].as_object().unwrap().values().next().expect("a drawing")
}

fn words_of(run: &Run) -> Vec<(String, i64, i64)> {
    fl_text::pixel::kept_texts(the_drawing(run)).into_iter().map(|k| (k.text, k.x, k.y)).collect()
}

fn paint_of(run: &Run) -> Vec<u8> {
    fill::place_on_grid(&block_placed(the_drawing(run), &run.store.blobs), 40, 40)
}

#[test]
fn words_on_a_pixel_layer_are_picked_by_a_click_and_dragged_without_the_paint_under_them() {
    let mut run = words_run();
    let paint = paint_of(&run);
    assert!(paint.chunks(4).any(|p| p[3] != 0), "there is paint under the words");
    run.stroke("pixel-select", &[at(11.5, 11.5, 0.0), at(11.5, 11.5, 8.0)], false);
    assert!(run.draw.px.has_selection(), "a click on words picks them");
    assert_eq!(words_of(&run), vec![("Hi".to_string(), 10, 10)]);
    run.stroke("pixel-select", &[at(11.5, 11.5, 2000.0), at(16.5, 14.5, 2008.0), at(16.5, 14.5, 2012.0)], false);
    {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.drop_floating(&mut cx);
    }
    run.settle();
    assert_eq!(words_of(&run), vec![("Hi".to_string(), 15, 13)], "they moved, and are still words");
    assert_eq!(paint_of(&run), paint, "the paint under them stayed");
    assert_eq!(run.store.undo_label(), Some("Move text"));
    run.store.undo();
    run.settle();
    assert_eq!(words_of(&run), vec![("Hi".to_string(), 10, 10)]);
}

#[test]
fn a_lasso_round_words_picks_them_and_delete_copy_and_paste_take_them_as_words() {
    use crate::app::draw::clip::ToolCmd;
    let mut run = words_run();
    let cmd = |run: &mut Run, c: ToolCmd| {
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        assert!(run.draw.pixel_cmd(&c, &mut cx));
    };
    let round = [at(5.5, 5.5, 0.0), at(35.5, 5.5, 8.0), at(35.5, 30.5, 16.0), at(5.5, 30.5, 24.0), at(5.5, 6.5, 32.0)];
    run.stroke("pixel-select-lasso", &round, false);
    cmd(&mut run, ToolCmd::Copy);
    cmd(&mut run, ToolCmd::Delete);
    run.settle();
    assert!(words_of(&run).is_empty(), "Delete takes the words");
    assert!(paint_of(&run).iter().all(|b| *b == 0), "and the paint the lasso went round");
    cmd(&mut run, ToolCmd::Paste);
    cmd(&mut run, ToolCmd::SelectNone);
    run.settle();
    assert_eq!(words_of(&run), vec![("Hi".to_string(), 10, 10)], "pasted as words");
    // Only part way round: the words stay where they are, and the app says why.
    run.hints.clear();
    run.stroke("pixel-select", &[at(2.5, 2.5, 50.0), at(11.5, 30.5, 58.0), at(11.5, 30.5, 62.0)], false);
    assert!(run.hints.iter().any(|h| h.starts_with("Words are picked whole")), "{:?}", run.hints);
}

#[test]
fn a_double_click_on_words_with_select_opens_them_in_the_text_tool_and_a_single_click_does_not() {
    let mut run = words_run();
    run.stroke("pixel-select", &[at(11.5, 11.5, 5000.0), at(11.5, 11.5, 5010.0)], false);
    assert!(!run.draw.text.active() && run.store.ui().tool == "pixel-select", "one click picks them");
    run.stroke("pixel-select", &[at(11.5, 11.5, 5200.0), at(11.5, 11.5, 5210.0)], false);
    assert_eq!(run.store.ui().tool, "text", "the Text tool takes over");
    assert!(run.draw.text.pixel.as_ref().is_some_and(|s| s.text == "Hi" && s.editing.is_some()), "with the words open");
    assert!(!run.draw.px.has_selection() && !run.draw.text.dragging());
    // A third click straight after picks all of the words.
    run.stroke("text", &[at(11.5, 11.5, 5400.0), at(13.5, 11.5, 5405.0), at(13.5, 11.5, 5410.0)], false);
    let range = |run: &Run| run.draw.text.pixel.as_ref().map(|s| (s.start, s.end));
    assert_eq!(range(&run), Some((0, 2)));
    // In the Text tool: a caret, the word, all of it; Shift keeps the other end.
    run.draw.text.pixel.as_mut().unwrap().text = "Hi yo".into();
    run.stroke("text", &[at(11.5, 11.5, 8000.0), at(11.5, 11.5, 8010.0)], false);
    assert!(range(&run).is_some_and(|(a, b)| a == b));
    run.stroke("text", &[at(11.5, 11.5, 8150.0), at(12.5, 11.5, 8155.0), at(12.5, 11.5, 8160.0)], false);
    assert_eq!(range(&run), Some((0, 2)));
    run.stroke("text", &[at(11.5, 11.5, 8300.0), at(11.5, 11.5, 8310.0)], false);
    assert_eq!(range(&run), Some((0, 5)));
    run.stroke("text", &[at(10.5, 11.5, 9000.0), at(10.5, 11.5, 9010.0)], false);
    let mut e = at(30.5, 11.5, 9100.0);
    e.shift = true;
    run.stroke("text", &[e.clone(), e], false);
    assert!(range(&run).is_some_and(|(a, b)| a == 0 && b > 2), "{:?}", range(&run));
    // Two slow clicks are two clicks.
    let mut run = words_run();
    run.stroke("pixel-select", &[at(11.5, 11.5, 5000.0), at(11.5, 11.5, 5010.0)], false);
    run.stroke("pixel-select", &[at(11.5, 11.5, 6000.0), at(11.5, 11.5, 6010.0)], false);
    assert!(!run.draw.text.active());
}

#[test]
fn typed_numbers_move_and_size_the_picked_pixels_and_stepping_back_loses_nothing() {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::edit::cmds::{EditCmd, NumChange};
    use crate::app::edit::numbers::Picked;
    let mut doc = blank_pixel_doc();
    doc["layers"][0]["pixelSize"] = json!(2);
    let mut run = Run::new(&doc);
    // Four art pixels side by side, each its own colour.
    for (i, c) in ["#ff0000", "#00ff00", "#0000ff", "#000000"].iter().enumerate() {
        run.store.set_ui_with(|u| u.color = c.to_string());
        let x = 4.0 + i as f64 * 2.0 + 1.0;
        run.stroke("pencil", &[at(x, 5.0, 0.0), at(x, 5.0, 8.0)], false);
    }
    run.store.set_ui_with(|u| u.tool = "pixel-select".into());
    run.stroke("pixel-select", &[at(4.5, 4.5, 0.0), at(11.5, 5.5, 8.0), at(11.5, 5.5, 12.0)], false);
    let boxed = |r: &Run| match r.draw.picked_box(&r.store) {
        Picked::Pixels { rect, size } => [rect.x / size, rect.y / size, rect.w / size, rect.h / size],
        other => panic!("{other:?}"),
    };
    assert_eq!(boxed(&run), [2.0, 2.0, 4.0, 1.0]);
    let send = |r: &mut Run, n: NumChange| {
        r.draw.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Number(n)));
        r.settle();
        r.settle();
    };
    let row = |r: &Run| {
        let (px, w) = r.draw.grid_now(&r.store);
        (0..w).filter(|x| px[(2 * w + x) * 4 + 3] > 0).map(|x| (x, px[(2 * w + x) * 4..(2 * w + x) * 4 + 3].to_vec())).collect::<Vec<_>>()
    };
    let start = row(&run);
    assert_eq!(start.len(), 4);
    let wide = |w: f64| NumChange::Size { w: Some(w * 2.0), h: None, keep: false };
    send(&mut run, wide(8.0));
    assert_eq!(boxed(&run), [2.0, 2.0, 8.0, 1.0]);
    let twice = row(&run);
    assert_eq!(twice.len(), 8);
    assert!((0..8).all(|i| twice[i].1 == start[i / 2].1), "every pixel twice: {twice:?}");
    // Down to one and back: the colours that were skipped come back, and it's all one step.
    send(&mut run, wide(1.0));
    assert_eq!(boxed(&run)[2], 1.0);
    send(&mut run, wide(4.0));
    assert_eq!(row(&run), start);
    assert_eq!(run.store.undo_label(), Some("Resize"));
    // Proportions: the height goes along, and nothing gets thinner than a pixel.
    send(&mut run, NumChange::Size { w: Some(16.0), h: None, keep: true });
    assert_eq!(boxed(&run), [2.0, 2.0, 8.0, 2.0]);
    send(&mut run, NumChange::Size { w: Some(0.0), h: None, keep: true });
    assert_eq!(boxed(&run), [2.0, 2.0, 1.0, 1.0]);
    run.store.undo();
    run.settle();
    // A place: the pixels are lifted and shifted, and the numbers go along, also over the edge.
    let before = boxed(&run);
    send(&mut run, NumChange::Move { x: Some(-4.0), y: None });
    assert_eq!(boxed(&run), [-2.0, before[1], before[2], before[3]]);
    send(&mut run, NumChange::Move { x: Some(10.0), y: None });
    assert_eq!(boxed(&run), [5.0, before[1], before[2], before[3]], "nothing was cut off on the way");
}

#[test]
fn numbers_on_a_locked_pixel_layer_say_why_and_change_nothing() {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::edit::cmds::{EditCmd, NumChange};
    let mut run = Run::new(&blank_pixel_doc());
    run.stroke("pixel-select", &[at(4.5, 4.5, 0.0), at(11.5, 5.5, 8.0), at(11.5, 5.5, 12.0)], false);
    run.store.update("Lock", |d| { d.set(&fl_doc::path!["layers", 0usize], "locked", json!(true)); }, Default::default());
    let v = run.store.doc_version;
    run.draw.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Number(NumChange::Size { w: Some(20.0), h: None, keep: true })));
    run.settle();
    assert_eq!(run.store.doc_version, v);
}


// ---------------------------------------------------------------- pasting across kinds, and pictures from other apps

fn two_kinds_doc() -> Value {
    json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 30, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [
            {"id": "lp", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []},
            {"id": "lv", "name": "Shapes", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "cv", "start": 0, "length": 4, "drawingId": "dv"}]}
        ],
        "drawings": {"dv": {"id": "dv", "kind": "vector", "shapes": []}}, "clips": [], "markers": [], "swatches": []})
}

fn on_layer(run: &mut Run, id: &str) {
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(id.into())), ..Default::default() });
}

fn picked_instance(run: &Run) -> Value {
    let shapes = crate::app::draw::active_shapes(&run.store);
    let inst = shapes.last().cloned().expect("something was pasted");
    assert_eq!(inst["type"], "instance");
    assert_eq!(run.store.ui().selection, vec![inst["id"].as_str().unwrap().to_string()], "the picture is picked, ready to move");
    inst
}

#[test]
fn a_picture_from_another_app_pastes_as_pixels_on_a_pixel_layer_and_as_a_picture_on_a_vector_one() {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::draw::paste_in::{offer_outside, outside_waiting};
    let img = std::sync::Arc::new(egui::ColorImage::new([6, 4], vec![egui::Color32::from_rgb(200, 30, 30); 24]));
    let mut run = Run::new(&two_kinds_doc());
    on_layer(&mut run, "lp");
    offer_outside(Some(img.clone()));
    assert!(outside_waiting());
    run.draw.cmds.borrow_mut().push(ToolCmd::Paste);
    run.settle();
    assert!(!outside_waiting(), "Paste took the picture");
    assert!(run.draw.px.is_floating(), "it lands lifted, ready to drag");
    assert!(run.draw.says.iter().any(|s| s.contains("6 x 4 picture at its own size")), "{:?}", run.draw.says);
    on_layer(&mut run, "lv");
    offer_outside(Some(img));
    run.draw.cmds.borrow_mut().push(ToolCmd::Paste);
    run.settle();
    let inst = picked_instance(&run);
    let sym = &run.store.doc()["symbols"][inst["symbolId"].as_str().unwrap()];
    assert_eq!(sym["layers"][0]["kind"], "pixel", "a symbol made of pixels");
    assert_eq!(run.store.undo_label(), Some("Paste picture"));
    assert_eq!(run.store.ui().tool, "select");
}

#[test]
fn shapes_paste_on_a_pixel_layer_as_pixels_and_pixels_paste_on_a_vector_layer_as_a_picture() {
    use crate::app::draw::clip::ToolCmd;
    let mut run = Run::new(&two_kinds_doc());
    on_layer(&mut run, "lv");
    run.stroke("rect", &[at(5.0, 5.0, 0.0), at(15.0, 12.0, 8.0), at(15.0, 12.0, 12.0)], false);
    let push = |run: &mut Run, c: ToolCmd| {
        run.draw.cmds.borrow_mut().push(c);
        run.settle();
    };
    push(&mut run, ToolCmd::SelectAll);
    push(&mut run, ToolCmd::Copy);
    on_layer(&mut run, "lp");
    push(&mut run, ToolCmd::Paste);
    assert!(run.draw.px.is_floating(), "the shapes came in as lifted pixels");
    assert!(run.draw.says.iter().any(|s| s.starts_with("Pasted shape as pixels")), "{:?}", run.draw.says);
    push(&mut run, ToolCmd::SelectNone);
    assert_eq!(run.store.undo_label(), Some("Paste shapes as pixels"));
    // Now the pixels are the newest copy: on the vector layer they become a picture.
    push(&mut run, ToolCmd::SelectAll);
    push(&mut run, ToolCmd::Copy);
    on_layer(&mut run, "lv");
    let before = crate::app::draw::active_shapes(&run.store).len();
    push(&mut run, ToolCmd::Paste);
    assert_eq!(crate::app::draw::active_shapes(&run.store).len(), before + 1);
    picked_instance(&run);
    assert_eq!(run.store.undo_label(), Some("Paste pixels as a picture"));
}
