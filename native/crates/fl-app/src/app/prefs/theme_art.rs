//! The small picture of the app drawn in one theme's own colours (`ThemePreview.tsx`, the `.th-prev*` rules in `ui.css`): a top bar, a tool
//! strip, a canvas with a smiling face on a page, a side panel and a timeline with a gold chip. Every size is worked out the way the
//! stylesheet's boxes work out (percentages of the box inside the padding, items that shrink when the strip is short), so the card
//! picture and the big one over the Themes page match today's to the pixel.

use egui::epaint::QuadraticBezierShape;
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::{layout, shadow_shape};

use super::widgets::cr;

/// The box a preview is drawn in: its border, the padding inside it, the gap between its bands, how round its corners are.
#[derive(Clone, Copy)]
pub struct Frame {
    pub border: f32,
    pub pad: f32,
    pub gap: f32,
    pub round: bool,
    /// The paper takes a little of the theme's panel colour, so the cut between two themes shows even where both draw white.
    pub tinted_paper: bool,
}

/// A card in the gallery (`.th-prev`).
pub const CARD: Frame = Frame { border: 1.0, pad: 4.0, gap: 3.0, round: true, tinted_paper: false };
/// Each half of the big picture (`.th-current-half`): no border, more room, square (the card cuts the corners).
pub const HALF: Frame = Frame { border: 0.0, pad: 7.0, gap: 4.0, round: false, tinted_paper: true };

const TOP_H: f32 = 13.0;
const TIME_H: f32 = 16.0;
const TOOLS_W: f32 = 14.0;

/// How tall a card picture is for a width: the box inside has the 16 to 10 shape, then the border and padding go round it.
pub fn card_height(w: f32) -> f32 {
    let edge = 2.0 * (CARD.border + CARD.pad);
    (w - edge) * 0.625 + edge
}

fn ink() -> Color32 {
    Color32::from_rgb(0x2a, 0x25, 0x33)
}

/// Draws the picture of `pal`'s app into `rect`. `look` gives the corner radius (the picture is drawn in the app's look, in the
/// theme's colours).
pub fn draw(p: &Painter, look: Look, pal: &Palette, rect: Rect, f: Frame) {
    let small = look.metrics().radius_small;
    let r6 = small * 0.6;
    let edge = f.border + f.pad;
    let cw = rect.width() - 2.0 * edge;
    let ch = rect.height() - 2.0 * edge;
    let o = rect.min + vec2(edge, edge);
    let outer = if f.round { small } else { 0.0 };
    p.rect_filled(rect, cr(outer), pal.bg);
    if f.border > 0.0 {
        p.rect_stroke(rect, cr(outer), Stroke::new(f.border, pal.line), StrokeKind::Inside);
    }
    let band = |r: Rect, fill: Color32| {
        p.rect_filled(r, cr(r6), fill);
        p.rect_stroke(r, cr(r6), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    };

    // The top bar: three dots, a title bar, a gold pill at the far end.
    let top = Rect::from_min_size(o, vec2(cw, TOP_H));
    band(top, pal.panel);
    let inner = cw - 10.0;
    let mid_y = top.center().y;
    for (i, c) in [pal.rose, pal.sunny, pal.mint].into_iter().enumerate() {
        p.circle_filled(pos2(top.left() + 5.0 + 2.0 + 7.0 * i as f32, mid_y), 2.0, c);
    }
    let title_x = top.left() + 5.0 + 7.0 * 3.0 - 3.0 + 4.0;
    p.rect_filled(Rect::from_min_size(pos2(title_x, mid_y - 2.0), vec2(inner * 0.26, 4.0)), cr(2.0), pal.muted);
    let pill_w = inner * 0.14;
    p.rect_filled(Rect::from_min_size(pos2(top.right() - 5.0 - pill_w, mid_y - 2.5), vec2(pill_w, 5.0)), cr(3.0), pal.accent);

    // The middle: tool strip, canvas, side panel.
    let mid = Rect::from_min_size(pos2(o.x, top.bottom() + f.gap), vec2(cw, (ch - TOP_H - TIME_H - 2.0 * f.gap).max(0.0)));
    let tools = Rect::from_min_size(mid.min, vec2(TOOLS_W, mid.height()));
    band(tools, pal.panel);
    // The four tool squares are 7 high and shrink together when the strip is short.
    let item_h = (7.0f32).min((mid.height() - 2.0 - 6.0 - 9.0) / 4.0).max(0.0);
    for i in 0..4 {
        let r = Rect::from_min_size(pos2(tools.center().x - 3.5, tools.top() + 4.0 + i as f32 * (item_h + 3.0)), vec2(7.0, item_h));
        let (fill, line) = if i == 1 { (pal.chosen_bg, pal.chosen_bg) } else { (pal.raised, pal.line) };
        p.rect_filled(r, cr(2.0), fill);
        p.rect_stroke(r, cr(2.0), Stroke::new(1.0, line), StrokeKind::Inside);
    }
    let side_w = cw * 0.22 + 10.0;
    let side = Rect::from_min_size(pos2(o.x + cw - side_w, mid.top()), vec2(side_w, mid.height()));
    let canvas = Rect::from_min_max(pos2(tools.right() + f.gap, mid.top()), pos2(side.left() - f.gap, mid.bottom()));
    p.rect_filled(canvas, cr(r6), pal.canvas_bg);
    // The page: 74% across, 5 to 3, and three pixels taller than that (the picture sits on a line box).
    let sw = canvas.width() * 0.74;
    let stage = Rect::from_center_size(canvas.center(), vec2(sw, sw * 0.6 + 3.0));
    p.add(shadow_shape(stage, 0.0, &pal.stage_shadow));
    let paper = if f.tinted_paper { mix(pal.panel, Color32::WHITE, 0.8) } else { Color32::WHITE };
    p.rect_filled(stage, 0.0, paper);
    face(p, pal, stage.min, sw / 60.0);

    band(side, pal.panel);
    let lw = side_w - 10.0;
    let lx = side.left() + 5.0;
    for (i, (w, c)) in [(1.0, pal.text), (0.7, pal.muted), (0.5, pal.faint)].into_iter().enumerate() {
        p.rect_filled(Rect::from_min_size(pos2(lx, side.top() + 5.0 + 6.0 * i as f32), vec2(lw * w, 3.0)), cr(2.0), c);
    }
    let btn = Rect::from_min_size(pos2(lx, side.bottom() - 5.0 - 6.0), vec2(lw, 6.0));
    p.rect_filled(btn, cr(3.0), pal.raised);
    p.rect_stroke(btn, cr(3.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);

    // The timeline: the chosen chip, six frames (two keys, two holds), the playhead.
    let time = Rect::from_min_size(pos2(o.x, mid.bottom() + f.gap), vec2(cw, TIME_H));
    band(time, pal.panel_2);
    let g = layout(p, "Draw", font(look, 800, 6.0), pal.chosen_fg);
    let chip = Rect::from_min_size(pos2(time.left() + 5.0, time.center().y - 4.6), vec2(g.size().x + 8.0, 9.2));
    p.rect_filled(chip, cr(chip.height() / 2.0), pal.chosen_bg);
    p.galley(pos2(chip.left() + 4.0, chip.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let mut x = chip.right() + 4.0;
    for i in 0..6 {
        let c = match i {
            1 | 4 => pal.cel_key,
            2 | 3 => pal.cel_hold,
            _ => pal.cel,
        };
        p.rect_filled(Rect::from_min_size(pos2(x, time.center().y - 3.0), vec2(9.0, 6.0)), cr(1.5), c);
        x += 11.0;
    }
    let ph = time.left() + 1.0 + (cw - 2.0) * 0.46;
    p.rect_filled(Rect::from_min_max(pos2(ph, time.top() + 2.0), pos2(ph + 2.0, time.bottom() - 2.0)), cr(1.0), pal.playhead);
}

fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 * share + y as f32 * (1.0 - share)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The smiling face on the page, drawn in a 60 by 36 box scaled by `s`.
fn face(p: &Painter, pal: &Palette, at: Pos2, s: f32) {
    let pt = |x: f32, y: f32| at + vec2(x * s, y * s);
    p.circle(pt(30.0, 18.0), 11.0 * s, pal.sunny, Stroke::new(2.0 * s, ink()));
    p.circle_filled(pt(26.5, 16.0), 1.4 * s, ink());
    p.circle_filled(pt(33.5, 16.0), 1.4 * s, ink());
    p.add(Shape::QuadraticBezier(QuadraticBezierShape::from_points_stroke([pt(26.0, 21.0), pt(30.0, 24.5), pt(34.0, 21.0)], false, Color32::TRANSPARENT, Stroke::new(1.5 * s, ink()))));
}

// ---------------------------------------------------------------- the big picture of your two themes

/// The wave the card is cut along, corner to corner, as percentages of the picture (the same points as `SQUIGGLE` in `ThemesPage.tsx`).
pub const WAVE: [(f32, f32); 37] = [
    (100.0, 0.0), (97.8, 3.4), (95.8, 7.0), (93.6, 10.3), (90.9, 13.1), (87.4, 15.2), (83.3, 16.7), (79.1, 18.0), (75.1, 19.5), (71.7, 21.7),
    (69.3, 24.8), (67.7, 28.8), (66.7, 33.3), (65.7, 38.0), (64.4, 42.2), (62.2, 45.5), (58.9, 47.8), (54.7, 49.2), (50.0, 50.0), (45.3, 50.8),
    (41.1, 52.2), (37.8, 54.5), (35.6, 57.8), (34.3, 62.0), (33.3, 66.7), (32.3, 71.2), (30.7, 75.2), (28.3, 78.3), (24.9, 80.5), (20.9, 82.0),
    (16.7, 83.3), (12.6, 84.8), (9.1, 86.9), (6.4, 89.7), (4.2, 93.0), (2.2, 96.6), (0.0, 100.0),
];

/// Where the wave is, across, at a height (a share of the picture, 0 to 100). It only ever moves left as it goes down.
pub fn wave_x(y: f32) -> f32 {
    for w in WAVE.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if y <= y1 {
            let t = if y1 > y0 { ((y - y0) / (y1 - y0)).clamp(0.0, 1.0) } else { 0.0 };
            return x0 + (x1 - x0) * t;
        }
    }
    0.0
}

/// Fills what a round corner of radius `rad` leaves out of the square corner at `corner` (`dx` and `dy` point into the box), in `colour`:
/// the stand-in for `overflow: hidden` on a rounded box when what is drawn in it was cut with a straight painter.
pub fn round_corner(p: &Painter, corner: Pos2, dx: f32, dy: f32, rad: f32, colour: Color32) {
    if rad < 0.5 {
        return;
    }
    let steps = 10;
    let centre = corner + vec2(dx * rad, dy * rad);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(corner, colour);
    for i in 0..=steps {
        // From the point along one edge, round the arc, to the point along the other.
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
        mesh.colored_vertex(centre + vec2(-dx * rad * a.sin(), -dy * rad * a.cos()), colour);
    }
    for i in 0..steps as u32 {
        mesh.add_triangle(0, 1 + i, 2 + i);
    }
    p.add(Shape::mesh(mesh));
}

/// All four corners of `r`.
pub fn round_corners(p: &Painter, r: Rect, rad: f32, colour: Color32) {
    for (corner, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.right_bottom(), -1.0, -1.0), (r.left_bottom(), 1.0, -1.0)] {
        round_corner(p, corner, dx, dy, rad, colour);
    }
}

/// Draws the card of your two themes: the light one top left, the dark one bottom right, cut along the wave and joined by an ink line.
/// `behind` is the colour the card sits on, which fills the round corners.
pub fn hero(p: &Painter, look: Look, light: &Palette, dark: &Palette, art: Rect, behind: Color32) {
    let small = look.metrics().radius_small;
    let strip: f32 = 2.0;
    let mut y = art.top();
    while y < art.bottom() {
        let h = strip.min(art.bottom() - y);
        let share = ((y + h / 2.0 - art.top()) / art.height() * 100.0).clamp(0.0, 100.0);
        let cut = art.left() + art.width() * wave_x(share) / 100.0;
        // The light half is left of the cut and the dark half right of it.
        let left = Rect::from_min_max(pos2(art.left(), y), pos2(cut, y + h));
        let right = Rect::from_min_max(pos2(cut, y), pos2(art.right(), y + h));
        if left.width() > 0.0 {
            draw(&p.with_clip_rect(left), look, light, art, HALF);
        }
        if right.width() > 0.0 {
            draw(&p.with_clip_rect(right), look, dark, art, HALF);
        }
        y += h;
    }
    // The pen line over the join.
    let pts: Vec<Pos2> = WAVE.iter().map(|(x, y)| pos2(art.left() + art.width() * x / 100.0, art.top() + art.height() * y / 100.0)).collect();
    let line = Stroke::new(3.0, Color32::from_rgb(0x11, 0x0f, 0x18));
    let pc = p.with_clip_rect(art);
    pc.add(Shape::line(pts.clone(), line));
    for e in [pts[0], pts[pts.len() - 1]] {
        pc.circle_filled(e, 1.5, line.color);
    }
    round_corners(p, art, small, behind);
}

// ---------------------------------------------------------------- the yellow splotches on a card

/// The wobbly edge of a day splotch in a 100 by 100 box, from the card's top corner down and round to its side (`SPLOTCH_EDGE` in
/// `useMark.ts`). The night splotch is the same line mirrored.
const SPLOTCH_EDGE: [(f32, f32); 29] = [
    (100.0, 0.0), (99.8, 5.2), (99.9, 10.6), (99.2, 16.0), (96.7, 21.0), (92.3, 25.4), (87.3, 29.3), (83.4, 33.3), (81.7, 38.2), (82.2, 44.4),
    (83.4, 51.5), (83.3, 58.3), (80.3, 63.5), (74.3, 66.1), (66.6, 66.6), (59.1, 66.4), (53.4, 67.7), (50.0, 71.5), (47.9, 77.8), (45.9, 85.0),
    (42.7, 91.0), (37.9, 94.5), (32.1, 95.1), (26.0, 94.3), (20.3, 93.6), (15.1, 94.2), (10.2, 96.2), (5.2, 98.6), (0.0, 100.0),
];

pub const SPLOTCH: f32 = 48.0;

/// Draws a splotch in the 48 by 48 `rect`: the yellow, its ink edge, and the corner of the card cut round. The sun goes on the day one in the top
/// left, the moon on the night one in the top right. Returns where the icon goes.
pub fn splotch(p: &Painter, rect: Rect, night: bool, fill: Color32, round: f32, behind: Color32) -> Pos2 {
    let map = |x: f32, y: f32| {
        let x = if night { 100.0 - x } else { x };
        pos2(rect.left() + rect.width() * x / 100.0, rect.top() + rect.height() * y / 100.0)
    };
    let corner = if night { rect.right_top() } else { rect.left_top() };
    let pc = p.with_clip_rect(rect);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(corner, fill);
    for (x, y) in SPLOTCH_EDGE {
        mesh.colored_vertex(map(x, y), fill);
    }
    for i in 0..SPLOTCH_EDGE.len() as u32 - 1 {
        mesh.add_triangle(0, 1 + i, 2 + i);
    }
    pc.add(Shape::mesh(mesh));
    let pts: Vec<Pos2> = SPLOTCH_EDGE.iter().map(|(x, y)| map(*x, *y)).collect();
    let line = Stroke::new(2.0, Color32::from_rgb(0x0d, 0x0b, 0x12));
    pc.add(Shape::line(pts.clone(), line));
    for e in [pts[0], pts[pts.len() - 1]] {
        pc.circle_filled(e, 1.0, line.color);
    }
    round_corner(p, corner, if night { -1.0 } else { 1.0 }, 1.0, round, behind);
    // The icon sits in the heavy part of the yellow: the middle of the box minus 12 pixels away from the card's corner.
    if night { pos2(rect.left() + 30.0, rect.top() + 18.0) } else { pos2(rect.left() + 18.0, rect.top() + 18.0) }
}
