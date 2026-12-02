//! The rig's tools and edits held to today's: `native/goldens/rig-ops` is written by `test/native/rig-ops.gen.test.ts` (pointer events of
//! the real bone, pose and weights tools and calls of `src/rig/ops.ts`, run through today's store). The document, Undo and Redo, the
//! picked bone and the words the tools say must match after every step. Numbers that went through trigonometry are held to 1e-9.

use std::cell::Cell;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::choices::{ChoiceDef, ChoiceOption, Choices};
use fl_doc::doc::set_uid_source;
use fl_doc::jv::{list, s};
use fl_doc::owners::Owners;
use fl_doc::rig_ops::*;
use fl_doc::rig_tool::*;
use fl_doc::rig_weights::BrushMode;
use fl_doc::settle::add_app_settlers;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UiPatch};
use fl_format::load::{fnv1a, Blobs};
use serde_json::{json, Value};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/rig-ops")
}

fn read(path: &PathBuf) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn counting_ids() {
    let n = Rc::new(Cell::new(0u64));
    set_uid_source(Some(Box::new(move |prefix| {
        n.set(n.get() + 1);
        format!("{prefix}#{}", n.get())
    })));
}

fn fill_bytes(v: &Value) -> Option<Vec<u8>> {
    let a = v.as_object().filter(|o| o.len() == 1)?.get("$fill")?.as_array()?;
    let (len, seed) = (a[0].as_u64()? as usize, a[1].as_u64()?);
    Some((0..len as u64).map(|i| ((i * 31 + seed) & 255) as u8).collect())
}

fn materialise(v: &mut Value, blobs: &mut Blobs) {
    if let Some(bytes) = fill_bytes(v) {
        let key = format!("fill:{}", blobs.len());
        blobs.insert(key.clone(), bytes);
        *v = json!({"$blob": key});
        return;
    }
    match v {
        Value::Object(o) => {
            if o.get("kind").and_then(Value::as_str) == Some("pixel") {
                if let Some(bytes) = o.get("pixels").and_then(fill_bytes) {
                    let key = format!("drawing:{}", o["id"].as_str().unwrap());
                    blobs.insert(key.clone(), bytes);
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
            json!({"bytes": bytes.len(), "fnv": fnv1a(bytes)})
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), plain(x, blobs))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|x| plain(x, blobs)).collect()),
        _ => v.clone(),
    }
}

const TOLERANCE: f64 = 1e-9;

fn same_num(x: f64, y: f64) -> bool {
    x == y || (x - y).abs() / 1f64.max(x.abs()).max(y.abs()) <= TOLERANCE
}

fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (!same_num(x.as_f64().unwrap(), y.as_f64().unwrap())).then(|| format!("{path}: rust {a} today's {b}")),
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
        _ => (a != b).then(|| format!("{path}: rust {a} today's {b}")),
    }
}

fn choices_with(answers: &Value) -> Choices {
    let c = Choices::new(Owners::new(), None);
    c.register_choice(ChoiceDef::new("rig.newPose", "t", "q", vec![ChoiceOption::new("glide", "Glide"), ChoiceOption::new("hold", "Hold")], "glide", "Animating"));
    c.register_choice(ChoiceDef::new("rig.removeBone", "t", "q", vec![ChoiceOption::new("keep", "Keep"), ChoiceOption::new("branch", "Branch")], "keep", "Animating"));
    for (k, v) in answers.as_object().into_iter().flatten() {
        c.set_choice(k, v.as_str());
    }
    c
}

const UNDEF: &str = "$undef";

/// `$rig`, `$layer:N`, `$pose:N` and `$bone:N`: the ids the run made.
fn resolve(store: &Store, a: &Value) -> Value {
    let Some(text) = a.as_str().filter(|t| t.starts_with('$') && *t != UNDEF) else { return a.clone() };
    let doc = store.doc();
    let rig = current_rig(doc, store.ui().active_layer_id.as_deref());
    let nope = || json!("nope");
    if text == "$rig" {
        return rig.and_then(|r| s(r, "id")).map_or(nope(), |x| json!(x));
    }
    let Some((kind, n)) = text[1..].split_once(':').and_then(|(k, n)| n.parse::<usize>().ok().map(|n| (k, n))) else { return a.clone() };
    let found = match kind {
        "layer" => list(doc, "layers").get(n).and_then(|l| s(l, "id")),
        "pose" => rig.and_then(|r| list(&r["rig"], "poses").get(n)).and_then(|p| s(p, "id")),
        "bone" => rig.and_then(|r| list(&r["rig"], "bones").get(n)).and_then(|b| s(b, "id")),
        _ => None,
    };
    found.map_or(nope(), |x| json!(x))
}

fn txt(v: Option<String>) -> Value {
    v.map_or(Value::Null, Value::from)
}

fn pt(v: &Value) -> (f64, f64) {
    (v["x"].as_f64().unwrap_or(f64::NAN), v["y"].as_f64().unwrap_or(f64::NAN))
}

fn glide(c: &Choices) -> bool {
    c.current_choice("rig.newPose").as_deref() != Some("hold")
}

/// One call of an op, by its name in today's code. What it returns, as today's would be written.
fn run_op(store: &mut Store, choices: &Choices, tools: &mut RigTools, kinds: &ShapeKinds, name: &str, args: &[Value]) -> Value {
    let get = |i: usize| args.get(i).filter(|v| v.as_str() != Some(UNDEF));
    let st = |i: usize| get(i).and_then(Value::as_str).unwrap_or_else(|| panic!("argument {i} of {name} should be text: {args:?}"));
    let opt = |i: usize| get(i).and_then(Value::as_str);
    match name {
        "ensureRig" => json!(ensure_rig(store)),
        "addBone" => txt(add_bone(store, st(0), pt(&args[1]), pt(&args[2]), opt(3), opt(4)).map(String::from)),
        "moveJoint" => {
            move_joint(store, st(0), st(1), st(2) == "tip", pt(&args[3]));
            Value::Null
        }
        "deleteBone" => {
            delete_bone(store, st(0), st(1), get(2).and_then(Value::as_bool).unwrap_or(false));
            Value::Null
        }
        "renameBone" => {
            rename_bone(store, st(0), st(1), st(2));
            Value::Null
        }
        "setPin" => {
            set_pin(store, st(0), st(1), get(2).and_then(Value::as_bool).unwrap_or(false));
            Value::Null
        }
        "resetPose" => txt(reset_pose(store, opt(0), glide(choices))),
        "mirrorCurrentPose" => txt(mirror_current_pose(store, glide(choices))),
        "swapCurrentSides" => txt(swap_current_sides(store, glide(choices))),
        "savePose" => txt(save_pose(store, opt(0))),
        "applySavedPose" => txt(apply_saved_pose(store, st(0), get(1).and_then(Value::as_bool).unwrap_or(false), glide(choices))),
        "renameSavedPose" => {
            rename_saved_pose(store, st(0), st(1));
            Value::Null
        }
        "deleteSavedPose" => {
            delete_saved_pose(store, st(0));
            Value::Null
        }
        "attachLayer" => {
            attach_layer(store, st(0), st(1), opt(2));
            Value::Null
        }
        "bendLayer" => txt(bend_layer(store, kinds, st(0), st(1), None)),
        "autoAttach" => json!(auto_attach(store, kinds, opt(0))),
        "normaliseActive" => txt(normalise_active(store)),
        "smoothActive" => txt(smooth_active(store)),
        "removeBone" => {
            let mut cx = RigCx { store, kinds, choices, zoom: 1.0, hints: Vec::new() };
            tools.remove_bone(&mut cx, st(0), st(1));
            Value::Null
        }
        other => panic!("an op for {other}"),
    }
}

fn run_script(name: &str, file: &Value) {
    counting_ids();
    let now = Rc::new(Cell::new(1_000_000.0));
    let mut blobs = Blobs::new();
    let mut start = file["start"].clone();
    materialise(&mut start, &mut blobs);
    let mut store = Store::new(start);
    store.blobs = blobs;
    add_app_settlers(&mut store);
    let clock = now.clone();
    store.clock = Box::new(move || clock.get());
    store.set_ui(UiPatch { frame: file["ui"]["frame"].as_f64(), active_layer_id: Some(file["ui"]["activeLayerId"].as_str().map(str::to_string)), ..Default::default() });
    store.set_ui(UiPatch { dirty: Some(false), ..Default::default() });
    let choices = choices_with(&file["choices"]);
    let kinds = ShapeKinds::new();
    let mut tools = RigTools::new();
    for (i, step) in file["steps"].as_array().unwrap().iter().enumerate() {
        let at = format!("{name}, step {i} ({})", {
            let mut t = step.clone();
            t.as_object_mut().unwrap().remove("after");
            t
        });
        let want = &step["after"];
        let mut hints: Vec<String> = Vec::new();
        let mut ret = Value::Null;
        let mut has_ret = false;
        match step["do"].as_str().unwrap() {
            "op" => {
                let args: Vec<Value> = step["args"].as_array().cloned().unwrap_or_default().iter().map(|a| resolve(&store, a)).collect();
                ret = run_op(&mut store, &choices, &mut tools, &kinds, step["op"].as_str().unwrap(), &args);
                has_ret = true;
            }
            "tool" => {
                let p = Ptr { x: step["x"].as_f64().unwrap(), y: step["y"].as_f64().unwrap(), shift: step["shift"].as_bool().unwrap_or(false), alt: step["alt"].as_bool().unwrap_or(false), modifier: step["mod"].as_bool().unwrap_or(false) };
                let tool = step["tool"].as_str().unwrap();
                let mut cx = RigCx { store: &mut store, kinds: &kinds, choices: &choices, zoom: step["zoom"].as_f64().unwrap_or(1.0), hints: Vec::new() };
                match step["ev"].as_str().unwrap() {
                    "down" => tools.down(tool, &p, &mut cx),
                    "move" => tools.moved(tool, &p, &mut cx),
                    "up" => tools.up(tool, &p, &mut cx),
                    "hover" => tools.hover_to(tool, &p, &mut cx),
                    "cancel" => tools.cancel(),
                    e => panic!("{at}: event {e}"),
                }
                hints = cx.hints;
            }
            "cmd" => {
                let mut cx = RigCx { store: &mut store, kinds: &kinds, choices: &choices, zoom: 1.0, hints: Vec::new() };
                match step["cmd"].as_str().unwrap() {
                    "addNextBone" => {
                        ret = json!(tools.add_next_bone(&mut cx));
                        has_ret = true;
                    }
                    "deleteSelected" => {
                        ret = json!(tools.delete_selected_bone(&mut cx));
                        has_ret = true;
                    }
                    "pickParent" => tools.pick_step(&cx, true),
                    "pickChild" => tools.pick_step(&cx, false),
                    c => panic!("{at}: command {c}"),
                }
                hints = cx.hints;
            }
            "rigUi" => {
                if let Some(sel) = step.get("selected") {
                    tools.ui.selected = sel.as_str().map(str::to_string);
                }
                if let Some(g) = step["grab"].as_str() {
                    tools.ui.grab = match g {
                        "stretch" => PoseGrab::Stretch,
                        "pin" => PoseGrab::Pin,
                        _ => PoseGrab::Turn,
                    };
                }
            }
            "brush" => tools.set_brush(step["mode"].as_str().and_then(BrushMode::of), step["size"].as_f64(), step["strength"].as_f64()),
            "choice" => choices.set_choice(step["id"].as_str().unwrap(), step["value"].as_str().filter(|v| *v != UNDEF)),
            "undo" => store.undo(),
            "redo" => store.redo(),
            "wait" => now.set(now.get() + step["ms"].as_f64().unwrap()),
            "setUi" => {
                let mut p = UiPatch { frame: step["frame"].as_f64(), ..Default::default() };
                if let Some(a) = step.get("activeLayerId") {
                    p.active_layer_id = Some(a.as_str().map(str::to_string));
                }
                store.set_ui(p);
            }
            other => panic!("{at}: unknown step {other}"),
        }
        now.set(now.get() + 10.0);
        let got_doc = plain(&fl_format::packed::expanded_owned(store.doc()), &store.blobs);
        if let Some(d) = first_diff(&got_doc, &want["doc"], "") {
            panic!("{at}: the document differs: {d}");
        }
        let (done, undone) = store.history_list();
        let labels = |v: Vec<fl_doc::store::HistoryStep>| Value::Array(v.into_iter().map(|e| json!(e.label)).collect());
        assert_eq!(labels(done), want["done"], "{at}: done labels");
        assert_eq!(labels(undone), want["undone"], "{at}: undone labels");
        assert_eq!(store.ui().dirty, want["dirty"].as_bool().unwrap(), "{at}: dirty");
        assert!(same_num(store.ui().frame, want["ui"]["frame"].as_f64().unwrap()), "{at}: frame");
        assert_eq!(store.ui().active_layer_id.clone().map_or(Value::Null, Value::from), want["ui"]["activeLayerId"], "{at}: active layer");
        assert_eq!(tools.ui.selected.clone().map_or(Value::Null, Value::from), want["rig"]["selected"], "{at}: the picked bone");
        let grab = match tools.ui.grab {
            PoseGrab::Turn => "turn",
            PoseGrab::Stretch => "stretch",
            PoseGrab::Pin => "pin",
        };
        assert_eq!(grab, want["rig"]["grab"].as_str().unwrap(), "{at}: what dragging does");
        assert_eq!(json!(hints), want["hints"], "{at}: the words");
        if has_ret || want.get("ret").is_some() {
            let wr = want.get("ret").cloned().unwrap_or(Value::Null);
            assert!(first_diff(&ret, &wr, "").is_none(), "{at}: it returned {ret} but today's returned {wr}");
        }
    }
    set_uid_source(None);
}

#[test]
fn every_script_matches_today() {
    let mut list: Vec<PathBuf> = std::fs::read_dir(dir()).expect("goldens/rig-ops exists (see the generator)").map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_str().unwrap().starts_with("script-")).collect();
    list.sort();
    assert!(list.len() >= 25, "expected the scripts, found {}", list.len());
    let only = std::env::var("ONLY").ok();
    let mut failures = Vec::new();
    let mut steps = 0;
    for p in &list {
        let name = p.file_name().unwrap().to_str().unwrap().trim_start_matches("script-").trim_end_matches(".json.gz").to_string();
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        let file = read(p);
        steps += file["steps"].as_array().unwrap().len();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_script(&name, &file)));
        if let Err(e) = r {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            failures.push(format!("{name}: {}", msg.chars().take(500).collect::<String>()));
            set_uid_source(None);
        }
    }
    println!("rig ops: {} scripts, {steps} steps", list.len());
    assert!(failures.is_empty(), "{} of {} scripts differ:\n{}", failures.len(), list.len(), failures.join("\n"));
}
