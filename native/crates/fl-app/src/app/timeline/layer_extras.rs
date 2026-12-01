//! Solo and colour labels from the timeline's layer header (`src/timeline/layerExtras.ts`): the questions only. Showing
//! only one layer is an edit, which comes with the editing.

use fl_doc::jv::{list, s};
use serde_json::Value;

/// True when this is the only layer showing (cameras don't count: they draw nothing).
pub fn is_solo(doc: &Value, layer_id: &str) -> bool {
    let drawn: Vec<&Value> = list(doc, "layers").iter().filter(|l| s(l, "kind") != Some("camera")).collect();
    if drawn.len() < 2 {
        return false;
    }
    let shown = |l: &Value| fl_doc::jv::truthy(l.get("visible"));
    drawn.iter().all(|l| if s(l, "id") == Some(layer_id) { shown(l) } else { !shown(l) })
}

/// The colour a layer takes on the timeline: its label, or its kind's own colour (`layerColorClass`, without the `tl-lc-`).
pub fn layer_colour_name(layer: &Value) -> String {
    if let Some(l) = s(layer, "label").filter(|l| !l.is_empty()) {
        return l.to_string();
    }
    if s(layer, "kind") == Some("vector") && fl_doc::jv::has(layer, "rig") {
        return "bones".to_string();
    }
    s(layer, "kind").unwrap_or("vector").to_string()
}

/// The colour labels a layer can have, in the order today's menu lists them (`LAYER_LABELS`).
pub const LAYER_LABELS: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];

/// A label in the words the menu uses (`LABEL_WORDS`).
pub fn label_words(label: &str) -> &'static str {
    match label {
        "red" => "Red",
        "orange" => "Orange",
        "yellow" => "Yellow",
        "green" => "Green",
        "teal" => "Teal",
        "blue" => "Blue",
        "purple" => "Purple",
        "pink" => "Pink",
        _ => "None",
    }
}
