//! His room (`.qp-room` in `quillpet.css`): a window, a cushion, a desk and a bowl along one wall, and he potters between them. Pure
//! decoration, drawn with plain shapes. Positions come from how far along the room a spot is (0 to 1), kept clear of the walls by half
//! his width.

use egui::{pos2, vec2, Color32, Rect, Stroke, StrokeKind, TextureHandle};

use super::potter::Spot;
use crate::app::dock::view::cr;
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;

/// The height of the room.
pub const ROOM_H: f32 = 148.0;
/// How far from a wall the middle of a spot stays: half his width.
pub const HALF: f32 = 52.0;

/// Where along the room (left to right, in screen pixels) a spot's middle is.
pub fn x_of(room: Rect, x: f32) -> f32 {
    room.left() + HALF + (room.width() - 2.0 * HALF) * x
}

/// The floor, the window, the cushion, the desk and the bowl.
pub fn paint_room(p: &egui::Painter, pal: &Palette, room: Rect) {
    p.rect_filled(room, cr(12.0), pal.panel_2);
    let clip = p.with_clip_rect(room);
    // The floor.
    let floor = Rect::from_min_max(pos2(room.left(), room.bottom() - 16.0), room.max);
    clip.rect_filled(floor, 0.0, pal.raised);
    clip.line_segment([floor.left_top(), floor.right_top()], Stroke::new(1.0, pal.line));
    // The window.
    let wx = x_of(room, Spot::Window.x());
    let w = Rect::from_min_size(pos2(wx - 20.0, room.top() + 12.0), vec2(40.0, 34.0));
    clip.rect_filled(w, cr(5.0), pal.panel);
    clip.line_segment([pos2(w.center().x, w.top()), pos2(w.center().x, w.bottom())], Stroke::new(3.0, pal.line_soft));
    clip.line_segment([pos2(w.left(), w.center().y), pos2(w.right(), w.center().y)], Stroke::new(3.0, pal.line_soft));
    clip.rect_stroke(w.shrink(1.5), cr(5.0), Stroke::new(3.0, pal.line), StrokeKind::Inside);
    // The cushion.
    let bx = x_of(room, Spot::Bed.x());
    // Rounder on top than underneath (`border-radius: 8px 8px 4px 4px`), with a button in the middle and a stitched seam, so it reads as
    // a cushion he can curl up on and not a bump in the floor.
    let cushion = Rect::from_min_size(pos2(bx - 32.0, room.bottom() - 18.0), vec2(64.0, 14.0));
    clip.rect_filled(cushion, egui::CornerRadius { nw: 8, ne: 8, sw: 4, se: 4 }, with_alpha(pal.accent, 0.4));
    // A tassel at each corner.
    for x in [cushion.left() + 2.0, cushion.right() - 2.0] {
        clip.circle_filled(pos2(x, cushion.bottom() - 2.0), 2.0, with_alpha(pal.accent, 0.8));
    }
    clip.line_segment([cushion.left_top() + vec2(8.0, 1.5), cushion.right_top() + vec2(-8.0, 1.5)], Stroke::new(1.0, with_alpha(pal.text, 0.14)));
    clip.circle_filled(cushion.center() + vec2(0.0, 1.0), 1.8, with_alpha(pal.accent, 0.9));
    for dx in [-22.0, 22.0] {
        clip.line_segment([cushion.center() + vec2(dx, -1.0), cushion.center() + vec2(dx, 4.0)], Stroke::new(1.0, with_alpha(pal.text, 0.12)));
    }
    // The desk: a top and two sides.
    let dx = x_of(room, Spot::Desk.x());
    let d = Rect::from_min_size(pos2(dx - 27.0, room.bottom() - 16.0 - 22.0), vec2(54.0, 22.0));
    let st = Stroke::new(3.0, pal.line);
    clip.line_segment([d.left_top() + vec2(0.0, 1.5), d.right_top() + vec2(0.0, 1.5)], st);
    clip.line_segment([d.left_top() + vec2(1.5, 0.0), d.left_bottom() + vec2(1.5, 0.0)], st);
    clip.line_segment([d.right_top() - vec2(1.5, 0.0), d.right_bottom() - vec2(1.5, 0.0)], st);
    // The bowl.
    let bwx = x_of(room, Spot::Bowl.x());
    let bowl = Rect::from_min_size(pos2(bwx - 13.0, room.bottom() - 14.0 - 11.0), vec2(26.0, 11.0));
    clip.rect_filled(bowl, egui::CornerRadius { nw: 0, ne: 0, sw: 13, se: 13 }, pal.line);
}

/// The door in the right wall that he walks out of when something else wants him, and back in through. `open` is 0 shut, 1 standing open.
pub fn paint_door(p: &egui::Painter, pal: &Palette, room: Rect, open: f32) {
    let floor = room.bottom() - 16.0;
    let d = Rect::from_min_max(pos2(room.right() - 22.0, floor - 58.0), pos2(room.right() - 2.0, floor));
    let frame = Stroke::new(3.0, pal.line);
    if open > 0.5 {
        // Standing open: the dark inside, and the door leaf folded back against the wall.
        p.rect_filled(d, cr(4.0), pal.panel);
        p.rect_stroke(d, cr(4.0), frame, StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(pos2(d.right() - 6.0, d.top() + 4.0), pos2(d.right() - 2.0, d.bottom())), 0.0, pal.line_soft);
    } else {
        p.rect_filled(d, cr(4.0), with_alpha(pal.accent, 0.25));
        p.rect_stroke(d, cr(4.0), frame, StrokeKind::Inside);
        p.circle_filled(pos2(d.left() + 5.0, d.center().y + 6.0), 2.0, pal.line);
    }
}

/// A toy he moved, lying where he left it: beside the spot, not on it, so he can stand there without hiding it.
pub fn paint_toy(p: &egui::Painter, pal: &Palette, room: Rect, spot: Spot, tex: Option<&TextureHandle>) -> Rect {
    let at = x_of(room, spot.x()) + 22.0;
    let r = Rect::from_min_size(pos2(at - 11.0, room.bottom() - 17.0 - 22.0), vec2(22.0, 22.0));
    p.rect_filled(r, cr(5.0), pal.panel);
    if let Some(t) = tex {
        p.image(t.id(), r.shrink(1.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    p.rect_stroke(r, cr(5.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn he_stays_clear_of_the_walls_by_half_his_width() {
        let room = Rect::from_min_size(pos2(10.0, 0.0), vec2(300.0, ROOM_H));
        assert_eq!(x_of(room, 0.0), 10.0 + HALF);
        assert_eq!(x_of(room, 1.0), 310.0 - HALF);
        assert!(x_of(room, Spot::Bed.x()) < x_of(room, Spot::Window.x()) && x_of(room, Spot::Desk.x()) < x_of(room, Spot::Bowl.x()));
    }
}
