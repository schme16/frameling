//! What can be seen in and around Quill's window: the sky behind the glass (colours, sun, moon, stars, clouds, rain, snow, fireflies), whoever
//! has dropped by, a ripple where you tapped it, the shaft of sun that lands on his floor, the tint the time of day puts over the room, and
//! the desk lamp with its warm glow. All plain shapes, so it is sharp at any size and there are no picture files.
//!
//! Everything is a function of the sky (`sky.rs`) and the visitor (`visitor.rs`) plus a clock in seconds, and the clock does not move with
//! Reduce motion on: the sky is still, with no rain falling, no stars twinkling and nobody at the glass.

use egui::{epaint::Vertex, pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke};

use super::potter::Spot;
use super::room::x_of;
use super::sky::{daylight, Rgb, SkyState, Weather};
use super::visitor::{Pose, Visitor, VisitorKind};
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;

/// How big the window is, glass and frame.
pub const WINDOW: egui::Vec2 = egui::Vec2::new(64.0, 50.0);
const FRAME: f32 = 3.5;
/// How long a tap's ripple takes to fade, in seconds.
pub const RIPPLE_S: f32 = 0.9;

/// Where the window is in his room, frame and all.
pub fn window_rect(room: Rect) -> Rect {
    Rect::from_min_size(pos2(x_of(room, Spot::Window.x()) - WINDOW.x / 2.0, room.top() + 10.0), WINDOW)
}

/// The glass.
pub fn glass_rect(room: Rect) -> Rect {
    window_rect(room).shrink(FRAME)
}

/// The top of the floor.
fn floor_y(room: Rect) -> f32 {
    room.bottom() - 16.0
}

/// The lamp on his desk, for pressing: its stem and shade.
pub fn lamp_rect(room: Rect) -> Rect {
    let c = lamp_at(room);
    Rect::from_min_max(c + vec2(-12.0, -21.0), c + vec2(9.0, 3.0))
}

/// Where the lamp stands (the middle of its foot), at the end of the desk.
fn lamp_at(room: Rect) -> Pos2 {
    pos2(x_of(room, Spot::Desk.x()) + 18.0, floor_y(room) - 22.0)
}

fn rgb(c: Rgb, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// A number from 0 to 1 that is the same every time for the same two inputs: where each star, cloud and flake goes.
fn hash(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9e37_79b1) ^ salt.wrapping_mul(0x85eb_ca6b).wrapping_add(0x1234_5679);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297a_2d39);
    x ^= x >> 15;
    (x >> 8) as f32 / 16_777_216.0
}

/// How much of what the sky is showing is rain or snow, 0 to 1 (the weather before it counts for as much as is left of it).
fn wetness(sky: &SkyState) -> f32 {
    let wet = |w: Weather| matches!(w, Weather::Rain | Weather::Snow);
    let (now, before) = if sky.weather == sky.before { (1.0, 0.0) } else { (1.0 - sky.fade, sky.fade) };
    (if wet(sky.weather) { now } else { 0.0 } + if wet(sky.before) { before } else { 0.0 }).clamp(0.0, 1.0)
}

/// How the clouds are lit: white by day, warm at the edges of it, dim at night, grey under rain.
fn cloud_colour(sky: &SkyState) -> Color32 {
    let day = [248.0, 250.0, 253.0];
    let warm = [255.0, 214.0, 172.0];
    let night = [72.0, 78.0, 124.0];
    let grey = [158.0, 166.0, 180.0];
    let edge = (1.0 - (sky.daylight * 2.0 - 1.0).abs()).clamp(0.0, 1.0) * if (5.0..8.5).contains(&sky.hour) || sky.hour > 16.0 { 1.0 } else { 0.0 };
    let mut c = mix(night, day, sky.daylight);
    c = mix(c, warm, edge * 0.7 * (1.0 - sky.daylight * 0.3));
    rgb(mix(c, mix(grey, night, 1.0 - sky.daylight), wetness(sky) * 0.8), 0.95)
}

/// A fuzzy cloud: three puffs and a flat bottom.
fn cloud(p: &Painter, at: Pos2, s: f32, col: Color32) {
    p.circle_filled(at + vec2(-4.5 * s, 0.6 * s), 3.2 * s, col);
    p.circle_filled(at + vec2(0.0, -1.6 * s), 4.2 * s, col);
    p.circle_filled(at + vec2(5.0 * s, 0.4 * s), 3.4 * s, col);
    p.rect_filled(Rect::from_center_size(at + vec2(0.3 * s, 1.8 * s), vec2(15.0 * s, 3.4 * s)), 1.7 * s, col);
}

/// A vertical gradient across a rectangle.
fn gradient(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    let v = |pos: Pos2, color: Color32| Vertex { pos, uv: egui::epaint::WHITE_UV, color };
    m.vertices = vec![v(r.left_top(), top), v(r.right_top(), top), v(r.right_bottom(), bottom), v(r.left_bottom(), bottom)];
    m.indices = vec![0, 1, 2, 0, 2, 3];
    p.add(Shape::mesh(m));
}

/// A soft round glow: `colour` at the middle fading to nothing at `radius`.
fn glow(p: &Painter, at: Pos2, radius: f32, colour: Color32) {
    let mut m = Mesh::default();
    let v = |pos: Pos2, color: Color32| Vertex { pos, uv: egui::epaint::WHITE_UV, color };
    m.vertices.push(v(at, colour));
    let n = 28;
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        m.vertices.push(v(at + vec2(a.cos(), a.sin()) * radius, Color32::TRANSPARENT));
    }
    for i in 0..n {
        m.indices.extend_from_slice(&[0, 1 + i as u32, 1 + ((i + 1) % n) as u32]);
    }
    p.add(Shape::mesh(m));
}

/// What the window is told to show.
pub struct WindowView<'a> {
    pub sky: &'a SkyState,
    pub visitor: Option<&'a Visitor>,
    /// Where it was tapped (across and down the glass, 0 to 1) and how long ago, in seconds.
    pub tap: Option<((f32, f32), f32)>,
    /// Seconds on the window's own clock, which stops with Reduce motion.
    pub t: f32,
    /// Reduce motion: still, with nothing falling, twinkling or flying by.
    pub reduced: bool,
}

/// The window: sky, weather, visitor, frame and sill.
pub fn paint_window(p: &Painter, pal: &Palette, room: Rect, v: &WindowView) {
    let w = window_rect(room);
    let g = glass_rect(room);
    let sky = v.sky;
    // The frame, then the sky inside it.
    let frame = with_alpha(pal.muted, 0.5);
    p.rect_filled(w, 5.0, pal.line);
    p.rect_filled(w, 5.0, frame);
    let clip = p.with_clip_rect(g);
    gradient(&clip, g, rgb(sky.top, 1.0), rgb(sky.bottom, 1.0));
    let at = |x: f32, y: f32| pos2(g.left() + x * g.width(), g.top() + y * g.height());
    let t = if v.reduced { 0.0 } else { v.t };
    // Stars, twinkling.
    if sky.stars > 0.02 {
        for i in 0..16u32 {
            let (x, y) = (hash(i, 1), hash(i, 2) * 0.7);
            let tw = if v.reduced { 0.8 } else { 0.55 + 0.45 * (t * (0.9 + hash(i, 3)) + i as f32 * 2.1).sin() };
            let r = 0.7 + hash(i, 4) * 0.7;
            clip.circle_filled(at(x, y), r, Color32::from_white_alpha((sky.stars * tw * 235.0) as u8));
        }
    }
    // The sun, redder as it gets low.
    if let Some((sx, sy)) = sky.sun {
        let low = ((sy - 0.45) / 0.4).clamp(0.0, 1.0);
        let col = mix([255.0, 240.0, 176.0], [255.0, 150.0, 80.0], low);
        let dim = (1.0 - 0.6 * sky.cloud_cover * 0.5) * (1.0 - 0.9 * wetness(sky));
        glow(&clip, at(sx, sy), 13.0, rgb(col, 0.35 * dim));
        clip.circle_filled(at(sx, sy), 5.4, rgb(col, 0.95 * dim));
    }
    // The moon: a pale disc with a bite out of it, the bite the colour of the sky behind.
    if let Some((mx, my)) = sky.moon {
        let seen = 1.0 - 0.75 * sky.cloud_cover;
        let behind = mix(sky.top, sky.bottom, my);
        clip.circle_filled(at(mx, my), 5.2, rgb([242.0, 238.0, 214.0], seen));
        clip.circle_filled(at(mx, my) + vec2(2.6, -1.6), 4.6, rgb(behind, 1.0));
    }
    // Fireflies on a warm night.
    if sky.fireflies > 0.02 && !v.reduced {
        for i in 0..7u32 {
            let x = 0.12 + 0.76 * hash(i, 11) + 0.1 * (t * 0.45 + i as f32 * 1.3).sin();
            let y = 0.5 + 0.38 * hash(i, 12) + 0.07 * (t * 0.63 + i as f32 * 2.7).cos();
            let blink = (0.5 + 0.5 * (t * (1.4 + hash(i, 13)) + i as f32 * 3.0).sin()).powi(3);
            let a = sky.fireflies * blink;
            glow(&clip, at(x, y), 4.5, rgb([255.0, 232.0, 110.0], 0.4 * a));
            clip.circle_filled(at(x, y), 0.9, rgb([255.0, 244.0, 170.0], a));
        }
    }
    // Clouds, drifting.
    let n = (sky.cloud_cover * 6.0).round() as u32;
    let col = cloud_colour(sky);
    for i in 0..n {
        let speed = 0.55 + 0.9 * hash(i, 21);
        let travel = if v.reduced { 0.0 } else { sky.cloud_drift * speed };
        let x = -0.3 + 1.6 * ((hash(i, 22) + travel).rem_euclid(1.0));
        let y = 0.14 + 0.5 * hash(i, 23);
        cloud(&clip, at(x, y), 0.55 + 0.5 * hash(i, 24), col);
    }
    // Weather: the one that is ending fades away as the new one comes in.
    let (now_a, before_a) = if sky.weather == sky.before { (1.0, 0.0) } else { (1.0 - sky.fade, sky.fade) };
    for (wx, a) in [(sky.weather, now_a), (sky.before, before_a)] {
        if a > 0.02 {
            precip(&clip, g, wx, a, sky, t, v.reduced);
        }
    }
    // Whoever has dropped by.
    if let Some(vis) = v.visitor.filter(|_| !v.reduced) {
        paint_visitor(&clip, g, vis, sky);
    }
    // A tap leaves a ring on the glass.
    if let Some(((tx, ty), age)) = v.tap.filter(|(_, a)| (0.0..RIPPLE_S).contains(a)) {
        let k = age / RIPPLE_S;
        let c = at(tx, ty);
        clip.circle_stroke(c, 2.0 + 20.0 * (1.0 - (1.0 - k) * (1.0 - k)), Stroke::new(1.4, Color32::from_white_alpha(((1.0 - k) * 190.0) as u8)));
        clip.circle_stroke(c, 1.0 + 11.0 * k, Stroke::new(1.0, Color32::from_white_alpha(((1.0 - k) * 120.0) as u8)));
    }
    // A bit of shine across the glass.
    let shine = Color32::from_white_alpha(18);
    p.add(Shape::convex_polygon(vec![g.left_top() + vec2(5.0, 0.0), g.left_top() + vec2(15.0, 0.0), g.left_bottom() + vec2(3.0, 0.0), g.left_bottom() + vec2(-7.0, 0.0)].into_iter().map(|q| pos2(q.x.max(g.left()), q.y)).collect(), shine, Stroke::NONE));
    // The bars between the panes, and the frame's own edge.
    for st in [pal.line, frame] {
        p.line_segment([pos2(w.center().x, g.top()), pos2(w.center().x, g.bottom())], Stroke::new(3.0, st));
        p.line_segment([pos2(g.left(), w.center().y), pos2(g.right(), w.center().y)], Stroke::new(3.0, st));
    }
    p.rect_stroke(w.shrink(1.5), 5.0, Stroke::new(3.0, pal.line), egui::StrokeKind::Inside);
    p.rect_stroke(w.shrink(1.5), 5.0, Stroke::new(3.0, frame), egui::StrokeKind::Inside);
    // The sill.
    let sill = Rect::from_min_max(pos2(w.left() - 4.0, w.bottom() - 1.0), pos2(w.right() + 4.0, w.bottom() + 3.5));
    p.rect_filled(sill, 2.0, pal.line);
    p.rect_filled(sill, 2.0, frame);
    p.line_segment([sill.left_top() + vec2(2.0, 0.5), sill.right_top() + vec2(-2.0, 0.5)], Stroke::new(1.0, with_alpha(pal.text, 0.12)));
}

/// Rain streaks or snowflakes at `alpha`.
fn precip(p: &Painter, g: Rect, w: Weather, alpha: f32, sky: &SkyState, t: f32, reduced: bool) {
    let at = |x: f32, y: f32| pos2(g.left() + x * g.width(), g.top() + y * g.height());
    match w {
        Weather::Rain => {
            let slant = 0.05 + 0.1 * sky.wind;
            for i in 0..26u32 {
                let speed = 0.9 + 0.7 * hash(i, 31);
                let fall = if reduced { hash(i, 32) } else { (hash(i, 32) + t * speed).rem_euclid(1.0) };
                let (y, x) = (-0.15 + 1.3 * fall, hash(i, 33) * 1.3 - 0.1 - slant * fall);
                let len = 0.16;
                let c = rgb([214.0, 228.0, 248.0], 0.85 * alpha);
                p.line_segment([at(x, y), at(x - slant * len * 2.0, y + len)], Stroke::new(1.3, c));
            }
        }
        Weather::Snow => {
            for i in 0..22u32 {
                let speed = 0.07 + 0.09 * hash(i, 41);
                let fall = if reduced { hash(i, 42) } else { (hash(i, 42) + t * speed).rem_euclid(1.0) };
                let sway = if reduced { 0.0 } else { 0.03 * (t * (0.7 + hash(i, 43)) + i as f32).sin() };
                let (y, x) = (-0.05 + 1.1 * fall, hash(i, 44) + sway - 0.12 * sky.wind * fall);
                p.circle_filled(at(x, y), 0.9 + 0.9 * hash(i, 45), Color32::from_white_alpha((alpha * 235.0) as u8));
            }
        }
        _ => {}
    }
}

/// One visitor, in the glass.
fn paint_visitor(p: &Painter, g: Rect, v: &Visitor, sky: &SkyState) {
    let pose = v.pose();
    let c = pos2(g.left() + pose.x * g.width(), g.top() + pose.y * g.height());
    match v.kind {
        VisitorKind::Bird => bird(p, c, &pose),
        VisitorKind::Butterfly => butterfly(p, c, &pose),
        VisitorKind::Leaf => leaf(p, c, &pose, sky.warm),
    }
}

/// A small pixel bird, two pixels to a pixel, standing on `c` (the middle of its feet) when it sits and centred on it when it flies.
fn bird(p: &Painter, c: Pos2, pose: &Pose) {
    // H head, E eye, Y beak, B back, R breast, W wing, T tail. Facing right.
    const SIT: [&str; 6] = ["...HHH..", "..HHEHYY", "TBBBBBR.", "TBWWBRR.", ".BWWBRR.", "..BBBB.."];
    const UP: [&str; 6] = ["WW.HHH..", ".WWHEHYY", "TBBBBBR.", "TBBBBRR.", ".BBBBRR.", "..BBBB.."];
    const DOWN: [&str; 6] = ["...HHH..", "..HHEHYY", "TBBBBBR.", "TWWWWBR.", ".WWWWBR.", "WW.BBB.."];
    let rows: &[&str; 6] = if pose.sitting || pose.flap < 0.25 {
        &SIT
    } else if pose.flap < 0.6 {
        &UP
    } else {
        &DOWN
    };
    let px = 2.0;
    let (wd, ht) = (8.0 * px, 6.0 * px);
    let origin = if pose.sitting { pos2(c.x - wd / 2.0, c.y - ht - 1.0) } else { pos2(c.x - wd / 2.0, c.y - ht / 2.0) };
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().take(8).enumerate() {
            let col = match ch {
                'H' => Color32::from_rgb(0x9c, 0x66, 0x3e),
                'E' => Color32::from_rgb(0x2a, 0x25, 0x40),
                'Y' => Color32::from_rgb(0xf5, 0xb0, 0x3a),
                'B' => Color32::from_rgb(0x9c, 0x66, 0x3e),
                'R' => Color32::from_rgb(0xf2, 0x62, 0x34),
                'W' => Color32::from_rgb(0x6a, 0x40, 0x2a),
                'T' => Color32::from_rgb(0x6a, 0x40, 0x2a),
                _ => continue,
            };
            let col_x = if pose.right { x as f32 } else { 7.0 - x as f32 };
            p.rect_filled(Rect::from_min_size(origin + vec2(col_x * px, y as f32 * px), vec2(px, px)), 0.0, col);
        }
    }
    if pose.sitting {
        let feet = Color32::from_rgb(0xf5, 0xb0, 0x3a);
        for dx in [-2.0, 1.0] {
            p.rect_filled(Rect::from_min_size(pos2(c.x + dx, c.y - 1.0), vec2(1.0, 1.0)), 0.0, feet);
        }
    }
}

/// A butterfly: two pairs of wings that open and close.
fn butterfly(p: &Painter, c: Pos2, pose: &Pose) {
    let open = (pose.flap * std::f32::consts::TAU).sin().abs();
    let wing = 1.0 + 3.4 * open;
    let top = Color32::from_rgb(0xf2, 0x8a, 0x2e);
    let low = Color32::from_rgb(0xd8, 0x5a, 0xa8);
    for s in [-1.0, 1.0] {
        p.circle_filled(c + vec2(s * wing * 0.9, -1.6), 2.3, top);
        p.circle_filled(c + vec2(s * wing * 0.7, 1.4), 1.7, low);
    }
    p.line_segment([c + vec2(0.0, -2.8), c + vec2(0.0, 2.6)], Stroke::new(1.3, Color32::from_rgb(0x2a, 0x25, 0x40)));
    p.line_segment([c + vec2(0.0, -2.8), c + vec2(-1.4, -4.4)], Stroke::new(0.7, Color32::from_rgb(0x2a, 0x25, 0x40)));
    p.line_segment([c + vec2(0.0, -2.8), c + vec2(1.4, -4.4)], Stroke::new(0.7, Color32::from_rgb(0x2a, 0x25, 0x40)));
}

/// A leaf, turning over as it goes.
fn leaf(p: &Painter, c: Pos2, pose: &Pose, green: bool) {
    let col = if green { Color32::from_rgb(0x6f, 0xb0, 0x4e) } else { Color32::from_rgb(0xd9, 0x8a, 0x2c) };
    let a = pose.turn;
    let squash = (a * 0.9).cos().abs().max(0.25);
    let pts: Vec<Pos2> = [(-4.5, 0.0), (-1.5, -2.6), (2.0, -2.2), (4.5, 0.0), (2.0, 2.2), (-1.5, 2.6)]
        .iter()
        .map(|(x, y)| {
            let (x, y) = (*x, *y * squash);
            c + vec2(x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())
        })
        .collect();
    p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    p.line_segment([c + vec2(-4.5 * a.cos(), -4.5 * a.sin()), c + vec2(4.0 * a.cos(), 4.0 * a.sin())], Stroke::new(0.8, with_alpha(Color32::BLACK, 0.3)));
}

// ---------------------------------------------------------------- the sun on the floor

/// The shaft of sun from the window and the pool of it on his floor, when there is sun. `beam_x` is where along the room the pool lands.
pub fn paint_beam(p: &Painter, room: Rect, sky: &SkyState, beam_x: f32, t: f32, reduced: bool) {
    let a = sky.sunbeam.clamp(0.0, 1.0);
    if a < 0.05 {
        return;
    }
    let w = window_rect(room);
    let (top_y, floor) = (w.bottom() + 3.0, floor_y(room));
    let px = x_of(room, beam_x);
    let wx = w.center().x;
    let warm = |alpha: f32| Color32::from_rgba_unmultiplied(255, 226, 150, (alpha.clamp(0.0, 1.0) * 255.0) as u8);
    let clip = p.with_clip_rect(room);
    // The shaft, faint, from the sill down to where it lands.
    clip.add(Shape::convex_polygon(vec![pos2(wx - 21.0, top_y), pos2(wx + 21.0, top_y), pos2(px + 30.0, floor), pos2(px - 24.0, floor)], warm(0.13 * a), Stroke::NONE));
    // Dust drifting in it.
    if !reduced {
        for i in 0..6u32 {
            let k = (hash(i, 51) + t * (0.02 + 0.02 * hash(i, 52))).rem_euclid(1.0);
            let (x, y) = (wx + (px - wx) * k + (hash(i, 53) - 0.5) * 30.0 * (0.4 + k), top_y + (floor - top_y) * k);
            let tw = 0.5 + 0.5 * (t * 1.1 + i as f32 * 2.0).sin();
            clip.circle_filled(pos2(x, y), 0.9, warm(0.5 * a * tw));
        }
    }
    // The pool on the floor, a little slanted.
    clip.add(Shape::convex_polygon(vec![pos2(px - 30.0, floor + 2.5), pos2(px + 24.0, floor + 2.5), pos2(px + 32.0, room.bottom() - 1.5), pos2(px - 22.0, room.bottom() - 1.5)], warm(0.62 * a), Stroke::NONE));
    clip.add(Shape::convex_polygon(vec![pos2(px - 18.0, floor + 5.0), pos2(px + 14.0, floor + 5.0), pos2(px + 19.0, room.bottom() - 4.5), pos2(px - 13.0, room.bottom() - 4.5)], warm(0.42 * a), Stroke::NONE));
}

// ---------------------------------------------------------------- the lamp, and the light over the room

/// The desk lamp itself.
pub fn paint_lamp(p: &Painter, pal: &Palette, room: Rect, on: bool, hot: bool) {
    let c = lamp_at(room);
    let clip = p.with_clip_rect(room);
    let ink = if hot { pal.text } else { pal.line };
    clip.rect_filled(Rect::from_center_size(c + vec2(0.0, -1.0), vec2(11.0, 3.0)), 1.5, ink);
    clip.line_segment([c + vec2(0.0, -2.0), c + vec2(-1.0, -13.0)], Stroke::new(2.0, ink));
    clip.line_segment([c + vec2(-1.0, -13.0), c + vec2(-6.0, -15.5)], Stroke::new(2.0, ink));
    let shade = vec![c + vec2(-11.5, -15.5), c + vec2(-3.0, -19.5), c + vec2(0.0, -13.0), c + vec2(-8.5, -10.5)];
    let fill = if on { Color32::from_rgb(0xf6, 0xb8, 0x4c) } else { with_alpha(pal.muted, 0.7) };
    clip.add(Shape::convex_polygon(shade, fill, Stroke::new(1.0, with_alpha(pal.text, 0.25))));
    if on {
        clip.circle_filled(c + vec2(-6.5, -11.0), 1.8, Color32::from_rgb(0xff, 0xf2, 0xc0));
    }
}

/// What colour and how strong the time of day tints the room: peach at dawn, gold in the evening, indigo at night.
pub fn tint(hour: f32) -> (Rgb, f32) {
    let h = super::sky::wrap_hour(hour);
    let s = |lo: f32, hi: f32, x: f32| {
        let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let dark = 1.0 - daylight(h);
    let dawn = s(5.0, 6.4, h) * (1.0 - s(7.0, 8.2, h));
    let gold = s(16.4, 17.8, h) * (1.0 - s(18.8, 19.8, h));
    let night = [30.0, 38.0, 112.0];
    let peach = [255.0, 190.0, 150.0];
    let amber = [255.0, 168.0, 84.0];
    let weights = [(night, 0.17 * dark), (peach, 0.07 * dawn), (amber, 0.075 * gold)];
    let total: f32 = weights.iter().map(|w| w.1).sum();
    if total <= 1e-4 {
        return (night, 0.0);
    }
    let mut c = [0.0; 3];
    for (col, wt) in weights {
        for i in 0..3 {
            c[i] += col[i] * wt / total;
        }
    }
    (c.map(|v| v.clamp(0.0, 255.0)), total.min(0.24))
}

/// The room's light over what is in it: the time of day's tint everywhere but the window, then the lamp's warm glow where it is on.
/// Drawn after him, so it lights him too.
pub fn paint_light(p: &Painter, room: Rect, sky: &SkyState, lamp: bool) {
    let clip = p.with_clip_rect(room);
    let (c, a) = tint(sky.hour);
    if a > 0.004 {
        let col = rgb(c, a);
        let w = glass_rect(room);
        // Round the glass, so the sky behind it is not dimmed.
        for r in [
            Rect::from_min_max(room.min, pos2(room.right(), w.top())),
            Rect::from_min_max(pos2(room.left(), w.bottom()), room.max),
            Rect::from_min_max(pos2(room.left(), w.top()), pos2(w.left(), w.bottom())),
            Rect::from_min_max(pos2(w.right(), w.top()), pos2(room.right(), w.bottom())),
        ] {
            clip.rect_filled(r, 0.0, col);
        }
    }
    if lamp {
        // Warmer and stronger the darker it is; just a hint in broad daylight.
        let dark = 1.0 - sky.daylight;
        let at = lamp_at(room) + vec2(-8.0, -9.0);
        glow(&clip, at, 92.0, Color32::from_rgba_unmultiplied(255, 190, 90, ((0.1 + 0.26 * dark) * 255.0) as u8));
        glow(&clip, at, 40.0, Color32::from_rgba_unmultiplied(255, 214, 140, ((0.05 + 0.2 * dark) * 255.0) as u8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::more6::pet::visitor::ARRIVE_S;
    use crate::app::shell::theme::{Mode, Palette, Themes};

    fn room() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(396.0, super::super::room::ROOM_H))
    }

    #[test]
    fn the_window_the_lamp_and_the_glass_sit_inside_the_room() {
        for width in [260.0f32, 396.0, 700.0] {
            let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, super::super::room::ROOM_H));
            let (w, g, l) = (window_rect(r), glass_rect(r), lamp_rect(r));
            assert!(r.contains_rect(w) && w.contains_rect(g), "{width}");
            assert!(r.contains_rect(l), "{width}: lamp {l:?}");
            assert!(g.width() > 40.0 && g.height() > 30.0);
            // The sill is clear of the ceiling and the lamp is on the desk, clear of the window.
            assert!(!w.intersects(l));
        }
    }

    #[test]
    fn the_tint_is_deep_at_night_gold_in_the_evening_and_nothing_at_noon() {
        let (nc, na) = tint(1.0);
        assert!(na > 0.15 && nc[2] > nc[0], "indigo at night: {nc:?} {na}");
        assert!(tint(12.0).1 < 0.01);
        let (gc, ga) = tint(18.0);
        assert!(ga > 0.05 && gc[0] > gc[2] + 80.0, "gold: {gc:?} {ga}");
        let (_, da) = tint(5.9);
        assert!(da > 0.02);
        for h in 0..96 {
            let (c, a) = tint(h as f32 * 0.25);
            assert!(a.is_finite() && (0.0..=0.24).contains(&a));
            assert!(c.iter().all(|v| v.is_finite() && (0.0..=255.0).contains(v)));
        }
        assert!(tint(f32::NAN).1 < 0.01);
    }

    #[test]
    fn every_hour_and_weather_and_visitor_draws_in_both_themes_with_nothing_falling_over() {
        let themes = Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap());
        let ctx = egui::Context::default();
        for mode in [Mode::Dark, Mode::Light] {
            let pal = Palette::from_theme(themes.pick(mode, ""));
            for hour in [0.0f32, 3.0, 5.8, 6.6, 9.0, 12.0, 15.0, 17.6, 18.6, 19.5, 21.0, 23.9] {
                for (day, winter) in [(20_000u32, false), (20_100, true), (20_200, false), (20_333, true)] {
                    let mut sky = SkyState::at(hour, day, winter, 123.4);
                    for wx in Weather::ALL {
                        sky.weather = wx;
                        sky.before = Weather::Rain;
                        sky.fade = 0.5;
                        for kind in [None, Some(VisitorKind::Bird), Some(VisitorKind::Butterfly), Some(VisitorKind::Leaf)] {
                            for reduced in [false, true] {
                                let vis = kind.map(|k| Visitor { kind: k, serial: 1, age: ARRIVE_S + 2.0, leave_at: 12.0, span: 13.2, seed: 0.3, startled: false });
                                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                                    let p = ui.painter().clone();
                                    let view = WindowView { sky: &sky, visitor: vis.as_ref(), tap: Some(((0.4, 0.5), 0.3)), t: 77.7, reduced };
                                    paint_window(&p, &pal, room(), &view);
                                    if let Some(bx) = sky.sunbeam_at(0.36) {
                                        paint_beam(&p, room(), &sky, bx, 5.0, reduced);
                                    }
                                    paint_lamp(&p, &pal, room(), hour > 18.0, false);
                                    paint_light(&p, room(), &sky, true);
                                });
                                out.textures_delta.clear();
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_visitor_at_every_moment_of_its_stay_draws() {
        let themes = Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap());
        let pal = Palette::from_theme(themes.pick(Mode::Dark, ""));
        let ctx = egui::Context::default();
        let sky = SkyState::at(11.0, 20_000, false, 0.0);
        for kind in [VisitorKind::Bird, VisitorKind::Butterfly, VisitorKind::Leaf] {
            for seed in [0.1, 0.8] {
                let mut v = Visitor { kind, serial: 1, age: 0.0, leave_at: 10.0, span: 11.2, seed, startled: false };
                while v.age < v.end() {
                    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        let p = ui.painter().clone();
                        paint_window(&p, &pal, room(), &WindowView { sky: &sky, visitor: Some(&v), tap: None, t: v.age, reduced: false });
                    });
                    out.textures_delta.clear();
                    v.age += 0.1;
                }
            }
        }
    }

    #[test]
    fn the_hash_is_steady_and_spread() {
        assert_eq!(hash(3, 7), hash(3, 7));
        assert_ne!(hash(3, 7), hash(4, 7));
        let xs: Vec<f32> = (0..200).map(|i| hash(i, 1)).collect();
        assert!(xs.iter().all(|x| (0.0..1.0).contains(x)));
        let mean = xs.iter().sum::<f32>() / 200.0;
        assert!((0.4..0.6).contains(&mean), "{mean}");
    }
}
