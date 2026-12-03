//! The props, the hourglass and the doodle card, painted with plain shapes (`room.rs` does the room itself). Everything keeps to the room's
//! own measure: a prop stands on the floor line, and `x_of` says how far along the room it is. Drawn after the room and before him, so he
//! stands in front of them. With Reduce motion on nothing here moves: the lights don't twinkle, the steam doesn't rise.

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

use super::doodle_recipes::{self as recipes, Line};
use super::potter::Spot;
use super::props::{self, PropId};
use super::room::x_of;
use crate::app::dock::view::cr;
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;

/// The floor line his feet stand on.
fn floor_y(room: Rect) -> f32 {
    room.bottom() - 16.0
}

/// The top of the desk.
fn desk_top(room: Rect) -> f32 {
    floor_y(room) - 22.0
}

const TERRACOTTA: Color32 = Color32::from_rgb(0xc8, 0x77, 0x4a);
const LEAF: Color32 = Color32::from_rgb(0x4f, 0xa8, 0x5a);
const PAPER: Color32 = Color32::from_rgb(0xff, 0xfd, 0xf6);

/// Where each prop is, on the screen, so a hover can say what it is. Only the ones that stand in the room.
pub fn rect_of(p: PropId, room: Rect) -> Option<Rect> {
    let fy = floor_y(room);
    let x = x_of(room, p.x());
    match p {
        PropId::PottedSprout => Some(Rect::from_min_max(pos2(x - 10.0, fy - 30.0), pos2(x + 10.0, fy))),
        PropId::PaperPlane => Some(Rect::from_center_size(pos2(x, fy - 4.0), vec2(26.0, 12.0))),
        PropId::SketchbookStack => Some(Rect::from_min_max(pos2(x - 15.0, fy - 17.0), pos2(x + 15.0, fy))),
        PropId::MiniEasel => Some(Rect::from_min_max(pos2(x - 17.0, fy - 40.0), pos2(x + 17.0, fy))),
        PropId::CosyRug => Some(Rect::from_center_size(pos2(x, room.bottom() - 8.0), vec2(96.0, 12.0))),
        PropId::TeaMug => Some(Rect::from_center_size(pos2(x_of(room, Spot::Desk.x()) - 22.0, desk_top(room) - 5.0), vec2(16.0, 14.0))),
        PropId::FairyLights => Some(Rect::from_min_max(pos2(room.left() + 6.0, room.top()), pos2(room.right() - 6.0, room.top() + 12.0))),
        _ => None,
    }
}

/// The rug, and the lights along the top: behind everything else.
pub fn paint_back(p: &Painter, pal: &Palette, room: Rect, placed: &[PropId], t: f32, reduced: bool) {
    let clip = p.with_clip_rect(room);
    if placed.contains(&PropId::CosyRug) {
        let c = pos2(x_of(room, PropId::CosyRug.x()), room.bottom() - 8.0);
        clip.add(Shape::ellipse_filled(c, vec2(46.0, 6.0), with_alpha(pal.accent, 0.38)));
        clip.add(Shape::ellipse_stroke(c, vec2(40.0, 4.2), Stroke::new(1.0, with_alpha(pal.text, 0.2))));
        clip.add(Shape::ellipse_stroke(c, vec2(27.0, 2.8), Stroke::new(1.0, with_alpha(PAPER, 0.5))));
        for dx in [-48.0, 48.0] {
            clip.line_segment([c + vec2(dx, -1.0), c + vec2(dx + dx.signum() * 4.0, 1.0)], Stroke::new(1.0, with_alpha(pal.text, 0.25)));
        }
    }
    if placed.contains(&PropId::FairyLights) {
        paint_lights(&clip, pal, room, t, reduced);
    }
}

fn paint_lights(p: &Painter, pal: &Palette, room: Rect, t: f32, reduced: bool) {
    let (x0, x1) = (room.left() + 4.0, room.right() - 4.0);
    let sag = |k: f32| room.top() + 4.0 + 9.0 * (k * std::f32::consts::PI).sin();
    let wire: Vec<Pos2> = (0..=28).map(|i| {
        let k = i as f32 / 28.0;
        pos2(x0 + (x1 - x0) * k, sag(k))
    }).collect();
    p.add(Shape::line(wire, Stroke::new(1.0, with_alpha(pal.text, 0.35))));
    let cols = [Color32::from_rgb(0xff, 0x9e, 0xb5), Color32::from_rgb(0xff, 0xd7, 0x6a), Color32::from_rgb(0x9a, 0xe6, 0xb4), Color32::from_rgb(0x8f, 0xc9, 0xff)];
    let n = ((x1 - x0) / 22.0).floor().max(3.0) as usize;
    for i in 0..n {
        let k = (i as f32 + 0.5) / n as f32;
        let c = pos2(x0 + (x1 - x0) * k, sag(k) + 3.5);
        let twinkle = if reduced { 0.85 } else { 0.7 + 0.3 * (t * 1.6 + i as f32 * 1.7).sin() };
        let col = cols[i % cols.len()];
        p.circle_filled(c, 6.0, with_alpha(col, 0.14 * twinkle));
        p.circle_filled(c, 3.0, with_alpha(col, 0.55 + 0.45 * twinkle));
        p.circle_filled(c + vec2(-0.8, -0.8), 1.0, with_alpha(Color32::WHITE, 0.8));
    }
}

/// The things that stand on the floor and the desk, in front of the room and behind him.
#[allow(clippy::too_many_arguments)]
pub fn paint_front(p: &Painter, pal: &Palette, room: Rect, placed: &[PropId], days: f64, plane_out: bool, t: f32, reduced: bool) {
    let clip = p.with_clip_rect(room);
    let fy = floor_y(room);
    if placed.contains(&PropId::PottedSprout) {
        paint_sprout(&clip, room, days, t, reduced);
    }
    if placed.contains(&PropId::SketchbookStack) {
        let x = x_of(room, PropId::SketchbookStack.x());
        let books = [(30.0, 6.0, Color32::from_rgb(0x6c, 0x8f, 0xd8), -1.0), (26.0, 5.0, Color32::from_rgb(0xe0, 0x9a, 0x5a), 1.5), (22.0, 5.0, Color32::from_rgb(0x7f, 0xb8, 0x8a), -0.5)];
        let mut y = fy;
        for (w, h, col, dx) in books {
            let r = Rect::from_min_max(pos2(x - w / 2.0 + dx, y - h), pos2(x + w / 2.0 + dx, y));
            clip.rect_filled(r, cr(1.5), col);
            clip.rect_filled(Rect::from_min_max(r.left_top() + vec2(0.0, 1.0), pos2(r.left() + 3.0, r.bottom() - 1.0)), 0.0, with_alpha(Color32::BLACK, 0.18));
            clip.line_segment([pos2(r.left() + 5.0, r.center().y), pos2(r.right() - 2.0, r.center().y)], Stroke::new(1.0, with_alpha(PAPER, 0.7)));
            clip.rect_stroke(r, cr(1.5), Stroke::new(1.0, with_alpha(pal.text, 0.3)), StrokeKind::Inside);
            y -= h;
        }
    }
    if placed.contains(&PropId::MiniEasel) {
        paint_easel(&clip, pal, room);
    }
    if placed.contains(&PropId::PaperPlane) && !plane_out {
        let c = pos2(x_of(room, PropId::PaperPlane.x()), fy - 2.5);
        let pts = vec![c + vec2(12.0, -1.0), c + vec2(-9.0, -5.0), c + vec2(-4.0, 0.5), c + vec2(-9.0, 3.0)];
        clip.add(Shape::convex_polygon(pts, PAPER, Stroke::new(1.0, Color32::from_rgb(0x4a, 0x42, 0x68))));
        clip.line_segment([c + vec2(-4.0, 0.5), c + vec2(10.0, -1.0)], Stroke::new(1.0, with_alpha(Color32::from_rgb(0x4a, 0x42, 0x68), 0.5)));
    }
    if placed.contains(&PropId::TeaMug) {
        paint_mug(&clip, pal, room, t, reduced);
    }
}

fn paint_sprout(p: &Painter, room: Rect, days: f64, t: f32, reduced: bool) {
    let (leaves, flower) = props::sprout_growth(days);
    let x = x_of(room, PropId::PottedSprout.x());
    let fy = floor_y(room);
    let pot = vec![pos2(x - 7.0, fy - 10.0), pos2(x + 7.0, fy - 10.0), pos2(x + 5.0, fy), pos2(x - 5.0, fy)];
    let sway = if reduced { 0.0 } else { (t * 1.1).sin() * 0.8 };
    let height = 8.0 + leaves as f32 * 2.2;
    let top = pos2(x + sway, fy - 10.0 - height);
    p.line_segment([pos2(x, fy - 10.0), top], Stroke::new(1.6, LEAF));
    for i in 0..leaves {
        let k = (i as f32 + 1.0) / (leaves as f32 + 1.0);
        let at = pos2(x + sway * k, fy - 10.0 - height * k);
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        p.add(Shape::ellipse_filled(at + vec2(side * 4.0, -1.0), vec2(4.2, 2.0), LEAF));
    }
    if flower {
        for a in 0..5 {
            let ang = a as f32 * std::f32::consts::TAU / 5.0;
            p.circle_filled(top + vec2(ang.cos() * 3.0, ang.sin() * 3.0 - 2.0), 2.0, Color32::from_rgb(0xff, 0x9e, 0xb5));
        }
        p.circle_filled(top + vec2(0.0, -2.0), 1.7, Color32::from_rgb(0xff, 0xd7, 0x6a));
    } else {
        p.add(Shape::ellipse_filled(top + vec2(0.0, -1.5), vec2(2.0, 3.2), LEAF));
    }
    p.add(Shape::convex_polygon(pot, TERRACOTTA, Stroke::new(1.0, with_alpha(Color32::BLACK, 0.3))));
    p.rect_filled(Rect::from_min_max(pos2(x - 8.0, fy - 12.5), pos2(x + 8.0, fy - 9.5)), cr(1.5), Color32::from_rgb(0xd9, 0x8a, 0x5c));
}

fn paint_easel(p: &Painter, pal: &Palette, room: Rect) {
    let x = x_of(room, PropId::MiniEasel.x());
    let fy = floor_y(room);
    let wood = Color32::from_rgb(0xa8, 0x7a, 0x4e);
    let top = pos2(x, fy - 36.0);
    for dx in [-14.0, 14.0] {
        p.line_segment([top, pos2(x + dx, fy)], Stroke::new(2.0, wood));
    }
    p.line_segment([pos2(x - 4.0, fy), top + vec2(0.0, 6.0)], Stroke::new(1.6, with_alpha(wood, 0.8)));
    let board = Rect::from_center_size(pos2(x, fy - 25.0), vec2(26.0, 20.0));
    p.rect_filled(board.translate(vec2(0.0, 1.5)), cr(2.0), with_alpha(Color32::BLACK, 0.18));
    p.rect_filled(board, cr(2.0), PAPER);
    // His little picture: a sun coming up over a hill.
    let art = board.shrink(3.0);
    p.rect_filled(art, 0.0, Color32::from_rgb(0xcf, 0xe6, 0xff));
    p.circle_filled(art.center_bottom() + vec2(3.0, -4.0), 3.2, Color32::from_rgb(0xff, 0xc8, 0x57));
    p.add(Shape::convex_polygon(vec![art.left_bottom(), art.left_bottom() + vec2(7.0, -5.0), art.left_bottom() + vec2(14.0, -2.0), art.right_bottom() + vec2(0.0, -3.0), art.right_bottom()], Color32::from_rgb(0x7f, 0xb8, 0x8a), Stroke::NONE));
    p.rect_stroke(board, cr(2.0), Stroke::new(1.0, with_alpha(pal.text, 0.35)), StrokeKind::Inside);
    p.line_segment([pos2(x - 14.0, fy - 14.0), pos2(x + 14.0, fy - 14.0)], Stroke::new(1.6, wood));
}

fn paint_mug(p: &Painter, pal: &Palette, room: Rect, t: f32, reduced: bool) {
    let x = x_of(room, Spot::Desk.x()) - 22.0;
    let top = desk_top(room);
    let body = Rect::from_min_max(pos2(x - 4.5, top - 9.0), pos2(x + 4.5, top));
    p.rect_filled(body, egui::CornerRadius { nw: 1, ne: 1, sw: 3, se: 3 }, Color32::from_rgb(0xe8, 0x6f, 0x6f));
    p.add(Shape::ellipse_stroke(pos2(x + 6.0, top - 4.5), vec2(2.8, 3.0), Stroke::new(1.3, Color32::from_rgb(0xe8, 0x6f, 0x6f))));
    p.line_segment([pos2(x - 4.0, top - 6.5), pos2(x + 4.0, top - 6.5)], Stroke::new(1.0, with_alpha(PAPER, 0.7)));
    p.rect_stroke(body, cr(2.0), Stroke::new(1.0, with_alpha(pal.text, 0.3)), StrokeKind::Inside);
    // Steam, curling up and fading.
    for k in 0..2 {
        let phase = if reduced { 0.3 + k as f32 * 0.3 } else { ((t * 0.5 + k as f32 * 0.5) % 1.0).abs() };
        let wob = if reduced { 0.0 } else { (t * 2.0 + k as f32).sin() * 1.2 };
        let c = pos2(x - 1.5 + k as f32 * 3.0 + wob, top - 11.0 - 9.0 * phase);
        p.circle_filled(c, 1.3 + phase, with_alpha(pal.text, 0.22 * (1.0 - phase)));
    }
}

/// The hourglass that sits by his desk during a focus sprint. `done` is how much of the sand has run through, 0 to 1.
pub fn paint_hourglass(p: &Painter, pal: &Palette, room: Rect, done: f32) {
    let clip = p.with_clip_rect(room);
    let x = x_of(room, Spot::Desk.x()) - 38.0;
    let fy = floor_y(room);
    let (w, h) = (11.0, 22.0);
    let wood = Color32::from_rgb(0xa8, 0x7a, 0x4e);
    let sand = Color32::from_rgb(0xf0, 0xc2, 0x4e);
    let top = fy - h - 3.0;
    let mid = pos2(x, top + 3.0 + h / 2.0);
    let glass = with_alpha(Color32::from_rgb(0xcf, 0xe6, 0xff), 0.55);
    let upper = vec![pos2(x - w / 2.0, top + 3.0), pos2(x + w / 2.0, top + 3.0), mid + vec2(0.0, 0.0)];
    let lower = vec![mid, pos2(x + w / 2.0, fy - 3.0), pos2(x - w / 2.0, fy - 3.0)];
    clip.add(Shape::convex_polygon(upper.clone(), glass, Stroke::new(1.0, with_alpha(pal.text, 0.4))));
    clip.add(Shape::convex_polygon(lower.clone(), glass, Stroke::new(1.0, with_alpha(pal.text, 0.4))));
    // The sand: what is left on top, and what has fallen below.
    let d = done.clamp(0.0, 1.0);
    let left = 1.0 - d;
    if left > 0.01 {
        let k = left.sqrt();
        let y = top + 3.0 + (h / 2.0) * (1.0 - k);
        let half = (w / 2.0) * k;
        clip.add(Shape::convex_polygon(vec![pos2(x - half, y), pos2(x + half, y), mid], sand, Stroke::NONE));
    }
    if d > 0.01 {
        let k = d.sqrt();
        let y = fy - 3.0 - (h / 2.0) * k;
        let half = (w / 2.0) * (0.35 + 0.65 * k);
        clip.add(Shape::convex_polygon(vec![pos2(x - half, y), pos2(x + half, y), pos2(x + w / 2.0, fy - 3.0), pos2(x - w / 2.0, fy - 3.0)], sand, Stroke::NONE));
    }
    if d > 0.0 && d < 1.0 {
        clip.line_segment([mid, pos2(x, fy - 3.0 - (h / 2.0) * d.sqrt())], Stroke::new(0.8, sand));
    }
    for y in [top + 1.5, fy - 1.5] {
        clip.rect_filled(Rect::from_center_size(pos2(x, y), vec2(w + 4.0, 3.0)), cr(1.5), wood);
    }
}

/// The hourglass's place on the screen, for a hover.
pub fn hourglass_rect(room: Rect) -> Rect {
    Rect::from_center_size(pos2(x_of(room, Spot::Desk.x()) - 38.0, floor_y(room) - 14.0), vec2(18.0, 28.0))
}

/// Where his doodle card hangs: on the wall at the right, clear of the door.
pub fn card_rect(room: Rect) -> Rect {
    let size = vec2(56.0, 60.0);
    Rect::from_min_size(pos2(room.right() - 28.0 - size.x, room.top() + 8.0), size)
}

/// His doodle card with what he has drawn so far, and a pencil tip where he is.
pub fn paint_card(p: &Painter, pal: &Palette, card: Rect, drawn: &[Line], pencils: &[String; 4], tip: Option<(f32, f32)>, reduced: bool, t: f32) {
    p.rect_filled(card.translate(vec2(0.0, 2.0)), cr(3.0), with_alpha(Color32::BLACK, 0.2));
    p.rect_filled(card, cr(3.0), PAPER);
    p.rect_stroke(card, cr(3.0), Stroke::new(1.5, with_alpha(pal.text, 0.35)), StrokeKind::Inside);
    // A bit of tape at the top.
    p.rect_filled(Rect::from_center_size(card.center_top() + vec2(0.0, 1.0), vec2(16.0, 6.0)), 0.0, Color32::from_rgba_unmultiplied(0xf2, 0xe0, 0x9a, 200));
    let art = Rect::from_min_size(card.min + vec2(4.0, 6.0), vec2(card.width() - 8.0, card.width() - 8.0));
    let k = art.width() / recipes::CARD;
    let at = |(x, y): (f32, f32)| pos2(art.left() + x * k, art.top() + y * k);
    for line in drawn {
        let col = super::play::parse_colour(&pencils[(line.ink as usize).min(3)]);
        let pts: Vec<Pos2> = line.pts.iter().map(|q| at(*q)).collect();
        p.add(Shape::line(pts, Stroke::new(if line.bold { 1.8 } else { 1.3 }, col)));
    }
    if let Some(tp) = tip {
        let c = at(tp);
        let bob = if reduced { 0.0 } else { (t * 9.0).sin() * 0.6 };
        // A pencil resting on the line it is drawing.
        p.line_segment([c, c + vec2(5.0, -5.0 + bob)], Stroke::new(2.0, Color32::from_rgb(0xf5, 0xc5, 0x42)));
        p.circle_filled(c, 1.0, pal.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::more6::pet::props::PROPS;
    use crate::app::more6::pet::room::ROOM_H;

    fn room(w: f32) -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(w, ROOM_H))
    }

    #[test]
    fn every_prop_that_stands_in_the_room_is_inside_it_at_any_width() {
        for w in [220.0, 300.0, 420.0, 700.0] {
            let r = room(w);
            for p in PROPS {
                if let Some(pr) = rect_of(p, r) {
                    assert!(r.expand(1.0).contains_rect(pr), "{p:?} at {w}: {pr:?} in {r:?}");
                }
            }
            assert!(r.contains_rect(hourglass_rect(r)) && r.contains_rect(card_rect(r)));
        }
    }

    #[test]
    fn the_card_hangs_clear_of_the_door_and_the_hourglass_clear_of_the_desk() {
        let r = room(300.0);
        let door = Rect::from_min_max(pos2(r.right() - 22.0, r.bottom() - 16.0 - 58.0), pos2(r.right() - 2.0, r.bottom() - 16.0));
        assert!(!card_rect(r).intersects(door));
        let desk = Rect::from_center_size(pos2(x_of(r, Spot::Desk.x()), r.bottom() - 16.0 - 11.0), vec2(54.0, 22.0));
        assert!(!hourglass_rect(r).intersects(desk));
    }

    #[test]
    fn the_props_do_not_sit_on_top_of_each_other_when_the_room_is_wide_enough() {
        let r = room(420.0);
        let stand = [PropId::PottedSprout, PropId::PaperPlane, PropId::SketchbookStack, PropId::MiniEasel];
        for (i, a) in stand.iter().enumerate() {
            for b in &stand[i + 1..] {
                assert!(!rect_of(*a, r).unwrap().intersects(rect_of(*b, r).unwrap()), "{a:?} and {b:?}");
            }
        }
    }
}
