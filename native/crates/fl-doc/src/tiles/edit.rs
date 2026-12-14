//! Editing a tile on the canvas (`src/tiles/tileEdit.ts`). The tile opens as a small document of its own (one pixel layer the size of the
//! tile, one key per animation frame), so every pixel tool, the timeline and Undo work on it unchanged. "Done" puts the tile back into the
//! open document as one undo step, and every map that uses the tile shows the change.

use super::model::{find_tile, fresh_key, tile_size};
use super::props::{props_in_ext, props_of, write_props, TILE_PROPS_EXT};
use crate::doc::{new_pixel_layer, uid, BlobCopy};
use crate::jv::{f_or, list, num, s};
use fl_format::load::Blobs;
use serde_json::{json, Value};

pub const TAG: &str = "tile:";

/// The key of the tile being edited out of the store's tag, or 0.
pub fn key_of_tag(tag: Option<&str>) -> u32 {
    tag.and_then(|t| t.strip_prefix(TAG)).and_then(|k| k.parse::<u32>().ok()).unwrap_or(0)
}

/// Is a drawing's block the whole `gw` x `gh` grid?
pub fn covers_grid(d: &Value, gw: f64, gh: f64) -> bool {
    f_or(d, "x", 0.0) == 0.0 && f_or(d, "y", 0.0) == 0.0 && f_or(d, "width", -1.0) == gw && f_or(d, "height", -1.0) == gh
}

/// A drawing's block laid out on a `gw` x `gh` grid of see-through pixels (`gridPixels`). A block with no bytes is clear.
pub fn grid_pixels(d: &Value, blobs: &Blobs, gw: usize, gh: usize) -> Vec<u8> {
    let (x0, y0) = (f_or(d, "x", 0.0) as i64, f_or(d, "y", 0.0) as i64);
    let (w, h) = (f_or(d, "width", 0.0) as i64, f_or(d, "height", 0.0) as i64);
    let bytes = d.get("pixels").and_then(crate::doc::blob_key).and_then(|k| blobs.get(k)).filter(|b| b.len() as i64 == w * h * 4);
    if bytes.is_some() && x0 == 0 && y0 == 0 && w == gw as i64 && h == gh as i64 {
        return bytes.expect("checked").clone();
    }
    let mut out = vec![0u8; gw * gh * 4];
    let Some(b) = bytes else { return out };
    for y in 0..h {
        let ty = y + y0;
        if ty < 0 || ty >= gh as i64 {
            continue;
        }
        for x in 0..w {
            let tx = x + x0;
            if tx < 0 || tx >= gw as i64 {
                continue;
            }
            let (si, di) = (((y * w + x) * 4) as usize, ((ty * gw as i64 + tx) * 4) as usize);
            out[di..di + 4].copy_from_slice(&b[si..si + 4]);
        }
    }
    out
}

/// The drawing's colours, which a tile shares with it while open: the palette and the swatches.
const COLOUR_KEYS: [&str; 2] = ["palette", "swatches"];

/// The small document a tile is edited in. A tile with no picture gets a blank one (its bytes asked for in `made`).
pub fn tile_document(parent: &Value, key: u32, made: &mut Vec<BlobCopy>) -> Option<Value> {
    let tile = find_tile(parent, key)?;
    let ts = parent.get("tileset")?;
    let (tw, th) = (f_or(ts, "tileWidth", 16.0), f_or(ts, "tileHeight", 16.0));
    let (mut layer, mut drawings, mut cels, mut at) = tile_picture(parent, tile);
    if cels.is_empty() {
        let id = uid("p");
        let bk = format!("drawing:{id}");
        made.push(BlobCopy::made(bk.clone(), vec![0; (tw * th * 4.0) as usize]));
        drawings.insert(id.clone(), json!({"id": id, "kind": "pixel", "width": num(tw), "height": num(th), "pixels": {"$blob": bk}}));
        cels.push(json!({"id": uid("c"), "start": 0, "length": 1, "drawingId": id}));
        at = 1.0;
    }
    layer["cels"] = Value::Array(cels);
    let mut doc = json!({
        "format": "frameling",
        "version": parent.get("version").cloned().unwrap_or(Value::Null),
        // The same id every time for the same tile, so the canvas keeps its view while you go back and forth.
        "id": format!("{}~tile{}", s(parent, "id").unwrap_or(""), key),
        "name": s(tile, "name").unwrap_or(""),
        "width": num(tw),
        "height": num(th),
        "fps": parent.get("fps").cloned().unwrap_or(Value::Null),
        "length": num(at.max(1.0)),
        "background": null,
        "layers": [layer],
        "drawings": Value::Object(drawings),
        "clips": [],
        "markers": [],
        // The tile's shapes, values and terrain, edited here with the picture and put back with it.
        "ext": {TILE_PROPS_EXT: Value::Object(props_of(Some(tile)))},
    });
    if parent.get("lineage").is_some_and(|l| !l.is_null() && l != &Value::Bool(false)) {
        doc["lineage"] = json!(true);
    }
    // The other tiles of the set, so the slots round this one can show them, and the layout this tile keeps for them.
    let others: Vec<Value> = super::model::tiles_of(parent)
        .iter()
        .filter(|t| f_or(t, "key", 0.0) != key as f64)
        .map(|t| {
            let id = format!("{}{}", super::slots::TILE_PREFIX, f_or(t, "key", 0.0) as u32);
            json!({"id": id, "name": s(t, "name").unwrap_or(""), "doc": neighbour_doc(parent, t, &id, tw, th)})
        })
        .collect();
    doc["ext"][super::slots::NEIGHBOURS_EXT] = Value::Array(others);
    if let Some(v) = super::slots::tile_slots_for_doc(tile) {
        doc[super::slots::KEY] = v;
    }
    // The drawing's colours come along, so the tile is painted from the same palette and swatches (and changes to them come back).
    for k in COLOUR_KEYS {
        if let Some(v) = parent.get(k) {
            doc[k] = v.clone();
        }
    }
    Some(doc)
}

/// A tile's picture as a pixel layer: the layer, the drawings its keys hold, the keys (one per frame, held as long as the frame) and the
/// length. No keys for a tile with no picture.
fn tile_picture(parent: &Value, tile: &Value) -> (Value, serde_json::Map<String, Value>, Vec<Value>, f64) {
    let layer = new_pixel_layer(s(tile, "name").unwrap_or(""), 1.0);
    let mut drawings = serde_json::Map::new();
    let mut at = 0.0;
    let mut cels = Vec::new();
    for fr in list(tile, "frames") {
        let Some(d) = s(fr, "drawingId").and_then(|id| parent.get("drawings").and_then(|ds| ds.get(id))) else { continue };
        if s(d, "kind") != Some("pixel") {
            continue;
        }
        let id = s(d, "id").unwrap_or("").to_string();
        drawings.insert(id.clone(), d.clone());
        let n = f_or(fr, "duration", 1.0).max(1.0);
        cels.push(json!({"id": uid("c"), "start": num(at), "length": num(n), "drawingId": id}));
        at += n;
    }
    (layer, drawings, cels, at)
}

/// A small document that only shows another tile, for a neighbour slot. Its ids are made from the tile's, so opening a tile uses up no
/// fresh ids.
fn neighbour_doc(parent: &Value, tile: &Value, id: &str, tw: f64, th: f64) -> Value {
    let mut drawings = serde_json::Map::new();
    let mut cels = Vec::new();
    let mut at = 0.0;
    for (i, fr) in list(tile, "frames").iter().enumerate() {
        let Some(d) = s(fr, "drawingId").and_then(|id| parent.get("drawings").and_then(|ds| ds.get(id))) else { continue };
        if s(d, "kind") != Some("pixel") {
            continue;
        }
        let did = s(d, "id").unwrap_or("").to_string();
        drawings.insert(did.clone(), d.clone());
        let n = f_or(fr, "duration", 1.0).max(1.0);
        cels.push(json!({"id": format!("{id}~c{i}"), "start": num(at), "length": num(n), "drawingId": did}));
        at += n;
    }
    let layer = json!({"id": format!("{id}~layer"), "name": s(tile, "name").unwrap_or(""), "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": cels});
    json!({"width": num(tw), "height": num(th), "length": num(at.max(1.0)), "background": null, "layers": [layer], "drawings": Value::Object(drawings), "clips": [], "markers": []})
}

/// The tile's frames as the tile document has them: one per key on its bottom pixel layer, held as long as the key. With `expand`, a
/// frame that holds only the painted part of a drawing is made whole (a tile frame is always the whole tile).
pub fn frames_from_tile_doc(sub: &Value, tw: f64, th: f64, mut expand: Option<(&Blobs, &mut Vec<BlobCopy>)>) -> (Vec<Value>, Vec<(String, Value)>) {
    let layer = list(sub, "layers").iter().find(|l| s(l, "kind") == Some("pixel"));
    let mut frames = Vec::new();
    let mut drawings: Vec<(String, Value)> = Vec::new();
    for c in layer.map(|l| list(l, "cels")).unwrap_or(&[]) {
        let Some(held) = s(c, "drawingId").and_then(|id| sub.get("drawings").and_then(|d| d.get(id))) else { continue };
        if s(held, "kind") != Some("pixel") {
            continue;
        }
        let d = if covers_grid(held, tw, th) {
            held.clone()
        } else if let Some((blobs, made)) = expand.as_mut() {
            let id = s(held, "id").unwrap_or("").to_string();
            let key = fresh_key(&id);
            made.push(BlobCopy::made(key.clone(), grid_pixels(held, blobs, tw as usize, th as usize)));
            let mut d = json!({"id": id, "kind": "pixel"});
            if let Some(e) = held.get("ext") {
                d["ext"] = e.clone();
            }
            d["width"] = num(tw);
            d["height"] = num(th);
            d["pixels"] = json!({"$blob": key});
            d
        } else {
            held.clone()
        };
        let id = s(&d, "id").unwrap_or("").to_string();
        frames.push(json!({"drawingId": id, "duration": num(f_or(c, "length", 1.0).max(1.0))}));
        if !drawings.iter().any(|(i, _)| *i == id) {
            drawings.push((id, d));
        }
    }
    (frames, drawings)
}

/// Writes an edited tile back into a document.
pub fn apply_tile_doc(doc: &mut Value, key: u32, sub: &Value, expand: Option<(&Blobs, &mut Vec<BlobCopy>)>) {
    let Some(i) = super::model::tile_index(doc, key) else { return };
    // A palette or swatch changed while the tile was open is the drawing's own change too.
    for k in COLOUR_KEYS {
        if let Some(v) = sub.get(k).filter(|v| doc.get(k) != Some(*v)) {
            doc[k] = v.clone();
        }
    }
    let (tw, th) = tile_size(doc);
    if let Some(p) = props_in_ext(sub) {
        write_props(&mut doc["tileset"]["tiles"][i], &p);
    }
    // The other tiles picked round this one.
    match super::slots::tile_layout_of(sub) {
        Some(l) => doc["tileset"]["tiles"][i]["slots"] = l,
        None => {
            if let Some(o) = doc["tileset"]["tiles"][i].as_object_mut() {
                o.shift_remove("slots");
            }
        }
    }
    let (frames, drawings) = frames_from_tile_doc(sub, tw, th, expand);
    if frames.is_empty() {
        return;
    }
    let old: Vec<Value> = list(&doc["tileset"]["tiles"][i], "frames").to_vec();
    let same = frames.len() == old.len() && frames.iter().zip(&old).all(|(a, b)| s(a, "drawingId") == s(b, "drawingId") && f_or(a, "duration", f64::NAN) == f_or(b, "duration", f64::NAN));
    for (id, d) in &drawings {
        if doc.get("drawings").and_then(|ds| ds.get(id)) != Some(d) {
            if !doc.get("drawings").is_some_and(Value::is_object) {
                doc["drawings"] = json!({});
            }
            doc["drawings"][id] = d.clone();
        }
    }
    if !same {
        for fr in &old {
            let id = s(fr, "drawingId").unwrap_or("");
            if !frames.iter().any(|n| s(n, "drawingId") == Some(id)) {
                if let Some(Value::Object(ds)) = doc.get_mut("drawings") {
                    ds.shift_remove(id);
                }
            }
        }
        doc["tileset"]["tiles"][i]["frames"] = Value::Array(frames);
    }
}
