//! What a Turn into command would work on right now (`src/convert/source.ts`): the layer you are on, the shapes or pixels picked, and the clip the
//! frame is in. Small and apart from the code that does the turning, so the command list can ask "is this available here?".

use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{list, s, s_or_empty};
use fl_doc::store::Store;
use fl_pixel::convert::scope::{clip_around, has_art};
use fl_pixel::convert::Way;
use fl_pixel::mask::Mask;
use serde_json::Value;

pub struct Source {
    pub layer: Value,
    pub frame: f64,
    /// Shape ids that are selected (shapes into pixels).
    pub selection: Vec<String>,
    /// Pixels that are selected (pixels into shapes).
    pub mask: Option<Mask>,
    /// The clip the frame is in, if any: its first and last frame.
    pub clip: Option<(f64, f64)>,
}

impl Source {
    /// Only part of the drawing is picked (shapes or pixels), so only this drawing can be turned.
    pub fn has_pick(&self) -> bool {
        !self.selection.is_empty() || self.mask.is_some()
    }
}

/// True when the artboard that is open is a variation of another.
pub fn editing_variation(doc: &Value) -> bool {
    let Some(o) = doc.as_object() else { return false };
    if !list(doc, "artboards").iter().any(|a| a.get("variationOf").is_some_and(|v| !v.is_null())) {
        return false;
    }
    let Some(id) = fl_format::variations::active_id(o) else { return false };
    list(doc, "artboards").iter().any(|a| s(a, "id") == Some(id.as_str()) && a.get("variationOf").is_some_and(|v| !v.is_null()))
}

/// What `way` would work on right now, or a plain-words reason it can't. `mask` is the pixel selection, `clicked_clip` the clip picked on the
/// timeline (it counts when it holds the frame, else the clip the frame is in).
pub fn source_now(way: Way, store: &Store, mask: Option<Mask>, clicked_clip: Option<&str>) -> Result<Source, String> {
    let doc = store.doc();
    let ui = store.ui();
    let layer = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| list(doc, "layers").last());
    let need = if way == Way::Pixels { "vector" } else { "pixel" };
    let Some(layer) = layer.filter(|l| s(l, "kind") == Some(need)) else {
        return Err(if way == Way::Pixels { "Pick a layer of shapes (a vector layer) first." } else { "Pick a pixel layer first." }.to_string());
    };
    if editing_variation(doc) {
        return Err("This is a variation, so layers can’t change kind here. Go to the original.".to_string());
    }
    if layer.get("locked").and_then(Value::as_bool) == Some(true) {
        return Err("This layer is locked. Unlock it first.".to_string());
    }
    if !has_art(doc, layer) {
        return Err(if way == Way::Pixels { "There are no shapes on this layer yet." } else { "There are no pixels on this layer yet." }.to_string());
    }
    let mask = if way == Way::Shapes { mask } else { None };
    let drawing = cel_at(layer, ui.frame).and_then(|i| list(layer, "cels").get(i)).and_then(|c| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId")));
    let ids: Vec<String> = match drawing.as_deref().filter(|d| way == Way::Pixels && s(d, "kind") == Some("vector")) {
        Some(d) => ui.selection.iter().filter(|id| list(d, "shapes").iter().any(|x| s(x, "id") == Some(id.as_str()))).cloned().collect(),
        None => Vec::new(),
    };
    let clip = clip_around(list(doc, "clips"), ui.frame, clicked_clip);
    Ok(Source { layer: layer.clone(), frame: ui.frame, selection: ids, mask, clip })
}
