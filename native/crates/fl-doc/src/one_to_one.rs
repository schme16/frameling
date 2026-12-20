//! Pixel art made before every starter was 1:1 has each art pixel stand for several page pixels, so a tool's size (which counts page
//! pixels) came out smaller than it said. Such a drawing is put at 1:1 as it opens: the page and its boards get smaller and the pixels
//! themselves are left alone. Only plain pixel art is changed. With vector layers, effects, symbols or tiles in it, or with layers whose
//! pixels are not all one size, the drawing stays as it was, since those are measured in page pixels.

use crate::jv::{f, list, s};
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

/// What changes to put a drawing at 1:1: the top-level parts and their new values. None when it is 1:1 already, or is not plain pixel art.
pub fn one_to_one(doc: &Value) -> Option<Vec<(&'static str, Value)>> {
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
        for (k, v) in one_to_one(&doc).unwrap() {
            assert_ne!(k, "drawings");
            doc[k] = v;
        }
        assert_eq!((&doc["width"], &doc["height"], &doc["layers"][0]["pixelSize"]), (&json!(32), &json!(16), &json!(1)));
        let b = &doc["artboards"][1];
        assert_eq!((b["x"].as_f64(), &b["content"]["width"], &b["content"]["layers"][0]["pixelSize"]), (Some(35.0), &json!(16), &json!(1)));
        assert_eq!(doc["guides"][0]["at"].as_f64(), Some(16.0));
        assert!(one_to_one(&doc).is_none(), "and that is that");
    }

    #[test]
    fn anything_measured_in_page_pixels_keeps_the_drawing_as_it_was() {
        let with = |change: fn(&mut Value)| {
            let mut d = sheet();
            change(&mut d);
            one_to_one(&d).is_none()
        };
        assert!(with(|d| d["layers"][0]["effects"] = json!([{"kind": "glow"}])));
        assert!(with(|d| d["layers"][0]["cels"][0]["offset"] = json!({"x": 16, "y": 0})));
        assert!(with(|d| d["layers"].as_array_mut().unwrap().push(json!({"id": "v", "kind": "vector"}))));
        assert!(with(|d| d["artboards"][1]["content"]["layers"][0]["pixelSize"] = json!(8)));
        assert!(with(|d| d["width"] = json!(500)));
        assert!(with(|d| d["symbols"] = json!({})));
    }
}
