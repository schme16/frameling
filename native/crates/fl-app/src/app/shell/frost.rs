//! The blur behind the command palette and the question sheet (`.ui-backdrop` has `backdrop-filter: blur(3px)`).
//!
//! egui can't read what it has already drawn, so the blur is made from a picture of the window: the frame the dialog opens on is
//! kept back for one pass (the dialog isn't drawn yet), the window is photographed, the photo is blurred on the CPU and shown full
//! screen behind the dim wash. When the dialogs close the photo goes. If no photo comes (some setups can't take one) the dim wash
//! shows alone, as it did before.

use egui::{ColorImage, Context, Id, Rect, TextureHandle, TextureOptions};
use std::sync::{Arc, Mutex};

/// CSS `blur(3px)` is a Gaussian with this spread, in points.
pub const SIGMA: f32 = 3.0;
/// How long to wait for the photo before giving up on the blur for now, in seconds.
const PATIENCE: f64 = 0.4;

#[derive(Default)]
pub struct Frost {
    slot: Arc<Mutex<Option<Arc<ColorImage>>>>,
    asked_at: Option<f64>,
    tex: Option<TextureHandle>,
    gave_up: bool,
    /// A window is there to photograph (the app turns this on; a test with no window leaves it off and the dialogs show at once).
    pub enabled: bool,
}

/// What the frame should do about the dialogs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// Nothing is open.
    Closed,
    /// A dialog was just asked for: keep it back this pass, a photo of the window is on its way.
    Waiting,
    /// Draw the dialog, with the blur if there is one.
    Show,
}

fn key() -> Id {
    Id::unique("frost-texture")
}

impl Frost {
    /// Call once a pass, before the dialogs are drawn. `wanted` says whether any dialog that blurs what is behind it is open.
    pub fn update(&mut self, ctx: &Context, wanted: bool) -> Stage {
        if !self.enabled {
            return if wanted { Stage::Show } else { Stage::Closed };
        }
        if !wanted {
            self.asked_at = None;
            self.tex = None;
            self.gave_up = false;
            *self.slot.lock().unwrap() = None;
            ctx.data_mut(|d| d.remove::<egui::TextureId>(key()));
            return Stage::Closed;
        }
        if self.tex.is_none() {
            let got = self.slot.lock().unwrap().take();
            if let Some(img) = got {
                self.tex = Some(ctx.load_texture("frost", blur(&img, SIGMA * ctx.pixels_per_point()), TextureOptions::LINEAR));
            }
        }
        if let Some(t) = &self.tex {
            ctx.data_mut(|d| d.insert_temp(key(), t.id()));
            return Stage::Show;
        }
        if self.gave_up {
            return Stage::Show;
        }
        let now = ctx.input(|i| i.time);
        match self.asked_at {
            None => {
                self.asked_at = Some(now);
                let (slot, c) = (self.slot.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    *slot.lock().unwrap() = Some(img);
                    c.request_repaint();
                });
                Stage::Waiting
            }
            Some(t) if now - t > PATIENCE => {
                self.gave_up = true;
                Stage::Show
            }
            Some(_) => {
                ctx.request_repaint();
                Stage::Waiting
            }
        }
    }
}

/// Paints the blurred window over `screen`, if there is one (the dim wash goes over it).
pub fn paint(ctx: &Context, painter: &egui::Painter, screen: Rect) {
    if let Some(id) = ctx.data(|d| d.get_temp::<egui::TextureId>(key())) {
        painter.image(id, screen, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
}

/// The picture blurred: shrunk by half (the blur is soft anyway, so this is cheaper), then three passes of a box blur each way, which is
/// within a hair of a Gaussian of that spread. `sigma` is in pixels of the photo.
pub fn blur(img: &ColorImage, sigma: f32) -> ColorImage {
    let (w, h) = (img.size[0], img.size[1]);
    if w < 2 || h < 2 {
        return img.clone();
    }
    // Half size.
    let (sw, sh) = ((w / 2).max(1), (h / 2).max(1));
    let mut px: Vec<[f32; 4]> = Vec::with_capacity(sw * sh);
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0.0f32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let c = img.pixels[((y * 2 + dy).min(h - 1)) * w + (x * 2 + dx).min(w - 1)];
                for (a, v) in acc.iter_mut().zip(c.to_array()) {
                    *a += v as f32 / 4.0;
                }
            }
            px.push(acc);
        }
    }
    let radii = box_radii(sigma / 2.0);
    let mut tmp = px.clone();
    for r in radii {
        box_pass(&px, &mut tmp, sw, sh, r, true);
        box_pass(&tmp, &mut px, sw, sh, r, false);
    }
    ColorImage { size: [sw, sh], source_size: egui::vec2(sw as f32, sh as f32), pixels: px.iter().map(|c| egui::Color32::from_rgba_unmultiplied(c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255)).collect() }
}

/// The three box widths whose repeated blur is closest to a Gaussian of this spread (the usual "boxes for Gauss" sums).
fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let ideal = ((12.0 * sigma * sigma / n) + 1.0).sqrt();
    let mut wl = ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m = ((12.0 * sigma * sigma - n * (wl * wl) as f32 - 4.0 * n * wl as f32 - 3.0 * n) / (-4.0 * wl as f32 - 4.0)).round() as i32;
    let mut out = [0usize; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = ((if (i as i32) < m { wl } else { wu } - 1) / 2).max(0) as usize;
    }
    out
}

/// One box blur of radius `r` along rows (`horizontal`) or columns, edges held at their own colour.
fn box_pass(src: &[[f32; 4]], dst: &mut [[f32; 4]], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if horizontal { line * w + i } else { i * w + line };
    let n = (2 * r + 1) as f32;
    for line in 0..lines {
        let mut acc = [0.0f32; 4];
        for k in 0..=2 * r {
            let i = (k as isize - r as isize).clamp(0, len as isize - 1) as usize;
            for c in 0..4 {
                acc[c] += src[at(line, i)][c];
            }
        }
        for i in 0..len {
            let o = at(line, i);
            for c in 0..4 {
                dst[o][c] = acc[c] / n;
            }
            let add = (i + r + 1).min(len - 1);
            let sub = (i as isize - r as isize).max(0) as usize;
            for c in 0..4 {
                acc[c] += src[at(line, add)][c] - src[at(line, sub)][c];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_picture_stays_flat_and_a_hard_edge_goes_soft() {
        let flat = ColorImage::filled([40, 30], egui::Color32::from_rgb(10, 100, 200));
        assert!(blur(&flat, 3.0).pixels.iter().all(|p| *p == egui::Color32::from_rgb(10, 100, 200)));
        let mut edge = ColorImage::filled([60, 20], egui::Color32::BLACK);
        for y in 0..20 {
            for x in 30..60 {
                edge.pixels[y * 60 + x] = egui::Color32::WHITE;
            }
        }
        let b = blur(&edge, 6.0);
        let row = &b.pixels[5 * b.size[0]..6 * b.size[0]];
        assert_eq!(row[0].r(), 0);
        assert_eq!(row[row.len() - 1].r(), 255);
        let mid = row[row.len() / 2].r();
        assert!(mid > 60 && mid < 200, "the edge is soft: {mid}");
    }

    #[test]
    fn the_box_widths_match_a_gaussian() {
        // For sigma 1.5 (3 points on a screen halved) the three boxes are 1, 1 and 2 wide either side.
        let r = box_radii(1.5);
        assert!(r.iter().all(|r| (1..=2).contains(r)));
    }
}
