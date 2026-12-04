//! Making symbols and in-betweens (`makeSymbol`, `makePixelSymbol` in `src/core/symbols.ts`, and `makeTween` with `wrapIfPlain` in
//! `src/symbols/ops.ts`). Each works on a [`Draft`], so one Undo takes the whole thing back. A pixel drawing's bytes are not in the
//! document, so what a pixel symbol needs from them (the trimmed block) is given in by the caller, and the new bytes it makes go
//! out as `BlobCopy::made` in `cx.copies`, for the store to put in when the change lands.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::pixels::{Block, trim};
use super::*;
use crate::doc::{cel_at, uid, BlobCopy};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::jv::{f, list, s, s_or_empty, truthy};
use crate::shape_kinds::ShapeKinds;
use crate::symbols::{all_layer_lists, free_symbol_name, is_instance, new_instance, next_key};

/// A key for bytes an edit made: new every time, so a step further back in the history keeps pointing at what it held.
pub fn made_key() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("made:{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The pixel blocks an edit may need, by drawing id (read from the store's bytes before the edit starts).
pub type Blocks = HashMap<String, Block>;

/// What a new symbol is made of, said back.
#[derive(Clone, Debug, PartialEq)]
pub struct MadeSymbol {
    pub symbol_id: String,
    pub instance_id: String,
    /// The layer the instance is on (a pixel symbol moves it to a vector layer).
    pub layer_id: String,
}

fn ensure_symbols(d: &mut Draft) {
    if !d.doc().get("symbols").is_some_and(Value::is_object) {
        d.set(&[], "symbols", json!({}));
    }
}

fn put_symbol(d: &mut Draft, id: &str, def: Value) {
    ensure_symbols(d);
    d.put_key(&crate::path!["symbols"], id, Some(def));
}

fn json_clone(v: &Value) -> Value {
    v.clone()
}

/// `makeSymbol`: turns shapes of a vector drawing into a new symbol and puts an instance in their place. `origin` is the registration
/// point (usually the middle of the shapes).
pub fn make_symbol(d: &mut Draft, drawing_id: &str, shape_ids: &[String], origin: (f64, f64), name: Option<&str>) -> Option<MadeSymbol> {
    let drawing = fl_format::packed::drawing_cloned(d.doc(), drawing_id)?;
    if s(&drawing, "kind") != Some("vector") {
        return None;
    }
    let shapes = list(&drawing, "shapes");
    let taken: Vec<&Value> = shapes.iter().filter(|sh| shape_ids.iter().any(|i| i == s_or_empty(sh, "id"))).collect();
    if taken.is_empty() {
        return None;
    }
    let inner_id = uid("v");
    let inner_shapes: Vec<Value> = taken
        .iter()
        .map(|sh| {
            let mut c = json_clone(sh);
            del(&mut c, "group");
            c
        })
        .collect();
    d.put_key(&crate::path!["drawings"], &inner_id, Some(json!({"id": inner_id, "kind": "vector", "shapes": inner_shapes})));
    let symbol_id = uid("y");
    let layer = json!({"id": uid("l"), "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1,
        "cels": [{"id": uid("c"), "start": 0, "length": 1, "drawingId": inner_id}]});
    let nm = name.map(str::to_string).unwrap_or_else(|| free_symbol_name(d.doc(), "Symbol"));
    put_symbol(d, &symbol_id, json!({"id": symbol_id, "name": nm, "layers": [layer], "length": 1, "origin": {"x": num(origin.0), "y": num(origin.1)}}));
    let inst = new_instance(&symbol_id, origin);
    let inst_id = id_of(&inst).to_string();
    let top = shapes.iter().enumerate().filter(|(_, sh)| shape_ids.iter().any(|i| i == s_or_empty(sh, "id"))).map(|(i, _)| i).max().unwrap_or(0);
    let mut kept: Vec<Value> = Vec::new();
    for (i, sh) in shapes.iter().enumerate() {
        if !shape_ids.iter().any(|x| x == s_or_empty(sh, "id")) {
            kept.push(sh.clone());
        }
        if i == top {
            kept.push(inst.clone());
        }
    }
    d.set(&crate::path!["drawings", drawing_id], "shapes", Value::Array(kept));
    Some(MadeSymbol { symbol_id, instance_id: inst_id, layer_id: String::new() })
}

fn num(x: f64) -> Value {
    crate::jv::num(x)
}

/// `pixelKeyAt`: true when the layer has a pixel drawing showing at `frame` that has a block (not a blank one).
pub fn pixel_key_at(doc: &Value, layer_id: &str, frame: f64) -> bool {
    let Some(l) = crate::doc::find_layer(doc, Some(layer_id)).filter(|l| s(l, "kind") == Some("pixel")) else { return false };
    let Some(ci) = cel_at(l, frame) else { return false };
    let drawing = fl_format::packed::drawing(doc, s_or_empty(&list(l, "cels")[ci], "drawingId"));
    drawing.as_deref().is_some_and(|d| s(d, "kind") == Some("pixel") && f(d, "width") > 0.0 && f(d, "height") > 0.0)
}

/// The drawings a pixel symbol made at `frame` of `layer_id` will need blocks of (the drawing showing there).
pub fn drawing_at(doc: &Value, layer_id: &str, frame: f64) -> Option<String> {
    let l = crate::doc::find_layer(doc, Some(layer_id))?;
    let ci = cel_at(l, frame)?;
    Some(s_or_empty(&list(l, "cels")[ci], "drawingId").to_string())
}

/// `makePixelSymbol`: turns the pixel drawing showing on a pixel layer at `frame` into a symbol. The symbol keeps a pixel layer of the
/// same pixel size, so the art stays pixels. Instances live on vector layers, so the instance goes on a vector layer that holds the same
/// frames: the pixel layer itself when this was its only drawing (it becomes that vector layer, same place in the stack and same look),
/// otherwise a new vector layer just above it. Nothing moves on screen. None when there is nothing to take.
pub fn make_pixel_symbol(d: &mut Draft, cx: &mut Cx, blocks: &Blocks, layer_id: &str, frame: f64, name: Option<&str>) -> Option<MadeSymbol> {
    let at = super::layer_index(d.doc(), layer_id)?;
    let layer = d.doc()["layers"][at].clone();
    if s(&layer, "kind") != Some("pixel") {
        return None;
    }
    let ci = cel_at(&layer, frame)?;
    let cel = list(&layer, "cels")[ci].clone();
    let drawing_id = s_or_empty(&cel, "drawingId").to_string();
    let dr = fl_format::packed::drawing(d.doc(), &drawing_id)?.clone();
    if s(&dr, "kind") != Some("pixel") || f(&dr, "width") <= 0.0 || f(&dr, "height") <= 0.0 {
        return None;
    }
    let ps = f(&layer, "pixelSize");
    let block = blocks.get(&drawing_id).cloned().unwrap_or_default();
    // Only the painted part goes in, so the symbol's middle (what it turns and scales around) is the art's own middle.
    let t = if block.is_blank() { Block::default() } else { trim(&block.pixels, block.width, block.height, block.x, block.y) };
    if t.is_blank() {
        return None;
    }
    let origin = ((t.x as f64 + t.width as f64 / 2.0) * ps, (t.y as f64 + t.height as f64 / 2.0) * ps);
    // The drawing moves into the symbol, unless another frame shows it too (then the symbol gets its own copy).
    let shared = all_layer_lists(d.doc()).iter().any(|list_| list_.iter().any(|l| list(l, "cels").iter().any(|c| id_of(c) != id_of(&cel) && s_or_empty(c, "drawingId") == drawing_id)));
    let inner_id = if shared { uid("p") } else { drawing_id.clone() };
    let key = made_key();
    cx.copies.push(BlobCopy::made(key.clone(), t.pixels.clone()));
    let mut inner_drawing = json!({"id": inner_id, "kind": "pixel", "width": t.width, "height": t.height, "pixels": {"$blob": key}});
    if t.x != 0 {
        inner_drawing["x"] = json!(t.x);
    }
    if t.y != 0 {
        inner_drawing["y"] = json!(t.y);
    }
    d.put_key(&crate::path!["drawings"], &inner_id, Some(inner_drawing));
    let mut inner = json!({"id": uid("l"), "name": "Layer 1", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": layer["pixelSize"], "cels": []});
    if truthy(layer.get("paletteLock")) {
        inner["paletteLock"] = Value::Bool(true);
    }
    inner["cels"] = json!([{"id": uid("c"), "start": 0, "length": 1, "drawingId": inner_id}]);
    let symbol_id = uid("y");
    let nm = name.map(str::to_string).unwrap_or_else(|| free_symbol_name(d.doc(), "Symbol"));
    put_symbol(d, &symbol_id, json!({"id": symbol_id, "name": nm, "layers": [inner], "length": 1, "origin": {"x": num(origin.0), "y": num(origin.1)}}));
    let inst = new_instance(&symbol_id, origin);
    let inst_id = id_of(&inst).to_string();
    let held_id = uid("v");
    d.put_key(&crate::path!["drawings"], &held_id, Some(json!({"id": held_id, "kind": "vector", "shapes": [inst]})));
    let held_cel = json!({"id": uid("c"), "start": cel["start"], "length": cel["length"], "drawingId": held_id});
    let rest: Vec<Value> = list(&layer, "cels").iter().filter(|c| id_of(c) != id_of(&cel)).cloned().collect();
    let keep_pixels = !rest.is_empty() || list(&layer, "slices").iter().next().is_some();
    // The layer's look: everything but what makes it a pixel layer.
    let look = |skip: &[&str]| -> Value {
        let mut o = layer.clone();
        for k in skip {
            del(&mut o, k);
        }
        o
    };
    if keep_pixels {
        set_cels(d, at, Value::Array(rest));
        let mut above = look(&["id", "kind", "pixelSize", "paletteLock", "slices", "cels"]);
        let above_id = uid("l");
        set_val(&mut above, "id", Value::String(above_id.clone()));
        set_val(&mut above, "name", Value::String(format!("{} symbol", s_or_empty(&layer, "name"))));
        set_val(&mut above, "kind", Value::String("vector".into()));
        set_val(&mut above, "cels", json!([held_cel]));
        if let Some(Value::Array(a)) = d.at(&crate::path!["layers"]) {
            a.insert(at + 1, above);
        }
        return Some(MadeSymbol { symbol_id, instance_id: inst_id, layer_id: above_id });
    }
    // Only drawing on its layer: the layer becomes the vector layer, in the same place with the same look.
    let mut vec_layer = look(&["pixelSize", "paletteLock", "slices"]);
    set_val(&mut vec_layer, "kind", Value::String("vector".into()));
    set_val(&mut vec_layer, "cels", json!([held_cel]));
    if let Some(slot) = d.at(&super::layer_path(at)) {
        *slot = vec_layer;
    }
    Some(MadeSymbol { symbol_id, instance_id: inst_id, layer_id: layer_id.to_string() })
}

/// What a symbol made from a layer's animation is, said back.
#[derive(Clone, Debug, PartialEq)]
pub struct MadeFrames {
    pub symbol_id: String,
    pub instance_id: String,
    pub layer_id: String,
    /// How many drawings went in.
    pub frames: usize,
    /// How many frames it plays.
    pub length: f64,
}

/// The drawings of a layer's keys in a span whose bytes a symbol from the animation needs (the pixel ones).
pub fn frames_pixel_drawings(doc: &Value, layer_id: &str, picked: Option<&[String]>) -> Vec<String> {
    let Some(l) = crate::doc::find_layer(doc, Some(layer_id)) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for c in crate::symbols::keys_in_span(l, picked) {
        let id = s_or_empty(&c, "drawingId").to_string();
        if doc["drawings"].get(&id).is_some_and(|d| s(d, "kind") == Some("pixel")) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// `drawingHasArt`: something in it (a pixel drawing needs its block).
fn has_art(doc: &Value, drawing_id: &str, blocks: &Blocks) -> bool {
    let Some(d) = fl_format::packed::drawing(doc, drawing_id) else { return false };
    let d = &*d;
    match s(d, "kind") {
        Some("pixel") => {
            if f(d, "width") <= 0.0 || f(d, "height") <= 0.0 {
                return false;
            }
            let b = blocks.get(drawing_id).cloned().unwrap_or_default();
            !b.is_blank() && !trim(&b.pixels, b.width, b.height, b.x, b.y).is_blank()
        }
        Some("vector") => crate::symbols::vector_has_art(d),
        _ => false,
    }
}

/// `framesWithArt`: how many of the keys in the span have something drawn (two or more is a real animation).
pub fn frames_with_art(doc: &Value, layer: &Value, picked: Option<&[String]>, blocks: &Blocks) -> usize {
    if !matches!(s(layer, "kind"), Some("pixel") | Some("vector")) {
        return 0;
    }
    crate::symbols::keys_in_span(layer, picked).iter().filter(|c| has_art(doc, s_or_empty(c, "drawingId"), blocks)).count()
}

/// `makeFramesSymbol`: turns a pixel or vector layer's whole animation (or the stretch between the picked keys) into one looping symbol.
/// The symbol gets the same drawings with the same timing, so it plays the way the layer did, and one instance stands in their place on a
/// vector layer, held for the same frames. Nothing moves on screen. Pixel layers work as `make_pixel_symbol` does (trimmed to the painted
/// part, the same pixel size, the instance on the layer or just above it). Vector layers keep their own layer and the keys outside the
/// stretch. `origin` is the registration point for vector art (pixel art works it out from every frame). None when there is nothing to take.
pub fn make_frames_symbol(d: &mut Draft, cx: &mut Cx, blocks: &Blocks, layer_id: &str, cel_ids: Option<&[String]>, name: Option<&str>, origin: Option<(f64, f64)>) -> Option<MadeFrames> {
    let at = super::layer_index(d.doc(), layer_id)?;
    let layer = d.doc()["layers"][at].clone();
    let pixel = s(&layer, "kind") == Some("pixel");
    if !(pixel || s(&layer, "kind") == Some("vector")) || (!pixel && truthy(layer.get("rig"))) {
        return None;
    }
    let keys = crate::symbols::keys_in_span(&layer, cel_ids);
    if keys.is_empty() {
        return None;
    }
    let first = f(&keys[0], "start");
    let end = keys.iter().map(|c| f(c, "start") + f(c, "length")).fold(f64::NEG_INFINITY, f64::max);
    let in_set: Vec<&str> = keys.iter().map(|c| id_of(c)).collect();
    // A drawing another key (anywhere) shows too is copied rather than moved.
    let mut elsewhere: Vec<String> = Vec::new();
    for l in all_layer_lists(d.doc()).iter() {
        for lay in l.iter() {
            for c in list(lay, "cels") {
                if !in_set.contains(&id_of(c)) {
                    elsewhere.push(s_or_empty(c, "drawingId").to_string());
                }
            }
        }
    }
    let mut inner: HashMap<String, Option<String>> = HashMap::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let ps = if pixel { f(&layer, "pixelSize") } else { 1.0 };
    for c in &keys {
        let did = s_or_empty(c, "drawingId").to_string();
        if inner.contains_key(&did) {
            continue;
        }
        let dr = fl_format::packed::drawing_cloned(d.doc(), &did);
        if pixel {
            if !dr.as_ref().is_some_and(|dr| s(dr, "kind") == Some("pixel") && f(dr, "width") > 0.0 && f(dr, "height") > 0.0) {
                inner.insert(did, None);
                continue;
            }
            let block = blocks.get(&did).cloned().unwrap_or_default();
            let t = if block.is_blank() { Block::default() } else { trim(&block.pixels, block.width, block.height, block.x, block.y) };
            if t.is_blank() {
                inner.insert(did, None);
                continue;
            }
            x0 = x0.min(t.x as f64);
            y0 = y0.min(t.y as f64);
            x1 = x1.max((t.x + t.width as i64) as f64);
            y1 = y1.max((t.y + t.height as i64) as f64);
            let id = if elsewhere.contains(&did) { uid("p") } else { did.clone() };
            let key = made_key();
            cx.copies.push(BlobCopy::made(key.clone(), t.pixels.clone()));
            let mut drawing = json!({"id": id, "kind": "pixel", "width": t.width, "height": t.height, "pixels": {"$blob": key}});
            if t.x != 0 {
                drawing["x"] = json!(t.x);
            }
            if t.y != 0 {
                drawing["y"] = json!(t.y);
            }
            d.put_key(&crate::path!["drawings"], &id, Some(drawing));
            inner.insert(did, Some(id));
        } else {
            let Some(dr) = dr.filter(|dr| s(dr, "kind") == Some("vector")) else {
                inner.insert(did, None);
                continue;
            };
            if elsewhere.contains(&did) {
                let nid = uid("v");
                let mut shapes: Vec<Value> = list(&dr, "shapes").to_vec();
                for sh in shapes.iter_mut() {
                    let own = sh.get("origin").filter(|o| !o.is_null()).cloned().unwrap_or_else(|| sh.get("id").cloned().unwrap_or(Value::Null));
                    set_val(sh, "origin", own);
                    set_val(sh, "id", Value::String(uid("s")));
                }
                d.put_key(&crate::path!["drawings"], &nid, Some(json!({"id": nid, "kind": "vector", "shapes": shapes})));
                inner.insert(did, Some(nid));
            } else {
                inner.insert(did.clone(), Some(did));
            }
        }
    }
    let made: Vec<&Value> = keys.iter().filter(|c| inner.get(s_or_empty(c, "drawingId")).is_some_and(Option::is_some)).collect();
    if made.is_empty() || (pixel && !x0.is_finite()) {
        return None;
    }
    let origin = if pixel { ((x0 + x1) / 2.0 * ps, (y0 + y1) / 2.0 * ps) } else { origin.unwrap_or((0.0, 0.0)) };
    let cels: Vec<Value> = made
        .iter()
        .map(|c| {
            let next = keys.iter().find(|k| f(k, "start") == f(c, "start") + f(c, "length"));
            let mut o = json!({"id": uid("c"), "start": num(f(c, "start") - first), "length": c["length"], "drawingId": inner[s_or_empty(c, "drawingId")].clone().unwrap_or_default()});
            if let (Some(t), Some(n)) = (c.get("tween").filter(|t| !t.is_null()), next) {
                if inner.get(s_or_empty(n, "drawingId")).is_some_and(Option::is_some) {
                    o["tween"] = t.clone();
                }
            }
            if truthy(c.get("autoHold")) && f(c, "start") + f(c, "length") < end {
                o["autoHold"] = Value::Bool(true);
            }
            o
        })
        .collect();
    let sym_layer = if pixel {
        let mut l = json!({"id": uid("l"), "name": "Layer 1", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": layer["pixelSize"], "cels": cels});
        if truthy(layer.get("paletteLock")) {
            l["paletteLock"] = Value::Bool(true);
        }
        l
    } else {
        json!({"id": uid("l"), "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels})
    };
    let symbol_id = uid("y");
    let length = (end - first).max(1.0);
    let nm = name.map(str::to_string).unwrap_or_else(|| free_symbol_name(d.doc(), "Symbol"));
    put_symbol(d, &symbol_id, json!({"id": symbol_id, "name": nm, "layers": [sym_layer], "length": num(length), "origin": {"x": num(origin.0), "y": num(origin.1)}}));
    let inst = new_instance(&symbol_id, origin);
    let inst_id = id_of(&inst).to_string();
    let held_id = uid("v");
    d.put_key(&crate::path!["drawings"], &held_id, Some(json!({"id": held_id, "kind": "vector", "shapes": [inst]})));
    let held_cel = json!({"id": uid("c"), "start": num(first), "length": num(length), "drawingId": held_id});
    let rest: Vec<Value> = list(&layer, "cels").iter().filter(|c| !in_set.contains(&id_of(c))).cloned().collect();
    let look = |skip: &[&str]| -> Value {
        let mut o = layer.clone();
        for k in skip {
            del(&mut o, k);
        }
        o
    };
    let result = |layer_id: String| Some(MadeFrames { symbol_id: symbol_id.clone(), instance_id: inst_id.clone(), layer_id, frames: made.len(), length });
    if !pixel {
        let mut all = rest;
        all.push(held_cel);
        super::sort_cels(&mut all);
        set_cels(d, at, Value::Array(all));
        return result(layer_id.to_string());
    }
    let keep_pixels = !rest.is_empty() || list(&layer, "slices").iter().next().is_some();
    if keep_pixels {
        set_cels(d, at, Value::Array(rest));
        let mut above = look(&["id", "kind", "pixelSize", "paletteLock", "slices", "cels"]);
        let above_id = uid("l");
        set_val(&mut above, "id", Value::String(above_id.clone()));
        set_val(&mut above, "name", Value::String(format!("{} symbol", s_or_empty(&layer, "name"))));
        set_val(&mut above, "kind", Value::String("vector".into()));
        set_val(&mut above, "cels", json!([held_cel]));
        if let Some(Value::Array(a)) = d.at(&crate::path!["layers"]) {
            a.insert(at + 1, above);
        }
        return result(above_id);
    }
    let mut vec_layer = look(&["pixelSize", "paletteLock", "slices"]);
    set_val(&mut vec_layer, "kind", Value::String("vector".into()));
    set_val(&mut vec_layer, "cels", json!([held_cel]));
    if let Some(slot) = d.at(&super::layer_path(at)) {
        *slot = vec_layer;
    }
    result(layer_id.to_string())
}

fn set_cels(d: &mut Draft, layer_index: usize, cels: Value) {
    d.set(&super::layer_path(layer_index), "cels", cels);
}

/// `wrapIfPlain`: a plain drawing of shapes gets wrapped into a symbol so it can move as one.
fn wrap_if_plain(d: &mut Draft, kinds: &ShapeKinds, drawing_id: &str, label: &str) {
    let Some(dr) = fl_format::packed::drawing_cloned(d.doc(), drawing_id) else { return };
    let shapes = list(&dr, "shapes");
    if s(&dr, "kind") != Some("vector") || shapes.is_empty() || shapes.iter().any(is_instance) {
        return;
    }
    let origin = crate::shape_geom::shapes_bounds(d.doc(), kinds, shapes).map_or((0.0, 0.0), |b| (b.x + b.w / 2.0, b.y + b.h / 2.0));
    let name = free_symbol_name(d.doc(), label);
    let ids: Vec<String> = shapes.iter().map(|sh| s_or_empty(sh, "id").to_string()).collect();
    make_symbol(d, drawing_id, &ids, origin, Some(&name));
}

// ---------------------------------------------------------------- in-betweens

/// What a tween is: in-betweens that move symbols, or a morph of the shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenKind {
    Classic,
    Shape,
}

/// The first thing new in-betweens get: gentle at both ends looks natural for most moves.
pub const DEFAULT_EASE: &str = "easeInOut";

/// What `make_tween` found out before it changed anything: the layer, the frame, and what is wanted of it.
#[derive(Clone, Debug)]
pub struct TweenPlan {
    pub layer_id: String,
    pub frame: f64,
    pub kind: TweenKind,
    pub camera: bool,
    pub pixel: bool,
    pub cel_id: String,
    /// The pixel key after this one that moves into this one (pixel art only).
    pub lift_next: Option<f64>,
    pub room: f64,
}

/// What `make_tween` did, for the screen to follow (where to go, what to select, what to say).
#[derive(Clone, Debug, PartialEq)]
pub struct TweenMade {
    pub end_frame: f64,
    /// The layer that holds the keys now (a pixel layer's art goes to a vector layer).
    pub layer_now: String,
    pub wrapped: bool,
    pub camera: bool,
    pub kind: TweenKind,
    /// The first symbol on the end key, to select.
    pub first_instance: Option<String>,
}

/// What the edit hints say (`EDIT_HINTS`).
pub const HINT_NO_LAYER: &str = "Add a layer first, then draw on it.";
pub const HINT_LOCKED: &str = "This layer is locked. Unlock it in the timeline to draw on it.";

/// The reading half of `makeTween`: the layer and key to work from, or the words for why not.
pub fn plan_tween(doc: &Value, active_layer: Option<&str>, ui_frame: f64, layer_id: Option<&str>, frame: Option<f64>, kind: TweenKind) -> Result<TweenPlan, String> {
    let layers = crate::doc::layers(doc);
    let layer = crate::doc::find_layer(doc, layer_id.or(active_layer)).or_else(|| layers.last());
    let f0 = frame.unwrap_or(ui_frame);
    let Some(layer) = layer else { return Err(HINT_NO_LAYER.into()) };
    if truthy(layer.get("locked")) {
        return Err(HINT_LOCKED.into());
    }
    let lk = s_or_empty(layer, "kind");
    let (camera, pixel) = (lk == "camera", lk == "pixel");
    if lk != "vector" && !camera && !pixel {
        return Err("In-betweens work on drawing layers.".into());
    }
    if pixel && kind == TweenKind::Shape {
        return Err("A morph reshapes outlines, which pixels do not have. Make in-betweens instead and the pixel art moves, turns and fades.".into());
    }
    let kind = if camera { TweenKind::Classic } else { kind };
    let Some(ci) = cel_at(layer, f0) else { return Err("Pick a frame with a drawing on it, then make in-betweens from there.".into()) };
    let cel = &list(layer, "cels")[ci];
    let d0 = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId"));
    let lid = id_of(layer).to_string();
    let vector_art = d0.as_deref().is_some_and(|d| s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty());
    if !camera && !vector_art && !(pixel && pixel_key_at(doc, &lid, f0)) {
        return Err("Draw something first: in-betweens move a drawing from one key to the next.".into());
    }
    // Pixel art with another drawing after it moves into that one: both become symbols on one layer.
    let end = f(cel, "start") + f(cel, "length");
    let after = if pixel { list(layer, "cels").iter().filter(|c| f(c, "start") >= end).min_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal)) } else { None };
    let lift_next = after.filter(|a| pixel_key_at(doc, &lid, f(a, "start"))).map(|a| f(a, "start"));
    let has_next = if pixel { lift_next.is_some() } else { next_key(layer, ci).is_some() || list(layer, "cels").iter().any(|c| f(c, "start") >= end) };
    // A lone one-frame drawing has no room to move: hold it for about a second first, so the tween just works.
    let room = if !has_next && f0 == f(cel, "start") && f(cel, "length") < 2.0 { 2f64.max(f(doc, "fps").min(48.0)) } else { 0.0 };
    Ok(TweenPlan { layer_id: lid, frame: f0, kind, camera, pixel, cel_id: id_of(cel).to_string(), lift_next, room })
}

/// The drawings of pixel keys a plan will lift, whose blocks the edit needs.
pub fn plan_pixel_drawings(doc: &Value, plan: &TweenPlan) -> Vec<String> {
    if !plan.pixel {
        return Vec::new();
    }
    [Some(plan.frame), plan.lift_next].into_iter().flatten().filter_map(|fr| drawing_at(doc, &plan.layer_id, fr)).collect()
}

/// The change half of `makeTween`: makes in-betweens from the key at the playhead to the next one. With no next key it makes one: at the
/// playhead if it's partway through a hold, else on the hold's last frame. Drawings with no symbol in them are made into one first
/// (in-betweens move symbols). Returns where the end key is, and what became of the layer.
pub fn make_tween_edit(d: &mut Draft, cx: &mut Cx, kinds: &ShapeKinds, blocks: &Blocks, p: &TweenPlan) -> Option<(f64, String, bool)> {
    let mut layer_now = p.layer_id.clone();
    let before_extra = if p.pixel { if p.lift_next.is_some() { 2 } else { 1 } } else { 0 };
    // Pixel art moves as a symbol, so the key becomes one first (on a vector layer in the same place).
    if p.pixel {
        let to_key = p.lift_next.and_then(|n| make_pixel_symbol(d, cx, blocks, &p.layer_id, n, None));
        let lifted = make_pixel_symbol(d, cx, blocks, &p.layer_id, p.frame, None)?;
        layer_now = lifted.layer_id.clone();
        if let Some(to) = to_key {
            // The end key's symbol goes onto the same layer, so the two keys can move into each other.
            let from = super::layer_index(d.doc(), &to.layer_id)?;
            let moved: Vec<Value> = list(&d.doc()["layers"][from], "cels").to_vec();
            let home = super::layer_index(d.doc(), &layer_now)?;
            if home != from {
                let mut cels: Vec<Value> = list(&d.doc()["layers"][home], "cels").to_vec();
                cels.extend(moved);
                sort_cels(&mut cels);
                set_cels(d, home, Value::Array(cels));
                if let Some(Value::Array(a)) = d.at(&crate::path!["layers"]) {
                    a.remove(from);
                }
            }
        }
    }
    let li = super::layer_index(d.doc(), &layer_now)?;
    let mut l = d.doc()["layers"][li].clone();
    let ai = if p.pixel { cel_at(&l, p.frame)? } else { list(&l, "cels").iter().position(|c| id_of(c) == p.cel_id)? };
    if p.room > 0.0 {
        let start = f(&list(&l, "cels")[ai], "start");
        set_num(&mut cels_mut(&mut l)[ai], "length", p.room);
        let want = start + p.room;
        if want > doc_length(d) {
            d.put_key(&[], "length", Some(num(want)));
        }
    }
    let symbols_now = |d: &Draft| d.doc().get("symbols").and_then(Value::as_object).map_or(0, |m| m.len());
    let before = symbols_now(d) as i64 - before_extra;
    let mut a = list(&l, "cels")[ai].clone();
    // A morph changes the shapes themselves, so they stay plain shapes.
    if p.kind == TweenKind::Classic {
        wrap_if_plain(d, kinds, s_or_empty(&a, "drawingId"), "Moving part");
    }
    let (a_start, a_len) = (f(&a, "start"), f(&a, "length"));
    // The key after this one, if it starts right where this one ends.
    let mut b: Option<Value> = list(&l, "cels").get(ai + 1).filter(|n| f(n, "start") == a_start + a_len).cloned();
    if b.is_none() {
        if let Some(after) = list(&l, "cels").iter().find(|c| f(c, "start") >= a_start + a_len).cloned() {
            // Close the gap so the two keys touch.
            set_num(&mut a, "length", f(&after, "start") - a_start);
            b = Some(after);
        } else {
            let at = if p.frame > a_start { p.frame } else { a_start + a_len - 1.0 };
            let end = a_start + a_len;
            let copy = clone_drawing(&fl_format::packed::drawing_cloned(d.doc(), s_or_empty(&a, "drawingId")).unwrap_or(Value::Null), &mut cx.copies);
            let copy_id = id_of(&copy).to_string();
            super::add_drawing(d, copy);
            set_num(&mut a, "length", at - a_start);
            let mut nb = json!({"id": uid("c"), "start": num(at), "length": num(end - at), "drawingId": copy_id});
            if let Some(o) = a.get("offset").filter(|o| truthy(Some(o))) {
                nb["offset"] = o.clone();
            }
            b = Some(nb);
        }
    }
    let mut b = b?;
    if s_or_empty(&b, "drawingId") == s_or_empty(&a, "drawingId") {
        // The same drawing on both keys can't be in two places: give the end key its own copy.
        let copy = clone_drawing(&fl_format::packed::drawing_cloned(d.doc(), s_or_empty(&b, "drawingId")).unwrap_or(Value::Null), &mut cx.copies);
        set_val(&mut b, "drawingId", Value::String(id_of(&copy).to_string()));
        super::add_drawing(d, copy);
    }
    if p.kind == TweenKind::Classic {
        wrap_if_plain(d, kinds, s_or_empty(&b, "drawingId"), "Moving part");
    }
    let wrapped = symbols_now(d) as i64 > before;
    let old = a.get("tween").cloned().filter(truthy_v);
    let mut tw = serde_json::Map::new();
    if p.kind == TweenKind::Shape {
        tw.insert("kind".into(), json!("shape"));
    }
    tw.insert("ease".into(), old.as_ref().and_then(|t| t.get("ease")).filter(|e| truthy(Some(e))).cloned().unwrap_or_else(|| json!(DEFAULT_EASE)));
    for k in ["slice", "spin", "facing", "path"] {
        if let Some(v) = old.as_ref().and_then(|t| t.get(k)).filter(|v| truthy(Some(v))) {
            tw.insert(k.into(), v.clone());
        }
    }
    if p.kind == TweenKind::Shape {
        if let Some(v) = old.as_ref().and_then(|t| t.get("hints")).filter(|v| truthy(Some(v))) {
            tw.insert("hints".into(), v.clone());
        }
    }
    set_val(&mut a, "tween", Value::Object(tw));
    let end_frame = f(&b, "start");
    // Put the keys back in the layer: this one changed, and the end key may be new.
    {
        let cels = cels_mut(&mut l);
        cels[ai] = a;
        match cels.iter().position(|c| id_of(c) == id_of(&b)) {
            Some(bi) => cels[bi] = b,
            None => cels.push(b),
        }
        sort_cels(cels);
    }
    if let Some(slot) = d.at(&super::layer_path(li)) {
        *slot = l;
    }
    Some((end_frame, layer_now, wrapped))
}

fn truthy_v(v: &Value) -> bool {
    truthy(Some(v))
}

/// `setTweenKind`: switches the in-betweens on the key at the playhead between moving symbols (`shape` false: the morph's kind and
/// hints go) and morphing shapes. The plain sentence when it can't: no in-betweens here, or a drawing with no symbol to move as one piece.
pub fn set_tween_kind_edit(d: &mut Draft, layer_id: &str, cel_id: &str, shape: bool) -> bool {
    let Some(li) = super::layer_index(d.doc(), layer_id) else { return false };
    let Some(ci) = list(&d.doc()["layers"][li], "cels").iter().position(|c| s(c, "id") == Some(cel_id)) else { return false };
    let path = crate::path!["layers", li, "cels", ci, "tween"];
    if d.get(&path).is_none_or(|t| !truthy_v(t)) {
        return false;
    }
    if shape {
        d.set(&path, "kind", json!("shape"))
    } else {
        let a = d.put_key(&path, "kind", None);
        let b = d.put_key(&path, "hints", None);
        a || b
    }
}

/// After the edit: the symbol on the end key, to select.
pub fn first_instance_at(doc: &Value, layer_id: &str, frame: f64) -> Option<String> {
    let l = crate::doc::find_layer(doc, Some(layer_id))?;
    let ci = cel_at(l, frame)?;
    let dr = fl_format::packed::drawing(doc, s_or_empty(&list(l, "cels")[ci], "drawingId"))?;
    let dr = &*dr;
    if s(dr, "kind") != Some("vector") {
        return None;
    }
    list(dr, "shapes").iter().find(|sh| is_instance(sh)).map(|sh| id_of(sh).to_string())
}
