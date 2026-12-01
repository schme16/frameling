//! The rows of the Layers panel as plain data (`buildLayout` over `foldPairs(rows)` in `src/timeline/layout.ts`, the clean look): the layer list
//! walked as a tree, the picture's top first, with the insides of a shut folder left out, and what a drop at a point on a row means.

use fl_doc::folders::{layer_tree, TreeNode};
use fl_doc::jv::{f_or, s, s_or_empty};
use fl_doc::tl::effects_edit::{Drop, Node};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Folder { id: String, name: String, depth: usize, open: bool, visible: bool },
    Layer(LayerRow),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerRow {
    pub id: String,
    pub name: String,
    /// `vector`, `pixel`, `tilemap` or `camera`.
    pub kind: String,
    pub depth: usize,
    pub visible: bool,
    pub locked: bool,
    pub onion: bool,
    pub reference: bool,
    /// What the layer is for others: `show` or `hide` when it is a mask.
    pub mask: Option<String>,
    pub clip: bool,
    pub opacity: f64,
    pub blend: String,
    /// Has a bone rig (the badge shows a bone).
    pub rig: bool,
}

fn layer_row(l: &Value, depth: usize) -> LayerRow {
    LayerRow {
        id: s_or_empty(l, "id").to_string(),
        name: s_or_empty(l, "name").to_string(),
        kind: s(l, "kind").unwrap_or("vector").to_string(),
        depth,
        visible: l.get("visible").and_then(Value::as_bool).unwrap_or(false),
        locked: l.get("locked").and_then(Value::as_bool).unwrap_or(false),
        onion: l.get("onion").and_then(Value::as_bool) != Some(false),
        reference: l.get("reference").and_then(Value::as_bool) == Some(true),
        mask: l.get("mask").filter(|m| m.is_object()).map(|m| s(m, "mode").unwrap_or("show").to_string()),
        clip: l.get("clip").and_then(Value::as_bool) == Some(true),
        opacity: f_or(l, "opacity", 1.0),
        blend: s(l, "blend").unwrap_or("normal").to_string(),
        rig: l.get("rig").is_some_and(|r| !r.is_null()),
    }
}

/// The panel's rows, top of the picture first. A folder in `closed` shows only itself.
pub fn rows(doc: &Value, closed: &HashSet<String>) -> Vec<Row> {
    fn walk(nodes: &[TreeNode], closed: &HashSet<String>, out: &mut Vec<Row>) {
        for n in nodes.iter().rev() {
            match n {
                TreeNode::Layer { layer, depth } => out.push(Row::Layer(layer_row(layer, *depth))),
                TreeNode::Folder { folder, depth, children } => {
                    let id = s_or_empty(folder, "id").to_string();
                    let open = !closed.contains(&id);
                    out.push(Row::Folder { id, name: s_or_empty(folder, "name").to_string(), depth: *depth, open, visible: folder.get("visible").and_then(Value::as_bool).unwrap_or(true) });
                    if open {
                        walk(children, closed, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&layer_tree(doc), closed, &mut out);
    out
}

/// What dropping at `frac` (0 at the row's top edge, 1 at its bottom) of `target` means: above or below it, or into it when it is a folder.
pub fn drop_at(target: &Row, frac: f32) -> (Node, Drop) {
    match target {
        Row::Layer(l) => (Node::Layer(l.id.clone()), if frac < 0.5 { Drop::Above } else { Drop::Below }),
        Row::Folder { id, open, .. } => {
            let at = if frac < 0.3 {
                Drop::Above
            } else if frac > 0.7 {
                // Under a folder that is open is the top of what is inside it.
                if *open { Drop::Into } else { Drop::Below }
            } else {
                Drop::Into
            };
            (Node::Folder(id.clone()), at)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({"layers": [
            {"id": "a", "name": "A", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []},
            {"id": "b", "name": "B", "kind": "pixel", "pixelSize": 4, "visible": false, "locked": true, "opacity": 0.5, "onion": false, "folder": "f", "cels": []},
            {"id": "c", "name": "C", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "folder": "f", "mask": {"mode": "hide"}, "cels": []},
            {"id": "d", "name": "D", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []}
        ], "folders": {"f": {"id": "f", "name": "Folder", "visible": true, "opacity": 1}}})
    }

    #[test]
    fn the_top_of_the_picture_comes_first_and_a_shut_folder_hides_its_layers() {
        let all = rows(&doc(), &HashSet::new());
        let names: Vec<String> = all.iter().map(|r| match r { Row::Folder { name, .. } => format!("[{name}]"), Row::Layer(l) => l.name.clone() }).collect();
        assert_eq!(names, ["D", "[Folder]", "C", "B", "A"]);
        let shut: HashSet<String> = ["f".to_string()].into();
        assert_eq!(rows(&doc(), &shut).len(), 3);
        let Row::Layer(c) = &all[2] else { panic!() };
        assert_eq!((c.depth, c.mask.as_deref()), (1, Some("hide")));
        let Row::Layer(b) = &all[3] else { panic!() };
        assert_eq!((b.visible, b.locked, b.onion, b.opacity), (false, true, false, 0.5));
    }

    #[test]
    fn a_drop_on_a_layer_is_above_or_below_and_on_a_folder_it_can_go_in() {
        let all = rows(&doc(), &HashSet::new());
        assert_eq!(drop_at(&all[0], 0.2).1, Drop::Above);
        assert_eq!(drop_at(&all[0], 0.8).1, Drop::Below);
        assert_eq!(drop_at(&all[1], 0.1).1, Drop::Above);
        assert_eq!(drop_at(&all[1], 0.5).1, Drop::Into);
        assert_eq!(drop_at(&all[1], 0.9).1, Drop::Into);
        let shut: HashSet<String> = ["f".to_string()].into();
        assert_eq!(drop_at(&rows(&doc(), &shut)[1], 0.9).1, Drop::Below);
    }
}
