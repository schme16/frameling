//! The sample squiggle under the brush and pencil options (`BrushPreview` in `BrushOptions.tsx`): the line drawn as a hand would, an S that swells
//! in the middle like a real pen stroke, by the same renderer a line on the page goes through, so the brush's tip, tapers, caps and paper all show. Your drawing colour when it shows up against
//! the panel, otherwise the theme's own ink (near black on near black is no preview).

use crate::app::controls::Skin;
use crate::app::shell::contrast::contrast;
use crate::app::brushes::samples;
use egui::{pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_format::types::BrushSettings;
use fl_doc::colour::{parse_hex, solid_of};

pub const HEIGHT: f32 = crate::app::brushes::picker::PREVIEW_H;

/// The ink for a colour: itself when it reads against the box (3 to 1), else the text colour.
fn ink_for(colour: &str, back: Color32, text: Color32) -> Color32 {
    let Some([r, g, b, _]) = parse_hex(&solid_of(colour)) else { return text };
    let c = Color32::from_rgb(r, g, b);
    if contrast(c, back) >= 3.0 { c } else { text }
}

/// The colour the sample is drawn in, as the renderer takes it.
pub fn ink_of(colour: &str, back: Color32, text: Color32) -> [u8; 3] {
    let c = ink_for(colour, back, text);
    [c.r(), c.g(), c.b()]
}

/// The picture of the brush's sample line, kept from last time while nothing about it changed. `sheet` is the paper the page is on, for a stick that catches on it.
pub fn picture(ui: &Ui, cache: &mut samples::Cache, brush: &BrushSettings, ink: [u8; 3], sheet: fl_dab::paper::PaperKind, w: f32) -> egui::TextureId {
    let ppp = ui.ctx().pixels_per_point();
    let spec = serde_json::to_value(brush).unwrap_or(serde_json::Value::Null);
    // The box in whole device pixels, so the key doesn't change with every fraction of a point.
    let (pw, ph) = ((w * ppp).round().max(1.0) as u32, (HEIGHT * ppp).round() as u32);
    let key = samples::key_of("preview", &spec, pw, ph, ink, &format!("{sheet:?}"));
    cache.texture(ui.ctx(), key, || samples::vector_preview(&spec, w as f64, HEIGHT as f64, ppp as f64, ink, sheet), false)
}

/// Draws the sample line into `r`, which is as tall as the box (`HEIGHT`), on whatever is behind it.
pub fn paint(ui: &Ui, s: Skin, r: egui::Rect, brush: &BrushSettings, colour: &str, cache: &mut samples::Cache, sheet: fl_dab::paper::PaperKind) {
    let ink = ink_of(colour, s.pal.panel_2, s.pal.text);
    let id = picture(ui, cache, brush, ink, sheet, r.width());
    ui.painter().with_clip_rect(r.shrink(1.0)).image(id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// The sample line under the Pencil options: the brush as it is set, drawn the way the page would draw it (a chalk line grainy, a stamp in its
/// shapes, tapers and caps as chosen), in the drawing colour when it reads against the box.
pub fn show(ui: &mut Ui, s: Skin, brush: &BrushSettings, colour: &str, cache: &mut samples::Cache, sheet: fl_dab::paper::PaperKind) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, HEIGHT), Sense::hover());
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let p = ui.painter().clone();
    p.rect_filled(r, rad, s.pal.panel_2);
    p.rect_stroke(r, rad, Stroke::new(1.0, s.pal.line_soft), StrokeKind::Inside);
    if !ui.is_rect_visible(r) {
        return;
    }
    paint(ui, s, r, brush, colour, cache, sheet);
}
