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
    /// The id of the layer it is a pair with, and the folder it is in.
    pub pair: Option<String>,
    pub folder: Option<String>,
    /// The other half, when a pair is shown as one row: this is its top half, and the row stands for both (`foldPairs`).
    pub half: Option<Box<LayerRow>>,
}

/// A pair's name for its row: the layers' name without the "(pixels)" or "(vectors)" tag (`pairName`).
pub fn pair_name(name: &str) -> String {
    crate::app::timeline::layer_menu::pair_name(name)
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
        pair: s(l, "pair").map(String::from),
        folder: s(l, "folder").map(String::from),
        half: None,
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
    fold_pairs(out)
}

/// Shows each pair as one row: the top half's row, carrying the bottom half as `half`. Only halves that sit side by side in one folder (so they
/// are neighbours in the rows) are joined; a pair split apart by hand stays two rows (`foldPairs`).
pub fn fold_pairs(rows: Vec<Row>) -> Vec<Row> {
    let drawn = |l: &LayerRow| matches!(l.kind.as_str(), "vector" | "pixel");
    let mut out: Vec<Row> = Vec::new();
    let mut it = rows.into_iter().peekable();
    while let Some(row) = it.next() {
        if let (Row::Layer(a), Some(Row::Layer(b))) = (&row, it.peek()) {
            if a.pair.as_deref() == Some(b.id.as_str()) && b.pair.as_deref() == Some(a.id.as_str()) && a.kind != b.kind && drawn(a) && drawn(b) && a.folder == b.folder {
                let Some(Row::Layer(b)) = it.next() else { unreachable!() };
                let Row::Layer(mut a) = row else { unreachable!() };
                a.half = Some(Box::new(b));
                out.push(Row::Layer(a));
                continue;
            }
        }
        out.push(row);
    }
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

    fn pair_doc(second_kind: &str, folder_b: Option<&str>) -> Value {
        let mut b = json!({"id": "b", "name": "Bird (vectors)", "kind": second_kind, "pair": "a", "cels": []});
        if let Some(f) = folder_b {
            b["folder"] = json!(f);
        }
        json!({"layers": [
            {"id": "a", "name": "Bird (pixels)", "kind": "pixel", "pixelSize": 4, "pair": "b", "cels": []},
            b,
            {"id": "c", "name": "Plain", "kind": "vector", "cels": []},
        ]})
    }

    #[test]
    fn a_pair_is_one_row_carrying_its_other_half() {
        let all = rows(&pair_doc("vector", None), &HashSet::new());
        assert_eq!(all.len(), 2, "the pair is one row and the plain layer another");
        let Row::Layer(top) = &all[1] else { panic!() };
        // Rows run from the top of the picture, so the plain layer is first, then the pair: its upper half is the row and the lower one rides with it.
        assert_eq!((top.id.as_str(), top.half.as_ref().map(|h| h.id.as_str())), ("b", Some("a")));
        assert_eq!(pair_name(&top.name), "Bird");
    }

    #[test]
    fn halves_split_apart_by_a_folder_or_of_one_kind_stay_two_rows() {
        let mut doc = pair_doc("vector", None);
        doc["folders"] = json!({"f": {"id": "f", "name": "F"}});
        doc["layers"][1]["folder"] = json!("f");
        let all = rows(&doc, &HashSet::new());
        assert!(all.iter().all(|r| !matches!(r, Row::Layer(l) if l.half.is_some())), "in different folders: two rows");
        let same_kind = rows(&pair_doc("pixel", None), &HashSet::new());
        assert!(same_kind.iter().all(|r| !matches!(r, Row::Layer(l) if l.half.is_some())));
    }
}

/// What a double-click on a layer's row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoubleClick {
    /// On the name: type a new one.
    Rename,
    /// Anywhere else on the row: open the Layer window (name, see-through, blend, effects).
    Window,
}

/// A double-click lands on the name when the pointer is over the words themselves, and on the row when it is anywhere else.
pub fn double_click_goes(name: Option<egui::Rect>, at: Option<egui::Pos2>) -> DoubleClick {
    match (name, at) {
        (Some(r), Some(p)) if r.contains(p) => DoubleClick::Rename,
        _ => DoubleClick::Window,
    }
}

#[cfg(test)]
mod double_click_tests {
    use super::*;
    use egui::{pos2, Rect};

    #[test]
    fn the_name_renames_and_the_rest_of_the_row_opens_the_window() {
        let name = Rect::from_min_max(pos2(40.0, 8.0), pos2(120.0, 28.0));
        assert_eq!(double_click_goes(Some(name), Some(pos2(60.0, 18.0))), DoubleClick::Rename);
        assert_eq!(double_click_goes(Some(name), Some(pos2(200.0, 18.0))), DoubleClick::Window);
        assert_eq!(double_click_goes(Some(name), Some(pos2(10.0, 18.0))), DoubleClick::Window);
        assert_eq!(double_click_goes(None, Some(pos2(60.0, 18.0))), DoubleClick::Window);
        assert_eq!(double_click_goes(Some(name), None), DoubleClick::Window);
    }
}
