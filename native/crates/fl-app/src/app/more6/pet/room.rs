//! His room (`.qp-room` in `quillpet.css`): a window, a cushion, a desk and a bowl along one wall, and he potters between them. Pure
//! decoration, drawn with plain shapes. Positions come from how far along the room a spot is (0 to 1), kept clear of the walls by half
//! his width.

use egui::emath::Rot2;
use egui::{epaint::Mesh, pos2, vec2, Color32, Pos2, Rect, Stroke, StrokeKind, TextureHandle};

use super::physics::{ToyBody, ToyKind};
use super::potter::Spot;
use super::window;
use crate::app::dock::view::cr;
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;

/// The height of the room.
pub const ROOM_H: f32 = 184.0;
/// How far from a wall the middle of a spot stays: half his width.
pub const HALF: f32 = 52.0;

/// The smallest the room is drawn when a dock is too short for it: half size is still Quill and his toys, at a glance.
pub const MIN_SCALE: f32 = 0.5;

/// How much of the room's full size fits in `avail` pixels of height: 1 when it all fits, down to `MIN_SCALE` however short the dock.
pub fn fit_scale(avail: f32) -> f32 {
    if avail.is_nan() {
        return 1.0;
    }
    (avail / ROOM_H).clamp(MIN_SCALE, 1.0)
}

/// Where the room is on the screen and how much smaller than life it is drawn. The room is always laid out and played at full size
/// (that is the measure his sim and his sprites live in); a short dock draws that picture in a layer scaled by `k` about `origin`, and
/// the pointer is carried back into full size with `unproject` before it is compared with anything in the room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomMap {
    pub origin: Pos2,
    pub k: f32,
}

impl Default for RoomMap {
    fn default() -> RoomMap {
        RoomMap { origin: Pos2::ZERO, k: 1.0 }
    }
}

impl RoomMap {
    /// Full-size (room layout) points to screen points.
    pub fn transform(&self) -> egui::emath::TSTransform {
        egui::emath::TSTransform::new(self.origin.to_vec2() * (1.0 - self.k), self.k)
    }

    /// A point on the screen, in the room's full size layout.
    pub fn unproject(&self, p: Pos2) -> Pos2 {
        self.origin + (p - self.origin) / self.k
    }

    /// A child ui for drawing the room in full size (`full` is its rect) in a layer that shows it smaller, inside `outer` on the screen.
    /// It never draws beyond `outer` or the visible part of the panel.
    pub fn layer_ui(&self, parent: &mut egui::Ui, full: Rect, outer: Rect) -> egui::Ui {
        let layer = egui::LayerId::new(parent.layer_id().order, parent.scope_id().with("quill_room"));
        parent.ctx().set_sublayer(parent.layer_id(), layer);
        let mut child = parent.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(full).layout(egui::Layout::top_down(egui::Align::Min)));
        let seen = outer.intersect(parent.clip_rect());
        child.set_clip_rect(self.transform().inverse() * seen);
        parent.ctx().set_transform_layer(layer, self.transform());
        child
    }
}


/// Where along the room (left to right, in screen pixels) a spot's middle is.
pub fn x_of(room: Rect, x: f32) -> f32 {
    room.left() + HALF + (room.width() - 2.0 * HALF) * x
}

/// What the room is told about the world outside it and the lamp.
pub struct Look<'a> {
    pub window: &'a window::WindowView<'a>,
    /// Where the pool of sun lands, when there is sun.
    pub beam_x: Option<f32>,
    pub lamp_on: bool,
    /// The pointer is over the lamp.
    pub lamp_hot: bool,
    /// The lamp is out on his desk (it is one of the props he earns).
    pub lamp_out: bool,
}

/// The floor, the window, the cushion, the desk and the bowl.
pub fn paint_room(p: &egui::Painter, pal: &Palette, room: Rect, look: &Look) {
    p.rect_filled(room, cr(12.0), pal.panel_2);
    let clip = p.with_clip_rect(room);
    // The floor.
    let floor = Rect::from_min_max(pos2(room.left(), room.bottom() - 16.0), room.max);
    clip.rect_filled(floor, 0.0, pal.raised);
    clip.line_segment([floor.left_top(), floor.right_top()], Stroke::new(1.0, pal.line));
    // The window: the sky, the weather and whoever has dropped by, then the sun that comes in through it.
    window::paint_window(&clip, pal, room, look.window);
    if let Some(bx) = look.beam_x {
        window::paint_beam(&clip, room, look.window.sky, bx, look.window.t, look.window.reduced);
    }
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
    if look.lamp_out {
        window::paint_lamp(&clip, pal, room, look.lamp_on, look.lamp_hot);
    }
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

/// Where a spot in the room's own measure (pixels from its left wall, up from the floor line his feet stand on) is on the screen.
pub fn screen_of(room: Rect, x: f32, y: f32) -> Pos2 {
    pos2(room.left() + x, room.bottom() - 16.0 - y)
}

/// The other way: where a point on the screen is, in the room's own measure.
pub fn local_of(room: Rect, p: Pos2) -> (f32, f32) {
    (p.x - room.left(), room.bottom() - 16.0 - p.y)
}

fn turned(c: Pos2, rot: f32, d: egui::Vec2) -> Pos2 {
    c + Rot2::from_angle(rot) * d
}

/// A toy in his room: the eraser ball, your sprite, a ball of yarn, a paper plane, or a colour in the air. `floor` is how high the thing
/// under it is, for the little shadow that says how far off the ground it is. `hot` is the pointer over it or you holding it.
pub fn paint_toy_body(p: &egui::Painter, pal: &Palette, room: Rect, t: &ToyBody, floor: f32, tex: Option<&TextureHandle>, hot: bool) {
    let c = screen_of(room, t.x, t.y);
    let r = t.radius;
    // A soft shadow that shrinks and fades as it goes up.
    let up = ((t.y - r - floor) / 120.0).clamp(0.0, 1.0);
    if t.kind != ToyKind::Treat {
        let w = r * (1.5 - 0.7 * up);
        p.add(egui::Shape::ellipse_filled(screen_of(room, t.x, floor + 1.0), vec2(w, w * 0.28), with_alpha(Color32::BLACK, 0.2 * (1.0 - 0.6 * up))));
    }
    match t.kind {
        ToyKind::EraserBall => {
            // A pink rubber ball with a curved seam that turns when it rolls, so you can see it rolling.
            let rubber = Color32::from_rgb(0xf2, 0x8b, 0xa6);
            let dark = Color32::from_rgb(0x9a, 0x45, 0x62);
            p.circle_filled(c, r, rubber);
            let seam: Vec<Pos2> = (0..=10).map(|i| {
                let a = -1.2 + 2.4 * i as f32 / 10.0;
                turned(c, t.rot, vec2(a.sin() * r * 0.62, a.cos() * r * 0.9 - r * 0.2))
            }).collect();
            p.add(egui::Shape::line(seam, Stroke::new(1.3, with_alpha(dark, 0.75))));
            p.circle_filled(c + vec2(-r * 0.34, -r * 0.36), r * 0.2, with_alpha(Color32::WHITE, 0.6));
            p.circle_stroke(c, r, Stroke::new(1.2, dark));
        }
        ToyKind::YarnBall => {
            let yarn = Color32::from_rgb(0x5b, 0x8d, 0xef);
            p.circle_filled(c, r, yarn);
            for k in 0..3 {
                let a = t.rot + k as f32 * 1.05;
                p.line_segment([turned(c, a, vec2(-r * 0.9, 0.0)), turned(c, a, vec2(r * 0.9, 0.0))], Stroke::new(1.0, with_alpha(Color32::WHITE, 0.45)));
            }
            p.circle_stroke(c, r, Stroke::new(1.2, Color32::from_rgb(0x2f, 0x55, 0xa8)));
        }
        ToyKind::PaperPlane => {
            let pts = vec![turned(c, t.rot, vec2(r * 1.3, 0.0)), turned(c, t.rot, vec2(-r, -r * 0.7)), turned(c, t.rot, vec2(-r * 0.5, 0.0)), turned(c, t.rot, vec2(-r, r * 0.5))];
            p.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(0xff, 0xfd, 0xf6), Stroke::new(1.0, Color32::from_rgb(0x4a, 0x42, 0x68))));
        }
        ToyKind::Sprite => {
            let side = r * 2.0;
            let to = match tex {
                Some(tx) => contain(Rect::from_center_size(c, vec2(side, side)), tx.size_vec2().x, tx.size_vec2().y),
                None => Rect::from_center_size(c, vec2(side, side)),
            };
            match tex {
                Some(tx) => {
                    let mut m = Mesh::with_texture(tx.id());
                    m.add_rect_with_uv(to, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    m.rotate(Rot2::from_angle(t.rot), c);
                    p.add(egui::Shape::mesh(m));
                }
                None => {
                    p.rect_filled(to, cr(4.0), with_alpha(pal.accent, 0.22));
                }
            }
        }
        ToyKind::Treat => {
            let col = t.colour.as_deref().map(super::play::parse_colour).unwrap_or(pal.accent);
            // A glow, then the colour, then a bright spot.
            p.circle_filled(c, r * 2.6, with_alpha(col, 0.14));
            p.circle_filled(c, r * 1.7, with_alpha(col, 0.28));
            p.circle_filled(c, r, col);
            p.circle_stroke(c, r, Stroke::new(1.2, with_alpha(Color32::WHITE, 0.8)));
            p.circle_filled(c + vec2(-r * 0.3, -r * 0.3), r * 0.28, with_alpha(Color32::WHITE, 0.85));
        }
    }
    if hot && t.kind != ToyKind::Treat {
        p.circle_stroke(c, r + 2.5, Stroke::new(1.5, pal.accent));
    }
}

/// The count of a game of fetch, in a small gold pill above the toy: `x3`. `at` is the middle of its bottom edge.
pub fn paint_rally(p: &egui::Painter, room: Rect, at: Pos2, n: u32) {
    let g = p.layout_no_wrap(format!("x{n}"), egui::FontId::proportional(12.0), Color32::from_rgb(0x4a, 0x35, 0x00));
    let size = vec2(g.size().x + 12.0, g.size().y + 4.0);
    let x = at.x.clamp(room.left() + size.x / 2.0 + 2.0, room.right() - size.x / 2.0 - 2.0);
    let r = Rect::from_min_size(pos2(x - size.x / 2.0, (at.y - size.y).max(room.top() + 2.0)), size);
    p.rect_filled(r.translate(vec2(0.0, 1.0)), cr(size.y / 2.0), with_alpha(Color32::BLACK, 0.2));
    p.rect_filled(r, cr(size.y / 2.0), Color32::from_rgb(0xf5, 0xc5, 0x42));
    p.rect_stroke(r, cr(size.y / 2.0), Stroke::new(1.0, Color32::from_rgb(0xc9, 0x93, 0x10)), StrokeKind::Inside);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_short_dock_draws_the_room_smaller_and_the_pointer_is_carried_back() {
        assert_eq!(fit_scale(300.0), 1.0, "room to spare");
        assert_eq!(fit_scale(ROOM_H), 1.0);
        assert!((fit_scale(ROOM_H * 0.75) - 0.75).abs() < 1e-6);
        assert_eq!(fit_scale(10.0), MIN_SCALE, "never smaller than half");
        assert_eq!(fit_scale(-40.0), MIN_SCALE);
        assert_eq!(fit_scale(f32::NAN), 1.0);
        let map = RoomMap { origin: pos2(40.0, 100.0), k: 0.5 };
        // The corner stays put; a point 100 across on the screen is 200 across in the room.
        assert_eq!(map.unproject(pos2(40.0, 100.0)), pos2(40.0, 100.0));
        assert_eq!(map.unproject(pos2(140.0, 150.0)), pos2(240.0, 200.0));
        // Screen to room and room to screen agree.
        let p = pos2(77.0, 123.0);
        let there = map.transform() * p;
        assert!((map.unproject(there) - p).length() < 1e-4);
        assert_eq!(RoomMap::default().unproject(pos2(5.0, 6.0)), pos2(5.0, 6.0), "full size changes nothing");
    }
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
    fn a_spot_in_the_room_and_a_spot_on_the_screen_are_the_same_place_either_way() {
        let room = Rect::from_min_size(pos2(40.0, 100.0), vec2(300.0, ROOM_H));
        for (x, y) in [(0.0, 0.0), (120.0, 30.0), (300.0, 168.0)] {
            let (lx, ly) = local_of(room, screen_of(room, x, y));
            assert!((lx - x).abs() < 1e-4 && (ly - y).abs() < 1e-4);
        }
        // The floor line his feet stand on is the top of the floor.
        assert_eq!(screen_of(room, 0.0, 0.0).y, room.bottom() - 16.0);
    }

    #[test]
    fn the_room_is_tall_enough_for_him_to_stand_on_his_desk() {
        assert_eq!(ROOM_H, 184.0);
        // 96 pixels of him on a desk 22 high, under the ceiling.
        assert!(96.0 + super::super::physics::DESK_Y < ROOM_H - 16.0);
    }

    #[test]
    fn he_stays_clear_of_the_walls_by_half_his_width() {
        let room = Rect::from_min_size(pos2(10.0, 0.0), vec2(300.0, ROOM_H));
        assert_eq!(x_of(room, 0.0), 10.0 + HALF);
        assert_eq!(x_of(room, 1.0), 310.0 - HALF);
        assert!(x_of(room, Spot::Bed.x()) < x_of(room, Spot::Window.x()) && x_of(room, Spot::Desk.x()) < x_of(room, Spot::Bowl.x()));
    }
}
