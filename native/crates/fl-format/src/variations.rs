//! Artboard variations: an artboard that follows another (its original) and stores only what it changed. A port of the
//! parts of `src/artboards/variations.ts`, `paletteOverride.ts` and `model.ts` that opening and saving a file need:
//! working a variation's content out from its original, colourways, and opening a variation.
//!
//! Everything works on the document as a `serde_json::Value`, the form the loader makes, with key order kept the way
//! the TypeScript's object spreads keep it (a saved doc.json must come out as the same text). Pixels are `{"$blob": key}`
//! placeholders; new pixel arrays made here go in `Blobs` under `drawing:<the drawing's id>`.

use crate::load::js::*;
use crate::load::Blobs;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const SEP: char = '~';

/// The id of a variation's own copy of one of its original's drawings.
pub fn alias_id(orig: &str, vid: &str) -> String {
    format!("{orig}{SEP}{vid}")
}

/// The original drawing and variation an alias id names, or None when it is not one.
pub fn split_alias(id: &str) -> Option<(&str, &str)> {
    let i = id.rfind(SEP)?;
    if i == 0 || i == id.len() - 1 {
        return None;
    }
    Some((&id[..i], &id[i + 1..]))
}

/// The parts of an artboard's content a variation can change as a whole (layers are done item by item).
pub const STAGE_KEYS: [&str; 11] = ["width", "height", "background", "length", "fps", "clips", "markers", "flow", "guides", "inOut", "perspective"];

fn id_of(v: &Value) -> &str {
    string(v.get("id")).unwrap_or("")
}

// ---------------------------------------------------------------- patches and lists

/// `applyPatch`: a copy with `set` put on (in place when the key is there, else at the end) and `del` taken off.
pub fn apply_patch(o: &Obj, p: Option<&Value>) -> Obj {
    let Some(p) = obj(p) else { return o.clone() };
    let set = obj(p.get("set"));
    let del = arr(p.get("del"));
    if set.is_none() && del.is_none() {
        return o.clone();
    }
    let mut out = o.clone();
    for (k, v) in set.into_iter().flatten() {
        if k != "__proto__" {
            out.insert(k.clone(), v.clone());
        }
    }
    for k in del.into_iter().flatten() {
        if let Some(k) = k.as_str() {
            out.shift_remove(k);
        }
    }
    out
}

/// `mergeOrder`: `natural` put in `order`; items `order` does not know go after the one before them. Indexes into `natural`.
fn merge_order(natural: &[Value], order: &[Value]) -> Vec<usize> {
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (i, x) in natural.iter().enumerate() {
        by_id.insert(id_of(x), i);
    }
    let mut out: Vec<usize> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for id in order.iter().filter_map(|v| v.as_str()) {
        if let Some(&x) = by_id.get(id) {
            if !seen.contains(id) {
                out.push(x);
                seen.insert(id);
            }
        }
    }
    for i in 0..natural.len() {
        let id = id_of(&natural[i]);
        if seen.contains(id) {
            continue;
        }
        let mut at = 0;
        for j in (0..i).rev() {
            if let Some(k) = out.iter().position(|&o| o == j) {
                at = k + 1;
                break;
            }
        }
        out.insert(at, i);
        seen.insert(id);
    }
    out
}

/// `applyList`: the original's items with the override's changes, removals, additions and order.
pub fn apply_list(base: &[Value], ov: Option<&Obj>, mut mk: impl FnMut(&Value, Option<&Value>) -> Value, mut map_added: impl FnMut(&Value) -> Value) -> Vec<Value> {
    let Some(ov) = ov else { return base.iter().map(|b| mk(b, None)).collect() };
    let gone: HashSet<&str> = arr(ov.get("removed")).into_iter().flatten().filter_map(|v| v.as_str()).collect();
    let items = obj(ov.get("items"));
    let mut out: Vec<Value> = Vec::new();
    for b in base {
        if !gone.contains(id_of(b)) {
            out.push(mk(b, items.and_then(|i| i.get(id_of(b)))));
        }
    }
    let have: HashSet<String> = out.iter().map(|x| id_of(x).to_string()).collect();
    for a in arr(ov.get("added")).into_iter().flatten() {
        if !have.contains(id_of(a)) {
            out.push(map_added(a));
        }
    }
    match arr(ov.get("order")) {
        Some(order) => {
            let idx = merge_order(&out, order);
            idx.into_iter().map(|i| out[i].clone()).collect()
        }
        None => out,
    }
}

// ---------------------------------------------------------------- colours

/// `parseHex`: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the `#` optional) as RGBA.
pub fn parse_hex(text: &str) -> Option<[u8; 4]> {
    let t = trim(text);
    let t = t.strip_prefix('#').unwrap_or(t);
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let t: String = if t.len() == 3 || t.len() == 4 { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    if t.len() != 6 && t.len() != 8 {
        return None;
    }
    let h = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap();
    Some([h(0), h(2), h(4), if t.len() == 8 { h(6) } else { 255 }])
}

/// `rgbKey`: a colour as one number, or -1 when it is not a colour.
pub fn rgb_key(c: &str) -> i64 {
    parse_hex(c).map(|v| ((v[0] as i64) << 16) | ((v[1] as i64) << 8) | v[2] as i64).unwrap_or(-1)
}

/// `plainHex`: `#rrggbb`, lower case, or None.
pub fn plain_hex(c: &str) -> Option<String> {
    parse_hex(c).map(|v| format!("#{:02x}{:02x}{:02x}", v[0], v[1], v[2]))
}

/// A colourway change: the original's colour and the variation's.
pub type Change = (String, String);

/// `tidyChanges`: one per original colour, none that change nothing.
pub fn tidy_changes(list: &[Change]) -> Vec<Change> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (from, to) in list {
        let k = rgb_key(from);
        if k < 0 || seen.contains(&k) || rgb_key(to) < 0 || k == rgb_key(to) {
            continue;
        }
        seen.insert(k);
        out.push((from.clone(), to.clone()));
    }
    out
}

pub fn changes_of(pal: Option<&Value>) -> Vec<Change> {
    arr(obj(pal).and_then(|p| p.get("changes"))).into_iter().flatten().filter_map(|c| Some((string(c.get("from"))?.to_string(), string(c.get("to"))?.to_string()))).collect()
}

pub fn changes_value(list: &[Change]) -> Value {
    Value::Array(list.iter().map(|(f, t)| Value::Object(make(vec![("from", f.as_str().into()), ("to", t.as_str().into())]))).collect())
}

/// The first starter palette's colours: what `basePalette` falls back on for a document without a palette.
pub const COSY_16: [&str; 16] = ["#1d1b26", "#4a4557", "#8a8598", "#e8e3ee", "#5a1f33", "#b33a4c", "#ff6f91", "#ffc2cf", "#a8501f", "#ff9e3d", "#ffe066", "#1f4d3a", "#4f9a45", "#a8e070", "#2b4a9e", "#6fb8ff"];

/// `migrateLegacy(basePalette(doc), legacy)`: an older file's whole palette as changes, place by place.
pub fn migrate_legacy(doc: &Obj, legacy: &Value) -> Vec<Change> {
    let base: Vec<String> = match obj(doc.get("palette")) {
        Some(p) => arr(p.get("colors")).into_iter().flatten().filter_map(|c| c.as_str().map(|s| s.to_string())).collect(),
        None => COSY_16.iter().map(|s| s.to_string()).collect(),
    };
    let theirs: Vec<String> = arr(legacy.get("colors")).into_iter().flatten().filter_map(|c| c.as_str().map(|s| s.to_string())).collect();
    let pairs: Vec<Change> = base.iter().zip(theirs.iter()).map(|(a, b)| (a.clone(), b.clone())).collect();
    tidy_changes(&pairs)
}

/// `colourMap`: the swaps by the original's colour.
fn colour_map(changes: &[Change]) -> HashMap<i64, [u8; 3]> {
    let mut m = HashMap::new();
    for (from, to) in changes {
        let k = rgb_key(from);
        if let (Some(t), true) = (parse_hex(to), k >= 0) {
            m.insert(k, [t[0], t[1], t[2]]);
        }
    }
    m
}

/// `recolourPixels`: the pixels with the swaps made, or None when none of them uses a swapped colour.
pub fn recolour_pixels(px: &[u8], changes: &[Change]) -> Option<Vec<u8>> {
    let map = colour_map(changes);
    if map.is_empty() {
        return None;
    }
    let mut out: Option<Vec<u8>> = None;
    for i in (0..px.len()).step_by(4) {
        if px[i + 3] == 0 {
            continue;
        }
        let k = ((px[i] as i64) << 16) | ((px[i + 1] as i64) << 8) | px[i + 2] as i64;
        let Some(to) = map.get(&k) else { continue };
        let o = out.get_or_insert_with(|| px.to_vec());
        o[i..i + 3].copy_from_slice(to);
    }
    out
}

/// `shapeMapper`: a colour of a vector shape with the swaps made (its see-through part kept).
fn shape_mapper(changes: &[Change]) -> impl Fn(&str) -> String {
    let mut map: HashMap<i64, Option<String>> = HashMap::new();
    for (from, to) in changes {
        map.insert(rgb_key(from), plain_hex(to));
    }
    move |c: &str| {
        let Some(Some(to)) = map.get(&rgb_key(c)) else { return c.to_string() };
        let t = trim(c);
        let t = t.strip_prefix('#').unwrap_or(t);
        let n = t.chars().count();
        let alpha: String = if n == 8 { t.chars().skip(6).collect() } else if n == 4 { let a = t.chars().nth(3).unwrap(); format!("{a}{a}") } else { String::new() };
        format!("{to}{alpha}")
    }
}

/// `recolourGradient`: None when no stop changes.
fn recolour_gradient(g: &Value, f: &dyn Fn(&str) -> String) -> Option<Value> {
    let go = obj(Some(g))?;
    let stops = arr(go.get("stops"))?;
    let mut changed = false;
    let next: Vec<Value> = stops
        .iter()
        .map(|s| match string(s.get("color")) {
            Some(c) => {
                let to = f(c);
                if to == c {
                    s.clone()
                } else {
                    changed = true;
                    let mut o = s.as_object().unwrap().clone();
                    o.insert("color".into(), to.into());
                    Value::Object(o)
                }
            }
            None => s.clone(),
        })
        .collect();
    if !changed {
        return None;
    }
    let mut o = go.clone();
    o.insert("stops".into(), Value::Array(next));
    Some(Value::Object(o))
}

/// `recolourShape`: None when nothing about the shape changes.
pub fn recolour_shape(s: &Obj, f: &dyn Fn(&str) -> String) -> Option<Obj> {
    let swap = |o: &mut Obj, key: &str| -> bool {
        let Some(c) = string(o.get(key)) else { return false };
        let to = f(c);
        if to == c {
            return false;
        }
        o.insert(key.into(), to.into());
        true
    };
    let grad = |o: &mut Obj, key: &str| -> bool {
        let Some(g) = o.get(key).filter(|g| g.is_object()).and_then(|g| recolour_gradient(g, f)) else { return false };
        o.insert(key.into(), g);
        true
    };
    let mut o = s.clone();
    let changed = match string(s.get("type")) {
        Some("stroke" | "text") => swap(&mut o, "color"),
        Some("fill") => swap(&mut o, "color") | grad(&mut o, "gradient"),
        Some("path") => {
            let a = swap(&mut o, "fill");
            let b = match o.get_mut("stroke") {
                Some(Value::Object(st)) => {
                    let mut st2 = st.clone();
                    let ch = swap(&mut st2, "color");
                    if ch {
                        *st = st2;
                    }
                    ch
                }
                _ => false,
            };
            let c = grad(&mut o, "fillGradient");
            let d = grad(&mut o, "strokeGradient");
            a | b | c | d
        }
        Some("particles") => swap(&mut o, "colorStart") | swap(&mut o, "colorEnd"),
        Some("instance") => match o.get_mut("tint") {
            Some(Value::Object(t)) => {
                let mut t2 = t.clone();
                let ch = swap(&mut t2, "color");
                if ch {
                    *t = t2;
                }
                ch
            }
            _ => false,
        },
        _ => false,
    };
    changed.then_some(o)
}

fn blob_key(v: Option<&Value>) -> Option<&str> {
    string(obj(v)?.get("$blob"))
}

/// The bytes behind a pixel drawing's placeholder.
pub fn pixels_of<'a>(d: &Obj, blobs: &'a Blobs) -> Option<&'a [u8]> {
    blobs.get(blob_key(d.get("pixels"))?).map(|b| b.as_slice())
}

/// `recolourDrawing`: the drawing as the variation shows it, or None when the colourway changes nothing of it. New
/// pixels go in `blobs` under `key` (only when `key` is given: without one this only answers whether it would change).
pub fn recolour_drawing(d: &Obj, changes: &[Change], blobs: &mut Blobs, key: Option<&str>) -> Option<Obj> {
    if changes.is_empty() {
        return None;
    }
    match string(d.get("kind")) {
        Some("vector") => {
            let f = shape_mapper(changes);
            let shapes = arr(d.get("shapes"))?;
            let mut changed = false;
            let next: Vec<Value> = shapes
                .iter()
                .map(|s| match obj(Some(s)).and_then(|so| recolour_shape(so, &f)) {
                    Some(n) => {
                        changed = true;
                        Value::Object(n)
                    }
                    None => s.clone(),
                })
                .collect();
            if !changed {
                return None;
            }
            let mut o = d.clone();
            o.insert("shapes".into(), Value::Array(next));
            Some(o)
        }
        Some("pixel") => {
            let px = recolour_pixels(pixels_of(d, blobs)?, changes)?;
            let mut o = d.clone();
            if let Some(key) = key {
                blobs.insert(key.to_string(), px);
                o.insert("pixels".into(), Value::Object(make(vec![("$blob", key.into())])));
            }
            Some(o)
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- the open artboard

/// `artboardsOf(doc)` as stored (an empty list when there are none).
fn boards(doc: &Obj) -> &[Value] {
    arr(doc.get("artboards")).map(|a| a.as_slice()).unwrap_or(&[])
}

/// `activeId`: the open artboard's id (the one without content of its own).
pub fn active_id(doc: &Obj) -> Option<String> {
    let list = boards(doc);
    if list.is_empty() {
        return None;
    }
    if let Some(a) = string(doc.get("activeArtboard")) {
        if list.iter().any(|b| id_of(b) == a && b.get("content").is_none()) {
            return Some(a.to_string());
        }
    }
    Some(id_of(list.iter().find(|b| b.get("content").is_none()).unwrap_or(&list[0])).to_string())
}

/// `takeContent` (without shared layers): the open artboard's content, as it would be stored aside.
pub fn take_content(doc: &Obj) -> Obj {
    let g = |k: &str| doc.get(k).cloned().unwrap_or(Value::Null);
    let mut c = make(vec![("width", g("width")), ("height", g("height")), ("background", g("background")), ("length", g("length")), ("layers", g("layers")), ("clips", g("clips")), ("markers", g("markers")), ("fps", g("fps"))]);
    for k in ["flow", "audio", "guides", "inOut", "perspective"] {
        if let Some(v) = doc.get(k) {
            c.insert(k.into(), v.clone());
        }
    }
    c
}

/// `putContent` (without shared layers): content into the document's own fields.
pub fn put_content(doc: &mut Obj, c: &Obj) {
    for k in ["width", "height", "background", "length"] {
        doc.insert(k.into(), c.get(k).cloned().unwrap_or(Value::Null));
    }
    if let Some(f) = c.get("fps") {
        doc.insert("fps".into(), f.clone());
    }
    for k in ["layers", "clips", "markers"] {
        doc.insert(k.into(), c.get(k).cloned().unwrap_or(Value::Null));
    }
    for k in ["flow", "audio", "guides", "inOut", "perspective"] {
        match c.get(k) {
            Some(v) => {
                doc.insert(k.into(), v.clone());
            }
            None => {
                doc.shift_remove(k);
            }
        }
    }
}

/// `switchArtboard`: opens another artboard. False when there was nothing to do.
pub fn switch_artboard(doc: &mut Obj, id: &str) -> bool {
    if arr(doc.get("editing")).is_some_and(|e| !e.is_empty()) {
        return false;
    }
    let Some(cur) = active_id(doc) else { return false };
    if cur == id {
        return false;
    }
    let list = boards(doc);
    let (Some(ti), Some(fi)) = (list.iter().position(|a| id_of(a) == id), list.iter().position(|a| id_of(a) == cur)) else { return false };
    let Some(target) = obj(list[ti].get("content")).cloned() else { return false };
    let from = take_content(doc);
    put_content(doc, &target);
    let Some(Value::Array(list)) = doc.get_mut("artboards") else { return false };
    if let Value::Object(f) = &mut list[fi] {
        f.insert("content".into(), Value::Object(from));
    }
    if let Value::Object(t) = &mut list[ti] {
        t.shift_remove("content");
    }
    doc.insert("activeArtboard".into(), id.into());
    true
}

// ---------------------------------------------------------------- resolving (the original with the overrides on)

/// `ownCopies` as a set: the original's drawings a closed variation has a copy of (the ones it overrides, and the pixel
/// and vector drawings its colourway recolours).
fn own_copies(ov: &Obj, base_drawings: &Obj, blobs: &mut Blobs) -> HashSet<String> {
    let mut out: HashSet<String> = obj(ov.get("drawings")).map(|d| d.keys().cloned().collect()).unwrap_or_default();
    let changes = changes_of(ov.get("palette"));
    if changes.is_empty() {
        return out;
    }
    for (k, b) in base_drawings {
        let Some(b) = b.as_object() else { continue };
        if !out.contains(k) && matches!(string(b.get("kind")), Some("pixel" | "vector")) && recolour_drawing(b, &changes, blobs, None).is_some() {
            out.insert(k.clone());
        }
    }
    out
}

/// `applyDrawing`: a vector or camera drawing with a (not redrawn) override on.
fn apply_drawing(b: &Obj, o: &Obj) -> Obj {
    if is_true(o.get("replaced")) {
        return b.clone();
    }
    match string(b.get("kind")) {
        Some("vector") => {
            let mut out = apply_patch(b, o.get("patch"));
            let shapes = apply_list(arr(b.get("shapes")).map(|a| a.as_slice()).unwrap_or(&[]), obj(o.get("shapes")), |s, it| Value::Object(apply_patch(s.as_object().unwrap(), it.and_then(|i| i.get("patch")))), |a| a.clone());
            out.insert("shapes".into(), Value::Array(shapes));
            out
        }
        Some("camera") => {
            let mut out = apply_patch(b, o.get("patch"));
            let empty = Obj::new();
            let view = apply_patch(obj(b.get("view")).unwrap_or(&empty), o.get("view"));
            out.insert("view".into(), Value::Object(view));
            out
        }
        _ => b.clone(),
    }
}

/// `aliasDrawing`: a variation's own object for one of its original's drawings (the redrawn copy when it has one).
pub fn alias_drawing(base_drawings: &Obj, ov: &Obj, orig: &str, alias: &str, have: &Obj, blobs: &mut Blobs) -> Option<Obj> {
    let b0 = obj(base_drawings.get(orig))?;
    let changes = changes_of(ov.get("palette"));
    let key = format!("drawing:{alias}");
    let b = recolour_drawing(b0, &changes, blobs, Some(&key)).unwrap_or_else(|| b0.clone());
    let dov = obj(ov.get("drawings")).and_then(|d| obj(d.get(orig)));
    let replaced = dov.is_some_and(|d| is_true(d.get("replaced")));
    if replaced {
        if let Some(mine) = obj(have.get(alias)) {
            if mine.get("kind") == b.get("kind") {
                return Some(mine.clone());
            }
        }
    }
    let mut out = match dov {
        Some(d) if !replaced => apply_drawing(&b, d),
        _ => b,
    };
    out.insert("id".into(), alias.into());
    Some(out)
}

fn sort_cels(cels: &mut [Value]) {
    cels.sort_by(|x, y| num(x.get("start"), 0.0).partial_cmp(&num(y.get("start"), 0.0)).unwrap_or(std::cmp::Ordering::Equal));
}

/// `aliasCel`: the key at its own drawing id, when the drawing exists and (closed: `only`) the variation has a copy of it.
fn alias_cel(c: &Value, vid: &str, base_drawings: &Obj, only: Option<&HashSet<String>>) -> Value {
    let Some(did) = string(c.get("drawingId")) else { return c.clone() };
    if base_drawings.contains_key(did) && only.is_none_or(|o| o.contains(did)) {
        let mut o = c.as_object().unwrap().clone();
        o.insert("drawingId".into(), alias_id(did, vid).into());
        return Value::Object(o);
    }
    c.clone()
}

/// `resolveLayer`: one of the original's layers with the variation's changes on.
fn resolve_layer(b: &Value, item: Option<&Value>, vid: &str, base_drawings: &Obj, only: Option<&HashSet<String>>) -> Value {
    let bo = b.as_object().unwrap();
    let cels = arr(bo.get("cels")).map(|a| a.as_slice()).unwrap_or(&[]);
    if item.is_none() && only.is_some_and(|o| !cels.iter().any(|c| string(c.get("drawingId")).is_some_and(|d| o.contains(d)))) {
        return b.clone();
    }
    let sub = item.and_then(|i| obj(i.get("sub")));
    let mut next: Vec<Value> = apply_list(cels, sub, |c, it| Value::Object(apply_patch(c.as_object().unwrap(), it.and_then(|i| i.get("patch")))), |a| a.clone()).iter().map(|c| alias_cel(c, vid, base_drawings, only)).collect();
    sort_cels(&mut next);
    let mut out = apply_patch(bo, item.and_then(|i| i.get("patch")));
    out.insert("cels".into(), Value::Array(next));
    out.insert("id".into(), bo.get("id").cloned().unwrap_or(Value::Null));
    Value::Object(out)
}

/// `resolveAdded`: a layer the variation added, its keys at their own drawing ids.
fn resolve_added(l: &Value, vid: &str, base_drawings: &Obj, only: Option<&HashSet<String>>) -> Value {
    let lo = l.as_object().unwrap();
    let mut cels: Vec<Value> = arr(lo.get("cels")).into_iter().flatten().map(|c| alias_cel(c, vid, base_drawings, only)).collect();
    sort_cels(&mut cels);
    let mut out = lo.clone();
    out.insert("cels".into(), Value::Array(cels));
    Value::Object(out)
}

/// `resolveContent` (closed, not incremental): a variation's content, the original's with the overrides on, and the
/// variation's own drawings (by alias id) its keys point at. `have` is where its redrawn copies are looked up.
pub fn resolve_content(base: &Obj, base_drawings: &Obj, ov: &Obj, vid: &str, have: &Obj, blobs: &mut Blobs) -> (Obj, Vec<(String, Value)>) {
    resolve_content_with(base, base_drawings, ov, vid, have, blobs, false)
}

/// [`resolve_content`] where, with `all`, every key has a drawing of its own (what the open variation needs, and what sizing a
/// variation works from, `resolveContent`'s last argument).
pub fn resolve_content_with(base: &Obj, base_drawings: &Obj, ov: &Obj, vid: &str, have: &Obj, blobs: &mut Blobs, all: bool) -> (Obj, Vec<(String, Value)>) {
    let own = if all { None } else { Some(own_copies(ov, base_drawings, blobs)) };
    let only = own.as_ref();
    let mut content = base.clone();
    if let Some(stage) = obj(ov.get("stage")) {
        for (k, v) in obj(stage.get("set")).into_iter().flatten() {
            if STAGE_KEYS.contains(&k.as_str()) {
                content.insert(k.clone(), v.clone());
            }
        }
        for k in arr(stage.get("del")).into_iter().flatten().filter_map(|k| k.as_str()) {
            if STAGE_KEYS.contains(&k) {
                content.shift_remove(k);
            }
        }
    }
    let layers = apply_list(arr(base.get("layers")).map(|a| a.as_slice()).unwrap_or(&[]), obj(ov.get("layers")), |b, it| resolve_layer(b, it, vid, base_drawings, only), |l| resolve_added(l, vid, base_drawings, only));
    content.insert("layers".into(), Value::Array(layers));
    // `resolveAudio`
    if let Some(ao) = obj(ov.get("audio")) {
        let b = arr(base.get("audio")).map(|a| a.as_slice()).unwrap_or(&[]);
        let sound = apply_list(b, Some(ao), |c, it| Value::Object(apply_patch(c.as_object().unwrap(), it.and_then(|i| i.get("patch")))), |a| a.clone());
        if sound.is_empty() {
            content.shift_remove("audio");
        } else {
            content.insert("audio".into(), Value::Array(sound));
        }
    } else if arr(base.get("audio")).is_some_and(|a| a.is_empty()) {
        content.shift_remove("audio");
    }
    let mut drawings: Vec<(String, Value)> = Vec::new();
    let mut got: HashSet<String> = HashSet::new();
    for l in arr(content.get("layers")).cloned().unwrap_or_default() {
        // `aliasesOf`: the distinct own drawings the layer's keys point at.
        let mut seen: HashSet<String> = HashSet::new();
        for c in arr(l.get("cels")).into_iter().flatten() {
            let Some(did) = string(c.get("drawingId")) else { continue };
            if !seen.insert(did.to_string()) {
                continue;
            }
            let Some((orig, v)) = split_alias(did) else { continue };
            if v != vid || got.contains(did) {
                continue;
            }
            if let Some(d) = alias_drawing(base_drawings, ov, orig, did, have, blobs) {
                got.insert(did.to_string());
                drawings.push((did.to_string(), Value::Object(d)));
            }
        }
    }
    (content, drawings)
}

/// `switchOpenVariation`: the document with a variation open, every key of it at its own drawing (the tools write by
/// drawing id). Nothing happens when `id` is not a closed variation.
pub fn switch_open_variation(doc: &mut Obj, id: &str, blobs: &mut Blobs) {
    let Some(a) = boards(doc).iter().find(|a| id_of(a) == id) else { return };
    if string(a.get("variationOf")).is_none_or(|v| v.is_empty()) || a.get("content").is_none() {
        return;
    }
    if !switch_artboard(doc, id) {
        return;
    }
    // `openAliasing`
    let ov = boards(doc).iter().find(|a| id_of(a) == id).and_then(|a| obj(a.get("overrides"))).cloned().unwrap_or_default();
    let drawings = obj(doc.get("drawings")).cloned().unwrap_or_default();
    let layers = arr(doc.get("layers")).cloned().unwrap_or_default();
    let mut changed_any = false;
    let mut add: Vec<(String, Obj)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let next: Vec<Value> = layers
        .iter()
        .map(|l| {
            let need = |c: &Value| string(c.get("drawingId")).is_some_and(|d| drawings.contains_key(d) && split_alias(d).is_none_or(|(_, v)| v != id));
            let cels = arr(l.get("cels")).map(|a| a.as_slice()).unwrap_or(&[]);
            if !cels.iter().any(need) {
                return l.clone();
            }
            changed_any = true;
            let cels: Vec<Value> = cels
                .iter()
                .map(|c| {
                    if !need(c) {
                        return c.clone();
                    }
                    let alias = alias_id(string(c.get("drawingId")).unwrap(), id);
                    let mut o = c.as_object().unwrap().clone();
                    o.insert("drawingId".into(), alias.as_str().into());
                    if seen.insert(alias.clone()) {
                        let (orig, _) = split_alias(&alias).unwrap();
                        if let Some(d) = alias_drawing(&drawings, &ov, orig, &alias, &drawings, blobs) {
                            if drawings.get(&alias).and_then(|x| x.as_object()) != Some(&d) {
                                add.push((alias, d));
                            }
                        }
                    }
                    Value::Object(o)
                })
                .collect();
            let mut o = l.as_object().unwrap().clone();
            o.insert("cels".into(), Value::Array(cels));
            Value::Object(o)
        })
        .collect();
    if !changed_any {
        return;
    }
    doc.insert("layers".into(), Value::Array(next));
    if let Some(Value::Object(d)) = doc.get_mut("drawings") {
        for (k, v) in add {
            d.insert(k, Value::Object(v));
        }
    }
}

// ---------------------------------------------------------------- saving

/// `sourceOf`: the original a variation follows (None when it is not one or the original is gone).
fn source_of<'a>(doc: &'a Obj, a: &Obj) -> Option<&'a Value> {
    let of = string(a.get("variationOf")).filter(|v| !v.is_empty())?;
    boards(doc).iter().find(|b| id_of(b) == of).filter(|b| string(b.get("variationOf")).is_none_or(|v| v.is_empty()))
}

/// `closedForSave`: the document with a variation that is open closed first, so the file's own fields are a real
/// artboard, and the variation to open again.
pub fn closed_for_save(doc: &Obj) -> (std::borrow::Cow<'_, Obj>, Option<String>) {
    // Most documents have no variation: they are handed back as they are, not copied.
    if !boards(doc).iter().any(|a| string(a.get("variationOf")).is_some_and(|v| !v.is_empty())) {
        return (std::borrow::Cow::Borrowed(doc), None);
    }
    let Some(open_id) = active_id(doc) else { return (std::borrow::Cow::Borrowed(doc), None) };
    let Some(open) = boards(doc).iter().find(|a| id_of(a) == open_id).and_then(|a| a.as_object()) else { return (std::borrow::Cow::Borrowed(doc), None) };
    let Some(src) = source_of(doc, open) else { return (std::borrow::Cow::Borrowed(doc), None) };
    let mut out = doc.clone();
    switch_artboard(&mut out, id_of(src));
    (std::borrow::Cow::Owned(out), Some(open_id))
}

/// `isDerivedDrawing`: true for a drawing worked out from the original (an alias nothing needs to store).
pub fn is_derived_drawing(doc: &Obj, id: &str) -> bool {
    let Some((orig, vid)) = split_alias(id) else { return false };
    let Some(a) = boards(doc).iter().find(|a| id_of(a) == vid) else { return false };
    if string(a.get("variationOf")).is_none_or(|v| v.is_empty()) {
        return false;
    }
    !obj(a.get("overrides")).and_then(|o| obj(o.get("drawings"))).and_then(|d| obj(d.get(orig))).is_some_and(|o| is_true(o.get("replaced")))
}

/// A pixel block: where it sits, its size, and its RGBA.
pub struct Block<'a> {
    pub x: i64,
    pub y: i64,
    pub w: usize,
    pub h: usize,
    pub px: &'a [u8],
}

/// `unionRect`: the smallest rectangle holding both blocks, or None when both are blank.
pub fn union_rect(a: &Block, b: &Block) -> Option<(i64, i64, usize, usize)> {
    let ra = (a.w > 0 && a.h > 0).then_some((a.x, a.y, a.w as i64, a.h as i64));
    let rb = (b.w > 0 && b.h > 0).then_some((b.x, b.y, b.w as i64, b.h as i64));
    let (ra, rb) = match (ra, rb) {
        (Some(x), Some(y)) => (x, y),
        (x, y) => return x.or(y).map(|(x, y, w, h)| (x, y, w as usize, h as usize)),
    };
    let x = ra.0.min(rb.0);
    let y = ra.1.min(rb.1);
    Some((x, y, ((ra.0 + ra.2).max(rb.0 + rb.2) - x) as usize, ((ra.1 + ra.3).max(rb.1 + rb.3) - y) as usize))
}

/// Most rectangles one drawing's change is split into.
pub const MAX_DIFF_RECTS: usize = 8;
/// What one more rectangle costs in a file, in pixels of RGBA data: nearer ones are joined.
const RECT_COST: i64 = 400;
const BLOCK: usize = 8;
/// Beyond this many separate spots the change is scattered like noise, and one rectangle is as good as any.
const MAX_SPOTS: usize = 200;

#[derive(Clone, Copy)]
struct BoxR {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}
fn box_area(b: &BoxR) -> i64 {
    (b.x1 - b.x0) * (b.y1 - b.y0)
}
fn joined(a: &BoxR, b: &BoxR) -> BoxR {
    BoxR { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) }
}

/// `changedRects`: the parts of `b` that differ from `a`, as a few rectangles (x, y, w, h). Empty when they are the same.
pub fn changed_rects(a: &Block, b: &Block, max: usize) -> Vec<(i64, i64, usize, usize)> {
    let Some((ux, uy, w, h)) = union_rect(a, b) else { return Vec::new() };
    let p = crate::load::variations::pixels_over(a.px, a.x, a.y, a.w, a.h, ux, uy, w, h);
    let q = crate::load::variations::pixels_over(b.px, b.x, b.y, b.w, b.h, ux, uy, w, h);
    let bw = w.div_ceil(BLOCK);
    let bh = h.div_ceil(BLOCK);
    // The tight box of the changes in each block of the picture.
    let mut cell: Vec<Option<BoxR>> = vec![None; bw * bh];
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            let i = row + x * 4;
            if p[i..i + 4] == q[i..i + 4] {
                continue;
            }
            let k = (y / BLOCK) * bw + x / BLOCK;
            let (xi, yi) = (x as i64, y as i64);
            match &mut cell[k] {
                None => cell[k] = Some(BoxR { x0: xi, y0: yi, x1: xi + 1, y1: yi + 1 }),
                Some(c) => {
                    c.x0 = c.x0.min(xi);
                    c.x1 = c.x1.max(xi + 1);
                    c.y1 = c.y1.max(yi + 1);
                }
            }
        }
    }
    // Blocks that touch (corners too) are one spot.
    let mut spot = vec![-1i64; bw * bh];
    let mut boxes: Vec<BoxR> = Vec::new();
    for k0 in 0..cell.len() {
        let Some(first) = cell[k0] else { continue };
        if spot[k0] >= 0 {
            continue;
        }
        let id = boxes.len() as i64;
        let mut bx = first;
        spot[k0] = id;
        let mut stack = vec![k0];
        while let Some(k) = stack.pop() {
            let (cx, cy) = ((k % bw) as i64, (k / bw) as i64);
            for dy in -1..=1i64 {
                for dx in -1..=1i64 {
                    let (nx, ny) = (cx + dx, cy + dy);
                    if nx < 0 || ny < 0 || nx >= bw as i64 || ny >= bh as i64 {
                        continue;
                    }
                    let nk = (ny as usize) * bw + nx as usize;
                    let Some(c) = cell[nk] else { continue };
                    if spot[nk] >= 0 {
                        continue;
                    }
                    spot[nk] = id;
                    bx = joined(&bx, &c);
                    stack.push(nk);
                }
            }
        }
        boxes.push(bx);
    }
    if boxes.is_empty() {
        return Vec::new();
    }
    let mut list = boxes;
    if list.len() > MAX_SPOTS {
        let all = list.iter().skip(1).fold(list[0], |m, b| joined(&m, b));
        list = vec![all];
    }
    // Join the pair that wastes least, while that is cheaper than a rectangle of its own, or while there are too many.
    loop {
        if list.len() < 2 {
            break;
        }
        let (mut bi, mut bj, mut best) = (0, 1, i64::MAX);
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                let waste = box_area(&joined(&list[i], &list[j])) - box_area(&list[i]) - box_area(&list[j]);
                if waste < best {
                    best = waste;
                    bi = i;
                    bj = j;
                }
            }
        }
        if best >= RECT_COST && list.len() <= max {
            break;
        }
        let m = joined(&list[bi], &list[bj]);
        list = list.into_iter().enumerate().filter(|(k, _)| *k != bi && *k != bj).map(|(_, b)| b).collect();
        list.push(m);
    }
    let mut out: Vec<(i64, i64, usize, usize)> = list.iter().map(|c| (ux + c.x0, uy + c.y0, (c.x1 - c.x0) as usize, (c.y1 - c.y0) as usize)).collect();
    out.sort_by(|u, v| u.1.cmp(&v.1).then(u.0.cmp(&v.0)));
    out
}
