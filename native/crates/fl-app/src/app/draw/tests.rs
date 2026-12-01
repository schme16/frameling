//! The drawing tools held to what today's TypeScript does (`native/goldens/draw`, written by `test/native/draw.gen.test.ts`).

use super::*;
use fl_doc::doc::set_uid_source;
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use serde_json::{json, Value};
use std::io::Read;

fn scenes() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/draw/scenes.json.gz");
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
}

fn choices() -> Choices {
    let (_, defs) = crate::app::shell::data::load_catalogue();
    let c = Choices::new(Owners::new(), None);
    for d in defs {
        c.register_choice(d);
    }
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
        Run { store, draw, choices: choices(), pen: PenSettings::default(), now, hints: Vec::new(), says: Vec::new(), asked: Default::default() }
    }

    fn store_ref(&self) -> &Store {
        &self.store
    }

    fn cx(&mut self, zoom: f64) -> (Cx<'_>, &mut Draw) {
        (Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom }, &mut self.draw)
    }

    /// A frame passes: the answers that came and the commands queued are taken.
    fn settle(&mut self) {
        let (mut cx, draw) = self.cx(1.0);
        draw.frame(&mut cx);
        self.hints.append(&mut self.draw.hints);
        self.says.append(&mut self.draw.says);
    }

    fn command(&mut self, id: &str) {
        let (_, cmd) = commands::SELECTION.iter().find(|(c, _)| *c == id).unwrap_or_else(|| panic!("command {id}"));
        self.draw.cmds.borrow_mut().push(cmd.clone());
        self.settle();
    }

    fn stroke(&mut self, tool: &str, ptrs: &[ToolPointer], zoom: f64, cancel: bool) {
        let t = Tool::of(tool).unwrap();
        let (mut cx, draw) = self.cx(zoom);
        cx.store.set_ui_with(|ui| {
            ui.tool = tool.to_string();
            ui.zoom = zoom;
        });
        draw.down(t, &ptrs[0], &mut cx);
        for p in &ptrs[1..ptrs.len() - 1] {
            draw.move_to(p, &mut cx);
        }
        if cancel {
            draw.cancel(&mut cx);
        } else {
            draw.up(ptrs.last().unwrap(), &mut cx);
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
    let scenes = scenes();
    assert!(scenes.len() > 25);
    for sc in &scenes {
        let name = sc["name"].as_str().unwrap();
        // Ids are the prefix and a count, the same as the generator hands out.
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
            close(run.store.doc(), &want["doc"], 1e-9, &format!("{at}: doc"));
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
        let cx = Context { pen: &pen, host: fl_pen::buttons::PenHost::default(), tool: "brush", zoom: 1.0, effect: None, hover_drag: false, paint_wells: false, hand: false, phases: [0.1, 0.2, 0.3, 0.4] };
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
    let Live::Stroke(shape) = live else { panic!("the brush's line is a stroke") };
    assert_eq!(shape["points"].as_array().unwrap().len(), 9);
    // The preview never takes an id from the document's source.
    assert_eq!(shape["id"], "live");
    assert!(!run.store.can_undo(), "nothing landed yet");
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
    run.stroke("pencil", &[ptr(&json!({"x": 10.0, "y": 10.0, "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": 0.0})), ptr(&json!({"x": 20.0, "y": 10.0, "pressure": 0.5, "hasPressure": false, "shift": false, "alt": false, "mod": false, "button": 0, "pointerType": "mouse", "time": 8.0}))], 1.0, false);
    assert_eq!(run.hints.len(), 1);
    assert!(run.hints[0].contains("vector layers"));
    assert!(!run.store.can_undo());
}
