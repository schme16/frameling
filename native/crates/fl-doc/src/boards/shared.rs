//! One stack of layers for the whole drawing (frames on boards): turning it on for a drawing whose boards have layers of their
//! own, and turning it off again (`src/artboards/shared.ts`). The reading side (what a closed board sees) is in
//! `shared_layers.rs` and `mod.rs`.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::{active_id, boards_mut, del_key, ensure_artboards, plural, set_key};
use crate::doc::uid;
use crate::jv::{has, list, s, s_or_empty};
use crate::symbols::all_layer_lists;

/// `SharedChange`: what turning sharing on or off came to.
#[derive(Clone, Debug, PartialEq)]
pub enum SharedChange {
    Ok(String),
    Problem(String),
}

/// `whyNotShare`: why the layers cannot be shared right now, in plain words, or None when they can.
pub fn why_not_share(d: &Value) -> Option<&'static str> {
    if has(d, "sharedLayers") {
        return Some("The frames already share one stack of layers.");
    }
    if !list(d, "editing").is_empty() {
        return Some("Leave the symbol you are editing first.");
    }
    if list(d, "artboards").iter().any(|a| has(a, "variationOf")) {
        return Some("Some boards are variations (linked copies), and a variation needs layers of its own. Detach them first, then try again.");
    }
    None
}

/// `whyNoVariation`: why making a variation is off, or None when it is allowed.
pub fn why_no_variation(d: &Value) -> Option<&'static str> {
    has(d, "sharedLayers").then_some("The frames share one stack of layers, and a variation needs layers of its own. Give each board its own layers first.")
}

/// Two layers are the same layer when they have the same kind, name and (for pixel layers) pixel size.
fn base_key(l: &Value) -> String {
    let ps = l.get("pixelSize").map(|p| fl_format::load::js::to_js_string(p)).unwrap_or_default();
    format!("{}|{}|{}", s_or_empty(l, "kind"), s_or_empty(l, "name").trim().to_lowercase(), ps)
}

/// `countShared`: how many layers a merge would fold into others, for the dialog: (boards, layers in the stack).
pub fn count_shared(d: &Value) -> (usize, usize) {
    let boards = list(d, "artboards").len().max(1);
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |layers: &[Value]| {
        let mut used: HashMap<String, usize> = HashMap::new();
        for l in layers {
            let b = base_key(l);
            let n = used.entry(b.clone()).or_insert(0);
            *n += 1;
            seen.insert(format!("{b}#{n}"));
        }
    };
    add(list(d, "layers"));
    for a in list(d, "artboards") {
        if let Some(c) = a.get("content").filter(|c| c.is_object()) {
            add(list(c, "layers"));
        }
    }
    (boards, seen.len())
}

/// `shareLayers`: puts the boards on one stack of layers. The layers of the open board are the start; the other boards' layers
/// join them by kind, name and pixel size, so 23 frames that each have "Lines" end up with one "Lines". A layer only some boards
/// have is added to the stack, near the layer that was beneath it. Each board keeps exactly what it drew. With `fresh`, a board
/// with nothing drawn on any layer, and no layer that matches, joins without adding any.
pub fn share_layers(d: &mut Value, fresh: bool) -> SharedChange {
    if let Some(why) = why_not_share(d) {
        return SharedChange::Problem(why.to_string());
    }
    ensure_artboards(d);
    let open = active_id(d);
    let mut by_key: HashMap<String, String> = HashMap::new();
    let index = |layers: &[Value], by_key: &mut HashMap<String, String>| {
        let mut used: HashMap<String, usize> = HashMap::new();
        for l in layers {
            let b = base_key(l);
            let n = used.entry(b.clone()).or_insert(0);
            *n += 1;
            by_key.insert(format!("{b}#{n}"), s_or_empty(l, "id").to_string());
        }
    };
    index(&list(d, "layers").to_vec(), &mut by_key);
    let mut lost_folders: HashSet<String> = HashSet::new();
    let mut folded = 0usize;
    let mut cels_by_board: HashMap<String, Map<String, Value>> = HashMap::new();
    let boards = list(d, "artboards").to_vec();
    for a in &boards {
        let aid = s_or_empty(a, "id").to_string();
        let Some(content) = a.get("content").filter(|c| c.is_object()) else { continue };
        if aid == open {
            continue;
        }
        let mut used: HashMap<String, usize> = HashMap::new();
        let mut rec = Map::new();
        let mut id_map: HashMap<String, String> = HashMap::new();
        let mut made: Vec<String> = Vec::new();
        let mut prev: Option<String> = None;
        let blank = fresh && list(content, "layers").iter().all(|l| list(l, "cels").is_empty());
        for l in list(content, "layers") {
            let b = base_key(l);
            let n = used.entry(b.clone()).or_insert(0);
            *n += 1;
            let key = format!("{b}#{n}");
            let mut target = by_key.get(&key).cloned();
            if target.is_none() && blank {
                continue;
            }
            if target.is_some() {
                folded += 1;
                if let Some(fo) = s(l, "folder").filter(|x| !x.is_empty()) {
                    lost_folders.insert(fo.to_string());
                }
            } else {
                let mut copy = l.clone();
                set_key(&mut copy, "cels", Value::Array(vec![]));
                let cid = s_or_empty(&copy, "id").to_string();
                if list(d, "layers").iter().any(|x| s_or_empty(x, "id") == cid) {
                    set_key(&mut copy, "id", Value::String(uid("l")));
                }
                let new_id = s_or_empty(&copy, "id").to_string();
                let at = match &prev {
                    Some(p) => list(d, "layers").iter().position(|x| s_or_empty(x, "id") == p).map(|i| i + 1).unwrap_or(0),
                    None => 0,
                };
                if let Some(Value::Array(ls)) = d.get_mut("layers") {
                    ls.insert(at, copy);
                }
                by_key.insert(key, new_id.clone());
                made.push(new_id.clone());
                target = Some(new_id);
            }
            let target = target.unwrap();
            if !list(l, "cels").is_empty() {
                rec.insert(target.clone(), l["cels"].clone());
            }
            id_map.insert(s_or_empty(l, "id").to_string(), target.clone());
            prev = Some(target);
        }
        // A layer that was bound to a bones layer on its own board is bound to that bones layer in the stack.
        for m in &made {
            if let Some(Value::Array(ls)) = d.get_mut("layers") {
                if let Some(layer) = ls.iter_mut().find(|x| s_or_empty(x, "id") == m) {
                    if let Some(rig) = layer.get("bind").and_then(|b| s(b, "rig")).map(str::to_string) {
                        let to = id_map.get(&rig).cloned().unwrap_or(rig);
                        if let Some(b) = layer.get_mut("bind") {
                            set_key(b, "rig", Value::String(to));
                        }
                    }
                }
            }
        }
        cels_by_board.insert(aid, rec);
    }
    for a in boards_mut(d).iter_mut() {
        let id = s_or_empty(a, "id").to_string();
        let Some(rec) = cels_by_board.remove(&id) else { continue };
        if let Some(c) = a.get_mut("content").filter(|c| c.is_object()) {
            set_key(c, "layers", Value::Array(vec![]));
            set_key(c, "cels", Value::Object(rec));
        }
    }
    set_key(d, "sharedLayers", Value::Bool(true));
    // Folders only the folded-away layers sat in have no one left.
    if !lost_folders.is_empty() && d.get("folders").is_some_and(|f| f.is_object()) {
        let mut keep: HashSet<String> = HashSet::new();
        for layers in all_layer_lists(d) {
            for l in layers.iter() {
                let mut f = s(l, "folder").map(str::to_string);
                while let Some(fid) = f.filter(|x| !x.is_empty() && !keep.contains(x)) {
                    keep.insert(fid.clone());
                    f = d.get("folders").and_then(|fs| fs.get(&fid)).and_then(|x| s(x, "parent")).map(str::to_string);
                }
            }
        }
        if let Some(Value::Object(fs)) = d.get_mut("folders") {
            for f in &lost_folders {
                if !keep.contains(f) {
                    fs.shift_remove(f);
                }
            }
        }
    }
    let n_boards = list(d, "artboards").len();
    let n_layers = list(d, "layers").len();
    if n_boards > 1 {
        SharedChange::Ok(format!(
            "{} now share one stack of {}.{}",
            plural(n_boards, "board"),
            plural(n_layers, "layer"),
            if folded > 0 { format!(" {} that matched by name joined up.", plural(folded, "layer")) } else { String::new() }
        ))
    } else {
        SharedChange::Ok("New boards will share these layers.".into())
    }
}

/// `unshareLayers`: gives every board layers of its own again, copied from the stack (the open board keeps the stack's own).
pub fn unshare_layers(d: &mut Value) -> SharedChange {
    if !has(d, "sharedLayers") {
        return SharedChange::Problem("The boards already have layers of their own.".into());
    }
    if !list(d, "editing").is_empty() {
        return SharedChange::Problem("Leave the symbol you are editing first.".into());
    }
    ensure_artboards(d);
    let open = active_id(d);
    let stack = list(d, "layers").to_vec();
    let boards = list(d, "artboards").to_vec();
    for (i, a) in boards.iter().enumerate() {
        let Some(content) = a.get("content").filter(|c| c.is_object()) else { continue };
        if s_or_empty(a, "id") == open {
            continue;
        }
        let ids: HashMap<String, String> = stack.iter().map(|l| (s_or_empty(l, "id").to_string(), uid("l"))).collect();
        let mut folders: HashMap<String, String> = HashMap::new();
        fn copy_folder(d: &mut Value, old: &str, folders: &mut HashMap<String, String>) -> String {
            if let Some(n) = folders.get(old) {
                return n.clone();
            }
            let nf = uid("f");
            folders.insert(old.to_string(), nf.clone());
            let src = d.get("folders").and_then(|x| x.get(old)).cloned().unwrap_or(Value::Null);
            let mut copy = src.clone();
            set_key(&mut copy, "id", Value::String(nf.clone()));
            if let Some(p) = s(&src, "parent").filter(|p| !p.is_empty() && d.get("folders").is_some_and(|fs| fs.get(*p).is_some_and(|x| !x.is_null()))).map(str::to_string) {
                let np = copy_folder(d, &p, folders);
                set_key(&mut copy, "parent", Value::String(np));
            }
            if let Some(Value::Object(fs)) = d.get_mut("folders") {
                fs.insert(nf.clone(), copy);
            }
            nf
        }
        let cels = content.get("cels").cloned().unwrap_or_else(|| Value::Object(Map::new()));
        let mut layers = Vec::new();
        for l in &stack {
            let mut copy = l.clone();
            let lid = s_or_empty(l, "id").to_string();
            set_key(&mut copy, "id", Value::String(ids[&lid].clone()));
            set_key(&mut copy, "cels", cels.get(&lid).filter(|c| c.is_array()).cloned().unwrap_or_else(|| Value::Array(vec![])));
            if let Some(rig) = copy.get("bind").and_then(|b| s(b, "rig")).map(str::to_string) {
                let to = ids.get(&rig).cloned().unwrap_or(rig);
                if let Some(b) = copy.get_mut("bind") {
                    set_key(b, "rig", Value::String(to));
                }
            }
            if let Some(fo) = s(&copy, "folder").filter(|x| !x.is_empty()).map(str::to_string) {
                if d.get("folders").is_some_and(|fs| fs.get(&fo).is_some_and(|x| !x.is_null())) {
                    let nf = copy_folder(d, &fo, &mut folders);
                    set_key(&mut copy, "folder", Value::String(nf));
                } else {
                    del_key(&mut copy, "folder");
                }
            }
            layers.push(copy);
        }
        let c = boards_mut(d)[i].get_mut("content").unwrap();
        set_key(c, "layers", Value::Array(layers));
        del_key(c, "cels");
    }
    del_key(d, "sharedLayers");
    SharedChange::Ok("Each board has layers of its own again.".into())
}
