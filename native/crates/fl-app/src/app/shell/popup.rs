//! A pop-up box for any menu drawn from egui widgets (the swatch menu, the layers menu, the header's hold and more menus, the dock's
//! menus): the box of today's `.ui-menu` and `.tl-floating`, placed by `place.rs` so it is never cut off. It opens where it was asked
//! for, hangs below its button and flips above when there's no room, pins to the window's edge, and scrolls (`themed_scroll`) when
//! it's taller than the window. It learns its own size from the last frame, so the first frame is drawn unseen.

use egui::{Area, Context, Id, InnerResponse, Margin, Order, Pos2, Rect, Stroke, Ui, Vec2, vec2};

use super::place::{self, EDGE};
use super::theme::Palette;
use super::widgets::themed_scroll_fit;

/// Where a pop-up hangs from.
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    /// A point (a right-click): the box's top left corner goes there.
    At(Pos2),
    /// A button: below it, flipping above when there's no room below. `right` lines the box's right edge up with the button's.
    Below { button: Rect, gap: f32, right: bool },
}

/// How the box looks.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub radius: f32,
    pub margin: i8,
    pub min_width: f32,
    /// The box's colour, when it isn't the raised one.
    pub fill: Option<egui::Color32>,
}

impl Default for Style {
    fn default() -> Style {
        Style { radius: 8.0, margin: 6, min_width: 0.0, fill: None }
    }
}

fn last_size(ctx: &Context, id: Id) -> Option<Vec2> {
    ctx.data(|d| d.get_temp::<Vec2>(id))
}

/// Where a box of this size goes.
pub fn placed(anchor: Anchor, size: Vec2, screen: Rect) -> place::Placed {
    match anchor {
        Anchor::At(p) => place::place_at(p, size, screen, EDGE),
        Anchor::Below { button, gap, right } => place::place_from(button, gap, size, screen, EDGE, right),
    }
}

/// Draws the box and what `add` puts in it. Returns the box's response (its rect is where it ended up).
pub fn show<R>(ctx: &Context, id: Id, anchor: Anchor, pal: &Palette, st: Style, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    let screen = ctx.content_rect();
    let known = last_size(ctx, id);
    let (pos, max_h) = match known {
        Some(size) => {
            let p = placed(anchor, size, screen);
            (p.rect.min, p.rect.height().max(60.0))
        }
        None => (match anchor { Anchor::At(p) => p, Anchor::Below { button, gap, .. } => button.left_bottom() + vec2(0.0, gap) }, screen.height() - EDGE * 2.0),
    };
    let pad = f32::from(st.margin) * 2.0 + 2.0;
    let out = Area::new(id).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        if known.is_none() {
            ui.set_invisible();
        }
        egui::Frame::NONE
            .fill(st.fill.unwrap_or(pal.raised))
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(egui::CornerRadius::same(st.radius.round().clamp(0.0, 255.0) as u8))
            .inner_margin(Margin::same(st.margin))
            .shadow(pal.shadow.egui())
            .show(ui, |ui| {
                ui.set_min_width(st.min_width);
                // Never taller than the window: a long menu scrolls.
                themed_scroll_fit(ui, pal, (id, "scroll"), (max_h - pad).max(40.0), add).inner
            })
            .inner
    });
    let size = out.response.rect.size();
    if known.is_none_or(|k| (k - size).abs().max_elem() > 0.5) {
        ctx.data_mut(|d| d.insert_temp(id, size));
        ctx.request_repaint();
    }
    out
}

/// Forgets the size, so the next time the box opens it is measured afresh.
pub fn forget(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove_temp::<Vec2>(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_tall_box_gets_the_windows_height() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let p = placed(Anchor::At(pos2(100.0, 300.0)), vec2(200.0, 2000.0), screen);
        assert!(p.scrolls);
        assert_eq!(p.rect.height(), 592.0);
    }

    #[test]
    fn a_box_from_a_button_near_the_bottom_flips_above() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let b = Rect::from_min_size(pos2(100.0, 560.0), vec2(60.0, 28.0));
        let p = placed(Anchor::Below { button: b, gap: 4.0, right: false }, vec2(200.0, 200.0), screen);
        assert_eq!(p.rect.bottom(), 556.0);
    }
}
