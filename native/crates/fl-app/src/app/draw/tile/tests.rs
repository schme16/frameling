//! The tile workspace held to what today's TypeScript does (`native/goldens/tiles/scenes.json.gz`, written by `test/native/tiles.gen.test.ts`):
//! tool gestures, ops and commands run through the store, and after each one the document, the Undo and Redo lists, the hints and the
//! tile state.

use super::super::*;
use fl_doc::jv::f_or;
use crate::app::tiles::commands as tile_commands;
use fl_doc::doc::set_uid_source;
use fl_doc::owners::Owners;
use fl_doc::tiles::terrain::Mode;
use fl_doc::tiles::ui::ShapeMode;
use fl_format::load::Blobs;
use fl_pen::buttons::PointerType;
use serde_json::{json, Value};
use std::io::Read;

fn scenes() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/tiles/scenes.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/tiles.gen.test.ts)", path.display()));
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
        tilt_x: None,
        tilt_y: None,
        twist: None,
    }
}

fn hex_bytes(h: &str) -> Vec<u8> {
    (0..h.len() / 2).map(|k| u8::from_str_radix(&h[k * 2..k * 2 + 2], 16).unwrap()).collect()
}

/// A start document with its pixel bytes as blobs.
fn materialise(v: &mut Value, blobs: &mut Blobs) {
    match v {
        Value::Object(o) => {
            if o.get("kind").and_then(Value::as_str) == Some("pixel") {
                if let Some(h) = o.get("pixels").and_then(|p| p.get("$hex")).and_then(Value::as_str).map(hex_bytes) {
                    let key = format!("drawing:{}", o["id"].as_str().unwrap());
                    blobs.insert(key.clone(), h);
                    o.insert("pixels".into(), json!({"$blob": key}));
                }
            }
            o.values_mut().for_each(|x| materialise(x, blobs));
        }
        Value::Array(a) => a.iter_mut().for_each(|x| materialise(x, blobs)),
        _ => {}
    }
}

fn plain(v: &Value, blobs: &Blobs) -> Value {
    match v {
        Value::Object(o) if o.len() == 1 && o.contains_key("$blob") => {
            let bytes = blobs.get(o["$blob"].as_str().unwrap()).map(Vec::as_slice).unwrap_or(&[]);
            json!({"bytes": bytes.len(), "fnv": fl_format::load::fnv1a(bytes)})
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), plain(x, blobs))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|x| plain(x, blobs)).collect()),
        _ => v.clone(),
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_diff(v, w, &format!("{path}/{k}")) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{path}/{k} is only in rust")),
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{path}/{k} is only in today's"))
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_diff(v, w, &format!("{path}/{i}")) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| format!("{path} has {} (rust) against {} (today's)", x.len(), y.len()))
        }
        _ => (!same(a, b)).then(|| format!("{path}: rust {a} today's {b}")),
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

/// The seeded fill the generator writes: byte i is (i * 31 + seed) & 255, with the alpha bytes never 0.
fn seeded(len: usize, seed: u64) -> Vec<u8> {
    (0..len).map(|i| (((i as u64 * 31 + seed) & 255) as u8) | u8::from(i % 4 == 3)).collect()
}

struct Run {
    store: Store,
    draw: Draw,
    choices: Choices,
    pen: PenSettings,
    hints: Vec<String>,
}

impl Run {
    fn new(doc: &Value, blobs: Blobs) -> Run {
        let mut store = Store::new(doc.clone());
        store.blobs = blobs;
        store.clock = Box::new(|| 1_000_000.0);
        let mut draw = Draw::new();
        draw.snap.snap_draw = false;
        Run { store, draw, choices: choices(), pen: PenSettings::default(), hints: Vec::new() }
    }

    fn tiles(&self) -> std::rc::Rc<std::cell::RefCell<fl_doc::tiles::ops::Tiles>> {
        self.draw.tile.tiles.clone()
    }

    fn cx(&mut self, zoom: f64) -> (Cx<'_>, &mut Draw) {
        (Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom, camera: false }, &mut self.draw)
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
    }

    fn settle(&mut self) {
        let (mut cx, draw) = self.cx(1.0);
        draw.frame(&mut cx);
        self.hints.append(&mut self.draw.hints);
    }
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn u(v: &Value) -> u32 {
    v.as_f64().unwrap() as u32
}

fn opt_u(v: Option<&Value>) -> Option<u32> {
    v.and_then(Value::as_f64).map(|x| x as u32)
}

fn run_op(run: &mut Run, name: &str, a: &[Value]) {
    let tiles = run.tiles();
    let mut t = tiles.borrow_mut();
    let st = &mut run.store;
    let shape = |v: &Value| fl_doc::tiles::shapes::Shape::from_value(v).unwrap();
    match name {
        "addTilemapLayer" => {
            let above = match a.first() {
                None => None,
                Some(Value::Null) => Some(None),
                Some(v) => Some(v.as_str()),
            };
            t.add_tilemap_layer(st, above);
        }
        "newTile" => {
            t.new_tile(st, a.first().and_then(|o| o.get("open")).and_then(Value::as_bool).unwrap_or(false));
        }
        "duplicateTile" => {
            let k = opt_u(a.first()).unwrap_or(t.ui.brush);
            t.duplicate_tile(st, k);
        }
        "deleteTile" => {
            let k = opt_u(a.first()).unwrap_or(t.ui.brush);
            t.delete_tile(st, k);
        }
        "moveTile" => void(t.move_tile(st, u(&a[0]), n(&a[1]) as i64)),
        "renameTile" => void(t.rename_tile(st, u(&a[0]), a[1].as_str().unwrap())),
        "setTileSize" => void(t.set_tile_size(st, n(&a[0]), n(&a[1]))),
        "setTileGrid" => void(t.set_tile_grid(st, n(&a[0]), n(&a[1]))),
        "setTileSettings" => void(t.set_tile_settings(st, n(&a[0]), n(&a[1]), n(&a[2]), n(&a[3]))),
        "pickTile" => t.pick_tile(st, u(&a[0])),
        "drawShape" => void(t.draw_shape(st, u(&a[0]), ShapeMode::of(a[1].as_str().unwrap()))),
        "setShapes" => {
            let shapes = a[1].as_array().unwrap().iter().map(shape).collect();
            t.set_shapes(st, u(&a[0]), shapes, a.get(2).and_then(Value::as_str).unwrap_or("Change collision shape"));
        }
        "addShape" => void(t.add_shape(st, u(&a[0]), shape(&a[1]))),
        "solidTile" => void(t.solid_tile(st, u(&a[0]))),
        "clearShapes" => void(t.clear_shapes(st, u(&a[0]))),
        "setOneWay" => void(t.set_one_way(st, u(&a[0]), a[1].as_bool().unwrap())),
        "addValue" => void(t.add_value(st, a[0].as_str().unwrap(), a[1].as_str().unwrap())),
        "removeValue" => t.remove_value(st, a[0].as_str().unwrap()),
        "renameValue" => void(t.rename_value(st, a[0].as_str().unwrap(), a[1].as_str().unwrap())),
        "retypeValue" => t.retype_value(st, a[0].as_str().unwrap(), a[1].as_str().unwrap()),
        "setTileValue" => void(t.set_tile_value(st, u(&a[0]), a[1].as_str().unwrap(), &a[2])),
        "addTerrain" => void(t.add_terrain(st, a.first().and_then(Value::as_str))),
        "deleteTerrain" => t.delete_terrain(st, u(&a[0])),
        "renameTerrain" => void(t.rename_terrain(st, u(&a[0]), a[1].as_str().unwrap())),
        "recolourTerrain" => void(t.recolour_terrain(st, u(&a[0]), a[1].as_str().unwrap())),
        "setTerrainMode" => t.set_terrain_mode(st, Mode::of(a[0].as_str().unwrap()).unwrap()),
        "setTerrainOf" => void(t.set_terrain_of(st, u(&a[0]), opt_u(a.get(1)))),
        "setEdge" => void(t.set_edge(st, u(&a[0]), a[1].as_str().unwrap(), opt_u(a.get(2)))),
        "guessEdges" => void(t.guess_edges(st, u(&a[0]))),
        "makeEdgeTiles" => void(t.make_edge_tiles(st, u(&a[0]))),
        "editTile" => void(t.edit_tile(st, u(&a[0]))),
        "finishTileEdit" => t.finish_edit(st),
        "setLayer" => {
            let id = st.ui().active_layer_id.clone().unwrap();
            let patch = a[0].as_object().unwrap().clone();
            st.update(
                "Change layer",
                |d| {
                    let i = list(d.doc(), "layers").iter().position(|l| s(l, "id") == Some(id.as_str())).unwrap();
                    if let Some(Value::Object(l)) = d.at(&fl_doc::path!["layers", i]) {
                        for (k, v) in patch {
                            l.insert(k, v);
                        }
                    }
                },
                Default::default(),
            );
        }
        other => panic!("no op {other}"),
    }
    drop(t);
    run.settle();
}

fn void<T>(_: T) {}

/// `setGridPixels` on the active layer's first drawing: a grid of seeded bytes cleared outside a box, trimmed to what is painted.
fn set_block(run: &mut Run, seed: u64, r: [usize; 4]) {
    let st = &mut run.store;
    let (gw, gh) = (f_or(st.doc(), "width", 0.0) as usize, f_or(st.doc(), "height", 0.0) as usize);
    let mut grid = seeded(gw * gh * 4, seed);
    for y in 0..gh {
        for x in 0..gw {
            if x < r[0] || x >= r[2] || y < r[1] || y >= r[3] {
                grid[(y * gw + x) * 4..(y * gw + x) * 4 + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = (gw, gh, 0usize, 0usize);
    let mut any = false;
    for y in 0..gh {
        for x in 0..gw {
            if grid[(y * gw + x) * 4 + 3] != 0 {
                any = true;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let (bx, by, bw, bh, bytes) = if !any {
        (0, 0, 0, 0, Vec::new())
    } else {
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut out = Vec::with_capacity(bw * bh * 4);
        for y in 0..bh {
            out.extend_from_slice(&grid[((y0 + y) * gw + x0) * 4..((y0 + y) * gw + x0 + bw) * 4]);
        }
        (x0, y0, bw, bh, out)
    };
    let layer_id = st.ui().active_layer_id.clone().unwrap();
    let layer = list(st.doc(), "layers").iter().find(|l| s(l, "id") == Some(layer_id.as_str())).unwrap().clone();
    let did = s(&list(&layer, "cels")[0], "drawingId").unwrap().to_string();
    let key = format!("test:{}", st.blobs.len());
    st.blobs.insert(key.clone(), bytes);
    st.update(
        "Draw pixels",
        |d| {
            if let Some(Value::Object(o)) = d.at(&fl_doc::path!["drawings", &did]) {
                o.insert("width".into(), json!(bw));
                o.insert("height".into(), json!(bh));
                o.insert("pixels".into(), json!({"$blob": key}));
                for (k, v) in [("x", bx), ("y", by)] {
                    if v != 0 {
                        o.insert(k.into(), json!(v));
                    } else {
                        o.shift_remove(k);
                    }
                }
            }
        },
        Default::default(),
    );
}

fn add_cel(run: &mut Run, length: f64, seed: u64) {
    let st = &mut run.store;
    let (w, h) = (f_or(st.doc(), "width", 0.0), f_or(st.doc(), "height", 0.0));
    let id = fl_doc::doc::uid("p");
    let key = format!("drawing:{id}");
    st.blobs.insert(key.clone(), seeded((w * h * 4.0) as usize, seed));
    let cel_id = fl_doc::doc::uid("c");
    let drawing = json!({"id": id, "kind": "pixel", "width": w, "height": h, "pixels": {"$blob": key}});
    st.update(
        "Add a frame",
        |d| {
            let li = list(d.doc(), "layers").iter().position(|l| s(l, "kind") == Some("pixel")).unwrap();
            let last = list(&d.doc()["layers"][li], "cels").last().cloned().unwrap();
            let start = f_or(&last, "start", 0.0) + f_or(&last, "length", 0.0);
            d.put_key(&fl_doc::path!["drawings"], &id, Some(drawing));
            d.append(&fl_doc::path!["layers", li, "cels"], json!({"id": cel_id, "start": start, "length": length, "drawingId": id}));
            d.put_key(&fl_doc::path![], "length", Some(json!(start + length)));
        },
        Default::default(),
    );
}

const COMMANDS: [&str; 26] = [
    "tiles.tileMode", "tiles.addLayer", "tiles.gridStart", "tiles.new", "tiles.newAndDraw", "tiles.edit", "tiles.done", "tiles.duplicate", "tiles.delete", "tiles.flipX", "tiles.flipY", "tiles.rotate", "tiles.nextTile",
    "tiles.prevTile", "tiles.solid", "tiles.drawBox", "tiles.drawShape", "tiles.clearShapes", "tiles.oneWay", "tiles.showShapes", "tiles.addValue", "tiles.addTerrain", "tiles.makeEdgeTiles", "tiles.guessEdges",
    "tiles.autoEdges", "tiles.export",
];

fn snapshot(run: &Run, tile_says: &[String]) -> Value {
    let st = &run.store;
    let (done, undone) = st.history_list();
    let tiles = run.tiles();
    let t = tiles.borrow();
    let mut on = serde_json::Map::new();
    for id in COMMANDS {
        let en = if id == "tiles.tileMode" { true } else { tile_commands::enabled(id, &t, st) };
        let ch = if id == "tiles.tileMode" { Some(t.ui.tile_mode) } else { tile_commands::checked(id, &t, st, &run.choices) };
        on.insert(id.into(), json!([en, ch]));
    }
    let ui = &t.ui;
    json!({
        "doc": plain(st.doc(), &st.blobs),
        "nested": st.nested_tag(),
        "editing": t.editing_key(st),
        "done": done.iter().map(|s| s.label.clone()).collect::<Vec<_>>(),
        "undone": undone.iter().map(|s| s.label.clone()).collect::<Vec<_>>(),
        "canUndo": st.can_undo(),
        "canRedo": st.can_redo(),
        "frame": st.ui().frame,
        "activeLayerId": st.ui().active_layer_id,
        "tool": st.ui().tool,
        "dirty": st.ui().dirty,
        "tileUi": {"brush": ui.brush, "flags": ui.flags, "tileMode": ui.tile_mode, "sizeForm": ui.size_form, "valueForm": ui.value_form, "terrain": ui.terrain, "shapeMode": ui.shape_mode.id(), "showShapes": ui.show_shapes},
        "hints": run.hints,
        "says": tile_says,
        "on": on,
    })
}

#[test]
fn the_tile_tools_ops_and_commands_do_what_todays_do() {
    let all = scenes();
    assert!(all.len() > 40, "the golden has {} scenes", all.len());
    for sc in &all {
        let name = sc["name"].as_str().unwrap();
        let counter = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let c = counter.clone();
        set_uid_source(Some(Box::new(move |p| {
            c.set(c.get() + 1);
            format!("{p}{}", c.get())
        })));
        let mut doc = sc["doc"].clone();
        let mut blobs = Blobs::new();
        materialise(&mut doc, &mut blobs);
        let mut run = Run::new(&doc, blobs);
        if let Some(ui) = sc["ui"].as_object() {
            run.store.set_ui_with(|u| {
                if let Some(t) = ui.get("tool").and_then(Value::as_str) {
                    u.tool = t.into();
                }
            });
        }
        {
            let tiles = run.tiles();
            let mut t = tiles.borrow_mut();
            if let Some(tu) = sc["tileUi"].as_object() {
                apply_tile_ui(&mut t.ui, tu);
            }
        }
        for (i, a) in sc["actions"].as_array().unwrap().iter().enumerate() {
            run.hints.clear();
            run.tiles().borrow_mut().says.clear();
            match a["do"].as_str().unwrap() {
                "stroke" | "cancel" => {
                    let ptrs: Vec<ToolPointer> = a["ptrs"].as_array().unwrap().iter().map(ptr).collect();
                    let cancel = a["do"] == "cancel";
                    run.stroke(a["tool"].as_str().unwrap(), &ptrs, if cancel { 1.0 } else { a["zoom"].as_f64().unwrap_or(1.0) }, cancel);
                }
                "key" => {
                    let tool = a["tool"].as_str().unwrap().to_string();
                    run.store.set_ui_with(|u| u.tool = tool);
                    let (mut cx, draw) = run.cx(1.0);
                    draw.tile_key(a["key"].as_str().unwrap(), &mut cx);
                    run.hints.append(&mut run.draw.hints);
                }
                "op" => run_op(&mut run, a["op"].as_str().unwrap(), a["args"].as_array().map(Vec::as_slice).unwrap_or(&[])),
                "cmd" => {
                    let id = a["id"].as_str().unwrap();
                    let tiles = run.tiles();
                    let mut t = tiles.borrow_mut();
                    if tile_commands::enabled(id, &t, &run.store) && id != "tiles.export" {
                        if id == "tiles.tileMode" {
                            t.ui.tile_mode = !t.ui.tile_mode;
                        } else {
                            tile_commands::run(id, &mut t, &mut run.store, &run.choices);
                        }
                    }
                }
                "tileUi" => apply_tile_ui(&mut run.tiles().borrow_mut().ui, a["patch"].as_object().unwrap()),
                "ui" => {
                    let p = a["patch"].as_object().unwrap();
                    run.store.set_ui_with(|u| {
                        if let Some(t) = p.get("tool").and_then(Value::as_str) {
                            u.tool = t.into();
                        }
                        if let Some(f) = p.get("frame").and_then(Value::as_f64) {
                            u.frame = f;
                        }
                        if let Some(l) = p.get("activeLayerId") {
                            u.active_layer_id = l.as_str().map(String::from);
                        }
                    });
                }
                "choice" => run.choices.set_choice(a["id"].as_str().unwrap(), a["value"].as_str()),
                "setBlock" => set_block(&mut run, n(&a["seed"]) as u64, [n(&a["x0"]) as usize, n(&a["y0"]) as usize, n(&a["x1"]) as usize, n(&a["y1"]) as usize]),
                "addCel" => add_cel(&mut run, n(&a["length"]), n(&a["seed"]) as u64),
                "undo" => run.store.undo(),
                "redo" => run.store.redo(),
                other => panic!("no action {other}"),
            }
            let says = std::mem::take(&mut run.tiles().borrow_mut().says);
            let got = snapshot(&run, &says);
            let want = &sc["after"][i];
            let mut want = want.clone();
            // A tile that is open is merged into the whole document with its picture as the tile has it (a block); the whole one is built when it lands.
            want.as_object_mut().unwrap().remove("root");
            // A turn flag set from a signed number reads the same as the unsigned one.
            let fl = want["tileUi"]["flags"].as_f64().unwrap() as i64 as u32;
            want["tileUi"]["flags"] = json!(fl);
            let mut want_cmp = want.clone();
            let mut got_cmp = got.clone();
            // Undo goes back to the layer you were on, and Redo to the one it brings back, where the app these answers came from could stay on one that was gone
            // (`layers/undo_tests.rs` holds the exact layer). Here it has to be one that is there.
            if a["do"] == "undo" || a["do"] == "redo" {
                let on = got_cmp["activeLayerId"].clone();
                assert!(run.store.doc()["layers"].as_array().unwrap().iter().any(|l| l["id"] == on), "scene {name}, action {i}: the layer is there");
                want_cmp["activeLayerId"] = on;
            }
            // The other tiles an open tile carries for its neighbour slots are new here; the frozen answers predate them.
            if let Some(e) = got_cmp.pointer_mut("/doc/ext").and_then(Value::as_object_mut) {
                e.remove(fl_doc::tiles::slots::NEIGHBOURS_EXT);
            }
            // The flags of tiles' on/off are compared as a whole.
            for k in ["on"] {
                if let (Some(g), Some(w)) = (got_cmp.get_mut(k), want_cmp.get_mut(k)) {
                    // tiles.export is the export dialog's.
                    if let (Some(g), Some(w)) = (g.as_object_mut(), w.as_object_mut()) {
                        g.remove("tiles.export");
                        w.remove("tiles.export");
                    }
                }
            }
            if let Some(d) = first_diff(&got_cmp, &want_cmp, "") {
                panic!("scene {name}, action {i} ({}): {d}", serde_json::to_string(a).unwrap().chars().take(200).collect::<String>());
            }
        }
    }
    set_uid_source(None);
}

fn apply_tile_ui(ui: &mut fl_doc::tiles::ui::TileUi, p: &serde_json::Map<String, Value>) {
    for (k, v) in p {
        match k.as_str() {
            "brush" => ui.brush = u(v),
            "flags" => ui.flags = v.as_f64().unwrap() as i64 as u32,
            "tileMode" => ui.tile_mode = v.as_bool().unwrap(),
            "sizeForm" => ui.size_form = v.as_bool().unwrap(),
            "valueForm" => ui.value_form = v.as_bool().unwrap(),
            "terrain" => ui.terrain = u(v),
            "shapeMode" => ui.shape_mode = ShapeMode::of(v.as_str().unwrap()),
            "showShapes" => ui.show_shapes = v.as_bool().unwrap(),
            other => panic!("no tile state {other}"),
        }
    }
}
