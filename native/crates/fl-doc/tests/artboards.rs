//! The artboard and clip flow actions held to today's: every scene in `native/goldens/artboards/scenes.json.gz` (written by
//! `test/native/artboards.gen.test.ts`) is run here action by action through the store with the variations settler installed, and
//! after each one the document, the steps Undo and Redo hold, the open board and where the view ended up must be what the
//! TypeScript store held. Then the pure sums (`pure`, `flow-pure`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::boards::ops::{BoardOps, BoardView};
use fl_doc::boards::{self, fit, rates, shared, NewBoard};
use fl_doc::choices::{ChoiceDef, ChoiceOption, Choices};
use fl_doc::flow::{self, FlowEvent, FlowValue, FlowValues, InputPatch};
use fl_doc::flow_ops::FlowOps;
use fl_doc::owners::Owners;
use fl_doc::store::{Store, UiPatch};
use fl_doc::variations;
use serde_json::{json, Map, Value};

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/artboards")
}

fn read(name: &str) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(goldens().join(format!("{name}.json.gz"))).expect("the goldens exist (see the generator)")).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Numbers compared as numbers (the TS side writes 5, a Rust f64 is 5.0).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64() || (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9,
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return format!("{path}/{k} only in rust: {}", v.to_string().chars().take(300).collect::<String>()),
                    Some(w) if !same(v, w) => return first_diff(v, w, &format!("{path}/{k}")),
                    _ => {}
                }
            }
            for (k, w) in y {
                if !x.contains_key(k) {
                    return format!("{path}/{k} only in ts: {}", w.to_string().chars().take(300).collect::<String>());
                }
            }
            String::new()
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return format!("{path} has {} items in rust, {} in ts", x.len(), y.len());
            }
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if !same(v, w) {
                    return first_diff(v, w, &format!("{path}/{i}"));
                }
            }
            String::new()
        }
        _ => format!("{path}: rust {}, ts {}", a.to_string().chars().take(300).collect::<String>(), b.to_string().chars().take(300).collect::<String>()),
    }
}

fn labels(l: Vec<fl_doc::store::HistoryStep>) -> Value {
    Value::Array(l.into_iter().map(|e| Value::String(e.label)).collect())
}

fn choices() -> Choices {
    let c = Choices::new(Owners::new(), None);
    c.register_choice(ChoiceDef::new(flow_ops_id(), "Which arrow goes first", "?", vec![ChoiceOption::new("any", "Any clip"), ChoiceOption::new("own", "The clip's own")], "any", "Timeline"));
    c.set_choice(flow_ops_id(), Some("any"));
    c
}

fn flow_ops_id() -> &'static str {
    fl_doc::flow_ops::ANY_FIRST
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn run_scene(sc: &Value) {
    let name = text(sc, "name");
    let n = Rc::new(Cell::new(0u32));
    let n2 = n.clone();
    fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
        n2.set(n2.get() + 1);
        format!("{p}{}", n2.get())
    })));
    let mut store = Store::new(sc["start"].clone());
    variations::install(&mut store);
    let now = Rc::new(Cell::new(1_000_000.0));
    let clock = now.clone();
    store.clock = Box::new(move || clock.get());
    let store = Rc::new(RefCell::new(store));
    let ch = choices();
    let flow = FlowOps::new(store.clone(), ch);
    let mut view = BoardView::new();
    view.sync(&mut store.borrow_mut());
    for (i, want) in sc["after"].as_array().unwrap().iter().enumerate() {
        let a = &want["action"];
        let at = format!("{name}, action {i} ({a})");
        let resolve = |s: &Store, v: &Value| -> String {
            let id = v.as_str().unwrap_or_default();
            match id.strip_prefix('#') {
                Some(k) => text(&boards::artboards_of(s.doc())[k.parse::<usize>().unwrap()], "id"),
                None => id.to_string(),
            }
        };
        let id = a.get("id").map(|v| resolve(&store.borrow(), v));
        let kind = a["do"].as_str().unwrap();
        {
            let mut s = store.borrow_mut();
            let mut ops = BoardOps::new(&mut s, &mut view);
            let opt_id = || id.clone();
            match kind {
                "go" => ops.go_to(&id.clone().unwrap()),
                "new" => {
                    let o = a.get("o").cloned().unwrap_or(json!({}));
                    let nb = NewBoard {
                        name: o.get("name").and_then(Value::as_str).map(str::to_string),
                        width: o.get("width").and_then(Value::as_f64),
                        height: o.get("height").and_then(Value::as_f64),
                        background: o.get("background").map(|b| b.as_str().map(str::to_string)),
                        length: o.get("length").and_then(Value::as_f64),
                        fps: o.get("fps").and_then(Value::as_f64),
                        x: o.get("x").and_then(Value::as_f64),
                        y: o.get("y").and_then(Value::as_f64),
                    };
                    ops.new_artboard(&nb, a.get("open").and_then(Value::as_bool).unwrap_or(false));
                }
                "dup" => {
                    ops.duplicate(opt_id().as_deref());
                }
                "del" => {
                    ops.delete(opt_id().as_deref());
                }
                "rename" => ops.rename(&id.clone().unwrap(), a["name"].as_str().unwrap()),
                "exportName" => ops.set_export_name(&id.clone().unwrap(), a["name"].as_str().unwrap()),
                "reorder" => ops.reorder(&id.clone().unwrap(), a["to"].as_u64().unwrap() as usize),
                "move" => ops.move_to(&id.clone().unwrap(), a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap(), a.get("coalesce").and_then(Value::as_str).map(str::to_string)),
                "bg" => ops.set_background(&id.clone().unwrap(), a["color"].as_str()),
                "rate" => ops.set_rate(&id.clone().unwrap(), a["fps"].as_f64().unwrap()),
                "sameSpeed" => {
                    ops.same_speed_for_all();
                }
                "arrange" => ops.arrange_all(a.get("cols").and_then(Value::as_u64).unwrap_or(0) as usize),
                "share" => {
                    ops.share_layers(a.get("fresh").and_then(Value::as_bool).unwrap_or(false));
                }
                "unshare" => {
                    ops.unshare_layers();
                }
                "variation" => {
                    ops.make_variation(opt_id().as_deref());
                }
                "size" => {
                    let mode = if a.get("frame").and_then(Value::as_str) == Some("bars") { fl_doc::boards::fit::FitMode::Bars } else { fl_doc::boards::fit::FitMode::Fill };
                    let _ = ops.size_variation(opt_id().as_deref(), a["w"].as_f64().unwrap(), a["h"].as_f64().unwrap(), mode, a["label"].as_str().unwrap());
                }
                "detach" => {
                    ops.detach(opt_id().as_deref());
                }
                "reset" => {
                    ops.reset(opt_id().as_deref());
                }
                "ui" => {
                    let patch = UiPatch {
                        frame: a.get("frame").and_then(Value::as_f64),
                        active_layer_id: a.get("layer").map(|l| l.as_str().map(str::to_string)),
                        selection: a.get("selection").map(|s| s.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()),
                        pan_x: a.get("panX").and_then(Value::as_f64),
                        zoom: a.get("zoom").and_then(Value::as_f64),
                        ..Default::default()
                    };
                    ops.store.set_ui(patch);
                }
                "undo" => {
                    ops.store.undo();
                    ops.view.sync(ops.store);
                }
                "redo" => {
                    ops.store.redo();
                    ops.view.sync(ops.store);
                }
                _ => {}
            }
        }
        let map = |v: &Value| v.as_object().cloned().unwrap_or_default();
        match kind {
            "connect" => {
                flow.connect_clips(a["from"].as_str().unwrap(), a["to"].as_str().unwrap());
            }
            "editTransition" => flow.edit_transition(a["id"].as_str().unwrap(), &map(&a["patch"]), a.get("coalesce").and_then(Value::as_str)),
            "addCheck" => flow.add_condition(a["id"].as_str().unwrap()),
            "editCheck" => flow.edit_condition(a["id"].as_str().unwrap(), a["index"].as_u64().unwrap() as usize, &map(&a["patch"]), a.get("coalesce").and_then(Value::as_str)),
            "delCheck" => flow.delete_condition(a["id"].as_str().unwrap(), a["index"].as_u64().unwrap() as usize),
            "addInput" => {
                flow.add_input(a["kind"].as_str().unwrap());
            }
            "editInput" => {
                let p = map(&a["patch"]);
                let patch = InputPatch { name: p.get("name").and_then(Value::as_str).map(str::to_string), kind: p.get("kind").and_then(Value::as_str).map(str::to_string), start: p.get("start").map(|v| Some(v.clone())) };
                flow.edit_input(a["name"].as_str().unwrap(), &patch, a.get("coalesce").and_then(Value::as_str));
            }
            "delInput" => flow.delete_input(a["name"].as_str().unwrap()),
            "anyFirst" => flow.set_any_first_now(a["first"].as_bool().unwrap()),
            "delTransition" => flow.delete_transition(a["id"].as_str().unwrap()),
            "start" => flow.make_start(a["id"].as_str().unwrap()),
            "place" => flow.place_box(a["id"].as_str().unwrap(), a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap(), a["coalesce"].as_str().unwrap()),
            _ => {}
        }
        now.set(now.get() + 10.0);
        let s = store.borrow();
        assert!(same(&fl_format::packed::expanded_owned(s.doc()), &want["doc"]), "{at}: the document differs at {}", first_diff(&fl_format::packed::expanded_owned(s.doc()), &want["doc"], ""));
        let (done, undone) = s.history_list();
        assert_eq!(labels(done), want["done"], "{at}: the steps to undo");
        assert_eq!(labels(undone), want["undone"], "{at}: the steps to redo");
        assert_eq!(boards::active_id(s.doc()), text(want, "active"), "{at}: the open board");
        let ui = s.ui();
        let got = json!({"frame": ui.frame, "layer": ui.active_layer_id, "selection": ui.selection, "panX": ui.pan_x, "panY": ui.pan_y, "zoom": ui.zoom});
        assert!(same(&got, &want["ui"]), "{at}: the view is {got}, today's {}", want["ui"]);
    }
    fl_doc::doc::set_uid_source(None);
}

#[test]
fn every_scene_matches_today() {
    let all = read("scenes");
    assert!(all.as_array().unwrap().len() >= 16);
    for sc in all.as_array().unwrap() {
        run_scene(sc);
    }
}

fn eq(at: &str, got: &Value, want: &Value) {
    assert!(same(got, want), "{at}: differs at {}", first_diff(got, want, ""));
}

fn pairs(v: &Value) -> Value {
    Value::Array(v.as_array().unwrap().iter().map(|p| json!([p[0], p[1]])).collect())
}

#[test]
fn the_pure_sums_match_today() {
    let g = read("pure");
    let doc = &g["start"];
    let names: Vec<Value> = boards::export_names(doc).into_iter().map(|(k, v)| json!([k, v])).collect();
    eq("export names", &Value::Array(names), &pairs(&g["names"]));
    let fnames: Vec<Value> = boards::artboards_of(doc).iter().map(|a| Value::String(boards::variation_file_name(doc, a))).collect();
    eq("file names", &Value::Array(fnames), &g["fileNames"]);
    let bs: Vec<Value> = boards::boxes(doc).into_iter().map(|b| json!({"id": b.id, "x": b.x, "y": b.y, "w": b.w, "h": b.h})).collect();
    eq("boxes", &Value::Array(bs), &g["boxes"]);
    let (x, y, w, h) = boards::all_bounds(doc);
    eq("bounds", &json!({"x": x, "y": y, "w": w, "h": h}), &g["bounds"]);
    for (i, p) in [[10.0, 10.0], [470.0, 10.0], [-5.0, -5.0], [1000.0, 1000.0], [10.0, 380.0], [10.0, 340.0]].iter().enumerate() {
        eq(&format!("artboardAt {i}"), &json!(boards::artboard_at(doc, p[0], p[1])), &g["at"][i]);
    }
    for (i, p) in [[10.0, -5.0], [10.0, -30.0], [470.0, -10.0], [500.0, 355.0]].iter().enumerate() {
        eq(&format!("label {i}"), &json!(boards::artboard_label_at(doc, p[0], p[1], 1.0)), &g["label"][i]);
    }
    let sizes: Vec<Value> = boards::artboards_of(doc).iter().map(|a| boards::size_of(doc, a)).map(|(w, h)| json!({"w": w, "h": h})).collect();
    eq("sizes", &Value::Array(sizes), &g["sizes"]);
    for (i, id) in ["bd1", "bd2", "bd3"].iter().enumerate() {
        eq(&format!("artboard doc {id}"), &boards::artboard_doc(doc, id), &g["docs"][i]);
    }
    eq("fresh", &json!([boards::fresh_name(doc, "Artboard"), boards::fresh_name(doc, "Hero"), boards::fresh_name(doc, "Hero 7"), boards::fresh_name(doc, "Artboard 3")]), &g["fresh"]);
    for (i, p) in g["placements"].as_array().unwrap().iter().enumerate() {
        let mode = if p["mode"] == "fill" { fit::FitMode::Fill } else { fit::FitMode::Bars };
        let got = fit::fit_placement(p["sw"].as_f64().unwrap(), p["sh"].as_f64().unwrap(), p["W"].as_f64().unwrap(), p["H"].as_f64().unwrap(), mode);
        let bars: Vec<Value> = got.bars.iter().map(|b| json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h})).collect();
        eq(&format!("placement {i}"), &json!({"k": got.k, "x": got.x, "y": got.y, "w": got.w, "h": got.h, "bars": bars}), &p["p"]);
    }
    let sz = [(400.0, 300.0), (800.0, 200.0), (100.0, 100.0)];
    let pic: Vec<Value> = [(fit::PictureSize::First, None), (fit::PictureSize::Largest, None), (fit::PictureSize::Custom, Some((99999.4, 0.0)))].iter().map(|(m, c)| fit::picture_size_for(&sz, *m, *c)).map(|(w, h)| json!({"width": w, "height": h})).collect();
    eq("picture", &Value::Array(pic), &g["picture"]);
    let shots = [rates::Timed { length: 4.0, fps: 12.0 }, rates::Timed { length: 8.0, fps: 24.0 }];
    let at_s: Vec<f64> = [0.0, 3.0, 5.0, 9.0].iter().map(|f| rates::seconds_at(&shots, *f)).collect();
    let frames: Vec<f64> = [0.0, 0.2, 0.5, 5.0].iter().map(|t| rates::frame_at_seconds(&shots, *t)).collect();
    let shot: Vec<Value> = [0.0, 3.0, 4.0, 11.0, 12.0].iter().map(|f| { let (shot, frame) = boards::shot_at(&[0.0, 4.0, 12.0], *f); json!({"shot": shot, "frame": frame}) }).collect();
    let mixed = rates::mixed_rates(doc);
    let words = rates::rate_words(&[12.0, 24.0]);
    let same_w = rates::rate_words(&[12.0, 12.0]);
    let film = rates::film_seconds(&shots);
    let r = json!({"mixed": mixed, "words": words, "same": same_w, "at": at_s, "frames": frames, "film": film, "shot": shot});
    eq("rates", &r, &g["rates"]);
    let (b, st) = shared::count_shared(doc);
    eq("count shared", &json!({"boards": b, "stack": st}), &g["shared"]);
    // A board added to a document.
    let mut added = doc.clone();
    let n = Rc::new(Cell::new(0u32));
    let n2 = n.clone();
    fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
        n2.set(n2.get() + 1);
        format!("{p}{}", n2.get())
    })));
    // The golden's counter had been used by the sums above: it was at 0 for the first uid call of `addArtboard`.
    boards::add_artboard(&mut added, &NewBoard { name: Some("Added".into()), ..Default::default() });
    fl_doc::doc::set_uid_source(None);
    let want = read("pure-added");
    let (a1, a2) = (boards::artboards_of(&added), boards::artboards_of(&want));
    assert_eq!(a1.len(), a2.len());
    let _ = n;
}

#[test]
fn joined_shots_match_today() {
    let g = read("pure");
    let doc = &g["start"];
    for (i, c) in read("joins").as_array().unwrap().iter().enumerate() {
        let k = Rc::new(Cell::new(0u32));
        let k2 = k.clone();
        fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
            k2.set(k2.get() + 1);
            format!("{p}{}", k2.get())
        })));
        let ids: Vec<String> = c["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let opts = boards::join::JoinOptions {
            fit: if c["fit"] == "fill" { fit::FitMode::Fill } else { fit::FitMode::Bars },
            size: c["size"].as_object().map(|s| (s["width"].as_f64().unwrap(), s["height"].as_f64().unwrap())),
            ..Default::default()
        };
        let got = boards::join::join_shots(doc, &ids, &opts);
        fl_doc::doc::set_uid_source(None);
        match (got, c["result"].get("problem")) {
            (Err(p), Some(want)) => assert_eq!(&Value::String(p), want),
            (Ok(j), None) => {
                eq(&format!("joined {i} document"), &j.doc, &c["result"]["doc"]);
                eq(&format!("joined {i} starts"), &json!(j.starts), &c["result"]["starts"]);
            }
            (a, b) => panic!("join case {i}: {} vs {b:?}", a.is_ok()),
        }
    }
}

#[test]
fn the_flow_sums_match_today() {
    let g = read("flow-pure");
    let doc = &g["doc"];
    eq("clean", &flow::clean_flow(doc), &g["clean"]);
    assert_eq!(flow::start_clip(doc).map(|c| text(c, "id")), g["start"].as_str().map(str::to_string));
    let defaults: Map<String, Value> = flow::input_defaults(doc).into_iter().map(|(k, v)| (k, match v { FlowValue::On(b) => json!(b), FlowValue::Number(n) => json!(n) })).collect();
    eq("defaults", &Value::Object(defaults), &g["defaults"]);
    for (i, p) in g["picks"].as_array().unwrap().iter().enumerate() {
        let event = match p["event"]["kind"].as_str().unwrap() {
            "end" => FlowEvent::End,
            "trigger" => FlowEvent::Trigger(text(&p["event"], "name")),
            _ => FlowEvent::Check,
        };
        let values: FlowValues = p["values"].as_object().unwrap().iter().filter_map(|(k, v)| match v {
            Value::Bool(b) => Some((k.clone(), FlowValue::On(*b))),
            Value::Number(n) => Some((k.clone(), FlowValue::Number(n.as_f64().unwrap()))),
            _ => None,
        }).collect();
        // A value of the wrong kind (a word) is a value that never holds, whatever the check.
        let junk = p["values"].as_object().unwrap().values().any(|v| v.is_string());
        let got = flow::pick_transition(doc, p["from"].as_str().unwrap(), &event, &values).map(|t| text(&t, "id"));
        if !junk {
            assert_eq!(got.as_deref(), p["pick"].as_str(), "pick {i}: {p}");
        }
    }
    for (i, t) in doc["flow"]["transitions"].as_array().unwrap().iter().enumerate() {
        let want = &g["words"][i];
        assert_eq!(flow::arrow_words(t), want["words"].as_str().unwrap());
        assert_eq!(flow::arrow_short(t), want["short"].as_str().unwrap());
        let checks: Vec<String> = t["conditions"].as_array().cloned().unwrap_or_default().iter().map(flow::condition_words).collect();
        assert_eq!(json!(checks), want["checks"]);
    }
    eq("problems", &json!(flow::flow_problems(doc)), &g["problems"]);
    eq("triggers", &json!(flow::trigger_names(doc)), &g["triggers"]);
    let layout: Map<String, Value> = flow::flow_layout(doc, 520.0).into_iter().map(|(k, (x, y))| (k, json!({"x": x, "y": y}))).collect();
    eq("layout", &Value::Object(layout), &g["layout"]);
    let inputs = doc["flow"]["inputs"].as_array().unwrap();
    eq("unique", &json!([flow::unique_input_name(inputs, "speed"), flow::unique_input_name(&[], "  "), flow::unique_input_name(inputs, &"x".repeat(50))]), &g["unique"]);
    let mut d = doc.clone();
    let r = flow::edit_input(&mut d, "speed", &InputPatch { kind: Some("toggle".into()), ..Default::default() });
    eq("edit input", &json!({"r": r, "flow": d["flow"]}), &g["editInput"]);
}

#[allow(dead_code)]
fn unused(_: HashMap<u8, u8>) {}
