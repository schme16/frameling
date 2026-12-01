//! Variations: making, detaching, resetting and changing one (`src/artboards/variations.ts`: `makeVariation`, `detachVariation`,
//! `resetVariation`, `changeVariation`). The settler and the guard are in `crate::variations`; a closed variation's content is
//! worked out by `fl_format::variations::resolve_content`, and what a change made to it by `crate::variations::diff_closed`.

use std::collections::{HashMap, HashSet};

use fl_format::load::js::Obj;
use fl_format::load::Blobs;
use fl_format::variations::{alias_id, resolve_content};
use serde_json::{Map, Value};

use super::*;
use crate::doc::BlobCopy;

fn obj_of(v: Option<&Value>) -> Obj {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// `sourceOf`: the original a variation follows.
pub fn source_of(doc: &Value, a: &Value) -> Option<Value> {
    let of = s(a, "variationOf").filter(|v| !v.is_empty())?;
    artboards_of(doc).iter().find(|b| s_or_empty(b, "id") == of && !has(b, "variationOf")).cloned()
}

/// `isVariation`.
pub fn is_variation(a: &Value) -> bool {
    has(a, "variationOf")
}

/// `variationsOf`: the variations of an artboard, in list order.
pub fn variations_of(doc: &Value, id: &str) -> Vec<Value> {
    artboards_of(doc).iter().filter(|a| s(a, "variationOf") == Some(id)).cloned().collect()
}

/// `familyOf`: an artboard with the variations that follow it (or the original and all its variations, for a variation).
pub fn family_of(doc: &Value, id: &str) -> Vec<Value> {
    let Some(a) = find_artboard(doc, id) else { return vec![] };
    let root = if has(&a, "variationOf") { source_of(doc, &a) } else { Some(a.clone()) };
    let Some(root) = root else { return vec![a] };
    let rid = s_or_empty(&root, "id").to_string();
    let mut out = vec![root];
    out.extend(variations_of(doc, &rid));
    out
}

/// `variationName`: "Hero, variation 2": a name not used yet.
pub fn variation_name(doc: &Value, of: &str) -> String {
    let names: HashSet<String> = artboards_of(doc).iter().map(|a| s_or_empty(a, "name").to_lowercase()).collect();
    let mut k = 1;
    loop {
        let n = format!("{of}, variation {k}");
        if !names.contains(&n.to_lowercase()) {
            return n;
        }
        k += 1;
    }
}

/// An original's content (open or not).
fn base_of(doc: &Value, root: &Value) -> Option<Value> {
    match root.get("content").filter(|c| truthy(Some(c))) {
        Some(c) => Some(c.clone()),
        None => Some(take_content(doc)),
    }
}

/// Where a copy of an artboard goes: beside it when there's room, else after everything.
fn spot_beside(d: &Value, src: &Value, w: f64, h: f64) -> (f64, f64) {
    let (sx, sy) = (f(src, "x"), f(src, "y"));
    let right = sx + w + gap_for(w);
    let sid = s_or_empty(src, "id");
    let clash = boxes(d).iter().any(|b| b.id != sid && right < b.x + b.w && right + w > b.x && sy < b.y + b.h && sy + h > b.y);
    if !clash { (right, sy) } else { next_spot(d, w) }
}

/// A copy of a variation's overrides for another variation of the same original, with its own drawings.
fn clone_overrides(d: &mut Value, from: &Value, to: &str, copies: &mut Vec<BlobCopy>) -> Value {
    let mut ov = from.get("overrides").cloned().filter(|o| o.is_object()).unwrap_or_else(|| Value::Object(Map::new()));
    let fid = s_or_empty(from, "id").to_string();
    if let Some(Value::Object(ds)) = ov.get("drawings").cloned() {
        for (orig, o) in ds {
            let src = d.get("drawings").and_then(|x| x.get(alias_id(&orig, &fid))).cloned();
            if has(&o, "replaced") {
                if let Some(src) = src {
                    let na = alias_id(&orig, to);
                    let c = copy_drawing_as(&src, &na, copies);
                    if let Some(Value::Object(dr)) = d.get_mut("drawings") {
                        dr.insert(na, c);
                    }
                }
            }
        }
    }
    // Drawings the variation drew itself get copies, so editing one never changes the other.
    let root = source_of(d, from);
    let mut base_use: HashSet<String> = HashSet::new();
    if let Some(b) = root.and_then(|r| base_of(d, &r)) {
        for l in list(&b, "layers") {
            for c in list(l, "cels") {
                base_use.insert(s_or_empty(c, "drawingId").to_string());
            }
        }
    }
    let mut remap: HashMap<String, String> = HashMap::new();
    let mut own = |id: &str, d: &mut Value, copies: &mut Vec<BlobCopy>| -> String {
        let Some(src) = d.get("drawings").and_then(|x| x.get(id)).cloned() else { return id.to_string() };
        if base_use.contains(id) {
            return id.to_string();
        }
        if let Some(n) = remap.get(id) {
            return n.clone();
        }
        let prefix = s_or_empty(&src, "id").chars().next().map(String::from).unwrap_or_else(|| "v".into());
        let n = uid(&prefix);
        remap.insert(id.to_string(), n.clone());
        let c = copy_drawing_as(&src, &n, copies);
        if let Some(Value::Object(dr)) = d.get_mut("drawings") {
            dr.insert(n.clone(), c);
        }
        n
    };
    let fix_cels = |cels: &mut Value, d: &mut Value, copies: &mut Vec<BlobCopy>, own: &mut dyn FnMut(&str, &mut Value, &mut Vec<BlobCopy>) -> String| {
        if let Value::Array(cs) = cels {
            for c in cs.iter_mut() {
                let n = own(s_or_empty(c, "drawingId"), d, copies);
                set_key(c, "drawingId", Value::String(n));
            }
        }
    };
    if let Some(Value::Array(added)) = ov.pointer_mut("/layers/added") {
        for l in added.iter_mut() {
            if let Some(cels) = l.get_mut("cels") {
                fix_cels(cels, d, copies, &mut own);
            }
        }
    }
    if let Some(Value::Object(items)) = ov.pointer_mut("/layers/items") {
        for (_, it) in items.iter_mut() {
            if let Some(Value::Array(added)) = it.pointer_mut("/sub/added") {
                for c in added.iter_mut() {
                    let n = own(s_or_empty(c, "drawingId"), d, copies);
                    set_key(c, "drawingId", Value::String(n));
                }
            }
            if let Some(Value::Object(xs)) = it.pointer_mut("/sub/items") {
                for (_, x) in xs.iter_mut() {
                    if let Some(v) = x.pointer("/patch/set/drawingId").and_then(Value::as_str).map(str::to_string) {
                        let n = own(&v, d, copies);
                        if let Some(sv) = x.pointer_mut("/patch/set") {
                            set_key(sv, "drawingId", Value::String(n));
                        }
                    }
                }
            }
        }
    }
    ov
}

/// `makeVariation`: adds a variation of an artboard (of the original, when given a variation: the new one starts with the same
/// changes). It is placed beside the one it came from and not opened. Returns its id.
pub fn make_variation(d: &mut Value, from: &str, name: Option<&str>, copies: &mut Vec<BlobCopy>) -> Option<String> {
    // Variations lean on each board having layers of its own, so they are off while the boards share one stack.
    if !list(d, "editing").is_empty() || has(d, "sharedLayers") {
        return None;
    }
    ensure_artboards(d);
    let src = find_artboard(d, from)?;
    let root = if has(&src, "variationOf") { source_of(d, &src) } else { Some(src.clone()) }?;
    let base = base_of(d, &root)?;
    let id = uid("ab");
    let ov = if has(&src, "variationOf") { clone_overrides(d, &src, &id, copies) } else { Value::Object(Map::new()) };
    let size = src.get("content").filter(|c| truthy(Some(c))).cloned().unwrap_or_else(|| take_content(d));
    let at = spot_beside(d, &src, f(&size, "width"), f(&size, "height"));
    let rname = s_or_empty(&root, "name").to_string();
    let nm = name.map(str::to_string).unwrap_or_else(|| variation_name(d, &rname));
    let mut art = Map::new();
    art.insert("id".into(), Value::String(id.clone()));
    art.insert("name".into(), Value::String(nm));
    art.insert("x".into(), num(at.0));
    art.insert("y".into(), num(at.1));
    art.insert("variationOf".into(), Value::String(s_or_empty(&root, "id").to_string()));
    art.insert("overrides".into(), ov.clone());
    // After the last of its family, so the variations stay in the order they were made.
    let rid = s_or_empty(&root, "id").to_string();
    let l = list(d, "artboards");
    let mut last = l.iter().position(|a| s_or_empty(a, "id") == from).unwrap_or(0);
    for (k, a) in l.iter().enumerate() {
        if s(a, "variationOf") == Some(rid.as_str()) && k > last {
            last = k;
        }
    }
    let drawings = obj_of(d.get("drawings"));
    let mut scratch = Blobs::default();
    let (content, made) = resolve_content(&obj_of(Some(&base)), &drawings, &obj_of(Some(&ov)), &id, &drawings, &mut scratch);
    art.insert("content".into(), Value::Object(content));
    boards_mut(d).insert(last + 1, Value::Object(art));
    if let Some(Value::Object(ds)) = d.get_mut("drawings") {
        for (k, v) in made {
            ds.insert(k, v);
        }
    }
    Some(id)
}

/// `detachVariation`: makes a variation a plain artboard: it keeps what it shows now and stops following its original.
pub fn detach_variation(d: &mut Value, vid: &str) -> bool {
    let Some(i) = idx_of(d, vid).filter(|i| has(&list(d, "artboards")[*i], "variationOf")) else { return false };
    let a = &mut boards_mut(d)[i];
    del_key(a, "variationOf");
    del_key(a, "overrides");
    true
}

/// `resetVariation`: back to the original: every change this variation made is dropped. Done on a closed variation (the panel opens
/// the original first when the variation is the open one, and comes back).
pub fn reset_variation(d: &mut Value, vid: &str) -> bool {
    let Some(a) = find_artboard(d, vid).filter(|a| has(a, "variationOf")) else { return false };
    if !has(&a, "content") {
        return false;
    }
    let Some(src) = source_of(d, &a) else { return false };
    let Some(base) = base_of(d, &src) else { return false };
    let drawings = obj_of(d.get("drawings"));
    let replaced: Vec<String> = a.get("overrides").and_then(|o| o.get("drawings")).and_then(Value::as_object).map(|m| m.iter().filter(|(_, o)| has(o, "replaced")).map(|(k, _)| alias_id(k, vid)).collect()).unwrap_or_default();
    let mut scratch = Blobs::default();
    let (content, made) = resolve_content(&obj_of(Some(&base)), &drawings, &Obj::new(), vid, &drawings, &mut scratch);
    let i = idx_of(d, vid).unwrap();
    let t = &mut boards_mut(d)[i];
    set_key(t, "overrides", Value::Object(Map::new()));
    set_key(t, "content", Value::Object(content));
    // Copies a closed variation no longer needs.
    let mut drop: Vec<String> = replaced;
    if let Some(Value::Object(ds)) = d.get("drawings") {
        for k in ds.keys() {
            if let Some((_, v)) = fl_format::variations::split_alias(k) {
                if v == vid {
                    drop.push(k.clone());
                }
            }
        }
    }
    if let Some(Value::Object(ds)) = d.get_mut("drawings") {
        for k in drop {
            ds.shift_remove(&k);
        }
        for (k, v) in made {
            ds.insert(k, v);
        }
    }
    true
}

/// `changeVariation`: changes a variation's content (open or not) by returning the content it should have: the overrides are worked
/// out from the result. For things that edit a set-aside variation directly, such as its background.
pub fn change_variation(d: &mut Value, vid: &str, change: &dyn Fn(&Value) -> Value) -> bool {
    let Some(a) = find_artboard(d, vid).filter(|a| has(a, "variationOf")) else { return false };
    let Some(src) = source_of(d, &a) else { return false };
    let Some(base) = base_of(d, &src) else { return false };
    if !has(&a, "content") {
        // The open one: the settler works the overrides out from what is on the stage.
        let next = change(&take_content(d));
        put_content(d, &next);
        return true;
    }
    let cur = a["content"].clone();
    let next = change(&cur);
    let drawings = obj_of(d.get("drawings"));
    let ov = crate::variations::diff_closed(&obj_of(Some(&base)), &drawings, &obj_of(Some(&next)), vid);
    let mut scratch = Blobs::default();
    let (content, made) = resolve_content(&obj_of(Some(&base)), &drawings, &ov, vid, &drawings, &mut scratch);
    let i = idx_of(d, vid).unwrap();
    let t = &mut boards_mut(d)[i];
    set_key(t, "overrides", Value::Object(ov));
    set_key(t, "content", Value::Object(content));
    if let Some(Value::Object(ds)) = d.get_mut("drawings") {
        for (k, v) in made {
            ds.insert(k, v);
        }
    }
    true
}
