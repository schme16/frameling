//! Artboards: several named canvases in one document (`src/artboards/model.ts`). Pure functions on the plain document.
//!
//! The open artboard's content lives in the document's own fields, so every tool, the timeline, the renderer and the
//! exporters work on it unchanged. The others keep theirs in the artboard's `content`. Going to another artboard swaps the
//! two. Functions that change a document change the one they are given. Ids come from `doc::uid` in the same order today's
//! code asks for them, so a held run gets the same ids.

pub mod fit;
pub mod folders;
pub mod join;
pub mod ops;
pub mod preview;
pub mod rates;
pub mod shared;
pub mod way;
pub mod variation_ops;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::doc::{new_pixel_layer, new_vector_layer, unused_drawings, uid, BlobCopy};
use crate::jv::{f, f_or, has, list, num, s, s_or_empty, truthy};
use crate::shared_layers::{cels_of_stack, layers_with_cels};
use crate::symbols::root_doc;
use fl_geom::js::round;

/// The id of the artboard a document without any has.
pub const FIRST_ID: &str = "artboard-1";

/// Room left between a new artboard and the one beside it: a tenth of its width, at least 32, or a quarter of its width for boards too
/// small for that (sprites and pixel letters).
pub fn gap_for(w: f64) -> f64 {
    32f64.min(round(w * 0.25)).max(round(w * 0.1)).max(1.0)
}

/// `fileSafe`: a name that is safe as a file name on every system.
pub fn file_safe(name: &str, fallback: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && (*c as u32) >= 0x20).collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let out = collapsed.trim().trim_start_matches('.').to_string();
    if out.is_empty() { fallback.to_string() } else { out }
}

// ---------------------------------------------------------------- reading

fn implicit_board() -> Value {
    serde_json::json!({"id": FIRST_ID, "name": "Artboard 1", "x": 0, "y": 0})
}

/// `artboardsOf`: the artboards, always at least one: a document without any is one artboard the size of its stage.
pub fn artboards_of(doc: &Value) -> Cow<'_, [Value]> {
    let l = list(doc, "artboards");
    if l.is_empty() { Cow::Owned(vec![implicit_board()]) } else { Cow::Borrowed(l) }
}

/// `hasArtboards`: more than one.
pub fn has_artboards(doc: &Value) -> bool {
    list(doc, "artboards").len() > 1
}

/// `activeId`: the id of the open artboard.
pub fn active_id(doc: &Value) -> String {
    let l = artboards_of(doc);
    if let Some(a) = s(doc, "activeArtboard").filter(|a| !a.is_empty()) {
        if l.iter().any(|b| s_or_empty(b, "id") == a && !has(b, "content")) {
            return a.to_string();
        }
    }
    s_or_empty(l.iter().find(|b| !has(b, "content")).unwrap_or(&l[0]), "id").to_string()
}

/// `activeArtboard`.
pub fn active_artboard(doc: &Value) -> Value {
    let id = active_id(doc);
    artboards_of(doc).iter().find(|a| s_or_empty(a, "id") == id).cloned().unwrap_or_else(implicit_board)
}

/// `findArtboard`.
pub fn find_artboard(doc: &Value, id: &str) -> Option<Value> {
    artboards_of(doc).iter().find(|a| s_or_empty(a, "id") == id).cloned()
}

fn idx_of(doc: &Value, id: &str) -> Option<usize> {
    list(doc, "artboards").iter().position(|a| s_or_empty(a, "id") == id)
}

/// `takeContent`: the open artboard's content, as it would be stored aside.
pub fn take_content(doc: &Value) -> Value {
    let shared = has(doc, "sharedLayers");
    let g = |k: &str| doc.get(k).cloned().unwrap_or(Value::Null);
    let mut c = Map::new();
    c.insert("width".into(), g("width"));
    c.insert("height".into(), g("height"));
    c.insert("background".into(), g("background"));
    c.insert("length".into(), g("length"));
    c.insert("layers".into(), if shared { Value::Array(vec![]) } else { g("layers") });
    c.insert("clips".into(), g("clips"));
    c.insert("markers".into(), g("markers"));
    if shared {
        c.insert("cels".into(), cels_of_stack(list(doc, "layers")));
    } else if let Some(v) = doc.get("fps") {
        // Each artboard plays at its own speed. With shared layers every one plays at the document's.
        c.insert("fps".into(), v.clone());
    }
    for k in ["flow", "audio", "guides", "inOut", "perspective"] {
        if has(doc, k) {
            c.insert(k.into(), g(k));
        }
    }
    Value::Object(c)
}

fn set_key(doc: &mut Value, key: &str, v: Value) {
    if let Value::Object(o) = doc {
        o.insert(key.to_string(), v);
    }
}

fn del_key(doc: &mut Value, key: &str) {
    if let Value::Object(o) = doc {
        o.shift_remove(key);
    }
}

/// `putContent`: puts content into the document's own fields (the open artboard).
pub fn put_content(doc: &mut Value, c: &Value) {
    let g = |k: &str| c.get(k).cloned().unwrap_or(Value::Null);
    for k in ["width", "height", "background", "length"] {
        set_key(doc, k, g(k));
    }
    let shared = has(doc, "sharedLayers");
    // One without a rate of its own plays at the rate already open.
    if c.get("fps").is_some_and(|v| !v.is_null()) && !shared {
        set_key(doc, "fps", g("fps"));
    }
    // Shared layers: the layers and every setting on them stay the document's, only the drawing on them swaps.
    if shared || c.get("cels").is_some_and(|v| !v.is_null()) {
        let stack = list(doc, "layers").to_vec();
        set_key(doc, "layers", Value::Array(layers_with_cels(&stack, c.get("cels"))));
    } else {
        set_key(doc, "layers", g("layers"));
    }
    set_key(doc, "clips", g("clips"));
    set_key(doc, "markers", g("markers"));
    for k in ["flow", "audio", "guides", "inOut", "perspective"] {
        if has(c, k) {
            set_key(doc, k, g(k));
        } else {
            del_key(doc, k);
        }
    }
}

/// `contentOf`: an artboard's content, whether it is open or not. With shared layers the layers come from the document's
/// stack, holding this artboard's cels.
pub fn content_of(doc: &Value, id: &str) -> Option<Value> {
    let a = find_artboard(doc, id)?;
    let root = root_doc(doc);
    let c = match a.get("content").filter(|c| truthy(Some(c))) {
        Some(c) => c.clone(),
        None => take_content(&root),
    };
    if has(&c, "cels") {
        let layers = layers_with_cels(list(&root, "layers"), c.get("cels"));
        return Some(crate::jv::with(&c, "layers", Value::Array(layers)));
    }
    Some(c)
}

/// `sizeOf`: its size, whether it is open or not.
pub fn size_of(doc: &Value, a: &Value) -> (f64, f64) {
    if let Some(c) = a.get("content").filter(|c| truthy(Some(c))) {
        return (f(c, "width"), f(c, "height"));
    }
    let r = root_doc(doc);
    (f(&r, "width"), f(&r, "height"))
}

/// One artboard's box on the pasteboard.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardBox {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `boxes`: each artboard's box on the pasteboard.
pub fn boxes(doc: &Value) -> Vec<BoardBox> {
    artboards_of(doc)
        .iter()
        .map(|a| {
            let (w, h) = size_of(doc, a);
            BoardBox { id: s_or_empty(a, "id").to_string(), x: f(a, "x"), y: f(a, "y"), w, h }
        })
        .collect()
}

/// `allBounds`: the box round every artboard, on the pasteboard.
pub fn all_bounds(doc: &Value) -> (f64, f64, f64, f64) {
    let bs = boxes(doc);
    let x0 = bs.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let y0 = bs.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
    let x1 = bs.iter().map(|b| b.x + b.w).fold(f64::NEG_INFINITY, f64::max);
    let y1 = bs.iter().map(|b| b.y + b.h).fold(f64::NEG_INFINITY, f64::max);
    (x0, y0, x1 - x0, y1 - y0)
}

/// `artboardAt`: the artboard under a pasteboard point (the last one listed wins where they overlap).
pub fn artboard_at(doc: &Value, x: f64, y: f64) -> Option<String> {
    boxes(doc).into_iter().rev().find(|b| x >= b.x && y >= b.y && x < b.x + b.w && y < b.y + b.h).map(|b| b.id)
}

/// Screen pixels above an artboard that count as its name label (the name is drawn there).
pub const LABEL_PX: f64 = 22.0;

/// `artboardLabelAt`: the artboard whose name label is under a pasteboard point (the strip just above its top edge).
pub fn artboard_label_at(doc: &Value, x: f64, y: f64, zoom: f64) -> Option<String> {
    let up = LABEL_PX / zoom.max(1e-6);
    boxes(doc).into_iter().rev().find(|b| x >= b.x && x < b.x + b.w && y >= b.y - up && y < b.y).map(|b| b.id)
}

fn used_drawings(doc: &Value) -> HashSet<String> {
    let mut used = HashSet::new();
    let mut take = |cels: &[Value]| {
        for c in cels {
            used.insert(s_or_empty(c, "drawingId").to_string());
        }
    };
    for l in list(doc, "layers") {
        take(list(l, "cels"));
    }
    if let Some(Value::Object(sy)) = doc.get("symbols") {
        for d in sy.values() {
            for l in list(d, "layers") {
                take(list(l, "cels"));
            }
        }
    }
    for t in doc.get("tileset").map(|t| list(t, "tiles")).unwrap_or(&[]) {
        for fr in list(t, "frames") {
            used.insert(s_or_empty(fr, "drawingId").to_string());
        }
    }
    used
}

/// The palette the artboards share: the document's own, or the first starter palette's colours.
fn base_palette_colours(doc: &Value) -> Vec<String> {
    match doc.get("palette").filter(|p| p.is_object()) {
        Some(p) => list(p, "colors").iter().filter_map(|c| c.as_str().map(str::to_string)).collect(),
        None => fl_format::variations::COSY_16.iter().map(|c| c.to_string()).collect(),
    }
}

/// `artboardDoc`: one artboard as a document of its own: its size, layers and timeline, with the shared palette, symbols and
/// tiles, and only the drawings it uses. Named for export (its export name). Used to draw, play and export it.
pub fn artboard_doc(doc: &Value, id: &str) -> Value {
    let root = root_doc(doc);
    let a = find_artboard(&root, id).unwrap_or_else(|| active_artboard(&root));
    let several = has_artboards(&root);
    let mut out = Map::new();
    if let Value::Object(r) = &*root {
        for (k, v) in r {
            if matches!(k.as_str(), "artboards" | "activeArtboard" | "boardFolders" | "editing") || (several && k == "drawings") {
                continue;
            }
            out.insert(k.clone(), v.clone());
        }
    }
    let mut out = Value::Object(out);
    if let Some(c) = a.get("content").filter(|c| truthy(Some(c))) {
        put_content(&mut out, c);
    }
    // A variation with a colourway of its own.
    if let Some(p) = a.get("overrides").and_then(|o| o.get("palette")).filter(|p| p.is_object()) {
        let base = base_palette_colours(&root);
        let changes = fl_format::variations::changes_of(Some(p));
        if !changes.is_empty() {
            let map: HashMap<i64, String> = changes.iter().map(|(from, to)| (fl_format::variations::rgb_key(from), to.clone())).collect();
            let colours: Vec<Value> = base.iter().map(|c| Value::String(map.get(&fl_format::variations::rgb_key(c)).cloned().unwrap_or_else(|| c.clone()))).collect();
            let mut pal = root.get("palette").cloned().filter(|p| p.is_object()).unwrap_or_else(|| serde_json::json!({}));
            set_key(&mut pal, "colors", Value::Array(colours));
            set_key(&mut out, "palette", pal);
        }
    }
    if several {
        set_key(&mut out, "name", Value::String(export_name_of(&root, id)));
        let used = used_drawings(&out);
        let mut drawings = Map::new();
        if let Some(Value::Object(all)) = root.get("drawings") {
            for (k, v) in all {
                if used.contains(k) {
                    drawings.insert(k.clone(), v.clone());
                }
            }
        }
        set_key(&mut out, "drawings", Value::Object(drawings));
    }
    out
}

/// `exportNameOf`: the name an artboard's exports get: its export name or its name, made safe for files and unique in the document.
pub fn export_name_of(doc: &Value, id: &str) -> String {
    export_names(doc).into_iter().find(|(k, _)| k == id).map(|(_, v)| v).unwrap_or_else(|| file_safe(s_or_empty(doc, "name"), "Untitled"))
}

/// `variationFileName`: a variation's file name starts with its original's: "Hero - pink" for a variation named "pink", and
/// "Hero - variation 1" for "Hero, variation 1".
pub fn variation_file_name(doc: &Value, a: &Value) -> String {
    let src = s(a, "variationOf").and_then(|of| artboards_of(doc).iter().find(|x| s_or_empty(x, "id") == of && !has(x, "variationOf")).cloned());
    let own = s_or_empty(a, "name").trim().to_string();
    let Some(src) = src else { return own };
    let root = s_or_empty(&src, "name").trim().to_string();
    if root.is_empty() {
        return own;
    }
    if own.to_lowercase().starts_with(&root.to_lowercase()) {
        let rest: String = own.chars().skip(root.chars().count()).collect();
        let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ':' | ';' | '-' | '\u{2013}' | '\u{2014}')).to_string();
        return if rest.is_empty() { own } else { format!("{root} - {rest}") };
    }
    format!("{root} - {own}")
}

/// `exportNames`: each artboard's export name, in list order.
pub fn export_names(doc: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for a in artboards_of(doc).iter() {
        let own = s_or_empty(a, "exportName").trim();
        let base = file_safe(if own.is_empty() { variation_file_name(doc, a) } else { own.to_string() }.as_str(), "Artboard");
        let mut n = base.clone();
        let mut k = 2;
        while seen.contains(&n.to_lowercase()) {
            n = format!("{base}-{k}");
            k += 1;
        }
        seen.insert(n.to_lowercase());
        out.push((s_or_empty(a, "id").to_string(), n));
    }
    out
}

// ---------------------------------------------------------------- changing

fn boards_mut(doc: &mut Value) -> &mut Vec<Value> {
    if !doc.get("artboards").is_some_and(Value::is_array) {
        set_key(doc, "artboards", Value::Array(vec![]));
    }
    match doc.get_mut("artboards") {
        Some(Value::Array(a)) => a,
        _ => unreachable!("the list was just made"),
    }
}

/// `ensureArtboards`: makes the artboard list real (a document without one gets its first artboard).
pub fn ensure_artboards(d: &mut Value) {
    if list(d, "artboards").is_empty() {
        set_key(d, "artboards", Value::Array(vec![implicit_board()]));
        set_key(d, "activeArtboard", Value::String(FIRST_ID.into()));
    }
    if !has(d, "activeArtboard") {
        let a = active_id(d);
        set_key(d, "activeArtboard", Value::String(a));
    }
}

/// `switchArtboard`: opens another artboard. Leave any symbol being edited first. False when there was nothing to do.
pub fn switch_artboard(d: &mut Value, id: &str) -> bool {
    if !list(d, "editing").is_empty() {
        return false;
    }
    ensure_artboards(d);
    let cur = active_id(d);
    if cur == id {
        return false;
    }
    let (Some(ti), Some(fi)) = (idx_of(d, id), idx_of(d, &cur)) else { return false };
    let Some(target) = list(d, "artboards")[ti].get("content").filter(|c| truthy(Some(c))).cloned() else { return false };
    let from = take_content(d);
    put_content(d, &target);
    let l = boards_mut(d);
    set_key(&mut l[fi], "content", from);
    del_key(&mut l[ti], "content");
    set_key(d, "activeArtboard", Value::String(id.to_string()));
    true
}

/// `freshName`: a name not used yet: "Artboard 3", or "Walk 2" for a copy of "Walk".
pub fn fresh_name(doc: &Value, base: &str) -> String {
    let all = artboards_of(doc);
    let names: HashSet<String> = all.iter().map(|a| s_or_empty(a, "name").to_lowercase()).collect();
    // `base.replace(/\s+\d+$/, '')`
    let stem = {
        let t = base.trim_end_matches(|c: char| c.is_ascii_digit());
        if t.len() < base.len() && t.ends_with(|c: char| c.is_whitespace()) { t.trim_end().to_string() } else { base.to_string() }
    };
    let mut k = if stem == "Artboard" { all.len() + 1 } else { 2 };
    loop {
        let n = format!("{stem} {k}");
        if !names.contains(&n.to_lowercase()) {
            return n;
        }
        k += 1;
    }
}

/// `nextSpot`: where a new artboard of this width goes: to the right of everything, lined up with the top.
pub fn next_spot(doc: &Value, w: f64) -> (f64, f64) {
    let (x, y, bw, _) = all_bounds(doc);
    (x + bw + gap_for(w), y)
}

/// What `addArtboard` is told (everything optional).
#[derive(Clone, Debug, Default)]
pub struct NewBoard {
    pub name: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// `None`: like the open one. `Some(None)`: no colour.
    pub background: Option<Option<String>>,
    pub length: Option<f64>,
    pub fps: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

/// `addArtboard`: adds an empty artboard with one layer (a pixel layer at the open artboard's art pixel size when that's pixel
/// art). It sizes and colours itself like the open one unless told otherwise. Returns its id; it isn't opened.
pub fn add_artboard(d: &mut Value, o: &NewBoard) -> String {
    ensure_artboards(d);
    let w = 1f64.max(round(o.width.unwrap_or_else(|| f(d, "width"))));
    let h = 1f64.max(round(o.height.unwrap_or_else(|| f(d, "height"))));
    let px = list(d, "layers").iter().find(|l| s(l, "kind") == Some("pixel")).cloned();
    let shared = has(d, "sharedLayers");
    // With shared layers a new artboard is the same stack with nothing drawn on it yet.
    let layers: Vec<Value> = if shared {
        vec![]
    } else {
        vec![match &px {
            Some(p) => new_pixel_layer("Layer 1", f(p, "pixelSize")),
            None => new_vector_layer("Layer 1"),
        }]
    };
    let spot = next_spot(d, w);
    let id = uid("ab");
    let name = match &o.name {
        Some(n) => n.clone(),
        None => fresh_name(d, "Artboard"),
    };
    let background = match &o.background {
        Some(b) => b.clone().map(Value::String).unwrap_or(Value::Null),
        None => d.get("background").cloned().unwrap_or(Value::Null),
    };
    let mut c = Map::new();
    c.insert("width".into(), num(w));
    c.insert("height".into(), num(h));
    c.insert("background".into(), background);
    c.insert("length".into(), num(1f64.max(round(o.length.unwrap_or_else(|| f(d, "length"))))));
    c.insert("layers".into(), Value::Array(layers));
    if shared {
        c.insert("cels".into(), Value::Object(Map::new()));
    } else {
        c.insert("fps".into(), num(1f64.max(round(o.fps.unwrap_or_else(|| f(d, "fps"))))));
    }
    c.insert("clips".into(), Value::Array(vec![]));
    c.insert("markers".into(), Value::Array(vec![]));
    let mut a = Map::new();
    a.insert("id".into(), Value::String(id.clone()));
    a.insert("name".into(), Value::String(name));
    a.insert("x".into(), num(round(o.x.unwrap_or(spot.0))));
    a.insert("y".into(), num(round(o.y.unwrap_or(spot.1))));
    a.insert("content".into(), Value::Object(c));
    boards_mut(d).push(Value::Object(a));
    id
}

/// A copy of an artboard's content with new ids for everything, and copies of its drawings (added to `d`).
fn clone_content(d: &mut Value, c: &Value, copies: &mut Vec<BlobCopy>) -> Value {
    let mut out = c.clone();
    let mut drawing_ids: HashMap<String, String> = HashMap::new();
    let mut layer_ids: HashMap<String, String> = HashMap::new();
    let mut folder_ids: HashMap<String, String> = HashMap::new();
    let shared = has(&out, "cels");
    // Shared layers keep their ids (it is the same stack); only the cels are new copies.
    if !shared {
        for l in list(&out, "layers") {
            layer_ids.insert(s_or_empty(l, "id").to_string(), uid("l"));
        }
    }
    fn copy_folder(d: &mut Value, old: &str, ids: &mut HashMap<String, String>) -> String {
        if let Some(f) = ids.get(old) {
            return f.clone();
        }
        let f = uid("f");
        ids.insert(old.to_string(), f.clone());
        let src = d.get("folders").and_then(|x| x.get(old)).cloned().unwrap_or(Value::Null);
        let mut copy = src.clone();
        set_key(&mut copy, "id", Value::String(f.clone()));
        if let Some(parent) = s(&src, "parent").filter(|p| !p.is_empty() && d.get("folders").is_some_and(|fs| fs.get(*p).is_some_and(|x| !x.is_null()))).map(str::to_string) {
            let np = copy_folder(d, &parent, ids);
            set_key(&mut copy, "parent", Value::String(np));
        }
        if let Some(Value::Object(fs)) = d.get_mut("folders") {
            fs.insert(f.clone(), copy);
        }
        f
    }
    fn copy_cels(d: &mut Value, cels: &mut Value, ids: &mut HashMap<String, String>, copies: &mut Vec<BlobCopy>) {
        let Value::Array(cels) = cels else { return };
        for cel in cels.iter_mut() {
            set_key(cel, "id", Value::String(uid("c")));
            let old = s_or_empty(cel, "drawingId").to_string();
            let nd = match ids.get(&old) {
                Some(n) => n.clone(),
                None => {
                    let Some(src) = fl_format::packed::drawing_cloned(d, &old) else { continue };
                    let prefix: String = s_or_empty(&src, "id").chars().next().map(String::from).unwrap_or_else(|| "v".into());
                    let nd = uid(if prefix.is_empty() { "v" } else { &prefix });
                    ids.insert(old.clone(), nd.clone());
                    let mut copy = src.clone();
                    set_key(&mut copy, "id", Value::String(nd.clone()));
                    if let Some(from) = copy.get("pixels").and_then(crate::doc::blob_key).map(str::to_string) {
                        let key = format!("drawing:{nd}");
                        copies.push(BlobCopy::copy(key.clone(), Some(from)));
                        set_key(&mut copy, "pixels", serde_json::json!({"$blob": key}));
                    }
                    if let Some(Value::Object(ds)) = d.get_mut("drawings") {
                        ds.insert(nd.clone(), copy);
                    }
                    nd
                }
            };
            set_key(cel, "drawingId", Value::String(nd));
        }
    }
    let mut layers = out.get("layers").cloned().unwrap_or(Value::Array(vec![]));
    if let Value::Array(ls) = &mut layers {
        for l in ls.iter_mut() {
            if let Some(n) = layer_ids.get(s_or_empty(l, "id")) {
                set_key(l, "id", Value::String(n.clone()));
            }
            if let Some(b) = l.get("bind").filter(|b| b.is_object()).cloned() {
                let rig = s_or_empty(&b, "rig").to_string();
                if let Some(n) = layer_ids.get(&rig) {
                    let mut nb = b.clone();
                    set_key(&mut nb, "rig", Value::String(n.clone()));
                    set_key(l, "bind", nb);
                }
            }
            if let Some(fo) = s(l, "folder").filter(|x| !x.is_empty()).map(str::to_string) {
                if d.get("folders").is_some_and(|fs| fs.get(&fo).is_some_and(|x| !x.is_null())) {
                    let nf = copy_folder(d, &fo, &mut folder_ids);
                    set_key(l, "folder", Value::String(nf));
                }
            }
            if let Some(cels) = l.get_mut("cels") {
                copy_cels(d, cels, &mut drawing_ids, copies);
            }
        }
    }
    set_key(&mut out, "layers", layers);
    if let Some(Value::Object(cs)) = out.get_mut("cels") {
        for (_, cels) in cs.iter_mut() {
            copy_cels(d, cels, &mut drawing_ids, copies);
        }
    }
    let mut clip_ids: HashMap<String, String> = HashMap::new();
    if let Some(Value::Array(cl)) = out.get_mut("clips") {
        for c2 in cl.iter_mut() {
            let n = uid("clip");
            clip_ids.insert(s_or_empty(c2, "id").to_string(), n.clone());
            set_key(c2, "id", Value::String(n));
        }
    }
    if let Some(Value::Array(ms)) = out.get_mut("markers") {
        for m in ms.iter_mut() {
            set_key(m, "id", Value::String(uid("m")));
        }
    }
    if let Some(fl) = out.get("flow").filter(|f| truthy(Some(f))).cloned() {
        set_key(&mut out, "flow", remap_flow(&fl, &clip_ids));
    }
    for k in ["audio", "guides"] {
        let prefix = if k == "audio" { "au" } else { "g" };
        if let Some(Value::Array(xs)) = out.get_mut(k) {
            for x in xs.iter_mut() {
                set_key(x, "id", Value::String(uid(prefix)));
            }
        }
    }
    out
}

fn remap_flow(fl: &Value, ids: &HashMap<String, String>) -> Value {
    let map = |k: &str| ids.get(k).cloned().unwrap_or_else(|| k.to_string());
    let mut out = Map::new();
    let ts: Vec<Value> = list(fl, "transitions")
        .iter()
        .map(|t| {
            let mut n = t.clone();
            set_key(&mut n, "id", Value::String(uid("t")));
            set_key(&mut n, "from", Value::String(map(s_or_empty(t, "from"))));
            set_key(&mut n, "to", Value::String(map(s_or_empty(t, "to"))));
            n
        })
        .collect();
    out.insert("transitions".into(), Value::Array(ts));
    if let Some(st) = s(fl, "start").filter(|x| !x.is_empty()) {
        out.insert("start".into(), Value::String(map(st)));
    }
    if let Some(Value::Object(p)) = fl.get("positions") {
        out.insert("positions".into(), Value::Object(p.iter().map(|(k, v)| (map(k), v.clone())).collect()));
    }
    // What the new copy keeps of the rest of the flow, as today's `remapFlow` does not: nothing else.
    Value::Object(out)
}

/// The clip that is only the artboard's name said again: the one clip on a board, running across all of it.
pub fn whole_board_clip(clips: &[Value], length: f64) -> Option<usize> {
    (clips.len() == 1 && f(&clips[0], "start") == 0.0 && f(&clips[0], "end") == length - 1.0).then_some(0)
}

fn follows_name(clips: &[Value], length: f64, name: &str) -> bool {
    whole_board_clip(clips, length).is_some_and(|i| s(&clips[i], "name") == Some(name))
}

/// `duplicateArtboard`: a copy of an artboard (its own drawings, not shared), placed beside it. Returns the copy's id.
pub fn duplicate_artboard(d: &mut Value, id: &str, copies: &mut Vec<BlobCopy>) -> Option<String> {
    if !list(d, "editing").is_empty() {
        return None;
    }
    ensure_artboards(d);
    let i = idx_of(d, id)?;
    let src = list(d, "artboards")[i].clone();
    let base = src.get("content").filter(|c| truthy(Some(c))).cloned().unwrap_or_else(|| take_content(d));
    let mut content = clone_content(d, &base, copies);
    let nid = uid("ab");
    let name = fresh_name(d, s_or_empty(&src, "name"));
    let (sx, sy) = (f(&src, "x"), f(&src, "y"));
    // A clip that is just the artboard's name ("wave") becomes the copy's ("wave 2"), so the two don't export as one name.
    let (cw, ch, len) = (f(&content, "width"), f(&content, "height"), f(&content, "length"));
    if follows_name(list(&content, "clips"), len, s_or_empty(&src, "name")) {
        if let Some(Value::Array(cl)) = content.get_mut("clips") {
            set_key(&mut cl[0], "name", Value::String(name.clone()));
        }
    }
    // Beside the original when there's room, else after everything.
    let right = sx + cw + gap_for(cw);
    let clash = boxes(d).iter().any(|b| b.id != id && right < b.x + b.w && right + cw > b.x && sy < b.y + b.h && sy + ch > b.y);
    let (x, y) = if clash { next_spot(d, cw) } else { (right, sy) };
    let mut copy = Map::new();
    copy.insert("id".into(), Value::String(nid.clone()));
    copy.insert("name".into(), Value::String(name));
    copy.insert("x".into(), num(x));
    copy.insert("y".into(), num(if clash { y } else { sy }));
    copy.insert("content".into(), content);
    // A copy of an artboard in a folder sits beside it there.
    if let Some(f) = src.get("folder") {
        copy.insert("folder".into(), f.clone());
    }
    boards_mut(d).insert(i + 1, Value::Object(copy));
    Some(nid)
}

/// Drops the drawings nothing points at (`pruneDrawings`).
pub fn prune_drawings(d: &mut Value) {
    let gone = unused_drawings(d);
    if let Some(Value::Object(ds)) = d.get_mut("drawings") {
        for k in gone {
            ds.shift_remove(&k);
        }
    }
}

/// `deleteArtboard`: removes an artboard and the drawings only it used. The last one can't go. Opens a neighbour if it was open.
pub fn delete_artboard(d: &mut Value, id: &str) -> bool {
    if !list(d, "editing").is_empty() {
        return false;
    }
    ensure_artboards(d);
    if list(d, "artboards").len() < 2 {
        return false;
    }
    let Some(i) = idx_of(d, id) else { return false };
    // Its variations keep what they show and become plain artboards.
    for a in boards_mut(d).iter_mut() {
        if s(a, "variationOf") == Some(id) {
            del_key(a, "variationOf");
            del_key(a, "overrides");
        }
    }
    if active_id(d) == id {
        let l = list(d, "artboards");
        let next = l.get(i + 1).or_else(|| l.get(i - 1)).map(|a| s_or_empty(a, "id").to_string()).unwrap_or_default();
        switch_artboard(d, &next);
    }
    let i = idx_of(d, id).unwrap_or(i);
    boards_mut(d).remove(i);
    folders::tidy(d);
    prune_drawings(d);
    true
}

/// `renameArtboard`: renames an artboard. A clip that runs across the whole board and carries the artboard's old name is
/// renamed with it, so an export sees one name, not two.
pub fn rename_artboard(d: &mut Value, id: &str, name: &str) {
    ensure_artboards(d);
    let n = fl_format::load::js::trim(name).to_string();
    let Some(i) = idx_of(d, id) else { return };
    if n.is_empty() {
        return;
    }
    let old = s_or_empty(&list(d, "artboards")[i], "name").to_string();
    let new: String = n.chars().take(120).collect();
    set_key(&mut boards_mut(d)[i], "name", Value::String(new.clone()));
    // A variation's clips come from its original, so they are not renamed here.
    if has(&list(d, "artboards")[i], "variationOf") {
        return;
    }
    let closed = list(d, "artboards")[i].get("content").filter(|c| truthy(Some(c))).is_some();
    if closed {
        let c = boards_mut(d)[i].get_mut("content").unwrap();
        let (len, follows) = (f(c, "length"), follows_name(list(c, "clips"), f(c, "length"), &old));
        let _ = len;
        if follows {
            if let Some(Value::Array(cl)) = c.get_mut("clips") {
                set_key(&mut cl[0], "name", Value::String(new));
            }
        }
    } else if follows_name(list(d, "clips"), f(d, "length"), &old) {
        if let Some(Value::Array(cl)) = d.get_mut("clips") {
            set_key(&mut cl[0], "name", Value::String(new));
        }
    }
}

/// `setExportName`.
pub fn set_export_name(d: &mut Value, id: &str, name: &str) {
    ensure_artboards(d);
    let Some(i) = idx_of(d, id) else { return };
    let n = fl_format::load::js::trim(name).to_string();
    let a = &mut boards_mut(d)[i];
    if n.is_empty() {
        del_key(a, "exportName");
    } else {
        set_key(a, "exportName", Value::String(n.chars().take(120).collect()));
    }
}

/// `reorderArtboard`: moves an artboard to a place in the list (the order exports, the panel and "play all" use).
pub fn reorder_artboard(d: &mut Value, id: &str, to: f64) {
    ensure_artboards(d);
    let Some(i) = idx_of(d, id) else { return };
    let l = boards_mut(d);
    let a = l.remove(i);
    let at = to.max(0.0).min(l.len() as f64) as usize;
    l.insert(at, a);
    folders::tidy(d);
}

/// `moveArtboard`: puts an artboard somewhere else on the pasteboard (its drawing comes with it).
pub fn move_artboard(d: &mut Value, id: &str, x: f64, y: f64) {
    ensure_artboards(d);
    let Some(i) = idx_of(d, id) else { return };
    let a = &mut boards_mut(d)[i];
    set_key(a, "x", num(round(x)));
    set_key(a, "y", num(round(y)));
}

/// `setArtboardBackground` (the open one's is the document's own).
pub fn set_artboard_background(d: &mut Value, id: &str, color: Option<&str>) {
    ensure_artboards(d);
    let Some(i) = idx_of(d, id) else { return };
    let v = color.map(|c| Value::String(c.to_string())).unwrap_or(Value::Null);
    if list(d, "artboards")[i].get("content").is_some_and(|c| truthy(Some(c))) {
        set_key(boards_mut(d)[i].get_mut("content").unwrap(), "background", v);
    } else {
        set_key(d, "background", v);
    }
}

/// `arrangeArtboards`: lays the artboards out in a row (or a grid of `columns`), in list order, with a gap between them.
pub fn arrange_artboards(d: &mut Value, columns: usize) {
    ensure_artboards(d);
    let l = list(d, "artboards").to_vec();
    let sizes: Vec<(f64, f64)> = l.iter().map(|a| size_of(d, a)).collect();
    let cols = if columns > 0 { columns } else { l.len() };
    let gap = gap_for(sizes.iter().map(|s| s.0).fold(f64::NEG_INFINITY, f64::max));
    let mut col_w: Vec<f64> = Vec::new();
    let mut row_h: Vec<f64> = Vec::new();
    for (i, s) in sizes.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        if col_w.len() <= c {
            col_w.resize(c + 1, 0.0);
        }
        if row_h.len() <= r {
            row_h.resize(r + 1, 0.0);
        }
        col_w[c] = col_w[c].max(s.0);
        row_h[r] = row_h[r].max(s.1);
    }
    let (x0, y0) = (f(&l[0], "x"), f(&l[0], "y"));
    let bs = boards_mut(d);
    for (i, a) in bs.iter_mut().enumerate() {
        let (c, r) = (i % cols, i / cols);
        set_key(a, "x", num(x0 + col_w[..c].iter().map(|w| w + gap).sum::<f64>()));
        set_key(a, "y", num(y0 + row_h[..r].iter().map(|h| h + gap).sum::<f64>()));
    }
}

/// `shotAt`: which shot (index into the list) and frame inside it a frame of the joined film is.
pub fn shot_at(starts: &[f64], frame: f64) -> (usize, f64) {
    let mut k = 0;
    while k + 1 < starts.len() && starts[k + 1] <= frame {
        k += 1;
    }
    (k, frame - starts.get(k).copied().unwrap_or(0.0))
}

/// A short name for a number in a message ("2 boards").
pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

#[allow(dead_code)]
fn _keep(_: f64) -> f64 {
    f_or(&Value::Null, "x", 0.0)
}

/// A copy of a drawing under a new id, with its own byte array when it is pixels (asked for in `copies`).
pub fn copy_drawing_as(src: &Value, nd: &str, copies: &mut Vec<BlobCopy>) -> Value {
    let mut copy = src.clone();
    set_key(&mut copy, "id", Value::String(nd.to_string()));
    if let Some(from) = copy.get("pixels").and_then(crate::doc::blob_key).map(str::to_string) {
        let key = format!("drawing:{nd}");
        copies.push(BlobCopy::copy(key.clone(), Some(from)));
        set_key(&mut copy, "pixels", serde_json::json!({"$blob": key}));
    }
    copy
}
