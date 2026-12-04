//! What `timeline.css` and `timeline-detail.css` say, as helpers over the shell's theme tokens: the colour mixes (`color-mix`),
//! the layer colours and the sizes the two looks use.

use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{font, Look, Palette};
use crate::app::shell::widgets::with_alpha;
use egui::{Color32, FontId, Painter, Rect, Stroke};

/// What a panel is given each frame: the theme, the icons, and a place to put the commands it wants run.
pub struct Env<'a> {
    pub pal: &'a Palette,
    pub look: Look,
    pub icons: &'a mut Icons,
    /// Command ids the panel asks for (a button was pressed); the host hands them to the shell.
    pub requests: &'a mut Vec<String>,
}

impl Env<'_> {
    pub fn font(&self, weight: u16, size: f32) -> FontId {
        font(self.look, weight, size)
    }

    pub fn small(&self) -> f32 {
        self.look.metrics().fs_small
    }

    pub fn radius(&self) -> f32 {
        self.look.metrics().radius_small
    }

    pub fn icon(&mut self, p: &Painter, name: &str, centre: egui::Pos2, size: f32, color: Color32) {
        self.icons.paint_with(p, name, Rect::from_center_size(centre, egui::vec2(size, size)), color);
    }
}

/// `color-mix(in srgb, a pa%, b)` for two solid colours.
pub fn mix(a: Color32, b: Color32, pa: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 * pa + y as f32 * (1.0 - pa)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// `color-mix(in srgb, c pa%, transparent)`: the colour at a share of its strength.
pub fn soft(c: Color32, pa: f32) -> Color32 {
    with_alpha(c, pa)
}

/// The colour a layer takes on the timeline (`.tl-lc-*`).
pub fn layer_colour(p: &Palette, name: &str) -> Color32 {
    match name {
        "vector" => p.cel_key,
        "pixel" | "green" => p.mint,
        "camera" | "blue" => p.sky,
        "tilemap" | "orange" => p.peach,
        "bones" => p.sunny_deep,
        "red" => p.rose,
        "yellow" => p.sunny,
        "teal" => mix(p.mint, p.sky, 0.5),
        "purple" => p.grape,
        "pink" => mix(p.rose, p.grape, 0.55),
        _ => p.cel_key,
    }
}

/// The widths and heights of one look (`SIDE_W` and the rest at the top of `Grid.tsx`).
#[derive(Clone, Copy)]
pub struct Sizes {
    pub side_w: f32,
    pub ruler_h: f32,
    pub marks_h: f32,
    pub clips_h: f32,
}

impl Sizes {
    pub fn of(detailed: bool) -> Sizes {
        if detailed { Sizes { side_w: 236.0, ruler_h: 32.0, marks_h: 18.0, clips_h: 18.0 } } else { Sizes { side_w: 216.0, ruler_h: 26.0, marks_h: 20.0, clips_h: 22.0 } }
    }

    pub fn head_h(&self) -> f32 {
        self.ruler_h + self.marks_h + self.clips_h
    }
}

/// Empty frames shown past the end, so there is room to drag the end further out.
pub const SLACK: f64 = 24.0;
/// Rows this far past the edge are drawn in full too.
pub const ROW_SPARE: f64 = 56.0;
/// The header's height: padding 5 and a 28 px button.
pub const HEADER_H: f32 = 39.0;

pub fn line(p: &Painter, a: egui::Pos2, b: egui::Pos2, w: f32, c: Color32) {
    p.line_segment([a, b], Stroke::new(w, c));
}

/// A vertical line `w` wide whose left edge is at `x`.
pub fn vbar(p: &Painter, x: f32, y0: f32, y1: f32, w: f32, c: Color32) {
    p.rect_filled(Rect::from_min_max(egui::pos2(x, y0), egui::pos2(x + w, y1)), 0.0, c);
}

/// A horizontal bar `h` tall whose top edge is at `y`.
pub fn hbar(p: &Painter, x0: f32, x1: f32, y: f32, h: f32, c: Color32) {
    p.rect_filled(Rect::from_min_max(egui::pos2(x0, y), egui::pos2(x1, y + h)), 0.0, c);
}
