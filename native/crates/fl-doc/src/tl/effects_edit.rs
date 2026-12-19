//! The layer, folder and mask edits of `src/effects/edit.ts`: masks and clipping, putting layers in folders, moving layers and
//! folders about, and keeping every folder in one piece. The maths works on a small document of just `layers` and `folders`
//! (`with_stack` makes one from the draft and writes it back), as the TypeScript works on `doc.layers` and `doc.folders`.

use serde_json::{json, Map, Value};

use super::*;
use crate::doc::{new_pixel_layer, new_vector_layer, uid};
use crate::draft::Draft;
use crate::folders::{folder_and_descendants, folder_chain, folder_height, folder_level, layer_folders, layer_is_under, layers_under, MAX_FOLDER_DEPTH};
use crate::jv::{has, list, s, s_or_empty};
use pairs_edit::{half_together, Side};

// ---------------------------------------------------------------- working on the stack

/// Runs `f` on a document of just the layers and folders, and writes what it left back into the draft.
pub fn with_stack<R>(d: &mut Draft, f: impl FnOnce(&mut Value) -> R) -> R {
    let mut doc = Value::Object(Map::new());
    set_val(&mut doc, "layers", d.doc().get("layers").cloned().unwrap_or(Value::Array(vec![])));
    if let Some(fl) = d.doc().get("folders").filter(|f| !f.is_null()) {
        set_val(&mut doc, "folders", fl.clone());
    }
    let out = f(&mut doc);
    if let Some(slot) = d.at(&crate::path!["layers"]) {
        *slot = doc.get("layers").cloned().unwrap_or(Value::Array(vec![]));
    }
    d.put_key(&[], "folders", doc.get("folders").cloned());
    out
}

/// A stack as a `Draft` recipe sees it, for the pairs' calls that take a draft: runs `f` on the draft itself.
fn layers_vec(doc: &mut Value) -> &mut Vec<Value> {
    match doc.get_mut("layers") {
        Some(Value::Array(a)) => a,
        _ => unreachable!("the stack has layers"),
    }
}

fn index_of(doc: &Value, id: &str) -> Option<usize> {
    list(doc, "layers").iter().position(|l| id_of(l) == id)
}

fn layer_mut<'a>(doc: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    layers_vec(doc).iter_mut().find(|l| id_of(l) == id)
}

fn folders_mut(doc: &mut Value) -> &mut Map<String, Value> {
    if !doc.get("folders").is_some_and(Value::is_object) {
        set_val(doc, "folders", Value::Object(Map::new()));
    }
    match doc.get_mut("folders") {
        Some(Value::Object(o)) => o,
        _ => unreachable!(),
    }
}

fn folder_ids_of(doc: &Value, l: &Value) -> Vec<String> {
    layer_folders(doc, l).iter().map(|f| id_of(f).to_string()).collect()
}

/// `gatherHalf` on a stack.
fn gather(doc: &mut Value, moved_id: &str, other_id: &str, side: Side) {
    let layers = layers_vec(doc);
    let (Some(_), Some(from)) = (layers.iter().position(|l| id_of(l) == moved_id), layers.iter().position(|l| id_of(l) == other_id)) else { return };
    let mut other = layers.remove(from);
    let at = layers.iter().position(|l| id_of(l) == moved_id).unwrap();
    match s(&layers[at], "folder").filter(|f| !f.is_empty()).map(str::to_string) {
        Some(f) => set_val(&mut other, "folder", Value::String(f)),
        None => del(&mut other, "folder"),
    }
    layers.insert(if side == Side::Below { at } else { at + 1 }, other);
}

// ---------------------------------------------------------------- clipping and masks

/// `setClip`.
pub fn set_clip(doc: &mut Value, layer_id: &str, on: bool) -> bool {
    let Some(l) = layer_mut(doc, layer_id) else { return false };
    if has(l, "clipToBelow") == on {
        return false;
    }
    if on {
        set_val(l, "clipToBelow", Value::Bool(true));
        del(l, "mask");
    } else {
        del(l, "clipToBelow");
    }
    true
}

/// `setMask`.
pub fn set_mask(doc: &mut Value, layer_id: &str, mode: Option<&str>) -> bool {
    let Some(l) = layer_mut(doc, layer_id) else { return false };
    if s(l, "mask") == mode {
        return false;
    }
    match mode {
        Some(m) => {
            set_val(l, "mask", Value::String(m.to_string()));
            del(l, "clipToBelow");
        }
        None => del(l, "mask"),
    }
    true
}

/// `useAsMask`: makes a layer a mask. Inside a folder it masks the folder's layers under it. On its own it gets a folder first,
/// holding it and either the one layer under it (`all` false) or every layer under it, so it can't reach further than meant.
/// Returns None when nothing changed; `Some(folder)` where the folder is the one it made.
pub fn use_as_mask(doc: &mut Value, layer_id: &str, all: bool, mode: &str) -> Option<Option<String>> {
    let i = index_of(doc, layer_id)?;
    let layers = list(doc, "layers");
    let l = &layers[i];
    if s(l, "folder").is_none_or(str::is_empty) && i > 0 {
        let mut from = i - 1;
        if all {
            while from > 0 && s(&layers[from - 1], "folder").is_none_or(str::is_empty) {
                from -= 1;
            }
        }
        let ids: Vec<String> = layers[from..=i].iter().filter(|x| s(x, "folder").is_none_or(str::is_empty)).map(|x| id_of(x).to_string()).collect();
        let name = format!("Masked by {}", s_or_empty(l, "name"));
        let folder = make_folder(doc, &ids, Some(&name));
        set_mask(doc, layer_id, Some(mode));
        return Some(folder);
    }
    if !set_mask(doc, layer_id, Some(mode)) {
        return None;
    }
    Some(None)
}

/// `addMask`: gives a layer a mask of its own: a new empty layer just above it, in a folder with it so the mask cuts only that
/// layer. Returns the mask's id (and the folder when it made one).
pub fn add_mask(doc: &mut Value, layer_id: &str, mode: &str) -> Option<(String, Option<String>)> {
    let i = index_of(doc, layer_id)?;
    let base = list(doc, "layers")[i].clone();
    if has(&base, "mask") || s(&base, "kind") == Some("camera") {
        return None;
    }
    let names: std::collections::HashSet<String> = list(doc, "layers").iter().map(|l| s_or_empty(l, "name").to_string()).collect();
    let bname = s_or_empty(&base, "name");
    let mut name = format!("Mask for {bname}");
    let mut n = 2;
    while names.contains(&name) {
        name = format!("Mask for {bname} {n}");
        n += 1;
    }
    let mut m = if s(&base, "kind") == Some("pixel") { new_pixel_layer(&name, crate::jv::f(&base, "pixelSize")) } else { new_vector_layer(&name) };
    set_val(&mut m, "mask", Value::String(mode.to_string()));
    if let Some(f) = s(&base, "folder").filter(|f| !f.is_empty()) {
        set_val(&mut m, "folder", Value::String(f.to_string()));
    }
    let mid = id_of(&m).to_string();
    layers_vec(doc).insert(i + 1, m);
    // Alone at the bottom of its folder, the mask can join it. Otherwise the pair gets a folder of their own, so the mask does
    // not reach the layers under it.
    let f = s(&base, "folder").filter(|f| !f.is_empty());
    let layers = list(doc, "layers");
    let alone = f.is_some_and(|f| {
        !layers.iter().enumerate().any(|(k, l)| id_of(l) != mid && id_of(l) != id_of(&base) && s(l, "folder") == Some(f) && k < i)
            && !doc.get("folders").and_then(Value::as_object).is_some_and(|fs| fs.values().any(|x| s(x, "parent") == Some(f)))
    });
    if alone {
        return Some((mid, None));
    }
    let folder = make_folder(doc, &[id_of(&base).to_string(), mid.clone()], Some(&format!("Masked: {bname}")));
    Some((mid, folder))
}

/// `setMaskOn`: turns a mask on or off without losing it. An off mask is hidden: not drawn, and it cuts nothing.
pub fn set_mask_on(doc: &mut Value, layer_id: &str, on: bool) -> bool {
    let Some(l) = layer_mut(doc, layer_id) else { return false };
    if !has(l, "mask") || has(l, "visible") == on {
        return false;
    }
    set_val(l, "visible", Value::Bool(on));
    true
}

/// `flipMask`: swaps what a mask does: shows inside its drawing becomes hides inside it, and back.
pub fn flip_mask(doc: &mut Value, layer_id: &str) -> bool {
    let Some(l) = layer_mut(doc, layer_id) else { return false };
    if !has(l, "mask") {
        return false;
    }
    let next = if s(l, "mask") == Some("show") { "hide" } else { "show" };
    set_val(l, "mask", Value::String(next.to_string()));
    true
}

/// `masksThatLeft`: masks that were in a folder and are not any more. Their mask now reaches further than it did.
pub fn masks_that_left(before: &Value, after: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for l in list(before, "layers") {
        let Some(was) = s(l, "folder").filter(|f| !f.is_empty()) else { continue };
        if !has(l, "mask") {
            continue;
        }
        let Some(now) = list(after, "layers").iter().find(|x| id_of(x) == id_of(l)) else { continue };
        if !has(now, "mask") {
            continue;
        }
        if !folder_chain(after.get("folders"), s(now, "folder")).iter().any(|f| id_of(f) == was) {
            out.push(id_of(l).to_string());
        }
    }
    out
}

// ---------------------------------------------------------------- folders

/// `makeFolder`: puts layers in a new folder. They're gathered next to each other, just under the topmost of them, keeping their
/// order. Layers already in another folder leave it, and the new folder sits in the folder they all share.
pub fn make_folder(doc: &mut Value, layer_ids: &[String], name: Option<&str>) -> Option<String> {
    let mut set: Vec<String> = layer_ids.to_vec();
    // A pair goes into a folder whole.
    {
        let layers = list(doc, "layers");
        for l in layers {
            if set.iter().any(|x| x == id_of(l)) {
                if let Some(o) = half_together(layers, l) {
                    if !set.iter().any(|x| x == id_of(o)) {
                        set.push(id_of(o).to_string());
                    }
                }
            }
        }
    }
    let picked: Vec<Value> = list(doc, "layers").iter().filter(|l| set.iter().any(|x| x == id_of(l))).cloned().collect();
    if picked.is_empty() {
        return None;
    }
    let id = uid("f");
    let n = doc.get("folders").and_then(Value::as_object).map_or(0, Map::len) + 1;
    // The folder every picked layer is in, as deep as they all agree.
    let chains: Vec<Vec<String>> = picked.iter().map(|l| folder_ids_of(doc, l)).collect();
    let mut common = chains[0].clone();
    for c in &chains {
        let mut k = 0;
        while k < common.len() && k < c.len() && common[k] == c[k] {
            k += 1;
        }
        common.truncate(k);
    }
    // Keep within the depth cap: a layer too deep to get a folder of its own makes it beside its folder instead.
    if common.len() >= MAX_FOLDER_DEPTH {
        common.truncate(MAX_FOLDER_DEPTH - 1);
    }
    let mut folder = json!({"id": id, "name": name.map(str::to_string).unwrap_or_else(|| format!("Folder {n}")), "visible": true, "opacity": 1});
    if let Some(p) = common.last() {
        set_val(&mut folder, "parent", Value::String(p.clone()));
    }
    folders_mut(doc).insert(id.clone(), folder);
    let layers = list(doc, "layers");
    let top = picked.iter().filter_map(|p| layers.iter().position(|l| id_of(l) == id_of(p))).max().unwrap_or(0);
    let rest: Vec<Value> = layers.iter().filter(|l| !set.iter().any(|x| x == id_of(l))).cloned().collect();
    let before = layers[..=top].iter().filter(|l| !set.iter().any(|x| x == id_of(l))).count();
    let mut picked = picked;
    for l in picked.iter_mut() {
        set_val(l, "folder", Value::String(id.clone()));
    }
    let mut next: Vec<Value> = rest[..before].to_vec();
    next.extend(picked);
    next.extend(rest[before..].iter().cloned());
    *layers_vec(doc) = next;
    tidy_folders_doc(doc, None);
    Some(id)
}

/// Puts a folder in a new folder of its own, where it was. Returns the new folder's id, or None when the folder is gone or that would
/// go too deep.
pub fn wrap_folder(doc: &mut Value, folder_id: &str) -> Option<String> {
    let parent = {
        let f = doc.get("folders").and_then(|fs| fs.get(folder_id)).filter(|f| !f.is_null())?;
        s(f, "parent").filter(|p| !p.is_empty()).map(str::to_string)
    };
    if folder_level(doc, folder_id) + folder_height(doc.get("folders"), folder_id) >= MAX_FOLDER_DEPTH {
        return None;
    }
    let id = uid("f");
    let n = doc.get("folders").and_then(Value::as_object).map_or(0, Map::len) + 1;
    let mut made = json!({"id": id, "name": format!("Folder {n}"), "visible": true, "opacity": 1});
    if let Some(p) = parent {
        set_val(&mut made, "parent", Value::String(p));
    }
    folders_mut(doc).insert(id.clone(), made);
    set_val(&mut folders_mut(doc)[folder_id], "parent", Value::String(id.clone()));
    Some(id)
}

/// `ungroupFolder`: takes the layers out of a folder and removes it. The layers, and any folders inside it, move up into the
/// folder it was in (or the stage).
pub fn ungroup_folder(doc: &mut Value, folder_id: &str) -> bool {
    let Some(f) = doc.get("folders").and_then(|fs| fs.get(folder_id)).filter(|f| !f.is_null()).cloned() else { return false };
    let parent = s(&f, "parent").filter(|p| !p.is_empty()).map(str::to_string);
    for l in layers_vec(doc).iter_mut() {
        if s(l, "folder") == Some(folder_id) {
            match &parent {
                Some(p) => set_val(l, "folder", Value::String(p.clone())),
                None => del(l, "folder"),
            }
        }
    }
    for o in folders_mut(doc).values_mut() {
        if s(o, "parent") == Some(folder_id) {
            match &parent {
                Some(p) => set_val(o, "parent", Value::String(p.clone())),
                None => del(o, "parent"),
            }
        }
    }
    folders_mut(doc).shift_remove(folder_id);
    if folders_mut(doc).is_empty() {
        del(doc, "folders");
    }
    true
}

/// What `setFolderProps` is asked to change.
#[derive(Default, Clone, Debug)]
pub struct FolderProps {
    pub name: Option<String>,
    pub visible: Option<bool>,
    pub opacity: Option<f64>,
}

/// `setFolderProps`.
pub fn set_folder_props(doc: &mut Value, folder_id: &str, props: &FolderProps) -> bool {
    if !doc.get("folders").and_then(|fs| fs.get(folder_id)).is_some_and(|f| !f.is_null()) {
        return false;
    }
    let f = folders_mut(doc).get_mut(folder_id).unwrap();
    let mut changed = false;
    if let Some(name) = &props.name {
        let n = trim_js(name);
        if !n.is_empty() && s(f, "name") != Some(n.as_str()) {
            set_val(f, "name", Value::String(n));
            changed = true;
        }
    }
    if let Some(v) = props.visible {
        if has(f, "visible") != v {
            set_val(f, "visible", Value::Bool(v));
            changed = true;
        }
    }
    if let Some(o) = props.opacity {
        let o = 0f64.max(1f64.min(o));
        if f.get("opacity").and_then(Value::as_f64) != Some(o) {
            set_num(f, "opacity", o);
            changed = true;
        }
    }
    changed
}

/// `moveLayerInto`: moves a layer to array index `to`, joining `folder` (or leaving its folder with None). One step for a drag.
pub fn move_layer_into(doc: &mut Value, layer_id: &str, to: f64, folder: Option<&str>) -> bool {
    let Some(from) = index_of(doc, layer_id) else { return false };
    let n = list(doc, "layers").len();
    let dest = 0f64.max(((n - 1) as f64).min(edit::jround(to))) as usize;
    let l = list(doc, "layers")[from].clone();
    let same = s(&l, "folder") == folder;
    if from == dest && same {
        return false;
    }
    let layers = list(doc, "layers");
    let other = half_together(layers, &l).map(|o| (id_of(o).to_string(), layers.iter().position(|x| id_of(x) == id_of(o)).is_some_and(|j| j < from)));
    if from != dest {
        let v = layers_vec(doc);
        let x = v.remove(from);
        v.insert(dest, x);
    }
    let joins = folder.filter(|f| doc.get("folders").and_then(|fs| fs.get(*f)).is_some_and(|x| !x.is_null()));
    if let Some(l) = layer_mut(doc, layer_id) {
        match joins {
            Some(f) => set_val(l, "folder", Value::String(f.to_string())),
            None => del(l, "folder"),
        }
    }
    // A pair moves as one.
    if let Some((oid, below)) = other {
        gather(doc, layer_id, &oid, if below { Side::Below } else { Side::Above });
    }
    tidy_folders_doc(doc, None);
    true
}

// ---------------------------------------------------------------- moving layers and folders about

/// A layer or a folder (with everything in it), as something to move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Layer(String),
    Folder(String),
}

/// Where a drop lands next to its target: above or below it, inside a folder at its top, or inside at its bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Above,
    Below,
    Into,
    IntoBottom,
}

fn node_layer_ids(doc: &Value, n: &Node) -> Vec<String> {
    match n {
        Node::Folder(f) => list(doc, "layers").iter().filter(|l| layer_is_under(doc, l, f)).map(|l| id_of(l).to_string()).collect(),
        Node::Layer(id) => {
            // A pair is one node: its other half goes with it. (A layer that is not there is still named.)
            let layers = list(doc, "layers");
            let other = layers.iter().find(|l| id_of(l) == id).and_then(|l| half_together(layers, l));
            match other {
                Some(o) => vec![id.clone(), id_of(o).to_string()],
                None => vec![id.clone()],
            }
        }
    }
}

/// `moveNode`: moves a layer, or a folder with everything in it, next to another layer or folder: above or below it (at its
/// level), or into a folder. One undo step for a drag. False when it can't (onto itself, into its own insides, too deep).
pub fn move_node(doc: &mut Value, drag: &Node, target: &Node, wh: Drop) -> bool {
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
    if let (Node::Folder(df), Node::Folder(tf)) = (drag, target) {
        if folder_and_descendants(doc.get("folders"), df).contains(tf) {
            return false;
        }
    }
    let tparent: Option<String> = match target {
        Node::Layer(t) => list(doc, "layers").iter().find(|l| id_of(l) == t).and_then(|l| s(l, "folder")).map(str::to_string),
        Node::Folder(t) => doc.get("folders").and_then(|fs| fs.get(t)).and_then(|f| s(f, "parent")).map(str::to_string),
    }
    .filter(|p| !p.is_empty());
    let into = matches!(wh, Drop::Into | Drop::IntoBottom);
    if into && !matches!(target, Node::Folder(_)) {
        return false;
    }
    let parent: Option<String> = if into {
        match target {
            Node::Folder(t) => Some(t.clone()),
            _ => None,
        }
    } else {
        tparent.filter(|p| doc.get("folders").and_then(|fs| fs.get(p)).is_some_and(|x| !x.is_null()))
    };
    if let (Node::Folder(df), Some(p)) = (drag, &parent) {
        if folder_level(doc, p) + 1 + folder_height(doc.get("folders"), df) > MAX_FOLDER_DEPTH {
            return false;
        }
    }
    let layers = list(doc, "layers");
    let block: Vec<Value> = layers.iter().filter(|l| ids.iter().any(|i| i == id_of(l))).cloned().collect();
    let rest: Vec<(usize, Value)> = layers.iter().enumerate().filter(|(_, l)| !ids.iter().any(|i| i == id_of(l))).map(|(i, l)| (i, l.clone())).collect();
    // Where the target sits in the list as it is now, then how many of the other layers end up below the dropped block.
    let where0: Vec<i64> = layers.iter().enumerate().filter(|(_, l)| tids.iter().any(|t| t == id_of(l))).map(|(i, _)| i as i64).collect();
    // With nothing of the target in the list, `Math.min()` and `Math.max()` of nothing are the infinities, as in the TypeScript.
    let lo = where0.iter().min().map_or(f64::INFINITY, |&x| x as f64);
    let hi = where0.iter().max().map_or(f64::NEG_INFINITY, |&x| x as f64);
    let limit = if matches!(wh, Drop::Above | Drop::Into) { hi } else { lo - 1.0 };
    let index = rest.iter().filter(|(i, _)| (*i as f64) <= limit).count();
    let mut next: Vec<Value> = rest[..index].iter().map(|(_, l)| l.clone()).collect();
    next.extend(block.iter().cloned());
    next.extend(rest[index..].iter().map(|(_, l)| l.clone()));
    let was: Option<String> = match drag {
        Node::Layer(_) => s(&block[0], "folder").map(str::to_string),
        Node::Folder(df) => doc.get("folders").and_then(|fs| fs.get(df)).and_then(|f| s(f, "parent")).map(str::to_string),
    };
    let moved = next.iter().enumerate().any(|(i, l)| id_of(l) != id_of(&layers[i]));
    if !moved && was.as_deref().filter(|p| !p.is_empty()) == parent.as_deref() {
        return false;
    }
    *layers_vec(doc) = next;
    match drag {
        Node::Layer(_) => {
            for l in layers_vec(doc).iter_mut().filter(|l| ids.iter().any(|i| i == id_of(l))) {
                match &parent {
                    Some(p) => set_val(l, "folder", Value::String(p.clone())),
                    None => del(l, "folder"),
                }
            }
        }
        Node::Folder(df) => {
            if let Some(f) = folders_mut(doc).get_mut(df) {
                match &parent {
                    Some(p) => set_val(f, "parent", Value::String(p.clone())),
                    None => del(f, "parent"),
                }
            }
        }
    }
    tidy_folders_doc(doc, None);
    true
}

/// `siblingOf`: the node next to a layer or folder, one step up or down the list, at the same level (None at the edge of its folder).
pub fn sibling_of(doc: &Value, n: &Node, up: bool) -> Option<Node> {
    let ids = node_layer_ids(doc, n);
    if ids.is_empty() {
        return None;
    }
    let layers = list(doc, "layers");
    let idx: Vec<usize> = layers.iter().enumerate().filter(|(_, l)| ids.iter().any(|i| i == id_of(l))).map(|(i, _)| i).collect();
    let nb_i = if up { idx.iter().max()? + 1 } else { idx.iter().min()?.checked_sub(1)? };
    let nb = layers.get(nb_i)?;
    let parent: Option<String> = match n {
        Node::Layer(id) => layers.iter().find(|l| id_of(l) == id).and_then(|l| s(l, "folder")).map(str::to_string),
        Node::Folder(id) => doc.get("folders").and_then(|fs| fs.get(id)).and_then(|f| s(f, "parent")).map(str::to_string),
    }
    .filter(|p| !p.is_empty());
    let level = parent.as_deref().map_or(0, |p| folder_level(doc, p));
    let chain = folder_ids_of(doc, nb);
    // The neighbour has to be inside the same folder (or on the stage with it).
    if let Some(p) = &parent {
        if !chain.iter().any(|f| f == p) {
            return None;
        }
    }
    Some(match chain.get(level) {
        Some(f) => Node::Folder(f.clone()),
        None => Node::Layer(id_of(nb).to_string()),
    })
}

/// `stepNode`: moves a layer or folder one place with the arrow keys, like the list shows it.
pub fn step_node(doc: &mut Value, n: &Node, up: bool) -> bool {
    match n {
        Node::Layer(id) => step_layer_through_folders_doc(doc, id, up),
        Node::Folder(fid) => {
            if let Some(sib) = sibling_of(doc, n, up) {
                return move_node(doc, n, &sib, if up { Drop::Above } else { Drop::Below });
            }
            let Some(parent) = doc.get("folders").and_then(|fs| fs.get(fid)).and_then(|f| s(f, "parent")).filter(|p| !p.is_empty()).map(str::to_string) else { return false };
            move_node(doc, n, &Node::Folder(parent), if up { Drop::Above } else { Drop::Below })
        }
    }
}

/// `outdentNode`: takes a layer or folder out of the folder it is in, to just above that folder. False on the stage.
pub fn outdent_node(doc: &mut Value, n: &Node) -> bool {
    let parent: Option<String> = match n {
        Node::Layer(id) => list(doc, "layers").iter().find(|l| id_of(l) == id).and_then(|l| s(l, "folder")).map(str::to_string),
        Node::Folder(id) => doc.get("folders").and_then(|fs| fs.get(id)).and_then(|f| s(f, "parent")).map(str::to_string),
    };
    let Some(parent) = parent.filter(|p| !p.is_empty() && doc.get("folders").and_then(|fs| fs.get(p)).is_some_and(|x| !x.is_null())) else { return false };
    move_node(doc, n, &Node::Folder(parent), Drop::Above)
}

/// `nestNode`: puts a layer or folder into the folder next to it: the one just above (at its bottom edge, so it stays put), else
/// the one just below (at its top). False when no folder is next to it.
pub fn nest_node(doc: &mut Value, n: &Node) -> bool {
    for up in [true, false] {
        if let Some(Node::Folder(f)) = sibling_of(doc, n, up) {
            if move_node(doc, n, &Node::Folder(f), if up { Drop::IntoBottom } else { Drop::Into }) {
                return true;
            }
        }
    }
    false
}

/// `pruneFolders`: drops folders no layer is in or under.
pub fn prune_folders(doc: &mut Value) {
    let Some(Value::Object(fs)) = doc.get("folders") else { return };
    let _ = fs;
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    for l in list(doc, "layers") {
        for f in layer_folders(doc, l) {
            used.insert(id_of(f).to_string());
        }
    }
    let ids: Vec<String> = folders_mut(doc).keys().cloned().collect();
    for id in &ids {
        if !used.contains(id) {
            folders_mut(doc).shift_remove(id);
        }
    }
    let ids: Vec<String> = folders_mut(doc).keys().cloned().collect();
    for id in ids {
        let missing = {
            let fs = folders_mut(doc);
            let f = &fs[&id];
            s(f, "parent").filter(|p| !p.is_empty()).is_some_and(|p| !fs.get(p).is_some_and(|x| !x.is_null()))
        };
        if missing {
            if let Some(f) = folders_mut(doc).get_mut(&id) {
                del(f, "parent");
            }
        }
    }
    if folders_mut(doc).is_empty() {
        del(doc, "folders");
    }
}

/// `stepLayerThroughFolders`: one step up or down, folder by folder like the timeline shows it. A layer at the edge of its folder
/// steps out of it (staying put, now just outside); a layer next to a folder steps into it at that edge, one folder at a time when
/// folders are inside folders; anything else swaps with its neighbour.
pub fn step_layer_through_folders_doc(doc: &mut Value, layer_id: &str, up: bool) -> bool {
    let Some(i) = index_of(doc, layer_id) else { return false };
    let layers = list(doc, "layers");
    let l = layers[i].clone();
    let j = if up { Some(i + 1) } else { i.checked_sub(1) };
    let nb = j.and_then(|j| layers.get(j)).cloned();
    let mine = folder_ids_of(doc, &l);
    if s(&l, "folder").is_some_and(|f| !f.is_empty()) && !mine.is_empty() {
        let f = mine.last().unwrap().clone();
        if nb.as_ref().is_none_or(|nb| !layer_is_under(doc, nb, &f)) {
            let parent = doc.get("folders").and_then(|fs| fs.get(&f)).and_then(|x| s(x, "parent")).filter(|p| !p.is_empty() && doc.get("folders").and_then(|fs| fs.get(*p)).is_some_and(|x| !x.is_null())).map(str::to_string);
            if let Some(l) = layer_mut(doc, layer_id) {
                match parent {
                    Some(p) => set_val(l, "folder", Value::String(p)),
                    None => del(l, "folder"),
                }
            }
            prune_folders(doc);
            return true;
        }
    }
    let Some(nb) = nb else { return false };
    let theirs = folder_ids_of(doc, &nb);
    if let Some(into) = theirs.get(mine.len()) {
        if theirs[..mine.len()].iter().zip(&mine).all(|(a, b)| a == b) {
            if let Some(l) = layer_mut(doc, layer_id) {
                set_val(l, "folder", Value::String(into.clone()));
            }
            return true;
        }
    }
    layers_vec(doc).swap(i, j.unwrap());
    true
}

/// `stepLayerThroughFolders` on a draft.
pub fn step_layer_through_folders(d: &mut Draft, layer_id: &str, up: bool) -> bool {
    with_stack(d, |doc| step_layer_through_folders_doc(doc, layer_id, up))
}

/// `tidyFolders`: keeps every folder in one piece after layers move. The moved layer joins the folder it lands in the middle of,
/// and leaves its own when it lands away from it; if a folder (with the folders inside it) still ends up in more than one run,
/// what sits outside its longest run steps out to the folder it is in.
pub fn tidy_folders_doc(doc: &mut Value, moved_id: Option<&str>) {
    if doc.get("folders").is_none_or(Value::is_null) {
        return;
    }
    let n = list(doc, "layers").len();
    let i = moved_id.and_then(|m| index_of(doc, m));
    if let Some(i) = i.filter(|&i| i > 0 && i + 1 < n) {
        let layers = list(doc, "layers");
        let a = folder_ids_of(doc, &layers[i - 1]);
        let b = folder_ids_of(doc, &layers[i + 1]);
        let mut k = 0;
        while k < a.len() && k < b.len() && a[k] == b[k] {
            k += 1;
        }
        let mine = s(&layers[i], "folder").filter(|f| !f.is_empty()).map(str::to_string);
        if k > 0 {
            set_val(&mut layers_vec(doc)[i], "folder", Value::String(a[k - 1].clone()));
        } else if let Some(m) = mine {
            if !a.contains(&m) && !b.contains(&m) {
                del(&mut layers_vec(doc)[i], "folder");
            }
        }
    }
    // Deepest folders first, so the ones inside are whole before the ones around them are looked at.
    let mut ids: Vec<String> = doc.get("folders").and_then(Value::as_object).map(|o| o.keys().cloned().collect()).unwrap_or_default();
    ids.sort_by(|x, y| folder_level(doc, y).cmp(&folder_level(doc, x)));
    for id in ids {
        let Some(fparent) = doc.get("folders").and_then(|fs| fs.get(&id)).filter(|f| !f.is_null()).map(|f| s(f, "parent").filter(|p| !p.is_empty()).map(str::to_string)) else { continue };
        let layers = list(doc, "layers");
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut start: Option<usize> = None;
        for k in 0..=layers.len() {
            let inside = k < layers.len() && layer_is_under(doc, &layers[k], &id);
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
        for r in &runs {
            if *r == keep {
                continue;
            }
            for k in r.0..r.0 + r.1 {
                let layers = list(doc, "layers");
                let chain = folder_ids_of(doc, &layers[k]);
                let Some(at) = chain.iter().position(|x| *x == id) else { continue };
                if let Some(holder) = chain.get(at + 1) {
                    if let Some(h) = folders_mut(doc).get_mut(holder) {
                        match &fparent {
                            Some(p) => set_val(h, "parent", Value::String(p.clone())),
                            None => del(h, "parent"),
                        }
                    }
                } else {
                    let l = &mut layers_vec(doc)[k];
                    match &fparent {
                        Some(p) => set_val(l, "folder", Value::String(p.clone())),
                        None => del(l, "folder"),
                    }
                }
            }
        }
    }
    prune_folders(doc);
}

/// `tidyFolders` on a draft.
pub fn tidy_folders(d: &mut Draft, moved_id: Option<&str>) {
    with_stack(d, |doc| tidy_folders_doc(doc, moved_id));
}

#[allow(dead_code)]
fn layers_under_ids(doc: &Value, folder: &str) -> Vec<String> {
    layers_under(doc, folder).iter().map(|l| id_of(l).to_string()).collect()
}
