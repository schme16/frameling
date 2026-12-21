//! Changing the page's size, two ways (`src/canvas/resize.ts`): make room round the artwork (canvas size, with an anchor), or scale
//! everything with the page (image size). Pure: they take a document and give back a new one, so the store can swap the parts in as one
//! undo step. Vector shapes, cameras, bones, in-between paths, guides and the pixel sizes inside effects follow the change. Pixel and tile
//! layers only ever move by whole art pixels or tiles and only scale in steps that keep every art pixel a whole number of page pixels
//! (`pixel_scale_step`), so pixel art never goes blurry. A pixel drawing's bytes are not in the document: the new ones the change makes
//! come out in `Resized::copies`, for the store to put in when the change lands.

use crate::doc::{tile_origin, BlobCopy, DEFAULT_TILE_SIZE};
use crate::edit_ops::{anchor_offset, clamp_size};
use crate::jv::{f, f_or, list, s};
use crate::tl::pixels::{block_of, Block};
use crate::tl::symbols_make::made_key;
use fl_format::load::Blobs;
use crate::shape_geom::{carry_repeat, transform_shape_turning as transform_shape};
use crate::shape_kinds::ShapeKinds;
use fl_geom::matrix::{scale_by, translate, Matrix};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Whole steps pixel art can scale by: 1/G, where G is the largest number every pixel and tile size divides by (`pixelScaleStep`).
pub fn pixel_scale_step(doc: &Value) -> i64 {
    let mut g = 0i64;
    for l in list(doc, "layers") {
        if matches!(s(l, "kind"), Some("pixel" | "tilemap")) {
            g = gcd(g, f(l, "pixelSize").round() as i64);
        }
    }
    g
}

/// True when the document has pixel or tile layers, so scaling goes in whole steps and keeps its shape.
pub fn has_pixel_art(doc: &Value) -> bool {
    pixel_scale_step(doc) > 0
}

/// The nearest scale pixel art can take (at least one step). Without pixel layers any scale goes (`snapScale`).
pub fn snap_scale(k: f64, step: i64) -> f64 {
    if step == 0 {
        return k;
    }
    (crate::edit_ops::js_round(k * step as f64)).max(1.0) / step as f64
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// The size scaling would really give (pixel art rounds to whole steps), for showing before it's done (`scaledSize`): width, height.
pub fn scaled_size(doc: &Value, w: f64, h: f64) -> (f64, f64) {
    scaled_size_for((f(doc, "width"), f(doc, "height")), pixel_scale_step(doc), w, h)
}

/// The same from the page's size and the scale step (0 when there is no pixel art).
pub fn scaled_size_for(page: (f64, f64), step: i64, w: f64, h: f64) -> (f64, f64) {
    if step == 0 {
        return (clamp_size(w), clamp_size(h));
    }
    let k = snap_scale((clamp_size(w) / page.0 * (clamp_size(h) / page.1)).sqrt(), step);
    (clamp_size(page.0 * k), clamp_size(page.1 * k))
}

/// A pixel drawing on a new grid, its old pixels moved by (ox, oy) art pixels. Anything off the grid is cut. The drawing keeps only its
/// painted block, so this moves and crops that block (`regridPixels`). The new bytes, when there are any, are asked for in `copies`.
pub fn regrid_pixels(d: &Value, blobs: &Blobs, w: i64, h: i64, ox: i64, oy: i64, copies: &mut Vec<BlobCopy>) -> Value {
    let (dw, dh) = (f(d, "width") as i64, f(d, "height") as i64);
    if dw < 1 || dh < 1 {
        return d.clone();
    }
    let b: Block = block_of(d, blobs);
    let (x, y) = (f_or(d, "x", 0.0) as i64 + ox, f_or(d, "y", 0.0) as i64 + oy);
    let (x0, y0) = (x.max(0), y.max(0));
    let (x1, y1) = (w.min(x + dw), h.min(y + dh));
    let mut out = d.clone();
    if x1 <= x0 || y1 <= y0 {
        out["width"] = json!(0);
        out["height"] = json!(0);
        let key = made_key();
        out["pixels"] = json!({"$blob": key});
        copies.push(BlobCopy::made(key, Vec::new()));
    } else if x0 == x && y0 == y && x1 == x + dw && y1 == y + dh {
        if ox == 0 && oy == 0 {
            return d.clone();
        }
    } else {
        let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut px = vec![0u8; bw * bh * 4];
        if !b.is_blank() {
            for r in 0..bh {
                let src = (((y0 - y) as usize + r) * dw as usize + (x0 - x) as usize) * 4;
                px[r * bw * 4..(r + 1) * bw * 4].copy_from_slice(&b.pixels[src..src + bw * 4]);
            }
        }
        out["width"] = json!(bw);
        out["height"] = json!(bh);
        let key = made_key();
        out["pixels"] = json!({"$blob": key});
        copies.push(BlobCopy::made(key, px));
    }
    let width = out["width"].as_i64().unwrap_or(0);
    match (width > 0 && x0 != 0, out.as_object_mut()) {
        (true, Some(o)) => {
            o.insert("x".into(), json!(x0));
        }
        (false, Some(o)) => {
            o.remove("x");
        }
        _ => {}
    }
    match (width > 0 && y0 != 0, out.as_object_mut()) {
        (true, Some(o)) => {
            o.insert("y".into(), json!(y0));
        }
        (false, Some(o)) => {
            o.remove("y");
        }
        _ => {}
    }
    out
}

/// A pixel drawing with every pixel drawn as `k` x `k` of them, cut to a `w` x `h` grid. Words kept as text get bigger with it.
pub fn enlarge_pixels(d: &Value, blobs: &Blobs, k: i64, w: i64, h: i64, copies: &mut Vec<BlobCopy>) -> Value {
    let mut out = d.clone();
    let (dw, dh) = (f_or(d, "width", 0.0) as i64, f_or(d, "height", 0.0) as i64);
    if dw > 0 && dh > 0 {
        let b: Block = block_of(d, blobs);
        let (x, y) = (f_or(d, "x", 0.0) as i64 * k, f_or(d, "y", 0.0) as i64 * k);
        let (x0, y0) = (x.max(0), y.max(0));
        let (bw, bh) = ((w.min(x + dw * k) - x0).max(0), (h.min(y + dh * k) - y0).max(0));
        let (bw, bh) = if bw == 0 || bh == 0 { (0, 0) } else { (bw, bh) };
        let mut px = vec![0u8; (bw * bh * 4) as usize];
        if !b.is_blank() {
            for (i, to) in px.chunks_exact_mut(4).enumerate() {
                let (cx, cy) = ((x0 - x + i as i64 % bw) / k, (y0 - y + i as i64 / bw) / k);
                let at = ((cy * dw + cx) * 4) as usize;
                to.copy_from_slice(&b.pixels[at..at + 4]);
            }
        }
        (out["width"], out["height"]) = (json!(bw), json!(bh));
        let key = made_key();
        out["pixels"] = json!({"$blob": key});
        copies.push(BlobCopy::made(key, px));
        if let Some(o) = out.as_object_mut() {
            for (name, v) in [("x", x0), ("y", y0)] {
                if bw > 0 && v != 0 {
                    o.insert(name.into(), json!(v));
                } else {
                    o.shift_remove(name);
                }
            }
        }
    }
    for t in out.get_mut("texts").and_then(Value::as_array_mut).into_iter().flatten() {
        (t["x"], t["y"]) = (json!(f(t, "x") * k as f64), json!(f(t, "y") * k as f64));
        // A built-in font's letters grow as blocks, its gaps with them; any other is drawn at its new height.
        let built_in = text_is_built_in(t);
        for key in if built_in { &["scale"][..] } else { &["size", "spacing", "lineGap"][..] } {
            let now = t["style"].get(*key).and_then(Value::as_f64).or(match *key {
                "scale" => Some(1.0),
                "size" => Some(16.0),
                _ => None,
            });
            if let Some(v) = now {
                t["style"][*key] = json!(v * k as f64);
            }
        }
    }
    out
}

/// Whether a kept pixel text is in one of the pixel fonts that come with Frameling (`PixelFont::of`).
pub fn text_is_built_in(t: &Value) -> bool {
    matches!(t.get("style").and_then(|st| s(st, "font")).unwrap_or("").trim().to_lowercase().as_str(), "" | "classic" | "tiny")
}

/// A pixel layer whose pixels are `k` times finer than they were, and so one page pixel each: its slices count the new ones.
pub fn finer_layer(l: &mut Value, k: f64) {
    fn grow(v: &mut Value, k: f64) {
        match v {
            Value::Object(o) => {
                for (name, x) in o.iter_mut() {
                    match x.as_f64() {
                        Some(n) if matches!(name.as_str(), "x" | "y" | "w" | "h") => *x = json!(n * k),
                        _ if matches!(name.as_str(), "center" | "pivot" | "keys") => grow(x, k),
                        _ => {}
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| grow(x, k)),
            _ => {}
        }
    }
    l["pixelSize"] = json!(1);
    if let Some(sl) = l.get_mut("slices") {
        grow(sl, k);
    }
}

/// The same for a tilemap, moved by whole tiles (`regridTiles`).
pub fn regrid_tiles(d: &Value, columns: i64, rows: i64, ox: i64, oy: i64) -> Value {
    let (dc, dr) = (f(d, "columns") as i64, f(d, "rows") as i64);
    if columns == dc && rows == dr && ox == 0 && oy == 0 {
        return d.clone();
    }
    let mut cells = vec![json!(0); (columns * rows).max(0) as usize];
    let old = list(d, "cells");
    for y in 0..dr {
        let ny = y + oy;
        if ny < 0 || ny >= rows {
            continue;
        }
        for x in 0..dc {
            let nx = x + ox;
            if nx >= 0 && nx < columns {
                if let Some(c) = old.get((y * dc + x) as usize) {
                    cells[(ny * columns + nx) as usize] = c.clone();
                }
            }
        }
    }
    let mut out = d.clone();
    out["columns"] = json!(columns);
    out["rows"] = json!(rows);
    out["cells"] = Value::Array(cells);
    out
}

/// The layer each drawing is shown on (the first found, stage layers first) and whether that is the stage.
fn owners(doc: &Value) -> HashMap<String, (Value, bool)> {
    let mut map: HashMap<String, (Value, bool)> = HashMap::new();
    let mut add = |layers: &[Value], stage: bool| {
        for l in layers {
            for c in list(l, "cels") {
                if let Some(id) = s(c, "drawingId") {
                    map.entry(id.to_string()).or_insert_with(|| (l.clone(), stage));
                }
            }
        }
    };
    add(list(doc, "layers"), true);
    if let Some(symbols) = doc.get("symbols").and_then(Value::as_object) {
        for sym in symbols.values() {
            add(list(sym, "layers"), false);
        }
    }
    map
}

fn tile_size(doc: &Value) -> (f64, f64) {
    let ts = doc.get("tileset").filter(|t| t.is_object());
    let g = |k: &str| ts.and_then(|t| t.get(k)).and_then(Value::as_f64).unwrap_or(DEFAULT_TILE_SIZE);
    (g("tileWidth"), g("tileHeight"))
}

/// The pixels an effect's number is measured in, so it scales with the artwork (`EFFECTS` in `effects/model.ts`).
fn px_params(kind: &str) -> &'static [&'static str] {
    match kind {
        "blur" => &["radius"],
        "glow" => &["size"],
        "shadow" => &["x", "y", "softness"],
        "outline" => &["width"],
        "pixelate" => &["size"],
        "grain" => &["size"],
        "wave" => &["amount", "length"],
        "fringe" => &["distance"],
        "motionblur" => &["length"],
        _ => &[],
    }
}

fn scale_effects(effects: &[Value], k: f64) -> Vec<Value> {
    effects
        .iter()
        .map(|e| {
            let px = px_params(s(e, "kind").unwrap_or(""));
            if px.is_empty() {
                return e.clone();
            }
            let mut out = e.clone();
            if let Some(vals) = out.get_mut("values").and_then(Value::as_object_mut) {
                for key in px {
                    if let Some(v) = vals.get(*key).and_then(Value::as_f64) {
                        vals.insert((*key).into(), json!(v * k));
                    }
                }
            }
            if let Some(keys) = out.get_mut("keys").and_then(Value::as_array_mut) {
                for kf in keys {
                    if let Some(vals) = kf.get_mut("values").and_then(Value::as_object_mut) {
                        for (n, v) in vals.iter_mut() {
                            if px.contains(&n.as_str()) {
                                if let Some(x) = v.as_f64() {
                                    *v = json!(x * k);
                                }
                            }
                        }
                    }
                }
            }
            out
        })
        .collect()
}

fn map_xy(m: &Matrix, p: &Value) -> Value {
    json!({"x": m[0] * f(p, "x") + m[2] * f(p, "y") + m[4], "y": m[1] * f(p, "x") + m[3] * f(p, "y") + m[5]})
}

fn map_point(m: &Matrix, p: &Value) -> Value {
    let mut out = p.clone();
    let q = map_xy(m, p);
    out["x"] = q["x"].clone();
    out["y"] = q["y"].clone();
    for c in ["c1", "c2"] {
        if p.get(c).is_some_and(|v| !v.is_null()) {
            out[c] = map_xy(m, &p[c]);
        }
    }
    out
}

fn map_shape(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix) -> Value {
    if s(sh, "type") != Some("instance") {
        return carry_repeat(&transform_shape(doc, kinds, sh, m), m);
    }
    // Instances are done here so no symbol lookup is needed (only scale and move ever reach this).
    let mut out = sh.clone();
    let t = &sh["transform"];
    out["transform"]["x"] = json!(m[0] * f(t, "x") + m[4]);
    out["transform"]["y"] = json!(m[3] * f(t, "y") + m[5]);
    out["transform"]["scaleX"] = json!(f(t, "scaleX") * m[0]);
    out["transform"]["scaleY"] = json!(f(t, "scaleY") * m[3]);
    out
}

fn map_cels(cels: &[Value], m: &Matrix) -> Option<Vec<Value>> {
    let touched = |c: &Value| c.get("tween").is_some_and(|t| t.get("path").is_some_and(|p| !p.is_null()) || t.get("hints").is_some_and(|h| !h.is_null()));
    if !cels.iter().any(touched) {
        return None;
    }
    Some(
        cels.iter()
            .map(|c| {
                if !touched(c) {
                    return c.clone();
                }
                let mut out = c.clone();
                let tween = &mut out["tween"];
                if let Some(pts) = tween.get("path").and_then(|p| p.get("points")).and_then(Value::as_array).cloned() {
                    tween["path"]["points"] = Value::Array(pts.iter().map(|p| map_point(m, p)).collect());
                }
                if let Some(h) = tween.get("hints").and_then(Value::as_array).cloned() {
                    tween["hints"] = Value::Array(
                        h.iter()
                            .map(|x| {
                                let mut o = x.clone();
                                o["from"] = map_xy(m, &x["from"]);
                                o["to"] = map_xy(m, &x["to"]);
                                o
                            })
                            .collect(),
                    );
                }
                out
            })
            .collect(),
    )
}

/// Stage layers with their own geometry (bones, skin meshes, motion paths) moved by the matrix.
fn map_layers(layers: &[Value], m: &Matrix, k: f64) -> Vec<Value> {
    layers
        .iter()
        .map(|l| {
            let mut out = l.clone();
            if let Some(cels) = map_cels(list(l, "cels"), m) {
                out["cels"] = Value::Array(cels);
            }
            if s(l, "kind") == Some("vector") {
                if let Some(rig) = l.get("rig").filter(|r| !r.is_null()) {
                    let scale_pose = |p: &Value| -> Value {
                        let mut o = Map::new();
                        if let Some(src) = p.as_object() {
                            for (id, b) in src {
                                let mut nb = b.clone();
                                if let Some(x) = b.get("x").and_then(Value::as_f64) {
                                    nb["x"] = json!(x * m[0]);
                                }
                                if let Some(y) = b.get("y").and_then(Value::as_f64) {
                                    nb["y"] = json!(y * m[3]);
                                }
                                o.insert(id.clone(), nb);
                            }
                        }
                        Value::Object(o)
                    };
                    let mut r = rig.clone();
                    r["bones"] = Value::Array(
                        list(rig, "bones")
                            .iter()
                            .map(|b| {
                                let mut nb = b.clone();
                                let q = map_xy(m, b);
                                nb["x"] = q["x"].clone();
                                nb["y"] = q["y"].clone();
                                nb["length"] = json!(f(b, "length") * k);
                                nb
                            })
                            .collect(),
                    );
                    if rig.get("poses").is_some_and(|p| !p.is_null()) {
                        r["poses"] = Value::Array(
                            list(rig, "poses")
                                .iter()
                                .map(|p| {
                                    let mut np = p.clone();
                                    np["pose"] = scale_pose(&p["pose"]);
                                    np
                                })
                                .collect(),
                        );
                    }
                    out["rig"] = r;
                }
            }
            if let Some(mesh) = l.get("bind").and_then(|b| b.get("mesh")).filter(|x| !x.is_null()) {
                let pts: Vec<Value> = list(mesh, "points").iter().enumerate().map(|(i, v)| json!(if i % 2 == 1 { m[3] * v.as_f64().unwrap_or(0.0) + m[5] } else { m[0] * v.as_f64().unwrap_or(0.0) + m[4] })).collect();
                out["bind"]["mesh"]["points"] = Value::Array(pts);
            }
            if k != 1.0 && list(l, "effects").len() > 0 {
                out["effects"] = Value::Array(scale_effects(list(l, "effects"), k));
            }
            out
        })
        .collect()
}

fn map_guides(guides: Option<&Vec<Value>>, fx: impl Fn(f64) -> f64, fy: impl Fn(f64) -> f64) -> Option<Vec<Value>> {
    guides.map(|g| {
        g.iter()
            .map(|x| {
                let mut o = x.clone();
                o["at"] = json!(if s(x, "axis") == Some("x") { fx(f(x, "at")) } else { fy(f(x, "at")) });
                o
            })
            .collect()
    })
}

/// What the change did that someone might want to know.
pub struct Resized {
    pub doc: Value,
    pub cropped: bool,
    /// Pixel layers moved by whole pixels, and so may sit a little off from the rest (`pixel-shift`), tile layers likewise (`tile-shift`).
    pub notes: Vec<&'static str>,
    /// The new byte arrays the pixel drawings need: the store makes them when the change lands.
    pub copies: Vec<BlobCopy>,
}

/// The page made `w` x `h`, with the artwork staying the size it is. The anchor says where the old page sits in the new one; anything
/// that ends up outside is kept on vector layers (it just isn't shown).
pub fn resize_canvas(doc: &Value, kinds: &ShapeKinds, w: f64, h: f64, anchor: &str) -> Resized {
    resize_canvas_with(doc, kinds, w, h, anchor, &Blobs::new())
}

/// The same with the document's byte arrays, so pixel and tile layers move by whole pixels and tiles (`resizeCanvas`).
pub fn resize_canvas_with(doc: &Value, kinds: &ShapeKinds, w: f64, h: f64, anchor: &str, blobs: &Blobs) -> Resized {
    let (w, h) = (clamp_size(w), clamp_size(h));
    let (ow, oh) = (f(doc, "width"), f(doc, "height"));
    let (dx, dy) = anchor_offset(ow, oh, w, h, anchor);
    let m = translate(dx, dy);
    let own = owners(doc);
    let tile = tile_size(doc);
    let (mut notes, mut copies) = (Vec::<&'static str>::new(), Vec::<BlobCopy>::new());
    let mut note = |n: &'static str| {
        if !notes.contains(&n) {
            notes.push(n);
        }
    };
    let mut drawings = fl_format::packed::expanded_drawings(doc);
    if let Some(map) = drawings.as_object_mut() {
        for (id, d) in map.iter_mut() {
            let Some((layer, stage)) = own.get(id) else { continue };
            let lkind = s(layer, "kind");
            let ps = f(layer, "pixelSize");
            match s(d, "kind") {
                Some("vector") if *stage && (dx != 0.0 || dy != 0.0) && !list(d, "shapes").is_empty() => d["shapes"] = Value::Array(list(d, "shapes").iter().map(|sh| map_shape(doc, kinds, sh, &m)).collect()),
                Some("camera") if *stage && (dx != 0.0 || dy != 0.0) => {
                    d["view"]["x"] = json!(f(&d["view"], "x") + dx);
                    d["view"]["y"] = json!(f(&d["view"], "y") + dy);
                }
                Some("pixel") if matches!(lkind, Some("pixel" | "tilemap")) && ps >= 1.0 => {
                    let (ox, oy) = if *stage { ((dx / ps).round() as i64, (dy / ps).round() as i64) } else { (0, 0) };
                    if *stage && (ox as f64 * ps != dx || oy as f64 * ps != dy) {
                        note("pixel-shift");
                    }
                    *d = regrid_pixels(d, blobs, (w / ps).ceil() as i64, (h / ps).ceil() as i64, ox, oy, &mut copies);
                }
                Some("tilemap") if lkind == Some("tilemap") && ps >= 1.0 => {
                    let (tw, th) = (tile.0 * ps, tile.1 * ps);
                    let (ox, oy) = if *stage { ((dx / tw).round() as i64, (dy / th).round() as i64) } else { (0, 0) };
                    if *stage && (ox as f64 * tw != dx || oy as f64 * th != dy) {
                        note("tile-shift");
                    }
                    let to = tile_origin(doc, ps);
                    *d = regrid_tiles(d, (((w - to.0) / tw).ceil() as i64).max(1), (((h - to.1) / th).ceil() as i64).max(1), ox, oy);
                }
                _ => {}
            }
        }
    }
    let mut out = doc.clone();
    out["width"] = json!(w);
    out["height"] = json!(h);
    out["drawings"] = drawings;
    out["layers"] = Value::Array(map_layers(list(doc, "layers"), &m, 1.0));
    if let Some(g) = map_guides(doc.get("guides").and_then(Value::as_array), |x| x + dx, |y| y + dy) {
        out["guides"] = Value::Array(g);
    }
    if w < ow || h < oh {
        notes.push("cropped");
    }
    Resized { doc: out, cropped: w < ow || h < oh, notes, copies }
}

/// The page made `w` x `h` with everything on it scaled to match.
pub fn scale_artwork(doc: &Value, kinds: &ShapeKinds, w: f64, h: f64) -> Resized {
    scale_artwork_with(doc, kinds, w, h, &Blobs::new())
}

/// The same with the document's byte arrays: with pixel or tile layers the scale is the same both ways and in whole steps. A pixel layer is
/// drawn again at one pixel to one page pixel, each old pixel a crisp square of new ones, so a tool's size stays the size it draws.
pub fn scale_artwork_with(doc: &Value, kinds: &ShapeKinds, w: f64, h: f64, blobs: &Blobs) -> Resized {
    let (ow, oh) = (f(doc, "width"), f(doc, "height"));
    let step = pixel_scale_step(doc);
    let asked = (clamp_size(w), clamp_size(h));
    let (mut kx, mut ky) = (clamp_size(w) / ow, clamp_size(h) / oh);
    if step > 0 {
        let k = snap_scale((kx * ky).sqrt(), step);
        (kx, ky) = (k, k);
    }
    let (w, h) = (clamp_size(ow * kx), clamp_size(oh * ky));
    let k = (kx * ky).abs().sqrt();
    let m = scale_by(kx, ky);
    let own = owners(doc);
    let tile = tile_size(doc);
    let mut copies = Vec::<BlobCopy>::new();
    let mut layers = map_layers(list(doc, "layers"), &m, k);
    let grown = |l: &Value| 1f64.max(crate::edit_ops::js_round(f(l, "pixelSize") * kx));
    for l in layers.iter_mut() {
        match s(l, "kind") {
            Some("pixel") => finer_layer(l, grown(l)),
            Some("tilemap") => l["pixelSize"] = json!(grown(l)),
            _ => {}
        }
    }
    let sized: HashMap<String, Value> = layers.iter().filter_map(|l| s(l, "id").map(|id| (id.to_string(), l.clone()))).collect();
    let mut drawings = fl_format::packed::expanded_drawings(doc);
    if let Some(map) = drawings.as_object_mut() {
        for (id, d) in map.iter_mut() {
            let Some((layer, is_stage)) = own.get(id) else { continue };
            if *is_stage && s(d, "kind") == Some("pixel") && s(layer, "kind") == Some("pixel") && grown(layer) > 1.0 {
                *d = enlarge_pixels(d, blobs, grown(layer) as i64, w as i64, h as i64, &mut copies);
                continue;
            }
            let layer = if *is_stage { s(layer, "id").and_then(|i| sized.get(i)).unwrap_or(layer) } else { layer };
            let ps = f(layer, "pixelSize");
            match s(d, "kind") {
                Some("pixel") if matches!(s(layer, "kind"), Some("pixel" | "tilemap")) && ps >= 1.0 => {
                    *d = regrid_pixels(d, blobs, (w / ps).ceil() as i64, (h / ps).ceil() as i64, 0, 0, &mut copies);
                    continue;
                }
                Some("tilemap") if s(layer, "kind") == Some("tilemap") && ps >= 1.0 => {
                    let to = tile_origin(doc, ps);
                    *d = regrid_tiles(d, (((w - to.0) / (tile.0 * ps)).ceil() as i64).max(1), (((h - to.1) / (tile.1 * ps)).ceil() as i64).max(1), 0, 0);
                    continue;
                }
                _ => {}
            }
            if !*is_stage {
                continue;
            }
            match s(d, "kind") {
                Some("vector") => {
                    if !list(d, "shapes").is_empty() {
                        d["shapes"] = Value::Array(list(d, "shapes").iter().map(|sh| map_shape(doc, kinds, sh, &m)).collect());
                    }
                    // Poses on bones layers hold moves as well as turns.
                    if let Some(pose) = d.get("pose").and_then(Value::as_object).cloned() {
                        let mut np = Map::new();
                        for (b, p) in pose {
                            let mut q = p.clone();
                            if let Some(x) = p.get("x").and_then(Value::as_f64) {
                                q["x"] = json!(x * kx);
                            }
                            if let Some(y) = p.get("y").and_then(Value::as_f64) {
                                q["y"] = json!(y * ky);
                            }
                            np.insert(b, q);
                        }
                        d["pose"] = Value::Object(np);
                    }
                }
                Some("camera") => {
                    d["view"]["x"] = json!(f(&d["view"], "x") * kx);
                    d["view"]["y"] = json!(f(&d["view"], "y") * ky);
                }
                _ => {}
            }
        }
    }
    let mut out = doc.clone();
    out["width"] = json!(w);
    out["height"] = json!(h);
    out["drawings"] = drawings;
    out["layers"] = Value::Array(layers);
    if k != 1.0 {
        if let Some(folders) = doc.get("folders").and_then(Value::as_object) {
            let mut nf = Map::new();
            for (id, fo) in folders {
                let mut o = fo.clone();
                if !list(fo, "effects").is_empty() {
                    o["effects"] = Value::Array(scale_effects(list(fo, "effects"), k));
                }
                nf.insert(id.clone(), o);
            }
            out["folders"] = Value::Object(nf);
        }
    }
    if let Some(g) = map_guides(doc.get("guides").and_then(Value::as_array), |x| x * kx, |y| y * ky) {
        out["guides"] = Value::Array(g);
    }
    let notes = if step > 0 && (w != asked.0 || h != asked.1) { vec!["rounded"] } else { Vec::new() };
    Resized { doc: out, cropped: false, notes, copies }
}

/// Plain words for a note (`NOTE_TEXT`).
pub fn note_text(note: &str) -> &'static str {
    match note {
        "pixel-shift" => "Pixel layers move by whole art pixels, so they may sit up to half an art pixel off from the rest.",
        "tile-shift" => "Tile layers move by whole tiles, so they may sit a little off from the rest.",
        "cropped" => CROPPED_NOTE,
        "rounded" => "Pixel layers grow in whole steps, so the size was rounded to the nearest step.",
        _ => "",
    }
}

/// The notes a size change gets, in plain words.
pub const CROPPED_NOTE: &str = "Part of the drawing is now outside the page. Vector shapes are kept and come back if you make it bigger again; pixels outside are cut.";

#[cfg(test)]
mod pixel_tests {
    use super::*;

    fn kinds() -> ShapeKinds {
        ShapeKinds::new()
    }

    /// A 100 x 100 page with one pixel layer (4 page pixels per art pixel) holding a 2 x 2 painted block at (3, 3).
    fn doc_with_pixels() -> (Value, Blobs) {
        let mut blobs = Blobs::new();
        blobs.insert("k".into(), std::sync::Arc::new((0..16u8).collect::<Vec<u8>>()));
        let doc = json!({"width": 100, "height": 100, "layers": [{"id": "l", "kind": "pixel", "pixelSize": 4, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "p"}]}],
            "drawings": {"p": {"id": "p", "kind": "pixel", "width": 2, "height": 2, "x": 3, "y": 3, "pixels": {"$blob": "k"}}}});
        (doc, blobs)
    }

    fn bytes_of(r: &Resized, d: &str) -> Vec<u8> {
        let key = r.doc["drawings"][d]["pixels"]["$blob"].as_str().unwrap().to_string();
        r.copies.iter().find(|c| c.to == key).and_then(|c| c.made.as_ref()).map(|b| b.to_vec()).unwrap_or_default()
    }

    #[test]
    fn a_pixel_layer_moves_by_whole_art_pixels() {
        let (doc, blobs) = doc_with_pixels();
        // Eight page pixels more room on the left and top: two art pixels.
        let r = resize_canvas_with(&doc, &kinds(), 108.0, 108.0, "se", &blobs);
        assert_eq!(r.doc["drawings"]["p"]["x"], 5);
        assert_eq!(r.doc["drawings"]["p"]["y"], 5);
        assert!(r.notes.is_empty());
        // Half a pixel off is said.
        let r = resize_canvas_with(&doc, &kinds(), 102.0, 100.0, "c", &blobs);
        assert!(r.notes.contains(&"pixel-shift"));
    }

    #[test]
    fn what_hangs_over_the_new_edge_is_cut() {
        let (doc, blobs) = doc_with_pixels();
        // Four art pixels (16 page pixels) taken off the left: the block's first column goes with it.
        let r = resize_canvas_with(&doc, &kinds(), 100.0, 100.0, "nw", &blobs);
        assert_eq!(r.doc["drawings"]["p"]["width"], 2);
        let r = resize_canvas_with(&doc, &kinds(), 100.0 - 16.0, 100.0, "ne", &blobs);
        let d = &r.doc["drawings"]["p"];
        assert_eq!((d["x"].as_i64(), d["width"].as_i64()), (None, Some(1)));
        assert_eq!(bytes_of(&r, "p"), vec![4, 5, 6, 7, 12, 13, 14, 15]);
        // Move the block so one column is off: the grid is now 4 wide, with the block at 3.
        let r = resize_canvas_with(&doc, &kinds(), 16.0, 100.0, "nw", &blobs);
        let d = &r.doc["drawings"]["p"];
        assert_eq!((d["x"].as_i64(), d["width"].as_i64(), d["height"].as_i64()), (Some(3), Some(1), Some(2)));
        let px = bytes_of(&r, "p");
        assert_eq!(px, vec![0, 1, 2, 3, 8, 9, 10, 11]);
    }

    #[test]
    fn a_block_wholly_outside_leaves_an_empty_drawing() {
        let (doc, blobs) = doc_with_pixels();
        let r = resize_canvas_with(&doc, &kinds(), 8.0, 8.0, "nw", &blobs);
        let d = &r.doc["drawings"]["p"];
        assert_eq!((d["width"].as_i64(), d["height"].as_i64()), (Some(0), Some(0)));
        assert!(d.get("x").is_none() && d.get("y").is_none());
    }

    #[test]
    fn scaling_goes_in_whole_steps_and_the_pixels_grow() {
        let (doc, blobs) = doc_with_pixels();
        assert_eq!(pixel_scale_step(&doc), 4);
        assert_eq!(scaled_size(&doc, 150.0, 150.0), (150.0, 150.0));
        let r = scale_artwork_with(&doc, &kinds(), 150.0, 150.0, &blobs);
        assert_eq!(r.doc["layers"][0]["pixelSize"].as_f64(), Some(1.0), "tools still draw the size they say");
        let d = &r.doc["drawings"]["p"];
        assert_eq!((d["x"].as_i64(), d["y"].as_i64(), d["width"].as_i64(), d["height"].as_i64()), (Some(18), Some(18), Some(12), Some(12)));
        let px = bytes_of(&r, "p");
        assert_eq!((&px[5 * 4..5 * 4 + 4], &px[6 * 4..6 * 4 + 4]), (&[0u8, 1, 2, 3][..], &[4u8, 5, 6, 7][..]), "each old pixel is a 6 x 6 square");
        assert!(r.notes.is_empty());
        // 130 is not a step (steps are quarters): it rounds to 125.
        let r = scale_artwork_with(&doc, &kinds(), 130.0, 130.0, &blobs);
        assert_eq!((r.doc["width"].as_f64(), r.notes.clone()), (Some(125.0), vec!["rounded"]));
    }

    #[test]
    fn a_tilemap_moves_by_whole_tiles() {
        let doc = json!({"width": 64, "height": 64, "layers": [{"id": "l", "kind": "tilemap", "pixelSize": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "t"}]}],
            "drawings": {"t": {"id": "t", "kind": "tilemap", "columns": 2, "rows": 2, "cells": [1, 2, 3, 4]}}});
        let r = resize_canvas_with(&doc, &kinds(), 96.0, 64.0, "se", &Blobs::new());
        let d = &r.doc["drawings"]["t"];
        assert_eq!((d["columns"].as_i64(), d["rows"].as_i64()), (Some(6), Some(4)));
        // Two tiles of new room on the left: the old tiles sit two across.
        assert_eq!(d["cells"], json!([0, 0, 1, 2, 0, 0, 0, 0, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }
}
