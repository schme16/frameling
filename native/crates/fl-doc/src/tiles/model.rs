//! Tiles and tilemaps as plain functions on a document: the tileset (add, copy, delete, reorder, rename), changing the tile size and the
//! grid, and what a tilemap cell holds (`src/tiles/model.ts`). Nothing here knows about the store: a function that changes a document
//! takes the document value (a draft's root inside `Store::update`, or a plain value) and changes it in place. Pixel bytes live outside
//! the document, so a function that makes or reshapes a tile's picture reads `Blobs` and asks, in `made`, for the new bytes.

use super::cells::*;
use super::props::{props_of, write_props};
use super::shapes::{fit_shapes, flip_shapes, shapes_of, Shape};
use crate::doc::{tile_origin, tilemap_grid, uid, BlobCopy, DEFAULT_TILE_SIZE};
use crate::jv::{f, f_or, list, num, s};
use fl_format::load::Blobs;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// A fresh name for a tile's new picture: never one an older step may still point at.
pub fn fresh_key(drawing_id: &str) -> String {
    format!("tile:{}:{}", drawing_id, NEXT_KEY.fetch_add(1, Ordering::Relaxed))
}

// ---------------------------------------------------------------- the tileset

pub fn new_tileset(w: f64, h: f64) -> Value {
    json!({"tileWidth": clamp_tile(w, DEFAULT_TILE_SIZE), "tileHeight": clamp_tile(h, DEFAULT_TILE_SIZE), "tiles": [], "nextKey": 1})
}

pub fn tile_size(doc: &Value) -> (f64, f64) {
    let ts = doc.get("tileset").filter(|t| t.is_object());
    let g = |k: &str| ts.and_then(|t| t.get(k)).and_then(Value::as_f64).unwrap_or(DEFAULT_TILE_SIZE);
    (g("tileWidth"), g("tileHeight"))
}

/// The document's tileset, made (empty) if it has none yet.
pub fn ensure_tileset(doc: &mut Value, w: Option<f64>, h: Option<f64>) {
    if !doc.get("tileset").is_some_and(Value::is_object) {
        let w = w.unwrap_or(DEFAULT_TILE_SIZE);
        doc["tileset"] = new_tileset(w, h.unwrap_or(w));
    }
}

pub fn tiles_of(doc: &Value) -> &[Value] {
    doc.get("tileset").map(|t| list(t, "tiles")).unwrap_or(&[])
}

pub fn find_tile(doc: &Value, key: u32) -> Option<&Value> {
    tiles_of(doc).iter().find(|t| f(t, "key") == key as f64)
}

pub fn tile_index(doc: &Value, key: u32) -> Option<usize> {
    tiles_of(doc).iter().position(|t| f(t, "key") == key as f64)
}

pub fn unique_tile_name(doc: &Value, base: &str) -> String {
    let names: Vec<&str> = tiles_of(doc).iter().filter_map(|t| s(t, "name")).collect();
    if !names.contains(&base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let c = format!("{base} {n}");
        if !names.contains(&c.as_str()) {
            return c;
        }
        n += 1;
    }
}

/// A fresh, empty picture the size of a tile: its entry for `drawings`, and the bytes it asks for.
fn new_picture(w: f64, h: f64, pixels: Option<Vec<u8>>, made: &mut Vec<BlobCopy>) -> (String, Value) {
    let id = uid("p");
    let key = format!("drawing:{id}");
    let len = (w * h * 4.0) as usize;
    made.push(BlobCopy::made(key.clone(), pixels.filter(|p| p.len() == len).unwrap_or_else(|| vec![0; len])));
    (id.clone(), json!({"id": id, "kind": "pixel", "width": num(w), "height": num(h), "pixels": {"$blob": key}}))
}

fn put_drawing(doc: &mut Value, id: &str, d: Value) {
    if !doc.get("drawings").is_some_and(Value::is_object) {
        doc["drawings"] = json!({});
    }
    doc["drawings"][id] = d;
}

/// Adds an empty tile (or one with these pixels) after `after` (default: at the end). Returns its key.
pub fn add_tile(doc: &mut Value, made: &mut Vec<BlobCopy>, name: Option<&str>, pixels: Option<Vec<u8>>, after: Option<u32>) -> u32 {
    ensure_tileset(doc, None, None);
    let (tw, th) = tile_size(doc);
    let (id, d) = new_picture(tw, th, pixels, made);
    put_drawing(doc, &id, d);
    let top = tiles_of(doc).iter().map(|t| f(t, "key")).fold(0.0, f64::max);
    let key = f_or(&doc["tileset"], "nextKey", 1.0).max(1.0 + top);
    let nm = match name.filter(|n| !n.is_empty()) {
        Some(n) => unique_tile_name(doc, n),
        None => unique_tile_name(doc, &format!("Tile {}", tiles_of(doc).len() + 1)),
    };
    let tile = json!({"key": num(key), "name": nm, "frames": [{"drawingId": id, "duration": 1}]});
    let at = after.and_then(|a| tile_index(doc, a));
    let ts = &mut doc["tileset"];
    ts["nextKey"] = num(key + 1.0);
    let tiles = ts["tiles"].as_array_mut().expect("tiles");
    match at {
        Some(i) => tiles.insert(i + 1, tile),
        None => tiles.push(tile),
    }
    key as u32
}

fn strip_copy(name: &str) -> &str {
    if let Some(r) = name.strip_suffix(" copy") {
        return r;
    }
    if let Some(i) = name.rfind(" copy ") {
        if !name[i + 6..].is_empty() && name[i + 6..].chars().all(|c| c.is_ascii_digit()) {
            return &name[..i];
        }
    }
    name
}

/// A copy of a tile (its pixels copied too), placed just after it. Returns the copy's key.
pub fn duplicate_tile(doc: &mut Value, blobs: &Blobs, made: &mut Vec<BlobCopy>, key: u32) -> Option<u32> {
    let src = find_tile(doc, key)?.clone();
    let (tw, th) = tile_size(doc);
    let mut frames = Vec::new();
    for fr in list(&src, "frames") {
        let from = s(fr, "drawingId").and_then(|id| doc.get("drawings").and_then(|d| d.get(id)));
        let bytes = from.filter(|d| s(d, "kind") == Some("pixel")).and_then(|d| d.get("pixels")).and_then(crate::doc::blob_key).and_then(|k| blobs.get(k)).filter(|b| b.len() as f64 == tw * th * 4.0).cloned();
        let (id, d) = new_picture(tw, th, bytes, made);
        put_drawing(doc, &id, d);
        frames.push(json!({"drawingId": id, "duration": fr.get("duration").cloned().unwrap_or(Value::Null)}));
    }
    let next = f_or(&doc["tileset"], "nextKey", 1.0);
    let nm = unique_tile_name(doc, &format!("{} copy", strip_copy(s(&src, "name").unwrap_or(""))));
    let mut tile = json!({"key": num(next), "name": nm, "frames": frames});
    // Shapes, values and terrain come along: a copy of a spike is still a spike.
    write_props(&mut tile, &props_of(Some(&src)));
    doc["tileset"]["nextKey"] = num(next + 1.0);
    let i = tile_index(doc, key).expect("the source is still there");
    doc["tileset"]["tiles"].as_array_mut().expect("tiles").insert(i + 1, tile);
    Some(next as u32)
}

fn clear_key_in_cells(cells: &mut [Value], key: u32) -> usize {
    let mut n = 0;
    for c in cells.iter_mut() {
        let v = c.as_f64().unwrap_or(0.0) as u64 as u32;
        if v != 0 && cell_key(v) == key {
            *c = json!(0);
            n += 1;
        }
    }
    n
}

/// Deletes a tile and its pixels. Map cells that used it become empty. Returns how many cells were cleared, or None.
pub fn delete_tile(doc: &mut Value, key: u32) -> Option<usize> {
    let i = tile_index(doc, key)?;
    let tile = doc["tileset"]["tiles"].as_array_mut().expect("tiles").remove(i);
    for fr in list(&tile, "frames") {
        if let (Some(id), Some(Value::Object(d))) = (s(fr, "drawingId"), doc.get_mut("drawings")) {
            d.shift_remove(id);
        }
    }
    let mut cleared = 0;
    if let Some(Value::Object(ds)) = doc.get_mut("drawings") {
        for d in ds.values_mut() {
            if s(d, "kind") != Some("tilemap") {
                continue;
            }
            if let Some(Value::Array(cells)) = d.get_mut("cells") {
                cleared += clear_key_in_cells(cells, key);
            }
        }
    }
    Some(cleared)
}

/// Moves a tile to a new place in the list (keys stay the same, so maps don't change).
pub fn move_tile(doc: &mut Value, key: u32, to: i64) -> bool {
    let Some(i) = tile_index(doc, key) else { return false };
    let n = tiles_of(doc).len() as i64;
    let j = to.clamp(0, n - 1) as usize;
    if i == j {
        return false;
    }
    let tiles = doc["tileset"]["tiles"].as_array_mut().expect("tiles");
    let t = tiles.remove(i);
    tiles.insert(j, t);
    true
}

pub fn rename_tile(doc: &mut Value, key: u32, name: &str) -> bool {
    let n = name.trim();
    let Some(i) = tile_index(doc, key) else { return false };
    let t = &mut doc["tileset"]["tiles"][i];
    if n.is_empty() || s(t, "name") == Some(n) {
        return false;
    }
    t["name"] = json!(n);
    true
}

/// How long one loop of a tile's animation is, in document frames.
pub fn tile_loop_length(tile: &Value) -> f64 {
    list(tile, "frames").iter().map(|fr| f_or(fr, "duration", 1.0).max(1.0)).sum::<f64>().max(1.0)
}

/// Which of a tile's frames shows at a document frame (animated tiles loop from frame 0).
pub fn tile_frame_index(tile: &Value, frame: f64) -> usize {
    let frames = list(tile, "frames");
    if frames.len() <= 1 {
        return 0;
    }
    let total = tile_loop_length(tile);
    let mut t = ((frame % total) + total) % total;
    for (i, fr) in frames.iter().enumerate() {
        t -= f_or(fr, "duration", 1.0).max(1.0);
        if t < 0.0 {
            return i;
        }
    }
    0
}

/// The pixel drawing a tile shows at a document frame.
pub fn tile_drawing_at<'a>(doc: &'a Value, tile: &Value, frame: f64) -> Option<&'a Value> {
    let fr = list(tile, "frames").get(tile_frame_index(tile, frame))?;
    let d = doc.get("drawings")?.get(s(fr, "drawingId")?)?;
    (s(d, "kind") == Some("pixel")).then_some(d)
}

/// How many map cells use a tile, across every tilemap drawing.
pub fn tile_usage(doc: &Value, key: u32) -> usize {
    let Some(ds) = doc.get("drawings").and_then(Value::as_object) else { return 0 };
    ds.values().filter(|d| s(d, "kind") == Some("tilemap")).map(|d| list(d, "cells").iter().filter(|c| c.as_f64().is_some_and(|v| v != 0.0 && cell_key(v as u64 as u32) == key)).count()).sum()
}

/// Changes the tile size. Tiles are cropped or padded (top-left stays put). Returns false when nothing changed.
pub fn set_tile_size(doc: &mut Value, blobs: &Blobs, made: &mut Vec<BlobCopy>, w: f64, h: f64) -> bool {
    ensure_tileset(doc, None, None);
    let (ow, oh) = tile_size(doc);
    let (nw, nh) = (clamp_tile(w, DEFAULT_TILE_SIZE), clamp_tile(h, DEFAULT_TILE_SIZE));
    if nw == ow && nh == oh {
        return false;
    }
    let tiles = list(&doc["tileset"], "tiles").to_vec();
    let mut done: Vec<String> = Vec::new();
    for (ti, t) in tiles.iter().enumerate() {
        // Shapes follow the new size: a whole-tile shape stays whole, the rest are pulled inside.
        if let Some(c) = t.get("collision") {
            let shapes = fit_shapes(&shapes_of(Some(c)), (ow, oh), (nw, nh));
            let tile = &mut doc["tileset"]["tiles"][ti];
            if shapes.is_empty() {
                tile.as_object_mut().expect("a tile").shift_remove("collision");
            } else {
                tile["collision"]["shapes"] = Value::Array(shapes.iter().map(Shape::to_value).collect());
            }
        }
        for fr in list(t, "frames") {
            let Some(id) = s(fr, "drawingId") else { continue };
            if done.iter().any(|x| x == id) {
                continue;
            }
            let Some(d) = doc.get("drawings").and_then(|ds| ds.get(id)).filter(|d| s(d, "kind") == Some("pixel")).cloned() else { continue };
            done.push(id.to_string());
            let (dw, dh) = (f_or(&d, "width", 0.0) as usize, f_or(&d, "height", 0.0) as usize);
            let (nwu, nhu) = (nw as usize, nh as usize);
            let old = d.get("pixels").and_then(crate::doc::blob_key).and_then(|k| blobs.get(k)).filter(|b| b.len() == dw * dh * 4);
            let mut next = vec![0u8; nwu * nhu * 4];
            if let Some(old) = old {
                for y in 0..nhu.min(dh) {
                    let n = nwu.min(dw) * 4;
                    next[y * nwu * 4..y * nwu * 4 + n].copy_from_slice(&old[y * dw * 4..y * dw * 4 + n]);
                }
            }
            let key = fresh_key(id);
            made.push(BlobCopy::made(key.clone(), next));
            let dr = &mut doc["drawings"][id];
            dr["width"] = num(nw);
            dr["height"] = num(nh);
            dr["pixels"] = json!({"$blob": key});
            let o = dr.as_object_mut().expect("a drawing");
            o.shift_remove("x");
            o.shift_remove("y");
        }
    }
    let ts = &mut doc["tileset"];
    ts["tileWidth"] = num(nw);
    ts["tileHeight"] = num(nh);
    // A grid start has to stay inside the first tile.
    let o = ts.as_object_mut().expect("a tileset");
    if o.get("gridX").and_then(Value::as_f64).unwrap_or(0.0) >= nw {
        o.shift_remove("gridX");
    }
    if o.get("gridY").and_then(Value::as_f64).unwrap_or(0.0) >= nh {
        o.shift_remove("gridY");
    }
    true
}

/// Pixels `w` x `h` (four bytes each) mirrored across (left to right) or up and down.
pub fn flip_pixels(px: &[u8], w: usize, h: usize, across: bool) -> Vec<u8> {
    let mut out = vec![0u8; px.len()];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = if across { (w - 1 - x, y) } else { (x, h - 1 - y) };
            let (d, s) = ((y * w + x) * 4, (sy * w + sx) * 4);
            out[d..d + 4].copy_from_slice(&px[s..s + 4]);
        }
    }
    out
}

/// Flips a tile itself: the picture in every frame, its collision shapes and its terrain edges. Every place it's used on a map
/// shows it flipped. False when there's no such tile.
pub fn flip_tile(doc: &mut Value, blobs: &Blobs, made: &mut Vec<BlobCopy>, key: u32, across: bool) -> bool {
    let Some(i) = tile_index(doc, key) else { return false };
    let (tw, th) = tile_size(doc);
    let tile = doc["tileset"]["tiles"][i].clone();
    let mut done: Vec<String> = Vec::new();
    for fr in list(&tile, "frames") {
        let Some(id) = s(fr, "drawingId") else { continue };
        if done.iter().any(|x| x == id) {
            continue;
        }
        done.push(id.to_string());
        let Some(d) = doc.get("drawings").and_then(|ds| ds.get(id)).filter(|d| s(d, "kind") == Some("pixel")).cloned() else { continue };
        let (dw, dh) = (f_or(&d, "width", 0.0) as usize, f_or(&d, "height", 0.0) as usize);
        let Some(old) = d.get("pixels").and_then(crate::doc::blob_key).and_then(|k| blobs.get(k)).filter(|b| b.len() == dw * dh * 4) else { continue };
        let k = fresh_key(id);
        made.push(BlobCopy::made(k.clone(), flip_pixels(old, dw, dh, across)));
        doc["drawings"][id]["pixels"] = json!({"$blob": k});
    }
    flip_props(doc, i, tw, th, across);
    true
}

/// A tile's collision shapes and terrain edges, mirrored to match a flipped picture.
fn flip_props(doc: &mut Value, i: usize, tw: f64, th: f64, across: bool) {
    let t = &mut doc["tileset"]["tiles"][i];
    if let Some(c) = t.get("collision") {
        let shapes = flip_shapes(&shapes_of(Some(c)), tw, th, across);
        t["collision"]["shapes"] = Value::Array(shapes.iter().map(Shape::to_value).collect());
    }
    if let Some(bits) = t.get("terrain").and_then(|x| x.get("bits")).and_then(Value::as_object).cloned() {
        t["terrain"]["bits"] = Value::Object(bits.into_iter().map(|(k, v)| (super::terrain::flipped_bit(&k, across), v)).collect());
    }
}

/// A flipped copy of a tile, just after it, leaving the original as it was. Returns the copy's key.
pub fn duplicate_flipped(doc: &mut Value, blobs: &Blobs, made: &mut Vec<BlobCopy>, key: u32, across: bool) -> Option<u32> {
    let before = made.len();
    let copy = duplicate_tile(doc, blobs, made, key)?;
    let (tw, th) = tile_size(doc);
    // The copy's pictures are the bytes it just asked for: flip those.
    for m in &mut made[before..] {
        if let Some(b) = &m.made {
            m.made = Some(std::sync::Arc::new(flip_pixels(b, tw as usize, th as usize, across)));
        }
    }
    flip_props(doc, tile_index(doc, copy)?, tw, th, across);
    Some(copy)
}

/// Sets where a tile edge sits from the stage's top-left corner (0 = the tiles start at the corner). The tiles already on a map move with
/// the grid, and maps grow to still cover the stage. Returns false when nothing changed.
pub fn set_tile_grid(doc: &mut Value, x: f64, y: f64) -> bool {
    ensure_tileset(doc, None, None);
    let (tw, th) = tile_size(doc);
    let (gx, gy) = (clamp_grid(x, tw), clamp_grid(y, th));
    if gx == f_or(&doc["tileset"], "gridX", 0.0) && gy == f_or(&doc["tileset"], "gridY", 0.0) {
        return false;
    }
    {
        let o = doc["tileset"].as_object_mut().expect("a tileset");
        for (k, v) in [("gridX", gx), ("gridY", gy)] {
            if v != 0.0 {
                o.insert(k.into(), num(v));
            } else {
                o.shift_remove(k);
            }
        }
    }
    let layers = list(doc, "layers").to_vec();
    for layer in layers.iter().filter(|l| s(l, "kind") == Some("tilemap")) {
        let (gc, gr) = tilemap_grid(doc, layer);
        for cel in list(layer, "cels") {
            let Some(id) = s(cel, "drawingId") else { continue };
            let Some(d) = doc.get("drawings").and_then(|ds| ds.get(id)) else { continue };
            if s(d, "kind") != Some("tilemap") || (f(d, "columns") >= gc && f(d, "rows") >= gr) {
                continue;
            }
            let (columns, rows) = (f(d, "columns").max(gc), f(d, "rows").max(gr));
            let old: Vec<u32> = list(d, "cells").iter().map(|c| c.as_f64().unwrap_or(0.0) as u64 as u32).collect();
            let next = resize_cells(&old, f(d, "columns") as i64, f(d, "rows") as i64, columns as i64, rows as i64);
            let dr = &mut doc["drawings"][id];
            dr["columns"] = num(columns);
            dr["rows"] = num(rows);
            dr["cells"] = cells_value(&next);
        }
    }
    true
}

/// A grid start made to fit, and all the tile size and grid start the form changes at once are `set_tile_size` then `set_tile_grid`.
pub fn cells_value(cells: &[u32]) -> Value {
    Value::Array(cells.iter().map(|c| json!(c)).collect())
}

pub fn cells_of(d: &Value) -> Vec<u32> {
    list(d, "cells").iter().map(|c| c.as_f64().unwrap_or(0.0) as u64 as u32).collect()
}

// ---------------------------------------------------------------- maps

/// The tile slot under a document position on a tilemap layer (may be outside the map).
pub fn doc_to_cell(doc: &Value, layer: &Value, x: f64, y: f64) -> (i64, i64) {
    let ps = f_or(layer, "pixelSize", 1.0);
    let (tw, th) = tile_size(doc);
    let (tw, th) = (tw * ps, th * ps);
    let o = tile_origin(doc, ps);
    (((x - o.0) / tw).floor() as i64, ((y - o.1) / th).floor() as i64)
}

/// The slot rectangle on a map layer, in document pixels: x, y, width, height.
pub fn slot_rect(doc: &Value, layer: &Value, x: i64, y: i64) -> (f64, f64, f64, f64) {
    let ps = f_or(layer, "pixelSize", 1.0);
    let (tw, th) = tile_size(doc);
    let (tw, th) = (tw * ps, th * ps);
    let o = tile_origin(doc, ps);
    (o.0 + x as f64 * tw, o.1 + y as f64 * th, tw, th)
}
