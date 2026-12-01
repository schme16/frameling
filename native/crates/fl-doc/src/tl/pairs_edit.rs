//! The editing half of `src/core/pairs.ts`: joining and splitting a vector layer and a pixel layer, keeping the two halves side
//! by side. (Reading a pair is `settle::pairs::pair_of`.)

use serde_json::Value;

use super::*;
use crate::doc::{new_drawing_for, new_pixel_layer, new_vector_layer, uid};
use crate::draft::Draft;
use crate::jv::{f, has, list, s, s_or_empty};
use crate::path;
use crate::settle::pairs::pair_of;

/// Which side of the moved layer its other half is put on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
}

fn is_draw_kind(l: &Value) -> bool {
    matches!(s(l, "kind"), Some("vector") | Some("pixel"))
}

/// `sitTogether`: true when the two halves sit side by side in the layer list and in the same folder, so they can be one row.
pub fn sit_together(layers: &[Value], a: &Value, b: &Value) -> bool {
    if s(a, "folder") != s(b, "folder") {
        return false;
    }
    let i = layers.iter().position(|l| id_of(l) == id_of(a));
    let j = layers.iter().position(|l| id_of(l) == id_of(b));
    matches!((i, j), (Some(i), Some(j)) if i.abs_diff(j) == 1)
}

/// `halfTogether`: the other half when the two sit side by side in one folder (so they move, hide and show as one row).
pub fn half_together<'a>(layers: &'a [Value], layer: &Value) -> Option<&'a Value> {
    let o = pair_of(layers, layer)?;
    sit_together(layers, layer, o).then_some(o)
}

/// `topAndBottom`: the half that shows on top (the later one in the list), and the one under it.
pub fn top_and_bottom<'a>(layers: &[Value], a: &'a Value, b: &'a Value) -> (&'a Value, &'a Value) {
    let ia = layers.iter().position(|l| id_of(l) == id_of(a)).map(|i| i as i64).unwrap_or(-1);
    let ib = layers.iter().position(|l| id_of(l) == id_of(b)).map(|i| i as i64).unwrap_or(-1);
    if ia > ib { (a, b) } else { (b, a) }
}

/// `linkPair`: joins two layers as a pair. Refuses two of one kind.
pub fn link_pair(d: &mut Draft, a: &str, b: &str) -> bool {
    let layers = crate::doc::layers(d.doc());
    let (Some(la), Some(lb)) = (layers.iter().find(|l| id_of(l) == a), layers.iter().find(|l| id_of(l) == b)) else { return false };
    if a == b || !is_draw_kind(la) || !is_draw_kind(lb) || s(la, "kind") == s(lb, "kind") {
        return false;
    }
    with_layer(d, a, |l| set_val(l, "pair", Value::String(b.to_string())));
    with_layer(d, b, |l| set_val(l, "pair", Value::String(a.to_string())));
    true
}

/// `unlinkPair`: makes a layer on its own again, and its other half with it.
pub fn unlink_pair(d: &mut Draft, id: &str) -> bool {
    let layers = crate::doc::layers(d.doc());
    let Some(l) = layers.iter().find(|l| id_of(l) == id) else { return false };
    let Some(other) = s(l, "pair").filter(|p| !p.is_empty()).map(str::to_string) else { return false };
    let back = layers.iter().find(|x| id_of(x) == other).is_some_and(|o| s(o, "pair") == Some(id));
    with_layer(d, id, |l| del(l, "pair"));
    if back {
        with_layer(d, &other, |o| del(o, "pair"));
    }
    true
}

/// `gatherHalf`: after one half of a pair moved, brings the other half back next to it: just under it or just over it. It joins
/// the same folder.
pub fn gather_half(d: &mut Draft, moved_id: &str, other_id: &str, side: Side) {
    let layers = crate::doc::layers(d.doc());
    if !layers.iter().any(|l| id_of(l) == other_id) || !layers.iter().any(|l| id_of(l) == moved_id) {
        return;
    }
    let Some(Value::Array(a)) = d.at(&path!["layers"]) else { return };
    let from = a.iter().position(|l| id_of(l) == other_id).unwrap();
    let mut other = a.remove(from);
    if moved_id == other_id {
        // Taken out, it is not there to put anything next to: `indexOf` says -1, and `splice` counts that from the end.
        let at = if side == Side::Below { a.len().saturating_sub(1) } else { 0 };
        a.insert(at, other);
        return;
    }
    let at = a.iter().position(|l| id_of(l) == moved_id).unwrap();
    let folder = s(&a[at], "folder").filter(|f| !f.is_empty()).map(str::to_string);
    match folder {
        Some(f) => set_val(&mut other, "folder", Value::String(f)),
        None => del(&mut other, "folder"),
    }
    a.insert(if side == Side::Below { at } else { at + 1 }, other);
}

/// `siblingName`: the name a layer's other half is given: "Ink" becomes "Ink (pixels)" or "Ink (vectors)".
pub fn sibling_name(name: &str, kind: &str) -> String {
    let re = regex::Regex::new(r"(?i)\s*\((pixels|vectors)\)\s*$").unwrap();
    let stripped = re.replace(name, "");
    let base = fl_format::load::js::trim(&stripped);
    let base = if base.is_empty() { "Layer" } else { base };
    format!("{base} ({})", if kind == "pixel" { "pixels" } else { "vectors" })
}

/// `whyNoHalf`: why a layer cannot be given another half, or None when it can.
pub fn why_no_half(layer: Option<&Value>) -> Option<&'static str> {
    let Some(layer) = layer else { return Some("There is no layer to pair with.") };
    if !is_draw_kind(layer) {
        return Some("Only a vector layer and a pixel layer can be a pair.");
    }
    if s(layer, "kind") == Some("vector") && has(layer, "rig") {
        return Some("This layer holds a skeleton, so it cannot take a pixel layer beside it.");
    }
    if has(layer, "mask") {
        return Some("This layer is a mask, so it cannot take another layer beside it. Pick the layer you want to draw on.");
    }
    if has(layer, "bind") {
        return Some("This layer is attached to a bone, and a new layer beside it would not move with the bone. Add the layer yourself and attach it too.");
    }
    None
}

/// `makeHalf`: makes the other half of a layer: a layer of `kind` just above it, in the same folder, named after it, with the same keys
/// (blank). The two are joined as a pair. Returns the new layer's id, or None when the layer cannot have one.
pub fn make_half(d: &mut Draft, cx: &mut Cx, layer_id: &str, kind: &str, pixel_size: f64) -> Option<String> {
    let i = super::layer_index(d.doc(), layer_id)?;
    let src = d.doc()["layers"][i].clone();
    if s(&src, "kind") == Some(kind) || why_no_half(Some(&src)).is_some() {
        return None;
    }
    let name = sibling_name(s_or_empty(&src, "name"), kind);
    let mut half = if kind == "pixel" { new_pixel_layer(&name, pixel_size) } else { new_vector_layer(&name) };
    if f(&src, "opacity") != 1.0 {
        set_val(&mut half, "opacity", src["opacity"].clone());
    }
    for key in ["blend", "label", "folder", "depth"] {
        if crate::jv::truthy(src.get(key)) {
            set_val(&mut half, key, src[key].clone());
        }
    }
    if src.get("onion") == Some(&Value::Bool(false)) {
        set_val(&mut half, "onion", Value::Bool(false));
    }
    if crate::jv::truthy(src.get("reference")) {
        set_val(&mut half, "reference", Value::Bool(true));
    }
    let mut made: Vec<(String, String)> = Vec::new();
    let mut cels: Vec<Value> = Vec::new();
    for c in list(&src, "cels") {
        let from = s_or_empty(c, "drawingId").to_string();
        let drawing = match made.iter().find(|(k, _)| *k == from) {
            Some((_, v)) => v.clone(),
            None => {
                let blank = new_drawing_for(d.doc(), &half, &mut cx.copies);
                let id = id_of(&blank).to_string();
                super::add_drawing(d, blank);
                made.push((from, id.clone()));
                id
            }
        };
        let mut cel = serde_json::json!({"id": uid("c"), "start": c["start"], "length": c["length"], "drawingId": drawing});
        if crate::jv::truthy(c.get("autoHold")) {
            set_val(&mut cel, "autoHold", Value::Bool(true));
        }
        if crate::jv::truthy(c.get("offset")) {
            set_val(&mut cel, "offset", c["offset"].clone());
        }
        cels.push(cel);
    }
    set_val(&mut half, "cels", Value::Array(cels));
    let half_id = id_of(&half).to_string();
    if let Some(Value::Array(a)) = d.at(&crate::path!["layers"]) {
        a.insert(i + 1, half);
    }
    link_pair(d, layer_id, &half_id);
    Some(half_id)
}
