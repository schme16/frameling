//! Folders for artboards. They work the way layer folders do, through the same code: the artboards are put in a small stand-in document
//! as if they were layers, the layer folder edit runs on that, and the new order and folders are written back.
//!
//! An artboard names the folder it sits directly in (`folder`), the folders are in the document's `boardFolders` by id, and a folder may
//! name the folder it sits in (`parent`). The artboards stay one flat list, in the order they play and export. In a `Node`, `Node::Layer`
//! is an artboard.

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use super::{artboards_of, boards_mut, del_key, ensure_artboards, set_key};
use crate::folders::{layer_tree, layers_under, node_layers, TreeNode};
use crate::jv::{list, s, s_or_empty};
use crate::tl::effects_edit::{self as fx, Drop, FolderProps, Node};

/// Where the folders are kept in the document.
pub const KEY: &str = "boardFolders";

/// The artboards as a layer list. Layers go bottom first and artboards top first, so the order is turned round.
fn stand_in(doc: &Value) -> Value {
    let layers: Vec<Value> = artboards_of(doc)
        .iter()
        .rev()
        .map(|a| {
            let mut l = json!({"id": s_or_empty(a, "id")});
            if let Some(f) = s(a, "folder").filter(|f| !f.is_empty()) {
                l["folder"] = Value::String(f.to_string());
            }
            l
        })
        .collect();
    let mut out = json!({"layers": layers});
    if let Some(f) = doc.get(KEY).filter(|f| f.is_object()) {
        out["folders"] = f.clone();
    }
    out
}

/// Puts what the edit made of the stand-in back in the document.
fn write_back(doc: &mut Value, made: &Value) {
    ensure_artboards(doc);
    let mut old = std::mem::take(boards_mut(doc));
    let mut next: Vec<Value> = Vec::with_capacity(old.len());
    for l in list(made, "layers").iter().rev() {
        let Some(i) = old.iter().position(|a| s_or_empty(a, "id") == s_or_empty(l, "id")) else { continue };
        let mut a = old.remove(i);
        match s(l, "folder") {
            Some(f) => set_key(&mut a, "folder", Value::String(f.to_string())),
            None => del_key(&mut a, "folder"),
        }
        next.push(a);
    }
    next.append(&mut old);
    *boards_mut(doc) = next;
    match made.get("folders").and_then(Value::as_object).filter(|f| !f.is_empty()) {
        Some(fs) => {
            // Only what an artboard folder has: a name and where it sits.
            let mut out = Map::new();
            for (id, f) in fs {
                let mut o = json!({"id": id, "name": s_or_empty(f, "name")});
                if let Some(p) = s(f, "parent").filter(|p| !p.is_empty()) {
                    o["parent"] = Value::String(p.to_string());
                }
                out.insert(id.clone(), o);
            }
            set_key(doc, KEY, Value::Object(out));
        }
        None => del_key(doc, KEY),
    }
}

/// Runs a layer folder edit on the artboards. False, with nothing changed, when the edit says it can't.
fn edit(doc: &mut Value, f: impl FnOnce(&mut Value) -> bool) -> bool {
    if !list(doc, "editing").is_empty() {
        return false;
    }
    let mut p = stand_in(doc);
    if !f(&mut p) {
        return false;
    }
    fx::prune_folders(&mut p);
    write_back(doc, &p);
    true
}

/// Would this edit do anything? Nothing is changed.
pub fn can(doc: &Value, f: impl FnOnce(&mut Value) -> bool) -> bool {
    f(&mut stand_in(doc))
}

/// Keeps every folder in one piece and drops the empty ones, after artboards were added, taken away or moved some other way.
pub fn tidy(doc: &mut Value) {
    if doc.get(KEY).is_none() && !list(doc, "artboards").iter().any(|a| a.get("folder").is_some()) {
        return;
    }
    let mut p = stand_in(doc);
    let known: HashSet<String> = p.get("folders").and_then(Value::as_object).map(|f| f.keys().cloned().collect()).unwrap_or_default();
    if let Some(ls) = p["layers"].as_array_mut() {
        for l in ls {
            if s(l, "folder").is_some_and(|f| !known.contains(f)) {
                del_key(l, "folder");
            }
        }
    }
    fx::tidy_folders_doc(&mut p, None);
    fx::prune_folders(&mut p);
    write_back(doc, &p);
}

/// Puts artboards in a new folder, inside the folder they all share. Returns the new folder's id.
pub fn make_folder(doc: &mut Value, ids: &[String]) -> Option<String> {
    let mut made = None;
    edit(doc, |p| {
        made = fx::make_folder(p, ids, None);
        made.is_some()
    });
    made
}

/// Puts a folder in a new folder of its own, where it was. Returns the new folder's id.
pub fn wrap_folder(doc: &mut Value, folder: &str) -> Option<String> {
    let mut made = None;
    edit(doc, |p| {
        made = fx::wrap_folder(p, folder);
        made.is_some()
    });
    made
}

/// Takes the artboards out of a folder and removes it. They, and the folders in it, move up a level.
pub fn ungroup_folder(doc: &mut Value, folder: &str) -> bool {
    edit(doc, |p| fx::ungroup_folder(p, folder))
}

pub fn rename_folder(doc: &mut Value, folder: &str, name: &str) -> bool {
    let name: String = fl_format::load::js::trim(name).chars().take(120).collect();
    if name.is_empty() {
        return false;
    }
    edit(doc, |p| fx::set_folder_props(p, folder, &FolderProps { name: Some(name), ..Default::default() }))
}

pub fn move_node(doc: &mut Value, drag: &Node, target: &Node, at: Drop) -> bool {
    edit(doc, |p| fx::move_node(p, drag, target, at))
}

pub fn step_node(doc: &mut Value, n: &Node, up: bool) -> bool {
    edit(doc, |p| fx::step_node(p, n, up))
}

pub fn nest_node(doc: &mut Value, n: &Node) -> bool {
    edit(doc, |p| fx::nest_node(p, n))
}

pub fn outdent_node(doc: &mut Value, n: &Node) -> bool {
    edit(doc, |p| fx::outdent_node(p, n))
}

/// The folder an artboard sits directly in.
pub fn folder_of(doc: &Value, board: &str) -> Option<String> {
    let f = artboards_of(doc).iter().find(|a| s_or_empty(a, "id") == board).and_then(|a| s(a, "folder").map(str::to_string))?;
    doc.get(KEY).and_then(|fs| fs.get(&f)).is_some().then_some(f)
}

/// The folder a folder sits in.
pub fn parent_of(doc: &Value, folder: &str) -> Option<String> {
    doc.get(KEY)?.get(folder).and_then(|f| s(f, "parent")).filter(|p| !p.is_empty()).map(str::to_string)
}

/// The artboards in a folder and the folders inside it, in list order.
pub fn boards_under(doc: &Value, folder: &str) -> Vec<String> {
    let p = stand_in(doc);
    layers_under(&p, folder).iter().rev().map(|l| s_or_empty(l, "id").to_string()).collect()
}

/// A row of the artboard list.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardRow {
    /// `count` is how many artboards are in it, at any depth.
    Folder { id: String, name: String, depth: usize, open: bool, count: usize },
    Board { id: String, depth: usize },
}

/// The list as rows, top first. A folder in `closed` shows only itself.
pub fn rows(doc: &Value, closed: &HashSet<String>) -> Vec<BoardRow> {
    fn walk(nodes: &[TreeNode], closed: &HashSet<String>, out: &mut Vec<BoardRow>) {
        for n in nodes.iter().rev() {
            match n {
                TreeNode::Layer { layer, depth } => out.push(BoardRow::Board { id: s_or_empty(layer, "id").to_string(), depth: *depth }),
                TreeNode::Folder { folder, depth, children } => {
                    let id = s_or_empty(folder, "id").to_string();
                    let open = !closed.contains(&id);
                    out.push(BoardRow::Folder { id, name: s_or_empty(folder, "name").to_string(), depth: *depth, open, count: node_layers(n).len() });
                    if open {
                        walk(children, closed, out);
                    }
                }
            }
        }
    }
    let p = stand_in(doc);
    let mut out = Vec::new();
    walk(&layer_tree(&p), closed, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({"width": 10, "height": 10, "length": 1, "fps": 12, "layers": [], "drawings": {}, "activeArtboard": "a", "artboards": [
            {"id": "a", "name": "A", "x": 0, "y": 0},
            {"id": "b", "name": "B", "x": 20, "y": 0, "content": {"width": 10, "height": 10, "length": 1, "layers": [], "clips": [], "markers": []}},
            {"id": "c", "name": "C", "x": 40, "y": 0, "content": {"width": 10, "height": 10, "length": 1, "layers": [], "clips": [], "markers": []}},
            {"id": "d", "name": "D", "x": 60, "y": 0, "content": {"width": 10, "height": 10, "length": 1, "layers": [], "clips": [], "markers": []}},
        ]})
    }

    fn board(id: &str) -> Node {
        Node::Layer(id.into())
    }

    /// The list as text: `[name` opens a folder one level in from its depth, so "a [Folder 1 .b .c d".
    fn shape(d: &Value) -> String {
        rows(d, &HashSet::new())
            .iter()
            .map(|r| match r {
                BoardRow::Folder { name, depth, .. } => format!("{}[{name}]", ".".repeat(*depth)),
                BoardRow::Board { id, depth } => format!("{}{id}", ".".repeat(*depth)),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_new_folder_gathers_its_artboards_and_the_rest_keep_their_order() {
        let mut d = doc();
        let f = make_folder(&mut d, &["b".into(), "d".into()]).unwrap();
        assert_eq!(shape(&d), "a [Folder 1] .b .d c");
        assert_eq!(boards_under(&d, &f), ["b", "d"]);
        assert_eq!(d[KEY][&f], json!({"id": f, "name": "Folder 1"}), "only what an artboard folder has");
        assert!(d["artboards"][1].get("content").is_some(), "the artboards themselves are untouched");
    }

    #[test]
    fn folders_go_in_folders_as_deep_as_you_like() {
        let mut d = doc();
        for _ in 0..40 {
            make_folder(&mut d, &["c".into()]).unwrap();
        }
        let deepest = rows(&d, &HashSet::new()).into_iter().find_map(|r| if let BoardRow::Board { id, depth } = r { (id == "c").then_some(depth) } else { None });
        assert_eq!(deepest, Some(40));
        assert_eq!(list(&d, "artboards").iter().map(|a| s_or_empty(a, "id")).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn dragging_moves_artboards_and_folders_and_an_empty_folder_goes() {
        let mut d = doc();
        let f = make_folder(&mut d, &["b".into()]).unwrap();
        assert!(move_node(&mut d, &board("a"), &Node::Folder(f.clone()), Drop::Into));
        assert_eq!(shape(&d), "[Folder 1] .a .b c d");
        assert!(move_node(&mut d, &Node::Folder(f.clone()), &board("d"), Drop::Below));
        assert_eq!(shape(&d), "c d [Folder 1] .a .b");
        assert!(outdent_node(&mut d, &board("b")));
        assert_eq!(shape(&d), "c d b [Folder 1] .a");
        assert!(nest_node(&mut d, &board("b")));
        assert_eq!(shape(&d), "c d [Folder 1] .b .a");
        assert!(outdent_node(&mut d, &board("a")) && outdent_node(&mut d, &board("b")));
        assert!(d.get(KEY).is_none(), "nothing is left in it");
    }

    #[test]
    fn a_folder_can_be_wrapped_renamed_and_taken_apart() {
        let mut d = doc();
        let f = make_folder(&mut d, &["b".into(), "c".into()]).unwrap();
        let outer = wrap_folder(&mut d, &f).unwrap();
        assert!(rename_folder(&mut d, &outer, "  Hero ") && !rename_folder(&mut d, &outer, "  "));
        assert_eq!(shape(&d), "a [Hero] .[Folder 1] ..b ..c d");
        assert_eq!(parent_of(&d, &f), Some(outer.clone()));
        assert!(ungroup_folder(&mut d, &outer));
        assert_eq!(shape(&d), "a [Folder 1] .b .c d");
    }

    #[test]
    fn copies_stay_in_the_folder_and_deleting_the_last_one_takes_the_folder() {
        let mut d = doc();
        make_folder(&mut d, &["b".into()]).unwrap();
        let n = super::super::duplicate_artboard(&mut d, "b", &mut Vec::new()).unwrap();
        assert_eq!(shape(&d), format!("a [Folder 1] .b .{n} c d"));
        assert!(super::super::delete_artboard(&mut d, "b") && super::super::delete_artboard(&mut d, &n));
        assert_eq!(shape(&d), "a c d");
        assert!(d.get(KEY).is_none());
    }

    #[test]
    fn every_folder_action_goes_back_with_undo() {
        use crate::boards::ops::{BoardOps, BoardView};
        use crate::store::Store;
        let mut start = doc();
        let f = make_folder(&mut start, &["b".into(), "c".into()]).unwrap();
        let g = make_folder(&mut start, &["c".into()]).unwrap();
        type Do = Box<dyn Fn(&mut BoardOps) -> bool>;
        let (f1, f2, f3, f4, g1) = (f.clone(), f.clone(), f.clone(), f.clone(), g.clone());
        let all: Vec<(&str, Do)> = vec![
            ("new folder", Box::new(|o| o.make_folder(Some("d")).is_some())),
            ("round a folder", Box::new(move |o| o.wrap_folder(&f1).is_some())),
            ("take apart", Box::new(move |o| o.ungroup_folder(&f2))),
            ("rename", Box::new(move |o| o.rename_folder(&f3, "Hero"))),
            ("drag", Box::new(move |o| o.move_node(&Node::Folder(f4.clone()), &board("d"), Drop::Below))),
            ("step", Box::new(|o| o.step_node(&board("a"), false))),
            ("into", Box::new(|o| o.nest_node(&board("a")))),
            ("out", Box::new(move |o| o.outdent_node(&Node::Folder(g1.clone())))),
            ("delete", Box::new(|o| o.delete(Some("c")))),
            ("duplicate", Box::new(|o| o.duplicate(Some("b")).is_some())),
        ];
        for (name, run) in all {
            let mut st = Store::new(start.clone());
            let mut view = BoardView::new();
            assert!(run(&mut BoardOps::new(&mut st, &mut view)), "{name} does something");
            let after = st.doc().clone();
            assert_ne!(after, start, "{name}");
            st.undo();
            assert_eq!(st.doc(), &start, "{name}, undone");
            st.redo();
            assert_eq!(st.doc(), &after, "{name}, done again");
        }
    }

    #[test]
    fn a_drawing_with_one_page_can_have_a_folder_too() {
        let mut d = json!({"width": 10, "height": 10, "length": 1, "layers": [], "drawings": {}});
        assert!(!step_node(&mut d, &board(super::super::FIRST_ID), true));
        assert!(d.get("artboards").is_none(), "an edit that can't be done leaves no mark");
        assert!(make_folder(&mut d, &[super::super::FIRST_ID.into()]).is_some());
        assert_eq!(folder_of(&d, super::super::FIRST_ID).as_deref(), rows(&d, &HashSet::new()).first().and_then(|r| if let BoardRow::Folder { id, .. } = r { Some(id.as_str()) } else { None }));
    }
}
