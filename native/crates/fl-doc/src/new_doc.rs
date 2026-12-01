//! A new empty drawing (`newDoc` in `src/core/doc.ts`): one layer and the usual swatches. Shared by the New drawing screen (`fl-app`) and
//! the importers (`fl-import`), so there is one copy of it. Held to `goldens/save/new-docs.json`, with the same ids in the same order.

use crate::doc::{new_pixel_layer, new_vector_layer, uid};
use fl_format::load::js::n;
use serde_json::{Map, Value, json};

/// The format version a new drawing is made at (`FORMAT_VERSION` in `src/core/format.ts`).
pub const NEW_DOC_VERSION: i64 = 3;

pub const DEFAULT_SWATCHES: [(&str, &str); 10] = [("Ink", "#1d1b26"), ("Paper", "#fffaf0"), ("Sunny", "#ffc94a"), ("Peach", "#ff9e6d"), ("Rose", "#ff6f91"), ("Grape", "#9b7bff"), ("Sky", "#5ab8ff"), ("Mint", "#4fd1a5"), ("Leaf", "#6abf4b"), ("Stone", "#8a8598")];

/// What `newDoc` takes.
#[derive(Clone, Debug, Default)]
pub struct NewDoc {
    pub name: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub fps: Option<f64>,
    pub length: Option<f64>,
    /// None is the white page; Some(None) is see-through.
    pub background: Option<Option<String>>,
    pub animated: Option<bool>,
    pub pixel_size: Option<f64>,
}

/// `newDoc`: an empty drawing with one layer and the usual swatches.
pub fn new_doc(o: &NewDoc) -> Value {
    let mut m = Map::new();
    m.insert("format".into(), json!("frameling"));
    m.insert("version".into(), json!(NEW_DOC_VERSION));
    m.insert("lineage".into(), json!(true));
    m.insert("id".into(), json!(uid("d")));
    m.insert("name".into(), json!(o.name.clone().unwrap_or_else(|| "Untitled".into())));
    m.insert("width".into(), n(o.width.unwrap_or(1280.0)));
    m.insert("height".into(), n(o.height.unwrap_or(720.0)));
    m.insert("fps".into(), n(o.fps.unwrap_or(12.0)));
    // A still picture is one frame; asking for no animation without a length gives that.
    m.insert("length".into(), n(o.length.unwrap_or(if o.animated == Some(false) { 1.0 } else { 24.0 })));
    if let Some(a) = o.animated {
        m.insert("animated".into(), json!(a));
    }
    m.insert("background".into(), match &o.background {
        None => json!("#ffffff"),
        Some(b) => json!(b),
    });
    // The swatches take their ids before the layer does (`doc.swatches` is built first in `newDoc`).
    let swatches: Vec<Value> = DEFAULT_SWATCHES.iter().map(|(name, color)| json!({"id": uid("s"), "name": name, "color": color})).collect();
    let layer = match o.pixel_size {
        Some(ps) => new_pixel_layer("Layer 1", ps),
        None => new_vector_layer("Layer 1"),
    };
    m.insert("layers".into(), json!([layer]));
    m.insert("drawings".into(), json!({}));
    m.insert("clips".into(), json!([]));
    m.insert("markers".into(), json!([]));
    m.insert("swatches".into(), Value::Array(swatches));
    Value::Object(m)
}

