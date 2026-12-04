//! Small readers on the plain document, from `src/core/doc.ts`.

use serde_json::{Value, json};

/// A number at `key`, 0 when missing.
pub fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// The document's layers, bottom first.
pub fn layers(doc: &Value) -> &[Value] {
    doc.get("layers").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// `findLayer`.
pub fn find_layer<'a>(doc: &'a Value, id: Option<&str>) -> Option<&'a Value> {
    let id = id.filter(|s| !s.is_empty())?;
    layers(doc).iter().find(|l| l.get("id").and_then(Value::as_str) == Some(id))
}

/// `celAt`: the index of the cel showing at `frame` on a layer (cels are kept sorted by start).
pub fn cel_at(layer: &Value, frame: f64) -> Option<usize> {
    let cels = layer.get("cels").and_then(Value::as_array)?;
    for (i, c) in cels.iter().enumerate() {
        let (start, length) = (num(c, "start"), num(c, "length"));
        if frame >= start && frame < start + length {
            return Some(i);
        }
        if start > frame {
            break;
        }
    }
    None
}

/// The id of the top layer, if any.
pub fn top_layer_id(doc: &Value) -> Option<String> {
    layers(doc).last().and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string)
}

// ---------------------------------------------------------------- ids and new things (`src/core/doc.ts`)

use std::cell::{Cell, RefCell};

use fl_format::load::js::n;
use fl_format::load::Blobs;
use fl_geom::js::round;

/// Hands out ids: a prefix in, an id out.
pub type UidSource = Box<dyn Fn(&str) -> String>;

thread_local! {
    static UID_SOURCE: RefCell<Option<UidSource>> = const { RefCell::new(None) };
    static UID_COUNTER: Cell<u64> = const { Cell::new(0) };
}

/// `setUidSource`: ids come from `source` instead (steady ids for the goldens); None goes back to the real ones.
/// Per thread, so tests that run side by side do not share a counter.
pub fn set_uid_source(source: Option<UidSource>) {
    UID_SOURCE.with(|s| *s.borrow_mut() = source);
}

/// `uid`: a short unique id.
pub fn uid(prefix: &str) -> String {
    if let Some(id) = UID_SOURCE.with(|s| s.borrow().as_ref().map(|f| f(prefix))) {
        return id;
    }
    let count = UID_COUNTER.with(|c| {
        c.set((c.get() + 1) % 1_679_616);
        c.get()
    });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut tail = String::new();
    let mut x = (now as u64) ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ count.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    for _ in 0..4 {
        tail.push(char::from_digit((x % 36) as u32, 36).unwrap());
        x /= 36;
    }
    format!("{prefix}{}{}{tail}", base36((now / 1_000_000) as u64 % 2_176_782_336), format_args!("{:0>4}", base36(count)))
}

fn base36(mut x: u64) -> String {
    if x == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while x > 0 {
        out.push(char::from_digit((x % 36) as u32, 36).unwrap());
        x /= 36;
    }
    out.iter().rev().collect()
}

/// A byte array that goes with a document's Value (see [`fl_format::load::Blobs`]): `to` takes the bytes of `from`, or
/// none at all when `from` is None. Settlers ask for these and the store makes them when the change they belong to lands.
#[derive(Debug, Clone, PartialEq)]
pub struct BlobCopy {
    pub to: String,
    pub from: Option<String>,
    /// Bytes the edit worked out itself (a trimmed block, a drawing made from shapes, a refitted grid): they go in whole,
    /// as a new key, so the key an older step points at still holds what it held.
    pub made: Option<std::sync::Arc<Vec<u8>>>,
}

impl BlobCopy {
    /// A copy of the bytes under `from`, or an empty array when `from` is None.
    pub fn copy(to: impl Into<String>, from: Option<String>) -> BlobCopy {
        BlobCopy { to: to.into(), from, made: None }
    }

    /// Bytes the edit made.
    pub fn made(to: impl Into<String>, bytes: Vec<u8>) -> BlobCopy {
        BlobCopy { to: to.into(), from: None, made: Some(std::sync::Arc::new(bytes)) }
    }

    /// Puts the bytes where the request says.
    pub fn apply(&self, blobs: &mut Blobs) {
        if let Some(m) = &self.made {
            blobs.insert(self.to.clone(), m.clone());
            return;
        }
        let bytes = self.from.as_ref().and_then(|f| blobs.get_shared(f).cloned()).unwrap_or_default();
        blobs.insert(self.to.clone(), bytes);
    }
}

/// `{"$blob": key}`, the stand-in for a byte array in the Value.
pub fn blob_key(v: &Value) -> Option<&str> {
    match v {
        Value::Object(o) if o.len() == 1 => o.get("$blob").and_then(Value::as_str),
        _ => None,
    }
}

/// `newVectorLayer`.
pub fn new_vector_layer(name: &str) -> Value {
    json!({"id": uid("l"), "name": name, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []})
}

/// `newPixelLayer`.
pub fn new_pixel_layer(name: &str, pixel_size: f64) -> Value {
    json!({"id": uid("l"), "name": name, "kind": "pixel", "pixelSize": n(1f64.max(round(pixel_size))), "visible": true, "locked": false, "opacity": 1, "cels": []})
}

/// Tile size used before a document has a tileset.
pub const DEFAULT_TILE_SIZE: f64 = 16.0;

/// `tileOrigin`.
pub fn tile_origin(doc: &Value, pixel_size: f64) -> (f64, f64) {
    let Some(ts) = doc.get("tileset").filter(|t| t.is_object()) else { return (0.0, 0.0) };
    let (gx, gy) = (num(ts, "gridX"), num(ts, "gridY"));
    ((if gx > 0.0 { gx - num(ts, "tileWidth") } else { 0.0 }) * pixel_size, (if gy > 0.0 { gy - num(ts, "tileHeight") } else { 0.0 }) * pixel_size)
}

/// `tilemapGrid`: how many tiles fit across and down the stage on a tilemap layer.
pub fn tilemap_grid(doc: &Value, layer: &Value) -> (f64, f64) {
    let ps = num(layer, "pixelSize");
    let ts = doc.get("tileset").filter(|t| t.is_object());
    let size = |k: &str| ts.and_then(|t| t.get(k)).and_then(Value::as_f64).unwrap_or(DEFAULT_TILE_SIZE) * ps;
    let (tw, th) = (size("tileWidth"), size("tileHeight"));
    let (ox, oy) = tile_origin(doc, ps);
    (1f64.max(((num(doc, "width") - ox) / tw).ceil()), 1f64.max(((num(doc, "height") - oy) / th).ceil()))
}

/// `newDrawingFor`: a fresh, empty drawing of the right kind for a layer. A pixel drawing's empty byte array is asked
/// for in `copies`.
pub fn new_drawing_for(doc: &Value, layer: &Value, copies: &mut Vec<BlobCopy>) -> Value {
    match layer.get("kind").and_then(Value::as_str) {
        Some("pixel") => {
            let id = uid("p");
            let key = format!("drawing:{id}");
            copies.push(BlobCopy::copy(key.clone(), None));
            json!({"id": id, "kind": "pixel", "width": 0, "height": 0, "pixels": {"$blob": key}})
        }
        Some("tilemap") => {
            let (columns, rows) = tilemap_grid(doc, layer);
            json!({"id": uid("t"), "kind": "tilemap", "columns": n(columns), "rows": n(rows), "cells": vec![0; (columns * rows) as usize]})
        }
        Some("camera") => json!({"id": uid("k"), "kind": "camera", "view": {"x": n(num(doc, "width") / 2.0), "y": n(num(doc, "height") / 2.0), "zoom": 1, "rotation": 0}}),
        _ => json!({"id": uid("v"), "kind": "vector", "shapes": []}),
    }
}

/// `pruneDrawings`: the ids of the drawings nothing points at (no cel, no tile frame), in the order the document lists them.
pub fn unused_drawings(doc: &Value) -> Vec<String> {
    let mut used: std::collections::HashSet<&str> = std::collections::HashSet::new();
    fn arr(v: Option<&Value>) -> &[Value] {
        v.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
    }
    fn cels_of<'a>(cels: Option<&'a Value>, used: &mut std::collections::HashSet<&'a str>) {
        for c in cels.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            if let Some(id) = c.get("drawingId").and_then(Value::as_str) {
                used.insert(id);
            }
        }
    }
    fn layers_of<'a>(layers: Option<&'a Value>, used: &mut std::collections::HashSet<&'a str>) {
        for l in layers.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            cels_of(l.get("cels"), used);
        }
    }
    // Symbols' layers (and layers set aside while one is open) use the same drawings.
    for f in arr(doc.get("editing")) {
        layers_of(f.get("layers"), &mut used);
    }
    layers_of(doc.get("layers"), &mut used);
    if let Some(Value::Object(syms)) = doc.get("symbols") {
        for s in syms.values() {
            layers_of(s.get("layers"), &mut used);
        }
    }
    for a in arr(doc.get("artboards")) {
        // Artboards that aren't open keep their layers aside.
        if let Some(content) = a.get("content").filter(|c| !c.is_null() && !matches!(c, Value::Bool(false))) {
            layers_of(content.get("layers"), &mut used);
            // Shared layers: what this artboard drew on each layer of the document's stack.
            if let Some(Value::Object(by_layer)) = content.get("cels") {
                for cels in by_layer.values() {
                    cels_of(Some(cels), &mut used);
                }
            }
        }
        // A variation that is open has its added keys' drawings only in its overrides.
        let Some(ls) = a.get("overrides").and_then(|o| o.get("layers")).filter(|l| l.is_object()) else { continue };
        for l in arr(ls.get("added")) {
            cels_of(l.get("cels"), &mut used);
        }
        if let Some(Value::Object(items)) = ls.get("items") {
            for it in items.values() {
                let sub = it.get("sub");
                for c in arr(sub.and_then(|s| s.get("added"))) {
                    if let Some(id) = c.get("drawingId").and_then(Value::as_str) {
                        used.insert(id);
                    }
                }
                // A key of the original that now shows another drawing is a patch of its drawingId.
                if let Some(Value::Object(cs)) = sub.and_then(|s| s.get("items")) {
                    for c in cs.values() {
                        if let Some(id) = c.get("patch").and_then(|p| p.get("set")).and_then(|s| s.get("drawingId")).and_then(Value::as_str) {
                            used.insert(id);
                        }
                    }
                }
            }
        }
    }
    for t in arr(doc.get("tileset").and_then(|t| t.get("tiles"))) {
        for f in arr(t.get("frames")) {
            if let Some(id) = f.get("drawingId").and_then(Value::as_str) {
                used.insert(id);
            }
        }
    }
    match doc.get("drawings") {
        Some(Value::Object(d)) => d.keys().filter(|k| !used.contains(k.as_str())).cloned().collect(),
        _ => Vec::new(),
    }
}
