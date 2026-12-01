//! The timeline's rows, top first (`src/effects/rows.ts`): a header row for each folder, then what is in it (unless the
//! folder is folded shut), and every other layer. The layer list and the frame grid both lay out from this, so they always
//! line up. Layers are named by their place in the document's layer list, so the rows can be kept while the document is read.

use fl_doc::folders::{layer_tree, node_layers, TreeNode};
use fl_doc::jv::s;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug)]
pub enum TimelineRow {
    /// `depth` is how many folders it sits in (0 on the stage), for the indent.
    Layer {
        layer: usize,
        in_folder: bool,
        depth: usize,
        /// The pair's other half, when the two are shown as one row (see [`fold_pairs`]).
        half: Option<usize>,
    },
    Folder {
        /// The folder itself (its name, whether it shows).
        folder: Value,
        layer_ids: Vec<String>,
        collapsed: bool,
        depth: usize,
        parent: Option<String>,
    },
}

/// Builds the rows. Folders inside folders follow their parent; a folded folder hides everything in it.
pub fn timeline_rows(doc: &Value, collapsed: &BTreeSet<String>) -> Vec<TimelineRow> {
    let at: HashMap<&str, usize> = fl_doc::jv::list(doc, "layers").iter().enumerate().filter_map(|(i, l)| s(l, "id").map(|id| (id, i))).collect();
    let mut out = Vec::new();
    fn walk(nodes: &[TreeNode], at: &HashMap<&str, usize>, collapsed: &BTreeSet<String>, out: &mut Vec<TimelineRow>) {
        // The tree is bottom first; the timeline is top first.
        for n in nodes.iter().rev() {
            match n {
                TreeNode::Layer { layer, depth } => {
                    let i = at.get(s(layer, "id").unwrap_or("")).copied().unwrap_or(0);
                    out.push(TimelineRow::Layer { layer: i, in_folder: *depth > 0, depth: *depth, half: None });
                }
                TreeNode::Folder { folder, depth, children } => {
                    let id = s(folder, "id").unwrap_or("");
                    let shut = collapsed.contains(id);
                    let mut ids: Vec<String> = node_layers(n).iter().map(|l| s(l, "id").unwrap_or("").to_string()).collect();
                    ids.reverse();
                    out.push(TimelineRow::Folder { folder: (*folder).clone(), layer_ids: ids, collapsed: shut, depth: *depth, parent: s(folder, "parent").map(str::to_string) });
                    if !shut {
                        walk(children, at, collapsed, out);
                    }
                }
            }
        }
    }
    walk(&layer_tree(doc), &at, collapsed, &mut out);
    out
}

/// Shows each pair as one row: the top half's row, carrying the bottom half as `half`. Only halves that sit side by side in
/// one folder (so they are neighbours in the rows) are joined; a pair split apart by hand stays two rows.
pub fn fold_pairs(doc: &Value, rows: &[TimelineRow]) -> Vec<TimelineRow> {
    let layers = fl_doc::jv::list(doc, "layers");
    let pair_of = |i: usize| s(&layers[i], "pair");
    if !rows.iter().any(|r| matches!(r, TimelineRow::Layer { layer, .. } if fl_doc::jv::has(&layers[*layer], "pair"))) {
        return rows.to_vec();
    }
    let drawn = |i: usize| matches!(s(&layers[i], "kind"), Some("vector") | Some("pixel"));
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if let (TimelineRow::Layer { layer: a, in_folder, depth, .. }, Some(TimelineRow::Layer { layer: b, .. })) = (&rows[i], rows.get(i + 1)) {
            let (la, lb) = (&layers[*a], &layers[*b]);
            if pair_of(*a) == s(lb, "id") && pair_of(*b) == s(la, "id") && pair_of(*a).is_some() && s(la, "kind") != s(lb, "kind") && drawn(*a) && drawn(*b) && s(la, "folder") == s(lb, "folder") {
                out.push(TimelineRow::Layer { layer: *a, in_folder: *in_folder, depth: *depth, half: Some(*b) });
                i += 2;
                continue;
            }
        }
        out.push(rows[i].clone());
        i += 1;
    }
    out
}

/// The row a layer shows on: its own, or its folder's header when the folder is shut. None when it's not there.
pub fn row_of_layer(doc: &Value, rows: &[TimelineRow], layer_id: Option<&str>) -> Option<usize> {
    let id = layer_id.filter(|i| !i.is_empty())?;
    let layers = fl_doc::jv::list(doc, "layers");
    rows.iter()
        .position(|r| matches!(r, TimelineRow::Layer { layer, .. } if s(&layers[*layer], "id") == Some(id)))
        .or_else(|| rows.iter().position(|r| matches!(r, TimelineRow::Folder { layer_ids, .. } if layer_ids.iter().any(|x| x == id))))
}
