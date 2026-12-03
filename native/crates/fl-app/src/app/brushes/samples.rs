//! The little pictures in the brush picker (`src/brushes/thumbs.ts`, `Stroke.tsx`, `pixelPreview.ts`): a long sample stroke drawn with a brush's own
//! settings, so its size, pressure, pointy ends and tip show. A vector brush is drawn by the one renderer, the way a line on the page is, so
//! chalk shows grain, watercolour a wash and a stamp its shapes. A pixel brush is drawn by the dab engine as the pixels it makes. A picture
//! is kept once drawn, and only the rows on screen are ever drawn, so a long list costs nothing until it is seen.

use egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

/// Which stick the paper tooth streaks come from in every picture, so a brush's picture never changes between draws.
pub const PREVIEW_SEED: f64 = 7.0;

/// Most pictures kept. A hundred rows at two sizes and both themes fit with room to spare.
const KEPT: usize = 600;

#[derive(Default)]
pub struct Cache {
    map: HashMap<u64, TextureHandle>,
    order: VecDeque<u64>,
}

impl Cache {
    /// The picture for `key`: kept from last time, or made now.
    pub fn texture(&mut self, ctx: &Context, key: u64, make: impl FnOnce() -> ColorImage, nearest: bool) -> TextureId {
        if let Some(t) = self.map.get(&key) {
            return t.id();
        }
        let opts = if nearest { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
        let t = ctx.load_texture(format!("brush-sample-{key:x}"), make(), opts);
        let id = t.id();
        self.map.insert(key, t);
        self.order.push_back(key);
        while self.order.len() > KEPT {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        id
    }
}

/// What makes two pictures the same: the brush's looks, the box, the ink colour and the paper.
pub fn key_of(kind: &str, brush: &Value, w: u32, h: u32, ink: [u8; 3], paper: &str) -> u64 {
    let mut s = std::collections::hash_map::DefaultHasher::new();
    kind.hash(&mut s);
    brush.to_string().hash(&mut s);
    (w, h, ink, paper).hash(&mut s);
    s.finish()
}

/// The same for a brush that is not changing: by its id and the list's version, so no brush is turned into text every frame.
pub fn key_for_id(kind: &str, id: &str, version: u64, w: u32, h: u32, ink: [u8; 3], paper: &str) -> u64 {
    let mut s = std::collections::hash_map::DefaultHasher::new();
    ("id", kind, id, version, w, h, ink, paper).hash(&mut s);
    s.finish()
}

/// The points of the long sample: one slow wave with a swell in the middle, as wide as the box.
pub fn sample_points(w: f64, h: f64) -> Vec<(f64, f64, f64)> {
    let pad = 14f64.min(w * 0.06);
    (0..=48)
        .map(|i| {
            let t = i as f64 / 48.0;
            (pad + t * (w - pad * 2.0), h / 2.0 + (t * std::f64::consts::PI * 2.0).sin() * h * 0.2, 0.25 + 0.6 * (t * std::f64::consts::PI).sin())
        })
        .collect()
}

/// The size the long sample is drawn at: the brush's own, scaled down to fit the row and capped so a fat brush stays inside.
pub fn sample_size(size: f64, h: f64) -> f64 {
    (size * 0.6).min(h * 0.66).max(1.2)
}

fn hex(ink: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", ink[0], ink[1], ink[2])
}

/// A vector brush drawn as a long sample stroke through the renderer, on a see-through box `w` by `h` pixels.
#[allow(dead_code)]
pub fn vector_stroke(brush: &Value, w: u32, h: u32, ink: [u8; 3], sheet: fl_dab::paper::PaperKind) -> ColorImage {
    vector_stroke_at(brush, w, h, 1.0, ink, sheet)
}

/// The same for a box that is `w` by `h` pixels on a screen with `ppp` pixels to the point: the stroke is worked out in points and drawn at the
/// screen's own density, so it is as thick and as sharp as the same brush on the page.
pub fn vector_stroke_at(brush: &Value, w: u32, h: u32, ppp: f64, ink: [u8; 3], sheet: fl_dab::paper::PaperKind) -> ColorImage {
    let ppp = ppp.max(0.5);
    let (fw, fh) = (w as f64 / ppp, h as f64 / ppp);
    let mut used = brush.clone();
    let size = brush["size"].as_f64().unwrap_or(8.0);
    used["size"] = json!(sample_size(size, fh));
    used["taperStart"] = json!(brush["taperStart"].as_f64().unwrap_or(0.0) * 0.5);
    used["taperEnd"] = json!(brush["taperEnd"].as_f64().unwrap_or(0.0) * 0.5);
    let img = vector_line(used, &sample_points(fw, fh), (fw, fh), ppp, ink, sheet);
    fit_to(img, w, h)
}

/// A picture made to exactly `w` by `h` pixels (a half pixel of rounding either way is dropped or filled with nothing), so it lands on the
/// screen's pixels one to one.
fn fit_to(img: ColorImage, w: u32, h: u32) -> ColorImage {
    let (w, h) = (w.max(1) as usize, h.max(1) as usize);
    if img.size == [w, h] {
        return img;
    }
    let mut out = ColorImage::filled([w, h], Color32::TRANSPARENT);
    for y in 0..h.min(img.size[1]) {
        for x in 0..w.min(img.size[0]) {
            out.pixels[y * w + x] = img.pixels[y * img.size[0] + x];
        }
    }
    out
}

/// The points of the Brush options' preview (`BrushPreview`): an S that swells in the middle like a real pen stroke, 14 in from each side.
pub fn preview_points(w: f64, h: f64) -> Vec<(f64, f64, f64)> {
    (0..=60)
        .map(|i| {
            let t = i as f64 / 60.0;
            (14.0 + t * (w - 28.0), h / 2.0 + (t * std::f64::consts::TAU).sin() * h * 0.28, 0.25 + 0.6 * (t * std::f64::consts::PI).sin())
        })
        .collect()
}

/// The Brush options' preview: the brush exactly as set (its tip, tapers, caps and the paper it catches on), drawn through the renderer the way a line on the
/// page is, in a box `w` by `h` points at `ppp` pixels to the point. Kept inside the box however big the brush gets.
pub fn vector_preview(brush: &Value, w: f64, h: f64, ppp: f64, ink: [u8; 3], sheet: fl_dab::paper::PaperKind) -> ColorImage {
    let mut used = brush.clone();
    used["size"] = json!(brush["size"].as_f64().unwrap_or(8.0).min(h * 0.8));
    vector_line(used, &preview_points(w, h), (w, h), ppp, ink, sheet)
}

/// A stroke of `brush` through `points` on a see-through page `page` points across, drawn at `scale` pixels to the point.
fn vector_line(mut used: Value, points: &[(f64, f64, f64)], page: (f64, f64), scale: f64, ink: [u8; 3], sheet: fl_dab::paper::PaperKind) -> ColorImage {
    let (fw, fh) = page;
    let typed: Option<fl_format::types::BrushSettings> = serde_json::from_value(used.clone()).ok();
    if let Some(b) = &typed {
        if b.tip.as_ref().is_some_and(|t| fl_geom::tip::uses_seed(&t.kind)) {
            used = serde_json::to_value(fl_geom::tip::brush_for_line(b, PREVIEW_SEED)).unwrap_or(used);
        }
    }
    let points: Vec<Value> = points.iter().map(|(x, y, p)| json!({"x": x, "y": y, "p": p})).collect();
    let mut shape = json!({"id": "sample", "type": "stroke", "points": points, "brush": used, "color": hex(ink), "opacity": 1});
    if let Some(b) = typed.as_ref().filter(|b| fl_geom::tip::is_dry(b)) {
        if let Some(t) = b.tip.as_ref() {
            let medium = fl_media::dry::medium_of(t.dry.as_ref().map(|d| d.as_str()).unwrap_or("")).unwrap_or(fl_media::dry::MEDIA[0]);
            let paper = t.paper.as_ref().and_then(|p| fl_dab::paper::PaperKind::parse(Some(&json!(p.as_str())))).unwrap_or(sheet);
            let values = fl_media::tooth::tooth_values(&medium, (t.grain.unwrap_or(1.0) * fl_geom::tip::grain_follow(b.size, t.grain_at)).clamp(0.25, 8.0), PREVIEW_SEED, t.streak, paper);
            shape["effects"] = json!([{"id": "fx_sample", "kind": "tooth", "values": values}]);
        }
    }
    let mut doc = fl_doc::new_doc::new_doc(&fl_doc::new_doc::NewDoc { width: Some(fw), height: Some(fh), background: Some(None), animated: Some(false), ..Default::default() });
    doc["layers"][0]["cels"] = json!([{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]);
    doc["drawings"] = json!({"d1": {"id": "d1", "kind": "vector", "shapes": [shape]}});
    let view = fl_render::View::export(fw, fh, scale);
    let (w, h) = (view.width, view.height);
    let scene = fl_render::build_scene(&doc, 0.0, &fl_render::RenderOptions::default(), &view);
    match fl_render::render_cpu(&scene, fl_render::CpuOptions::default()) {
        Ok(img) => ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.rgba),
        Err(_) => ColorImage::filled([w as usize, h as usize], Color32::TRANSPARENT),
    }
}

/// A pixel brush (a dab brush) drawn as a long sample stroke on a box `w` by `h` pixels, as the pixels it makes.
pub fn dab_stroke(brush: &Value, w: u32, h: u32, ink: [u8; 3]) -> ColorImage {
    dab_stroke_at(brush, w, h, 1.0, ink)
}

/// The same on a screen with `ppp` pixels to the point: the brush is as many points across as it says, so it is as many pixels across as the
/// screen has, and its edge is the smooth one the canvas draws (a sample is a picture of the brush, not a pixel-art stamp).
pub fn dab_stroke_at(brush: &Value, w: u32, h: u32, ppp: f64, ink: [u8; 3]) -> ColorImage {
    use fl_dab::spec::DabBrush;
    use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
    let (uw, uh) = (w.max(1) as usize, h.max(1) as usize);
    let mut b = DabBrush::clean(brush);
    b.aliased = false;
    let mut p = DabParams::new(b.clone(), [ink[0], ink[1], ink[2], 255], crate::app::draw::dab::edge_for(false));
    p.back = None;
    let mut stroke = DabStroke::new(BufferSurface::new(vec![0; uw * uh * 4], uw, uh), p);
    let mut meter = fl_dab::sense::SpeedMeter::new();
    let size = (b.size * ppp.max(0.5)).clamp(1.0, (uh as f64 * 0.66).max(2.0));
    for (i, (x, y, pressure)) in sample_points(uw as f64, uh as f64).into_iter().enumerate() {
        let fields = fl_dab::sense::PenFields { has_pressure: true, pressure, tilt_x: None, tilt_y: None, twist: None };
        let sense = fl_dab::sense::sense_of(&fields, meter.push(x, y, i as f64 * 8.0));
        stroke.move_to(fl_dab::path::Pt { x, y }, size, b.flow, &sense);
    }
    stroke.finish();
    let px = stroke.into_surface().pixels;
    let rgba: Vec<Color32> = px.chunks_exact(4).map(|c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])).collect();
    ColorImage { size: [uw, uh], source_size: egui::vec2(uw as f32, uh as f32), pixels: rgba }
}

/// A sample for a pixel brush spec: a dab brush by the dab engine, and soft paint or a stick as the line a vector brush of the same look draws.
#[allow(dead_code)]
pub fn pixel_stroke(spec: &Value, w: u32, h: u32, ink: [u8; 3], sheet: fl_dab::paper::PaperKind) -> ColorImage {
    pixel_stroke_at(spec, w, h, 1.0, ink, sheet)
}

/// The same at the screen's density (`ppp` pixels to the point).
pub fn pixel_stroke_at(spec: &Value, w: u32, h: u32, ppp: f64, ink: [u8; 3], sheet: fl_dab::paper::PaperKind) -> ColorImage {
    if spec["kind"] == "dab" {
        return dab_stroke_at(&spec["dab"], w, h, ppp, ink);
    }
    vector_stroke_at(&super::translate::to_vector(spec), w, h, ppp, ink, sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_stroke_is_drawn_for_both_kinds_and_for_a_stamp() {
        let ink = [20, 20, 20];
        let plain = serde_json::to_value(fl_doc::store::default_brush()).unwrap();
        let img = vector_stroke(&plain, 160, 30, ink, fl_dab::paper::PaperKind::Fine);
        assert!(img.pixels.iter().any(|p| p.a() > 0), "the vector line shows");
        let stamp = serde_json::json!({"size": 10, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "stamp", "shape": "star", "spacing": 1.5}});
        assert!(vector_stroke(&stamp, 160, 30, ink, fl_dab::paper::PaperKind::Fine).pixels.iter().any(|p| p.a() > 0), "the stamps show");
        let dab = &crate::app::draw::dab::starters::all().default_dab;
        assert!(dab_stroke(dab, 120, 24, ink).pixels.iter().any(|p| p.a() > 0), "the pixel line shows");
        let spec = super::super::translate::to_pixel(&stamp);
        assert!(pixel_stroke(&spec, 120, 24, ink, fl_dab::paper::PaperKind::Fine).pixels.iter().any(|p| p.a() > 0), "a vector stamp on pixels shows");
    }

    /// The chalk starter, as the Brush options hold it.
    fn chalk() -> Value {
        let v: Value = serde_json::from_str(include_str!("../../../../../goldens/commands2/starters.json")).expect("the starters read");
        v["starters"].as_array().unwrap().iter().find(|s| s["name"] == "Soft pastel").expect("soft pastel is a starter")["brush"].clone()
    }

    fn covered(img: &ColorImage) -> usize {
        img.pixels.iter().filter(|p| p.a() > 200).count()
    }

    #[test]
    fn the_brush_options_preview_shows_the_tip_not_a_plain_line() {
        let ink = [20, 20, 20];
        let chalk = chalk();
        let mut plain = chalk.clone();
        plain.as_object_mut().unwrap().remove("tip");
        let (w, h) = (240.0, 64.0);
        let a = vector_preview(&chalk, w, h, 1.0, ink, fl_dab::paper::PaperKind::Fine);
        let b = vector_preview(&plain, w, h, 1.0, ink, fl_dab::paper::PaperKind::Fine);
        assert_eq!(a.size, [240, 64]);
        assert!(covered(&a) > 0 && covered(&b) > 0);
        // Chalk catches on the paper: it leaves gaps a plain line of the same size does not.
        assert!(covered(&a) < covered(&b) * 9 / 10, "chalk {} plain {}", covered(&a), covered(&b));
        assert_ne!(a.pixels, b.pixels);
    }

    #[test]
    fn the_preview_stays_in_its_box_and_follows_the_size_and_the_pixel_density() {
        let ink = [20, 20, 20];
        let mut fat = serde_json::to_value(fl_doc::store::default_brush()).unwrap();
        fat["size"] = serde_json::json!(400);
        let img = vector_preview(&fat, 240.0, 64.0, 2.0, ink, fl_dab::paper::PaperKind::Fine);
        // Twice the pixels for the same box, and a fat brush is held to four fifths of the box's height.
        assert_eq!(img.size, [480, 128]);
        let rows: Vec<usize> = (0..128).filter(|y| (0..480).any(|x| img.pixels[y * 480 + x].a() > 0)).collect();
        assert!(!rows.is_empty() && rows.len() <= 128);
        let mut thin = fat.clone();
        thin["size"] = serde_json::json!(4);
        assert!(covered(&vector_preview(&thin, 240.0, 64.0, 1.0, ink, fl_dab::paper::PaperKind::Fine)) < covered(&vector_preview(&fat, 240.0, 64.0, 1.0, ink, fl_dab::paper::PaperKind::Fine)));
    }
}
