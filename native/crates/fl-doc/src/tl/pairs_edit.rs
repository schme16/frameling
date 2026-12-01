//! The editing half of `src/core/pairs.ts`: joining and splitting a vector layer and a pixel layer, keeping the two halves side
//! by side. (Reading a pair is `settle::pairs::pair_of`.)

use serde_json::Value;

use super::*;
use crate::draft::Draft;
use crate::jv::s;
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
