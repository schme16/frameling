//! The two little pictures each brush gets in the window that lists a file's brushes: its tip as one dab, and a stroke across the row
//! (`src/dab/sample.ts`, `src/brushes/PixelSample.tsx`). Drawn by the real dab engine at the brush's own pixel size, so a scatter brush
//! shows its scatter and a pixel brush looks like pixels.

use egui::{Color32, ColorImage, vec2};
use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Stroke,
    Dab,
}

/// The brush that draws a sample, with its size scaled down to fit a box `h` tall.
fn sample_brush(dab: &Value, h: usize, w: usize) -> DabBrush {
    let mut b = DabBrush::clean(dab);
    let k = 1f64.min((h as f64 * 0.8) / 1f64.max(b.size));
    // A fade is measured in pixels of line, and the sample is a short one: it runs out over most of it.
    b.size = 1f64.max(fl_dab::js_round(b.size * k));
    b.fade_length = b.fade_length.min(w as f64 * 0.85);
    b
}

/// The points of the long sample: a slow wave across the box with room at each end.
fn wave(w: usize, h: usize) -> Vec<Pt> {
    let pad = 14f64.min(w as f64 * 0.06);
    (0..49)
        .map(|i| {
            let t = i as f64 / 48.0;
            Pt { x: pad + t * (w as f64 - pad * 2.0), y: h as f64 / 2.0 + (t * std::f64::consts::TAU).sin() * h as f64 * 0.2 }
        })
        .collect()
}

/// A picture, `w` by `h`, of the brush's stroke or dab in `ink`. Nothing is drawn where the brush leaves the box empty.
pub fn render(dab: &Value, kind: Kind, w: usize, h: usize, ink: [u8; 3]) -> ColorImage {
    let brush = sample_brush(dab, h, w);
    let mut p = DabParams::new(brush.clone(), [ink[0], ink[1], ink[2], 255], crate::app::draw::dab::edge_for(brush.aliased));
    // The back colour for a brush that mixes: the ink, a good way toward white.
    p.back = Some([ink[0] as f64 + (255.0 - ink[0] as f64) * 0.65, ink[1] as f64 + (255.0 - ink[1] as f64) * 0.65, ink[2] as f64 + (255.0 - ink[2] as f64) * 0.65, 255.0]);
    p.seed = Some(7.0);
    let mut stroke = DabStroke::new(BufferSurface::new(vec![0; w * h * 4], w, h), p);
    let flow = brush.flow;
    let at = |pressure: f64| Sense { pressure: Some(pressure), speed: Some(0.4), ..Sense::default() };
    match kind {
        Kind::Dab if brush.wet > 0.0 => {
            // A wet brush shows nothing in one dab (it has met no paint yet): its dab is a short pull across the middle.
            let reach = brush.size.min(w as f64 / 3.0);
            for k in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                stroke.move_to(Pt { x: w as f64 / 2.0 + k * reach, y: h as f64 / 2.0 }, brush.size, flow, &at(1.0));
            }
        }
        Kind::Dab => stroke.move_to(Pt { x: w as f64 / 2.0, y: h as f64 / 2.0 }, brush.size, flow, &at(1.0)),
        Kind::Stroke => {
            // A pretend pen: pressure swells and eases off over the stroke, and the hand moves at a medium speed.
            let pts = wave(w, h);
            let n = pts.len();
            for (i, pt) in pts.into_iter().enumerate() {
                stroke.move_to(pt, brush.size, flow, &at(0.2 + 0.8 * ((i as f64 / (n - 1) as f64) * std::f64::consts::PI).sin()));
            }
        }
    }
    stroke.finish();
    let px = stroke.into_surface().pixels;
    ColorImage { size: [w, h], source_size: vec2(w as f32, h as f32), pixels: px.chunks_exact(4).map(|c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])).collect() }
}
