//! Quill on the file screens and the other places he lives: his sheet (`public/mascot`) drawn at the same whole-number scale as today's (`scaleFor`),
//! playing the clip each place asks for (`mascot/stage.rs` keeps the time, the dozing off and the waking up). His lines are the same
//! `lines.json` the Electron app reads (`mascot/lines.rs`).

use crate::app::mascot::lines;
use crate::app::mascot::pencils;
use crate::app::mascot::stage;
use crate::app::mascot::timing::{Beat, Sheet, parse_sheet, scale_for as scale_for_f64};
use egui::{Color32, Context, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};
use serde_json::Value;

static SHEET_JSON: &str = include_str!("../../../assets/mascot/mascot.json");

pub struct Quill {
    tex: Option<TextureHandle>,
    size: [f32; 2],
    sheet: Sheet,
    /// Which recolouring of the sheet the texture holds (`mascot/pencils.rs`).
    painted: u64,
}

/// Whole-number scale for a wanted width (`scaleFor`).
pub fn scale_for(frame_w: f32, size: f32) -> f32 {
    scale_for_f64(frame_w as f64, size as f64) as f32
}

impl Quill {
    pub fn new() -> Quill {
        let raw: Value = serde_json::from_str(SHEET_JSON).unwrap_or(Value::Null);
        let sheet = parse_sheet(&raw).expect("Quill's sheet reads");
        Quill { tex: None, size: [0.0; 2], sheet, painted: 0 }
    }

    /// Loads the sheet on first use, and again when his pencils change colour. Between the two it only compares a number.
    pub fn ensure(&mut self, ctx: &Context) {
        let version = pencils::generation();
        if self.tex.is_some() && self.painted == version {
            return;
        }
        if let Some((version, img)) = pencils::sheet() {
            self.size = [img.size[0] as f32, img.size[1] as f32];
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::NEAREST),
                // Crisp pixels: nearest, never smoothed.
                None => self.tex = Some(ctx.load_texture("quill-sheet", img, TextureOptions::NEAREST)),
            }
            self.painted = version;
        }
    }

    pub fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    fn frame(&self) -> f32 {
        self.sheet.frame_w as f32
    }

    /// How big he is drawn when `size` is asked for.
    pub fn drawn(&self, size: f32) -> f32 {
        self.frame() * scale_for(self.frame(), size)
    }

    /// Draws him playing `beats` with his top left at `at`. Returns the box he took.
    pub fn paint(&self, p: &egui::Painter, at: Pos2, beats: &[Beat], size: f32) -> Rect {
        self.paint_facing(p, at, beats, size, false)
    }

    /// The same, turned to face left (the way he looks when he's walking back along his room).
    pub fn paint_facing(&self, p: &egui::Painter, at: Pos2, beats: &[Beat], size: f32, left: bool) -> Rect {
        let side = self.drawn(size);
        let r = Rect::from_min_size(at, vec2(side, side));
        if let Some(tex) = &self.tex {
            let pose = stage::pose(p.ctx(), &self.sheet, beats);
            let (x, y, f) = (pose.frame.x as f32, pose.frame.y as f32, self.frame());
            let (u0, u1) = (x / self.size[0], (x + f) / self.size[0]);
            let uv = Rect::from_min_max(pos2(if left { u1 } else { u0 }, y / self.size[1]), pos2(if left { u0 } else { u1 }, (y + f) / self.size[1]));
            p.image(tex.id(), r, uv, Color32::WHITE);
        }
        r
    }

    #[allow(dead_code)]
    /// The same, squashed or stretched about his feet: `foot` is where the middle of his bottom edge is, and `scale` is across, then up.
    /// A scale of 1, 1 is the plain picture. The squash and stretch of a landing or a jump.
    pub fn paint_transformed(&self, p: &egui::Painter, foot: Pos2, beats: &[Beat], size: f32, left: bool, scale: (f32, f32)) -> Rect {
        let side = self.drawn(size);
        let r = transformed_rect(foot, side, scale);
        if let Some(tex) = &self.tex {
            let pose = stage::pose(p.ctx(), &self.sheet, beats);
            let (x, y, f) = (pose.frame.x as f32, pose.frame.y as f32, self.frame());
            let (u0, u1) = (x / self.size[0], (x + f) / self.size[0]);
            let uv = Rect::from_min_max(pos2(if left { u1 } else { u0 }, y / self.size[1]), pos2(if left { u0 } else { u1 }, (y + f) / self.size[1]));
            p.image(tex.id(), r, uv, Color32::WHITE);
        }
        r
    }

    /// One of his lines, with `{name}` gaps filled. A list gives its first item. Empty for a line there is not.
    pub fn line(&self, id: &str, vars: &[(&str, &str)]) -> String {
        lines::line(id, vars)
    }
}

impl Default for Quill {
    fn default() -> Self {
        Quill::new()
    }
}

#[allow(dead_code)]
/// Where his picture lands when it is squashed or stretched about the middle of his bottom edge.
pub fn transformed_rect(foot: Pos2, side: f32, (sx, sy): (f32, f32)) -> Rect {
    let (w, h) = (side * sx, side * sy);
    Rect::from_min_size(pos2(foot.x - w / 2.0, foot.y - h), vec2(w, h))
}

/// What a screen is told about Quill: whether he is turned on (his words show), and whether he is the one drawn here. There is only
/// one of him on screen, the highest claim (`claims.ts`): the start screen, then a question, then an empty list.
#[derive(Clone, Copy)]
pub struct Qx<'a> {
    pub on: bool,
    pub here: bool,
    pub q: &'a Quill,
}

impl<'a> Qx<'a> {
    /// His words when he is on, else `plain`.
    pub fn say(&self, id: &str, plain: &str) -> String {
        if self.on { self.q.line(id, &[]) } else { plain.to_string() }
    }
}

use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::theme::font;
use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Sense, Stroke, StrokeKind, Ui};

fn wrapped(p: &egui::Painter, text: &str, f: egui::FontId, color: Color32, width: f32, line_h: f32, align: egui::Align) -> std::sync::Arc<egui::Galley> {
    let mut j = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f, color, line_height: Some(line_h), ..Default::default() });
    j.wrap = TextWrapping::wrap_at_width(width);
    j.halign = align;
    p.layout_job(j)
}

/// Quill with a speech bubble (`QuillSays`, left side, centred on him): he stands on the left and the bubble takes the rest. With him
/// elsewhere on the screen the words stand alone as a plain note, and with him turned off the caller leaves this out.
pub fn says(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, text: &str, clip: &[Beat], size: f32, weight: u16) {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let (f, lh, color) = (font(look, weight, m.fs), m.fs * 1.4, pal.text);
    says_with(ui, cx, qx, width, &|p: &egui::Painter, w: f32| wrapped(p, text, f.clone(), color, w, lh, egui::Align::Min), clip, size);
}

/// The same, with words in several styles: each part is its words, their colour and their weight.
pub fn says_parts(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, parts: &[(String, Color32, u16)], clip: &[Beat], size: f32) {
    let look = cx.look;
    let m = look.metrics();
    let lh = m.fs * 1.4;
    let make = |p: &egui::Painter, w: f32| {
        let mut j = LayoutJob::default();
        for (t, c, weight) in parts {
            j.append(t, 0.0, TextFormat { font_id: font(look, *weight, m.fs), color: *c, line_height: Some(lh), ..Default::default() });
        }
        j.wrap = TextWrapping::wrap_at_width(w);
        p.layout_job(j)
    };
    says_with(ui, cx, qx, width, &make, clip, size);
}

fn says_with(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, make: &dyn Fn(&egui::Painter, f32) -> std::sync::Arc<egui::Galley>, clip: &[Beat], size: f32) {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let p = ui.painter().clone();
    if !qx.here {
        // `.is-alone`: no bubble, no padding.
        let g = make(&p, width);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        p.galley(r.min, g, Color32::PLACEHOLDER);
        return;
    }
    let side = qx.q.drawn(size);
    let bw = width - side - 4.0;
    let g = make(&p, bw - 28.0);
    let bh = g.size().y + 20.0 + 2.0;
    let h = side.max(bh);
    let (row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    qx.q.paint(&p, pos2(row.left(), row.center().y - side / 2.0), clip, size);
    let b = Rect::from_min_size(pos2(row.left() + side + 4.0, row.center().y - bh / 2.0), vec2(bw, bh));
    bubble(&p, pal, m.radius, b, true);
    p.galley(pos2(b.left() + 14.0 + 1.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
}

/// A speech bubble in `b`, with its tail pointing left at him when `tail` (a 10px square turned 45 degrees, its left two sides lined).
fn bubble(p: &egui::Painter, pal: &crate::app::shell::theme::Palette, radius: f32, b: Rect, tail: bool) {
    let rad = cr(radius);
    p.rect_filled(b, rad, pal.raised);
    p.rect_stroke(b, rad, Stroke::new(1.0, pal.line), StrokeKind::Inside);
    if !tail {
        return;
    }
    let c = pos2(b.left() - 1.0, b.bottom() - 19.0);
    let d = 5.0 * std::f32::consts::SQRT_2;
    let pts = [pos2(c.x - d, c.y), pos2(c.x, c.y - d), pos2(c.x + d, c.y), pos2(c.x, c.y + d)];
    p.add(egui::Shape::convex_polygon(pts.to_vec(), pal.raised, Stroke::NONE));
    p.line_segment([pts[1], pts[0]], Stroke::new(1.0, pal.line));
    p.line_segment([pts[0], pts[3]], Stroke::new(1.0, pal.line));
}

/// Quill with several bubbles one above the other, the first with its tail at him: he says a few things in a row. With him elsewhere on
/// the screen the words stand alone as plain paragraphs.
pub fn says_many(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, texts: &[String], clip: &[Beat], size: f32) {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let (f, lh) = (font(look, 400, m.fs), m.fs * 1.4);
    let p = ui.painter().clone();
    if !qx.here {
        for t in texts {
            let g = wrapped(&p, t, f.clone(), pal.text, width, lh, egui::Align::Min);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            p.galley(r.min, g, Color32::PLACEHOLDER);
            ui.add_space(6.0);
        }
        return;
    }
    let side = qx.q.drawn(size);
    let bw = width - side - 4.0;
    let gaps = 8.0;
    let galleys: Vec<_> = texts.iter().map(|t| wrapped(&p, t, f.clone(), pal.text, bw - 28.0, lh, egui::Align::Min)).collect();
    let heights: Vec<f32> = galleys.iter().map(|g| g.size().y + 20.0 + 2.0).collect();
    let column = heights.iter().sum::<f32>() + gaps * (heights.len().max(1) - 1) as f32;
    let h = side.max(column);
    let (row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let top = row.top() + (h - column) / 2.0;
    // With more words than he is tall he stands level with the first bubble, so its tail points at him.
    qx.q.paint(&p, pos2(row.left(), if column >= side { top } else { row.center().y - side / 2.0 }), clip, size);
    let mut y = top;
    for (i, (g, bh)) in galleys.into_iter().zip(heights).enumerate() {
        let b = Rect::from_min_size(pos2(row.left() + side + 4.0, y), vec2(bw, bh));
        bubble(&p, pal, m.radius, b, i == 0);
        p.galley(pos2(b.left() + 14.0 + 1.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        y += bh + gaps;
    }
}

/// An empty spot with Quill and a friendly line (`QuillEmpty`): him, then the words in the middle. With him turned off, `plain`.
pub fn empty(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, id: &str, plain: &str, clip: &[Beat]) {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let p = ui.painter().clone();
    if !qx.on {
        let g = wrapped(&p, plain, font(look, 400, m.fs), pal.muted, width, m.fs * 1.4, egui::Align::Min);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        p.galley(r.min, g, Color32::PLACEHOLDER);
        return;
    }
    let text = qx.q.line(id, &[]);
    let g = wrapped(&p, &text, font(look, 400, m.fs), pal.muted, width - 16.0, m.fs * 1.4, egui::Align::Center);
    let side = if qx.here { qx.q.drawn(64.0) } else { 0.0 };
    let h = 16.0 + if qx.here { side + 6.0 } else { 0.0 } + g.size().y + 16.0;
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let mut y = r.top() + 16.0;
    if qx.here {
        qx.q.paint(&p, pos2(r.center().x - side / 2.0, y), clip, 64.0);
        y += side + 6.0;
    }
    p.galley(pos2(r.center().x - g.size().x / 2.0, y), g, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_stays_whole_above_one_and_shrinks_below() {
        assert_eq!(scale_for(48.0, 96.0), 2.0);
        assert_eq!(scale_for(48.0, 64.0), 1.0);
        assert_eq!(scale_for(48.0, 56.0), 1.0);
        assert_eq!(scale_for(48.0, 24.0), 0.5);
        assert_eq!(scale_for(48.0, 4.0), 0.25);
    }

    #[test]
    fn a_squash_keeps_his_feet_where_they_were() {
        let foot = pos2(100.0, 200.0);
        let plain = transformed_rect(foot, 96.0, (1.0, 1.0));
        assert_eq!((plain.min, plain.max), (pos2(52.0, 104.0), pos2(148.0, 200.0)));
        let squash = transformed_rect(foot, 96.0, (1.25, 0.75));
        assert_eq!(squash.bottom(), 200.0);
        assert_eq!(squash.center().x, 100.0);
        assert_eq!((squash.width(), squash.height()), (120.0, 72.0));
        let stretch = transformed_rect(foot, 96.0, (0.8, 1.2));
        assert_eq!(stretch.bottom(), 200.0);
        assert!(stretch.height() > plain.height() && stretch.width() < plain.width());
    }

    #[test]
    fn his_lines_are_the_electron_ones() {
        let q = Quill::new();
        assert_eq!(q.line("welcome.new", &[]), "Ready for a fresh start!");
        assert_eq!(q.line("welcome.ready", &[("kind", "doodle")]), "A fresh doodle is ready. Have fun!");
        assert_eq!(q.line("not.a.line", &[]), "");
        assert!(q.sheet().anim("wave").is_some() && q.sheet().anim("think").is_some());
    }
}
