//! Variations: making, detaching, resetting and changing one (`src/artboards/variations.ts`: `makeVariation`, `detachVariation`,
//! `resetVariation`, `changeVariation`). The settler and the guard are in `crate::variations`; a closed variation's content is
//! worked out by `fl_format::variations::resolve_content`, and what a change made to it by `crate::variations::diff_closed`.

use std::collections::{HashMap, HashSet};

use fl_format::load::js::Obj;
use fl_format::load::Blobs;
use fl_format::variations::{alias_id, resolve_content};
use serde_json::{json, Map, Value};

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
            let src = fl_format::packed::drawing_cloned(d, &alias_id(&orig, &fid));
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
        let Some(src) = fl_format::packed::drawing_cloned(d, id) else { return id.to_string() };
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
    // A variation works from its original's drawings as they are: every one is opened first.
    fl_format::packed::unpack_all(d);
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
    // A variation works from its original's drawings as they are: every one is opened first.
    fl_format::packed::unpack_all(d);
    let Some(i) = idx_of(d, vid).filter(|i| has(&list(d, "artboards")[*i], "variationOf")) else { return false };
    let a = &mut boards_mut(d)[i];
    del_key(a, "variationOf");
    del_key(a, "overrides");
    true
}

/// `resetVariation`: back to the original: every change this variation made is dropped. Done on a closed variation (the panel opens
/// the original first when the variation is the open one, and comes back).
pub fn reset_variation(d: &mut Value, vid: &str) -> bool {
    // A variation works from its original's drawings as they are: every one is opened first.
    fl_format::packed::unpack_all(d);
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
    // A variation works from its original's drawings as they are: every one is opened first.
    fl_format::packed::unpack_all(d);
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

// ---------------------------------------------------------------- sizing a variation

/// The id of the layer a variation makes to frame a different size when its original has no camera (`framingLayerId`).
pub fn framing_layer_id(vid: &str) -> String {
    format!("frame-{vid}")
}

/// `setVariationSize`: gives a variation another size, and frames the original's picture in it with a camera layer made for the purpose.
/// `Fill` covers the new picture and crops what hangs over; `Bars` shows the whole original. The original's own size takes the framing
/// back off. Ok(false) when it isn't a variation. The error is a plain sentence: a variation of an original that has a camera of its own
/// frames by zooming each of the camera's keys, which the native app does not do yet.
pub fn set_variation_size(d: &mut Value, vid: &str, w: f64, h: f64, mode: super::fit::FitMode) -> Result<bool, String> {
    // A variation works from its original's drawings as they are: every one is opened first.
    fl_format::packed::unpack_all(d);
    let Some(a) = find_artboard(d, vid).filter(|a| has(a, "variationOf")) else { return Ok(false) };
    let Some(src) = source_of(d, &a) else { return Ok(false) };
    let Some(base) = base_of(d, &src) else { return Ok(false) };
    let (nw, nh) = (w.round().max(1.0), h.round().max(1.0));
    let (bw, bh) = (f(&base, "width"), f(&base, "height"));
    let same = nw == bw && nh == bh;
    if !same && list(&base, "layers").iter().any(|l| s(l, "kind") == Some("camera") && has(l, "visible")) {
        return Err("This animation has a camera of its own, so cutting a variation to another size needs each of the camera's keys zoomed. That comes later in the native app. The speed and the background work now.".to_string());
    }
    let k = if same { 1.0 } else { super::fit::fit_placement(bw, bh, nw, nh, mode).k };
    let fid = framing_layer_id(vid);
    let cur = if has(&a, "content") { a["content"].clone() } else { take_content(d) };
    let old_drawing = list(&cur, "layers").iter().find(|l| s(l, "id") == Some(fid.as_str())).and_then(|l| list(l, "cels").first().cloned()).and_then(|c| s(&c, "drawingId").map(String::from));
    // A closed variation is worked on with a drawing of its own for every key, so the framing's key is the variation's own copy of it.
    let closed = has(&a, "content");
    let drawing_id = match old_drawing {
        Some(o) if closed && fl_format::packed::drawing(d, &o).is_some() && fl_format::variations::split_alias(&o).map(|x| x.1) != Some(vid) => alias_id(&o, vid),
        Some(o) => o,
        None => crate::doc::uid("v"),
    };
    let length = f(&cur, "length").max(1.0);
    if !same {
        // The camera key the framing is made of lives in the document's drawings under its own id. Today's writes it the first time, and after
        // that only when it is the variation's own copy of another drawing and has changed; kept so both apps agree (a variation framed again
        // on the open stage keeps the zoom it was first given).
        let cam = json!({"id": drawing_id, "kind": "camera", "view": {"x": bw / 2.0, "y": bh / 2.0, "zoom": k, "rotation": 0}});
        if let Some(Value::Object(ds)) = d.as_object_mut().map(|o| o.entry("drawings").or_insert_with(|| json!({}))) {
            if !ds.contains_key(&drawing_id) {
                ds.insert(drawing_id.clone(), cam);
            } else if let Some((orig, _)) = fl_format::variations::split_alias(&drawing_id).filter(|x| x.1 == vid) {
                if ds.get(orig).map(|o| &o["view"]) != Some(&cam["view"]) {
                    ds.insert(drawing_id.clone(), cam);
                }
            }
        }
    }
    let (did, fid2) = (drawing_id.clone(), fid.clone());
    let change = move |c: &Value| -> Value {
        let mut out = c.clone();
        set_key(&mut out, "width", crate::jv::num(nw));
        set_key(&mut out, "height", crate::jv::num(nh));
        let mut layers: Vec<Value> = list(c, "layers").iter().filter(|l| s(l, "id") != Some(fid2.as_str())).cloned().collect();
        if !same {
            layers.push(json!({"id": fid2, "name": "Framing", "kind": "camera", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": format!("{fid2}-key"), "start": 0, "length": crate::jv::num(length), "drawingId": did}]}));
        }
        set_key(&mut out, "layers", Value::Array(layers));
        out
    };
    if !change_variation(d, vid, &change) {
        return Ok(false);
    }
    let Some(i) = idx_of(d, vid) else { return Ok(false) };
    let t = &mut boards_mut(d)[i];
    if same {
        del_key(t, "framing");
    } else {
        let num = fl_geom::js::num_to_string;
        let view = format!("{{\"x\":{},\"y\":{},\"zoom\":{},\"rotation\":0}}", num(bw / 2.0), num(bh / 2.0), num(k));
        let sig = format!("[[\"{fid}\",true,[[\"{fid}-key\",0,{},{view}]]]]", num(length));
        set_key(t, "framing", json!({"mode": if mode == super::fit::FitMode::Fill { "fill" } else { "bars" }, "sig": sig}));
    }
    Ok(true)
}
