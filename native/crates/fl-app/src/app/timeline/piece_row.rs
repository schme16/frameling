//! The row of the layer list (`PieceRow.tsx`): the picture, the name and the buttons on the right, with the bar of the layer's
//! colour down its left edge. The Layers panel and the Artboards panel are built from the same row when they arrive; here it
//! draws the timeline's own side column.

use super::style::*;
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect};

/// What a row is made of: the parts, in order, left to right.
pub struct PieceRow<'a> {
    pub rect: Rect,
    /// The colour of the bar down the left edge (the detailed look).
    pub bar: Option<Color32>,
    pub fill: Color32,
    pub active: bool,
    pub dim: bool,
    /// How many levels in it sits (a folder or a variation).
    pub depth: usize,
    pub detailed: bool,
    /// The picture's name and the colour behind it.
    pub icon: &'a str,
    pub icon_back: Color32,
    pub name: &'a str,
    pub italic: bool,
    pub bold: bool,
    /// A bar along the right edge, for the halves of a pair.
    pub paired: Option<Color32>,
}

/// Where the name starts, once the twisty and picture are placed: returns the x the name begins at.
pub fn paint_head(env: &mut Env, p: &Painter, r: &PieceRow, twisty: Option<&str>) -> f32 {
    let pal = env.pal;
    p.rect_filled(r.rect, 0.0, r.fill);
    if let Some(b) = r.bar {
        p.rect_filled(Rect::from_min_size(r.rect.min, vec2(4.0, r.rect.height())), 0.0, b);
    }
    if let Some(b) = r.paired {
        p.rect_filled(Rect::from_min_max(pos2(r.rect.right() - 3.0, r.rect.top()), r.rect.right_bottom()), 0.0, b);
    }
    let cy = r.rect.center().y;
    // One step in for each folder it sits inside.
    let mut x = r.rect.left() + if r.detailed { 7.0 } else { 2.0 } + super::layer_parts::indent(r.depth);
    if !r.detailed {
        // The grip to drag a layer by, in the clean look.
        env.icon(p, "grip", pos2(x + 6.0, cy), 12.0, pal.faint);
        x += 12.0 + 4.0;
    }
    if r.detailed {
        match twisty {
            Some(icon) => env.icon(p, icon, pos2(x + 8.0, cy), 13.0, pal.muted),
            None => {}
        }
        x += 16.0 + 2.0;
    }
    let size = if r.detailed { 18.0 } else { 20.0 };
    let back = Rect::from_min_size(pos2(x, cy - size / 2.0), vec2(size, size));
    p.rect_filled(back, env.radius(), r.icon_back);
    env.icon(p, r.icon, back.center(), 13.0, pal.text);
    x + size + 4.0
}

/// The name, cut to fit before `right`. Returns how wide it came out, so tags can follow it.
pub fn paint_name(env: &mut Env, p: &Painter, r: &PieceRow, x: f32, right: f32) -> f32 {
    let pal = env.pal;
    let font: FontId = env.font(if r.bold || r.active { 700 } else { 400 }, env.small());
    let col = if r.dim { crate::app::shell::widgets::with_alpha(pal.text, 0.5) } else { pal.text };
    let g = crate::app::shell::widgets::layout_fit(p, r.name, font, col, (right - x).max(4.0), r.italic);
    let _ = Align2::LEFT_CENTER;
    crate::app::shell::widgets::text_left_mid(p, x, r.rect.center().y, &g)
}

/// A small button's picture on the right: where it sits is the caller's, since the buttons differ per list.
pub fn paint_button(env: &mut Env, p: &Painter, centre: egui::Pos2, icon: &str, on: bool, hover: bool) {
    let pal = env.pal;
    let rect = Rect::from_center_size(centre, vec2(21.0, 21.0));
    if hover {
        p.rect_filled(rect, env.radius(), pal.raised);
    }
    env.icon(p, icon, centre, 15.0, if on || hover { pal.text } else { pal.muted });
}
