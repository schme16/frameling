//! Every pixel layer is 1:1: one art pixel is one page pixel, so a tool's size is always the size it draws. Drawings from before that have
//! layers whose pixels each stand for several page pixels, and are put right as they open, in one of two ways. Plain pixel art gets a
//! smaller page, and its pixels are left alone. With vector layers, effects, symbols or tiles in it, which are measured in page pixels,
//! the page stays and each big pixel is drawn as a square of small ones, so it looks just the same. Tile layers keep their size: tiles
//! are placed whole, and a tile is drawn on at 1:1.

use crate::doc::BlobCopy;
use crate::jv::{f, f_or, list, s};
use crate::page_resize::{enlarge_pixels, finer_layer, text_is_built_in};
use fl_format::load::Blobs;
use std::collections::HashMap;
use serde_json::{json, Value};

const DOC: &[&str] = &[
    "format", "version", "lineage", "id", "name", "width", "height", "fps", "length", "animated", "background", "layers", "drawings", "clips", "markers", "swatches", "palette", "sprite", "artboards",
    "activeArtboard", "sharedLayers", "folders", "guides", "flow", "ext", "history", "cels",
];
const LAYER: &[&str] = &["id", "name", "kind", "pixelSize", "visible", "locked", "opacity", "reference", "cels", "paletteLock", "slices", "folder", "blend", "onion"];
const CEL: &[&str] = &["id", "start", "length", "drawingId", "autoHold"];
const BOARD: &[&str] = &["id", "name", "x", "y", "content", "exportName", "folder", "visible", "locked"];
const FOLDER: &[&str] = &["id", "name", "parent", "folder", "open", "closed", "visible", "locked", "opacity"];

fn only(v: &Value, keys: &[&str]) -> bool {
    v.as_object().is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
}

/// Puts one page (the document, or a board's content) at 1:1 when it is plain pixel art at `ps`. None when something on it is not.
fn page(p: &Value, ps: f64) -> Option<Value> {
    let (w, h) = (f(p, "width") / ps, f(p, "height") / ps);
    let plain = only(p, DOC)
        && w >= 1.0
        && h >= 1.0
        && w.fract() == 0.0
        && h.fract() == 0.0
        && list(p, "layers").iter().all(|l| s(l, "kind") == Some("pixel") && f(l, "pixelSize") == ps && only(l, LAYER) && list(l, "cels").iter().all(|c| only(c, CEL)))
        && p.get("cels").and_then(Value::as_object).is_none_or(|m| m.values().all(|cels| cels.as_array().is_some_and(|a| a.iter().all(|c| only(c, CEL)))))
        && p.get("folders").and_then(Value::as_object).is_none_or(|m| m.values().all(|x| only(x, FOLDER)))
        && p.get("ext").and_then(Value::as_object).is_none_or(|m| m.keys().all(|k| k == "font"));
    if !plain {
        return None;
    }
    let mut out = p.clone();
    (out["width"], out["height"]) = (json!(w as i64), json!(h as i64));
    for l in out.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten() {
        l["pixelSize"] = json!(1);
    }
    for g in out.get_mut("guides").and_then(Value::as_array_mut).into_iter().flatten() {
        g["at"] = json!(f(g, "at") / ps);
    }
    Some(out)
}

/// The most new bytes the second way may make: a very long animation on a very big page would not fit in memory, and stays as it was.
const MOST: i64 = 1 << 30;

/// What putting a drawing at 1:1 changes: top-level parts, single drawings, and the new pixels those point at.
pub struct Change {
    pub parts: Vec<(&'static str, Value)>,
    pub drawings: Vec<(String, Value)>,
    pub copies: Vec<BlobCopy>,
}

impl Change {
    /// Puts it into a document that is not open yet.
    pub fn apply(self, doc: &mut Value, blobs: &mut Blobs) {
        for (k, v) in self.parts {
            doc[k] = v;
        }
        for (id, d) in self.drawings {
            doc["drawings"][id] = d;
        }
        self.copies.iter().for_each(|c| c.apply(blobs));
    }
}

/// How to put a drawing at 1:1. None when it is already, or when it can't be done without changing how it looks.
pub fn one_to_one(doc: &Value, blobs: &Blobs) -> Option<Change> {
    match smaller_page(doc) {
        Some(parts) => Some(Change { parts, drawings: Vec::new(), copies: Vec::new() }),
        None => finer_pixels(doc, blobs),
    }
}

fn big(l: &Value) -> bool {
    s(l, "kind") == Some("pixel") && f_or(l, "pixelSize", 1.0) > 1.0
}

/// The second way: the page stays, and big pixels become squares of small ones.
fn finer_pixels(doc: &Value, blobs: &Blobs) -> Option<Change> {
    let mut parts = Vec::new();
    // Each drawing on a pixel layer: how much finer it gets, and the page it is cut to.
    let mut todo: HashMap<String, (i64, i64, i64)> = HashMap::new();
    let mut clash = false;
    let mut on = |l: &Value, cels: &[Value], w: f64, h: f64| {
        if s(l, "kind") != Some("pixel") {
            return;
        }
        let to = (f_or(l, "pixelSize", 1.0).max(1.0) as i64, w as i64, h as i64);
        for id in cels.iter().filter_map(|c| s(c, "drawingId")) {
            let had = todo.entry(id.to_string()).or_insert(to);
            clash |= had.0 != to.0;
            (had.1, had.2) = (had.1.max(to.1), had.2.max(to.2));
        }
    };
    let (w, h) = (f(doc, "width"), f(doc, "height"));
    let fine = |layers: &mut Value| {
        for l in layers.as_array_mut().into_iter().flatten().filter(|l| big(l)) {
            let k = f(l, "pixelSize");
            finer_layer(l, k);
        }
    };
    list(doc, "layers").iter().for_each(|l| on(l, list(l, "cels"), w, h));
    if list(doc, "layers").iter().any(big) {
        let mut v = doc["layers"].clone();
        fine(&mut v);
        parts.push(("layers", v));
    }
    if let Some(symbols) = doc.get("symbols").and_then(Value::as_object) {
        symbols.values().flat_map(|y| list(y, "layers")).for_each(|l| on(l, list(l, "cels"), w, h));
        if symbols.values().any(|y| list(y, "layers").iter().any(big)) {
            let mut v = doc["symbols"].clone();
            v.as_object_mut()?.values_mut().filter_map(|y| y.get_mut("layers")).for_each(&fine);
            parts.push(("symbols", v));
        }
    }
    let mut boards = doc.get("artboards").cloned().unwrap_or(Value::Null);
    let (mut touched, mut variation) = (false, false);
    for b in boards.as_array_mut().into_iter().flatten() {
        let plain = only(b, BOARD);
        let Some(c) = b.get_mut("content").filter(|c| c.is_object()) else {
            // A variation keeps its own changes to the layers, which this doesn't reach.
            variation |= !plain;
            continue;
        };
        let (w, h) = (f_or(c, "width", w), f_or(c, "height", h));
        list(c, "layers").iter().for_each(|l| on(l, list(l, "cels"), w, h));
        // With shared layers a board holds only its own keys, by layer.
        for (id, cels) in c.get("cels").and_then(Value::as_object).into_iter().flatten() {
            if let (Some(l), Some(cels)) = (list(doc, "layers").iter().find(|l| s(l, "id") == Some(id)), cels.as_array()) {
                on(l, cels, w, h);
            }
        }
        if list(c, "layers").iter().any(big) {
            fine(&mut c["layers"]);
            touched = true;
        }
    }
    if touched {
        parts.push(("artboards", boards));
    }
    if parts.is_empty() || clash || variation {
        return None;
    }
    let all = fl_format::packed::expanded_drawings(doc);
    let todo: Vec<(&String, &Value, (i64, i64, i64))> = all.as_object()?.iter().filter_map(|(id, d)| todo.get(id).filter(|t| t.0 > 1 && s(d, "kind") == Some("pixel")).map(|t| (id, d, *t))).collect();
    let bytes: i64 = todo.iter().map(|(_, d, (k, w, h))| (f_or(d, "width", 0.0) as i64 * k).min(*w) * (f_or(d, "height", 0.0) as i64 * k).min(*h) * 4).sum();
    // Words in a font of the computer's would come out smooth where they were blocky, or stop short of their size.
    let words_fit = todo.iter().all(|(_, d, (k, ..))| list(d, "texts").iter().all(|t| text_is_built_in(t) && t.get("style").map_or(1.0, |y| f_or(y, "scale", 1.0)) * *k as f64 <= MOST_SCALE));
    if bytes > MOST || !words_fit {
        return None;
    }
    let mut copies = Vec::new();
    let drawings = todo.into_iter().map(|(id, d, (k, w, h))| (id.clone(), enlarge_pixels(d, blobs, k, w, h, &mut copies))).collect();
    Some(Change { parts, drawings, copies })
}

/// The biggest a built-in pixel font goes (`fl_text::pixel::MAX_SCALE`).
const MOST_SCALE: f64 = 64.0;

/// The first way: the top-level parts to change and their new values. None when it is 1:1 already, or is not plain pixel art.
fn smaller_page(doc: &Value) -> Option<Vec<(&'static str, Value)>> {
    let boards = list(doc, "artboards");
    let ps = list(doc, "layers").iter().chain(boards.iter().flat_map(|b| b.get("content").map(|c| list(c, "layers")).unwrap_or_default())).map(|l| f(l, "pixelSize")).next()?;
    if ps.is_nan() || ps <= 1.0 {
        return None;
    }
    let mut out = page(doc, ps)?;
    for b in out.get_mut("artboards").and_then(Value::as_array_mut).into_iter().flatten() {
        if !only(b, BOARD) {
            return None;
        }
        if let Some(c) = b.get("content").filter(|c| !c.is_null()) {
            b["content"] = page(c, ps)?;
        }
        for k in ["x", "y"] {
            if b.get(k).is_some() {
                b[k] = crate::jv::num(fl_geom::js::round(f(b, k) / ps));
            }
        }
    }
    Some(["width", "height", "layers", "guides", "artboards"].into_iter().filter(|k| out.get(k) != doc.get(k)).map(|k| (k, out[k].clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Value {
        let layer = |id: &str| json!({"id": id, "name": "Sprite", "kind": "pixel", "pixelSize": 16, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "p"}]});
        json!({"width": 512, "height": 256, "layers": [layer("a")], "guides": [{"axis": "x", "at": 256}],
            "drawings": {"p": {"id": "p", "kind": "pixel", "width": 32, "height": 16, "x": 1}},
            "artboards": [{"id": "1", "x": 0, "y": 0}, {"id": "2", "x": 563, "y": 0, "content": {"width": 256, "height": 256, "layers": [layer("b")]}}]})
    }

    #[test]
    fn the_page_and_its_boards_shrink_and_the_pixels_are_left_alone() {
        let mut doc = sheet();
        let change = one_to_one(&doc, &Blobs::new()).unwrap();
        assert!(change.drawings.is_empty());
        change.apply(&mut doc, &mut Blobs::new());
        assert_eq!((&doc["width"], &doc["height"], &doc["layers"][0]["pixelSize"]), (&json!(32), &json!(16), &json!(1)));
        let b = &doc["artboards"][1];
        assert_eq!((b["x"].as_f64(), &b["content"]["width"], &b["content"]["layers"][0]["pixelSize"]), (Some(35.0), &json!(16), &json!(1)));
        assert_eq!(doc["guides"][0]["at"].as_f64(), Some(16.0));
        assert!(one_to_one(&doc, &Blobs::new()).is_none(), "and that is that");
    }

    #[test]
    fn anything_measured_in_page_pixels_keeps_the_page_as_it_was() {
        let with = |change: fn(&mut Value)| {
            let mut d = sheet();
            change(&mut d);
            smaller_page(&d).is_none()
        };
        assert!(with(|d| d["layers"][0]["effects"] = json!([{"kind": "glow"}])));
        assert!(with(|d| d["layers"][0]["cels"][0]["offset"] = json!({"x": 16, "y": 0})));
        assert!(with(|d| d["layers"].as_array_mut().unwrap().push(json!({"id": "v", "kind": "vector"}))));
        assert!(with(|d| d["artboards"][1]["content"]["layers"][0]["pixelSize"] = json!(8)));
        assert!(with(|d| d["width"] = json!(500)));
        assert!(with(|d| d["symbols"] = json!({})));
    }

    #[test]
    fn a_mixed_drawing_keeps_its_page_and_each_big_pixel_becomes_a_square() {
        let mut blobs = Blobs::new();
        blobs.insert("k".into(), std::sync::Arc::new(vec![1, 1, 1, 255, 2, 2, 2, 255]));
        let pixel = |id: &str, cel: &str| json!({"id": id, "kind": "pixel", "pixelSize": 4, "slices": [{"id": "s", "x": 1, "y": 0, "w": 2, "h": 1, "pivot": {"x": 1, "y": 1}}], "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": cel}]});
        let block = |id: &str| json!({"id": id, "kind": "pixel", "width": 2, "height": 1, "x": 1, "pixels": {"$blob": "k"}});
        let mut doc = json!({"width": 10, "height": 8, "layers": [{"id": "v", "kind": "vector", "cels": []}, pixel("p", "a")],
            "symbols": {"y": {"id": "y", "layers": [pixel("q", "b")]}}, "drawings": {"a": block("a"), "b": block("b")}});
        one_to_one(&doc, &blobs).unwrap().apply(&mut doc, &mut blobs);
        assert_eq!((&doc["width"], &doc["layers"][1]["pixelSize"], &doc["symbols"]["y"]["layers"][0]["pixelSize"]), (&json!(10), &json!(1), &json!(1)));
        let sl = &doc["layers"][1]["slices"][0];
        assert_eq!((sl["x"].as_f64(), sl["w"].as_f64(), sl["pivot"]["y"].as_f64()), (Some(4.0), Some(8.0), Some(4.0)));
        // Two pixels from 4 to 12, cut to the 10 wide page: four of the first and two of the second.
        let a = &doc["drawings"]["a"];
        assert_eq!((&a["x"], &a["width"], &a["height"]), (&json!(4), &json!(6), &json!(4)));
        let px = crate::tl::pixels::block_of(a, &blobs).pixels.to_vec();
        assert_eq!(px.chunks(4).take(6).map(|p| p[0]).collect::<Vec<_>>(), [1, 1, 1, 1, 2, 2]);
        assert_eq!(doc["drawings"]["b"]["height"], 4);
        assert!(one_to_one(&doc, &blobs).is_none());
    }
}
