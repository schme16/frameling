//! The layer edits the Layers panel makes: add, delete, duplicate, rename, move, show, lock, see-through, blend, and the folder edits that
//! a drag and a rename need. Ported from `src/timeline/edit-core.ts` and `ops.ts` (the layer part) and `src/effects/edit.ts` (folders,
//! `moveNode`, `tidyFolders`, blend). Each edit works on a plain copy of the document (so it reads like the TypeScript), and
//! [`Layers::run`] puts only what changed back through the store as one undo step with today's label.
//!
//! One module for the Layers panel and the timeline: `Layers` is what either calls. Pairs (a vector and a pixel layer made together) are
//! left to the timeline's own edits for now: here a half of a pair is a layer like any other, and one that is deleted is unlinked.

use crate::doc::{find_layer, new_pixel_layer, new_vector_layer, uid, unused_drawings};
use crate::folders::{folder_and_descendants, folder_height, folder_level, layer_folders, layer_is_under, MAX_FOLDER_DEPTH};
use crate::jv::{f, s, s_or_empty};
use crate::store::{Store, UiPatch, UpdateOpts};
use serde_json::{json, Map, Value};

/// Why an edit did nothing, in friendly words (`WHY` in `ops.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoLayer,
    LastLayer,
    NoChange,
}

impl Why {
    pub fn words(self) -> &'static str {
        match self {
            Why::NoLayer => "Add a layer first.",
            Why::LastLayer => "You need at least one layer, so this one has to stay.",
            Why::NoChange => "Nothing to change there.",
        }
    }
}

pub type Outcome = Result<Option<String>, Why>;

fn layers(doc: &Value) -> &[Value] {
    doc.get("layers").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn layers_mut(doc: &mut Value) -> &mut Vec<Value> {
    let o = doc.as_object_mut().expect("a document is an object");
    if !o.get("layers").is_some_and(Value::is_array) {
        o.insert("layers".into(), json!([]));
    }
    o.get_mut("layers").and_then(Value::as_array_mut).expect("layers")
}

fn index_of(doc: &Value, id: &str) -> Option<usize> {
    layers(doc).iter().position(|l| s(l, "id") == Some(id))
}

fn set(l: &mut Value, key: &str, v: Value) {
    if let Some(o) = l.as_object_mut() {
        o.insert(key.to_string(), v);
    }
}

fn del(l: &mut Value, key: &str) {
    if let Some(o) = l.as_object_mut() {
        o.shift_remove(key);
    }
}

// ---------------------------------------------------------------- adding

fn unique_layer_name(doc: &Value, base: &str) -> String {
    let names: Vec<&str> = layers(doc).iter().filter_map(|l| s(l, "name")).collect();
    let mut n = layers(doc).len() + 1;
    loop {
        let name = format!("{base} {n}");
        if !names.contains(&name.as_str()) {
            return name;
        }
        n += 1;
    }
}

/// Where a new layer goes: just above `above`, or on top.
fn slot_above(doc: &Value, above: Option<&str>) -> usize {
    match above.and_then(|a| index_of(doc, a)) {
        Some(i) => i + 1,
        None => layers(doc).len(),
    }
}

/// `addVectorLayer`. `merge` is Preferences > Behaviour's "new layers merge shapes".
pub fn add_vector_layer(doc: &mut Value, above: Option<&str>, merge: bool) -> String {
    let mut l = new_vector_layer(&unique_layer_name(doc, "Layer"));
    if merge {
        set(&mut l, "drawMode", json!("merge"));
    }
    let id = s_or_empty(&l, "id").to_string();
    let at = slot_above(doc, above);
    layers_mut(doc).insert(at, l);
    id
}

/// `defaultPixelSize`: the one the active (or top) pixel layer uses, else 8.
pub fn default_pixel_size(doc: &Value, above: Option<&str>) -> f64 {
    if let Some(a) = find_layer(doc, above) {
        if s(a, "kind") == Some("pixel") {
            return f(a, "pixelSize");
        }
    }
    layers(doc).iter().rev().find(|l| s(l, "kind") == Some("pixel")).map(|l| f(l, "pixelSize")).unwrap_or(8.0)
}

pub fn add_pixel_layer(doc: &mut Value, above: Option<&str>, pixel_size: Option<f64>) -> String {
    let size = pixel_size.unwrap_or_else(|| default_pixel_size(doc, above));
    let l = new_pixel_layer(&unique_layer_name(doc, "Layer"), size);
    let id = s_or_empty(&l, "id").to_string();
    let at = slot_above(doc, above);
    layers_mut(doc).insert(at, l);
    id
}

// ---------------------------------------------------------------- deleting and copying

/// A layer a pair no longer joins: its other half is a layer on its own again.
fn unlink_pair(doc: &mut Value, id: &str) {
    let other = find_layer(doc, Some(id)).and_then(|l| s(l, "pair")).map(str::to_string);
    for l in layers_mut(doc).iter_mut() {
        let lid = s_or_empty(l, "id");
        if lid == id || Some(lid) == other.as_deref() {
            del(l, "pair");
        }
    }
}

/// `deleteLayer`: the layer goes, with the drawings only it showed. The layer to pick next, or None when it is the last one.
pub fn delete_layer(doc: &mut Value, id: &str) -> Option<String> {
    let i = index_of(doc, id)?;
    if layers(doc).len() <= 1 {
        return None;
    }
    unlink_pair(doc, id);
    layers_mut(doc).remove(i);
    // One stack for every board: the layer goes from all of them.
    if doc.get("sharedLayers").is_some_and(|v| v != &json!(false)) && doc.get("editing").and_then(Value::as_array).is_none_or(Vec::is_empty) {
        if let Some(boards) = doc.get_mut("artboards").and_then(Value::as_array_mut) {
            for a in boards {
                if let Some(c) = a.get_mut("content").and_then(|c| c.get_mut("cels")).and_then(Value::as_object_mut) {
                    c.shift_remove(id);
                }
            }
        }
    }
    prune_drawings(doc);
    let ls = layers(doc);
    Some(s_or_empty(&ls[i.min(ls.len() - 1)], "id").to_string())
}

fn prune_drawings(doc: &mut Value) {
    let gone = unused_drawings(doc);
    if let Some(d) = doc.get_mut("drawings").and_then(Value::as_object_mut) {
        for id in gone {
            d.shift_remove(&id);
        }
    }
}

/// `cloneDrawing`: a copy under a new id. A pixel drawing's pixels come with it: the new key and the old one are in `blob_copies`.
fn clone_drawing(src: &Value, blob_copies: &mut Vec<(String, String)>) -> Value {
    match s(src, "kind") {
        Some("pixel") => {
            let id = uid("p");
            let mut d = src.clone();
            set(&mut d, "id", json!(id));
            let from = src.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str).map(str::to_string);
            let key = format!("drawing:{id}");
            if let Some(from) = from {
                blob_copies.push((key.clone(), from));
            }
            set(&mut d, "pixels", json!({"$blob": key}));
            d
        }
        Some("tilemap") => {
            let mut d = src.clone();
            set(&mut d, "id", json!(uid("t")));
            d
        }
        Some("camera") => json!({"id": uid("k"), "kind": "camera", "view": src.get("view").cloned().unwrap_or(Value::Null)}),
        _ => {
            let mut shapes = src.get("shapes").cloned().unwrap_or_else(|| json!([]));
            let mut renamed: Vec<(String, String)> = Vec::new();
            if let Some(a) = shapes.as_array_mut() {
                for sh in a.iter_mut() {
                    let was = s_or_empty(sh, "id").to_string();
                    if sh.get("origin").is_none() {
                        set(sh, "origin", json!(was));
                    }
                    let id = uid("s");
                    set(sh, "id", json!(id));
                    renamed.push((was, id));
                }
                for sh in a.iter_mut() {
                    if s(sh, "type") == Some("text") {
                        let src_id = sh.get("onPath").and_then(|p| p.get("source")).and_then(Value::as_str).map(str::to_string);
                        if let Some(src_id) = src_id {
                            let to = renamed.iter().find(|(a, _)| *a == src_id).map(|(_, b)| b.clone()).unwrap_or(src_id);
                            if let Some(p) = sh.get_mut("onPath") {
                                set(p, "source", json!(to));
                            }
                        }
                    }
                }
            }
            let mut d = json!({"id": uid("v"), "kind": "vector", "shapes": shapes});
            if let Some(p) = src.get("pose").filter(|p| !p.is_null()) {
                set(&mut d, "pose", p.clone());
            }
            d
        }
    }
}

/// `duplicateLayer` (a layer on its own): a full copy, drawings and all, just above it. Returns the copy's id.
pub fn duplicate_layer(doc: &mut Value, id: &str, blob_copies: &mut Vec<(String, String)>) -> Option<String> {
    let i = index_of(doc, id)?;
    let src = layers(doc)[i].clone();
    let mut copy = src.clone();
    let new_id = uid("l");
    set(&mut copy, "id", json!(new_id));
    set(&mut copy, "name", json!(format!("{} copy", s_or_empty(&src, "name"))));
    del(&mut copy, "pair");
    let mut made: Vec<(String, String)> = Vec::new();
    let mut new_drawings: Vec<Value> = Vec::new();
    if let Some(cels) = copy.get_mut("cels").and_then(Value::as_array_mut) {
        for c in cels {
            set(c, "id", json!(uid("c")));
            let from = s_or_empty(c, "drawingId").to_string();
            let to = match made.iter().find(|(a, _)| *a == from) {
                Some((_, b)) => b.clone(),
                None => {
                    let Some(d) = doc.get("drawings").and_then(|d| d.get(&from)) else { continue };
                    let nd = clone_drawing(d, blob_copies);
                    let nid = s_or_empty(&nd, "id").to_string();
                    new_drawings.push(nd);
                    made.push((from, nid.clone()));
                    nid
                }
            };
            set(c, "drawingId", json!(to));
        }
    }
    layers_mut(doc).insert(i + 1, copy);
    if let Some(d) = doc.get_mut("drawings").and_then(Value::as_object_mut) {
        for nd in new_drawings {
            d.insert(s_or_empty(&nd, "id").to_string(), nd);
        }
    }
    Some(new_id)
}

// ---------------------------------------------------------------- the simple switches

/// `renameLayer`: false for an empty name or the same one.
pub fn rename_layer(doc: &mut Value, id: &str, name: &str) -> bool {
    let n = name.trim();
    let Some(i) = index_of(doc, id) else { return false };
    let l = &mut layers_mut(doc)[i];
    if n.is_empty() || s(l, "name") == Some(n) {
        return false;
    }
    set(l, "name", json!(n));
    true
}

pub fn set_layer_visible(doc: &mut Value, id: &str, visible: bool) -> bool {
    let Some(i) = index_of(doc, id) else { return false };
    let l = &mut layers_mut(doc)[i];
    if l.get("visible").and_then(Value::as_bool) == Some(visible) {
        return false;
    }
    set(l, "visible", json!(visible));
    true
}

pub fn set_layer_locked(doc: &mut Value, id: &str, locked: bool) -> bool {
    let Some(i) = index_of(doc, id) else { return false };
    let l = &mut layers_mut(doc)[i];
    if l.get("locked").and_then(Value::as_bool) == Some(locked) {
        return false;
    }
    set(l, "locked", json!(locked));
    true
}

/// `setLayerOpacity`: 0 to 1.
pub fn set_layer_opacity(doc: &mut Value, id: &str, opacity: f64) -> bool {
    let Some(i) = index_of(doc, id) else { return false };
    let o = opacity.clamp(0.0, 1.0);
    let l = &mut layers_mut(doc)[i];
    if opacity.is_nan() || l.get("opacity").and_then(Value::as_f64) == Some(o) {
        return false;
    }
    set(l, "opacity", crate::jv::num(o));
    true
}

/// Whether a layer shows in the onion skin (missing counts as on).
pub fn set_layer_onion(doc: &mut Value, id: &str, onion: bool) -> bool {
    let Some(i) = index_of(doc, id) else { return false };
    let l = &mut layers_mut(doc)[i];
    if (l.get("onion").and_then(Value::as_bool) != Some(false)) == onion {
        return false;
    }
    if onion {
        del(l, "onion");
    } else {
        set(l, "onion", json!(false));
    }
    true
}

fn shown(l: &Value) -> bool {
    l.get("visible").and_then(Value::as_bool).unwrap_or(false)
}

/// True when this is the only layer showing (cameras do not count: they draw nothing).
pub fn is_solo(doc: &Value, id: &str) -> bool {
    let drawn: Vec<&Value> = layers(doc).iter().filter(|l| s(l, "kind") != Some("camera")).collect();
    drawn.len() >= 2 && drawn.iter().all(|l| if s(l, "id") == Some(id) { shown(l) } else { !shown(l) })
}

/// What was showing before a solo, so turning it off puts things back exactly. Kept by whoever asks for solos, for the session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoloMemory {
    pub solo_id: String,
    pub visible: Vec<(String, bool)>,
}

/// `setBlend` on a layer or a folder: normal takes the field away.
pub fn set_blend(doc: &mut Value, target: Target<'_>, mode: &str) -> bool {
    let holder = match target {
        Target::Layer(id) => index_of(doc, id).map(|i| &mut layers_mut(doc)[i]),
        Target::Folder(id) => doc.get_mut("folders").and_then(|f| f.get_mut(id)),
    };
    let Some(o) = holder else { return false };
    if o.get("blend").and_then(Value::as_str).unwrap_or("normal") == mode {
        return false;
    }
    if mode == "normal" {
        del(o, "blend");
    } else {
        set(o, "blend", json!(mode));
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    Layer(&'a str),
    Folder(&'a str),
}

/// `setFolderProps`: name, shown, see-through. False when nothing changed.
pub fn set_folder_props(doc: &mut Value, id: &str, name: Option<&str>, visible: Option<bool>, opacity: Option<f64>) -> bool {
    let Some(fo) = doc.get_mut("folders").and_then(|f| f.get_mut(id)) else { return false };
    let mut changed = false;
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        if s(fo, "name") != Some(n) {
            set(fo, "name", json!(n));
            changed = true;
        }
    }
    if let Some(v) = visible {
        if fo.get("visible").and_then(Value::as_bool) != Some(v) {
            set(fo, "visible", json!(v));
            changed = true;
        }
    }
    if let Some(o) = opacity {
        let o = o.clamp(0.0, 1.0);
        if fo.get("opacity").and_then(Value::as_f64) != Some(o) {
            set(fo, "opacity", crate::jv::num(o));
            changed = true;
        }
    }
    changed
}

/// The blend modes, in the order the panels list them: the mode as the document writes it, the plain words first, then the name other apps use,
/// then one sentence on what it is good for (`BLEND_MODES` in `src/effects/model.ts`).
pub const BLEND_MODES: &[(&str, &str, &str, &str)] = &[
    ("normal", "Normal", "Normal", "Covers what is under it, like paint."),
    ("multiply", "Darken like ink", "Multiply", "Mixes like layers of ink. White vanishes and every other colour darkens what is under it. Good for shadows."),
    ("screen", "Lighten like light", "Screen", "Mixes like beams of light. Black vanishes and every other colour lightens what is under it. Good for highlights and mist."),
    ("add", "Glow brighter", "Add", "Adds its colours to what is under it, so overlaps burn towards white. Good for fire, sparks and magic."),
    ("overlay", "Boost contrast", "Overlay", "Darks get darker and lights get lighter where it sits. Good for texture and mood."),
    ("soft-light", "Gentle light", "Soft light", "A softer Boost contrast, like a faint lamp shining on the picture."),
    ("hard-light", "Strong light", "Hard light", "A harsher Boost contrast, like a spotlight."),
    ("darken", "Keep the darker", "Darken", "Shows whichever is darker, this layer or what is under it."),
    ("lighten", "Keep the lighter", "Lighten", "Shows whichever is lighter, this layer or what is under it."),
    ("color-dodge", "Burn bright", "Colour dodge", "Brightens what is under it a lot. Good for shine and glints."),
    ("color-burn", "Burn dark", "Colour burn", "Darkens what is under it a lot, with stronger colour."),
    ("difference", "Invert where it overlaps", "Difference", "Flips colours where it overlaps. White turns things into their negative."),
    ("exclusion", "Softer invert", "Exclusion", "Like Invert where it overlaps, but greyer and gentler."),
    ("hue", "Hue only", "Hue", "Takes this layer's hue (red, blue...) and keeps the shading and strength of what is under it."),
    ("saturation", "Colourfulness only", "Saturation", "Takes how colourful this layer is. Grey makes what is under it grey."),
    ("color", "Colour only", "Colour", "Paints its colour onto the shading under it. Good for tinting a grey drawing."),
    ("linear-dodge", "Glow brighter, plain", "Linear dodge", "Adds its colours to what is under it, like Glow brighter, but see-through parts and edges mix the way Aseprite and Photoshop do. For art made there."),
    ("subtract", "Take away", "Subtract", "Takes its colours away from what is under it, so overlaps go darker and white leaves black. Good for cutting light out."),
    ("divide", "Brighten by dividing", "Divide", "Divides what is under it by its colours, so dark parts of this layer brighten what is under it a lot and white changes nothing."),
    ("luminosity", "Lightness only", "Luminosity", "Takes this layer's light and dark and keeps the colours of what is under it."),
];

/// The plain-words name of a blend mode (`blendInfo(mode).label`); an unknown mode reads as Normal.
pub fn blend_label(mode: &str) -> &'static str {
    BLEND_MODES.iter().find(|b| b.0 == mode).unwrap_or(&BLEND_MODES[0]).1
}

// ---------------------------------------------------------------- order and folders

/// `reorderLayer`: moves a layer to list index `to` (bottom first).
pub fn reorder_layer(doc: &mut Value, id: &str, to: f64) -> bool {
    let Some(from) = index_of(doc, id) else { return false };
    let n = layers(doc).len();
    let dest = ((to + 0.5).floor().max(0.0) as usize).min(n - 1);
    if from == dest {
        return false;
    }
    let l = layers_mut(doc).remove(from);
    layers_mut(doc).insert(dest, l);
    tidy_folders(doc, Some(id));
    true
}

/// `pruneFolders`: folders with no layer in them go, and a parent that is gone is let go of.
pub fn prune_folders(doc: &mut Value) {
    let Some(fs) = doc.get("folders").and_then(Value::as_object) else { return };
    let mut used: Vec<String> = Vec::new();
    for l in layers(doc) {
        for fo in layer_folders(doc, l) {
            used.push(s_or_empty(fo, "id").to_string());
        }
    }
    let ids: Vec<String> = fs.keys().cloned().collect();
    let fm = doc.get_mut("folders").and_then(Value::as_object_mut).expect("folders");
    for id in ids {
        if !used.contains(&id) {
            fm.shift_remove(&id);
        }
    }
    let keys: Vec<String> = fm.keys().cloned().collect();
    for k in keys {
        let parent = fm.get(&k).and_then(|f| s(f, "parent")).map(str::to_string);
        if parent.is_some_and(|p| !fm.contains_key(&p)) {
            if let Some(fo) = fm.get_mut(&k) {
                del(fo, "parent");
            }
        }
    }
    if fm.is_empty() {
        if let Some(o) = doc.as_object_mut() {
            o.shift_remove("folders");
        }
    }
}

/// `tidyFolders`: after a move, a layer dropped between two layers of a folder joins it; a folder that ended up in pieces keeps its longest run.
pub fn tidy_folders(doc: &mut Value, moved: Option<&str>) {
    if doc.get("folders").is_none() {
        return;
    }
    if let Some(m) = moved {
        let n = layers(doc).len();
        if let Some(i) = index_of(doc, m).filter(|i| *i > 0 && *i + 1 < n) {
            let (a, b): (Vec<String>, Vec<String>) = {
                let ls = layers(doc);
                (layer_folders(doc, &ls[i - 1]).iter().map(|f| s_or_empty(f, "id").to_string()).collect(), layer_folders(doc, &ls[i + 1]).iter().map(|f| s_or_empty(f, "id").to_string()).collect())
            };
            let mut k = 0;
            while k < a.len() && k < b.len() && a[k] == b[k] {
                k += 1;
            }
            let cur = layers(doc)[i].get("folder").and_then(Value::as_str).map(str::to_string);
            let l = &mut layers_mut(doc)[i];
            if k > 0 {
                set(l, "folder", json!(a[k - 1]));
            } else if let Some(c) = cur {
                if !a.contains(&c) && !b.contains(&c) {
                    del(l, "folder");
                }
            }
        }
    }
    // Deepest folders first, so the ones inside are whole before the ones around them are looked at.
    let mut ids: Vec<String> = doc.get("folders").and_then(Value::as_object).map(|o| o.keys().cloned().collect()).unwrap_or_default();
    ids.sort_by_key(|id| std::cmp::Reverse(folder_level(doc, id)));
    for id in ids {
        if doc.get("folders").and_then(|f| f.get(&id)).is_none() {
            continue;
        }
        let n = layers(doc).len();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut start: Option<usize> = None;
        for k in 0..=n {
            let inside = k < n && layer_is_under(doc, &layers(doc)[k], &id);
            if inside && start.is_none() {
                start = Some(k);
            }
            if !inside {
                if let Some(st) = start.take() {
                    runs.push((st, k - st));
                }
            }
        }
        if runs.len() < 2 {
            continue;
        }
        let mut keep = runs[0];
        for r in &runs {
            if r.1 > keep.1 {
                keep = *r;
            }
        }
        let fparent = doc["folders"][&id].get("parent").and_then(Value::as_str).map(str::to_string);
        for r in runs {
            if r == keep {
                continue;
            }
            for k in r.0..r.0 + r.1 {
                let chain: Vec<String> = layer_folders(doc, &layers(doc)[k]).iter().map(|x| s_or_empty(x, "id").to_string()).collect();
                let Some(at) = chain.iter().position(|x| *x == id) else { continue };
                if let Some(holder) = chain.get(at + 1) {
                    if let Some(h) = doc.get_mut("folders").and_then(|f| f.get_mut(holder)) {
                        match &fparent {
                            Some(p) => set(h, "parent", json!(p)),
                            None => del(h, "parent"),
                        }
                    }
                } else {
                    let l = &mut layers_mut(doc)[k];
                    match &fparent {
                        Some(p) => set(l, "folder", json!(p)),
                        None => del(l, "folder"),
                    }
                }
            }
        }
    }
    prune_folders(doc);
}

/// A layer or a folder (with everything in it), as something to move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Layer(String),
    Folder(String),
}

/// Where a drop lands next to its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Above,
    Below,
    Into,
    IntoBottom,
}

fn node_layer_ids(doc: &Value, n: &Node) -> Vec<String> {
    match n {
        Node::Layer(id) => vec![id.clone()],
        Node::Folder(id) => layers(doc).iter().filter(|l| layer_is_under(doc, l, id)).map(|l| s_or_empty(l, "id").to_string()).collect(),
    }
}

/// `moveNode`: a layer, or a folder with everything in it, next to another layer or folder (above or below it, at its level) or into a
/// folder. One undo step for a drag. False when it cannot (onto itself, into its own insides, too deep).
pub fn move_node(doc: &mut Value, drag: &Node, target: &Node, drop: Drop) -> bool {
    let ids = node_layer_ids(doc, drag);
    if ids.is_empty() {
        return false;
    }
    let tids = node_layer_ids(doc, target);
    if tids.is_empty() {
        return false;
    }
    if let Node::Layer(t) = target {
        if ids.contains(t) {
            return false;
        }
    }
    if let (Node::Folder(d), Node::Folder(t)) = (drag, target) {
        if folder_and_descendants(doc.get("folders"), d).contains(t) {
            return false;
        }
    }
    let tparent: Option<String> = match target {
        Node::Layer(t) => find_layer(doc, Some(t)).and_then(|l| s(l, "folder")).map(str::to_string),
        Node::Folder(t) => doc.get("folders").and_then(|f| f.get(t)).and_then(|f| s(f, "parent")).map(str::to_string),
    };
    let into = matches!(drop, Drop::Into | Drop::IntoBottom);
    if into && !matches!(target, Node::Folder(_)) {
        return false;
    }
    let parent: Option<String> = if into {
        match target {
            Node::Folder(t) => Some(t.clone()),
            _ => None,
        }
    } else {
        tparent.filter(|p| doc.get("folders").and_then(|f| f.get(p)).is_some())
    };
    if let (Node::Folder(d), Some(p)) = (drag, &parent) {
        if folder_level(doc, p) + 1 + folder_height(doc.get("folders"), d) > MAX_FOLDER_DEPTH {
            return false;
        }
    }
    let old: Vec<Value> = layers(doc).to_vec();
    let block: Vec<Value> = old.iter().filter(|l| ids.iter().any(|i| i == s_or_empty(l, "id"))).cloned().collect();
    let rest: Vec<(usize, Value)> = old.iter().cloned().enumerate().filter(|(_, l)| !ids.iter().any(|i| i == s_or_empty(l, "id"))).collect();
    let where0: Vec<usize> = old.iter().enumerate().filter(|(_, l)| tids.iter().any(|t| t == s_or_empty(l, "id"))).map(|(i, _)| i).collect();
    let lo = *where0.iter().min().expect("the target is in the list") as i64;
    let hi = *where0.iter().max().expect("the target is in the list") as i64;
    let limit = if matches!(drop, Drop::Above | Drop::Into) { hi } else { lo - 1 };
    let index = rest.iter().filter(|(i, _)| (*i as i64) <= limit).count();
    let mut next: Vec<Value> = Vec::with_capacity(old.len());
    next.extend(rest[..index].iter().map(|(_, l)| l.clone()));
    next.extend(block.iter().cloned());
    next.extend(rest[index..].iter().map(|(_, l)| l.clone()));
    let was: Option<String> = match drag {
        Node::Layer(_) => block.first().and_then(|b| s(b, "folder")).map(str::to_string),
        Node::Folder(d) => doc.get("folders").and_then(|f| f.get(d)).and_then(|f| s(f, "parent")).map(str::to_string),
    };
    let moved = next.iter().zip(old.iter()).any(|(a, b)| s(a, "id") != s(b, "id"));
    if !moved && was == parent {
        return false;
    }
    *layers_mut(doc) = next;
    match drag {
        Node::Layer(_) => {
            for l in layers_mut(doc).iter_mut() {
                if ids.iter().any(|i| i == s_or_empty(l, "id")) {
                    match &parent {
                        Some(p) => set(l, "folder", json!(p)),
                        None => del(l, "folder"),
                    }
                }
            }
        }
        Node::Folder(d) => {
            if let Some(fo) = doc.get_mut("folders").and_then(|f| f.get_mut(d)) {
                match &parent {
                    Some(p) => set(fo, "parent", json!(p)),
                    None => del(fo, "parent"),
                }
            }
        }
    }
    tidy_folders(doc, None);
    true
}

/// `stepLayer` for a layer that is not in or beside a folder: one place up or down.
pub fn step_layer(doc: &mut Value, id: &str, up: bool) -> bool {
    let Some(i) = index_of(doc, id) else { return false };
    let to = if up { i as f64 + 1.0 } else { i as f64 - 1.0 };
    if to < 0.0 || to >= layers(doc).len() as f64 {
        return false;
    }
    reorder_layer(doc, id, to)
}

// ---------------------------------------------------------------- the store side

/// The edits above as undo steps on a store, with today's labels. Each reads the document, changes a copy and writes back only the
/// keys that changed, so a click on the eye costs one layer list, not the drawings.
pub struct Layers<'a> {
    pub store: &'a mut Store,
    /// Preferences > Behaviour: new vector layers merge shapes.
    pub new_layers_merge: bool,
}

impl<'a> Layers<'a> {
    pub fn new(store: &'a mut Store) -> Layers<'a> {
        Layers { store, new_layers_merge: false }
    }

    /// The layer an edit goes to when none is named: the active one, or the top one.
    pub fn current_layer_id(&self) -> Option<String> {
        let doc = self.store.doc();
        find_layer(doc, self.store.ui().active_layer_id.as_deref()).or_else(|| layers(doc).last()).and_then(|l| s(l, "id")).map(str::to_string)
    }

    /// Runs `edit` on a copy of the document; when it says it did something, the keys that changed go back as one step.
    fn run<T>(&mut self, label: &str, coalesce: Option<String>, edit: impl FnOnce(&mut Value, &mut Vec<(String, String)>) -> Option<T>) -> Option<T> {
        let before = self.store.doc().clone();
        let mut after = before.clone();
        let mut copies: Vec<(String, String)> = Vec::new();
        let out = edit(&mut after, &mut copies)?;
        if after == before {
            return Some(out);
        }
        for (to, from) in &copies {
            let bytes = self.store.blobs.get(from).cloned().unwrap_or_default();
            self.store.blobs.insert(to.clone(), bytes);
        }
        self.store.update(label, |d| commit(d, &before, &after), UpdateOpts { coalesce, ..Default::default() });
        Some(out)
    }

    fn activate(&mut self, id: &str) {
        self.store.set_ui(UiPatch { active_layer_id: Some(Some(id.to_string())), ..Default::default() });
    }

    pub fn add_vector_layer(&mut self, above: Option<Option<&str>>) -> Outcome {
        let above = match above {
            Some(a) => a.map(str::to_string),
            None => self.current_layer_id(),
        };
        let merge = self.new_layers_merge;
        let id = self.run("Add vector layer", None, |d, _| Some(add_vector_layer(d, above.as_deref(), merge))).expect("adding always works");
        self.activate(&id);
        Ok(Some(id))
    }

    pub fn add_pixel_layer(&mut self, above: Option<Option<&str>>, pixel_size: Option<f64>) -> Outcome {
        let above = match above {
            Some(a) => a.map(str::to_string),
            None => self.current_layer_id(),
        };
        let id = self.run("Add pixel layer", None, |d, _| Some(add_pixel_layer(d, above.as_deref(), pixel_size))).expect("adding always works");
        self.activate(&id);
        Ok(Some(id))
    }

    pub fn delete_layer(&mut self, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Err(Why::NoLayer) };
        if find_layer(self.store.doc(), Some(&id)).is_none() {
            return Err(Why::NoLayer);
        }
        let Some(next) = self.run("Delete layer", None, |d, _| delete_layer(d, &id)) else { return Err(Why::LastLayer) };
        if self.store.ui().active_layer_id.as_deref() == Some(id.as_str()) {
            self.activate(&next);
        }
        Ok(None)
    }

    pub fn duplicate_layer(&mut self, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Err(Why::NoLayer) };
        let Some(copy) = self.run("Duplicate layer", None, |d, copies| duplicate_layer(d, &id, copies)) else { return Err(Why::NoLayer) };
        self.activate(&copy);
        Ok(Some(copy))
    }

    fn simple(&mut self, label: &str, coalesce: Option<String>, edit: impl FnOnce(&mut Value) -> bool) -> Outcome {
        match self.run(label, coalesce, |d, _| if edit(d) { Some(()) } else { None }) {
            Some(()) => Ok(None),
            None => Err(Why::NoChange),
        }
    }

    pub fn rename_layer(&mut self, id: &str, name: &str) -> Outcome {
        self.simple("Rename layer", None, |d| rename_layer(d, id, name))
    }

    /// Moves a layer to list index `to` (bottom first).
    pub fn reorder_layer(&mut self, id: &str, to: f64) -> Outcome {
        self.simple("Move layer", None, |d| reorder_layer(d, id, to))
    }

    pub fn step_layer(&mut self, up: bool, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Err(Why::NoLayer) };
        self.simple(if up { "Move layer up" } else { "Move layer down" }, None, |d| step_layer(d, &id, up))
    }

    pub fn set_layer_visible(&mut self, id: &str, visible: bool) -> Outcome {
        self.simple(if visible { "Show layer" } else { "Hide layer" }, None, |d| set_layer_visible(d, id, visible))
    }

    pub fn set_layer_locked(&mut self, id: &str, locked: bool) -> Outcome {
        self.simple(if locked { "Lock layer" } else { "Unlock layer" }, None, |d| set_layer_locked(d, id, locked))
    }

    /// Drag a slider and it is one undo step.
    pub fn set_layer_opacity(&mut self, id: &str, opacity: f64) -> Outcome {
        self.simple("Change layer opacity", Some(format!("layer-opacity:{id}")), |d| set_layer_opacity(d, id, opacity))
    }

    /// The blend mode of a layer or folder; `label` is the mode's plain-words name (`Blend mode: Darken like ink`).
    pub fn set_layer_onion(&mut self, id: &str, onion: bool) -> Outcome {
        self.simple(if onion { "Show layer in onion skin" } else { "Leave layer out of onion skin" }, None, |d| set_layer_onion(d, id, onion))
    }

    /// Shows only this layer, or (when it already is the only one) brings the others back. One undo step.
    pub fn toggle_solo(&mut self, id: &str, memory: &mut Option<SoloMemory>) {
        if find_layer(self.store.doc(), Some(id)).is_none() {
            return;
        }
        if is_solo(self.store.doc(), id) {
            let saved = memory.take().filter(|m| m.solo_id == id).map(|m| m.visible);
            self.run("Show the other layers again", None, |d, _| {
                for l in layers_mut(d).iter_mut() {
                    let v = match &saved {
                        Some(sv) => sv.iter().find(|(k, _)| k == s_or_empty(l, "id")).map(|(_, v)| *v).unwrap_or(true),
                        None => true,
                    };
                    set(l, "visible", json!(v));
                }
                Some(())
            });
            return;
        }
        *memory = Some(SoloMemory { solo_id: id.to_string(), visible: layers(self.store.doc()).iter().map(|l| (s_or_empty(l, "id").to_string(), shown(l))).collect() });
        self.run("Show only this layer", None, |d, _| {
            for l in layers_mut(d).iter_mut() {
                let is_it = s(l, "id") == Some(id);
                if is_it {
                    set(l, "visible", json!(true));
                } else if s(l, "kind") != Some("camera") {
                    set(l, "visible", json!(false));
                }
            }
            Some(())
        });
    }

    pub fn set_blend(&mut self, target: Target<'_>, mode: &str, label: &str) -> Outcome {
        self.simple(&format!("Blend mode: {label}"), None, |d| set_blend(d, target, mode))
    }

    pub fn rename_folder(&mut self, id: &str, name: &str) -> Outcome {
        self.simple("Rename folder", None, |d| set_folder_props(d, id, Some(name), None, None))
    }

    pub fn set_folder_visible(&mut self, id: &str, visible: bool) -> Outcome {
        self.simple(if visible { "Show folder" } else { "Hide folder" }, None, |d| set_folder_props(d, id, None, Some(visible), None))
    }

    pub fn set_folder_opacity(&mut self, id: &str, opacity: f64) -> Outcome {
        self.simple("Change folder opacity", Some(format!("folder-opacity:{id}")), |d| set_folder_props(d, id, None, None, Some(opacity)))
    }

    /// A drag in the list.
    pub fn move_node(&mut self, drag: &Node, target: &Node, drop: Drop) -> Outcome {
        let word = match drag {
            Node::Layer(_) => "layer",
            Node::Folder(_) => "folder",
        };
        self.simple(&format!("Move {word}"), None, |d| move_node(d, drag, target, drop))
    }
}

/// Writes what differs between two copies of the document back through the draft: the layer list and the folders as a whole, the
/// drawings table entry by entry (so a pixel drawing the edit did not touch is not put aside).
fn commit(d: &mut crate::Draft, before: &Value, after: &Value) {
    for key in ["layers", "folders", "artboards"] {
        if before.get(key) != after.get(key) {
            d.put_key(&[], key, after.get(key).cloned());
        }
    }
    let (b, a) = (before.get("drawings").and_then(Value::as_object), after.get("drawings").and_then(Value::as_object));
    let empty = Map::new();
    let (b, a) = (b.unwrap_or(&empty), a.unwrap_or(&empty));
    let drawings = fl_format::patch::Seg::Key("drawings".into());
    for (k, v) in a {
        if b.get(k) != Some(v) {
            d.put_key(std::slice::from_ref(&drawings), k, Some(v.clone()));
        }
    }
    for k in b.keys() {
        if !a.contains_key(k) {
            d.put_key(std::slice::from_ref(&drawings), k, None);
        }
    }
}
