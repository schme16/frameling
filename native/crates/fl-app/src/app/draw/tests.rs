//! The drawing tools held to what today's TypeScript does (`native/goldens/draw`, written by `test/native/draw.gen.test.ts`).

use super::*;
use fl_doc::doc::set_uid_source;
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use serde_json::{json, Value};
use std::io::Read;

fn scenes() -> Vec<Value> {
    let mut all = scenes_in("scenes.json.gz");
    all.extend(scenes_in("scenes-tools.json.gz"));
    all
}

fn scenes_in(file: &str) -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/draw").join(file);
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
        pointer_type: match v["pointerType"].as_str().unwrap() {
            "pen" => PointerType::Pen,
            "touch" => PointerType::Touch,
            _ => PointerType::Mouse,
        },
        time: n("time").unwrap(),
        tilt_x: n("tiltX"),
        tilt_y: n("tiltY"),
        twist: n("twist"),
    }
}

/// Equal to within `tol` (scaled by the numbers' size); numbers are numbers whether the file wrote them with a point or not.
fn close(got: &Value, want: &Value, tol: f64, at: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= tol * 1f64.max(a.abs()).max(b.abs()), "{at}: got {a}, want {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: list length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                close(x, y, tol, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let mut ka: Vec<_> = a.keys().collect();
            let mut kb: Vec<_> = b.keys().collect();
            ka.sort();
            kb.sort();
            assert_eq!(ka, kb, "{at}: keys");
            for k in a.keys() {
                close(&a[k], &b[k], tol, &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{at}"),
    }
}

struct Run {
    store: Store,
    draw: Draw,
    choices: Choices,
    pen: PenSettings,
    now: std::rc::Rc<std::cell::Cell<f64>>,
    hints: Vec<String>,
    says: Vec<String>,
    asked: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// Looking through the camera.
    camera: bool,
    /// The recorded sessions were made with the old order of the colour boxes for shapes and the bucket: swap round those tools.
    old_order: bool,
    /// The scene is about a closed pen shape, so the pen swaps the boxes round as the shape tools do.
    pen_closed: bool,
}

fn choices() -> Choices {
    let (_, defs) = crate::app::shell::data::load_catalogue();
    let c = Choices::new(Owners::new(), None);
    for d in defs {
        c.register_choice(d);
    }
    // The recorded scenes predate the selection tool's Transform handles and picking from any layer, which are on to begin with.
    c.set_choice(super::sel_xf::HANDLES_CHOICE, Some("off"));
    c.set_choice(super::sel_xf::AUTO_LAYER_CHOICE, Some("off"));
    c
}

impl Run {
    fn new(doc: &Value) -> Run {
        let mut store = Store::new(doc.clone());
        let now = std::rc::Rc::new(std::cell::Cell::new(1_000_000.0));
        let n = now.clone();
        store.clock = Box::new(move || n.get());
        let mut draw = Draw::new();
        // The goldens' scenes pull nothing onto anything unless they say so.
        draw.snap.snap_draw = false;
        Run { store, draw, choices: choices(), pen: PenSettings::default(), now, hints: Vec::new(), says: Vec::new(), asked: Default::default(), camera: false, old_order: true, pen_closed: false }
    }

    fn store_ref(&self) -> &Store {
        &self.store
    }

    fn cx(&mut self, zoom: f64) -> (Cx<'_>, &mut Draw) {
        (Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom, camera: self.camera }, &mut self.draw)
    }

    /// A frame passes: the answers that came and the commands queued are taken.
    fn settle(&mut self) {
        // A question that is answered at once leaves its follow-up for the next frame.
        for _ in 0..4 {
            let (mut cx, draw) = self.cx(1.0);
            draw.frame(&mut cx);
            self.hints.append(&mut self.draw.hints);
            self.says.append(&mut self.draw.says);
            if self.draw.cmds.borrow().is_empty() {
                break;
            }
        }
    }

    fn command(&mut self, id: &str) {
        let (_, cmd) = commands::SELECTION.iter().find(|(c, _)| *c == id).unwrap_or_else(|| panic!("command {id}"));
        self.draw.cmds.borrow_mut().push(cmd.clone());
        self.settle();
    }

    fn stroke(&mut self, tool: &str, ptrs: &[ToolPointer], zoom: f64, cancel: bool) {
        let t = Tool::of(tool).unwrap();
        let (old_order, pen_closed) = (self.old_order, self.pen_closed);
        let (mut cx, draw) = self.cx(zoom);
        cx.store.set_ui_with(|ui| {
            ui.tool = tool.to_string();
            ui.zoom = zoom;
        });
        let swapped = old_order && super::old_order_for(cx.store, if tool == "pen" && pen_closed { "rect" } else { tool }, false);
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
}

fn labels(v: &[fl_doc::store::HistoryStep]) -> Vec<String> {
    v.iter().map(|s| s.label.clone()).collect()
}

#[test]
fn the_tools_make_the_same_steps_as_todays() {
    // The recorded answers predate `axes`: turned shapes stay upright here, as they were when these were recorded.
    fl_doc::shape_geom::remember_axes(false);
    let scenes = scenes();
    assert!(scenes.len() > 25);
    for sc in &scenes {
        let name = sc["name"].as_str().unwrap();
        // The old app said "Add a layer first" here; drawing now makes the layer (drawing_on_a_page_with_no_layers_makes_the_layer_first).
        if name == "no-layer" {
            continue;
        }
        // Ids are the prefix and a count, the same as the generator hands out.
        let n = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let c = n.clone();
        set_uid_source(Some(Box::new(move |p| {
            c.set(c.get() + 1);
            format!("{p}{}", c.get())
        })));
        let mut run = Run::new(&sc["doc"]);
        // Today's app made up a mouse line's widths from its speed: the scenes were recorded that way.
        run.draw.settings.mouse_thins = true;
        // The pen's closed shapes are filled with the old fill box; its open lines were always the stroke box, which is colour A now too.
        run.pen_closed = name.starts_with("pen-") && !matches!(name, "pen-open-line" | "pen-double-click-and-last-point");
        for (i, a) in sc["actions"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} action {i} ({})", a["do"]);
            run.hints.clear();
            run.says.clear();
            if a["do"] != "asker" {
                run.asked.borrow_mut().clear();
            }
            match a["do"].as_str().unwrap() {
                "stroke" | "cancel" => {
                    let ptrs: Vec<ToolPointer> = a["ptrs"].as_array().unwrap().iter().map(ptr).collect();
                    let zoom = a.get("zoom").and_then(Value::as_f64).unwrap_or(1.0);
                    run.stroke(a["tool"].as_str().unwrap(), &ptrs, zoom, a["do"] == "cancel");
                }
                "ui" => {
                    let p = &a["patch"];
                    // The fields the store watches go through its own patch (a new frame brings the selection along).
                    run.store.set_ui(fl_doc::store::UiPatch {
                        frame: p.get("frame").and_then(Value::as_f64),
                        active_layer_id: p.get("activeLayerId").and_then(Value::as_str).map(|l| Some(l.to_string())),
                        selection: p.get("selection").and_then(Value::as_array).map(|sel| sel.iter().filter_map(|v| v.as_str().map(String::from)).collect()),
                        tool: p.get("tool").and_then(Value::as_str).map(String::from),
                        ..Default::default()
                    });
                    run.store.set_ui_with(|ui| {
                        if let Some(c) = p.get("color").and_then(Value::as_str) {
                            ui.color = c.to_string();
                        }
                        if let Some(b) = p.get("brush") {
                            ui.brush = serde_json::from_value(b.clone()).unwrap();
                        }
                        if let Some(c) = p.get("fillColor") {
                            ui.fill_color = c.as_str().map(String::from);
                        }
                        if let Some(b) = p.get("strokeOn").and_then(Value::as_bool) {
                            ui.stroke_on = b;
                        }
                    });
                }
                "toolSettings" => {
                    let p = &a["patch"];
                    let n = |k: &str| p.get(k).and_then(Value::as_f64);
                    let t = |k: &str| p.get(k).and_then(Value::as_str).map(String::from);
                    if let Some(v) = n("pencilSize") {
                        run.draw.settings.pencil_size = v;
                    }
                    if let Some(v) = n("eraserSize") {
                        run.draw.settings.eraser_size = v;
                    }
                    if let Some(v) = n("shapeStroke") {
                        run.draw.shape.stroke = v;
                    }
                    if let Some(v) = n("cornerRadius") {
                        run.draw.shape.corner_radius = v;
                    }
                    if let Some(v) = n("polygonSides") {
                        run.draw.shape.polygon_sides = v;
                    }
                    if let Some(v) = n("starPoints") {
                        run.draw.shape.star_points = v;
                    }
                    if let Some(v) = n("starInner") {
                        run.draw.shape.star_inner = v;
                    }
                    if let Some(v) = t("lineDash") {
                        run.draw.shape.line.line_dash = Some(v);
                    }
                    if let Some(v) = t("lineWidth") {
                        run.draw.shape.line.line_width = Some(v);
                    }
                    if let Some(v) = t("arrowStart") {
                        run.draw.shape.line.arrow_start = Some(v);
                    }
                    if let Some(v) = t("arrowEnd") {
                        run.draw.shape.line.arrow_end = Some(v);
                    }
                }
                "buildMode" => run.draw.gest.builder.join = a["mode"] == "join",
                "hintsClear" => {
                    if let Err(why) = fl_doc::tl::symbol_ops::clear_shape_hints(&mut run.store) {
                        run.says.push(why);
                    }
                }
                "offset" => {
                    let corners = if a["corners"] == "sharp" { crate::app::edit::offset_path::Corners::Sharp } else { crate::app::edit::offset_path::Corners::Round };
                    run.draw.cmds.borrow_mut().push(clip::ToolCmd::Edit(crate::app::edit::cmds::EditCmd::Offset { d: a["d"].as_f64().unwrap(), corners, replace: None }));
                    run.settle();
                }
                "strokeLine" => {
                    let ids: Vec<String> = run.store.ui().selection.iter().filter(|id| fl_doc::jv::list(&run.store.doc()["drawings"]["fx1"], "shapes").iter().any(|v| v["id"] == **id && v["type"] == "stroke")).cloned().collect();
                    run.draw.cmds.borrow_mut().push(clip::ToolCmd::Edit(crate::app::edit::cmds::EditCmd::StrokeLine { smooth: a["smooth"].as_f64().unwrap(), ids, after: 0 }));
                    run.settle();
                }
                "camera" => {
                    use crate::app::draw::gestures::camera as cam;
                    let say = match a["op"].as_str().unwrap() {
                        "add" => cam::add_camera(&mut run.store),
                        "reset" => cam::reset_view(&mut run.store),
                        _ => {
                            cam::pick_camera(&mut run.store);
                            None
                        }
                    };
                    run.says.extend(say.map(|s| s.text));
                }
                "leave" => {
                    // The canvas calls `leave` as the tool goes: here another tool is picked and a frame passes.
                    run.store.set_ui_with(|ui| ui.tool = "brush".to_string());
                    run.settle();
                }
                "key" if a["tool"] == "pen" => {
                    run.store.set_ui_with(|ui| ui.tool = "pen".to_string());
                    match a["key"].as_str().unwrap() {
                        "Backspace" | "Delete" => run.draw.cmds.borrow_mut().push(clip::ToolCmd::Delete),
                        "Escape" => run.draw.cmds.borrow_mut().push(clip::ToolCmd::SelectNone),
                        _ => run.draw.enter = true,
                    }
                    run.settle();
                }
                "key" if a["tool"] == "points" || a["tool"] == "width" => {
                    let tool = a["tool"].as_str().unwrap().to_string();
                    run.store.set_ui_with(|ui| ui.tool = tool.clone());
                    let (mut cx, draw) = run.cx(1.0);
                    // The tool's own answer to the key; a key it does not take is the app's (the harness has none).
                    match (tool.as_str(), a["key"].as_str().unwrap()) {
                        ("points", "Escape") => draw.points_key_escape(&mut cx),
                        ("points", _) => draw.points_key_delete(&mut cx),
                        (_, "Escape") => draw.width_key_escape(&mut cx),
                        _ => draw.width_key_delete(&mut cx),
                    };
                    run.hints.append(&mut run.draw.hints);
                    run.settle();
                }
                "key" => {
                    run.store.set_ui_with(|ui| ui.tool = a["tool"].as_str().unwrap().to_string());
                    let (mut cx, draw) = run.cx(1.0);
                    match a["key"].as_str().unwrap() {
                        "Backspace" => {
                            draw.back_open_lasso(1.0);
                        }
                        _ => {
                            draw.close_open_lasso(&mut cx);
                        }
                    }
                    run.settle();
                }
                "cling" => run.draw.cling = a["value"].as_f64().unwrap(),
                "mirror" => {
                    let p = &a["patch"];
                    if let Some(k) = p.get("symmetry").and_then(Value::as_str) {
                        run.draw.mirror.mode = mirror::Mode::of(k);
                    }
                    for (k, slot) in [("vectorAxisX", &mut run.draw.mirror.axis_x), ("vectorAxisY", &mut run.draw.mirror.axis_y)] {
                        if let Some(v) = p.get(k) {
                            *slot = v.as_f64();
                        }
                    }
                }
                "style" => {
                    use crate::app::draw::restyle::StyleReq;
                    let v = a["value"].as_str().unwrap().to_string();
                    let req = match a["kind"].as_str().unwrap() {
                        "dash" => {
                            run.draw.shape.line.line_dash = Some(v.clone());
                            StyleReq::Dash(v)
                        }
                        "width" => {
                            run.draw.shape.line.line_width = Some(v.clone());
                            StyleReq::Width(v)
                        }
                        "arrowStart" => {
                            run.draw.shape.line.arrow_start = Some(v.clone());
                            StyleReq::Arrow { start: true, head: v }
                        }
                        _ => {
                            run.draw.shape.line.arrow_end = Some(v.clone());
                            StyleReq::Arrow { start: false, head: v }
                        }
                    };
                    {
                        let (mut cx, draw) = run.cx(1.0);
                        draw.style_selected(&mut cx, &req);
                    }
                    run.settle();
                }
                "penTool" => {
                    let t = run.pen.tool_mut(a["id"].as_str().unwrap()).unwrap();
                    for (k, v) in a["patch"].as_object().unwrap() {
                        let on = v.as_bool().unwrap();
                        match k.as_str() {
                            "size" => t.size = on,
                            "opacity" => t.opacity = on,
                            "flow" => t.flow = on,
                            "tilt" => t.tilt = on,
                            other => panic!("pen setting {other}"),
                        }
                    }
                }
                "choice" => run.choices.set_choice(a["id"].as_str().unwrap(), a["value"].as_str()),
                "undo" => run.store.undo(),
                "redo" => run.store.redo(),
                "wait" => run.now.set(run.now.get() + a["ms"].as_f64().unwrap()),
                "cmd" => run.command(a["id"].as_str().unwrap()),
                "view" => {
                    let p = &a["patch"];
                    if let Some(b) = p.get("snapDraw").and_then(Value::as_bool) {
                        run.draw.snap.snap_draw = b;
                    }
                    if let Some(b) = p.get("throughCamera").and_then(Value::as_bool) {
                        run.camera = b;
                    }
                    if let Some(b) = p.get("snap").and_then(Value::as_bool) {
                        run.draw.snap.snap = b;
                    }
                    if let Some(b) = p.get("snapAllLayers").and_then(Value::as_bool) {
                        run.draw.snap.snap_all_layers = b;
                    }
                    if let Some(g) = p.get("grid").and_then(Value::as_str) {
                        run.draw.snap.grid = if g == "square" { crate::app::snap::Grid::Square } else { crate::app::snap::Grid::Off };
                    }
                    if let Some(g) = p.get("gridSize").and_then(Value::as_f64) {
                        run.draw.snap.grid_size = g;
                    }
                }
                "fillOptions" => {
                    let p = &a["patch"];
                    if let Some(g) = p.get("gap").and_then(Value::as_str) {
                        run.draw.fill.gap = match g {
                            "none" => bucket::Gap::None,
                            "medium" => bucket::Gap::Medium,
                            "large" => bucket::Gap::Large,
                            _ => bucket::Gap::Small,
                        };
                    }
                    if let Some(b) = p.get("onTop").and_then(Value::as_bool) {
                        run.draw.fill.on_top = b;
                    }
                    if let Some(b) = p.get("allLayers").and_then(Value::as_bool) {
                        run.draw.fill.all_layers = b;
                    }
                }
                "asker" => {
                    run.asked.borrow_mut().clear();
                    match a["answers"].as_object() {
                        None => run.choices.set_asker(None),
                        Some(table) => {
                            let table = table.clone();
                            let asked = run.asked.clone();
                            // The sheet answers at once with what the scene says (or is closed with no answer).
                            run.choices.set_asker(Some(std::rc::Rc::new(move |def, reply| {
                                asked.borrow_mut().push(def.id.clone());
                                reply(table.get(&def.id).filter(|v| !v.is_null()).map(|v| fl_doc::choices::Answer { value: v["value"].as_str().unwrap().to_string(), remember: v["remember"].as_bool().unwrap() }));
                            })));
                        }
                    }
                }
                other => panic!("{other}"),
            }
            let want = &sc["after"][i];
            if std::env::var("DRAW_DEBUG").is_ok_and(|v| name.starts_with(&v)) {
                eprintln!("{at}: {}", serde_json::to_string(&run.store.doc()["drawings"]).unwrap());
            }
            close(&fl_format::packed::expanded_owned(run.store.doc()), &want["doc"], 1e-9, &format!("{at}: doc"));
            let (done, undone) = run.store.history_list();
            assert_eq!(json!(labels(&done)), want["done"], "{at}: the steps done");
            assert_eq!(json!(labels(&undone)), want["undone"], "{at}: the steps undone");
            assert_eq!(run.store.can_undo(), want["canUndo"], "{at}");
            assert_eq!(run.store.can_redo(), want["canRedo"], "{at}");
            assert_eq!(json!(run.hints), want["hints"], "{at}: what the tool said");
            assert_eq!(json!(run.says), want["says"], "{at}: what the commands said");
            assert_eq!(json!(run.asked.borrow().clone()), want["asked"], "{at}: what was asked");
            assert_eq!(json!(run.store.ui().selection), want["selection"], "{at}: selection");
            assert_eq!(run.store.ui().frame, want["frame"].as_f64().unwrap(), "{at}: frame");
        }
        set_uid_source(None);
    }
}

// ---------------------------------------------------------------- the pen path in front of the tools, and the commands

fn event(kind: fl_pen::stream::Kind, x: f64, y: f64, pressure: f64, time: f64) -> fl_pen::stream::PointerEvent {
    let down = kind != fl_pen::stream::Kind::Up;
    fl_pen::stream::PointerEvent {
        kind,
        pointer_type: PointerType::Pen,
        button: if kind == fl_pen::stream::Kind::Move { -1 } else { 0 },
        buttons: u32::from(down),
        pressure: if down { pressure } else { 0.0 },
        x,
        y,
        time,
        tilt_x: Some(12.0),
        tilt_y: Some(-18.0),
        twist: None,
        device_id: None,
        shift: false,
        alt: false,
        modifier: false,
        coalesced: Vec::new(),
    }
}

/// A pen stroke through today's pen path (the stabiliser and the pressure curve in front of it) into the tools.
#[test]
fn a_pen_stroke_through_the_pen_path_lands_as_one_step_that_undo_takes_back() {
    use fl_pen::stream::{Context, Kind, PenStream};
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    let mut stream = PenStream::new(false);
    let pen = PenSettings::default();
    let mut outs = Vec::new();
    {
        let cx = Context { pen: &pen, host: fl_pen::buttons::PenHost::default(), tool: "brush", zoom: 1.0, effect: None, hover_drag: false, paint_wells: false, hand: false, phases: [0.1, 0.2, 0.3, 0.4], alt_press: Default::default() };
        outs.extend(stream.event(&event(Kind::Down, 50.0, 60.0, 0.2, 0.0), &cx));
        for i in 1..40 {
            let k = i as f64 / 40.0;
            outs.extend(stream.event(&event(Kind::Move, 50.0 + 300.0 * k, 60.0 + 40.0 * (k * 6.0).sin(), 0.2 + 0.6 * k, i as f64 * 8.0), &cx));
        }
        outs.extend(stream.event(&event(Kind::Up, 350.0, 60.0, 0.0, 320.0), &cx));
    }
    let (mut cx, draw) = run.cx(1.0);
    draw.apply(&outs, &mut cx);
    let hints = std::mem::take(&mut draw.hints);
    assert!(hints.is_empty(), "{hints:?}");
    assert_eq!(run.store.undo_label(), Some("Draw stroke"));
    let shapes: Vec<&Value> = run.store.doc()["drawings"].as_object().unwrap().values().flat_map(|d| d["shapes"].as_array().unwrap()).collect();
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0]["realPressure"], true, "a pen drew it");
    assert!(shapes[0]["points"].as_array().unwrap().len() > 20);
    // The line ends where the pen lifted.
    let last = shapes[0]["points"].as_array().unwrap().last().unwrap();
    assert_eq!((last["x"].as_f64().unwrap(), last["y"].as_f64().unwrap()), (350.0, 60.0));
    run.store.undo();
    assert!(run.store.doc()["drawings"].as_object().unwrap().values().all(|d| d["shapes"].as_array().unwrap().is_empty()) || !run.store.can_undo());
}

#[test]
fn the_line_in_progress_is_a_live_stroke_and_nothing_is_in_the_document_until_the_pen_lifts() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    let pts: Vec<ToolPointer> = (0..10).map(|i| ptr(&json!({"x": 20.0 + i as f64 * 10.0, "y": 50.0, "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": i as f64 * 8.0}))).collect();
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Brush, &pts[0], &mut cx);
        for p in &pts[1..9] {
            draw.move_to(p, &mut cx);
        }
    }
    assert!(run.draw.busy());
    assert!(run.draw.live_changed);
    let live = run.draw.live(run.store_ref()).expect("a live stroke");
    let shapes = live.stroke_shapes().expect("the brush's line is a stroke");
    assert_eq!(shapes.len(), 1);
    let shape = &shapes[0];
    assert_eq!(shape["points"].as_array().unwrap().len(), 9);
    // The preview never takes an id from the document's source.
    assert_eq!(shape["id"], "live");
    assert!(!run.store.can_undo(), "nothing landed yet");
}

#[test]
fn a_plain_line_is_shown_from_its_outline_and_that_is_the_outline_its_shape_has() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    // A wavy line of 120 points, as a pen would send it, with the live line asked for after every one (as each frame does).
    let pts: Vec<ToolPointer> = (0..120)
        .map(|i| {
            let t = i as f64;
            ptr(&json!({"x": 30.0 + t * 4.0 + 6.0 * (t / 3.0).sin(), "y": 100.0 + 40.0 * (t / 17.0).sin(), "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": t * 8.0}))
        })
        .collect();
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Brush, &pts[0], &mut cx);
    }
    let mut checked = 0;
    for (i, p) in pts[1..].iter().enumerate() {
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.move_to(p, &mut cx);
        }
        let live = run.draw.live(run.store_ref()).expect("a live line");
        let Live::Line(line) = &live else { panic!("a plain brush line comes as its outline") };
        if i % 7 == 0 || i > 100 {
            // What the document would have drawn: the outline of the shape the line would be.
            let shape: fl_format::types::StrokeShape = serde_json::from_value(line.shapes()[0].clone()).unwrap();
            assert_eq!(line.outline, fl_geom::outline::compute_outline(&shape, false), "{} points", i + 2);
            checked += 1;
        }
    }
    assert!(checked > 20);
    // The same line as a shape (mirror drawing, a tidied shape) has the points the outline came from.
    let (shape, line) = {
        let (_, st) = run.draw.stroke.as_ref().expect("the line is still being drawn");
        (st.live_shape().unwrap(), st.live_line().unwrap())
    };
    assert_eq!(line.shapes()[0], shape);
}

#[test]
fn a_mirrored_line_is_shown_from_its_outlines_and_they_are_the_shapes_it_would_have() {
    let doc = scenes()[0]["doc"].clone();
    for mode in [mirror::Mode::Across, mirror::Mode::Both] {
        let mut run = Run::new(&doc);
        run.draw.mirror.mode = mode;
        run.draw.mirror.axis_x = Some(210.5);
        let pts: Vec<ToolPointer> = (0..90)
            .map(|i| {
                let t = i as f64;
                ptr(&json!({"x": 30.0 + t * 1.7 + 6.0 * (t / 3.0).sin(), "y": 80.0 + 40.0 * (t / 11.0).sin(), "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": t * 8.0}))
            })
            .collect();
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.down(Tool::Brush, &pts[0], &mut cx);
        }
        let want_copies = if mode == mirror::Mode::Both { 3 } else { 1 };
        for (i, p) in pts[1..].iter().enumerate() {
            {
                let (mut cx, draw) = run.cx(1.0);
                draw.move_to(p, &mut cx);
            }
            let live = run.draw.live(run.store_ref()).expect("a live line");
            let Live::Line(line) = &live else { panic!("a mirrored line comes as its outlines too") };
            assert_eq!(line.copies.len(), want_copies);
            // The shapes the old way would have shown, reflections and all.
            let old = {
                let (_, st) = run.draw.stroke.as_ref().unwrap();
                run.draw.live_with_mirrors(run.store_ref(), st.live_shape().unwrap())
            };
            let shapes = line.shapes();
            assert_eq!(shapes, old, "{} points", i + 2);
            if i % 5 == 0 || i > 80 {
                for (l, shape) in line.all().zip(&shapes) {
                    let typed: fl_format::types::StrokeShape = serde_json::from_value(shape.clone()).unwrap();
                    assert_eq!(l.outline, fl_geom::outline::compute_outline(&typed, false), "{} points", i + 2);
                }
            }
        }
    }
}

#[test]
fn a_stamp_line_is_shown_from_its_stamps_and_they_are_the_stamps_its_shape_has() {
    let doc = scenes()[0]["doc"].clone();
    for mode in [mirror::Mode::Off, mirror::Mode::Across] {
        let mut run = Run::new(&doc);
        run.draw.mirror.mode = mode;
        run.draw.mirror.axis_x = Some(210.5);
        let brush = json!({"size": 6, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "stamp", "shape": "leaf"}});
        run.store.set_ui_with(|ui| ui.brush = serde_json::from_value(brush).unwrap());
        let pts: Vec<ToolPointer> = (0..200)
            .map(|i| {
                let t = i as f64;
                ptr(&json!({"x": 30.0 + t * 1.7 + 6.0 * (t / 3.0).sin(), "y": 80.0 + 40.0 * (t / 11.0).sin(), "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": t * 8.0}))
            })
            .collect();
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.down(Tool::Brush, &pts[0], &mut cx);
        }
        let mut checked = 0;
        for (i, p) in pts[1..].iter().enumerate() {
            {
                let (mut cx, draw) = run.cx(1.0);
                draw.move_to(p, &mut cx);
            }
            let live = run.draw.live(run.store_ref()).expect("a live line");
            let Live::Line(line) = &live else { panic!("a stamp line comes as its stamps") };
            if i % 9 != 0 && i < 190 {
                continue;
            }
            for (l, shape) in line.all().zip(line.shapes()) {
                let typed: fl_format::types::StrokeShape = serde_json::from_value(shape).unwrap();
                let tip = fl_geom::tip::resolve_tip(typed.brush.tip.as_ref().unwrap());
                let whole = fl_geom::tip_shapes::stamp_list(&typed, &tip);
                assert_eq!(l.stamps.as_ref().expect("laid from stamps").borrow().len(), whole.len(), "{} points", i + 2);
                checked += 1;
            }
            // And the shape it stands for is the one the old way showed.
            let old = {
                let (_, st) = run.draw.stroke.as_ref().unwrap();
                run.draw.live_with_mirrors(run.store_ref(), st.live_shape().unwrap())
            };
            assert_eq!(line.shapes(), old, "{} points", i + 2);
        }
        assert!(checked > 20);
    }
}

#[test]
fn a_stamp_line_so_long_that_its_stamps_are_spread_is_still_shown_from_its_stamps() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    let brush = json!({"size": 1, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "stamp", "shape": "dot", "spacing": 0.5}});
    run.store.set_ui_with(|ui| ui.brush = serde_json::from_value(brush).unwrap());
    // At a step of 0.5 each, 3,000 stamps are 1,500 long: 600 points five apart is well past it.
    let pts: Vec<ToolPointer> = (0..600)
        .map(|i| ptr(&json!({"x": 10.0 + i as f64 * 5.0, "y": 100.0 + 20.0 * (i as f64 / 9.0).sin(), "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": i as f64 * 8.0})))
        .collect();
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Brush, &pts[0], &mut cx);
    }
    let mut spread = 0;
    for (i, p) in pts[1..].iter().enumerate() {
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.move_to(p, &mut cx);
        }
        let live = run.draw.live(run.store_ref()).expect("a live line");
        let Live::Line(line) = &live else { panic!("a stamp line comes as its stamps") };
        if i % 20 == 0 || i > 590 {
            let typed: fl_format::types::StrokeShape = serde_json::from_value(line.shapes()[0].clone()).unwrap();
            let whole = fl_geom::tip_shapes::stamp_list(&typed, &fl_geom::tip::resolve_tip(typed.brush.tip.as_ref().unwrap()));
            assert_eq!(line.stamps.as_ref().unwrap().borrow().len(), whole.len(), "{} points", i + 2);
            spread += (whole.len() > 2900) as usize;
        }
    }
    assert!(spread > 3, "the line goes past the cap ({spread})");
}

#[test]
fn a_finished_plain_line_leaves_its_outline_in_the_renderers_cache() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    // A line of its own (no other test draws it), asked for as a live picture after every point, then lifted.
    let pts: Vec<ToolPointer> = (0..300)
        .map(|i| {
            let t = i as f64;
            ptr(&json!({"x": 17.25 + t * 1.5 + 5.0 * (t / 4.0).sin(), "y": 91.5 + 33.0 * (t / 19.0).sin(), "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": t * 8.0}))
        })
        .collect();
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Brush, &pts[0], &mut cx);
    }
    for p in &pts[1..299] {
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.move_to(p, &mut cx);
        }
        assert!(matches!(run.draw.live(run.store_ref()), Some(Live::Line(_))));
    }
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.up(&pts[299], &mut cx);
    }
    run.settle();
    let shapes = super::active_shapes(run.store_ref());
    let shape = shapes.last().expect("the line is in the drawing");
    assert!(shape["points"].as_array().unwrap().len() > 250, "the line is a long one");
    let kept = fl_render::cache::kept_outline(fl_render::stroke_local_key(shape)).expect("the outline was handed over");
    let typed: fl_format::types::StrokeShape = serde_json::from_value(shape.clone()).unwrap();
    assert_eq!(kept.elements(), fl_render::build::outline_path(&fl_geom::outline::compute_outline(&typed, false)).elements(), "it is the very outline the shape has");
}

#[test]
fn a_bristle_line_is_shown_from_its_hairs_and_stands_for_the_shape_the_old_way_showed() {
    let doc = scenes()[0]["doc"].clone();
    for mode in [mirror::Mode::Off, mirror::Mode::Across] {
        let mut run = Run::new(&doc);
        run.draw.mirror.mode = mode;
        run.draw.mirror.axis_x = Some(210.5);
        let brush = json!({"size": 7, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "bristle", "tone": 0.5}});
        run.store.set_ui_with(|ui| ui.brush = serde_json::from_value(brush).unwrap());
        let pts: Vec<ToolPointer> = (0..160)
            .map(|i| {
                let t = i as f64;
                ptr(&json!({"x": 30.0 + t * 1.7 + 6.0 * (t / 3.0).sin(), "y": 80.0 + 40.0 * (t / 11.0).sin(), "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": t * 8.0}))
            })
            .collect();
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.down(Tool::Brush, &pts[0], &mut cx);
        }
        let mut checked = 0;
        for (i, p) in pts[1..].iter().enumerate() {
            {
                let (mut cx, draw) = run.cx(1.0);
                draw.move_to(p, &mut cx);
            }
            let live = run.draw.live(run.store_ref());
            // A line too short for any hair is shown the old way.
            let Some(Live::Line(line)) = &live else { continue };
            for l in line.all() {
                assert!(l.bristles.as_ref().expect("laid from its hairs").borrow().len() > 0, "{} points", i + 2);
                checked += 1;
            }
            if i % 7 == 0 {
                let old = {
                    let (_, st) = run.draw.stroke.as_ref().unwrap();
                    run.draw.live_with_mirrors(run.store_ref(), st.live_shape().unwrap())
                };
                assert_eq!(line.shapes(), old, "{} points", i + 2);
            }
        }
        assert!(checked > 100, "most of the line is laid from its hairs ({checked})");
    }
}

#[test]
fn the_tool_commands_pick_the_tool_the_way_the_rail_does() {
    let doc = scenes()[0]["doc"].clone();
    let store = std::rc::Rc::new(std::cell::RefCell::new(Store::new(doc)));
    let mut table = crate::app::shell::commands::CommandTable::default();
    let (asks, draw) = (crate::app::ask::Queue::new(false), Draw::new());
    commands::register(&mut table, &store, &choices(), &asks, &draw.cmds, &draw.clip_has);
    for id in ["pencil", "eraser", "brush"] {
        let Some(crate::app::shell::commands::Action::Handler(h)) = table.get(&format!("tools.{id}")) else { panic!("tools.{id} has a handler") };
        (h.run)();
        assert_eq!(store.borrow().ui().tool, id);
        assert!((h.checked.as_ref().unwrap())());
    }
    // Picking a tool is looking, not editing: nothing to undo.
    assert!(!store.borrow().can_undo());
    // "Eraser rubs out just the bit" flips the choice both ways.
    let c = choices();
    commands::register(&mut table, &store, &c, &asks, &draw.cmds, &draw.clip_has);
    let Some(crate::app::shell::commands::Action::Handler(h)) = table.get("eraser.bit") else { panic!("eraser.bit has a handler") };
    assert!((h.checked.as_ref().unwrap())());
    (h.run)();
    assert_eq!(c.current_choice("eraser.vectorWay").as_deref(), Some("whole"));
    assert_eq!(asks.toasts().last().map(|t| t.msg.clone()).as_deref(), Some("The eraser now removes whole lines."), "it says so");
    assert!(!(h.checked.as_ref().unwrap())());
    (h.run)();
    assert_eq!(c.current_choice("eraser.vectorWay").as_deref(), Some("bit"));
    assert_eq!(asks.toasts().last().map(|t| t.msg.clone()).as_deref(), Some("The eraser now rubs out just the bit you drag over."));
}

#[test]
fn b_p_and_e_are_the_keys_of_the_three_tools() {
    let (reg, _) = crate::app::shell::data::load_catalogue();
    for (id, key) in [("tools.brush", "b"), ("tools.pencil", "p"), ("tools.eraser", "e")] {
        let c = reg.get_command(id).unwrap_or_else(|| panic!("{id} is in the catalogue"));
        assert_eq!(c.keys.as_deref(), Some(&[key.to_string()][..]), "{id}");
    }
}

#[test]
// The Brush paints dabs there now (`draw/dab`); the pencil still says so.
fn pixel_layers_say_so_instead_of_doing_nothing() {
    let mut doc = scenes()[0]["doc"].clone();
    doc["layers"][0]["kind"] = json!("pixel");
    let mut run = Run::new(&doc);
    run.stroke("polygon", &[ptr(&json!({"x": 10.0, "y": 10.0, "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": 0.0})), ptr(&json!({"x": 20.0, "y": 10.0, "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": 8.0}))], 1.0, false);
    assert_eq!(run.hints.len(), 1);
    assert!(run.hints[0].contains("vector layers"));
    assert!(!run.store.can_undo());
}

/// What each frame of moving 280 of 4,000 strokes costs, part by part (`cargo test --release -p fl-app moving_many -- --ignored --nocapture`).
#[test]
#[ignore]
fn moving_many_shapes_costs() {
    use crate::app::canvas::compose::{build_canvas_scene, leave_tests::crowded, CanvasFrame, ViewSettings};
    use crate::app::canvas::{backdrop::CanvasColours, turn::Turn, view::View};
    let doc = crowded(4000);
    let mut run = Run::new(&doc);
    let n: usize = std::env::var("MOVE_N").ok().and_then(|v| v.parse().ok()).unwrap_or(280);
    let ids: Vec<String> = (0..n).map(|i| format!("s{i}")).collect();
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(ids), active_layer_id: Some(Some("l1".into())), ..Default::default() });
    run.store.set_ui_with(|u| u.tool = "select".into());
    let (mut pick, mut live, mut scene, mut over) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    {
        let (mut cx, draw) = run.cx(1.0);
        // MOVE_HOW=scale takes hold of the corner handle and MOVE_HOW=rotate the round one; the default drags the shapes.
        let how = std::env::var("MOVE_HOW").unwrap_or_default();
        let frame = draw.select_overlay(cx.store, 1.0).frame.expect("a selection has a box");
        let at = match how.as_str() {
            "scale" => frame.handles[2],
            "rotate" => frame.stem.1,
            _ => (21.0, 20.0),
        };
        draw.down(Tool::of("select").unwrap(), &mouse(at.0, at.1), &mut cx);
        for k in 1..60 {
            let t0 = std::time::Instant::now();
            draw.move_to(&mouse(at.0 + k as f64 * 3.0, at.1 + k as f64), &mut cx);
            pick.push(t0.elapsed().as_secs_f64() * 1000.0);
            let t0 = std::time::Instant::now();
            let _ = draw.select_overlay(cx.store, 1.0);
            over.push(t0.elapsed().as_secs_f64() * 1000.0);
            let t0 = std::time::Instant::now();
            let l = draw.live(cx.store);
            live.push(t0.elapsed().as_secs_f64() * 1000.0);
            if let Some(Live::Moved { moved, shift: None, .. }) = l {
                let t0 = std::time::Instant::now();
                let ld = live::shapes_doc(cx.store.doc(), moved.to_vec());
                let ui = cx.store.ui().clone();
                let (colours, traced) = (CanvasColours::default(), HashSet::new());
                let f = CanvasFrame { doc: cx.store.doc(), blobs: &cx.store.blobs, frame: 0.0, view: View { zoom: 1.0, pan_x: 100.0, pan_y: 60.0 }, turn: Turn::default(), window: (1400.0, 900.0), dpr: 1.0, playing: false, onion: &ui.onion, light_table: None, settings: ViewSettings::default(), colours: &colours, traced: &traced, leave: None };
                let _ = crate::app::canvas::compose::build_live_scene(&f, &ld, (0, 0), (1400, 900));
                scene.push(t0.elapsed().as_secs_f64() * 1000.0);
                let _ = build_canvas_scene;
            }
        }
    }
    let med = |v: &mut Vec<f64>| {
        v.sort_by(|a, b| a.total_cmp(b));
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    // Letting go: the move lands in the document.
    let t0 = std::time::Instant::now();
    {
        let (mut cx, draw) = run.cx(1.0);
        let at = (cx.store.ui().selection.len() as f64 * 0.0, 0.0);
        let _ = at;
        draw.up(&mouse(21.0 + 60.0 * 3.0, 20.0 + 60.0), &mut cx);
    }
    eprintln!("letting go lands the move in {:.2} ms ({})", t0.elapsed().as_secs_f64() * 1000.0, crate::app::prof::take_line());
    eprintln!("moving N of 4,000 strokes (MOVE_N, default 280), median ms a frame: the gesture {:.2}, the live shapes {:.2}, the live picture's scene {:.2}, the overlay {:.2}", med(&mut pick), med(&mut live), med(&mut scene), med(&mut over));
}

/// The page drawn ahead of a move is the page the move asks for: the same shapes left out, under the same name, so the canvas can show it
/// as it stands; and a small drawing is not drawn ahead at all.
#[test]
fn the_page_drawn_ahead_of_a_move_is_the_one_the_move_asks_for() {
    use crate::app::canvas::compose::leave_tests::crowded;
    let mut run = Run::new(&crowded(400));
    // The top 30: nothing is drawn over them, so the move can slide a picture of them.
    let ids: Vec<String> = (370..400).map(|i| format!("s{i}")).collect();
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(ids), active_layer_id: Some(Some("l1".into())), ..Default::default() });
    run.store.set_ui_with(|u| u.tool = "select".into());
    let (mut cx, draw) = run.cx(1.0);
    let (_, ahead_ids, name) = draw.move_ahead(cx.store).map(|a| (a.0, a.1, a.2)).expect("400 shapes are worth drawing ahead");
    assert_eq!(ahead_ids.len(), 30);
    // Asked again for the same picking, it is the same (and was made once).
    assert_eq!(draw.move_ahead(cx.store).map(|a| a.2), Some(name));
    draw.down(Tool::of("select").unwrap(), &mouse(1144.0, 289.0), &mut cx);
    assert_eq!(draw.move_ahead(cx.store).map(|a| a.2), Some(name), "a press on what is picked asks for the same page");
    draw.move_to(&mouse(1203.0, 329.0), &mut cx);
    match draw.live(cx.store) {
        Some(Live::Moved { serial, hide, shift: Some(_), .. }) => {
            assert_eq!(serial, name, "the move names its page as the one drawn ahead");
            assert_eq!(*hide, *ahead_ids);
        }
        _ => panic!("a plain move of whole shapes is a slid picture"),
    }
    assert!(draw.move_ahead(cx.store).is_none(), "once it is moving there is nothing to draw ahead");
    // Another pick is another page.
    let mut small = Run::new(&crowded(50));
    small.store.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["s1".into()]), active_layer_id: Some(Some("l1".into())), ..Default::default() });
    small.store.set_ui_with(|u| u.tool = "select".into());
    let (cx, draw) = small.cx(1.0);
    assert!(draw.move_ahead(cx.store).is_none(), "a small drawing's page costs nothing to make when the move starts");
}

/// Shapes with something drawn over them stay in their place in the stack while they move: the drawing is shown as it would be, in
/// its own order, not the moved shapes on top of everything.
#[test]
fn a_move_under_other_shapes_stays_under_them() {
    use crate::app::canvas::compose::leave_tests::crowded;
    let mut run = Run::new(&crowded(50));
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["s0".into()]), active_layer_id: Some(Some("l1".into())), ..Default::default() });
    run.store.set_ui_with(|u| u.tool = "select".into());
    let (mut cx, draw) = run.cx(1.0);
    draw.down(Tool::of("select").unwrap(), &mouse(21.0, 20.0), &mut cx);
    draw.move_to(&mouse(80.0, 60.0), &mut cx);
    match draw.live(cx.store) {
        Some(Live::Erased { drawing_id, shapes }) => {
            assert_eq!(drawing_id, "d1");
            let ids: Vec<&str> = shapes.iter().map(|x| x["id"].as_str().unwrap()).collect();
            assert_eq!(ids.len(), 50);
            assert_eq!(ids[0], "s0", "still first, under the rest");
            assert!(shapes[0]["points"][0]["x"].as_f64().unwrap() > 70.0, "and moved");
        }
        _ => panic!("a covered move is shown in its place"),
    }
    // The top shape has nothing over it: it slides.
    let mut run = Run::new(&crowded(50));
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["s49".into()]), active_layer_id: Some(Some("l1".into())), ..Default::default() });
    run.store.set_ui_with(|u| u.tool = "select".into());
    let (mut cx, draw) = run.cx(1.0);
    let (x, y) = ((49 * 37 % 1240) as f64 + 21.0, (49 * 91 % 680) as f64 + 20.0);
    draw.down(Tool::of("select").unwrap(), &mouse(x, y), &mut cx);
    draw.move_to(&mouse(x + 50.0, y + 30.0), &mut cx);
    assert!(matches!(draw.live(cx.store), Some(Live::Moved { .. })));
}

fn mouse(x: f64, y: f64) -> ToolPointer {
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None }
}

/// Shift held for the whole drag but let go in the same instant as the button: the frame handles the last sample after the key is up, so the
/// press ends as the keys were held in it (a Shift line stays at its 45 degree step, a Shift+Alt rectangle stays a square from its middle).
#[test]
fn a_key_let_go_with_the_button_still_counts_for_the_whole_press() {
    use fl_pen::stream::Out;
    let doc = json!({ "format": "frameling", "version": 5, "lineage": true, "id": "d", "name": "T", "width": 400, "height": 300, "fps": 12, "length": 24, "background": "#ffffff",
        "layers": [{ "id": "l1", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c1", "start": 0, "length": 24, "drawingId": "d1" }] }],
        "drawings": { "d1": { "id": "d1", "kind": "vector", "shapes": [] } }, "clips": [], "markers": [], "swatches": [] });
    let mut run = Run::new(&doc);
    let held = |x: f64, y: f64, shift: bool, alt: bool| ToolPointer { shift, alt, ..mouse(x, y) };
    let go = |run: &mut Run, tool: &str, a: (f64, f64), b: (f64, f64), shift: bool, alt: bool| {
        run.store.set_ui_with(|u| u.tool = tool.into());
        let (mut cx, draw) = run.cx(1.0);
        let outs = [
            Out::Down { ptr: held(a.0, a.1, shift, alt), tool: tool.into(), restore: None, pick: false, right_click: false, filtered: false, meaning: None },
            Out::Move { ptr: held(b.0, b.1, shift, alt), catch_up: false },
            // The keys are already up by the time this sample is handled.
            Out::Up { ptr: held(b.0, b.1, false, false), tool: tool.into(), restore: None },
        ];
        draw.apply(&outs, &mut cx);
    };
    go(&mut run, "line", (50.0, 50.0), (150.0, 70.0), true, false);
    go(&mut run, "rect", (200.0, 150.0), (260.0, 170.0), true, true);
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.len(), 2);
    let pts = |v: &Value| v["paths"][0]["points"].as_array().unwrap().iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect::<Vec<_>>();
    // The line went to the nearest 45 degree step (flat), the rectangle is a square about its starting point.
    let line = pts(&shapes[0]);
    assert!((line[1].1 - line[0].1).abs() < 1e-9, "{line:?}");
    let sq = pts(&shapes[1]);
    let (w, h) = (sq[1].0 - sq[0].0, sq[2].1 - sq[1].1);
    assert!((w - h).abs() < 1e-9 && w > 100.0, "{sq:?}");
}

// ---------------------------------------------------------------- the Text tool (`text.rs`)

fn text_pointer(x: f64, y: f64, time: f64) -> ToolPointer {
    ptr(&json!({"x": x, "y": y, "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": time}))
}

fn texts(run: &Run) -> Vec<Value> {
    run.store.doc()["drawings"].as_object().unwrap().values().flat_map(|d| d["shapes"].as_array().unwrap().iter().filter(|s| s["type"] == "text").cloned().collect::<Vec<_>>()).collect()
}

fn key(k: egui::Key, mods: egui::Modifiers) -> egui::Event {
    egui::Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: mods }
}

fn typed(run: &mut Run, events: &[egui::Event]) {
    let ctx = egui::Context::default();
    let (mut cx, draw) = run.cx(1.0);
    draw.text_events(events, &ctx, &mut cx);
    run.settle();
}

#[test]
fn clicking_and_typing_makes_text_in_one_run_of_steps_and_leaving_empty_takes_it_away() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Text, &text_pointer(100.0, 100.0, 0.0), &mut cx);
        draw.up(&text_pointer(100.0, 100.0, 5.0), &mut cx);
    }
    assert!(texts(&run).is_empty(), "nothing is added until the first letter");
    typed(&mut run, &[egui::Event::Text("Hel".into())]);
    assert_eq!(run.store.undo_label(), Some("Add text"));
    let t = &texts(&run)[0];
    assert_eq!((t["text"].as_str(), t["font"].as_str(), t["size"].as_f64()), (Some("Hel"), Some("Nunito"), Some(48.0)));
    // The first line's baseline sits a little under the click.
    assert_eq!(t["transform"]["y"].as_f64(), Some(100.0 + 48.0 * 0.8));
    typed(&mut run, &[egui::Event::Text("lo".into()), key(egui::Key::ArrowLeft, egui::Modifiers::NONE), key(egui::Key::Backspace, egui::Modifiers::NONE), egui::Event::Text("X".into())]);
    assert_eq!(texts(&run)[0]["text"], "HelXo");
    assert_eq!(run.store.undo_label(), Some("Type"));
    // A selection is replaced by what is typed.
    typed(&mut run, &[key(egui::Key::A, egui::Modifiers::COMMAND), egui::Event::Text("Hi\nthere".into())]);
    assert_eq!(texts(&run)[0]["text"], "Hi\nthere");
    // Up and down keep to the column, Home and End go to the line's ends.
    typed(&mut run, &[key(egui::Key::Home, egui::Modifiers::NONE), key(egui::Key::ArrowUp, egui::Modifiers::NONE), key(egui::Key::End, egui::Modifiers::NONE), egui::Event::Text("!".into())]);
    assert_eq!(texts(&run)[0]["text"], "Hi!\nthere");
    // Typing within the merge window is one undo step, so Undo goes back to the text as the first letters added it, and the session follows.
    run.store.undo();
    run.settle();
    assert_eq!(texts(&run)[0]["text"], "Hel");
    assert_eq!(run.draw.text.session.as_ref().map(|s| s.text.as_str()), Some("Hel"));
    typed(&mut run, &[key(egui::Key::A, egui::Modifiers::COMMAND), key(egui::Key::Backspace, egui::Modifiers::NONE)]);
    assert_eq!(texts(&run)[0]["text"], "");
    typed(&mut run, &[key(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert!(!run.draw.text.active());
    assert!(texts(&run).is_empty(), "text emptied while typing goes away");
    assert_eq!(run.store.undo_label(), Some("Remove empty text"));
}

#[test]
fn a_double_click_on_text_with_select_types_into_it_and_a_single_click_does_not() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Text, &text_pointer(60.0, 60.0, 0.0), &mut cx);
    }
    typed(&mut run, &[egui::Event::Text("abc".into()), key(egui::Key::Escape, egui::Modifiers::NONE)]);
    let id = texts(&run)[0]["id"].as_str().unwrap().to_string();
    run.store.set_ui_with(|ui| ui.tool = "select".into());
    // One click picks it up and nothing is typed into.
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Select(super::select::Way::Box), &text_pointer(75.0, 90.0, 5000.0), &mut cx);
        draw.up(&text_pointer(75.0, 90.0, 5010.0), &mut cx);
    }
    assert!(!run.draw.text.active());
    // The second click, close in time and place, opens it for typing: the Text tool takes over.
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Select(super::select::Way::Box), &text_pointer(75.0, 90.0, 5200.0), &mut cx);
        draw.up(&text_pointer(75.0, 90.0, 5210.0), &mut cx);
    }
    assert_eq!(run.draw.text.session.as_ref().and_then(|s| s.id.clone()), Some(id));
    assert_eq!(run.store.ui().tool, "text");
    typed(&mut run, &[egui::Event::Text("Z".into())]);
    assert!(texts(&run)[0]["text"].as_str().unwrap().contains('Z'));
}

/// A press and letting go with a tool, with moves between.
fn tap(run: &mut Run, tool: Tool, e: ToolPointer, moves: &[ToolPointer]) {
    let (mut cx, draw) = run.cx(1.0);
    draw.down(tool, &e, &mut cx);
    for m in moves {
        draw.move_to(m, &mut cx);
    }
    draw.up(moves.last().unwrap_or(&e), &mut cx);
}

fn picked(run: &Run) -> (usize, usize) {
    let s = run.draw.text.session.as_ref().expect("typing");
    (s.anchor, s.caret)
}

#[test]
fn words_are_highlighted_from_just_outside_either_end() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    tap(&mut run, Tool::Text, text_pointer(100.0, 60.0, 0.0), &[]);
    typed(&mut run, &[egui::Event::Text("hello".into())]);
    let b = fl_text::draw::prepared(&texts(&run)[0]).layout.bbox;
    let p = |x: f64, t: f64| text_pointer(x, 85.0, t);
    let (left, right) = (100.0 + b.x, 100.0 + b.x + b.w);
    // Right to left, from a little past the last letter to a little before the first; then the other way.
    tap(&mut run, Tool::Text, p(right + 15.0, 1000.0), &[p(right - 30.0, 1100.0), p(left - 15.0, 1200.0)]);
    let ends = |run: &Run| { let s = run.draw.text.session.as_ref().unwrap(); (s.anchor, s.caret) };
    assert_eq!(ends(&run), (5, 0));
    tap(&mut run, Tool::Text, p(left - 15.0, 3000.0), &[p(right + 15.0, 3200.0)]);
    assert_eq!(ends(&run), (0, 5));
    // The same with the text not yet opened.
    typed(&mut run, &[key(egui::Key::Escape, egui::Modifiers::NONE)]);
    tap(&mut run, Tool::Text, p(right + 15.0, 5000.0), &[p(left - 15.0, 5200.0)]);
    assert_eq!(ends(&run), (5, 0));
    // Well away from the letters is still a new text.
    tap(&mut run, Tool::Text, p(right + 60.0, 7000.0), &[]);
    assert!(run.draw.text.session.as_ref().unwrap().id.is_none());
}

#[test]
fn a_double_click_in_text_takes_the_word_a_triple_click_all_of_it_and_shift_the_stretch_between() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    tap(&mut run, Tool::Text, text_pointer(60.0, 60.0, 0.0), &[]);
    typed(&mut run, &[egui::Event::Text("hello big".into()), key(egui::Key::Enter, egui::Modifiers::NONE), egui::Event::Text("world".into())]);
    let p = |x: f64, t: f64| text_pointer(x, 85.0, t);
    // One, two, three clicks; a shaky hand on the last two changes nothing.
    tap(&mut run, Tool::Text, p(80.0, 1000.0), &[]);
    assert_eq!(picked(&run).0, picked(&run).1, "a caret");
    tap(&mut run, Tool::Text, p(80.0, 1150.0), &[p(82.0, 1160.0)]);
    assert_eq!(picked(&run), (0, 5), "the word");
    tap(&mut run, Tool::Text, p(80.0, 1300.0), &[p(84.0, 1310.0)]);
    assert_eq!(picked(&run), (0, 15), "all of it, every line");
    tap(&mut run, Tool::Text, p(80.0, 1450.0), &[]);
    assert_eq!(picked(&run), (0, 15), "one more click keeps it");
    // A slow click is a first click again, and dragging on from a double click takes whole words.
    tap(&mut run, Tool::Text, p(80.0, 3000.0), &[]);
    assert_eq!(picked(&run).0, picked(&run).1);
    tap(&mut run, Tool::Text, p(80.0, 3150.0), &[p(400.0, 3200.0)]);
    assert_eq!(picked(&run), (0, 9));
    // Shift keeps the other end, however quick it is.
    tap(&mut run, Tool::Text, p(60.0, 5000.0), &[]);
    let mut e = p(140.0, 5100.0);
    e.shift = true;
    tap(&mut run, Tool::Text, e, &[]);
    assert!(picked(&run).0 == 0 && (2..5).contains(&picked(&run).1), "{:?}", picked(&run));
    // Typing takes the place of everything a triple click picked.
    for t in [7000.0, 7100.0, 7200.0] {
        tap(&mut run, Tool::Text, p(80.0, t), &[]);
    }
    typed(&mut run, &[egui::Event::Text("Z".into()), key(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert_eq!(texts(&run)[0]["text"], "Z");
    // With Select: two clicks open it, a third picks everything.
    let select = Tool::Select(super::select::Way::Box);
    run.store.set_ui_with(|ui| ui.tool = "select".into());
    tap(&mut run, select, p(72.0, 9000.0), &[]);
    tap(&mut run, select, p(72.0, 9150.0), &[]);
    tap(&mut run, Tool::Text, p(72.0, 9300.0), &[]);
    assert_eq!(picked(&run), (0, 1));
}

#[test]
fn a_click_on_text_types_into_it_and_the_options_change_the_picked_text() {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Text, &text_pointer(60.0, 60.0, 0.0), &mut cx);
    }
    typed(&mut run, &[egui::Event::Text("abc".into()), key(egui::Key::Escape, egui::Modifiers::NONE)]);
    let id = texts(&run)[0]["id"].as_str().unwrap().to_string();
    // A click on it (its box starts at the click and the baseline is 38 below) types into it, caret near the click.
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Text, &text_pointer(75.0, 90.0, 1000.0), &mut cx);
        draw.up(&text_pointer(75.0, 90.0, 1010.0), &mut cx);
    }
    assert_eq!(run.draw.text.session.as_ref().and_then(|s| s.id.clone()), Some(id.clone()));
    typed(&mut run, &[egui::Event::Text("Z".into())]);
    let t = texts(&run)[0]["text"].as_str().unwrap().to_string();
    assert!(t.contains('Z') && t.len() == 4, "{t}");
    // The options act on the picked text in one named step.
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(vec![id.clone()]), ..Default::default() });
    super::text_ops::update_texts(&mut run.store, "Text size", Some(format!("text-size-{id}")), None, |t| t["size"] = json!(72)).unwrap();
    assert_eq!(texts(&run)[0]["size"], 72);
    assert_eq!(run.store.undo_label(), Some("Text size"));
    super::text_ops::add_animator(&mut run.store, fl_text::anim::Kind::Fade, None).unwrap();
    assert_eq!(texts(&run)[0]["animators"][0]["kind"], "fade");
    let aid = texts(&run)[0]["animators"][0]["id"].as_str().unwrap().to_string();
    super::text_ops::remove_animator(&mut run.store, &id, &aid).unwrap();
    assert!(texts(&run)[0].get("animators").is_none());
    // Convert to shapes: the text becomes one fill that is selected, in one step.
    let said = super::text_ops::convert_selected(&mut run.store, &fl_text::kind::kinds());
    assert_eq!(said, "");
    assert!(texts(&run).is_empty());
    assert_eq!(run.store.undo_label(), Some("Convert text to shapes"));
}

// ---------------------------------------------------------------- draw anywhere: a stroke goes on the kind of layer it writes

fn pair_doc() -> Value {
    json!({
        "id": "d", "name": "Pairs", "width": 64, "height": 48, "fps": 12, "length": 8, "background": "#ffffff",
        "layers": [
            {"id": "A", "name": "Ink", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 4, "drawingId": "v1"}, {"id": "c2", "start": 4, "length": 4, "drawingId": "v2"}]},
            {"id": "L", "name": "Locked", "kind": "vector", "visible": true, "locked": true, "opacity": 1, "cels": [{"id": "c3", "start": 0, "length": 8, "drawingId": "v3"}]}
        ],
        "drawings": {"v1": {"id": "v1", "kind": "vector", "shapes": []}, "v2": {"id": "v2", "kind": "vector", "shapes": []}, "v3": {"id": "v3", "kind": "vector", "shapes": []}}
    })
}

fn press(run: &mut Run, tool: &str, at: f64) {
    use fl_pen::stream::Out;
    let p = text_pointer(at, at, 1000.0);
    let (mut cx, draw) = run.cx(1.0);
    draw.apply(&[Out::Down { ptr: p, tool: tool.into(), restore: None, pick: false, right_click: false, filtered: false, meaning: None }], &mut cx);
    run.hints.append(&mut run.draw.hints);
    run.says.append(&mut run.draw.says);
}

fn anywhere_run() -> Run {
    let mut run = Run::new(&pair_doc());
    fl_doc::settle::add_app_settlers(&mut run.store);
    for (t, l) in [("brush", vec!["vector", "pixel"]), ("shade", vec!["pixel"]), ("eraser", vec!["vector", "pixel"])] {
        run.draw.tool_layers.insert(t.into(), l.into_iter().map(String::from).collect());
    }
    anywhere::forget_told();
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("A".into())), ..Default::default() });
    run
}

fn layer_kinds(run: &Run) -> Vec<String> {
    list(run.store.doc(), "layers").iter().map(|l| format!("{}:{}", fl_doc::jv::s_or_empty(l, "name"), fl_doc::jv::s_or_empty(l, "kind"))).collect()
}

#[test]
fn a_stroke_for_the_other_kind_makes_the_other_half_and_goes_on_it() {
    let mut run = anywhere_run();
    press(&mut run, "shade", 10.0);
    assert_eq!(layer_kinds(&run), ["Ink:vector", "Ink (pixels):pixel", "Locked:vector"]);
    let made = fl_doc::jv::s_or_empty(&list(run.store.doc(), "layers")[1], "id").to_string();
    assert_eq!(run.store.ui().active_layer_id.as_deref(), Some(made.as_str()), "you are on it");
    // The first time a stroke makes a layer, it says so, and what Undo will do.
    assert_eq!(run.says.len(), 1);
    assert!(run.says[0].contains("Ink (pixels)") && run.says[0].contains("Undo takes back the layer"), "{:?}", run.says);
}

#[test]
fn a_tool_for_both_kinds_follows_the_layer() {
    let mut run = anywhere_run();
    press(&mut run, "brush", 10.0);
    assert_eq!(layer_kinds(&run).len(), 2, "shapes on the vector layer");
    press(&mut run, "shade", 10.0);
    let pixels = run.store.ui().active_layer_id.clone();
    press(&mut run, "brush", 20.0);
    assert_eq!(run.store.ui().active_layer_id, pixels, "pixels on the pixel half, and you stay there");
}

#[test]
fn a_tool_that_only_draws_pixels_goes_to_the_pixel_half_and_a_second_press_stays_there() {
    let mut run = anywhere_run();
    press(&mut run, "shade", 10.0);
    assert_eq!(layer_kinds(&run)[1], "Ink (pixels):pixel");
    let n = layer_kinds(&run).len();
    press(&mut run, "shade", 20.0);
    // The first press drew nothing, so the layer it made is taken back before the next one starts, and made again: one layer, not two.
    assert_eq!(layer_kinds(&run).len(), n);
}

#[test]
fn a_tool_that_works_on_what_is_there_never_makes_a_layer() {
    let mut run = anywhere_run();
    press(&mut run, "eraser", 10.0);
    press(&mut run, "brush", 10.0);
    assert_eq!(layer_kinds(&run).len(), 2, "the brush draws vectors on a vector layer");
}

#[test]
fn a_locked_layer_refuses_and_changes_nothing() {
    let mut run = anywhere_run();
    run.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("L".into())), ..Default::default() });
    let before = run.store.doc().clone();
    press(&mut run, "shade", 10.0);
    assert_eq!(*run.store.doc(), before);
    assert_eq!(run.hints, ["This layer is locked. Unlock it in the timeline to draw on it."]);
}

#[test]
fn someone_who_said_dont_make_layers_for_me_is_given_the_reason_and_no_layer() {
    let mut run = anywhere_run();
    run.choices.set_choice("toggle.makeLayer", Some("tell"));
    press(&mut run, "shade", 10.0);
    assert_eq!(layer_kinds(&run).len(), 2);
    assert!(run.hints[0].starts_with("There is no pixel layer next to \"Ink\" yet."), "{:?}", run.hints);
}

fn blank_doc() -> Value {
    json!({ "format": "frameling", "version": 5, "lineage": true, "id": "d", "name": "T", "width": 400, "height": 300, "fps": 12, "length": 24, "background": "#ffffff",
        "layers": [{ "id": "l1", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c1", "start": 0, "length": 24, "drawingId": "d1" }] }],
        "drawings": { "d1": { "id": "d1", "kind": "vector", "shapes": [] } }, "clips": [], "markers": [], "swatches": [] })
}

/// Hold to tidy: a circle drawn with the pen held still at the end becomes a clean circle, as a step of its own, and Undo gives the line back.
#[test]
fn a_circle_held_still_is_tidied_as_its_own_step() {
    let mut run = Run::new(&blank_doc());
    run.choices.set_choice("draw.holdToTidy", Some("on"));
    run.draw.settings.hold_ms = 300.0;
    run.store.set_ui_with(|u| u.tool = "brush".into());
    let at = |i: usize| {
        let a = i as f64 / 60.0 * std::f64::consts::TAU;
        mouse(200.0 + 80.0 * a.cos(), 150.0 + 80.0 * a.sin())
    };
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Brush, &at(0), &mut cx);
        for i in 1..=60 {
            draw.move_to(&at(i), &mut cx);
        }
    }
    // The pen stays still: the clean shape comes up once the wait is over.
    std::thread::sleep(std::time::Duration::from_millis(350));
    run.settle();
    assert!(run.hints.iter().any(|h| h.starts_with("A circle")), "{:?}", run.hints);
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.up(&at(60), &mut cx);
    }
    run.settle();
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0]["type"], "path", "the line became a path");
    assert_eq!(run.draw.tidied, vec!["Tidied into a circle.".to_string()]);
    let (undo, _) = run.store.history_list();
    let names: Vec<String> = labels(&undo);
    assert!(names.ends_with(&["Draw stroke".to_string(), "Tidy into a shape".to_string()]), "{names:?}");
    run.store.undo();
    assert_eq!(active_shapes(run.store_ref())[0]["type"], "stroke", "Undo gives the line back");
}

#[test]
fn with_it_off_a_held_line_stays_as_drawn() {
    let mut run = Run::new(&blank_doc());
    run.choices.set_choice("draw.holdToTidy", Some("off"));
    run.draw.settings.hold_ms = 300.0;
    let at = |i: usize| {
        let a = i as f64 / 60.0 * std::f64::consts::TAU;
        mouse(200.0 + 80.0 * a.cos(), 150.0 + 80.0 * a.sin())
    };
    run.store.set_ui_with(|u| u.tool = "brush".into());
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Brush, &at(0), &mut cx);
        for i in 1..=60 {
            draw.move_to(&at(i), &mut cx);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(350));
    run.settle();
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.up(&at(60), &mut cx);
    }
    assert_eq!(active_shapes(run.store_ref())[0]["type"], "stroke");
    assert!(run.draw.tidied.is_empty());
}

/// The pencil's Clean line: a wobbly drag becomes a stroked path of a few curves, in one step called "Draw clean line".
#[test]
fn the_pencil_can_draw_a_clean_line() {
    let mut run = Run::new(&blank_doc());
    run.draw.settings.pencil_clean = true;
    run.store.set_ui_with(|u| u.tool = "pencil".into());
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Pencil, &mouse(20.0, 100.0), &mut cx);
        for i in 1..=50 {
            let x = 20.0 + i as f64 * 6.0;
            draw.move_to(&mouse(x, 100.0 + (i as f64 * 0.7).sin() * 1.5 + (x / 300.0 * std::f64::consts::PI).sin() * 30.0), &mut cx);
        }
        draw.up(&mouse(320.0, 100.0), &mut cx);
    }
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0]["type"], "path");
    assert_eq!(shapes[0]["stroke"]["width"], 2);
    let n = shapes[0]["paths"][0]["points"].as_array().unwrap().len();
    assert!((2..=20).contains(&n), "{n} points, from 51");
    let (undo, _) = run.store.history_list();
    assert_eq!(labels(&undo).last().map(String::as_str), Some("Draw clean line"));
}

/// The pencil's tip on a vector layer: round is the plain line, square and chisel are a flat pen nib swept along the drag, and a clean
/// line with a square tip has square ends.
#[test]
fn the_pencil_draws_with_the_tip_that_was_picked() {
    use fl_doc::tool_options::PencilTip;
    let drag = |tip: PencilTip, clean: bool| {
        let mut run = Run::new(&blank_doc());
        run.draw.settings.pencil_tip = tip;
        run.draw.settings.pencil_clean = clean;
        run.draw.settings.pencil_size = 10.0;
        run.store.set_ui_with(|u| u.tool = "pencil".into());
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.down(Tool::Pencil, &mouse(40.0, 100.0), &mut cx);
            for i in 1..=10 {
                draw.move_to(&mouse(40.0 + i as f64 * 10.0, 100.0), &mut cx);
            }
            draw.up(&mouse(140.0, 100.0), &mut cx);
        }
        active_shapes(run.store_ref())
    };
    let round = drag(PencilTip::Round, false);
    assert_eq!(round.len(), 1);
    assert!(round[0]["brush"].get("tip").is_none(), "round is today's plain line");
    for (tip, thin) in [(PencilTip::Square, 1.0), (PencilTip::Chisel, 0.25)] {
        let s = drag(tip, false);
        assert_eq!(s.len(), 1, "{tip:?}");
        let t = &s[0]["brush"]["tip"];
        assert_eq!((t["kind"].as_str(), t["flat"].as_bool(), t["roundness"].as_f64()), (Some("nib"), Some(true), Some(thin)), "{tip:?}");
    }
    let square_clean = drag(PencilTip::Square, true);
    assert_eq!((square_clean[0]["type"].as_str(), square_clean[0]["stroke"]["cap"].as_str(), square_clean[0]["stroke"]["join"].as_str()), (Some("path"), Some("square"), Some("miter")));
    let chisel_clean = drag(PencilTip::Chisel, true);
    assert_eq!(chisel_clean[0]["type"], "stroke", "the chisel draws by hand even with Clean line on");
}

/// The ring over the canvas shows the tip's own shape: no corners for round, a square, and a thin tilted box for the chisel.
#[test]
fn the_tip_ring_has_the_tips_shape() {
    use fl_doc::tool_options::PencilTip;
    assert!(pencil_tip_corners(PencilTip::Round, 0.0, 0.0, 10.0).is_none());
    let sq = pencil_tip_corners(PencilTip::Square, 50.0, 50.0, 10.0).unwrap();
    assert_eq!(sq.len(), 4);
    for (p, e) in sq.iter().zip([[40.0, 40.0], [60.0, 40.0], [60.0, 60.0], [40.0, 60.0]]) {
        assert!((p[0] - e[0]).abs() < 1e-9 && (p[1] - e[1]).abs() < 1e-9, "{p:?} vs {e:?}");
    }
    let ch = pencil_tip_corners(PencilTip::Chisel, 0.0, 0.0, 10.0).unwrap();
    let long = ((ch[1][0] - ch[0][0]).powi(2) + (ch[1][1] - ch[0][1]).powi(2)).sqrt();
    let short = ((ch[2][0] - ch[1][0]).powi(2) + (ch[2][1] - ch[1][1]).powi(2)).sqrt();
    assert!((long - 20.0).abs() < 1e-9 && (short - 5.0).abs() < 1e-9, "{long} by {short}");
    assert!(ch[1][1] < ch[0][1], "the long edge rises to the right, held at an angle");
}

/// Shapes on a perspective plane: with a vanishing point showing, a box dragged below the horizon lies on the floor (its far edges run to the
/// point); with "Flat" chosen, with the guides hidden, or with Ctrl held it stays a plain box.
#[test]
fn a_rectangle_below_the_horizon_lies_on_the_floor() {
    let mut doc = blank_doc();
    doc["perspective"] = json!({"points": [{"x": 200, "y": 60}]});
    let drag = |run: &mut Run, ctrl: bool| {
        run.store.set_ui_with(|u| {
            u.tool = "rect".into();
            u.fill_color = Some("#ff0000".into());
        });
        let (mut cx, draw) = run.cx(1.0);
        let p = |x: f64, y: f64| ToolPointer { modifier: ctrl, ..mouse(x, y) };
        draw.down(Tool::of("rect").unwrap(), &p(100.0, 150.0), &mut cx);
        draw.move_to(&p(220.0, 220.0), &mut cx);
        draw.up(&p(220.0, 220.0), &mut cx);
    };
    let corners = |run: &Run| -> Vec<(f64, f64)> { active_shapes(run.store_ref()).last().unwrap()["paths"][0]["points"].as_array().unwrap().iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect() };
    let mut run = Run::new(&doc);
    run.draw.snap.perspective = true;
    drag(&mut run, false);
    let c = corners(&run);
    assert_eq!(c.len(), 4);
    // The dragged corners stay, and the other two sit where the edges through them cross: level at the top, running to the point.
    let near = |p: &(f64, f64), x: f64, y: f64| (p.0 - x).abs() < 1e-6 && (p.1 - y).abs() < 1e-6;
    assert!(c.iter().any(|p| near(p, 100.0, 150.0)) && c.iter().any(|p| near(p, 220.0, 220.0)), "{c:?}");
    assert!(c.iter().any(|p| (p.0 - 100.0).abs() > 1e-3 && (p.0 - 220.0).abs() > 1e-3), "a box lying on the floor has slanted sides: {c:?}");
    // Ctrl lets go of the guides: a plain box.
    let mut flat = Run::new(&doc);
    flat.draw.snap.perspective = true;
    drag(&mut flat, true);
    let f = corners(&flat);
    assert!(f.iter().all(|p| p.0 == 100.0 || p.0 == 220.0), "{f:?}");
    // The guides hidden: a plain box too.
    let mut hidden = Run::new(&doc);
    hidden.draw.snap.perspective = false;
    drag(&mut hidden, false);
    assert!(corners(&hidden).iter().all(|p| p.0 == 100.0 || p.0 == 220.0));
    // Flat chosen: a plain box.
    let mut chose = Run::new(&doc);
    chose.draw.snap.perspective = true;
    chose.draw.shape.plane = fl_geom::perspective_plane::PlaneChoice::Flat;
    drag(&mut chose, false);
    assert!(corners(&chose).iter().all(|p| p.0 == 100.0 || p.0 == 220.0));
}

/// The user's report: on a new sprite sheet, one pencil stroke held down from top left to top right to bottom right lost a part. Inside
/// one sprite every part lands (what went missing was the part over the next artboard, see `open_board_under_press`).
#[test]
fn a_pencil_stroke_on_a_new_sprite_sheet_keeps_every_part() {
    let mut blobs = fl_format::load::Blobs::new();
    let doc = crate::app::files::new_doc::new_sprite_doc(crate::app::files::new_doc::Way::Sheet, 16.0, 16.0, &mut blobs).unwrap();
    let mut run = Run::new(&doc);
    for (k, v) in blobs.iter() {
        run.store.blobs.insert(k.clone(), v.clone());
    }
    let layer = list(run.store.doc(), "layers")[0].clone();
    run.store.set_ui_with(|ui| ui.active_layer_id = Some(fl_doc::jv::s_or_empty(&layer, "id").to_string()));
    let (w, h) = (run.store.doc()["width"].as_f64().unwrap(), run.store.doc()["height"].as_f64().unwrap());
    let ps = layer["pixelSize"].as_f64().unwrap_or(1.0);
    // Top left to top right to bottom right, a sample every few pixels as a held mouse gives.
    let (a, b) = (ps * 1.5, w - ps * 1.5);
    let mut pts = Vec::new();
    let steps = 40;
    for i in 0..=steps {
        pts.push(mouse(a + (b - a) * i as f64 / steps as f64, a));
    }
    for i in 1..=steps {
        pts.push(mouse(b, a + (h - ps * 1.5 - a) * i as f64 / steps as f64));
    }
    run.stroke("pencil", &pts, 1.0, false);
    let doc = run.store.doc().clone();
    let l = list(&doc, "layers")[0].clone();
    let cel = list(&l, "cels").iter().find(|c| c["start"].as_f64() == Some(0.0)).cloned().unwrap();
    let d = fl_format::packed::drawing(&doc, fl_doc::jv::s_or_empty(&cel, "drawingId")).unwrap().into_owned();
    let (gw, gh) = crate::app::draw::dab::pixel_grid(&doc, &l);
    let grid = fl_doc::tiles::edit::grid_pixels(&d, &run.store.blobs, gw, gh);
    let on = |x: usize, y: usize| grid[(y * gw + x) * 4 + 3] > 0;
    let (last_x, last_y) = (gw - 2, gh - 2);
    assert!(on(1, 1), "top left");
    assert!(on(gw / 2, 1), "the middle of the top");
    // A real corner keeps its corner pixel: pixel perfect only takes the elbows out of staircase steps.
    assert!(on(last_x - 1, 1) && on(last_x, 2) && on(last_x, 1), "top right, round the corner");
    assert!(on(last_x, gh / 2), "the middle of the right side");
    assert!(on(last_x, last_y), "bottom right");
}

/// A new sprite sheet (three boards side by side) with the first board open and its layer picked.
fn sheet_run() -> Run {
    sheet_run_with(|_| {})
}

/// `sheet_run`, with the document changed first.
fn sheet_run_with(change: impl FnOnce(&mut Value)) -> Run {
    let mut blobs = fl_format::load::Blobs::new();
    let mut doc = crate::app::files::new_doc::new_sprite_doc(crate::app::files::new_doc::Way::Sheet, 16.0, 16.0, &mut blobs).unwrap();
    change(&mut doc);
    let mut run = Run::new(&doc);
    for (k, v) in blobs.iter() {
        run.store.blobs.insert(k.clone(), v.clone());
    }
    let layer = list(run.store.doc(), "layers")[0].clone();
    run.store.set_ui_with(|ui| ui.active_layer_id = Some(fl_doc::jv::s_or_empty(&layer, "id").to_string()));
    run
}

/// Which art pixels of a board's first layer, at the first frame, hold something, and the size of its grid.
fn board_lit(run: &Run, board: &str) -> (Vec<bool>, usize, usize) {
    let doc = run.store.doc().clone();
    let c = fl_doc::boards::content_of(&doc, board).unwrap();
    let l = list(&c, "layers")[0].clone();
    let cel = list(&l, "cels").iter().find(|c| c["start"].as_f64() == Some(0.0)).cloned().unwrap();
    let d = fl_format::packed::drawing(&doc, fl_doc::jv::s_or_empty(&cel, "drawingId")).unwrap().into_owned();
    let (gw, gh) = crate::app::draw::dab::pixel_grid(&doc, &l);
    let grid = fl_doc::tiles::edit::grid_pixels(&d, &run.store.blobs, gw, gh);
    (grid.chunks(4).map(|p| p[3] > 0).collect(), gw, gh)
}

/// A line along art row 3 from the open board, over the whole of the next one, on to a few pixels into the third. A sample every `step`
/// document pixels (a held mouse), so none of them need land on the middle board.
fn along_the_top(run: &Run, step: f64) -> (Vec<ToolPointer>, Vec<crate::app::draw::across::Rect>) {
    let rects = crate::app::draw::across::others(run.store.doc());
    assert_eq!(rects.len(), 2, "a sheet starts with three boards");
    let ps = list(run.store.doc(), "layers")[0]["pixelSize"].as_f64().unwrap();
    let (x0, x1, y) = (ps * 1.5, rects[1].x + ps * 6.5, ps * 3.5);
    let n = ((x1 - x0) / step).ceil() as usize;
    let pts = (0..=n).map(|i| mouse(x0 + (x1 - x0) * i as f64 / n as f64, y)).collect();
    (pts, rects)
}

/// The report: a stroke that runs off the board it began on carries on onto each board it crosses, each part on that board's own layer.
#[test]
fn a_pencil_stroke_carries_on_over_each_board_it_crosses() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    let (a, gw, _) = board_lit(&run, "artboard-1");
    let (b, _, _) = board_lit(&run, &rects[0].id);
    let (c, _, _) = board_lit(&run, &rects[1].id);
    assert!((1..gw).all(|x| a[3 * gw + x]) && !a[3 * gw], "the first board: from where the press began to its edge");
    assert!((0..gw).all(|x| b[3 * gw + x]), "the middle board: the whole way across");
    assert!((0..=6).all(|x| c[3 * gw + x]) && !c[3 * gw + 7], "the last board: from its edge to where the pen lifted");
    assert_eq!(a.iter().filter(|p| **p).count(), gw - 1, "nothing but the line");
    assert_eq!(b.iter().filter(|p| **p).count(), gw);
    assert_eq!(c.iter().filter(|p| **p).count(), 7);
}

/// One long step (a fast flick) from the first board to the last still paints the board in between.
#[test]
fn a_fast_flick_over_a_board_still_paints_it() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &[pts[0], *pts.last().unwrap()], 1.0, false);
    let (b, gw, _) = board_lit(&run, &rects[0].id);
    let (c, _, _) = board_lit(&run, &rects[1].id);
    assert!((0..gw).all(|x| b[3 * gw + x]), "the board the flick jumped over");
    assert!((0..=6).all(|x| c[3 * gw + x]));
}

/// Undo takes the whole stroke back in one step, Redo puts every part back.
#[test]
fn undo_takes_every_part_of_a_stroke_across_boards_back_at_once() {
    let mut run = sheet_run();
    let before = run.store.doc()["drawings"].clone();
    let steps = run.store.history_list().0.len();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step for the whole stroke");
    let drawn = [board_lit(&run, "artboard-1").0, board_lit(&run, &rects[0].id).0, board_lit(&run, &rects[1].id).0];
    run.store.undo();
    assert_eq!(run.store.doc()["drawings"], before, "every board is as it was");
    run.store.redo();
    assert_eq!([board_lit(&run, "artboard-1").0, board_lit(&run, &rects[0].id).0, board_lit(&run, &rects[1].id).0], drawn);
}

/// A stroke that stays on its own board writes nothing to the others, and is one step as before.
#[test]
fn a_stroke_inside_one_board_leaves_the_others_alone() {
    let mut run = sheet_run();
    let steps = run.store.history_list().0.len();
    let rects = crate::app::draw::across::others(run.store.doc());
    let pts: Vec<ToolPointer> = (0..10).map(|i| mouse(1.25 + i as f64, 3.5)).collect();
    run.stroke("pencil", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1);
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p));
    assert!(board_lit(&run, &rects[1].id).0.iter().all(|p| !p));
}

/// The eraser rubs out across boards the same way.
#[test]
fn the_eraser_carries_on_over_each_board_too() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    let steps = run.store.history_list().0.len();
    run.stroke("eraser", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    for id in ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()] {
        assert!(board_lit(&run, id).0.iter().all(|p| !p), "{id} is clear");
    }
}

/// A board that was just made has a layer with nothing on it yet: the stroke makes its first key there, in the same one undo step.
#[test]
fn a_board_with_an_empty_layer_gets_its_first_key_from_the_stroke() {
    let mut run = sheet_run_with(|doc| {
        doc["artboards"][1]["content"]["layers"][0]["cels"] = serde_json::json!([]);
    });
    let steps = run.store.history_list().0.len();
    let before = run.store.doc().clone();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let (b, gw, _) = board_lit(&run, &rects[0].id);
    assert!((0..gw).all(|x| b[3 * gw + x]), "the empty board got the line");
    run.store.undo();
    assert_eq!(run.store.doc()["drawings"], before["drawings"]);
    assert_eq!(run.store.doc()["artboards"], before["artboards"], "and the key is gone");
}

/// The pixel brush too.
#[test]
fn the_pixel_brush_carries_on_over_each_board_too() {
    let mut run = sheet_run();
    let steps = run.store.history_list().0.len();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke(crate::app::draw::dab::TOOL_ID, &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let (b, gw, _) = board_lit(&run, &rects[0].id);
    let (c, _, _) = board_lit(&run, &rects[1].id);
    assert!((0..gw).any(|x| b[3 * gw + x]), "the middle board has paint on the line");
    assert!((0..=5).any(|x| c[3 * gw + x]), "so has the last one");
    run.store.undo();
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p) && board_lit(&run, &rects[1].id).0.iter().all(|p| !p), "and Undo clears them");
}

/// Which art pixels of a board's first layer hold something at `frame`, as colours, and the size of its grid.
fn board_px(run: &Run, board: &str, frame: f64) -> (Vec<[u8; 4]>, usize, usize) {
    let doc = run.store.doc().clone();
    let c = fl_doc::boards::content_of(&doc, board).unwrap();
    let l = list(&c, "layers")[0].clone();
    let (gw, gh) = crate::app::draw::dab::pixel_grid(&doc, &l);
    let Some(i) = fl_doc::doc::cel_at(&l, frame) else { return (vec![[0; 4]; gw * gh], gw, gh) };
    let d = fl_format::packed::drawing(&doc, fl_doc::jv::s_or_empty(&list(&l, "cels")[i], "drawingId")).unwrap().into_owned();
    let grid = fl_doc::tiles::edit::grid_pixels(&d, &run.store.blobs, gw, gh);
    (grid.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(), gw, gh)
}

/// The cels of a board's first layer.
fn board_cels(run: &Run, board: &str) -> Vec<Value> {
    let c = fl_doc::boards::content_of(run.store.doc(), board).unwrap();
    list(&list(&c, "layers")[0], "cels").to_vec()
}

/// A stroke with the pen still down: the press and the moves, no lift.
fn hold(run: &mut Run, tool: &str, ptrs: &[ToolPointer]) {
    let t = Tool::of(tool).unwrap();
    let (mut cx, draw) = run.cx(1.0);
    cx.store.set_ui_with(|ui| ui.tool = tool.to_string());
    draw.down(t, &ptrs[0], &mut cx);
    for p in &ptrs[1..] {
        draw.move_to(p, &mut cx);
    }
}

/// Lets go of a held stroke.
fn release(run: &mut Run, at: &ToolPointer) {
    let (mut cx, draw) = run.cx(1.0);
    draw.up(at, &mut cx);
    run.settle();
}

/// The eraser's picture on the other boards: while the pen is down, the old drawing of each board it reaches is left off the page, so
/// the rubbed out pixels really vanish there as they do on the open board (not only once the pen lifts).
#[test]
fn the_erasers_preview_hides_the_old_drawing_on_every_board_it_reaches() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    hold(&mut run, "eraser", &pts[..pts.len() - 1]);
    let live = run.draw.across_live();
    assert_eq!(live.len(), 2, "a picture for each board beside the open one");
    let doc = run.store.doc().clone();
    for (board, (sess, off)) in rects.iter().zip(&live) {
        let c = fl_doc::boards::content_of(&doc, &board.id).unwrap();
        let cel = &list(&list(&c, "layers")[0], "cels")[0];
        assert_eq!(sess.borrow().hide.as_deref(), Some(fl_doc::jv::s_or_empty(cel, "drawingId")), "{} is left off the page", board.id);
        assert_eq!((off.0, off.1), (board.x, board.y), "and the picture sits on that board");
    }
    assert!(run.draw.px.live().is_some(), "the open board's own picture as well");
    release(&mut run, pts.last().unwrap());
    for id in ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()] {
        assert!(board_lit(&run, id).0.iter().all(|p| !p), "{id} is clear");
    }
}

/// A sprite sheet whose boards each hold one drawing over frames 0 to 3 (`auto`: as a hold the timeline made, else one the person
/// stretched), with the second frame shown.
fn held_run(auto: bool) -> Run {
    let run = sheet_run_with(|doc| {
        let hold = |layer: &mut Value| {
            let first = layer["cels"][0]["drawingId"].clone();
            let mut cel = serde_json::json!({"id": "held", "start": 0, "length": 4, "drawingId": first});
            if auto {
                cel["autoHold"] = serde_json::json!(true);
            }
            layer["cels"] = serde_json::json!([cel]);
        };
        hold(&mut doc["layers"][0]);
        for b in 1..3 {
            hold(&mut doc["artboards"][b]["content"]["layers"][0]);
        }
    });
    run.choices.set_choice("draw.heldFrame", Some("new-key"));
    run.choices.set_choice("draw.sharedDrawing", Some("everywhere"));
    run
}

fn at_frame(run: &mut Run, frame: f64) {
    run.store.set_ui_with(|ui| ui.frame = frame);
}

/// A stroke on a later frame of an automatic hold starts a new drawing there on every board it crosses (the earlier part of the hold
/// keeps what it had), as the open board's own edit does.
#[test]
fn a_stroke_on_a_later_frame_of_an_automatic_hold_starts_a_new_drawing_on_each_board() {
    let mut run = held_run(true);
    at_frame(&mut run, 2.0);
    let (pts, rects) = along_the_top(&run, 1.25);
    let ids = ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()];
    let before: Vec<String> = ids.iter().map(|id| fl_doc::jv::s_or_empty(&board_cels(&run, id)[0], "drawingId").to_string()).collect();
    run.stroke("pencil", &pts, 1.0, false);
    for (id, old) in ids.iter().zip(&before) {
        let cels = board_cels(&run, id);
        assert_eq!(cels.len(), 2, "{id}: the hold is cut in two");
        assert_eq!((cels[0]["start"].as_f64(), cels[0]["length"].as_f64(), fl_doc::jv::s_or_empty(&cels[0], "drawingId")), (Some(0.0), Some(2.0), old.as_str()), "{id}: the earlier frames keep their drawing");
        assert_eq!((cels[1]["start"].as_f64(), cels[1]["length"].as_f64()), (Some(2.0), Some(2.0)), "{id}: a new key from this frame to the end");
        assert!(cels[1]["autoHold"].as_bool() == Some(true) && cels[1]["drawingId"] != cels[0]["drawingId"], "{id}: still held, on a drawing of its own");
        assert!(board_px(&run, id, 0.0).0.iter().all(|p| p[3] == 0), "{id}: frame 0 is untouched");
        assert!(board_px(&run, id, 2.0).0.iter().any(|p| p[3] > 0), "{id}: frame 2 has the line");
        assert!(board_px(&run, id, 3.0).0.iter().any(|p| p[3] > 0), "{id}: and so does the rest of the hold");
    }
}

/// On a hold the person stretched, the remembered answer to "drawing on a held frame" decides for every board: a new drawing from a
/// copy of the held one, or the held drawing itself.
#[test]
fn a_stroke_on_a_held_frame_follows_the_held_frame_answer_on_each_board() {
    for (answer, cut) in [("new-key", true), ("edit-held", false)] {
        let mut run = held_run(false);
        run.choices.set_choice("draw.heldFrame", Some(answer));
        let (pts, rects) = along_the_top(&run, 1.25);
        let ids = ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()];
        // Frame 0 gets its line first, then the next stroke is on frame 2, a held one.
        run.stroke("pencil", &pts, 1.0, false);
        at_frame(&mut run, 2.0);
        let lower: Vec<ToolPointer> = pts.iter().map(|p| mouse(p.x, p.y + 2.0)).collect();
        run.stroke("pencil", &lower, 1.0, false);
        for id in ids {
            let (px0, gw, _) = board_px(&run, id, 0.0);
            let (px2, _, _) = board_px(&run, id, 2.0);
            assert_eq!(board_cels(&run, id).len(), if cut { 2 } else { 1 }, "{id} ({answer})");
            let row = |px: &Vec<[u8; 4]>, y: usize| (0..gw).any(|x| px[y * gw + x][3] > 0);
            assert!(row(&px2, 3) && row(&px2, 5), "{id} ({answer}): frame 2 has both lines");
            assert_eq!(row(&px0, 5), !cut, "{id} ({answer}): frame 0 {}", if cut { "keeps only the first line" } else { "shows the held drawing, so it has both" });
        }
    }
}

/// The first time, the held-frame question is asked: the other boards wait for the answer with the open one, and take the same answer,
/// where they used to go ahead with the usual one before it came.
#[test]
fn the_other_boards_wait_for_the_held_frame_answer_and_take_it() {
    for (answer, cut) in [("new-key", true), ("edit-held", false)] {
        let mut run = held_run(false);
        let (pts, rects) = along_the_top(&run, 1.25);
        let ids = ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()];
        run.stroke("pencil", &pts, 1.0, false);
        // Not answered yet: the sheet holds on to its reply.
        run.choices.set_choice("draw.heldFrame", None);
        let waiting: std::rc::Rc<std::cell::RefCell<Option<fl_doc::choices::Reply>>> = Default::default();
        let w = waiting.clone();
        run.choices.set_asker(Some(std::rc::Rc::new(move |_, reply| *w.borrow_mut() = Some(reply))));
        at_frame(&mut run, 2.0);
        let steps = run.store.history_list().0.len();
        let lower: Vec<ToolPointer> = pts.iter().map(|p| mouse(p.x, p.y + 2.0)).collect();
        run.stroke("pencil", &lower, 1.0, false);
        assert!(waiting.borrow().is_some(), "the question is asked");
        let row = |run: &Run, id: &str, frame: f64, y: usize| {
            let (px, gw, _) = board_px(run, id, frame);
            (0..gw).any(|x| px[y * gw + x][3] > 0)
        };
        for id in &ids[1..] {
            assert!(!row(&run, id, 2.0, 5) && board_cels(&run, id).len() == 1, "{id} ({answer}): nothing lands before the answer");
        }
        let reply = waiting.borrow_mut().take().unwrap();
        reply(Some(fl_doc::choices::Answer { value: answer.into(), remember: false }));
        run.settle();
        assert_eq!(run.store.history_list().0.len(), steps + 1, "{answer}: one step for the lot");
        for id in ids {
            assert_eq!(board_cels(&run, id).len(), if cut { 2 } else { 1 }, "{id} ({answer})");
            assert!(row(&run, id, 2.0, 3) && row(&run, id, 2.0, 5), "{id} ({answer}): frame 2 has both lines");
            assert_eq!(row(&run, id, 0.0, 5), !cut, "{id} ({answer}): frame 0 as the answer says");
        }
    }
}

/// The eraser on a held frame does the same: with a new drawing it rubs out on its own copy and the earlier frames keep the line.
#[test]
fn the_eraser_on_a_held_frame_makes_its_own_drawing_on_each_board() {
    let mut run = held_run(false);
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    at_frame(&mut run, 2.0);
    run.stroke("eraser", &pts, 1.0, false);
    for id in ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()] {
        assert_eq!(board_cels(&run, id).len(), 2, "{id}");
        assert!(board_px(&run, id, 0.0).0.iter().any(|p| p[3] > 0), "{id}: frame 0 still has its line");
        assert!(board_px(&run, id, 2.0).0.iter().all(|p| p[3] == 0), "{id}: frame 2 is rubbed out");
    }
}

/// One Undo takes the new keys and their drawings back too.
#[test]
fn undo_takes_the_keys_made_on_held_frames_back_as_well() {
    let mut run = held_run(true);
    at_frame(&mut run, 2.0);
    let before = (run.store.doc()["drawings"].clone(), run.store.doc()["artboards"].clone(), run.store.doc()["layers"].clone());
    let steps = run.store.history_list().0.len();
    let (pts, _) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    run.store.undo();
    assert_eq!((run.store.doc()["drawings"].clone(), run.store.doc()["artboards"].clone(), run.store.doc()["layers"].clone()), before);
}

/// What each way of meeting a frame comes to, by itself.
#[test]
fn the_frame_a_part_lands_on_is_made_ready_the_way_the_open_boards_edit_does() {
    use crate::app::draw::across::{target_on, Held, How};
    let mut doc = serde_json::json!({
        "id": "doc", "width": 64, "height": 64, "length": 6, "activeArtboard": "a",
        "layers": [{"id": "la", "name": "Sprite", "kind": "pixel", "visible": true, "locked": false, "pixelSize": 8, "cels": [{"id": "c", "start": 0, "length": 6, "drawingId": "da"}]}],
        "artboards": [{"id": "a", "name": "A", "x": 0, "y": 0}, {"id": "b", "name": "B", "x": 100, "y": 0, "content": {"width": 64, "height": 64, "length": 6, "clips": [],
            "layers": [{"id": "lb", "name": "Sprite", "kind": "pixel", "visible": true, "locked": false, "pixelSize": 8, "cels": [{"id": "k", "start": 0, "length": 6, "drawingId": "db", "autoHold": true}]}]}}],
        "drawings": {"da": {"id": "da", "kind": "pixel", "width": 0, "height": 0}, "db": {"id": "db", "kind": "pixel", "width": 0, "height": 0}},
    });
    let like = doc["layers"][0].clone();
    let how = |doc: &Value, frame: f64, held: Held| target_on(doc, "b", &like, frame, held).map(|t| (t.fresh.map(|k| k.how), t.blank, t.drawing_id == t.write_to));
    // The first frame of the hold, and a later one, with the usual answers.
    let usual = Held { adds: true, cut: true, own: false };
    assert_eq!(how(&doc, 0.0, usual), Some((None, false, true)), "the key itself: the drawing is changed where it is");
    assert_eq!(how(&doc, 2.0, usual), Some((Some(How::Auto), true, false)), "an automatic hold, painting: a new blank drawing");
    assert_eq!(how(&doc, 2.0, Held { adds: false, ..usual }), Some((Some(How::Cut), false, false)), "rubbing out: a copy of the held drawing");
    assert_eq!(how(&doc, 2.0, Held { adds: false, cut: false, own: false }), Some((None, false, true)), "or the held drawing itself, when that is the answer");
    // A hold made by hand is cut from a copy even when painting.
    doc["artboards"][1]["content"]["layers"][0]["cels"][0].as_object_mut().unwrap().remove("autoHold");
    assert_eq!(how(&doc, 2.0, usual), Some((Some(How::Cut), false, false)));
    // A drawing shown in more than one place is copied for this one when that is the answer.
    doc["artboards"][1]["content"]["layers"][0]["cels"][0]["drawingId"] = serde_json::json!("da");
    let own = Held { adds: true, cut: false, own: true };
    assert_eq!(how(&doc, 0.0, own), Some((Some(How::Own), false, false)));
    assert_eq!(how(&doc, 0.0, Held { own: false, ..own }), Some((None, false, true)), "and left alone when it is not");
}

/// The spray carries on over each board it crosses, just as the pencil does.
#[test]
fn the_spray_carries_on_over_each_board_too() {
    let mut run = sheet_run();
    run.draw.px.clock_ms = Some(5.0);
    let steps = run.store.history_list().0.len();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("spray", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let (b, gw, gh) = board_lit(&run, &rects[0].id);
    let (c, _, _) = board_lit(&run, &rects[1].id);
    let near = |p: &Vec<bool>, x0: usize, x1: usize| (0..gh).filter(|y| (*y as i64 - 3).abs() <= 6).any(|y| (x0..x1).any(|x| p[y * gw + x]));
    assert!(near(&b, 0, gw), "the middle board has spray on the line");
    assert!(near(&c, 0, 8), "so has the last one, as far as the pen went");
    assert!(!(0..gw).any(|x| (12..gh).any(|y| b[y * gw + x])), "and nothing far from the line");
    assert!(!(12..gw).any(|x| (0..gh).any(|y| c[y * gw + x])), "or past where the pen lifted");
    run.store.undo();
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p) && board_lit(&run, &rects[1].id).0.iter().all(|p| !p), "Undo clears them");
}

/// Jumble stirs the pixels on each board it crosses, just as the pencil paints on each, and the lot is one undo step.
#[test]
fn jumble_stirs_each_board_it_crosses() {
    let mut run = sheet_run();
    run.draw.px.clock_ms = Some(5.0);
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    let line = board_lit(&run, &rects[0].id);
    let steps = run.store.history_list().0.len();
    run.draw.px.opts.jumble_empty = true;
    run.draw.px.opts.jumble_strength = 100.0;
    // Sizes count page pixels: 6 art pixels of this sheet.
    run.draw.px.opts.jumble_size = 6.0 * fl_doc::jv::f_or(&list(run.store.doc(), "layers")[0], "pixelSize", 1.0);
    run.stroke("jumble", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let (b, gw, _) = board_lit(&run, &rects[0].id);
    assert_ne!(b, line.0, "the middle board's line is stirred");
    assert!((0..gw).any(|x| b[3 * gw + x]) || b.iter().any(|p| *p), "its pixels are moved about, not taken away");
    run.store.undo();
    assert_eq!(board_lit(&run, &rects[0].id).0, line.0, "Undo puts the line back");
}

/// The blur brush softens each board it crosses too, in one undo step.
#[test]
fn the_blur_brush_softens_each_board_it_crosses() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, false);
    let line = board_lit(&run, &rects[0].id);
    let steps = run.store.history_list().0.len();
    run.stroke(fl_dab::retouch::RetouchKind::Blur.tool(), &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let lit = |p: &Vec<bool>| p.iter().filter(|b| **b).count();
    let (b, _, _) = board_lit(&run, &rects[0].id);
    assert!(lit(&b) > lit(&line.0), "the middle board's line is softened out past its edges");
    run.store.undo();
    assert_eq!(board_lit(&run, &rects[0].id).0, line.0, "Undo puts the line back");
}

/// A box dragged onto the next board follows the perspective guides there too, from the same vanishing point, where it used to stay flat.
#[test]
fn a_box_dragged_onto_another_board_follows_the_perspective_guides_there() {
    let middle = |ctrl: bool| {
        let probe = sheet_run();
        let rects = crate::app::draw::across::others(probe.store.doc());
        let ps = list(probe.store.doc(), "layers")[0]["pixelSize"].as_f64().unwrap();
        let (bx, by) = (rects[0].x, rects[0].y);
        let mut run = sheet_run_with(|d| d["perspective"] = json!({"points": [{"x": bx + ps * 8.0, "y": by - ps * 30.0}]}));
        run.draw.snap.perspective = true;
        run.store.set_ui_with(|u| {
            u.tool = "rect".into();
            u.fill_color = Some("#ff0000".into());
        });
        let (mut cx, draw) = run.cx(1.0);
        let p = |x: f64, y: f64| ToolPointer { modifier: ctrl, ..mouse(x, y) };
        draw.down(Tool::of("rect").unwrap(), &p(ps * 4.5, by + ps * 2.5), &mut cx);
        draw.move_to(&p(bx + ps * 12.5, by + ps * 14.5), &mut cx);
        draw.up(&p(bx + ps * 12.5, by + ps * 14.5), &mut cx);
        let id = crate::app::draw::across::others(run.store.doc())[0].id.clone();
        board_lit(&run, &id).0
    };
    let (guided, flat) = (middle(false), middle(true));
    assert!(flat.iter().any(|b| *b) && guided.iter().any(|b| *b), "both reach the middle board");
    assert_ne!(guided, flat, "the part on the middle board is shaped by the guides, as the open board's is");
}

/// A line dragged out over the boards is cut by each board's page, like the pencil's.
#[test]
fn a_line_dragged_over_the_boards_is_drawn_on_each() {
    let mut run = sheet_run();
    let steps = run.store.history_list().0.len();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("line", &[pts[0], pts[pts.len() / 2], *pts.last().unwrap()], 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let (a, gw, _) = board_lit(&run, "artboard-1");
    let (b, _, _) = board_lit(&run, &rects[0].id);
    let (c, _, _) = board_lit(&run, &rects[1].id);
    assert!((1..gw).all(|x| a[3 * gw + x]), "the first board, to its edge");
    assert!((0..gw).all(|x| b[3 * gw + x]), "the middle board, all the way across");
    assert!((0..=6).all(|x| c[3 * gw + x]) && !c[3 * gw + 7], "the last board, as far as the pen went");
    run.store.undo();
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p), "Undo clears them");
}

/// A rectangle dragged from one board to another is drawn on each board it covers, with its top and bottom edge on the middle one.
#[test]
fn a_rectangle_dragged_over_the_boards_is_drawn_on_each_it_covers() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    let ps = 1.0;
    let (from, to) = (pts[0], mouse(pts.last().unwrap().x, ps * 9.5));
    run.stroke("rect", &[from, mouse(to.x, to.y), to], 1.0, false);
    let (b, gw, _) = board_lit(&run, &rects[0].id);
    let (c, _, _) = board_lit(&run, &rects[1].id);
    assert!((0..gw).all(|x| b[3 * gw + x] && b[9 * gw + x]), "the middle board has the top and the bottom edge all the way across");
    assert!(!b[2 * gw + 4] && !b[10 * gw + 4], "and nothing above or below the rectangle");
    assert!((0..=6).all(|x| c[3 * gw + x]) && c[5 * gw + 6], "the last board has the end of it, with its right edge");
    assert!(!c[5 * gw + 7], "and not past it");
}

/// Dragging the rectangle back off a board takes it off that board again: only what it covers when the pen lifts is written.
#[test]
fn a_rectangle_pulled_back_off_a_board_leaves_that_board_alone() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    let far = *pts.last().unwrap();
    let back = mouse(pts[0].x + 3.0, pts[0].y + 3.0);
    run.stroke("rect", &[pts[0], far, back, back], 1.0, false);
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p), "the middle board is clear");
    assert!(board_lit(&run, &rects[1].id).0.iter().all(|p| !p), "and the last");
    assert!(board_lit(&run, "artboard-1").0.iter().any(|p| *p), "the rectangle is on the board it ended on");
}

fn gradient_run() -> Run {
    let mut run = sheet_run();
    run.store.set_ui_with(|ui| {
        ui.color = "#ff0000".into();
        ui.fill_color = Some("#0000ff".into());
    });
    run
}

/// A gradient dragged over the boards carries on, one ramp along the line, so each board it crosses is filled too.
#[test]
fn a_gradient_dragged_over_the_boards_runs_on_over_each() {
    let mut run = gradient_run();
    let steps = run.store.history_list().0.len();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("gradient", &[pts[0], pts[pts.len() / 2], *pts.last().unwrap()], 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step, called Gradient");
    for id in ["artboard-1", rects[0].id.as_str(), rects[1].id.as_str()] {
        assert!(board_px(&run, id, 0.0).0.iter().all(|p| p[3] > 0), "{id} is filled");
    }
    let (b, gw, _) = board_px(&run, &rects[0].id, 0.0);
    let (c, _, _) = board_px(&run, &rects[1].id, 0.0);
    assert_ne!(b[3 * gw], c[3 * gw + gw - 1], "the colours move along from one end to the other");
    run.store.undo();
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p) && board_lit(&run, &rects[1].id).0.iter().all(|p| !p), "Undo clears them");
}

/// A gradient dragged inside its own board leaves the others alone.
#[test]
fn a_gradient_inside_one_board_leaves_the_others_alone() {
    let mut run = gradient_run();
    let rects = crate::app::draw::across::others(run.store.doc());
    run.stroke("gradient", &[mouse(1.25, 3.0), mouse(6.25, 4.5), mouse(13.75, 9.5)], 1.0, false);
    assert!(board_lit(&run, "artboard-1").0.iter().all(|p| *p), "its own board is filled");
    assert!(board_lit(&run, &rects[0].id).0.iter().all(|p| !p) && board_lit(&run, &rects[1].id).0.iter().all(|p| !p));
}

/// Frames on boards share one stack of layers, each board holding its own cels: a stroke across them lands on that layer on each board.
#[test]
fn a_stroke_across_frames_on_boards_lands_on_each_boards_frame() {
    let mut blobs = fl_format::load::Blobs::new();
    let doc = crate::app::files::new_doc::new_sprite_doc(crate::app::files::new_doc::Way::Boards, 16.0, 16.0, &mut blobs).unwrap();
    let mut run = Run::new(&doc);
    for (k, v) in blobs.iter() {
        run.store.blobs.insert(k.clone(), v.clone());
    }
    let layer = list(run.store.doc(), "layers")[0].clone();
    run.store.set_ui_with(|ui| ui.active_layer_id = Some(fl_doc::jv::s_or_empty(&layer, "id").to_string()));
    let rects = crate::app::draw::across::others(run.store.doc());
    assert_eq!(rects.len(), 3, "four frames start");
    let ps = 1.0;
    let pts: Vec<ToolPointer> = (0..=60).map(|i| mouse(ps * 1.5 + (rects[2].x + ps * 6.5 - ps * 1.5) * i as f64 / 60.0, ps * 3.5)).collect();
    let steps = run.store.history_list().0.len();
    run.stroke("pencil", &pts, 1.0, false);
    assert_eq!(run.store.history_list().0.len(), steps + 1, "one step");
    let (a, gw, _) = board_lit(&run, "artboard-1");
    assert!((1..gw).all(|x| a[3 * gw + x]), "the open frame");
    for r in &rects[..2] {
        assert!((0..gw).all(|x| board_lit(&run, &r.id).0[3 * gw + x]), "{} has the line across", r.id);
    }
    assert!((0..=6).all(|x| board_lit(&run, &rects[2].id).0[3 * gw + x]), "the last frame, as far as the pen went");
    run.store.undo();
    assert!(rects.iter().all(|r| board_lit(&run, &r.id).0.iter().all(|p| !p)), "Undo clears them all");
}

/// Frames on boards, a frame with no key yet on the next board: the stroke makes its key on the shared layer, and Undo takes it away.
#[test]
fn a_stroke_across_frames_on_boards_makes_the_key_a_board_is_missing() {
    let mut blobs = fl_format::load::Blobs::new();
    let mut doc = crate::app::files::new_doc::new_sprite_doc(crate::app::files::new_doc::Way::Boards, 16.0, 16.0, &mut blobs).unwrap();
    let layer_id = doc["layers"][0]["id"].as_str().unwrap().to_string();
    doc["artboards"][1]["content"]["cels"][&layer_id] = serde_json::json!([]);
    let mut run = Run::new(&doc);
    for (k, v) in blobs.iter() {
        run.store.blobs.insert(k.clone(), v.clone());
    }
    run.store.set_ui_with(|ui| ui.active_layer_id = Some(layer_id.clone()));
    let before = run.store.doc().clone();
    let rects = crate::app::draw::across::others(run.store.doc());
    let ps = 1.0;
    let pts: Vec<ToolPointer> = (0..=40).map(|i| mouse(ps * 1.5 + (rects[0].x + ps * 6.5 - ps * 1.5) * i as f64 / 40.0, ps * 3.5)).collect();
    run.stroke("pencil", &pts, 1.0, false);
    assert!(board_lit(&run, &rects[0].id).0.iter().any(|p| *p), "the board with no key got one");
    assert_eq!(board_cels(&run, &rects[0].id).len(), 1);
    run.store.undo();
    assert_eq!(run.store.doc()["artboards"], before["artboards"]);
    assert_eq!(run.store.doc()["drawings"], before["drawings"]);
}

/// A selection belongs to the board it began on: a box dragged over the next board is cut off at the page, and it says so.
#[test]
fn a_selection_dragged_onto_another_board_stays_on_its_own_and_says_so() {
    let mut run = sheet_run();
    let (pts, rects) = along_the_top(&run, 1.25);
    run.stroke("pixel-select", &[pts[0], pts[pts.len() / 2], *pts.last().unwrap()], 1.0, false);
    let sel = run.draw.px.sel.clone().expect("the box selected something");
    assert_eq!((sel.width, sel.height), (16, 16), "it is on the open board's page");
    let on: Vec<usize> = (0..sel.width * sel.height).filter(|i| sel.bits[*i] != 0).map(|i| i % sel.width).collect();
    assert!(on.iter().all(|x| *x >= 1) && on.contains(&15), "from where it began to the edge of the page");
    assert!(run.hints.iter().any(|h| h == crate::app::draw::across::SELECTION_STAYS), "it said why: {:?}", run.hints);
    assert!(rects.iter().all(|r| board_lit(&run, &r.id).0.iter().all(|p| !p)), "nothing was drawn on the others");
    // Inside its own board it says nothing.
    run.hints.clear();
    run.stroke("pixel-select", &[mouse(1.25, 1.25), mouse(3.0, 2.5), mouse(6.25, 6.25)], 1.0, false);
    assert!(run.hints.is_empty(), "{:?}", run.hints);
}

/// Calling a stroke off (Escape) leaves every board alone.
#[test]
fn calling_a_stroke_off_leaves_every_board_alone() {
    let mut run = sheet_run();
    let before = run.store.doc()["drawings"].clone();
    let (pts, _) = along_the_top(&run, 1.25);
    run.stroke("pencil", &pts, 1.0, true);
    assert_eq!(run.store.doc()["drawings"], before);
    assert!(!run.draw.across.on, "nothing carried over to the next press");
}

/// Undo (or Escape) in the middle of a stroke calls the stroke off: nothing lands, nothing is undone, and the rest of the press (its moves
/// and its lift) is let go by.
#[test]
fn undo_or_escape_mid_stroke_calls_the_stroke_off() {
    use fl_pen::stream::Out;
    for cmd in [clip::ToolCmd::CancelPress, clip::ToolCmd::SelectNone] {
        let mut blobs = fl_format::load::Blobs::new();
        let doc = crate::app::files::new_doc::new_sprite_doc(crate::app::files::new_doc::Way::Sheet, 16.0, 16.0, &mut blobs).unwrap();
        let mut run = Run::new(&doc);
        for (k, v) in blobs.iter() {
            run.store.blobs.insert(k.clone(), v.clone());
        }
        let layer = list(run.store.doc(), "layers")[0].clone();
        run.store.set_ui_with(|ui| {
            ui.active_layer_id = Some(fl_doc::jv::s_or_empty(&layer, "id").to_string());
            ui.tool = "pencil".into();
        });
        let before = run.store.doc().clone();
        let steps = run.store.history_list().0.len();
        let pts: Vec<ToolPointer> = (0..10).map(|i| mouse(1.25 + i as f64, 1.25)).collect();
        let t = Tool::of("pencil").unwrap();
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.down(t, &pts[0], &mut cx);
            for p in &pts[1..5] {
                draw.move_to(p, &mut cx);
            }
        }
        run.settle();
        assert!(run.draw.pressing.get(), "a press is in hand");
        run.draw.cmds.borrow_mut().push(cmd.clone());
        run.settle();
        assert!(!run.draw.pressing.get(), "{cmd:?} called it off");
        // The rest of the press comes in as it would from the pen.
        let rest: Vec<Out> = pts[5..].iter().map(|p| Out::Move { ptr: *p, catch_up: false }).chain([Out::Up { ptr: pts[9], tool: "pencil".into(), restore: None }]).collect();
        {
            let (mut cx, draw) = run.cx(1.0);
            draw.apply(&rest, &mut cx);
        }
        run.settle();
        assert_eq!(run.store.history_list().0.len(), steps, "{cmd:?}: no step was made or taken back");
        assert_eq!(run.store.doc()["drawings"], before["drawings"], "{cmd:?}: nothing was drawn");
        // The next press draws as usual.
        run.stroke("pencil", &pts, 1.0, false);
        assert_eq!(run.store.history_list().0.len(), steps + 1);
    }
}

// The two colour boxes: a new shape is filled with colour A and outlined with colour B, and the brush paints with colour A.
/// The bucket with colour A set to none takes paint away: a closed shape keeps its outline and loses its inside.
#[test]
fn the_bucket_with_a_set_to_none_takes_the_paint_away() {
    let mut run = Run::new(&blank_doc());
    run.old_order = false;
    run.store.set_ui_with(|u| {
        u.color = "#112233".into();
        u.stroke_on = true;
        u.fill_color = Some("#ddeeff".into());
    });
    run.stroke("rect", &[mouse(50.0, 50.0), mouse(120.0, 100.0), mouse(120.0, 100.0)], 1.0, false);
    assert_eq!(active_shapes(run.store_ref())[0]["fill"], "#112233");
    run.store.set_ui_with(|u| u.stroke_on = false);
    run.stroke("fill", &[mouse(80.0, 75.0), mouse(80.0, 75.0)], 1.0, false);
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.len(), 1);
    assert!(shapes[0]["fill"].is_null(), "the inside is cleared");
    assert_eq!(shapes[0]["stroke"]["color"], "#ddeeff", "the outline stays");
}

#[test]
fn a_new_shape_is_filled_with_a_and_outlined_with_b_and_the_brush_paints_with_a() {
    let mut run = Run::new(&blank_doc());
    run.old_order = false;
    run.store.set_ui_with(|u| {
        u.color = "#112233".into();
        u.stroke_on = true;
        u.fill_color = Some("#ddeeff".into());
    });
    run.stroke("rect", &[mouse(50.0, 50.0), mouse(120.0, 100.0), mouse(120.0, 100.0)], 1.0, false);
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0]["fill"], "#112233", "the inside is colour A");
    assert_eq!(shapes[0]["stroke"]["color"], "#ddeeff", "the outline is colour B");
    // Colour B set to none: a solid shape with no outline. Colour A set to none: just an outline.
    run.store.set_ui_with(|u| u.fill_color = None);
    run.stroke("ellipse", &[mouse(150.0, 50.0), mouse(220.0, 100.0), mouse(220.0, 100.0)], 1.0, false);
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes[1]["fill"], "#112233");
    assert!(shapes[1]["stroke"].is_null(), "no colour B, no outline");
    run.store.set_ui_with(|u| {
        u.fill_color = Some("#ddeeff".into());
        u.stroke_on = false;
    });
    run.stroke("rect", &[mouse(250.0, 50.0), mouse(320.0, 100.0), mouse(320.0, 100.0)], 1.0, false);
    let shapes = active_shapes(run.store_ref());
    assert!(shapes[2]["fill"].is_null() || shapes[2]["fill"] == "", "no colour A, no fill");
    assert_eq!(shapes[2]["stroke"]["color"], "#ddeeff");
    // The brush paints with A, never B.
    run.store.set_ui_with(|u| u.stroke_on = true);
    run.stroke("brush", &[mouse(20.0, 200.0), mouse(60.0, 210.0), mouse(100.0, 200.0), mouse(100.0, 200.0)], 1.0, false);
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.last().unwrap()["type"], "stroke");
    assert_eq!(shapes.last().unwrap()["color"], "#112233");
}

// ---------------------------------------------------------------- copying between drawings open in tabs

fn blank_vector_doc(id: &str, layer: &str, drawing: &str) -> Value {
    json!({ "format": "frameling", "version": 5, "lineage": true, "id": id, "name": id, "width": 400, "height": 300, "fps": 12, "length": 24, "background": "#ffffff",
        "layers": [{ "id": layer, "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": format!("c_{layer}"), "start": 0, "length": 24, "drawingId": drawing }] }],
        "drawings": { drawing: { "id": drawing, "kind": "vector", "shapes": [] } }, "clips": [], "markers": [], "swatches": [] })
}

#[test]
fn shapes_copied_in_one_drawing_paste_into_another_that_was_open_beside_it() {
    let mut run = Run::new(&blank_vector_doc("d_a", "l1", "d1"));
    run.stroke("rect", &[mouse(50.0, 50.0), mouse(90.0, 70.0), mouse(120.0, 110.0)], 1.0, false);
    assert_eq!(active_shapes(run.store_ref()).len(), 1);
    run.command("select.all");
    run.command("edit.copy");
    // What a tab switch does on the window's side: land what is in hand, put the drawing behind, bring the other one in.
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.cancel(&mut cx);
        draw.set_pixel_selection(None, &mut cx);
    }
    let behind = run.store.park().expect("between gestures");
    run.store.load(blank_vector_doc("d_b", "m1", "e1"), Default::default(), None, None);
    assert!(active_shapes(run.store_ref()).is_empty());
    run.command("edit.paste");
    let shapes = active_shapes(run.store_ref());
    assert_eq!(shapes.len(), 1, "the shape came across");
    assert_eq!(run.store.undo_label(), Some("Paste"));
    // The first one is still as it was, and brings its own Undo back with it.
    let b = run.store.unpark(behind).unwrap();
    assert_eq!(active_shapes(run.store_ref()).len(), 1);
    assert_eq!(b.doc_id(), "d_b");
    assert!(run.store.can_undo());
}

/// Drawing on a page with no layers makes the right layer and draws on it, rather than asking you to add one.
#[test]
fn drawing_on_a_page_with_no_layers_makes_the_layer_first() {
    for (tool, kind) in [("pencil", "vector"), ("brush", "vector"), ("rect", "vector"), (dab::TOOL_ID, "pixel")] {
        let mut doc = scenes()[0]["doc"].clone();
        doc["layers"] = json!([]);
        let mut run = Run::new(&doc);
        run.stroke(tool, &[mouse(10.0, 10.0), mouse(30.0, 20.0), mouse(50.0, 40.0)], 1.0, false);
        let layers = list(run.store.doc(), "layers");
        assert_eq!(layers.len(), 1, "{tool}");
        assert_eq!(s(&layers[0], "kind"), Some(kind), "{tool}");
        assert!(run.hints.iter().all(|h| !h.contains("Add a layer")), "{tool}: {:?}", run.hints);
        assert!(!list(&layers[0], "cels").is_empty(), "{tool} drew on it");
    }
    // Tools that only pick or select leave the page as it is.
    let mut doc = scenes()[0]["doc"].clone();
    doc["layers"] = json!([]);
    let mut run = Run::new(&doc);
    run.stroke("eyedropper", &[mouse(10.0, 10.0), mouse(12.0, 10.0)], 1.0, false);
    assert!(list(run.store.doc(), "layers").is_empty());
}

/// A mouse line is as wide as its size with the brush and the pencil alike: the speed no longer makes up widths for it (the brush
/// thinned a quick size 4 line to under 2 pixels). The preference "Mouse speed thins lines" brings the old way back.
#[test]
fn a_mouse_line_is_as_wide_as_its_size_with_the_brush_and_the_pencil() {
    let width = |tool: &str, n: f64, thins: bool| {
        let mut run = Run::new(&blank_doc());
        run.draw.settings.pencil_size = n;
        run.draw.settings.mouse_thins = thins;
        run.store.set_ui_with(|u| u.brush.size = n);
        let pts: Vec<ToolPointer> = (0..=40).map(|i| mouse(100.0 + i as f64 * 5.0, 200.0)).collect();
        run.stroke(tool, &pts, 1.0, false);
        let sh = active_shapes(run.store_ref()).last().cloned().unwrap();
        let st: fl_format::types::StrokeShape = serde_json::from_value(sh).unwrap();
        let ys: Vec<f64> = fl_geom::outline::stroke_outline(&st).iter().filter(|q| (q[0] - 200.0).abs() < 3.0).map(|q| q[1]).collect();
        ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min)
    };
    for n in [4.0, 10.0] {
        for tool in ["brush", "pencil"] {
            let w = width(tool, n, false);
            assert!((w - n).abs() < 0.5, "{tool} at {n}: {w}");
        }
    }
    assert!(width("brush", 4.0, true) < 3.0, "with the preference on, a quick mouse line thins as before");
}


/// The report: 15 on the vector brush and 15 on the pixel brush, on a layer whose pixels are 8 wide, and the pixel line came out eight
/// times as wide. A size counts page pixels on every layer, so a pixel tool paints size / 8 art pixels there (whole, never less than 1).
#[test]
fn a_pixel_tool_size_counts_page_pixels_like_a_vector_one() {
    let thick = |tool: &str, n: f64| {
        let mut run = sheet_run_with(|d| {
            d["layers"][0]["pixelSize"] = json!(8);
            (d["width"], d["height"]) = (json!(512), json!(512));
        });
        run.draw.px.opts.brush_size = n;
        run.draw.dab.brush.size = n;
        let pts: Vec<ToolPointer> = (0..=20).map(|i| mouse(8.0 + i as f64 * 8.0, 40.0)).collect();
        run.stroke(tool, &pts, 1.0, false);
        let (p, gw, gh) = board_lit(&run, "artboard-1");
        (0..gh).filter(|y| p[y * gw + 10]).count()
    };
    for tool in ["pencil", crate::app::draw::dab::TOOL_ID] {
        assert_eq!(thick(tool, 16.0), 2, "{tool}: 16 page pixels is 2 art pixels 8 wide");
        assert_eq!(thick(tool, 3.0), 1, "{tool}: never less than one pixel");
    }
}

// ---------------------------------------------------------------- dragging when zoomed far in

/// The text shape's whole transform, as the document holds it.
fn text_transform(run: &Run) -> Value {
    texts(run)[0]["transform"].clone()
}

/// Makes a big text, picks it, then presses at `at` on `tool` and drags by (dx, dy), all at `zoom`.
fn drag_text_zoomed(tool: &str, zoom: f64, at: (f64, f64), by: (f64, f64)) -> (Value, Value) {
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Text, &text_pointer(60.0, 60.0, 0.0), &mut cx);
    }
    typed(&mut run, &[egui::Event::Text("Hello".into()), key(egui::Key::Escape, egui::Modifiers::NONE)]);
    let id = texts(&run)[0]["id"].as_str().unwrap().to_string();
    super::select::set_selection(&mut run.store, vec![id]);
    let before = text_transform(&run);
    let t = Tool::of(tool).unwrap();
    run.store.set_ui_with(|ui| {
        ui.tool = tool.into();
        ui.zoom = zoom;
    });
    {
        let (mut cx, draw) = run.cx(zoom);
        draw.down(t, &text_pointer(at.0, at.1, 10_000.0), &mut cx);
        for i in 1..=4 {
            let f = f64::from(i) / 4.0;
            draw.move_to(&text_pointer(at.0 + by.0 * f, at.1 + by.1 * f, 10_000.0 + f64::from(i) * 16.0), &mut cx);
        }
        draw.up(&text_pointer(at.0 + by.0, at.1 + by.1, 10_100.0), &mut cx);
        // The Transform tool keeps the change open until it is applied.
        draw.xf_land(&mut cx);
    }
    run.settle();
    (before, text_transform(&run))
}

#[test]
fn dragging_text_zoomed_far_in_only_moves_it() {
    for tool in ["select", "transform"] {
        for zoom in [1.0, 20.0] {
            // A point inside the word, the way a click lands zoomed in: well inside the box, far from any handle at this zoom.
            let (before, after) = drag_text_zoomed(tool, zoom, (100.0, 85.0), (3.0, 2.0));
            for k in ["a", "b", "c", "d"] {
                assert_eq!(before.get(k), after.get(k), "{tool} at zoom {zoom}: {k} changed (scaled or skewed): {before} -> {after}");
            }
        }
    }
}

// ---------------------------------------------------------------- the box of a plain shape follows the way it was turned

fn one_rectangle_doc() -> Value {
    let layer = json!({"id": "l1", "name": "Art", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]});
    let rect = json!({"id": "r", "type": "path", "paths": [{"points": [{"x": 100, "y": 100}, {"x": 180, "y": 100}, {"x": 180, "y": 140}, {"x": 100, "y": 140}], "closed": true}], "fill": "#e0663c", "stroke": null, "opacity": 1});
    json!({"format": "frameling", "version": 5, "lineage": true, "id": "d_t", "name": "Turn", "width": 400, "height": 300, "fps": 12, "length": 1, "background": "#ffffff", "animated": false,
        "layers": [layer], "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [rect]}}, "clips": [], "markers": [], "swatches": []})
}

fn r_shape(doc: &Value) -> Value {
    fl_format::packed::drawing(doc, "d1").expect("the drawing").get("shapes").and_then(|s| s.get(0)).cloned().expect("a shape")
}

fn pick_r(run: &mut Run) {
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(vec!["r".into()]), active_layer_id: Some(Some("l1".into())), ..Default::default() });
    run.store.set_ui_with(|u| u.tool = "select".into());
}

fn sides(c: &[(f64, f64); 4]) -> (f64, f64) {
    ((c[1].0 - c[0].0).hypot(c[1].1 - c[0].1), (c[2].0 - c[1].0).hypot(c[2].1 - c[1].1))
}

#[test]
fn turning_a_rectangle_with_select_keeps_a_turned_box_after_clicking_away_and_back() {
    let mut run = Run::new(&one_rectangle_doc());
    pick_r(&mut run);
    {
        let (mut cx, draw) = run.cx(1.0);
        let f = draw.select_overlay(cx.store, 1.0).frame.expect("a box");
        let (w, h) = sides(&f.corners);
        assert!((w - 80.0).abs() < 1e-6 && (h - 40.0).abs() < 1e-6 && (f.corners[0].1 - f.corners[1].1).abs() < 1e-6, "upright to begin with");
        // Turn 30 degrees about the middle (140, 120) by the round handle.
        let knob = f.stem.1;
        let c = (140.0, 120.0);
        let (v, a) = ((knob.0 - c.0, knob.1 - c.1), 30f64.to_radians());
        let to = (c.0 + v.0 * a.cos() - v.1 * a.sin(), c.1 + v.0 * a.sin() + v.1 * a.cos());
        draw.down(Tool::of("select").unwrap(), &mouse(knob.0, knob.1), &mut cx);
        draw.move_to(&mouse(to.0, to.1), &mut cx);
        draw.up(&mouse(to.0, to.1), &mut cx);
    }
    run.settle();
    let shape = r_shape(run.store.doc());
    let a = &shape["axes"];
    assert!((a["rotation"].as_f64().unwrap() - 30.0).abs() < 1e-6 && a["skew"].as_f64().unwrap().abs() < 1e-6, "{shape}");
    // Click away and back: the box is still the tight turned one, with the turn knob on it.
    run.store.set_ui(fl_doc::store::UiPatch { selection: Some(Vec::new()), ..Default::default() });
    pick_r(&mut run);
    let (mut cx, draw) = run.cx(1.0);
    let f = draw.select_overlay(cx.store, 1.0).frame.expect("a box");
    let (w, h) = sides(&f.corners);
    assert!((w - 80.0).abs() < 1e-6 && (h - 40.0).abs() < 1e-6, "its own size: {w} by {h}");
    let ang = (f.corners[1].1 - f.corners[0].1).atan2(f.corners[1].0 - f.corners[0].0).to_degrees();
    assert!((ang - 30.0).abs() < 1e-6, "{ang}");
    // The round handle floats past the middle of the top side, not above the upright box.
    let top = ((f.corners[0].0 + f.corners[1].0) / 2.0, (f.corners[0].1 + f.corners[1].1) / 2.0);
    assert!((f.stem.0 .0 - top.0).abs() < 1e-6 && (f.stem.0 .1 - top.1).abs() < 1e-6);
    // Stretching a corner along the box's own side lengthens it along its own axis only.
    let corner = f.corners[2];
    let (c30, s30) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let to = (corner.0 + 20.0 * c30, corner.1 + 20.0 * s30);
    draw.down(Tool::of("select").unwrap(), &mouse(corner.0, corner.1), &mut cx);
    draw.move_to(&mouse(to.0, to.1), &mut cx);
    draw.up(&mouse(to.0, to.1), &mut cx);
    run.settle();
    let shape = r_shape(run.store.doc());
    assert!((shape["axes"]["rotation"].as_f64().unwrap() - 30.0).abs() < 1e-6 && shape["axes"]["skew"].as_f64().unwrap().abs() < 1e-6, "axes kept by a stretch: {shape}");
    let (mut cx, draw) = run.cx(1.0);
    let f = draw.select_overlay(cx.store, 1.0).frame.expect("a box");
    let (w, h) = sides(&f.corners);
    assert!((w - 100.0).abs() < 1e-6 && (h - 40.0).abs() < 1e-6, "stretched to 100 by 40: {w} by {h}");
}

#[test]
fn moving_only_some_points_of_a_turned_shape_puts_its_box_back_upright() {
    let mut shape = r_shape(&one_rectangle_doc());
    shape["axes"] = json!({"rotation": 30, "skew": 0});
    let keys: std::collections::BTreeSet<String> = [super::pick::key_of(0, 1)].into_iter().collect();
    let moved = super::pick::move_points(&json!({}), &fl_doc::shape_kinds::ShapeKinds::new(), &shape, &[1.0, 0.0, 0.0, 1.0, 5.0, 5.0], &keys);
    assert!(moved.get("axes").is_none(), "an edited corner is no longer the shape that was turned");
    let gone = super::pick::remove_points(&shape, &[super::pick::key_of(0, 3)].into_iter().collect()).expect("still a shape");
    assert!(gone.get("axes").is_none());
}

#[test]
fn the_transform_tool_boxes_a_turned_plain_shape_along_its_axes_too() {
    let mut doc = one_rectangle_doc();
    doc["drawings"]["d1"]["shapes"][0] = fl_doc::shape_geom::transform_shape_turning(&doc, &fl_doc::shape_kinds::ShapeKinds::new(), &doc["drawings"]["d1"]["shapes"][0], &fl_geom::matrix::rotate_about(30f64.to_radians(), 140.0, 120.0));
    let mut run = Run::new(&doc);
    pick_r(&mut run);
    run.store.set_ui_with(|u| u.tool = "transform".into());
    let (cx, draw) = run.cx(1.0);
    let r = draw.xf_info(cx.store).readout.expect("a box");
    assert!((r.turn - 30.0).abs() < 0.01 && (r.w - 80.0).abs() < 0.01 && (r.h - 40.0).abs() < 0.01, "{r:?}");
}

#[test]
fn the_transform_box_goes_with_what_is_dragged_and_handles_never_take_a_double_click_on_text() {
    use crate::app::draw::transform::maths::corners;
    let doc = scenes()[0]["doc"].clone();
    let mut run = Run::new(&doc);
    run.store.set_ui_with(|ui| {
        ui.tool = "text".into();
        ui.zoom = 1.0;
    });
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(Tool::Text, &text_pointer(60.0, 60.0, 0.0), &mut cx);
    }
    typed(&mut run, &[egui::Event::Text("abc".into()), key(egui::Key::Escape, egui::Modifiers::NONE)]);
    run.store.set_ui_with(|ui| ui.tool = "select".into());
    let way = Tool::Select(super::select::Way::Box);
    let (mut cx, draw) = run.cx(1.0);
    draw.down(way, &text_pointer(75.0, 90.0, 5000.0), &mut cx);
    draw.up(&text_pointer(75.0, 90.0, 5010.0), &mut cx);
    let before = corners(&draw.xf_shown_frame(cx.store).expect("a box round the text"));
    draw.down(way, &text_pointer(75.0, 90.0, 9000.0), &mut cx);
    draw.move_to(&text_pointer(95.0, 120.0, 9010.0), &mut cx);
    draw.move_to(&text_pointer(115.0, 150.0, 9020.0), &mut cx);
    let during = corners(&draw.xf_shown_frame(cx.store).unwrap());
    assert!((during[0].0 - before[0].0).abs() > 20.0 && (during[0].1 - before[0].1).abs() > 20.0, "the box goes with the drag: {before:?} {during:?}");
    draw.up(&text_pointer(115.0, 150.0, 9030.0), &mut cx);
    let after = corners(&draw.xf_shown_frame(cx.store).unwrap());
    assert!((0..4).all(|i| (after[i].0 - during[i].0).abs() < 0.01 && (after[i].1 - during[i].1).abs() < 0.01), "and stays there when it lands: {during:?} {after:?}");
    // A double click right on the corner handle, over the words, still opens them.
    let (x, y) = (after[0].0 + 2.0, after[0].1 + 2.0);
    draw.down(way, &text_pointer(x, y, 20000.0), &mut cx);
    draw.up(&text_pointer(x, y, 20010.0), &mut cx);
    draw.down(way, &text_pointer(x, y, 20150.0), &mut cx);
    draw.up(&text_pointer(x, y, 20160.0), &mut cx);
    assert!(draw.text.active() && cx.store.ui().tool == "text");
}

#[test]
fn the_numbers_follow_a_drag_and_a_typed_one_lands_after_what_was_open() {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::edit::cmds::{EditCmd, NumChange};
    use crate::app::edit::numbers::Picked;
    let mut run = Run::new(&one_rectangle_doc());
    pick_r(&mut run);
    run.store.set_ui_with(|u| u.tool = "select".into());
    run.settle();
    let boxed = |r: &mut Run| {
        let (cx, draw) = r.cx(1.0);
        let Picked::Shapes(b) = draw.picked_box(cx.store) else { panic!("shapes") };
        [b.x, b.y, b.w, b.h].map(|v| (v * 1000.0).round() / 1000.0)
    };
    let was = boxed(&mut run);
    let mid = (was[0] + was[2] / 2.0, was[1] + was[3] / 2.0);
    let way = Tool::of("select").unwrap();
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.down(way, &mouse(mid.0, mid.1), &mut cx);
        draw.move_to(&mouse(mid.0 + 30.0, mid.1 + 20.0), &mut cx);
    }
    let on_the_way = boxed(&mut run);
    assert!((on_the_way[0] - was[0]).abs() > 20.0, "it goes with the drag: {was:?} {on_the_way:?}");
    {
        let (mut cx, draw) = run.cx(1.0);
        draw.up(&mouse(mid.0 + 30.0, mid.1 + 20.0), &mut cx);
    }
    let moved = boxed(&mut run);
    run.draw.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Number(NumChange::Size { w: Some(was[2] * 2.0), h: None, keep: true })));
    run.settle();
    let after = boxed(&mut run);
    assert_eq!(after, [moved[0], moved[1], was[2] * 2.0, was[3] * 2.0]);
    run.draw.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Number(NumChange::Move { x: Some(7.0), y: None })));
    run.settle();
    assert_eq!(boxed(&mut run), [7.0, after[1], after[2], after[3]]);
    run.store.set_ui_with(|u| u.selection = Vec::new());
    let (cx, draw) = run.cx(1.0);
    assert_eq!(draw.picked_box(cx.store), Picked::Nothing);
}

#[test]
fn a_number_finished_by_a_click_on_the_page_goes_to_what_it_was_typed_for() {
    use crate::app::draw::clip::ToolCmd;
    use crate::app::edit::cmds::{EditCmd, NumChange};
    let mut run = Run::new(&one_rectangle_doc());
    pick_r(&mut run);
    run.store.set_ui_with(|u| u.tool = "select".into());
    run.settle();
    let who = {
        let (cx, draw) = run.cx(1.0);
        draw.who_now(cx.store)
    };
    // The click has let go of everything by the time the number comes.
    run.store.set_ui_with(|u| u.selection = Vec::new());
    run.draw.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::On(Box::new(who), Box::new(EditCmd::Number(NumChange::Move { x: Some(7.0), y: None })))));
    run.settle();
    assert!(run.store.ui().selection.is_empty(), "what the click did stays");
    let shape = r_shape(run.store.doc());
    let b = fl_doc::shape_geom::shape_bounds(run.store.doc(), &fl_doc::shape_kinds::ShapeKinds::new(), &shape);
    assert!((b.x - 7.0).abs() < 1e-6, "{b:?}");
}
