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
    // In the folder of the one it lands under, so the family stays in one piece.
    if let Some(f) = list(d, "artboards")[last].get("folder").cloned() {
        art.insert("folder".into(), f);
    }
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
/// back off. Ok(false) when it isn't a variation. A variation of an original that has a camera of its own frames by zooming each of that
/// camera's keys by the fit (a ratio, so the in-betweens come out right too), where one without makes a camera layer for the purpose.
pub fn set_variation_size(d: &mut Value, vid: &str, w: f64, h: f64, mode: super::fit::FitMode) -> Result<bool, String> {
    // A variation works from its original's drawings as they are: every one is opened first.
    fl_format::packed::unpack_all(d);
    let Some(a) = find_artboard(d, vid).filter(|a| has(a, "variationOf")) else { return Ok(false) };
    let Some(src) = source_of(d, &a) else { return Ok(false) };
    let Some(base) = base_of(d, &src) else { return Ok(false) };
    let (nw, nh) = (w.round().max(1.0), h.round().max(1.0));
    let (bw, bh) = (f(&base, "width"), f(&base, "height"));
    let same = nw == bw && nh == bh;
    let own_cam = list(&base, "layers").iter().find(|l| s(l, "kind") == Some("camera") && has(l, "visible")).cloned();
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
    if !same && own_cam.is_none() {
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
    let (did, fid2, has_cam) = (drawing_id.clone(), fid.clone(), own_cam.is_some());
    let change = move |c: &Value| -> Value {
        let mut out = c.clone();
        set_key(&mut out, "width", crate::jv::num(nw));
        set_key(&mut out, "height", crate::jv::num(nh));
        let mut layers: Vec<Value> = list(c, "layers").iter().filter(|l| s(l, "id") != Some(fid2.as_str())).cloned().collect();
        if !same && !has_cam {
            layers.push(json!({"id": fid2, "name": "Framing", "kind": "camera", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": format!("{fid2}-key"), "start": 0, "length": crate::jv::num(length), "drawingId": did}]}));
        }
        set_key(&mut out, "layers", Value::Array(layers));
        out
    };
    let done = match &own_cam {
        Some(cam) => change_variation_zoomed(d, vid, &change, cam, k),
        None => change_variation(d, vid, &change),
    };
    if !done {
        return Ok(false);
    }
    let Some(i) = idx_of(d, vid) else { return Ok(false) };
    if same {
        del_key(&mut boards_mut(d)[i], "framing");
    } else {
        let sig = framing_sig(d, vid);
        let t = &mut boards_mut(d)[i];
        set_key(t, "framing", json!({"mode": if mode == super::fit::FitMode::Fill { "fill" } else { "bars" }, "sig": sig}));
    }
    Ok(true)
}

/// `changeVariation` for sizing a variation of an original with a camera of its own: every key of that camera has a drawing of the
/// variation's own, and its view is zoomed by `k` from the original's (so the new size frames the same picture). Everything else is as
/// [`change_variation`].
fn change_variation_zoomed(d: &mut Value, vid: &str, change: &dyn Fn(&Value) -> Value, cam: &Value, k: f64) -> bool {
    fl_format::packed::unpack_all(d);
    let Some(a) = find_artboard(d, vid).filter(|a| has(a, "variationOf")) else { return false };
    let Some(src) = source_of(d, &a) else { return false };
    let Some(base) = base_of(d, &src) else { return false };
    let drawings = obj_of(d.get("drawings"));
    // The zoom each key's own drawing gets, from the original's drawing.
    let zoomed = |orig: &str| -> Option<f64> {
        let b = drawings.get(orig).filter(|b| s(b, "kind") == Some("camera"))?;
        Some(f(&b["view"], "zoom") * k)
    };
    let keys: Vec<String> = list(cam, "cels").iter().filter_map(|c| s(c, "drawingId").map(String::from)).collect();
    let set_zoom = |alias: &mut Value, z: f64| {
        if s(alias, "kind") == Some("camera") {
            if let Some(Value::Object(v)) = alias.get_mut("view") {
                v.insert("zoom".into(), crate::jv::num(z));
            }
        }
    };
    if !has(&a, "content") {
        // The open one has a drawing of its own for every key already: zoom them, and the settler works the overrides out.
        if let Some(Value::Object(ds)) = d.get_mut("drawings") {
            for orig in &keys {
                if let (Some(z), Some(al)) = (zoomed(orig), ds.get_mut(&alias_id(orig, vid))) {
                    set_zoom(al, z);
                }
            }
        }
        let next = change(&take_content(d));
        put_content(d, &next);
        return true;
    }
    let ov0 = obj_of(a.get("overrides"));
    let mut scratch = Blobs::default();
    let (all, aliases) = fl_format::variations::resolve_content_with(&obj_of(Some(&base)), &drawings, &ov0, vid, &drawings, &mut scratch, true);
    let mut cur = a["content"].clone();
    set_key(&mut cur, "layers", all.get("layers").cloned().unwrap_or(Value::Null));
    let next = change(&cur);
    let mut merged = drawings.clone();
    for (key, mut v) in aliases {
        if let Some(orig) = keys.iter().find(|o| alias_id(o, vid) == key) {
            if let Some(z) = zoomed(orig) {
                set_zoom(&mut v, z);
            }
        }
        merged.insert(key, v);
    }
    let ov = crate::variations::diff_closed(&obj_of(Some(&base)), &merged, &obj_of(Some(&next)), vid);
    let (content, made) = resolve_content(&obj_of(Some(&base)), &drawings, &ov, vid, &drawings, &mut scratch);
    let i = idx_of(d, vid).unwrap();
    let own: HashSet<String> = ov.get("drawings").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let t = &mut boards_mut(d)[i];
    set_key(t, "overrides", Value::Object(ov));
    set_key(t, "content", Value::Object(content));
    if let Some(Value::Object(ds)) = d.get_mut("drawings") {
        // Copies the variation no longer needs.
        let stale: Vec<String> = ds.keys().filter(|k| fl_format::variations::split_alias(k).is_some_and(|(o, v)| v == vid && !own.contains(o))).cloned().collect();
        for k in stale {
            ds.shift_remove(&k);
        }
        for (k, v) in made {
            ds.insert(k, v);
        }
    }
    true
}

/// What `JSON.stringify` writes for a value.
fn js_json(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&fl_geom::js::num_to_string(n.as_f64().unwrap_or(0.0))),
        Value::String(t) => out.push_str(&serde_json::to_string(t).unwrap_or_default()),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                js_json(x, out);
            }
            out.push(']');
        }
        Value::Object(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                js_json(x, out);
            }
            out.push('}');
        }
    }
}

/// `framingSig`: what the framing of a variation looks like (its framing camera, the keys of the original's camera that it changed, and
/// any camera layer or key made in the variation), written as text. The same for a variation that is open and one that is not.
fn framing_sig(d: &Value, vid: &str) -> String {
    let Some(a) = find_artboard(d, vid) else { return "[]".into() };
    let Some(src) = source_of(d, &a) else { return "[]".into() };
    let Some(base) = base_of(d, &src) else { return "[]".into() };
    let open = !has(&a, "content");
    let content = if open { Some(take_content(d)) } else { a.get("content").cloned() };
    let fid = framing_layer_id(vid);
    let drawings = obj_of(d.get("drawings"));
    let mut out: Vec<Value> = Vec::new();
    for l in content.iter().flat_map(|c| list(c, "layers")) {
        if s(&l, "kind") != Some("camera") {
            continue;
        }
        let bl = list(&base, "layers").into_iter().find(|x| s(x, "id") == s(&l, "id"));
        let base_cels: HashSet<String> = bl.iter().flat_map(|b| list(b, "cels")).filter_map(|c| s(&c, "id").map(String::from)).collect();
        let own = s(&l, "id") == Some(fid.as_str()) || bl.is_none();
        let mut cels: Vec<Value> = Vec::new();
        for c in list(&l, "cels") {
            let did = s(&c, "drawingId").unwrap_or("");
            let view = drawings.get(did).filter(|x| s(x, "kind") == Some("camera")).map(|x| x["view"].clone());
            let orig = fl_format::variations::split_alias(did).filter(|(_, v)| *v == vid).and_then(|(o, _)| drawings.get(o));
            let mine = own || !base_cels.contains(s(&c, "id").unwrap_or(""));
            if !mine && !orig.is_some_and(|o| s(o, "kind") == Some("camera") && Some(&o["view"]) != view.as_ref()) {
                continue;
            }
            cels.push(json!([c["id"], if mine { c["start"].clone() } else { json!(0) }, if mine { c["length"].clone() } else { json!(0) }, view.unwrap_or(Value::Null)]));
        }
        if own || !cels.is_empty() {
            out.push(json!([l["id"], if own { l["visible"].clone() } else { json!(1) }, cels]));
        }
    }
    let mut text = String::new();
    js_json(&Value::Array(out), &mut text);
    text
}
