//! Quill, standing still, and his words. Today's Quill moves (that is the dialogue phase); the file screens only need him as a picture
//! where he is on today's, so this draws the first frame of the clip each screen asks for, from the same sheet (`public/mascot`),
//! at the same whole-number scale (`scaleFor`). His lines come from the same `lines.json` the Electron app reads.

use egui::{Color32, Context, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};
use serde_json::Value;
use std::collections::HashMap;

static SHEET_PNG: &[u8] = include_bytes!("../../../assets/mascot/mascot.png");
static SHEET_JSON: &str = include_str!("../../../assets/mascot/mascot.json");
static LINES_JSON: &str = include_str!("../../../assets/mascot/lines.json");

pub struct Quill {
    tex: Option<TextureHandle>,
    size: [f32; 2],
    frame: f32,
    /// The first frame of each clip: where it is on the sheet.
    first: HashMap<String, (f32, f32)>,
    lines: Value,
}

/// Whole-number scale for a wanted width (`scaleFor`).
pub fn scale_for(frame_w: f32, size: f32) -> f32 {
    if size >= frame_w { (size / frame_w).floor().max(1.0) } else { (size / frame_w).max(0.25) }
}

impl Quill {
    pub fn new() -> Quill {
        let sheet: Value = serde_json::from_str(SHEET_JSON).unwrap_or(Value::Null);
        let frame = sheet.get("frameW").and_then(Value::as_f64).unwrap_or(48.0) as f32;
        let mut first = HashMap::new();
        if let Some(anims) = sheet.get("anims").and_then(Value::as_object) {
            for (name, a) in anims {
                if let Some(f) = a.get("frames").and_then(Value::as_array).and_then(|f| f.first()) {
                    first.insert(name.clone(), (f.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32, f.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32));
                }
            }
        }
        Quill { tex: None, size: [0.0; 2], frame, first, lines: serde_json::from_str(LINES_JSON).unwrap_or(Value::Null) }
    }

    /// Loads the sheet on first use.
    pub fn ensure(&mut self, ctx: &Context) {
        if self.tex.is_none() {
            if let Some(img) = super::pictures::decode_png(SHEET_PNG) {
                self.size = [img.size[0] as f32, img.size[1] as f32];
                // Crisp pixels: nearest, never smoothed.
                self.tex = Some(ctx.load_texture("quill-sheet", img, TextureOptions::NEAREST));
            }
        }
    }

    /// How big he is drawn when `size` is asked for.
    pub fn drawn(&self, size: f32) -> f32 {
        self.frame * scale_for(self.frame, size)
    }

    /// Draws a clip's first frame with its top left at `at`. Returns the box he took.
    pub fn paint(&self, p: &egui::Painter, at: Pos2, clip: &str, size: f32) -> Rect {
        let side = self.drawn(size);
        let r = Rect::from_min_size(at, vec2(side, side));
        if let (Some(tex), Some(&(x, y))) = (&self.tex, self.first.get(clip).or_else(|| self.first.get("idle"))) {
            let uv = Rect::from_min_max(pos2(x / self.size[0], y / self.size[1]), pos2((x + self.frame) / self.size[0], (y + self.frame) / self.size[1]));
            p.image(tex.id(), r, uv, Color32::WHITE);
        }
        r
    }

    /// One of his lines, with `{name}` gaps filled. A list gives its first item. Empty for a line there is not.
    pub fn line(&self, id: &str, vars: &[(&str, &str)]) -> String {
        let t = self.lines.get(id).and_then(|e| e.get("text"));
        let text = match t {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(a)) => a.first().and_then(Value::as_str).unwrap_or_default().to_string(),
            _ => String::new(),
        };
        vars.iter().fold(text, |t, (k, v)| t.replace(&format!("{{{k}}}"), v))
    }
}

impl Default for Quill {
    fn default() -> Self {
        Quill::new()
    }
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
pub fn says(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, text: &str, clip: &str, size: f32, weight: u16) {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let p = ui.painter().clone();
    if !qx.here {
        // `.is-alone`: no bubble, no padding.
        let g = wrapped(&p, text, font(look, weight, m.fs), pal.text, width, m.fs * 1.4, egui::Align::Min);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        p.galley(r.min, g, Color32::PLACEHOLDER);
        return;
    }
    let side = qx.q.drawn(size);
    let bw = width - side - 4.0;
    let g = wrapped(&p, text, font(look, weight, m.fs), pal.text, bw - 28.0, m.fs * 1.4, egui::Align::Min);
    let bh = g.size().y + 20.0 + 2.0;
    let h = side.max(bh);
    let (row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    qx.q.paint(&p, pos2(row.left(), row.center().y - side / 2.0), clip, size);
    let b = Rect::from_min_size(pos2(row.left() + side + 4.0, row.center().y - bh / 2.0), vec2(bw, bh));
    let rad = cr(m.radius);
    p.rect_filled(b, rad, pal.raised);
    p.rect_stroke(b, rad, Stroke::new(1.0, pal.line), StrokeKind::Inside);
    // The tail: a 10px square turned 45 degrees, its left two sides lined, pointing at him.
    let c = pos2(b.left() - 1.0, b.bottom() - 19.0);
    let d = 5.0 * std::f32::consts::SQRT_2;
    let pts = [pos2(c.x - d, c.y), pos2(c.x, c.y - d), pos2(c.x + d, c.y), pos2(c.x, c.y + d)];
    p.add(egui::Shape::convex_polygon(pts.to_vec(), pal.raised, Stroke::NONE));
    p.line_segment([pts[1], pts[0]], Stroke::new(1.0, pal.line));
    p.line_segment([pts[0], pts[3]], Stroke::new(1.0, pal.line));
    p.galley(pos2(b.left() + 14.0 + 1.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
}

/// An empty spot with Quill and a friendly line (`QuillEmpty`): him, then the words in the middle. With him turned off, `plain`.
pub fn empty(ui: &mut Ui, cx: &Cx, qx: &Qx, width: f32, id: &str, plain: &str, clip: &str) {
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
    fn his_lines_are_the_electron_ones() {
        let q = Quill::new();
        assert_eq!(q.line("welcome.new", &[]), "Ready for a fresh start!");
        assert_eq!(q.line("welcome.ready", &[("kind", "doodle")]), "A fresh doodle is ready. Have fun!");
        assert_eq!(q.line("not.a.line", &[]), "");
        assert!(q.first.contains_key("wave") && q.first.contains_key("think"));
    }
}
