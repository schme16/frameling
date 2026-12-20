//! The timeline's editing held to today's: `native/goldens/timeline-edit` is written by `test/native/timeline-edit.gen.test.ts`
//! (scripts of edits run through today's store, and the pure functions called one by one). Documents, undo steps, labels, ids and
//! what each edit says it did must match exactly.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::record_motion::{Keep as RecKeep, Sample};
use fl_doc::tl::record_ops::{RecordRoom, RecordSet, SavedUi, Take};
use fl_doc::doc::set_uid_source;
use fl_doc::settle::add_app_settlers;
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::anywhere::{self, Pressed, Side};
use fl_doc::tl::convert::{KeyConverter, Raster};
use fl_doc::tl::edit::{Clash, Repeat};
use fl_doc::tl::effects_edit::{Drop, Node};
use fl_doc::tl::frame_clip::{ClipLayer, FrameClip};
use fl_doc::tl::pixels::Block;
use fl_doc::tl::symbols_make::TweenKind;
use fl_doc::tl::ops::{Behave, KeysOutcome, Ops, Outcome, SoloMemory};
use fl_doc::tl::Cx;
use fl_format::load::{fnv1a, Blobs};
use serde_json::{json, Value};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/timeline-edit")
}

fn read(path: &PathBuf) -> Value {
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn scripts() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir()).expect("goldens/timeline-edit exists (see the generator)").map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_str().unwrap().starts_with("script-")).collect();
    out.sort();
    out
}

fn counting_ids() {
    let n = Rc::new(Cell::new(0u64));
    set_uid_source(Some(Box::new(move |prefix| {
        n.set(n.get() + 1);
        format!("{prefix}#{}", n.get())
    })));
}

fn materialise(v: &mut Value, blobs: &mut Blobs) {
    match v {
        Value::Object(o) if o.len() == 1 && o.contains_key("$fill") => {
            let a = o["$fill"].as_array().unwrap();
            let (len, seed) = (a[0].as_u64().unwrap() as usize, a[1].as_u64().unwrap());
            let bytes: Vec<u8> = (0..len as u64).map(|i| ((i * 31 + seed) & 255) as u8).collect();
            let key = format!("fill:{}", blobs.len());
            blobs.insert(key.clone(), bytes);
            *v = json!({"$blob": key});
        }
        Value::Object(o) => {
            if o.get("kind").and_then(Value::as_str) == Some("pixel") {
                if let Some(Value::Object(fill)) = o.get("pixels") {
                    if let Some(Value::Array(a)) = fill.get("$fillIn") {
                        let n: Vec<usize> = a.iter().map(|v| v.as_u64().unwrap() as usize).collect();
                        let (w, h, seed, x0, y0, x1, y1) = (n[0], n[1], n[2] as u64, n[3], n[4], n[5], n[6]);
                        let mut bytes = vec![0u8; w * h * 4];
                        for y in y0..y1 {
                            for x in x0..x1 {
                                for c in 0..4 {
                                    let i = ((y * w + x) * 4 + c) as u64;
                                    bytes[i as usize] = ((i * 31 + seed) & 255) as u8;
                                }
                            }
                        }
                        let key = format!("drawing:{}", o["id"].as_str().unwrap());
                        blobs.insert(key.clone(), bytes);
                        o.insert("pixels".into(), json!({"$blob": key}));
                    } else if let Some(Value::Array(a)) = fill.get("$fill") {
                        let (len, seed) = (a[0].as_u64().unwrap() as usize, a[1].as_u64().unwrap());
                        let id = o["id"].as_str().unwrap().to_string();
                        let bytes: Vec<u8> = (0..len as u64).map(|i| ((i * 31 + seed) & 255) as u8).collect();
                        let key = format!("drawing:{id}");
                        blobs.insert(key.clone(), bytes);
                        o.insert("pixels".into(), json!({"$blob": key}));
                    }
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

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// The first place two documents differ, as words.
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

// ---------------------------------------------------------------- the arguments of an op

struct Args<'a>(&'a [Value]);

impl<'a> Args<'a> {
    fn get(&self, i: usize) -> Option<&'a Value> {
        self.0.get(i).filter(|v| v.as_str() != Some("$undef"))
    }
    fn s(&self, i: usize) -> Option<&'a str> {
        self.get(i).and_then(Value::as_str)
    }
    fn st(&self, i: usize) -> &'a str {
        self.s(i).unwrap_or_else(|| panic!("argument {i} should be text in {:?} (op {})", self.0, CUR_OP.with(|c| c.borrow().clone())))
    }
    fn n(&self, i: usize) -> Option<f64> {
        self.get(i).and_then(Value::as_f64)
    }
    fn nn(&self, i: usize) -> f64 {
        self.n(i).unwrap_or_else(|| panic!("argument {i} should be a number in {:?}", self.0))
    }
    fn b(&self, i: usize) -> bool {
        self.get(i).and_then(Value::as_bool).unwrap_or(false)
    }
    fn clash(&self, i: usize) -> Clash {
        if self.s(i) == Some("trim") { Clash::Trim } else { Clash::Push }
    }
    fn strings(&self, i: usize) -> Vec<String> {
        self.get(i).and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect()).unwrap_or_default()
    }
}

fn node(v: &Value) -> Node {
    match (v.get("layer").and_then(Value::as_str), v.get("folder").and_then(Value::as_str)) {
        (Some(l), _) => Node::Layer(l.to_string()),
        (_, Some(f)) => Node::Folder(f.to_string()),
        _ => panic!("odd node {v}"),
    }
}

/// A layer or a folder as an effect edit's target: `{ layer }` or `{ folder }`.
fn target(v: &Value) -> fl_doc::tl::blend::Target<'_> {
    match (v.get("layer").and_then(Value::as_str), v.get("folder").and_then(Value::as_str)) {
        (Some(l), _) => fl_doc::tl::blend::Target::Layer(l),
        (_, Some(f)) => fl_doc::tl::blend::Target::Folder(f),
        _ => panic!("odd target {v}"),
    }
}

fn drop_of(w: &str) -> Drop {
    match w {
        "above" => Drop::Above,
        "below" => Drop::Below,
        "into" => Drop::Into,
        _ => Drop::IntoBottom,
    }
}

fn outcome(o: &Outcome) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("ok".into(), Value::Bool(o.ok));
    if let Some(r) = o.reason {
        m.insert("reason".into(), r.name().into());
    }
    if let Some(id) = &o.id {
        m.insert("id".into(), id.clone().into());
    }
    Value::Object(m)
}

fn keys_out(o: &KeysOutcome) -> Value {
    match o {
        Ok(refs) => json!({"ok": true, "refs": refs}),
        Err(why) => json!({"ok": false, "why": why}),
    }
}

fn number_or_null(x: Option<f64>) -> Value {
    x.map_or(Value::Null, fl_doc::jv::num)
}

/// What the app keeps beside the store: the keys picked on the timeline and the keys copied.
struct Keep {
    picked: Vec<String>,
    clip: Option<FrameClip>,
    solo: SoloMemory,
    choices: HashMap<String, String>,
    /// The Marks pen: its colour and thickness carry from one op to the next.
    pen: fl_doc::marks::MarksPen,
    /// Detail, Keep and Face as last set, and the recording just made.
    rec: RecordSet,
    take: Option<Take>,
}

impl Keep {
    fn choice(&self, id: &str, default: &str) -> String {
        self.choices.get(id).cloned().unwrap_or_else(|| default.to_string())
    }
}

fn behave(choices: &HashMap<String, String>) -> Behave {
    let tidy = choices.get("timeline.tidyEnd").map(String::as_str).unwrap_or("tidy");
    Behave {
        hold_until_next: choices.get("timeline.newKeyHold").map(String::as_str) != Some("one-frame"),
        new_layers_merge: choices.get("draw.newLayerMode").map(String::as_str) == Some("merge"),
        fold_tail: tidy == "tidy",
        tidy_known: true,
    }
}

/// `watchMasks` and `askAboutMasks`: with nobody to ask, the answer is the remembered one, or the usual (keep).
fn settle_follow(store: &mut Store, keep: &Keep, ops_follow: fl_doc::tl::ops::Follow) {
    if ops_follow.tidy_offer.is_some() && keep.choice("timeline.tidyEnd", "tidy") == "tidy" {
        let mut ops = Ops::new(store, behave(&keep.choices));
        ops.tidy_end();
        let again = ops.take_follow();
        drop(ops);
        settle_follow(store, keep, again);
    }
    if !ops_follow.masks_left.is_empty() && keep.choice("effects.maskLeavesFolder", "keep") == "plain" {
        let mut ops = Ops::new(store, behave(&keep.choices));
        ops.make_plain(&ops_follow.masks_left);
    }
}

fn set_record(set: &mut RecordSet, v: &Value) {
    if let Some(d) = v.get("detail").and_then(Value::as_f64) {
        set.detail = d;
    }
    if let Some(k) = v.get("keep").and_then(Value::as_str) {
        set.keep = if k == "path" { RecKeep::Path } else { RecKeep::Keys };
    }
    if let Some(f) = v.get("face").and_then(Value::as_bool) {
        set.face = f;
    }
}

fn take_json(t: Option<&Take>) -> Value {
    t.map_or(Value::Null, |t| json!({"start": t.start, "keys": t.keys, "frames": t.frames}))
}

/// `commitTake`: the keys from the readings, asking about room when the move runs over later keys (the answer is the remembered one, or replace).
fn take_now(ops: &mut Ops, keep: &mut Keep, kinds: &fl_doc::shape_kinds::ShapeKinds, samples: &[Sample], w: &fl_doc::tl::motions::Where, saved: &SavedUi) -> Value {
    let plan = ops.take_plan(samples, keep.rec.detail, keep.rec.keep);
    let room = match &plan {
        Some(p) if fl_doc::tl::record_ops::runs_over(ops.store.doc(), w, p) => RecordRoom::from_choice(&keep.choice("record.room", "replace")),
        _ => RecordRoom::Replace,
    };
    match ops.commit_take(kinds, samples, w, saved, &keep.rec, room) {
        Ok(t) => {
            keep.take = Some(t);
        }
        Err(_) => keep.take = None,
    }
    take_json(keep.take.as_ref())
}

fn run_op(store: &mut Store, keep: &mut Keep, op: &str, a: &Args) -> Value {
    CUR_OP.with(|c| *c.borrow_mut() = op.to_string());
    let mut ops = Ops::new(store, behave(&keep.choices));
    let ret = match op {
        "newBlankKey" => outcome(&ops.new_blank_key(a.s(0), a.n(1), a.b(2))),
        "duplicateKey" => outcome(&ops.duplicate_key(a.s(0), a.n(1))),
        "makeOwnDrawing" => outcome(&ops.make_own_drawing(a.s(0), a.n(1))),
        "clearKey" => outcome(&ops.clear_key(a.s(0), a.n(1))),
        "deleteKey" => outcome(&ops.delete_key(a.s(0), a.n(1))),
        "insertFrame" => outcome(&ops.insert_frame(a.s(0), a.n(1))),
        "removeFrame" => outcome(&ops.remove_frame(a.s(0), a.n(1))),
        "insertFrameAll" => outcome(&ops.insert_frame_all(a.n(0))),
        "removeFrameAll" => outcome(&ops.remove_frame_all(a.n(0))),
        "setExposure" => outcome(&ops.set_exposure(a.nn(0), a.s(1), a.n(2), a.clash(3))),
        "moveCel" => outcome(&ops.move_cel(a.st(0), a.st(1), a.nn(2), a.clash(3), a.s(4))),
        "resizeCel" => outcome(&ops.resize_cel(a.st(0), a.st(1), a.nn(2), a.clash(3))),
        "addVectorLayer" => {
            let above = match a.0.first() {
                None => None,
                Some(v) if v.as_str() == Some("$undef") => None,
                Some(Value::Null) => Some(None),
                Some(v) => Some(v.as_str()),
            };
            outcome(&ops.add_vector_layer(above))
        }
        "addPixelLayer" => {
            let above = match a.0.first() {
                None => None,
                Some(v) if v.as_str() == Some("$undef") => None,
                Some(Value::Null) => Some(None),
                Some(v) => Some(v.as_str()),
            };
            outcome(&ops.add_pixel_layer(above, a.n(1)))
        }
        "deleteLayer" => outcome(&ops.delete_layer(a.s(0))),
        "deletePair" => outcome(&ops.delete_pair(a.s(0))),
        "renamePair" => outcome(&ops.rename_pair(a.st(0), a.st(1))),
        "unpairLayers" => outcome(&ops.unpair_layers(a.s(0))),
        "duplicateLayer" => outcome(&ops.duplicate_layer(a.s(0))),
        "renameLayer" => outcome(&ops.rename_layer(a.st(0), a.st(1))),
        "reorderLayer" => outcome(&ops.reorder_layer(a.st(0), a.nn(1))),
        "stepLayer" => outcome(&ops.step_layer(a.st(0) == "up", a.s(1))),
        "setLayerVisible" => outcome(&ops.set_layer_visible(a.st(0), a.b(1))),
        "setLayerLocked" => outcome(&ops.set_layer_locked(a.st(0), a.b(1))),
        "setLayerOnion" => outcome(&ops.set_layer_onion(a.st(0), a.b(1))),
        "setLayerReference" => outcome(&ops.set_layer_reference(a.st(0), a.b(1))),
        "setPairVisible" => outcome(&ops.set_pair_visible(a.st(0), a.b(1))),
        "setPairLocked" => outcome(&ops.set_pair_locked(a.st(0), a.b(1))),
        "swapPairOrder" => outcome(&ops.swap_pair_order(a.st(0))),
        "toggleLayerReference" => outcome(&ops.toggle_layer_reference(a.s(0))),
        "toggleLayerVisible" => outcome(&ops.toggle_layer_visible(a.s(0))),
        "toggleLayerLocked" => outcome(&ops.toggle_layer_locked(a.s(0))),
        "setLayerOpacity" => outcome(&ops.set_layer_opacity(a.st(0), a.nn(1))),
        "setFps" => outcome(&ops.set_fps(a.nn(0))),
        "setDocLength" => outcome(&ops.set_doc_length(a.nn(0))),
        "addClip" => outcome(&ops.add_clip(a.nn(0), a.nn(1), a.s(2))),
        "duplicateClip" => outcome(&ops.duplicate_clip(a.st(0))),
        "renameCel" => outcome(&ops.rename_cel(a.st(0), a.st(1), a.st(2))),
        "renameClip" => outcome(&ops.rename_clip(a.st(0), a.st(1))),
        "setClipRange" => outcome(&ops.set_clip_range(a.st(0), a.nn(1), a.nn(2))),
        "setClipLoop" => outcome(&ops.set_clip_loop(a.st(0), a.b(1))),
        "setClipDirection" => outcome(&ops.set_clip_direction(a.st(0), a.st(1))),
        "setClipRepeat" => {
            let r = if a.s(1) == Some("forever") { Repeat::Forever } else { Repeat::Times(a.nn(1)) };
            outcome(&ops.set_clip_repeat(a.st(0), r))
        }
        "removeClip" => outcome(&ops.remove_clip(a.st(0))),
        "addMarker" => outcome(&ops.add_marker(a.n(0), a.s(1))),
        "renameMarker" => outcome(&ops.rename_marker(a.st(0), a.st(1))),
        "moveMarker" => outcome(&ops.move_marker(a.st(0), a.nn(1))),
        "removeMarker" => outcome(&ops.remove_marker(a.st(0))),
        "nudgeKey" => outcome(&ops.nudge_key(a.nn(0), a.nn(1), a.s(2), a.n(3))),
        "resetKeyOffset" => outcome(&ops.reset_key_offset(a.s(0), a.n(1))),
        "setKeyOffset" => outcome(&ops.set_key_offset(a.nn(0), a.nn(1), a.s(2), a.n(3))),
        "nudgeFolder" => outcome(&ops.nudge_folder(a.nn(0), a.nn(1), a.n(2))),
        "resetFolderOffset" => outcome(&ops.reset_folder_offset(a.n(0))),
        "tidyEnd" => outcome(&ops.tidy_end()),
        "moveKeys" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            keys_out(&ops.move_keys(&r, a.nn(1), a.s(2).map(str::to_string)))
        }
        "scaleKeys" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            keys_out(&ops.scale_keys(&r, a.nn(1), a.n(2)))
        }
        "deleteKeys" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            keys_out(&ops.delete_keys(&r))
        }
        "addEffect" => opt_id(ops.add_effect(target(a.get(0).unwrap()), a.st(1))),
        "removeEffect" => Value::Bool(ops.remove_effect(target(a.get(0).unwrap()), a.st(1))),
        "moveEffect" => Value::Bool(ops.move_effect(target(a.get(0).unwrap()), a.st(1), a.nn(2) as i32)),
        "setEffectOn" => Value::Bool(ops.set_effect_on(target(a.get(0).unwrap()), a.st(1), a.b(2))),
        "setEffectValue" => Value::Bool(ops.set_effect_value(target(a.get(0).unwrap()), a.st(1), a.st(2), a.get(3).unwrap())),
        "setEffectAnimated" => Value::Bool(ops.set_effect_animated(target(a.get(0).unwrap()), a.st(1), a.b(2))),
        "removeEffectKey" => Value::Bool(ops.remove_effect_key(target(a.get(0).unwrap()), a.st(1))),
        "resetEffect" => Value::Bool(ops.reset_effect(target(a.get(0).unwrap()), a.st(1))),
        "resetLook" => Value::Bool(ops.reset_look(target(a.get(0).unwrap()))),
        "setBlend" => Value::Bool(ops.set_blend(target(a.get(0).unwrap()), a.st(1))),
        "setClip" => Value::Bool(ops.set_clip(a.st(0), a.b(1))),
        "setMask" => Value::Bool(ops.set_mask(a.st(0), a.s(1))),
        "useAsMask" => Value::Bool(ops.use_as_mask(a.st(0), a.s(1) == Some("all"), a.s(2).unwrap_or("show"))),
        "setMaskOn" => Value::Bool(ops.set_mask_on(a.st(0), a.b(1))),
        "flipMask" => Value::Bool(ops.flip_mask(a.st(0))),
        "ungroupFolder" => Value::Bool(ops.ungroup_folder(a.st(0))),
        "renameFolder" => Value::Bool(ops.rename_folder(a.st(0), a.st(1))),
        "setFolderVisible" => Value::Bool(ops.set_folder_visible(a.st(0), a.b(1))),
        "setFolderOpacity" => Value::Bool(ops.set_folder_opacity(a.st(0), a.nn(1))),
        "moveLayerInto" => Value::Bool(ops.move_layer_into(a.st(0), a.nn(1), a.s(2))),
        "moveNode" => Value::Bool(ops.move_node(&node(a.get(0).unwrap()), &node(a.get(1).unwrap()), drop_of(a.st(2)))),
        "stepNode" => Value::Bool(ops.step_node(&node(a.get(0).unwrap()), a.st(1) == "up")),
        "nestNode" => Value::Bool(ops.nest_node(&node(a.get(0).unwrap()))),
        "outdentNode" => Value::Bool(ops.outdent_node(&node(a.get(0).unwrap()))),
        "addMask" => ops.add_mask(a.st(0), a.st(1)).map_or(Value::Null, Value::from),
        "makeFolder" => ops.make_folder(&a.strings(0)).map_or(Value::Null, Value::from),
        "setIn" => {
            ops.set_in(a.n(0));
            Value::Null
        }
        "setOut" => {
            ops.set_out(a.n(0));
            Value::Null
        }
        "setInOut" => {
            ops.set_in_out(a.nn(0), a.nn(1));
            Value::Null
        }
        "clearInOut" => {
            ops.clear_in_out();
            Value::Null
        }
        "toggleSolo" => {
            if let Some(id) = a.s(0) {
                ops.toggle_solo(id, &mut keep.solo);
            }
            Value::Null
        }
        "addHalfNow" => {
            anywhere::add_half_now(&mut ops);
            Value::Null
        }
        "beginStroke" => {
            let make = keep.choice("toggle.makeLayer", "make");
            match anywhere::begin_stroke(&mut ops, a.st(0), &a.strings(1), &make) {
                anywhere::Began::Refused(why) => json!({ "refused": why }),
                _ => json!({}),
            }
        }
        "goToSide" => {
            let side = if a.st(0) == "pixel" { Side::Pixel } else { Side::Vector };
            let p = anywhere::go_to_side(&mut ops, side);
            // No layer of that kind: asked whether to make one, and the answer is the remembered one, or the usual (make).
            if let Pressed::AskToMake(side) = p {
                if keep.choice("toggle.makeLayer", "make") == "make" {
                    anywhere::make_layer_for(&mut ops, side);
                }
            }
            Value::Null
        }
        "makeMotion" => {
            let Some(id) = a.s(0).and_then(fl_doc::tl::motions::MotionId::from_id) else { return Value::Null };
            let room = if keep.choice("motion.room", "squeeze") == "push" { fl_doc::tl::motions::Room::Push } else { fl_doc::tl::motions::Room::Squeeze };
            // Today's says why in a toast and gives nothing back.
            let _ = ops.make_motion(&fl_doc::shape_kinds::ShapeKinds::new(), id, a.s(1), a.n(2), room);
            Value::Null
        }
        "addAnimation" => {
            let _ = ops.add_animation();
            Value::Null
        }
        "hideAnimation" => {
            let _ = ops.hide_animation();
            Value::Null
        }
        "fitPicture" => {
            ops.fit_picture(a.st(0), a.s(1) == Some("fill"));
            Value::Null
        }
        "resetPicture" => {
            ops.reset_picture(a.st(0));
            Value::Null
        }
        "showPictureFrom" => {
            let entry = a.get(2).cloned().unwrap_or(Value::Null);
            let is_new = !fl_doc::jv::list(ops.store.doc(), "pictures").iter().any(|p| p.get("id") == entry.get("id"));
            ops.show_picture_from(a.st(0), a.nn(1), entry, is_new);
            Value::Null
        }
        "removePictureFrom" => Value::Bool(ops.remove_picture_from(a.st(0), a.nn(1))),
        "toggleReference" => {
            ops.toggle_reference_pictures();
            Value::Null
        }
        "recordMove" => {
            let samples: Vec<Sample> = a.get(0).and_then(Value::as_array).unwrap().iter().map(|v| Sample { t: v["t"].as_f64().unwrap(), x: v["x"].as_f64().unwrap(), y: v["y"].as_f64().unwrap() }).collect();
            if let Some(set) = a.get(1) {
                set_record(&mut keep.rec, set);
            }
            keep.take = None;
            let kinds = fl_doc::shape_kinds::ShapeKinds::new();
            let Some(w) = fl_doc::tl::motions::where_of(ops.store, None, None) else { return Value::from("Add a layer first, then draw something to move.") };
            let saved = SavedUi { frame: ops.store.ui().frame, active_layer_id: ops.store.ui().active_layer_id.clone(), selection: ops.store.ui().selection.clone() };
            let mark = ops.store.history_ids().0;
            let live = match ops.begin_live(&kinds, &w) {
                Ok(l) => l,
                Err(why) => return Value::from(why),
            };
            let fps = fl_doc::jv::f(ops.store.doc(), "fps");
            ops.store.set_ui(UiPatch { active_layer_id: Some(Some(live.layer_id.clone())), selection: Some(live.targets.clone()), playing: Some(false), ..Default::default() });
            for s in &samples {
                let frame = live.start + (s.t.min(30.0) * fps).floor();
                ops.store.set_ui(UiPatch { frame: Some(frame), selection: Some(live.targets.clone()), ..Default::default() });
                ops.move_live(&live, s.x - samples[0].x, s.y - samples[0].y, frame);
            }
            ops.back_to(mark);
            ops.store.set_ui(UiPatch { frame: Some(saved.frame), active_layer_id: Some(saved.active_layer_id.clone()), selection: Some(saved.selection.clone()), playing: Some(false), ..Default::default() });
            take_now(&mut ops, keep, &kinds, &samples, &w, &saved)
        }
        "retuneRecord" => {
            set_record(&mut keep.rec, a.get(0).unwrap());
            let kinds = fl_doc::shape_kinds::ShapeKinds::new();
            if let Some(t) = keep.take.clone().filter(|t| ops.take_is_latest(t)) {
                ops.store.undo();
                keep.take = None;
                return take_now(&mut ops, keep, &kinds, &t.samples, &t.where_, &t.ui);
            }
            take_json(keep.take.as_ref())
        }
        "recordAgain" => {
            ops.record_again(keep.take.as_ref());
            keep.take = None;
            Value::Null
        }
        "markStroke" => {
            let pts: Vec<f64> = a.get(1).and_then(Value::as_array).unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let zoom = a.nn(2);
            let at = fl_doc::marks::Place::now(ops.store);
            keep.pen.begin_stroke(&fl_doc::doc::uid("m"), a.st(0), pts[0], pts[1], &at);
            let mut i = 2;
            while i + 1 < pts.len() {
                keep.pen.move_stroke(pts[i], pts[i + 1], a.b(3), zoom);
                i += 2;
            }
            if let Some(m) = keep.pen.finish_stroke(zoom) {
                ops.keep_mark(&m, &keep.choice("marks.pin", "frame"));
            }
            Value::from(keep.pen.pending.len())
        }
        "markWords" => {
            let at = fl_doc::marks::Place::now(ops.store);
            keep.pen.begin_text(&fl_doc::doc::uid("m"), a.nn(0), a.nn(1), &at);
            keep.pen.type_text(a.st(2));
            if let Some(m) = keep.pen.finish_text() {
                ops.keep_mark(&m, &keep.choice("marks.pin", "frame"));
            }
            Value::Null
        }
        "markPen" => {
            if let Some(c) = a.get(0).and_then(|p| p.get("color")).and_then(Value::as_str) {
                keep.pen.color = c.to_string();
            }
            if let Some(w) = a.get(0).and_then(|p| p.get("w")).and_then(Value::as_f64) {
                keep.pen.w = w;
            }
            Value::Null
        }
        "eraseMark" => Value::Bool(ops.erase_at(a.nn(0), a.nn(1), a.nn(2))),
        "eraseMarksAlong" => {
            let pts: Vec<f64> = a.get(0).and_then(Value::as_array).unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let zoom = a.nn(1);
            let mut n = 0;
            let mut i = 0;
            while i + 1 < pts.len() {
                if ops.erase_at(pts[i], pts[i + 1], zoom) {
                    n += 1;
                }
                i += 2;
            }
            Value::from(n)
        }
        "removeMark" => {
            ops.remove_mark(a.st(0));
            Value::Null
        }
        "clearMarks" => Value::from(ops.clear_marks(a.st(0) == "all")),
        "addNote" => {
            ops.add_note(a.get(0).cloned().unwrap_or(Value::Null));
            Value::Null
        }
        "writeNote" => {
            ops.write_note(a.st(0), a.st(1));
            Value::Null
        }
        "moveNote" => {
            ops.move_note(a.st(0), a.nn(1), a.nn(2));
            Value::Null
        }
        "tickNote" => {
            ops.tick_note(a.st(0), a.b(1));
            Value::Null
        }
        "repinNote" => {
            ops.repin_note(a.st(0), a.st(1), a.nn(2), a.s(3));
            Value::Null
        }
        "answerNote" => Value::Bool(ops.answer_note(a.st(0), a.st(1), a.s(2), a.nn(3))),
        "removeNote" => {
            ops.remove_note(a.st(0));
            Value::Null
        }
        "clearDoneNotes" => Value::from(ops.clear_done_notes() as f64),
        "drawLine" => {
            let way = if a.s(0) == Some("off") { fl_doc::tl::trim_ops::DrawWay::Off } else { fl_doc::tl::trim_ops::DrawWay::On };
            ops.draw_line(way, a.st(1), a.nn(2), &a.strings(3), a.nn(4), a.s(5)).map_or_else(Value::String, |_| Value::Null)
        }
        "setTrim" => {
            let p = a.get(3).cloned().unwrap_or(Value::Null);
            let patch = fl_doc::tl::trim_ops::TrimPatch { start: p.get("start").and_then(Value::as_f64), end: p.get("end").and_then(Value::as_f64), offset: p.get("offset").and_then(Value::as_f64), order: p.get("order").and_then(Value::as_str).map(String::from) };
            ops.set_trim(a.st(0), a.nn(1), &a.strings(2), &patch, None).map_or_else(Value::String, |_| Value::Null)
        }
        "showWhole" => {
            ops.show_whole_line(a.st(0), &a.strings(1));
            Value::Null
        }
        "makeTween" => {
            let kind = if a.s(2) == Some("shape") { TweenKind::Shape } else { TweenKind::Classic };
            match ops.make_tween(&fl_doc::shape_kinds::ShapeKinds::new(), a.s(0), a.n(1), kind) {
                Ok(_) => Value::Null,
                Err(why) if why.is_empty() => Value::Null,
                Err(why) => Value::String(why),
            }
        }
        "makeSymbolFromFrames" => {
            let picked: Vec<String> = a.get(1).and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            match ops.make_symbol_from_frames(&fl_doc::shape_kinds::ShapeKinds::new(), a.s(0), &picked, a.s(2)) {
                Ok(_) => Value::Null,
                Err(why) if why.is_empty() => Value::Null,
                Err(why) => Value::String(why),
            }
        }
        "makeSymbolFromPixels" => match ops.make_symbol_from_pixels(a.s(0), a.s(1)) {
            Ok(_) => Value::Null,
            Err(why) if why.is_empty() => Value::Null,
            Err(why) => Value::String(why),
        },
        "editInstance" => match ops.edit_instance(&fl_doc::shape_kinds::ShapeKinds::new(), a.s(0)) {
            Ok(_) => Value::Null,
            Err(why) => Value::String(why),
        },
        "editSymbol" => match ops.edit_symbol(&fl_doc::shape_kinds::ShapeKinds::new(), a.st(0)) {
            Ok(_) => Value::Null,
            Err(why) => Value::String(why),
        },
        "leaveSymbol" => {
            ops.leave_symbol(a.n(0).unwrap_or(1.0));
            Value::Null
        }
        "swapSymbol" => ops.swap_symbol(a.st(0)).map_or_else(Value::String, |_| Value::Null),
        "resetTransform" => ops.reset_transform().map_or_else(Value::String, |_| Value::Null),
        "deleteUnused" => Value::from(ops.delete_unused(a.s(0))),
        "removeTween" => ops.remove_tween(a.s(0), a.n(1)).map_or_else(Value::String, |_| Value::Null),
        "setEase" => {
            let morph = keep.choice("tween.plainDrawing", "symbol") == "morph";
            ops.set_ease(&fl_doc::shape_kinds::ShapeKinds::new(), a.get(0).cloned().unwrap(), morph, None).map_or_else(Value::String, |_| Value::Null)
        }
        "drawMotionPath" | "setMotionPath" => {
            let morph = keep.choice("tween.plainDrawing", "symbol") == "morph";
            let pts: Vec<Value> = a.get(0).and_then(Value::as_array).cloned().unwrap_or_default();
            let pts = if op == "drawMotionPath" { fl_doc::tl::symbol_ops::simplify(&pts, 1.5 / a.n(1).unwrap_or(1.0)) } else { pts };
            ops.set_motion_path(&fl_doc::shape_kinds::ShapeKinds::new(), morph, pts).map_or_else(Value::String, |_| Value::Null)
        }
        "pathFromSelection" | "clearMotionPath" => {
            let morph = keep.choice("tween.plainDrawing", "symbol") == "morph";
            let kinds = fl_doc::shape_kinds::ShapeKinds::new();
            (if op == "pathFromSelection" { ops.path_from_selection(&kinds, morph) } else { ops.clear_motion_path(&kinds, morph) }).map_or_else(Value::String, |_| Value::Null)
        }
        "resetTransform" => ops.reset_transform().map_or_else(Value::String, |_| Value::Null),
        "deleteUnused" => Value::from(ops.delete_unused(a.s(0))),
        "copyKeys" | "cutKeys" | "pasteKeys" => {
            let f = ops.follow.clone();
            drop(ops);
            let r = run_clipboard(store, keep, op, a.get(0));
            settle_follow(store, keep, f);
            return r;
        }
        other => panic!("op {other} is not run by the Rust test yet"),
    };
    let follow = ops.take_follow();
    drop(ops);
    settle_follow(store, keep, follow);
    ret
}

/// The stand-in for the canvas the generator uses (`StubCanvas` there): a made-up picture that is a function of its size alone, laid on the
/// grid the way `shapesToPixels` does it.
struct StubRaster;

impl Raster for StubRaster {
    fn draw(&self, _doc: &Value, _shapes: &[Value], gw: usize, gh: usize, pixel_size: f64) -> Vec<u8> {
        let (bw, bh) = (gw as f64 * pixel_size, gh as f64 * pixel_size);
        let scale = 1.0 / pixel_size;
        let (w, h) = (((bw * scale).ceil() as usize).max(1), ((bh * scale).ceil() as usize).max(1));
        let mut pic = vec![0u8; w * h * 4];
        for i in 0..w * h {
            pic[i * 4] = ((i * 7) & 255) as u8;
            pic[i * 4 + 1] = ((i * 13 + 5) & 255) as u8;
            pic[i * 4 + 2] = ((i * 29 + 9) & 255) as u8;
            pic[i * 4 + 3] = ((i * 53 + 17) & 255) as u8;
        }
        if w == gw && h == gh {
            return pic;
        }
        let mut fixed = vec![0u8; gw * gh * 4];
        for y in 0..gh.min(h) {
            let n = gw.min(w) * 4;
            fixed[y * gw * 4..y * gw * 4 + n].copy_from_slice(&pic[y * w * 4..y * w * 4 + n]);
        }
        fixed
    }
    fn to_palette(&self, _doc: &Value, pixels: Vec<u8>) -> (Vec<u8>, usize) {
        (pixels, 0)
    }
}

/// `copyKeys`, `cutKeys` and `pasteKeys` as the commands do them (`frameClipCommands.ts`), without the saying.
fn run_clipboard(store: &mut Store, keep: &mut Keep, op: &str, opts: Option<&Value>) -> Value {
    let o = opts.cloned().unwrap_or(Value::Null);
    let layer_opt = o.get("layerId").and_then(Value::as_str).map(str::to_string);
    let frame_opt = o.get("frame").and_then(Value::as_f64);
    let current = |store: &mut Store| layer_opt.clone().or_else(|| Ops::new(store, Behave::default()).current_layer_id());
    let copy = |store: &mut Store, keep: &mut Keep| -> Option<FrameClip> {
        let refs: Vec<String> = match o.get("refs").and_then(Value::as_array) {
            Some(a) => a.iter().map(|v| v.as_str().unwrap().to_string()).collect(),
            None => keep.picked.clone(),
        };
        let layer = current(store);
        let mut cx = Cx::default();
        let frame = frame_opt.unwrap_or(store.ui().frame);
        match fl_doc::tl::ops::plan_copy(store.doc(), &refs, layer.as_deref(), frame, &mut cx) {
            Ok((c, _)) => {
                // The copy of a pixel drawing holds its own bytes.
                for b in cx.copies.drain(..) {
                    b.apply(&mut store.blobs);
                }
                keep.clip = Some(c.clone());
                Some(c)
            }
            Err(_) => None,
        }
    };
    match op {
        "copyKeys" => {
            copy(store, keep);
            Value::Null
        }
        "cutKeys" => {
            if let Some(made) = copy(store, keep) {
                let refs = fl_doc::tl::ops::cut_refs(store.doc(), &made);
                let r: Vec<&str> = refs.iter().map(String::as_str).collect();
                if Ops::new(store, behave(&keep.choices)).delete_keys(&r).is_ok() {
                    keep.picked.clear();
                }
            }
            Value::Null
        }
        _ => {
            let Some(c) = keep.clip.clone() else { return Value::Null };
            let in_place = o.get("inPlace").and_then(Value::as_bool).unwrap_or(false);
            let at_end = o.get("atEnd").and_then(Value::as_bool).unwrap_or(false);
            let cur = current(store);
            let frame = frame_opt.unwrap_or(store.ui().frame);
            let Ok((layers, at)) = fl_doc::tl::ops::plan_paste(store.doc(), &c, cur.as_deref(), frame, in_place, at_end) else { return Value::Null };
            let clash = if in_place || at_end {
                Clash::Trim
            } else if keep.choice("timeline.pasteOver", "insert") == "cover" {
                Clash::Trim
            } else {
                Clash::Push
            };
            let before = store.doc().clone();
            let kinds = fl_doc::shape_kinds::ShapeKinds::new();
            let mut conv = KeyConverter::new(&before, &kinds, &StubRaster);
            let mut convert = |clip: &FrameClip, di: usize, from: &ClipLayer, to: &Value, block: &Block| conv.convert(clip, di, from, to, block);
            let r = Ops::new(store, behave(&keep.choices)).paste_keys_carrying(&c, &layers, at, clash, &mut convert);
            let Some(r) = r else { return Value::Null };
            if r.made.is_empty() {
                return Value::Null;
            }
            store.set_ui(UiPatch { frame: Some(at), active_layer_id: Some(layers.first().cloned()), ..Default::default() });
            keep.picked = r.made.iter().map(|(l, c)| fl_doc::tl::refs::cel_ref(l, c)).collect();
            Value::Null
        }
    }
}

fn labels(l: Vec<fl_doc::store::HistoryStep>) -> Value {
    Value::Array(l.into_iter().map(|e| Value::String(e.label)).collect())
}

thread_local! {
    static CUR_OP: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn run_script(name: &str, file: &Value) {
    counting_ids();
    let now = Rc::new(Cell::new(1_000_000.0));
    let mut blobs = Blobs::new();
    let mut start = file["start"].clone();
    materialise(&mut start, &mut blobs);
    let mut s = Store::new(start);
    s.blobs = blobs;
    add_app_settlers(&mut s);
    let clock = now.clone();
    s.clock = Box::new(move || clock.get());
    s.set_ui(UiPatch { frame: file["ui"]["frame"].as_f64(), active_layer_id: Some(file["ui"]["activeLayerId"].as_str().map(str::to_string)), ..Default::default() });
    // Starting the view off is not a change to the file.
    s.set_ui(UiPatch { dirty: Some(false), ..Default::default() });
    let choices: HashMap<String, String> = file["choices"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
    let mut keep = Keep { picked: Vec::new(), clip: None, solo: SoloMemory::default(), choices, pen: Default::default(), rec: RecordSet { detail: 0.5, keep: RecKeep::Keys, face: false }, take: None };
    for (i, step) in file["steps"].as_array().unwrap().iter().enumerate() {
        let at = format!("{name}, step {i} ({})", {
            let mut t = step.clone();
            t.as_object_mut().unwrap().remove("after");
            t
        });
        let want = &step["after"];
        match step["do"].as_str().unwrap() {
            "op" => {
                let args: Vec<Value> = step["args"].as_array().cloned().unwrap_or_default();
                let ret = run_op(&mut s, &mut keep, step["op"].as_str().unwrap(), &Args(&args));
                if !matches!(step["op"].as_str(), Some("copyKeys")) && (want.get("ret").is_some() || !ret.is_null()) {
                    let wr = want.get("ret").cloned().unwrap_or(Value::Null);
                    assert!(same(&ret, &wr), "{at}: it returned {ret} but today's returned {wr}");
                }
            }
            "undo" => s.undo(),
            "redo" => s.redo(),
            "wait" => now.set(now.get() + step["ms"].as_f64().unwrap()),
            "setUi" => {
                let mut p = UiPatch::default();
                p.frame = step["frame"].as_f64();
                if let Some(a) = step.get("activeLayerId") {
                    p.active_layer_id = Some(a.as_str().map(str::to_string));
                }
                if let Some(sel) = step.get("selection").and_then(Value::as_array) {
                    p.selection = Some(sel.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
                }
                s.set_ui(p);
            }
            other => panic!("{at}: unknown step {other}"),
        }
        now.set(now.get() + 10.0);
        let got_doc = plain(&fl_format::packed::expanded_owned(s.doc()), &s.blobs);
        // A pixel layer made beside another is always as fine as the page now, where today's was 8 wide or copied a neighbour.
        let mut want_doc = want["doc"].clone();
        if name.starts_with("pairs-") {
            let there: Vec<&str> = list(&file["start"], "layers").iter().map(|l| s_or_empty(l, "id")).collect();
            for l in want_doc["layers"].as_array_mut().unwrap().iter_mut().filter(|l| !there.contains(&s_or_empty(l, "id")) && l.get("pixelSize").is_some()) {
                l["pixelSize"] = json!(1);
            }
        }
        if let Some(d) = first_diff(&got_doc, &want_doc, "") {
            panic!("{at}: the document differs: {d}");
        }
        let (done, undone) = s.history_list();
        let (got_done, got_undone) = (labels(done), labels(undone));
        let (want_done, want_undone) = (want["done"].clone(), want["undone"].clone());
        assert!(same(&got_done, &want_done), "{at}: done labels differ: rust {got_done} today's {}", want["done"]);
        assert!(same(&got_undone, &want_undone), "{at}: undone labels differ: rust {got_undone} today's {}", want["undone"]);
        assert_eq!(s.ui().dirty, want["dirty"].as_bool().unwrap(), "{at}: dirty");
        assert!(same(&number_or_null(Some(s.ui().frame)), &want["ui"]["frame"]), "{at}: frame is {} but today's is {}", s.ui().frame, want["ui"]["frame"]);
        // Undo goes back to the layer you were on and Redo to the one it brings back, where these answers could stay on one that was gone.
        // The rest of the script goes on from the layer it was recorded on, so every step after is still held to its answer.
        let on = s.ui().active_layer_id.clone();
        if on.clone().map_or(Value::Null, Value::from) != want["ui"]["activeLayerId"] {
            let back = matches!(step["do"].as_str(), Some("undo" | "redo")) && fl_doc::doc::find_layer(s.doc(), on.as_deref()).is_some();
            assert!(back, "{at}: active layer is {on:?} but today's is {}", want["ui"]["activeLayerId"]);
            s.set_ui(UiPatch { active_layer_id: Some(want["ui"]["activeLayerId"].as_str().map(str::to_string)), ..Default::default() });
        }
        assert_eq!(Value::from(s.ui().selection.clone()), want["ui"]["selection"], "{at}: the selection");
        let mut picked = keep.picked.clone();
        picked.sort();
        let mut want_picked: Vec<String> = want["ui"]["picked"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        want_picked.sort();
        assert_eq!(picked, want_picked, "{at}: the picked keys");
    }
    set_uid_source(None);
}

#[test]
fn every_script_matches_today() {
    let list = scripts();
    assert!(list.len() >= 100, "expected the scripts, found {}", list.len());
    let only = std::env::var("ONLY").ok();
    let mut failures = Vec::new();
    for p in &list {
        let name = p.file_name().unwrap().to_str().unwrap().trim_start_matches("script-").trim_end_matches(".json.gz").to_string();
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        let file = read(p);
        // Today's app had a Pixels | Vectors switch on the tool rail. It is gone here: the tools follow the layer (the tests in
        // `fl-app` `draw/tests.rs` and `timeline/edit/anywhere.rs` hold what does its work now).
        if file["steps"].as_array().unwrap().iter().any(|s| s["op"] == "pressSide") {
            continue;
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_script(&name, &file)));
        if let Err(e) = r {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            failures.push(format!("{name}: {}", msg.chars().take(400).collect::<String>()));
            set_uid_source(None);
        }
    }
    assert!(failures.is_empty(), "{} of {} scripts differ:\n{}", failures.len(), list.len(), failures.join("\n"));
}

// ---------------------------------------------------------------- the pure functions, one by one

use fl_doc::doc::find_layer;
use fl_doc::draft::{produce, Draft};
use fl_doc::jv::{list, s_or_empty};
use fl_doc::tl::{self, edit, effects_edit as fx, effects_list as efl, id_of, offset_core, pairs_edit, retime, tidy};

fn ids(v: Vec<String>) -> Value {
    Value::Array(v.into_iter().map(Value::from).collect())
}

fn opt_id(v: Option<String>) -> Value {
    v.map_or(Value::Null, Value::from)
}

fn range_json(r: Option<(f64, f64)>) -> Value {
    r.map_or(Value::Null, |(a, b)| json!({"start": fl_doc::jv::num(a), "end": fl_doc::jv::num(b)}))
}

fn node_json(n: Option<Node>) -> Value {
    match n {
        Some(Node::Layer(l)) => json!({"layer": l}),
        Some(Node::Folder(f)) => json!({"folder": f}),
        None => Value::Null,
    }
}

fn take_layer(d: &Draft, id: &str) -> Option<(usize, Value)> {
    let i = tl::layer_index(d.doc(), id)?;
    Some((i, d.doc()["layers"][i].clone()))
}

fn put_layer(d: &mut Draft, i: usize, layer: Value) {
    if let Some(slot) = d.at(&tl::layer_path(i)) {
        *slot = layer;
    }
}

/// Runs one pure function on the draft. None: this test does not run that one.
fn call_pure(d: &mut Draft, cx: &mut Cx, fnname: &str, a: &Args) -> Option<Value> {
    let ret = match fnname {
        "edit-core.addClip" => Value::from(edit::add_clip(d, a.nn(0), a.nn(1), a.s(2), a.get(3).and_then(Value::as_bool).unwrap_or(true))),
        "edit-core.addMarker" => Value::from(edit::add_marker(d, a.nn(0), a.s(1))),
        "edit-core.addPixelLayer" => Value::from(edit::add_pixel_layer(d, a.s(0), a.s(1), a.n(2))),
        "edit-core.addVectorLayer" => Value::from(edit::add_vector_layer(d, cx, a.s(0), a.s(1))),
        "edit-core.defaultPixelSize" => fl_doc::jv::num(edit::default_pixel_size(d.doc(), a.s(0))),
        "edit-core.clearKey" => Value::Bool(edit::clear_key(d, cx, a.st(0), a.nn(1))),
        "edit-core.copyEarlierKey" => opt_id(edit::copy_earlier_key(d, cx, a.st(0), a.nn(1))),
        "edit-core.copyName" => Value::from(edit::copy_name(d.doc(), a.st(0))),
        "edit-core.deleteKey" => Value::Bool(edit::delete_key(d, a.st(0), a.nn(1))),
        "edit-core.deleteLayer" => edit::delete_layer(d, a.st(0)).map_or(Value::Null, |n| json!({"next": n})),
        "edit-core.duplicateClip" => opt_id(edit::duplicate_clip(d, cx, a.st(0))),
        "edit-core.duplicateKey" => opt_id(edit::duplicate_key(d, cx, a.st(0), a.nn(1))),
        "edit-core.duplicateLayer" => opt_id(edit::duplicate_layer(d, cx, a.st(0))),
        "edit-core.ensureLength" => {
            edit::ensure_length(d, a.nn(0));
            Value::Null
        }
        "edit-core.followEnd" => {
            edit::follow_end(d, a.nn(0));
            Value::Null
        }
        "edit-core.holdsUntilNext" => Value::Bool(cx.hold_until_next),
        "edit-core.insertFrame" => Value::Bool(edit::insert_frame(d, a.st(0), a.nn(1))),
        "edit-core.removeFrame" => Value::Bool(edit::remove_frame(d, a.st(0), a.nn(1))),
        "edit-core.makeOwnDrawing" => opt_id(edit::make_own_drawing(d, cx, a.st(0), a.nn(1))),
        "edit-core.moveCel" => Value::Bool(edit::move_cel(d, a.st(0), a.st(1), a.nn(2), a.clash(3), a.s(4))),
        "edit-core.moveMarker" => Value::Bool(edit::move_marker(d, a.st(0), a.nn(1))),
        "edit-core.newBlankKey" => opt_id(edit::new_blank_key(d, cx, a.st(0), a.nn(1), a.b(2))),
        "edit-core.removeClip" => Value::Bool(edit::remove_clip(d, a.st(0))),
        "edit-core.removeMarker" => Value::Bool(edit::remove_marker(d, a.st(0))),
        "edit-core.renameCel" => Value::Bool(edit::rename_cel(d, a.st(0), a.st(1), a.st(2))),
        "edit-core.renameClip" => Value::Bool(edit::rename_clip(d, a.st(0), a.st(1))),
        "edit-core.renameLayer" => Value::Bool(edit::rename_layer(d, a.st(0), a.st(1))),
        "edit-core.renameMarker" => Value::Bool(edit::rename_marker(d, a.st(0), a.st(1))),
        "edit-core.reorderLayer" => Value::Bool(edit::reorder_layer(d, a.st(0), a.nn(1))),
        "edit-core.resizeCel" => Value::Bool(edit::resize_cel(d, a.st(0), a.st(1), a.nn(2), a.clash(3))),
        "edit-core.setClipDirection" => Value::Bool(edit::set_clip_direction(d, a.st(0), a.st(1))),
        "edit-core.setClipLoop" => Value::Bool(edit::set_clip_loop(d, a.st(0), a.b(1))),
        "edit-core.setClipRange" => Value::Bool(edit::set_clip_range(d, a.st(0), a.nn(1), a.nn(2))),
        "edit-core.setClipRepeat" => {
            let r = if a.s(1) == Some("forever") { Repeat::Forever } else { Repeat::Times(a.nn(1)) };
            Value::Bool(edit::set_clip_repeat(d, a.st(0), r))
        }
        "edit-core.setDocLength" => Value::Bool(edit::set_doc_length(d, a.nn(0))),
        "edit-core.setExposure" => Value::Bool(edit::set_exposure(d, a.st(0), a.nn(1), a.nn(2), a.clash(3))),
        "edit-core.setFps" => Value::Bool(edit::set_fps(d, a.nn(0))),
        "edit-core.setLayerLocked" => Value::Bool(edit::set_layer_locked(d, a.st(0), a.b(1))),
        "edit-core.setLayerOnion" => Value::Bool(edit::set_layer_onion(d, a.st(0), a.b(1))),
        "edit-core.setLayerOpacity" => Value::Bool(edit::set_layer_opacity(d, a.st(0), a.nn(1))),
        "edit-core.setLayerReference" => Value::Bool(edit::set_layer_reference(d, a.st(0), a.b(1))),
        "edit-core.setLayerVisible" => Value::Bool(edit::set_layer_visible(d, a.st(0), a.b(1))),
        "edit-core.stepLayer" => Value::Bool(edit::step_layer(d, a.st(0), a.st(1) == "up")),
        "edit-core.autoHeldAt" => {
            let l = find_layer(d.doc(), a.s(0))?;
            opt_id(edit::auto_held_at(l, a.nn(1)).map(|i| id_of(&tl::cels_of(l)[i]).to_string()))
        }
        "edit-core.splitAutoHold" => {
            let (i, mut layer) = take_layer(d, a.st(0))?;
            let ci = tl::cels_of(&layer).iter().position(|c| id_of(c) == a.st(1))?;
            let made = edit::split_auto_hold(&mut layer, ci, a.nn(2), a.st(3));
            put_layer(d, i, layer);
            Value::from(id_of(&made).to_string())
        }
        "edit-core.newKeySpan" => {
            let (_, mut layer) = take_layer(d, a.st(0))?;
            let len = tl::doc_length(d);
            let (length, auto) = edit::new_key_span(len, &mut layer, a.nn(1), a.get(2).and_then(Value::as_bool).unwrap_or(cx.hold_until_next));
            let (i, _) = take_layer(d, a.st(0))?;
            put_layer(d, i, layer);
            if auto { json!({"length": fl_doc::jv::num(length), "autoHold": true}) } else { json!({"length": fl_doc::jv::num(length)}) }
        }
        "effects.addMask" => fx::with_stack(d, |doc| fx::add_mask(doc, a.st(0), a.st(1))).map_or(Value::Null, |(m, f)| match f {
            Some(f) => json!({"mask": m, "folder": f}),
            None => json!({"mask": m}),
        }),
        "effects.flipMask" => Value::Bool(fx::with_stack(d, |doc| fx::flip_mask(doc, a.st(0)))),
        "effects.makeFolder" => opt_id(fx::with_stack(d, |doc| fx::make_folder(doc, &a.strings(0), a.s(1)))),
        "effects.moveLayerInto" => Value::Bool(fx::with_stack(d, |doc| fx::move_layer_into(doc, a.st(0), a.nn(1), a.s(2)))),
        "effects.moveNode" => Value::Bool(fx::with_stack(d, |doc| fx::move_node(doc, &node(a.get(0).unwrap()), &node(a.get(1).unwrap()), drop_of(a.st(2))))),
        "effects.nestNode" => Value::Bool(fx::with_stack(d, |doc| fx::nest_node(doc, &node(a.get(0).unwrap())))),
        "effects.outdentNode" => Value::Bool(fx::with_stack(d, |doc| fx::outdent_node(doc, &node(a.get(0).unwrap())))),
        "effects.pruneFolders" => {
            fx::with_stack(d, fx::prune_folders);
            Value::Null
        }
        "effects.addEffect" => opt_id(fx::with_stack(d, |doc| efl::add_effect(doc, target(a.get(0).unwrap()), a.st(1)))),
        "effects.removeEffect" => Value::Bool(fx::with_stack(d, |doc| efl::remove_effect(doc, target(a.get(0).unwrap()), a.st(1)))),
        "effects.moveEffect" => Value::Bool(fx::with_stack(d, |doc| efl::move_effect(doc, target(a.get(0).unwrap()), a.st(1), a.nn(2) as i32))),
        "effects.setEffectOn" => Value::Bool(fx::with_stack(d, |doc| efl::set_effect_on(doc, target(a.get(0).unwrap()), a.st(1), a.b(2)))),
        "effects.setEffectValue" => Value::Bool(fx::with_stack(d, |doc| efl::set_effect_value(doc, target(a.get(0).unwrap()), a.st(1), a.st(2), a.get(3).unwrap(), a.nn(4)))),
        "effects.setEffectAnimated" => Value::Bool(fx::with_stack(d, |doc| efl::set_effect_animated(doc, target(a.get(0).unwrap()), a.st(1), a.b(2), a.nn(3)))),
        "effects.removeEffectKey" => Value::Bool(fx::with_stack(d, |doc| efl::remove_effect_key(doc, target(a.get(0).unwrap()), a.st(1), a.nn(2)))),
        "effects.resetEffect" => Value::Bool(fx::with_stack(d, |doc| efl::reset_effect(doc, target(a.get(0).unwrap()), a.st(1)))),
        "effects.resetLook" => Value::Bool(fx::with_stack(d, |doc| efl::reset_look(doc, target(a.get(0).unwrap())))),
        "effects.setClip" => Value::Bool(fx::with_stack(d, |doc| fx::set_clip(doc, a.st(0), a.b(1)))),
        "effects.setFolderProps" => {
            let p = a.get(1).cloned().unwrap_or(Value::Null);
            let props = fx::FolderProps { name: p.get("name").and_then(Value::as_str).map(str::to_string), visible: p.get("visible").and_then(Value::as_bool), opacity: p.get("opacity").and_then(Value::as_f64) };
            Value::Bool(fx::with_stack(d, |doc| fx::set_folder_props(doc, a.st(0), &props)))
        }
        "effects.setMask" => Value::Bool(fx::with_stack(d, |doc| fx::set_mask(doc, a.st(0), a.s(1)))),
        "effects.setMaskOn" => Value::Bool(fx::with_stack(d, |doc| fx::set_mask_on(doc, a.st(0), a.b(1)))),
        "effects.siblingOf" => {
            let n = fx::with_stack(d, |doc| fx::sibling_of(doc, &node(a.get(0).unwrap()), a.st(1) == "up"));
            node_json(n)
        }
        "effects.stepLayerThroughFolders" => Value::Bool(fx::step_layer_through_folders(d, a.st(0), a.st(1) == "up")),
        "effects.stepNode" => Value::Bool(fx::with_stack(d, |doc| fx::step_node(doc, &node(a.get(0).unwrap()), a.st(1) == "up"))),
        "effects.tidyFolders" => {
            fx::tidy_folders(d, a.s(0));
            Value::Null
        }
        "effects.ungroupFolder" => Value::Bool(fx::with_stack(d, |doc| fx::ungroup_folder(doc, a.st(0)))),
        "effects.useAsMask" => match fx::with_stack(d, |doc| fx::use_as_mask(doc, a.st(0), a.s(1) == Some("all"), a.s(2).unwrap_or("show"))) {
            None => Value::Null,
            Some(None) => json!({}),
            Some(Some(f)) => json!({"folder": f}),
        },
        "inout.inOutRange" => range_json(tidy::in_out_range(d.doc())),
        "inout.shiftInOut" => {
            tidy::shift_in_out(d, a.nn(0), a.nn(1));
            Value::Null
        }
        "keys.canShift" | "keys.canShiftProps" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            Value::Bool(retime::can_shift(d.doc(), &r, a.nn(1)))
        }
        "keys.clampShift" | "keys.clampShiftProps" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            fl_doc::jv::num(retime::clamp_shift(d.doc(), &r, a.nn(1)))
        }
        "keys.firstFrameOf" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            number_or_null(retime::first_frame_of(d.doc(), &r))
        }
        "keys.layersOf" => ids(retime::layers_of_refs(a.strings(0).iter().map(String::as_str))),
        "keys.removeKeys" | "keys.removePropKeys" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            Value::Bool(retime::remove_keys(d, &r).unwrap_or(false))
        }
        "keys.retimeKeys" | "keys.retimePropKeys" => {
            let refs = a.strings(0);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            let how = a.get(1)?;
            let out = if let Some(by) = how.get("shift").and_then(Value::as_f64) {
                retime::retime_keys(d, &r, &|fr| fr + by)
            } else {
                let (anchor, factor) = (how["scale"]["anchor"].as_f64()?, how["scale"]["factor"].as_f64()?);
                let m = retime::scale_map(anchor, factor);
                retime::retime_keys(d, &r, &m)
            };
            out.map_or(Value::Null, ids)
        }
        "keys.scaleMap" => {
            let m = retime::scale_map(a.nn(0), a.nn(1));
            Value::Array(a.get(2)?.as_array()?.iter().map(|v| fl_doc::jv::num(m(v.as_f64().unwrap()))).collect())
        }
        "offset-core.stepOf" => match find_layer(d.doc(), a.s(0)) {
            Some(l) => fl_doc::jv::num(offset_core::step_of(l)),
            None => Value::Null,
        },
        "offset-core.setOffset" => {
            let to = a.get(2).filter(|v| v.is_object()).map(|v| fl_doc::offset::Offset { x: v["x"].as_f64().unwrap(), y: v["y"].as_f64().unwrap() });
            Value::Bool(offset_core::set_offset(d, cx, a.st(0), a.nn(1), to))
        }
        "offset-core.nudge" => Value::Bool(offset_core::nudge(d, cx, a.st(0), a.nn(1), a.nn(2), a.nn(3))),
        "offset-core.folderLayers" => ids(offset_core::folder_layers(d.doc(), a.st(0), a.nn(1))),
        "offset-core.nudgeFolder" => fl_doc::jv::num(offset_core::nudge_folder(d, cx, a.st(0), a.nn(1), a.nn(2), a.nn(3)) as f64),
        "offset-core.resetFolder" => fl_doc::jv::num(offset_core::reset_folder(d, cx, a.st(0), a.nn(1)) as f64),
        "pairs.gatherHalf" => {
            pairs_edit::gather_half(d, a.st(0), a.st(1), if a.st(2) == "below" { pairs_edit::Side::Below } else { pairs_edit::Side::Above });
            Value::Null
        }
        "pairs.halfTogether" => {
            let layers = fl_doc::doc::layers(d.doc());
            let l = layers.iter().find(|l| id_of(l) == a.st(0));
            opt_id(l.and_then(|l| pairs_edit::half_together(layers, l)).map(|o| id_of(o).to_string()))
        }
        "pairs.hasPairs" => Value::Bool(fl_doc::settle::pairs::has_pairs(d.doc())),
        "pairs.linkPair" => {
            // Today's function says nothing at all (undefined) when a layer is not there.
            if find_layer(d.doc(), a.s(0)).is_none() || find_layer(d.doc(), a.s(1)).is_none() {
                Value::Null
            } else {
                Value::Bool(pairs_edit::link_pair(d, a.st(0), a.st(1)))
            }
        }
        "pairs.pairOf" => {
            let layers = fl_doc::doc::layers(d.doc());
            let l = layers.iter().find(|l| id_of(l) == a.st(0));
            opt_id(l.and_then(|l| fl_doc::settle::pairs::pair_of(layers, l)).map(|o| id_of(o).to_string()))
        }
        "pairs.siblingName" => Value::from(pairs_edit::sibling_name(a.st(0), a.st(1))),
        "pairs.sitTogether" => {
            let layers = fl_doc::doc::layers(d.doc());
            match (layers.iter().find(|l| id_of(l) == a.st(0)), layers.iter().find(|l| id_of(l) == a.st(1))) {
                (Some(x), Some(y)) => Value::Bool(pairs_edit::sit_together(layers, x, y)),
                _ => return None,
            }
        }
        "pairs.topAndBottom" => {
            let layers = fl_doc::doc::layers(d.doc());
            let (x, y) = (layers.iter().find(|l| id_of(l) == a.st(0))?, layers.iter().find(|l| id_of(l) == a.st(1))?);
            let (t, b) = pairs_edit::top_and_bottom(layers, x, y);
            json!({"top": id_of(t), "bottom": id_of(b)})
        }
        "pairs.unlinkPair" => Value::Bool(pairs_edit::unlink_pair(d, a.st(0))),
        "pairs.withHalf" => {
            let doc = d.doc();
            let other = find_layer(doc, a.s(0)).and_then(|l| fl_doc::settle::pairs::pair_of(fl_doc::doc::layers(doc), l));
            ids(match other {
                Some(o) => vec![a.st(0).to_string(), id_of(o).to_string()],
                None => vec![a.st(0).to_string()],
            })
        }
        "range.withEnd" => {
            let cur = a.get(0).filter(|v| v.is_object()).map(|v| (v["start"].as_f64().unwrap(), v["end"].as_f64().unwrap()));
            range_json(tidy::with_end(cur, a.nn(1), a.st(2) == "in", a.nn(3)))
        }
        _ => return None,
    };
    Some(ret)
}

/// The functions that take only the document.
fn call_doc_only(d: &Draft, fnname: &str, a: &Args) -> Option<Value> {
    Some(match fnname {
        "tidyEnd.fitLength" => fl_doc::jv::num(tidy::fit_length(d.doc())),
        "tidyEnd.emptyTail" => fl_doc::jv::num(tidy::empty_tail(d.doc())),
        "tidyEnd.endCameIn" => Value::Bool(tidy::end_came_in(d.doc(), a.nn(0))),
        _ => return None,
    })
}

#[test]
fn the_pure_functions_match_today() {
    let cases = read(&dir().join("core.json.gz"));
    let cases = cases.as_array().unwrap();
    assert!(cases.len() > 5000, "expected the cases");
    let mut ran = 0;
    let mut skipped: std::collections::BTreeSet<String> = Default::default();
    let mut failures: Vec<String> = Vec::new();
    for (n, c) in cases.iter().enumerate() {
        let fnname = c["fn"].as_str().unwrap();
        counting_ids();
        let choices: HashMap<String, String> = c["choices"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
        let mut blobs = Blobs::new();
        let mut doc = c["doc"].clone();
        materialise(&mut doc, &mut blobs);
        let b = behave(&choices);
        let mut cx = Cx { hold_until_next: b.hold_until_next, new_layers_merge: b.new_layers_merge, copies: Vec::new() };
        let args: Vec<Value> = c["args"].as_array().cloned().unwrap_or_default();
        let a = Args(&args);
        let mut ret: Option<Value> = None;
        let mut doc_after = doc.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut got: Option<Value> = None;
            let mut d2 = doc.clone();
            if fnname.starts_with("tidyEnd.") && fnname != "tidyEnd.tidyEnd" {
                produce(&mut d2, |d| got = call_doc_only(d, fnname, &a));
            } else if fnname == "tidyEnd.tidyEnd" {
                produce(&mut d2, |d| got = Some(Value::Bool(tidy::tidy_end(d))));
            } else {
                produce(&mut d2, |d| got = call_pure(d, &mut cx, fnname, &a));
            }
            (got, d2)
        }));
        match result {
            Ok((Some(r), d2)) => {
                ret = Some(r);
                doc_after = d2;
            }
            Ok((None, _)) => {
                skipped.insert(fnname.to_string());
            }
            Err(_) => failures.push(format!("case {n} {fnname} {}: panicked", c["args"])),
        }
        set_uid_source(None);
        let Some(ret) = ret else { continue };
        ran += 1;
        for cp in cx.copies.drain(..) {
            cp.apply(&mut blobs);
        }
        let got_doc = plain(&doc_after, &blobs);
        let got_ret = plain(&ret, &blobs);
        if let Some(diff) = first_diff(&got_doc, &c["doc_out"], "") {
            failures.push(format!("case {n} {fnname} {}: the document differs: {diff}", c["args"]));
        } else if !same(&got_ret, &c["ret"]) && !(got_ret.is_null() && c["ret"].is_null()) {
            failures.push(format!("case {n} {fnname} {}: it returned {got_ret} but today's returned {}", c["args"], c["ret"]));
        }
    }
    eprintln!("{ran} pure cases run, not run here (the scripts cover them): {skipped:?}");
    assert!(ran > 3000, "ran only {ran}");
    let shown: Vec<String> = failures.iter().take(25).map(|f| f.chars().take(380).collect()).collect();
    assert!(failures.is_empty(), "{} of {ran} pure cases differ:\n{}", failures.len(), shown.join("\n"));
    let _ = (list(&Value::Null, "x"), s_or_empty(&Value::Null, "x"));
}

/// The report: a pixel layer added to an ordinary drawing came out in blocks 8 pixels wide. A pixel layer is raster, always as fine as the
/// page, so a tool's size is the size it draws.
#[test]
fn a_pixel_layer_from_the_app_is_as_fine_as_the_page() {
    use fl_doc::tl::ops::{Behave, Ops};
    let doc = serde_json::json!({"width": 1280, "height": 720, "fps": 12, "length": 1, "layers": [{"id": "v", "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}});
    let mut s = fl_doc::store::Store::new(doc);
    let id = Ops::new(&mut s, Behave::default()).add_raster_layer(None).id.unwrap();
    let size = |s: &fl_doc::store::Store, id: &str| fl_doc::jv::f(fl_doc::doc::find_layer(s.doc(), Some(id)).unwrap(), "pixelSize");
    assert_eq!(size(&s, &id), 1.0);
    // Even beside a layer with big pixels (one that was not put at 1:1).
    let chunky = serde_json::json!({"width": 1280, "height": 720, "fps": 12, "length": 1, "layers": [{"id": "p", "name": "Art", "kind": "pixel", "pixelSize": 8, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}});
    let mut s = fl_doc::store::Store::new(chunky);
    let id2 = Ops::new(&mut s, Behave::default()).add_raster_layer(Some(None)).id.unwrap();
    assert_eq!(size(&s, &id2), 1.0);
}
