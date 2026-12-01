//! The symbol and in-between actions that need no screen (`src/symbols/ops.ts`): remove in-betweens, change their easing, make a
//! symbol from the animation, open a symbol and back out of it, delete the unused ones. Each is one undo step with today's label and
//! the friendly sentence for why it can't; what the person should see afterwards (the playhead, the picked symbol) is set on the
//! store's own view state, as `make_tween` does.

use serde_json::{json, Value};

use super::ops::Ops;
use super::pixels::{trim, Block};
use super::symbols_make::{made_key, Blocks, MadeSymbol, TweenKind, HINT_LOCKED};
use super::*;
use crate::doc::{cel_at, find_layer, uid, BlobCopy};
use crate::draft::Draft;
use crate::jv::{f, has, list, s, s_or_empty};
use crate::shape_kinds::ShapeKinds;
use crate::store::UiPatch;
use crate::symbols::{all_layer_lists, free_symbol_name, is_instance, keys_in_span, new_instance, symbol_content, symbol_frame};

pub const NO_TWEEN_HERE: &str = "There are no in-betweens here to remove.";
pub const PICK_A_TWEEN: &str = "Pick a frame with in-betweens first.";
pub const SELECT_A_SYMBOL: &str = "Select a symbol on the canvas first (or double-click it).";
pub const SYMBOL_MISSING: &str = "That symbol is missing, so there's nothing to edit.";
pub const ALREADY_INSIDE: &str = "You're already inside that symbol.";
pub const NEEDS_DRAWING_LAYER: &str = "Pick a pixel or vector layer with some drawings on it first.";
pub const NOTHING_DRAWN: &str = "Draw something first, then make it into a symbol.";
pub const BONES_LAYER: &str = "A bones layer holds poses, not drawings, so it cannot become a symbol. Use a layer with drawings on it.";

/// What making a symbol from the animation did, for the screen to say.
#[derive(Clone, Debug, PartialEq)]
pub struct MadeFrames {
    pub symbol_id: String,
    pub instance_id: String,
    pub layer_id: String,
    pub frames: usize,
    pub length: f64,
}

/// `makeFramesSymbol`: the keys from `cel_ids` (or all of them) of a pixel or vector layer become one looping symbol, and one held key of
/// its instance takes their place. `origin` is the middle of everything drawn on those frames (a vector layer's; pixel art works it
/// out from the frames it takes). `blocks` holds the pixels of the pixel drawings that will be read.
pub fn make_frames_symbol(d: &mut Draft, cx: &mut Cx, blocks: &Blocks, layer_id: &str, cel_ids: Option<&[String]>, name: Option<&str>, origin: (f64, f64)) -> Option<MadeFrames> {
    let at = list(d.doc(), "layers").iter().position(|l| s(l, "id") == Some(layer_id))?;
    let layer = d.doc()["layers"][at].clone();
    let pixel = s(&layer, "kind") == Some("pixel");
    if !pixel && (s(&layer, "kind") != Some("vector") || has(&layer, "rig")) {
        return None;
    }
    let keys = keys_in_span(&layer, cel_ids);
    if keys.is_empty() {
        return None;
    }
    let first = f(&keys[0], "start");
    let end = keys.iter().map(|c| f(c, "start") + f(c, "length")).fold(f64::NEG_INFINITY, f64::max);
    let in_set: Vec<&str> = keys.iter().filter_map(|c| s(c, "id")).collect();
    // A drawing another key (anywhere) shows too is copied rather than moved.
    let mut elsewhere: Vec<String> = Vec::new();
    for lst in all_layer_lists(d.doc()) {
        for l in lst.iter() {
            for c in list(l, "cels") {
                if !in_set.contains(&s_or_empty(c, "id")) {
                    elsewhere.push(s_or_empty(c, "drawingId").to_string());
                }
            }
        }
    }
    let ps = if pixel { f(&layer, "pixelSize") } else { 1.0 };
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut inner: Vec<(String, Option<String>)> = Vec::new();
    for c in &keys {
        let did = s_or_empty(c, "drawingId").to_string();
        if inner.iter().any(|(k, _)| *k == did) {
            continue;
        }
        let dr = d.doc()["drawings"].get(&did).cloned();
        if pixel {
            let Some(dr) = dr.filter(|x| s(x, "kind") == Some("pixel") && f(x, "width") > 0.0 && f(x, "height") > 0.0) else {
                inner.push((did, None));
                continue;
            };
            let block = blocks.get(&did).cloned().unwrap_or_default();
            let t = if block.is_blank() { Block::default() } else { trim(&block.pixels, block.width, block.height, block.x, block.y) };
            if t.is_blank() {
                inner.push((did, None));
                continue;
            }
            x0 = x0.min(t.x as f64);
            y0 = y0.min(t.y as f64);
            x1 = x1.max((t.x + t.width as i64) as f64);
            y1 = y1.max((t.y + t.height as i64) as f64);
            let id = if elsewhere.contains(&did) { uid("p") } else { did.clone() };
            let key = made_key();
            cx.copies.push(BlobCopy::made(key.clone(), t.pixels.clone()));
            let mut nd = json!({"id": id, "kind": "pixel", "width": t.width, "height": t.height, "pixels": {"$blob": key}});
            if t.x != 0 {
                nd["x"] = json!(t.x);
            }
            if t.y != 0 {
                nd["y"] = json!(t.y);
            }
            d.put_key(&crate::path!["drawings"], &id, Some(nd));
            let _ = dr;
            inner.push((did, Some(id)));
            continue;
        }
        let Some(dr) = dr.filter(|x| s(x, "kind") == Some("vector")) else {
            inner.push((did, None));
            continue;
        };
        if elsewhere.contains(&did) {
            let copy_id = uid("v");
            let mut shapes = list(&dr, "shapes").to_vec();
            for sh in shapes.iter_mut() {
                let o = sh.get("origin").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| sh.get("id").cloned().unwrap_or(Value::Null));
                sh["origin"] = o;
                sh["id"] = Value::String(uid("s"));
            }
            d.put_key(&crate::path!["drawings"], &copy_id, Some(json!({"id": copy_id, "kind": "vector", "shapes": shapes})));
            inner.push((did, Some(copy_id)));
        } else {
            inner.push((did.clone(), Some(did)));
        }
    }
    let inner_of = |id: &str| inner.iter().find(|(k, _)| k == id).and_then(|(_, v)| v.clone());
    let made: Vec<&Value> = keys.iter().filter(|c| inner_of(s_or_empty(c, "drawingId")).is_some()).collect();
    if made.is_empty() || (pixel && !x0.is_finite()) {
        return None;
    }
    let origin = if pixel { ((x0 + x1) / 2.0 * ps, (y0 + y1) / 2.0 * ps) } else { origin };
    let cels: Vec<Value> = made
        .iter()
        .map(|c| {
            let next = keys.iter().find(|k| f(k, "start") == f(c, "start") + f(c, "length"));
            let mut cel = json!({"id": uid("c"), "start": f(c, "start") - first, "length": f(c, "length"), "drawingId": inner_of(s_or_empty(c, "drawingId")).unwrap()});
            if let (Some(tw), Some(nx)) = (c.get("tween").filter(|v| !v.is_null()), next) {
                if inner_of(s_or_empty(nx, "drawingId")).is_some() {
                    cel["tween"] = tw.clone();
                }
            }
            if has(c, "autoHold") && f(c, "start") + f(c, "length") < end {
                cel["autoHold"] = Value::Bool(true);
            }
            cel
        })
        .collect();
    let sym_layer = if pixel {
        let mut l = json!({"id": uid("l"), "name": "Layer 1", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": ps, "cels": cels});
        if has(&layer, "paletteLock") {
            l["paletteLock"] = Value::Bool(true);
        }
        l
    } else {
        json!({"id": uid("l"), "name": "Layer 1", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels})
    };
    let symbol_id = uid("y");
    let length = f64::max(1.0, end - first);
    let sym_name = name.map(str::to_string).unwrap_or_else(|| free_symbol_name(d.doc(), "Symbol"));
    if !d.doc().get("symbols").is_some_and(Value::is_object) {
        d.set(&[], "symbols", json!({}));
    }
    d.put_key(&crate::path!["symbols"], &symbol_id, Some(json!({"id": symbol_id, "name": sym_name, "layers": [sym_layer], "length": length, "origin": {"x": origin.0, "y": origin.1}})));
    let inst = new_instance(&symbol_id, origin);
    let inst_id = s_or_empty(&inst, "id").to_string();
    let held_id = uid("v");
    d.put_key(&crate::path!["drawings"], &held_id, Some(json!({"id": held_id, "kind": "vector", "shapes": [inst]})));
    let held_cel = json!({"id": uid("c"), "start": first, "length": length, "drawingId": held_id});
    let rest: Vec<Value> = list(&layer, "cels").iter().filter(|c| !in_set.contains(&s_or_empty(c, "id"))).cloned().collect();
    let frames = made.len();
    if !pixel {
        let mut cels = rest;
        cels.push(held_cel);
        cels.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
        d.set(&layer_path(at), "cels", Value::Array(cels));
        return Some(MadeFrames { symbol_id, instance_id: inst_id, layer_id: layer_id.to_string(), frames, length });
    }
    let keep_pixels = !rest.is_empty() || !list(&layer, "slices").is_empty();
    let look = |skip: &[&str]| -> Value {
        let mut o = layer.clone();
        for k in skip {
            if let Value::Object(m) = &mut o {
                m.shift_remove(*k);
            }
        }
        o
    };
    if keep_pixels {
        d.set(&layer_path(at), "cels", Value::Array(rest));
        let mut above = look(&["id", "kind", "pixelSize", "paletteLock", "slices", "cels"]);
        let above_id = uid("l");
        above["id"] = Value::String(above_id.clone());
        above["name"] = Value::String(format!("{} symbol", s_or_empty(&layer, "name")));
        above["kind"] = Value::String("vector".into());
        above["cels"] = json!([held_cel]);
        if let Some(Value::Array(a)) = d.at(&crate::path!["layers"]) {
            a.insert(at + 1, above);
        }
        return Some(MadeFrames { symbol_id, instance_id: inst_id, layer_id: above_id, frames, length });
    }
    let mut vec_layer = look(&["pixelSize", "paletteLock", "slices"]);
    vec_layer["kind"] = Value::String("vector".into());
    vec_layer["cels"] = json!([held_cel]);
    if let Some(slot) = d.at(&layer_path(at)) {
        *slot = vec_layer;
    }
    Some(MadeFrames { symbol_id, instance_id: inst_id, layer_id: layer_id.to_string(), frames, length })
}

/// The key whose in-betweens cover the playhead on the active layer (it may not have any yet): the layer id, the cel id, whether it
/// is tweened, and whether the layer is locked.
pub struct TweenKey {
    pub layer_id: String,
    pub cel_id: String,
    pub start: f64,
    pub tweened: bool,
    pub locked: bool,
}

/// `currentKey`'s drawing: the vector drawing on the active layer at the playhead, and whether the layer is locked.
pub fn current_vector_key(store: &crate::store::Store) -> Option<(String, bool)> {
    let (doc, ui) = (store.doc(), store.ui());
    let l = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last())?;
    let ci = cel_at(l, ui.frame)?;
    let id = s_or_empty(&list(l, "cels")[ci], "drawingId");
    doc["drawings"].get(id).filter(|d| s(d, "kind") == Some("vector")).map(|_| (id.to_string(), has(l, "locked")))
}

/// `selectedInstances`: the picked symbols on the active drawing, by id.
pub fn selected_instances(store: &crate::store::Store) -> Vec<String> {
    let Some((did, _)) = current_vector_key(store) else { return Vec::new() };
    let sel = &store.ui().selection;
    list(&store.doc()["drawings"][did.as_str()], "shapes").iter().filter(|x| is_instance(x) && sel.iter().any(|i| Some(i.as_str()) == s(x, "id"))).map(|x| s_or_empty(x, "id").to_string()).collect()
}

/// `framesWithArt`: how many of the keys in that span have something drawn (two or more is a real animation).
pub fn frames_with_art(store: &crate::store::Store, layer_id: &str, picked: Option<&[String]>) -> usize {
    let doc = store.doc();
    let Some(layer) = find_layer(doc, Some(layer_id)).filter(|l| matches!(s(l, "kind"), Some("pixel") | Some("vector"))) else { return 0 };
    keys_in_span(layer, picked)
        .iter()
        .filter(|c| {
            let Some(dr) = doc["drawings"].get(s_or_empty(c, "drawingId")) else { return false };
            match s(dr, "kind") {
                Some("pixel") => {
                    let b = super::pixels::block_of(dr, &store.blobs);
                    !b.is_blank() && !trim(&b.pixels, b.width, b.height, b.x, b.y).is_blank()
                }
                Some("vector") => crate::symbols::vector_has_art(dr),
                _ => false,
            }
        })
        .count()
}

impl<'a> Ops<'a> {
    /// `currentTweenKey`.
    pub fn current_tween_key(&self) -> Option<TweenKey> {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        let l = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last())?;
        let ci = cel_at(l, ui.frame)?;
        let c = &list(l, "cels")[ci];
        Some(TweenKey { layer_id: s_or_empty(l, "id").to_string(), cel_id: s_or_empty(c, "id").to_string(), start: f(c, "start"), tweened: c.get("tween").is_some_and(|t| !t.is_null()), locked: has(l, "locked") })
    }

    /// `plainKeyHere`: the key at the playhead holds plain shapes (no symbols), where moving and morphing both make sense.
    pub fn plain_key_here(&self) -> bool {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        let Some(l) = find_layer(doc, ui.active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("vector")) else { return false };
        let Some(ci) = cel_at(l, ui.frame) else { return false };
        let Some(d) = doc["drawings"].get(s_or_empty(&list(l, "cels")[ci], "drawingId")) else { return false };
        s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty() && !list(d, "shapes").iter().any(is_instance)
    }

    /// `removeTween`.
    pub fn remove_tween(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Result<(), String> {
        let (li, ci) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let id = layer_id.map(str::to_string).or_else(|| ui.active_layer_id.clone());
            let layers = list(doc, "layers");
            let li = layers.iter().position(|l| Some(s_or_empty(l, "id")) == id.as_deref()).ok_or(NO_TWEEN_HERE)?;
            let ci = cel_at(&layers[li], frame.unwrap_or(ui.frame)).ok_or(NO_TWEEN_HERE)?;
            if !list(&layers[li], "cels")[ci].get("tween").is_some_and(|t| !t.is_null()) {
                return Err(NO_TWEEN_HERE.into());
            }
            if has(&layers[li], "locked") {
                return Err(HINT_LOCKED.into());
            }
            (li, ci)
        };
        self.plain("Remove in-betweens", None, move |d, _| {
            d.put_key(&crate::path!["layers", li, "cels", ci], "tween", None);
        });
        Ok(())
    }

    /// `updateTween`: changes the in-betweens on the key at the playhead, making them first if there are none (`morph_if_plain` is the
    /// remembered answer to "move it or morph it" for a plain drawing).
    pub fn update_tween(&mut self, kinds: &ShapeKinds, label: &str, coalesce: Option<&str>, morph_if_plain: bool, change: impl FnOnce(&mut Value)) -> Result<(), String> {
        let k = self.current_tween_key().ok_or(PICK_A_TWEEN)?;
        if k.locked {
            return Err(HINT_LOCKED.into());
        }
        if !k.tweened {
            let kind = if self.plain_key_here() && morph_if_plain { TweenKind::Shape } else { TweenKind::Classic };
            if let Err(why) = self.make_tween(kinds, Some(&k.layer_id), Some(k.start), kind) {
                if !why.is_empty() {
                    return Err(why);
                }
            }
            self.store.set_ui(UiPatch { frame: Some(k.start), ..Default::default() });
        }
        let Some(again) = self.current_tween_key().filter(|a| a.tweened) else { return Ok(()) };
        let (li, ci) = {
            let layers = list(self.store.doc(), "layers");
            let li = layers.iter().position(|l| s(l, "id") == Some(again.layer_id.as_str())).ok_or(PICK_A_TWEEN)?;
            let ci = list(&layers[li], "cels").iter().position(|c| s(c, "id") == Some(again.cel_id.as_str())).ok_or(PICK_A_TWEEN)?;
            (li, ci)
        };
        self.plain(label, coalesce.map(str::to_string), move |d, _| {
            if let Some(t) = d.at(&crate::path!["layers", li, "cels", ci, "tween"]) {
                change(t);
            }
        });
        Ok(())
    }

    /// The selected symbols on the active drawing, by id.
    pub fn selected_instances(&self) -> Vec<String> {
        selected_instances(self.store)
    }

    /// `updateInstances`: changes the selected symbols (or the one with `id`) on the active drawing, as one undo step.
    pub fn update_instances(&mut self, label: &str, coalesce: Option<String>, id: Option<&str>, mut change: impl FnMut(&mut Value)) -> Result<(), String> {
        let ids: Vec<String> = match id {
            Some(i) => vec![i.to_string()],
            None => self.selected_instances(),
        };
        let Some((did, locked)) = current_vector_key(self.store).filter(|_| !ids.is_empty()) else { return Err("Select a symbol on the canvas first.".into()) };
        if locked {
            return Err(HINT_LOCKED.into());
        }
        let at: Vec<usize> = list(&self.store.doc()["drawings"][did.as_str()], "shapes").iter().enumerate().filter(|(_, x)| is_instance(x) && ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))).map(|(i, _)| i).collect();
        self.plain(label, coalesce, |d, _| {
            for i in at {
                if let Some(sh) = d.at(&crate::path!["drawings", did.as_str(), "shapes", i]) {
                    change(sh);
                }
            }
        });
        Ok(())
    }

    /// `wouldNestInItself`: putting this symbol here would put a symbol inside itself (it is open, or holds one that is).
    pub fn would_nest_in_itself(&self, symbol_id: &str) -> bool {
        let doc = self.store.doc();
        let open: Vec<&str> = list(doc, "editing").iter().filter_map(|fr| s(fr, "symbolId")).collect();
        if open.is_empty() {
            return false;
        }
        if open.contains(&symbol_id) {
            return true;
        }
        let mut inside = Vec::new();
        crate::symbols::symbols_inside(doc, symbol_id, &mut inside);
        inside.iter().any(|i| open.contains(&i.as_str()))
    }

    /// `swapSymbol`: another symbol in the selected symbols' place, keeping where they are.
    pub fn swap_symbol(&mut self, to: &str) -> Result<(), String> {
        let Some(name) = self.store.doc()["symbols"].get(to).filter(|d| !d.is_null()).map(|d| s_or_empty(d, "name").to_string()) else { return Ok(()) };
        if self.would_nest_in_itself(to) {
            return Err("A symbol can't go inside itself.".into());
        }
        self.update_instances(&format!("Swap to \"{name}\""), None, None, |sh| sh["symbolId"] = Value::String(to.to_string()))
    }

    /// `resetTransform`: the selected symbols back to their plain size and angle (where they are stays).
    pub fn reset_transform(&mut self) -> Result<(), String> {
        self.update_instances("Reset size and angle", None, None, |sh| {
            let t = &sh["transform"];
            let (x, y) = (t.get("x").and_then(Value::as_f64).unwrap_or(0.0), t.get("y").and_then(Value::as_f64).unwrap_or(0.0));
            sh["transform"] = crate::symbols::identity_transform(x, y);
        })
    }

    /// `setEase`: the easing of the in-betweens here, for the whole span.
    pub fn set_ease(&mut self, kinds: &ShapeKinds, ease: Value, morph_if_plain: bool, coalesce: Option<&str>) -> Result<(), String> {
        let label = format!("Easing: {}", crate::ease::ease_label(&ease));
        self.update_tween(kinds, &label, coalesce, morph_if_plain, move |t| {
            if let Value::Object(o) = t {
                o.insert("ease".into(), ease);
                // A picked easing is for the whole span, not for what was left of an older curve.
                o.shift_remove("slice");
            }
        })
    }

    /// `deleteUnused`: one symbol (only when nothing uses it) or, with no id, every unused one. Says how many went.
    pub fn delete_unused(&mut self, id: Option<&str>) -> usize {
        let mut n = 0;
        self.plain(if id.is_some() { "Delete symbol" } else { "Delete unused symbols" }, None, |d, _| n = crate::symbols::delete_unused_symbols(d.root(), id));
        n
    }

    /// `makeSymbolFromFrames`: the animation (or the picked keys) of a pixel or vector layer becomes one looping symbol.
    pub fn make_symbol_from_frames(&mut self, kinds: &ShapeKinds, layer_id: Option<&str>, cel_ids: Option<&[String]>, name: Option<&str>) -> Result<MadeFrames, String> {
        let (layer, origin, blocks) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let id = layer_id.or(ui.active_layer_id.as_deref());
            let layer = find_layer(doc, id).filter(|l| matches!(s(l, "kind"), Some("pixel") | Some("vector"))).ok_or(NEEDS_DRAWING_LAYER)?;
            if has(layer, "locked") {
                return Err(HINT_LOCKED.into());
            }
            let pixel = s(layer, "kind") == Some("pixel");
            if !pixel && has(layer, "rig") {
                return Err(BONES_LAYER.into());
            }
            let keys = keys_in_span(layer, cel_ids);
            let mut blocks = Blocks::new();
            let mut art = false;
            for c in &keys {
                let did = s_or_empty(c, "drawingId");
                let Some(dr) = doc["drawings"].get(did) else { continue };
                if pixel {
                    let b = super::pixels::block_of(dr, &self.store.blobs);
                    let has_art = !b.is_blank() && !trim(&b.pixels, b.width, b.height, b.x, b.y).is_blank();
                    art |= has_art;
                    blocks.insert(did.to_string(), b);
                } else {
                    art |= crate::symbols::vector_has_art(dr);
                }
            }
            if !art {
                return Err(NOTHING_DRAWN.into());
            }
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            if !pixel {
                for c in &keys {
                    let Some(dr) = doc["drawings"].get(s_or_empty(c, "drawingId")).filter(|d| s(d, "kind") == Some("vector")) else { continue };
                    if let Some(b) = crate::shape_geom::shapes_bounds(doc, kinds, list(dr, "shapes")) {
                        x0 = x0.min(b.x);
                        y0 = y0.min(b.y);
                        x1 = x1.max(b.x + b.w);
                        y1 = y1.max(b.y + b.h);
                    }
                }
            }
            let origin = if x0.is_finite() { ((x0 + x1) / 2.0, (y0 + y1) / 2.0) } else { (0.0, 0.0) };
            (s_or_empty(layer, "id").to_string(), origin, blocks)
        };
        let mut made = None;
        self.plain("Make a symbol from the animation", None, |d, cx| made = make_frames_symbol(d, cx, &blocks, &layer, cel_ids, name, origin));
        let m = made.ok_or(String::new())?;
        self.store.set_ui(UiPatch { active_layer_id: Some(Some(m.layer_id.clone())), selection: Some(vec![m.instance_id.clone()]), tool: Some("select".into()), ..Default::default() });
        Ok(m)
    }

    /// `makeSymbolFromPixels`: the pixel drawing at the playhead becomes a symbol; it sits on a vector layer now.
    pub fn make_symbol_from_pixels(&mut self, layer_id: Option<&str>, name: Option<&str>) -> Result<MadeSymbol, String> {
        let (layer, frame, blocks) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let layer = find_layer(doc, layer_id.or(ui.active_layer_id.as_deref())).filter(|l| s(l, "kind") == Some("pixel")).ok_or("Pick a pixel layer with a drawing on it first.")?;
            if has(layer, "locked") {
                return Err(HINT_LOCKED.into());
            }
            let lid = s_or_empty(layer, "id").to_string();
            if !super::symbols_make::pixel_key_at(doc, &lid, ui.frame) {
                return Err(NOTHING_DRAWN.into());
            }
            let mut blocks = Blocks::new();
            if let Some(did) = super::symbols_make::drawing_at(doc, &lid, ui.frame) {
                if let Some(dr) = doc["drawings"].get(&did) {
                    blocks.insert(did.clone(), super::pixels::block_of(dr, &self.store.blobs));
                }
            }
            (lid, ui.frame, blocks)
        };
        let mut made = None;
        self.plain("Make a symbol", None, |d, cx| made = super::symbols_make::make_pixel_symbol(d, cx, &blocks, &layer, frame, name));
        let m = made.ok_or(String::new())?;
        self.store.set_ui(UiPatch { active_layer_id: Some(Some(m.layer_id.clone())), selection: Some(vec![m.instance_id.clone()]), tool: Some("select".into()), ..Default::default() });
        Ok(m)
    }

    /// `open`: opens a symbol for editing in place (`at` is where it sits: the instance and its matrix, or just the identity).
    /// Says what to tell the person if the drawing sits off the stage.
    fn open_symbol(&mut self, kinds: &ShapeKinds, symbol_id: &str, instance_id: Option<&str>, matrix: [f64; 6], local_frame: f64) -> Result<Option<String>, String> {
        let (ui_frame, ui_layer, name) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            if list(doc, "editing").iter().any(|fr| s(fr, "symbolId") == Some(symbol_id)) {
                return Err(ALREADY_INSIDE.into());
            }
            (ui.frame, ui.active_layer_id.clone(), doc["symbols"].get(symbol_id).and_then(|d| s(d, "name")).unwrap_or("symbol").to_string())
        };
        let mut at = json!({"matrix": matrix, "frame": ui_frame, "activeLayerId": ui_layer});
        if let Some(i) = instance_id {
            at["instanceId"] = json!(i);
        }
        let mut ok = false;
        self.plain(&format!("Edit \"{name}\""), None, |d, _| ok = crate::symbols::enter_symbol(d.root(), symbol_id, &at));
        if !ok {
            return Ok(None);
        }
        let (frame, layer) = {
            let doc = self.store.doc();
            (local_frame.min(f(doc, "length") - 1.0), crate::doc::layers(doc).last().map(|l| s_or_empty(l, "id").to_string()))
        };
        self.store.set_ui(UiPatch { frame: Some(frame), active_layer_id: Some(layer), selection: Some(Vec::new()), playing: Some(false), ..Default::default() });
        // Inside a symbol you draw in its own space, which only shows where it overlaps the stage.
        let doc = self.store.doc();
        let off = crate::shape_geom::symbol_bounds(doc, kinds, symbol_id).is_some_and(|b| b.x + b.w < 0.0 || b.y + b.h < 0.0 || b.x > f(doc, "width") || b.y > f(doc, "height"));
        Ok(off.then(|| "This symbol's drawing sits off the stage, so it's out of sight while you draw inside it.".to_string()))
    }

    /// `editInstance`: opens the selected symbol (or the one with `id`) on the active drawing.
    pub fn edit_instance(&mut self, kinds: &ShapeKinds, id: Option<&str>) -> Result<Option<String>, String> {
        let (symbol_id, inst_id, matrix, local) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let layer = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last()).ok_or(SELECT_A_SYMBOL)?;
            let ci = cel_at(layer, ui.frame).ok_or(SELECT_A_SYMBOL)?;
            let cel = &list(layer, "cels")[ci];
            let dr = doc["drawings"].get(s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector")).ok_or(SELECT_A_SYMBOL)?;
            let instances: Vec<&Value> = list(dr, "shapes").iter().filter(|x| is_instance(x) && ui.selection.iter().any(|i| Some(i.as_str()) == s(x, "id"))).collect();
            let inst = match id {
                Some(i) => list(dr, "shapes").iter().find(|x| s(x, "id") == Some(i)).filter(|x| is_instance(x)),
                None => (instances.len() == 1).then(|| instances[0]),
            }
            .ok_or(SELECT_A_SYMBOL)?;
            let sym = s_or_empty(inst, "symbolId").to_string();
            let c = symbol_content(doc, &sym).ok_or(SYMBOL_MISSING)?;
            let origin = crate::symbols::origin_of(c.def);
            // Where it actually is on this frame, tweens included, so the surroundings line up.
            let now = crate::pose::instance_at(doc, layer, ui.frame, s_or_empty(inst, "id")).unwrap_or_else(|| inst.clone());
            let local = symbol_frame(inst, ui.frame - f(cel, "start"), c.length);
            (sym, s_or_empty(inst, "id").to_string(), crate::symbols::transform_matrix(&now["transform"], origin), local)
        };
        self.open_symbol(kinds, &symbol_id, Some(&inst_id), matrix, local)
    }

    /// `editSymbol`: opens a symbol by itself (from the Library).
    pub fn edit_symbol(&mut self, kinds: &ShapeKinds, id: &str) -> Result<Option<String>, String> {
        if !self.store.doc()["symbols"].get(id).is_some_and(|d| !d.is_null()) {
            return Err(SYMBOL_MISSING.into());
        }
        self.open_symbol(kinds, id, None, crate::symbols::IDENTITY_MAT, 0.0)
    }

    /// `leaveSymbol`: back out one level (or `levels`, or all the way with `f64::INFINITY`).
    pub fn leave_symbol(&mut self, levels: f64) {
        let mut i = 0.0;
        while i < levels {
            let outer = {
                let doc = self.store.doc();
                let editing = list(doc, "editing");
                if editing.is_empty() {
                    break;
                }
                if editing.len() > 1 { doc["symbols"].get(s_or_empty(&editing[editing.len() - 2], "symbolId")).and_then(|d| s(d, "name")).unwrap_or("symbol").to_string() } else { "scene".to_string() }
            };
            let mut back: Option<Value> = None;
            self.plain(&format!("Back to {outer}"), None, |d, _| back = crate::symbols::exit_symbol(d.root()));
            if let Some(b) = back {
                self.store.set_ui(UiPatch {
                    frame: Some(f(&b, "frame")),
                    active_layer_id: Some(s(&b, "activeLayerId").map(str::to_string)),
                    selection: Some(s(&b, "instanceId").map(|i| vec![i.to_string()]).unwrap_or_default()),
                    playing: Some(false),
                    ..Default::default()
                });
            }
            i += 1.0;
        }
    }
}
