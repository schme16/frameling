//! Shared layers: one layer stack for a whole drawing (frames on boards). The document owns the layers; each artboard
//! keeps only its own cels on each of them, in `ArtboardContent.cels` (`src/core/sharedLayers.ts`). Pure functions on
//! layers, no store.
//!
//! What the TypeScript keeps per layer object (the same layer back for the same cels, the `siblings` map) is a cache
//! and an identity the renderer and the bound layers need; here a layer is a plain value, so those are left out.

use serde_json::Value;

use crate::jv;

/// `withCels`: the layer with other cels on it.
pub fn with_cels(layer: &Value, cels: &Value) -> Value {
    jv::with(layer, "cels", cels.clone())
}

/// `layersWithCels`: the stack as one artboard sees it: every layer of the stack, holding what that artboard has drawn
/// on it. A layer with nothing drawn on it here gets a fresh empty list, so the result is safe to draw into.
pub fn layers_with_cels(stack: &[Value], cels: Option<&Value>) -> Vec<Value> {
    stack
        .iter()
        .map(|l| match cels.and_then(|c| c.get(jv::s_or_empty(l, "id"))).filter(|c| jv::truthy(Some(c))) {
            Some(own) => with_cels(l, own),
            None => jv::with(l, "cels", Value::Array(Vec::new())),
        })
        .collect()
}

/// `celsOfStack`: what the open artboard has drawn on each layer of the stack, by layer id. Layers with nothing on them
/// are left out.
pub fn cels_of_stack(layers: &[Value]) -> Value {
    let mut out = serde_json::Map::new();
    for l in layers {
        if !jv::list(l, "cels").is_empty() {
            out.insert(jv::s_or_empty(l, "id").to_string(), l["cels"].clone());
        }
    }
    Value::Object(out)
}

/// `stackLook`: what a shared stack looks like apart from the drawing on it, as text that stays the same while nothing
/// about how the layers show has changed (JSON of a list per layer, with a missing value written as null).
pub fn stack_look(layers: &[Value]) -> String {
    let keys = ["id", "visible", "opacity", "blend", "effects", "mask", "clipToBelow", "folder", "reference", "depth", "bind", "label"];
    let rows: Vec<Value> = layers.iter().map(|l| Value::Array(keys.iter().map(|k| l.get(*k).cloned().unwrap_or(Value::Null)).collect())).collect();
    serde_json::to_string(&Value::Array(rows)).unwrap_or_default()
}
