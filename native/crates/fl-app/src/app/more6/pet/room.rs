//! His room (`.qp-room` in `quillpet.css`): a window, a cushion, a desk and a bowl along one wall, and he potters between them. Pure
//! decoration, drawn with plain shapes. Positions come from how far along the room a spot is (0 to 1), kept clear of the walls by half
//! his width.

use egui::emath::Rot2;
use egui::{epaint::Mesh, pos2, vec2, Color32, Pos2, Rect, Stroke, StrokeKind, TextureHandle};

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

/// The biggest rectangle of a picture's own shape that fits in `inner`, centred (`object-fit: contain`).
pub fn contain(inner: Rect, w: f32, h: f32) -> Rect {
    if w <= 0.0 || h <= 0.0 {
        return inner;
    }
    let k = (inner.width() / w).min(inner.height() / h);
    Rect::from_center_size(inner.center(), vec2(w * k, h * k))
}

/// Where a frame of yours hangs on his wall: 38 by 32, 10 down from the top, centred `x` of the way along.
pub fn frame_rect(room: Rect, x: f32) -> Rect {
    Rect::from_center_size(pos2(x_of(room, x), room.top() + 10.0 + 16.0), vec2(38.0, 32.0))
}

/// One of your drawings on his wall: a little frame with its picture inside, or a plain stand-in while stream-safe hides it.
pub fn paint_frame(p: &egui::Painter, pal: &Palette, r: Rect, hot: bool, tex: Option<&TextureHandle>) {
    p.rect_filled(r.translate(vec2(0.0, 2.0)), cr(3.0), with_alpha(pal.text, 0.1));
    p.rect_filled(r, cr(3.0), pal.panel);
    // A border of 3 and a padding of 2 round the picture.
    let inner = r.shrink(5.0);
    match tex {
        Some(t) => {
            let sz = t.size_vec2();
            p.image(t.id(), contain(inner, sz.x, sz.y), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(inner, cr(3.0), with_alpha(pal.accent, 0.22));
        }
    }
    p.rect_stroke(r.shrink(1.5), cr(3.0), Stroke::new(3.0, if hot { pal.accent } else { pal.line }), StrokeKind::Middle);
}

/// Where your sprite lies on his floor: 30 by 30, 14 up from the bottom, centred `x` of the way along.
pub fn toy_rect(room: Rect, x: f32) -> Rect {
    Rect::from_min_size(pos2(x_of(room, x) - 15.0, room.bottom() - 14.0 - 30.0), vec2(30.0, 30.0))
}

/// How far up (in pixels) and how far turned (in radians) the toy is, `ms` into a bounce. Playing loops every 900 ms; a push lasts 520 ms
/// and is over after that.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bounce {
    Playing,
    Poked,
}

fn keys(k: &[(f32, f32, f32)], t: f32) -> (f32, f32) {
    for w in k.windows(2) {
        let ((t0, y0, a0), (t1, y1, a1)) = (w[0], w[1]);
        if t <= t1 {
            let u = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
            let e = u * u * (3.0 - 2.0 * u);
            return (y0 + (y1 - y0) * e, (a0 + (a1 - a0) * e).to_radians());
        }
    }
    (0.0, 0.0)
}

pub fn toy_motion(kind: Bounce, ms: f64) -> (f32, f32) {
    match kind {
        Bounce::Playing => keys(&[(0.0, 0.0, 0.0), (0.35, -9.0, -12.0), (0.65, -3.0, 8.0), (1.0, 0.0, 0.0)], ((ms % 900.0) / 900.0) as f32),
        Bounce::Poked if ms >= 520.0 => (0.0, 0.0),
        Bounce::Poked => keys(&[(0.0, 0.0, 0.0), (0.4, -12.0, -10.0), (1.0, 0.0, 0.0)], (ms / 520.0) as f32),
    }
}

/// Your sprite as a toy on his floor, turned about its bottom edge by the bounce. Returns the box it takes when still.
pub fn paint_yours_toy(p: &egui::Painter, pal: &Palette, r: Rect, hot: bool, tex: Option<&TextureHandle>, lift: f32, turn: f32) {
    match tex {
        Some(t) => {
            let sz = t.size_vec2();
            let to = contain(r, sz.x, sz.y).translate(vec2(0.0, lift));
            let mut m = Mesh::with_texture(t.id());
            m.add_rect_with_uv(to, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            let origin: Pos2 = pos2(to.center().x, to.bottom());
            m.rotate(Rot2::from_angle(turn), origin);
            p.add(egui::Shape::mesh(m));
        }
        None => {
            p.rect_filled(r.translate(vec2(0.0, lift)), cr(4.0), with_alpha(pal.accent, 0.22));
        }
    }
    if hot {
        p.rect_stroke(r.expand(1.0), cr(4.0), Stroke::new(1.5, pal.accent), StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fits_its_box_without_stretching() {
        let inner = Rect::from_min_size(pos2(0.0, 0.0), vec2(28.0, 22.0));
        let wide = contain(inner, 96.0, 48.0);
        assert!((wide.width() - 28.0).abs() < 1e-3 && (wide.height() - 14.0).abs() < 1e-3);
        assert_eq!(wide.center(), inner.center());
        let tall = contain(inner, 20.0, 80.0);
        assert!((tall.height() - 22.0).abs() < 1e-3 && (tall.width() - 5.5).abs() < 1e-3);
    }

    #[test]
    fn the_frames_hang_apart_and_clear_of_the_window() {
        let room = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, ROOM_H));
        let w = x_of(room, Spot::Window.x());
        let frames: Vec<Rect> = super::super::made::WALL_X.iter().map(|x| frame_rect(room, *x)).collect();
        for (i, a) in frames.iter().enumerate() {
            assert!(room.contains_rect(*a), "frame {i} is inside the room");
            assert!((a.center().x - w).abs() > 30.0, "frame {i} clears the window");
            for b in &frames[i + 1..] {
                assert!(!a.intersects(*b), "frames don't overlap");
            }
        }
    }

    #[test]
    fn the_toy_lies_on_the_floor_beside_his_bed() {
        let room = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, ROOM_H));
        let t = toy_rect(room, super::super::made::TOY_X);
        assert_eq!(t.bottom(), room.bottom() - 14.0);
        assert!(room.contains_rect(t));
    }

    #[test]
    fn the_toy_bounces_while_he_plays_and_settles_after_a_push() {
        assert_eq!(toy_motion(Bounce::Playing, 0.0), (0.0, 0.0));
        let (up, turn) = toy_motion(Bounce::Playing, 315.0);
        assert!((up + 9.0).abs() < 1e-3 && (turn.to_degrees() + 12.0).abs() < 1e-2, "{up} {turn}");
        // It loops.
        let a = toy_motion(Bounce::Playing, 315.0);
        let b = toy_motion(Bounce::Playing, 315.0 + 900.0);
        assert!((a.0 - b.0).abs() < 1e-3);
        let (up, _) = toy_motion(Bounce::Poked, 208.0);
        assert!((up + 12.0).abs() < 1e-3);
        assert_eq!(toy_motion(Bounce::Poked, 520.0), (0.0, 0.0));
        assert_eq!(toy_motion(Bounce::Poked, 9000.0), (0.0, 0.0));
    }

    #[test]
    fn he_stays_clear_of_the_walls_by_half_his_width() {
        let room = Rect::from_min_size(pos2(10.0, 0.0), vec2(300.0, ROOM_H));
        assert_eq!(x_of(room, 0.0), 10.0 + HALF);
        assert_eq!(x_of(room, 1.0), 310.0 - HALF);
        assert!(x_of(room, Spot::Bed.x()) < x_of(room, Spot::Window.x()) && x_of(room, Spot::Desk.x()) < x_of(room, Spot::Bowl.x()));
    }
}
