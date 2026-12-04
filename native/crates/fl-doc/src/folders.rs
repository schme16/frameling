//! Nested layer folders: pure helpers on the flat layer list (`src/core/folders.ts`).
//!
//! The layers stay one flat list, bottom first. A layer names the folder it sits directly in (`layer.folder`), and a
//! folder may name the folder it sits in (`folder.parent`). Every layer under a folder (directly or deeper) sits next to
//! the others, so the list reads like a tree walked in order.

use std::collections::HashSet;

use serde_json::Value;

use crate::jv;

/// The deepest nesting: a folder at level 1 is on the stage, level 8 is the deepest allowed.
pub const MAX_FOLDER_DEPTH: usize = 8;

/// `folders[id]`.
fn folder<'a>(folders: Option<&'a Value>, id: &str) -> Option<&'a Value> {
    folders?.get(id).filter(|f| !f.is_null())
}

/// `folderChain`: a folder's ancestors then itself, outermost first. Stops at a missing folder or a loop.
pub fn folder_chain<'a>(folders: Option<&'a Value>, id: Option<&str>) -> Vec<&'a Value> {
    let mut out: Vec<&Value> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut cur = id.filter(|s| !s.is_empty()).and_then(|id| folder(folders, id));
    while let Some(c) = cur {
        let cid = jv::s_or_empty(c, "id");
        if seen.contains(cid) || out.len() >= MAX_FOLDER_DEPTH {
            break;
        }
        seen.insert(cid);
        out.push(c);
        cur = jv::s(c, "parent").filter(|s| !s.is_empty()).and_then(|p| folder(folders, p));
    }
    out.reverse();
    out
}

fn folder_of(l: &Value) -> Option<&str> {
    jv::s(l, "folder")
}

/// `layerFolders`: the folders a layer sits in, outermost first (empty on the stage).
pub fn layer_folders<'a>(doc: &'a Value, l: &Value) -> Vec<&'a Value> {
    folder_chain(doc.get("folders"), folder_of(l))
}

/// `folderLevel`: how deep a folder sits: 1 on the stage, 2 inside another folder... 0 for a missing folder.
pub fn folder_level(doc: &Value, id: &str) -> usize {
    folder_chain(doc.get("folders"), Some(id)).len()
}

/// `layerLevel`: how deep a layer sits: 0 on the stage, 1 in a top folder...
pub fn layer_level(doc: &Value, l: &Value) -> usize {
    layer_folders(doc, l).len()
}

/// `layerShown`: false when the layer, or any folder around it, is hidden.
pub fn layer_shown(doc: &Value, l: &Value) -> bool {
    visible(l) && layer_folders(doc, l).iter().all(|f| visible(f))
}

/// `l.visible` (a missing one is hidden, as `undefined` is falsy).
fn visible(v: &Value) -> bool {
    jv::has(v, "visible")
}

/// `folderAndDescendants`: the id of `id` and every folder inside it, the folders listed in the order they were found.
pub fn folder_and_descendants(folders: Option<&Value>, id: &str) -> Vec<String> {
    let mut out = vec![id.to_string()];
    let Some(Value::Object(all)) = folders else { return out };
    let mut grew = true;
    while grew {
        grew = false;
        for f in all.values() {
            let fid = jv::s_or_empty(f, "id");
            if let Some(p) = jv::s(f, "parent").filter(|p| !p.is_empty()) {
                if out.iter().any(|o| o == p) && !out.iter().any(|o| o == fid) {
                    out.push(fid.to_string());
                    grew = true;
                }
            }
        }
    }
    out
}

/// `layerIsUnder`: true when the layer sits in `folder_id` or any folder inside it.
pub fn layer_is_under(doc: &Value, l: &Value, folder_id: &str) -> bool {
    layer_folders(doc, l).iter().any(|f| jv::s(f, "id") == Some(folder_id))
}

/// `layersUnder`: the layers under a folder (directly or deeper), in list order.
pub fn layers_under<'a>(doc: &'a Value, folder_id: &str) -> Vec<&'a Value> {
    jv::list(doc, "layers").iter().filter(|l| layer_is_under(doc, l, folder_id)).collect()
}

/// `folderHeight`: how many levels of folders are inside `id` (0 for a folder with no folder in it). A damaged file whose folders are
/// each other's parent can't loop it: a folder already on the way down counts as nothing (the TypeScript ran out of stack here).
pub fn folder_height(folders: Option<&Value>, id: &str) -> usize {
    fn go<'a>(all: &'a serde_json::Map<String, Value>, id: &'a str, way: &mut Vec<&'a str>) -> usize {
        way.push(id);
        let mut h = 0;
        for f in all.values() {
            if jv::s(f, "parent") != Some(id) {
                continue;
            }
            let own = jv::s_or_empty(f, "id");
            if way.contains(&own) {
                continue;
            }
            h = h.max(1 + go(all, own, way));
        }
        way.pop();
        h
    }
    let Some(Value::Object(all)) = folders else { return 0 };
    go(all, id, &mut Vec::new())
}

// ---------------------------------------------------------------- the tree

/// A node of the layer tree: a layer, or a folder with what is in it.
#[derive(Debug, Clone, PartialEq)]
pub enum TreeNode<'a> {
    /// A layer. `depth` is 0 on the stage.
    Layer { layer: &'a Value, depth: usize },
    /// A folder (a copy of it per run of layers that sit apart).
    Folder { folder: &'a Value, depth: usize, children: Vec<TreeNode<'a>> },
}

/// `layerTree`: the layer list as a tree, children in list order (bottom first).
pub fn layer_tree(doc: &Value) -> Vec<TreeNode<'_>> {
    // Folder nodes are built into a flat arena first, then folded into a tree, so the open path can grow as it goes.
    struct Open<'a> {
        id: &'a str,
        folder: &'a Value,
        depth: usize,
        children: Vec<Item<'a>>,
    }
    enum Item<'a> {
        Layer(&'a Value, usize),
        Folder(Open<'a>),
    }
    fn close<'a>(it: Item<'a>) -> TreeNode<'a> {
        match it {
            Item::Layer(layer, depth) => TreeNode::Layer { layer, depth },
            Item::Folder(o) => TreeNode::Folder { folder: o.folder, depth: o.depth, children: o.children.into_iter().map(close).collect() },
        }
    }
    let mut root: Vec<Item> = Vec::new();
    // The open folders, outermost first. Each is held apart until it is closed into its parent.
    let mut open: Vec<Open> = Vec::new();
    fn pop_into<'a>(open: &mut Vec<Open<'a>>, root: &mut Vec<Item<'a>>) {
        if let Some(o) = open.pop() {
            match open.last_mut() {
                Some(parent) => parent.children.push(Item::Folder(o)),
                None => root.push(Item::Folder(o)),
            }
        }
    }
    for l in jv::list(doc, "layers") {
        let chain = layer_folders(doc, l);
        let mut k = 0;
        while k < open.len() && k < chain.len() && open[k].id == jv::s_or_empty(chain[k], "id") {
            k += 1;
        }
        while open.len() > k {
            pop_into(&mut open, &mut root);
        }
        while k < chain.len() {
            open.push(Open { id: jv::s_or_empty(chain[k], "id"), folder: chain[k], depth: k, children: Vec::new() });
            k += 1;
        }
        let item = Item::Layer(l, chain.len());
        match open.last_mut() {
            Some(o) => o.children.push(item),
            None => root.push(item),
        }
    }
    while !open.is_empty() {
        pop_into(&mut open, &mut root);
    }
    root.into_iter().map(close).collect()
}

/// `nodeLayers`: every layer under a node, in list order.
pub fn node_layers<'a>(n: &TreeNode<'a>) -> Vec<&'a Value> {
    match n {
        TreeNode::Layer { layer, .. } => vec![*layer],
        TreeNode::Folder { children, .. } => children.iter().flat_map(node_layers).collect(),
    }
}

/// `walkTree`: depth first, parents before their children, in list order.
pub fn walk_tree<'a>(nodes: &[TreeNode<'a>], f: &mut dyn FnMut(&TreeNode<'a>)) {
    for n in nodes {
        f(n);
        if let TreeNode::Folder { children, .. } = n {
            walk_tree(children, f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn height_counts_levels() {
        let f = json!({ "a": { "id": "a" }, "b": { "id": "b", "parent": "a" }, "c": { "id": "c", "parent": "b" } });
        assert_eq!(folder_height(Some(&f), "a"), 2);
        assert_eq!(folder_height(Some(&f), "c"), 0);
        assert_eq!(folder_height(None, "a"), 0);
    }

    // A damaged file whose folders name each other as parent used to run the TypeScript out of stack (bug-folder-cycle).
    #[test]
    fn height_of_folders_that_are_each_others_parent_ends() {
        let two = json!({ "a": { "id": "a", "parent": "b" }, "b": { "id": "b", "parent": "a" } });
        assert_eq!(folder_height(Some(&two), "a"), 1);
        let own = json!({ "a": { "id": "a", "parent": "a" } });
        assert_eq!(folder_height(Some(&own), "a"), 0);
        let ring = json!({ "a": { "id": "a", "parent": "c" }, "b": { "id": "b", "parent": "a" }, "c": { "id": "c", "parent": "b" } });
        assert_eq!(folder_height(Some(&ring), "a"), 2);
    }
}
