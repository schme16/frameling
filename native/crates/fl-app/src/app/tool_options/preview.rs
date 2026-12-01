//! The sample squiggle under the brush and pencil options (`BrushPreview` in `BrushOptions.tsx`): the line drawn as a hand would, an S that swells
//! in the middle like a real pen stroke, with the brush's size and how much pressure thins it. Your drawing colour when it shows up against
//! the panel, otherwise the theme's own ink (near black on near black is no preview).

use crate::app::controls::Skin;
use crate::app::shell::contrast::contrast;
use crate::app::shell::widgets::with_alpha;
use egui::{pos2, vec2, Color32, CornerRadius, Sense, Stroke, StrokeKind, Ui};
use fl_doc::colour::{parse_hex, solid_of};

const HEIGHT: f32 = 64.0;
const POINTS: usize = 40;

/// The ink for a colour: itself when it reads against the box (3 to 1), else the text colour.
fn ink_for(colour: &str, back: Color32, text: Color32) -> Color32 {
    let Some([r, g, b, _]) = parse_hex(&solid_of(colour)) else { return text };
    let c = Color32::from_rgb(r, g, b);
    if contrast(c, back) >= 3.0 { c } else { text }
}

pub fn show(ui: &mut Ui, s: Skin, size: f64, thinning: f64, colour: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, HEIGHT), Sense::hover());
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let p = ui.painter().clone();
    p.rect_filled(r, rad, s.pal.panel_2);
    p.rect_stroke(r, rad, Stroke::new(1.0, s.pal.line_soft), StrokeKind::Inside);
    let ink = ink_for(colour, s.pal.panel_2, s.pal.text);
    // Keep the preview inside its box however big the brush gets.
    let size = (size as f32).min(HEIGHT * 0.8).max(1.0);
    let clip = p.with_clip_rect(r.shrink(1.0));
    let pts: Vec<(egui::Pos2, f32)> = (0..=POINTS)
        .map(|i| {
            let t = i as f32 / POINTS as f32;
            let pressure = 0.25 + 0.6 * (t * std::f32::consts::PI).sin();
            (pos2(r.left() + 14.0 + t * (w - 28.0), r.center().y + (t * std::f32::consts::TAU).sin() * HEIGHT * 0.28), pressure)
        })
        .collect();
    let thin = thinning.clamp(0.0, 1.0) as f32;
    for pair in pts.windows(2) {
        let ((a, pa), (b, pb)) = (pair[0], pair[1]);
        let steps = ((b - a).length() / (size * 0.25).max(0.75)).ceil().max(1.0) as usize;
        for k in 0..=steps {
            let f = k as f32 / steps as f32;
            let at = a + (b - a) * f;
            let pr = pa + (pb - pa) * f;
            let width = size * (1.0 - thin * (1.0 - pr)).max(0.15);
            clip.circle_filled(at, width / 2.0, with_alpha(ink, 1.0));
        }
    }
    let _ = vec2(0.0, 0.0);
}
