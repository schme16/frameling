//! The picture a copy leaves on the computer's clipboard, for pasting into a chat or another app (`shapesToPicture` and
//! `pixelsToPictureBytes` in the old `src/clipboard/`). Frameling's own copy, with the curves and the words, is kept apart from it.

use super::dab::session::trim_pixels;
use egui::ColorImage;
use fl_doc::shape_geom::shapes_bounds;
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::{json, Map, Value};

/// The most pixels a copied picture has on its longest side, so a huge selection doesn't fill the clipboard.
const MAX_SIDE: f64 = 4096.0;

/// Shapes drawn at twice the size they are on the page, so they stay crisp, and see-through where nothing is drawn.
pub fn shapes_picture(doc: &Value, blobs: &fl_format::blobs::Blobs, kinds: &ShapeKinds, shapes: &[Value]) -> Option<ColorImage> {
    let b = shapes_bounds(doc, kinds, shapes).filter(|b| b.w > 0.0 && b.h > 0.0)?;
    let scale = (MAX_SIDE / b.w.max(b.h)).min(2.0);
    let view = fl_render::View { width: (b.w * scale).ceil().max(1.0) as u32, height: (b.h * scale).ceil().max(1.0) as u32, transform: [scale, 0.0, 0.0, scale, -b.x * scale, -b.y * scale] };
    let opts = fl_render::RenderOptions { background: false, include_hidden: true, camera: false, ..Default::default() };
    let scene = fl_render::build_scene_blobs(&only_shapes(doc, shapes), blobs, 0.0, &opts, &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()?;
    let (w, h) = (img.width as usize, img.height as usize);
    let seen = img.rgba.len() >= w * h * 4 && img.rgba.chunks_exact(4).any(|p| p[3] != 0);
    seen.then(|| ColorImage::from_rgba_unmultiplied([w, h], &img.rgba[..w * h * 4]))
}

/// The document with one layer holding just these shapes. The other drawings only come along when there are symbols, which are made of them.
fn only_shapes(doc: &Value, shapes: &[Value]) -> Value {
    let mut out = Map::new();
    for (k, v) in doc.as_object().into_iter().flatten() {
        if !matches!(k.as_str(), "layers" | "drawings" | "folders" | "artboards" | "camera" | "background" | "clips" | "markers" | "editing" | "inOut") {
            out.insert(k.clone(), v.clone());
        }
    }
    let symbols = doc.get("symbols").is_some_and(|s| s.as_object().is_some_and(|o| !o.is_empty()) || s.as_array().is_some_and(|a| !a.is_empty()));
    let mut drawings = if symbols { doc.get("drawings").and_then(Value::as_object).cloned().unwrap_or_default() } else { Map::new() };
    drawings.insert("copy-out".into(), json!({"id": "copy-out", "kind": "vector", "shapes": shapes}));
    out.insert("drawings".into(), Value::Object(drawings));
    out.insert("background".into(), Value::Null);
    out.insert("layers".into(), json!([{"id": "copy-out-layer", "name": "Copy", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "copy-out-cel", "start": 0, "length": 1, "drawingId": "copy-out"}]}]));
    Value::Object(out)
}

/// Pixels trimmed to the painted part, each art pixel as big as it is on the page.
pub fn pixels_picture(pixels: Vec<u8>, w: usize, h: usize, pixel_size: f64) -> Option<ColorImage> {
    let t = trim_pixels(pixels, w, h, 0, 0);
    if t.width == 0 || t.height == 0 {
        return None;
    }
    let most = (MAX_SIDE as usize / t.width.max(t.height)).max(1);
    let k = (pixel_size.round().max(1.0) as usize).min(most);
    let small = ColorImage::from_rgba_unmultiplied([t.width, t.height], &t.pixels);
    let mut big = Vec::with_capacity(small.pixels.len() * k * k);
    for row in small.pixels.chunks_exact(t.width) {
        let wide: Vec<_> = row.iter().flat_map(|p| std::iter::repeat_n(*p, k)).collect();
        for _ in 0..k {
            big.extend_from_slice(&wide);
        }
    }
    Some(ColorImage::new([t.width * k, t.height * k], big))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64) -> Value {
        json!({"id": "r", "type": "path", "paths": [{"points": [{"x": x, "y": y}, {"x": x + 30.0, "y": y}, {"x": x + 30.0, "y": y + 20.0}, {"x": x, "y": y + 20.0}], "closed": true}], "fill": "#ff0000", "stroke": null, "opacity": 1})
    }

    #[test]
    fn pixels_come_out_the_size_they_are_on_the_page_and_only_the_painted_part() {
        let mut px = vec![0u8; 8 * 8 * 4];
        for x in [2usize, 3] {
            px[(5 * 8 + x) * 4..(5 * 8 + x) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
        let img = pixels_picture(px, 8, 8, 4.0).expect("a picture");
        assert_eq!(img.size, [8, 4]);
        assert!(img.pixels.iter().all(|p| *p == egui::Color32::from_rgb(255, 0, 0)));
        assert!(pixels_picture(vec![0; 64], 4, 4, 1.0).is_none(), "nothing painted, nothing to copy");
    }

    #[test]
    fn shapes_come_out_at_twice_the_page_size_even_off_the_page() {
        let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 1, "background": "#ffffff", "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []});
        for at in [(5.0, 5.0), (-100.0, 200.0)] {
            let img = shapes_picture(&doc, &Default::default(), &super::super::kinds::kinds(), &[rect(at.0, at.1)]).expect("a picture");
            assert_eq!(img.size, [60, 40], "{at:?}");
            assert_eq!(img.pixels[20 * 60 + 30], egui::Color32::from_rgb(255, 0, 0), "{at:?}");
        }
        // Two with a gap between them: the gap is see-through, not the page's white.
        let mut b = rect(105.0, 5.0);
        b["id"] = json!("r2");
        let img = shapes_picture(&doc, &Default::default(), &super::super::kinds::kinds(), &[rect(5.0, 5.0), b]).expect("a picture");
        assert_eq!(img.pixels[20 * img.size[0] + img.size[0] / 2].a(), 0);
    }
}
