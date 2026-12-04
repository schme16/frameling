//! A symbol's small picture (`SymbolThumb` in `LibraryPanel.tsx`): its first frame, fitted in a square with the same padding for every
//! symbol, drawn the way the Drawings panel draws its pictures.

use egui::ColorImage;
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::{json, Value};

/// How big a picture is, in points, and the room left round the drawing.
pub const SIDE: f64 = 44.0;
const PAD: f64 = 3.0;

/// A one-frame document that shows symbol `id` fitted in a `SIDE` square, or None when the symbol is missing or has nothing to draw.
/// `base` is the real document, whose symbols and drawings it borrows.
pub fn thumb_doc(base: &Value, kinds: &ShapeKinds, id: &str) -> Option<Value> {
    let def = base.get("symbols")?.get(id)?;
    let b = fl_doc::shape_geom::symbol_bounds(base, kinds, id).filter(|b| b.w > 0.0 && b.h > 0.0)?;
    let k = ((SIDE - PAD * 2.0) / b.w).min((SIDE - PAD * 2.0) / b.h);
    let (ox, oy) = fl_doc::symbols::origin_of(def);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let mut inst = fl_doc::symbols::new_instance(id, (SIDE / 2.0 - (cx - ox) * k, SIDE / 2.0 - (cy - oy) * k));
    inst["transform"]["scaleX"] = fl_doc::jv::num(k);
    inst["transform"]["scaleY"] = fl_doc::jv::num(k);
    inst["play"] = json!("single");
    let mut doc = json!({
        "format": "frameling", "version": 5, "id": "library-thumb", "name": "thumb", "width": SIDE, "height": SIDE, "fps": 12, "length": 1, "background": null,
        "layers": [{"id": "t", "name": "t", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "tc", "start": 0, "length": 1, "drawingId": "t-d"}]}],
        "clips": [], "markers": [], "swatches": [],
    });
    doc["drawings"] = base.get("drawings").cloned().unwrap_or_else(|| json!({}));
    doc["drawings"]["t-d"] = json!({"id": "t-d", "kind": "vector", "shapes": [inst]});
    doc["symbols"] = base.get("symbols").cloned().unwrap_or_else(|| json!({}));
    Some(doc)
}

/// The picture of a one-frame document made by [`thumb_doc`], `ppp` pixels to the point.
pub fn render(doc: &Value, blobs: &fl_format::load::Blobs, ppp: f32) -> Option<ColorImage> {
    let px = (SIDE as f32 * ppp).round().max(1.0) as u32;
    let view = fl_render::View::export(SIDE, SIDE, px as f64 / SIDE);
    let view = fl_render::View { width: px, height: px, ..view };
    let scene = fl_render::build_scene_blobs(doc, blobs, 0.0, &fl_render::RenderOptions::default(), &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
    Some(ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(w: f64, h: f64) -> Value {
        let rect = json!({"id": "r", "type": "path", "paths": [{"closed": true, "points": [{"x": 10.0, "y": 20.0}, {"x": 10.0 + w, "y": 20.0}, {"x": 10.0 + w, "y": 20.0 + h}, {"x": 10.0, "y": 20.0 + h}]}], "fill": "#ff0000", "stroke": null, "opacity": 1});
        json!({
            "format": "frameling", "version": 5, "id": "d", "name": "t", "width": 400, "height": 300, "fps": 12, "length": 1, "background": "#ffffff",
            "layers": [], "drawings": {"sd": {"id": "sd", "kind": "vector", "shapes": [rect]}},
            "symbols": {"a": {"id": "a", "name": "A", "length": 1, "origin": {"x": 0, "y": 0}, "layers": [{"id": "sl", "name": "s", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "sc", "start": 0, "length": 1, "drawingId": "sd"}]}]}},
            "clips": [], "markers": [], "swatches": []
        })
    }

    fn red_box(img: &ColorImage) -> (usize, usize, usize, usize) {
        let [w, h] = img.size;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for y in 0..h {
            for x in 0..w {
                let p = img.pixels[y * w + x];
                if p.r() > 200 && p.g() < 60 && p.a() > 200 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        (x0, y0, x1, y1)
    }

    #[test]
    fn a_wide_and_a_tall_symbol_both_fill_the_square_with_the_same_padding_and_sit_in_the_middle() {
        let kinds = crate::app::draw::kinds::kinds();
        for (w, h) in [(200.0, 50.0), (50.0, 200.0), (80.0, 80.0)] {
            let b = base(w, h);
            let doc = thumb_doc(&b, &kinds, "a").expect("a symbol with a drawing");
            let img = render(&doc, &Default::default(), 1.0).expect("it draws");
            let (x0, y0, x1, y1) = red_box(&img);
            let (bw, bh) = ((x1 - x0 + 1) as f64, (y1 - y0 + 1) as f64);
            assert!(bw.max(bh) >= 37.0 && bw.max(bh) <= 39.0, "the long side is the square less 3 each side: {bw} x {bh}");
            assert!(((x0 + x1) as f64 / 2.0 - 21.5).abs() <= 1.0 && ((y0 + y1) as f64 / 2.0 - 21.5).abs() <= 1.0, "centred: {x0}..{x1}, {y0}..{y1}");
        }
    }

    #[test]
    fn a_symbol_with_nothing_in_it_has_no_picture() {
        let kinds = crate::app::draw::kinds::kinds();
        let mut b = base(10.0, 10.0);
        b["drawings"]["sd"]["shapes"] = json!([]);
        assert!(thumb_doc(&b, &kinds, "a").is_none());
        assert!(thumb_doc(&b, &kinds, "missing").is_none());
    }
}
