//! Mouths on a layer (`src/lipsync/apply.ts`): finding the layer that holds a mouth symbol, writing a run of guessed mouths onto it as
//! keys, and changing one frame by hand. Each function takes a [`Draft`] (a recipe inside `Store::update`), so it is one undo step
//! wherever it is called from.
//!
//! A "mouth layer" is a layer whose drawings hold an instance of a symbol that has frame labels (a mouth chart). Each key shows one
//! mouth: its instance plays 'single' with `firstFrame` set to the labelled frame.

use crate::chart::{frame_for_mouth, Mouth};
use fl_doc::doc::{cel_at, find_layer, uid};
use fl_doc::draft::Draft;
use fl_doc::edit_core::clone_drawing;
use fl_doc::symbols::symbol_frame;
use fl_doc::tl::{add_drawing, layer_index, layer_path, prune_drawings};
use serde_json::{json, Value};

fn drawing<'a>(doc: &'a Value, id: &str) -> Option<fl_format::packed::Drawing<'a>> {
    fl_format::packed::drawing(doc, id)
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn cels(layer: &Value) -> &[Value] {
    layer.get("cels").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// A symbol with at least one frame name.
fn labelled(def: Option<&Value>) -> bool {
    def.and_then(|d| d.get("frameLabels")).and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| x.as_str().is_some_and(|t| !fl_format::load::js::trim(t).is_empty())))
}

/// Says in the document that Lip sync was used on it, so a Frameling with Lip sync turned off can offer to turn it on.
pub fn mark_used(d: &mut Draft) {
    let doc = d.doc();
    if doc.get("ext").and_then(|e| e.get("lipsync")).is_some_and(|v| !v.is_null() && *v != Value::Bool(false)) {
        return;
    }
    let mut ext = doc.get("ext").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
    ext["lipsync"] = json!({"used": true});
    d.put_key(&[], "ext", Some(ext));
}

/// The first instance in a drawing whose symbol has frame labels.
pub fn mouth_instance<'a>(doc: &Value, d: Option<&'a Value>) -> Option<&'a Value> {
    let d = d?;
    if s(d, "kind") != "vector" {
        return None;
    }
    d.get("shapes")?.as_array()?.iter().find(|sh| s(sh, "type") == "instance" && labelled(doc.get("symbols").and_then(|y| y.get(s(sh, "symbolId")))))
}

/// The mouth in the drawing `id` (the instance, as a value of its own), if it holds one.
fn mouth_in(doc: &Value, id: &str) -> Option<Value> {
    let d = drawing(doc, id)?;
    mouth_instance(doc, Some(&*d)).cloned()
}

/// True when any drawing on the layer holds a mouth symbol.
pub fn is_mouth_layer(doc: &Value, layer: Option<&Value>) -> bool {
    let Some(layer) = layer else { return false };
    s(layer, "kind") == "vector" && cels(layer).iter().any(|c| mouth_in(doc, s(c, "drawingId")).is_some())
}

/// Every mouth layer, top of the stack first.
pub fn mouth_layers(doc: &Value) -> Vec<&Value> {
    let mut v: Vec<&Value> = fl_doc::doc::layers(doc).iter().filter(|l| is_mouth_layer(doc, Some(l))).collect();
    v.reverse();
    v
}

/// The layer to work on: the active one if it holds a mouth, else the topmost mouth layer.
pub fn pick_mouth_layer<'a>(doc: &'a Value, active: Option<&str>) -> Option<&'a Value> {
    let a = find_layer(doc, active);
    if let Some(l) = a.filter(|l| is_mouth_layer(doc, Some(l))) {
        return Some(l);
    }
    mouth_layers(doc).into_iter().next()
}

fn first_instance(doc: &Value, layer: &Value) -> Option<Value> {
    cels(layer).iter().find_map(|c| mouth_in(doc, s(c, "drawingId")))
}

/// The labels of the mouth symbol a layer uses (the first one it finds).
pub fn layer_labels(doc: &Value, layer: &Value) -> Vec<String> {
    let Some(inst) = first_instance(doc, layer) else { return Vec::new() };
    let inst = &inst;
    doc.get("symbols").and_then(|y| y.get(s(inst, "symbolId"))).and_then(|d| d.get("frameLabels")).and_then(Value::as_array).map(|l| l.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

/// The mouth symbol a layer uses (the first one it finds), for pictures of each mouth.
pub fn layer_mouth_symbol(doc: &Value, layer: &Value) -> Option<String> {
    first_instance(doc, layer).map(|i| s(&i, "symbolId").to_string())
}

/// Which frame of the mouth symbol shows on a layer at `frame` (-1 when no mouth shows).
pub fn mouth_frame_at(doc: &Value, layer: &Value, frame: f64) -> f64 {
    let Some(ci) = cel_at(layer, frame) else { return -1.0 };
    let cel = &cels(layer)[ci];
    let Some(inst) = mouth_in(doc, s(cel, "drawingId")) else { return -1.0 };
    let def = &doc["symbols"][s(&inst, "symbolId")];
    symbol_frame(&inst, frame - f(cel, "start"), f(def, "length"))
}

fn set_mouth_frame(doc: &Value, d: &mut Value, index: usize) {
    let Some(sym) = mouth_instance(doc, Some(d)).map(|i| s(i, "symbolId").to_string()) else { return };
    if let Some(shapes) = d.get_mut("shapes").and_then(Value::as_array_mut) {
        for sh in shapes {
            if s(sh, "type") == "instance" && s(sh, "symbolId") == sym {
                sh["play"] = json!("single");
                sh["firstFrame"] = json!(index);
            }
        }
    }
}

/// A drawing to copy for a new key: the layer's drawing nearest to `frame` that holds a mouth.
fn template_for(doc: &Value, layer: &Value, frame: f64) -> Option<Value> {
    let mut best: Option<(fl_format::packed::Drawing, f64)> = None;
    for c in cels(layer) {
        let Some(d) = drawing(doc, s(c, "drawingId")) else { continue };
        if s(&d, "kind") != "vector" || mouth_instance(doc, Some(&*d)).is_none() {
            continue;
        }
        let (start, len) = (f(c, "start"), f(c, "length"));
        let dist = if frame < start { start - frame } else if frame >= start + len { frame - (start + len - 1.0) } else { 0.0 };
        if best.as_ref().is_none_or(|(_, bd)| dist < *bd) {
            best = Some((d, dist));
        }
    }
    best.map(|(d, _)| d.into_owned())
}

/// A copy of `template` showing frame `index`, put in the drawings table; its id.
fn new_mouth_drawing(d: &mut Draft, template: &Value, index: usize) -> String {
    let mut copies = Vec::new();
    let mut nd = clone_drawing(template, &mut copies);
    set_mouth_frame(d.doc(), &mut nd, index);
    let id = s(&nd, "id").to_string();
    add_drawing(d, nd);
    id
}

/// Runs of the same mouth: where each starts (counting from 0) and how long it is.
pub fn mouth_runs(mouths: &[Mouth]) -> Vec<(Mouth, usize, usize)> {
    let mut runs: Vec<(Mouth, usize, usize)> = Vec::new();
    for (i, m) in mouths.iter().enumerate() {
        match runs.last_mut() {
            Some(last) if last.0 == *m => last.2 += 1,
            _ => runs.push((*m, i, 1)),
        }
    }
    runs
}

fn frame_index(labels: &[String], m: Mouth) -> usize {
    frame_for_mouth(labels, m)
}

/// Writes one key per run of the same mouth onto a layer, starting at frame `start`, over whatever was there. Keys before and after
/// keep their place (a key that straddles the range is cut). Frames past the end of the animation are left out. Returns how many keys
/// were written (0 when the layer is not a mouth layer or nothing fits).
pub fn apply_mouths(d: &mut Draft, layer_id: &str, start: f64, mouths: &[Mouth]) -> usize {
    let doc = d.doc();
    let Some(li) = layer_index(doc, layer_id) else { return 0 };
    let layer = doc["layers"][li].clone();
    if s(&layer, "kind") != "vector" {
        return 0;
    }
    let length = f(doc, "length");
    let first = start.max(0.0);
    let last_end = length.min(start + mouths.len() as f64);
    if last_end <= first {
        return 0;
    }
    let Some(template) = template_for(doc, &layer, first) else { return 0 };
    let labels = layer_labels(doc, &layer);
    let wanted = &mouths[(first - start) as usize..(last_end - start) as usize];

    // Make room: cut keys back at both ends of the range, drop the ones inside it.
    let mut kept: Vec<Value> = Vec::new();
    for c in cels(&layer) {
        let end = f(c, "start") + f(c, "length");
        if end <= first || f(c, "start") >= last_end {
            kept.push(c.clone());
            continue;
        }
        if f(c, "start") < first {
            let mut cut = c.clone();
            cut["length"] = fl_doc::jv::num(first - f(c, "start"));
            kept.push(cut);
        }
        if end > last_end {
            let mut rest = c.clone();
            if f(c, "start") < first {
                rest["id"] = json!(uid("c"));
            }
            rest["start"] = fl_doc::jv::num(last_end);
            rest["length"] = fl_doc::jv::num(end - last_end);
            kept.push(rest);
        }
    }
    let runs = mouth_runs(wanted);
    for (mouth, at, len) in &runs {
        let id = uid("c");
        let drawing_id = new_mouth_drawing(d, &template, frame_index(&labels, *mouth));
        kept.push(json!({"id": id, "start": fl_doc::jv::num(first + *at as f64), "length": fl_doc::jv::num(*len as f64), "drawingId": drawing_id}));
    }
    kept.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
    d.set(&layer_path(li), "cels", Value::Array(kept));
    prune_drawings(d);
    mark_used(d);
    runs.len()
}

/// What identifies a key's look, so two touching keys that look the same can become one.
fn look(d: Option<&Value>) -> String {
    fn strip(v: &Value) -> Value {
        match v {
            Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| *k != "id" && *k != "origin").map(|(k, x)| (k.clone(), strip(x))).collect()),
            Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
            other => other.clone(),
        }
    }
    match d {
        Some(d) if s(d, "kind") == "vector" => serde_json::to_string(&strip(d.get("shapes").unwrap_or(&Value::Null))).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Joins touching keys around `id` that show the same thing (and have no in-betweens between them).
fn merge_around(doc: &Value, cels: &mut Vec<Value>, mut id: String) {
    for _pass in 0..2 {
        let Some(i) = cels.iter().position(|c| s(c, "id") == id) else { return };
        for (a, b) in [(i as i64 - 1, i as i64), (i as i64, i as i64 + 1)] {
            let (x, y) = (cels.get(a.max(0) as usize).filter(|_| a >= 0).cloned(), cels.get(b as usize).cloned());
            let (Some(x), Some(y)) = (x, y) else { continue };
            if f(&x, "start") + f(&x, "length") != f(&y, "start") || x.get("tween").is_some_and(|t| !t.is_null()) {
                continue;
            }
            if look(drawing(doc, s(&x, "drawingId")).as_deref()) != look(drawing(doc, s(&y, "drawingId")).as_deref()) {
                continue;
            }
            // Keep the earlier cel and let it run on.
            let (a, b) = (a as usize, b as usize);
            cels[a]["length"] = fl_doc::jv::num(f(&x, "length") + f(&y, "length"));
            cels.remove(b);
            if s(&y, "id") == id {
                id = s(&x, "id").to_string();
            }
            break;
        }
    }
}

/// Shows frame `index` of the mouth symbol at one frame of the animation, splitting the key it sits in (and joining it to a neighbour
/// that already looks the same). Returns false when nothing needed to change.
pub fn set_mouth_at(d: &mut Draft, layer_id: &str, frame: f64, index: usize) -> bool {
    let doc = d.doc();
    let Some(li) = layer_index(doc, layer_id) else { return false };
    let mut layer = doc["layers"][li].clone();
    if s(&layer, "kind") != "vector" || frame < 0.0 || frame >= f(doc, "length") {
        return false;
    }
    let Some(template) = template_for(doc, &layer, frame) else { return false };
    if mouth_frame_at(doc, &layer, frame) == index as f64 {
        return false;
    }
    let mut list: Vec<Value> = cels(&layer).to_vec();
    let mid_id: String;
    match cel_at(&layer, frame) {
        None => {
            let id = uid("c");
            let did = new_mouth_drawing(d, &template, index);
            list.push(json!({"id": id, "start": fl_doc::jv::num(frame), "length": 1, "drawingId": did}));
            mid_id = id;
        }
        Some(ci) => {
            let cel = list[ci].clone();
            let src = drawing(d.doc(), s(&cel, "drawingId")).filter(|sd| mouth_instance(d.doc(), Some(sd)).is_some()).map(fl_format::packed::Drawing::into_owned);
            let base = src.unwrap_or(template);
            let end = f(&cel, "start") + f(&cel, "length");
            if f(&cel, "start") == frame {
                // The first frame of a key: the key keeps its start and becomes this one frame, the rest carries on after it.
                if end > frame + 1.0 {
                    let id = uid("c");
                    let at = mouth_frame_at(d.doc(), &layer, frame + 1.0).max(0.0) as usize;
                    let did = new_mouth_drawing(d, &base, at);
                    let mut c = json!({"id": id, "start": fl_doc::jv::num(frame + 1.0), "length": fl_doc::jv::num(end - frame - 1.0), "drawingId": did});
                    if let Some(t) = cel.get("tween").filter(|t| !t.is_null() && **t != Value::Bool(false)) {
                        c["tween"] = t.clone();
                    }
                    list.push(c);
                }
                let did = new_mouth_drawing(d, &base, index);
                let c = &mut list[ci];
                c["length"] = json!(1);
                c.as_object_mut().map(|o| o.shift_remove("tween"));
                c["drawingId"] = json!(did);
                mid_id = s(c, "id").to_string();
            } else {
                let id = uid("c");
                let did = new_mouth_drawing(d, &base, index);
                let mid = json!({"id": id, "start": fl_doc::jv::num(frame), "length": 1, "drawingId": did});
                let after = if end > frame + 1.0 {
                    let aid = uid("c");
                    let at = mouth_frame_at(d.doc(), &layer, frame).max(0.0) as usize;
                    let adid = new_mouth_drawing(d, &base, at);
                    Some(json!({"id": aid, "start": fl_doc::jv::num(frame + 1.0), "length": fl_doc::jv::num(end - frame - 1.0), "drawingId": adid}))
                } else {
                    None
                };
                // The part before keeps its drawing; in-betweens only made sense up to the key that follows it.
                list[ci]["length"] = fl_doc::jv::num(frame - f(&cel, "start"));
                list.push(mid);
                if let Some(a) = after {
                    list.push(a);
                }
                mid_id = id;
            }
        }
    }
    list.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
    merge_around(d.doc(), &mut list, mid_id);
    layer["cels"] = Value::Array(list);
    let cels_value = layer["cels"].clone();
    d.set(&layer_path(li), "cels", cels_value);
    prune_drawings(d);
    mark_used(d);
    true
}
