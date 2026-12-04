//! What an import hands over: layers with their drawings, ready to become a new drawing or to join the open one
//! (`src/import/pieces.ts`). Plain data in and out, so every part is tested.

use crate::common::{Placed, new_doc, NewDoc, pixel_drawing, trim_pixels};
use fl_doc::doc::{new_vector_layer, uid};
use fl_doc::draft::Draft;
use fl_format::blobs::Blobs;
use fl_format::load::js::n;
use serde_json::{Map, Value, json};

/// Frames a still picture is held for in a drawing of its own, so it shows while you animate other things over it.
pub const STILL_LENGTH: f64 = 24.0;
/// The longest side of a drawing of its own.
pub const MAX_SIDE: f64 = 4096.0;

#[derive(Clone, Copy, Debug)]
pub struct Stage {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Default)]
pub struct Pieces {
    /// The size of the picture the layers were made for, in pixels.
    pub width: f64,
    pub height: f64,
    /// Bottom first, like a drawing's own.
    pub layers: Vec<Value>,
    pub drawings: Map<String, Value>,
    pub folders: Map<String, Value>,
    /// Colours the file came with, for the drawing's swatches.
    pub swatches: Option<Vec<(String, String)>>,
    /// Set when a picture was made smaller to fit (1 = as it was drawn).
    pub scale: Option<f64>,
    /// The bytes of the pixel drawings, by `drawing:<id>`.
    pub blobs: Blobs,
}

/// How much to scale a picture of `w` x `h` so it fits in `stage`: 1 when it fits already, smaller when it doesn't.
pub fn fit_scale(w: f64, h: f64, stage: Stage) -> f64 {
    if w <= stage.width && h <= stage.height { 1.0 } else { (stage.width / w).min(stage.height / h) }
}

/// A drawing moved by (dx, dy) art pixels and cut to the grid; None when nothing of it is left on the grid.
pub fn shift_drawing(d: &Value, bytes: &[u8], dx: i64, dy: i64, grid_w: i64, grid_h: i64) -> Option<(Value, Vec<u8>)> {
    let g = |k: &str| d.get(k).and_then(Value::as_i64).unwrap_or(0);
    let (dw, dh) = (g("width"), g("height"));
    let x0 = g("x") + dx;
    let y0 = g("y") + dy;
    let l = x0.max(0);
    let t = y0.max(0);
    let r = grid_w.min(x0 + dw);
    let b = grid_h.min(y0 + dh);
    if r <= l || b <= t {
        return None;
    }
    let (w, h) = ((r - l) as usize, (b - t) as usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        let from = (((t + y as i64 - y0) * dw + (l - x0)) * 4) as usize;
        if let Some(src) = bytes.get(from..from + w * 4) {
            px[y * w * 4..(y + 1) * w * 4].copy_from_slice(src);
        }
    }
    let tr = trim_pixels(px, w, h, l, t);
    if tr.width == 0 || tr.height == 0 {
        return None;
    }
    let mut out = Map::new();
    out.insert("id".into(), d["id"].clone());
    out.insert("kind".into(), json!("pixel"));
    out.insert("width".into(), json!(tr.width));
    out.insert("height".into(), json!(tr.height));
    if tr.x != 0 {
        out.insert("x".into(), json!(tr.x));
    }
    if tr.y != 0 {
        out.insert("y".into(), json!(tr.y));
    }
    let key = format!("drawing:{}", d["id"].as_str().unwrap_or(""));
    out.insert("pixels".into(), json!({"$blob": key}));
    Some((Value::Object(out), tr.pixels))
}

/// One shape moved and scaled (`mapShape`): points, curves, line widths, gradients and text.
pub fn move_shape(s: &Value, k: f64, dx: f64, dy: f64) -> Value {
    let mut s = s.clone();
    let f = |t: &Value, key: &str| t.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let pt = |p: &mut Value| {
        let (x, y) = (f(p, "x"), f(p, "y"));
        p["x"] = n(x * k + dx);
        p["y"] = n(y * k + dy);
    };
    let grad = |g: &mut Value| {
        for key in ["from", "to"] {
            if let Some(p) = g.get_mut(key) {
                pt(p);
            }
        }
    };
    if s["type"] == "path" {
        if let Some(paths) = s.get_mut("paths").and_then(Value::as_array_mut) {
            for sp in paths {
                if let Some(points) = sp.get_mut("points").and_then(Value::as_array_mut) {
                    for p in points {
                        pt(p);
                        if p.get("c1").is_some() && p.get("c2").is_some() {
                            pt(&mut p["c1"]);
                            pt(&mut p["c2"]);
                        }
                    }
                }
            }
        }
        if let Some(st) = s.get_mut("stroke").filter(|v| v.is_object()) {
            let w = f(st, "width");
            st["width"] = n(w * k);
        }
        for key in ["fillGradient", "strokeGradient"] {
            if let Some(g) = s.get_mut(key) {
                grad(g);
            }
        }
    } else if s["type"] == "text" {
        if let Some(t) = s.get_mut("transform") {
            let (x, y, sx, sy) = (f(t, "x"), f(t, "y"), f(t, "scaleX"), f(t, "scaleY"));
            t["x"] = n(x * k + dx);
            t["y"] = n(y * k + dy);
            t["scaleX"] = n(sx * k);
            t["scaleY"] = n(sy * k);
        }
    }
    s
}

/// One vector layer per group of shapes, each on a drawing held for `length` frames (`vectorPieces`).
pub struct VectorLayerIn {
    pub name: String,
    pub visible: bool,
    pub opacity: Option<f64>,
    pub locked: bool,
    pub shapes: Vec<Value>,
}

pub fn vector_pieces(layers: &[VectorLayerIn], size: Stage, stage: Option<Stage>, length: f64) -> Pieces {
    // Into an open drawing: as big as it was drawn when it fits, smaller when it doesn't, and in the middle.
    let k = match stage {
        Some(st) => fit_scale(size.width, size.height, st),
        None => fl_geom::js::min(1.0, MAX_SIDE / fl_geom::js::max(size.width, size.height)),
    };
    let (dx, dy) = match stage {
        Some(st) => (((st.width - size.width * k) / 2.0).floor(), ((st.height - size.height * k) / 2.0).floor()),
        None => (0.0, 0.0),
    };
    let (w, h) = match stage {
        Some(st) => (st.width, st.height),
        None => (fl_geom::js::max(1.0, fl_geom::js::round(size.width * k)), fl_geom::js::max(1.0, fl_geom::js::round(size.height * k))),
    };
    let mut out = Pieces { width: w, height: h, scale: (k < 1.0).then_some(k), ..Default::default() };
    for l in layers {
        let mut layer = new_vector_layer(&l.name);
        layer["visible"] = json!(l.visible);
        if let Some(o) = l.opacity {
            layer["opacity"] = n(o);
        }
        if l.locked {
            layer["locked"] = json!(true);
        }
        let id = uid("v");
        let shapes: Vec<Value> = if k == 1.0 && dx == 0.0 && dy == 0.0 { l.shapes.clone() } else { l.shapes.iter().map(|s| move_shape(s, k, dx, dy)).collect() };
        out.drawings.insert(id.clone(), json!({"id": id, "kind": "vector", "shapes": shapes}));
        layer["cels"].as_array_mut().unwrap().push(json!({"id": uid("c"), "start": 0, "length": n(length), "drawingId": id}));
        out.layers.push(layer);
    }
    out
}

/// Pixel pieces centred on `stage` (cut off where they hang over). Returns the pieces and whether anything was cut off.
pub fn centre_on(p: &Pieces, stage: Stage) -> (Pieces, bool) {
    let dx = ((stage.width - p.width) / 2.0).floor();
    let dy = ((stage.height - p.height) / 2.0).floor();
    let mut drawings = Map::new();
    let mut blobs = Blobs::new();
    let mut cut_off = p.width > stage.width || p.height > stage.height;
    let mut layers = Vec::new();
    for l in &p.layers {
        let kind = l["kind"].as_str().unwrap_or("");
        if kind == "vector" {
            // Vector layers (text from a layered file) move with the picture: the same shift, shapes and all.
            for c in l["cels"].as_array().into_iter().flatten() {
                let id = c["drawingId"].as_str().unwrap_or("");
                if let Some(v) = p.drawings.get(id).filter(|v| v["kind"] == "vector") {
                    let mut v = v.clone();
                    if let Some(a) = v["shapes"].as_array_mut() {
                        for sh in a.iter_mut() {
                            *sh = move_shape(sh, 1.0, dx, dy);
                        }
                    }
                    drawings.insert(id.to_string(), v);
                }
            }
            layers.push(l.clone());
            continue;
        }
        if kind != "pixel" {
            layers.push(l.clone());
            continue;
        }
        let mut cels = Vec::new();
        for c in l["cels"].as_array().into_iter().flatten() {
            let id = c["drawingId"].as_str().unwrap_or("");
            let Some(d) = p.drawings.get(id).filter(|d| d["kind"] == "pixel") else { continue };
            let bytes = p.blobs.get(&format!("drawing:{id}")).cloned().unwrap_or_default();
            match shift_drawing(d, &bytes, dx as i64, dy as i64, stage.width as i64, stage.height as i64) {
                Some((moved, px)) => {
                    blobs.insert(format!("drawing:{id}"), px);
                    drawings.insert(id.to_string(), moved);
                    cels.push(c.clone());
                }
                None => {
                    if d["width"].as_f64().unwrap_or(0.0) > 0.0 && d["height"].as_f64().unwrap_or(0.0) > 0.0 {
                        cut_off = true;
                    }
                }
            }
        }
        let mut l2 = l.clone();
        l2["cels"] = Value::Array(cels);
        layers.push(l2);
    }
    (Pieces { width: stage.width, height: stage.height, layers, drawings, folders: p.folders.clone(), swatches: None, scale: None, blobs }, cut_off)
}

/// A new drawing made of the pieces (its first layer is replaced either way). `length` None makes it a still picture.
pub fn doc_from_pieces(p: &Pieces, name: &str, length: Option<f64>, fps: Option<f64>) -> Value {
    let mut doc = new_doc(&NewDoc { name: name.to_string(), width: p.width.max(1.0), height: p.height.max(1.0), fps: fps.unwrap_or(12.0), length: length.unwrap_or(STILL_LENGTH), background: None, pixel_size: None });
    if length.is_none() {
        doc["animated"] = json!(false);
    }
    doc["layers"] = if p.layers.is_empty() { json!([new_vector_layer("Layer 1")]) } else { Value::Array(p.layers.clone()) };
    doc["drawings"] = Value::Object(p.drawings.clone());
    if !p.folders.is_empty() {
        doc["folders"] = Value::Object(p.folders.clone());
    }
    // The file's own colours replace the stock ones: they are the drawing's palette.
    if let Some(sw) = p.swatches.as_ref().filter(|s| !s.is_empty()) {
        doc["swatches"] = Value::Array(sw.iter().map(|(name, color)| json!({"id": uid("s"), "name": name, "color": color})).collect());
    }
    doc
}

/// Adds the pieces to a draft of the open drawing, on top of what is there. The pieces' bytes go into the store's blobs with the caller.
pub fn add_pieces(d: &mut Draft, p: &Pieces) {
    use fl_doc::path;
    if let Some(Value::Array(a)) = d.at(&path!["layers"]) {
        a.extend(p.layers.iter().cloned());
    }
    if let Some(Value::Object(o)) = d.at(&path!["drawings"]) {
        for (k, v) in &p.drawings {
            o.insert(k.clone(), v.clone());
        }
    }
    if !p.folders.is_empty() {
        let mut merged = d.get(&path!["folders"]).and_then(Value::as_object).cloned().unwrap_or_default();
        for (k, v) in &p.folders {
            merged.insert(k.clone(), v.clone());
        }
        d.set(&path![], "folders", Value::Object(merged));
    }
    // Colours the drawing doesn't have yet are added to its swatches.
    for (name, color) in p.swatches.iter().flatten() {
        let have = d.get(&path!["swatches"]).and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x["color"].as_str().is_some_and(|c| c.to_lowercase() == color.to_lowercase())));
        if !have {
            if let Some(Value::Array(a)) = d.at(&path!["swatches"]) {
                a.push(json!({"id": uid("s"), "name": name, "color": color}));
            }
        }
    }
}

/// One pixel picture placed on the page as a drawing, for the importers that make one layer per picture.
pub fn pixel_layer_drawing(blobs: &mut Blobs, p: Placed) -> (String, Value) {
    let id = uid("p");
    let d = pixel_drawing(blobs, &id, p);
    (id, d)
}
