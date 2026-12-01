//! The little pictures on the four pixel art cards (`WayDiagrams.tsx`): a slime, a bat and a coin on small boards, drawn from the same
//! pixel rows and the same numbers as today's SVG (a 100 x 60 box), with crisp edges.

use super::new_doc::Way;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2};

fn hex(s: &str) -> Color32 {
    let v = u32::from_str_radix(&s[1..], 16).unwrap();
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The letters the rows are drawn with, and their colours.
fn pal(c: char) -> Option<Color32> {
    Some(hex(match c {
        'K' => "#1d1b26",
        'g' => "#4fd1a5",
        'd' => "#2fa27d",
        'w' => "#fffaf0",
        'r' => "#ff6f91",
        'p' => "#9b7bff",
        'P' => "#6b4fd1",
        'y' => "#ffc94a",
        'Y' => "#f2a91c",
        _ => return None,
    }))
}

type Rows = &'static [&'static str];
const SLIME_A: Rows = &["..KKKKK..", ".KgggggK.", "KggKggKgK", "KgggggggK", "KgrgggrgK", "KddddddgK", ".KKKKKKK."];
const SLIME_B: Rows = &[".........", "..KKKKK..", ".KgggggK.", "KggKggKgK", "KgggggggK", "KddddddgK", "KKKKKKKKK"];
const SLIME_C: Rows = &["..KKKKK..", ".KgggggK.", "KgggKggKK", "KgggggggK", "KgrgggrgK", "KddddddgK", ".KKKKKKK."];
const BAT: Rows = &["p.......p", "pp.KpK.pp", "pPpKpKpPp", "PpppppppP", ".PpPpPpP.", "..P...P.."];
const COIN: Rows = &["..KKKK..", ".KyyyyK.", "KyyYYyyK", "KyyYyyyK", "KyyYYyyK", ".KyyyyK.", "..KKKK.."];

/// Where things go: svg units to screen pixels.
struct Map {
    origin: Pos2,
    k: f32,
}

impl Map {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.origin.x + x * self.k, self.origin.y + y * self.k)
    }

    /// A rectangle with its edges on whole pixels, like `shape-rendering: crispEdges`.
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let (a, b) = (self.pt(x, y), self.pt(x + w, y + h));
        Rect::from_min_max(pos2(a.x.round(), a.y.round()), pos2(b.x.round().max(a.x.round() + 1.0), b.y.round().max(a.y.round() + 1.0)))
    }
}

fn sprite(p: &Painter, m: &Map, rows: &[&str], x: f32, y: f32, s: f32) {
    for (ry, row) in rows.iter().enumerate() {
        for (rx, c) in row.chars().enumerate() {
            if let Some(col) = pal(c) {
                p.rect_filled(m.rect(x + rx as f32 * s, y + ry as f32 * s, s, s), 0.0, col);
            }
        }
    }
}

struct Board {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rows: Rows,
    s: f32,
    hot: bool,
    label: Option<&'static str>,
}

fn board(p: &Painter, m: &Map, b: Board, font: &FontId, ink: Color32) {
    let sw = b.rows[0].len() as f32 * b.s;
    let sh = b.rows.len() as f32 * b.s;
    let r = m.rect(b.x, b.y, b.w, b.h);
    p.rect_filled(r, 1.5 * m.k, hex("#fffaf0"));
    let (col, wd) = if b.hot { (hex("#ff6f91"), 1.6) } else { (hex("#1d1b26"), 1.0) };
    p.rect_stroke(r, 1.5 * m.k, Stroke::new(wd * m.k, col), StrokeKind::Middle);
    sprite(p, m, b.rows, b.x + (b.w - sw) / 2.0, b.y + (b.h - sh) / 2.0 + 0.5, b.s);
    if let Some(l) = b.label {
        let f = FontId::new(4.0 * m.k, font.family.clone());
        p.text(m.pt(b.x + 2.0, b.y - 1.6 + 0.9), Align2::LEFT_BOTTOM, l, f, ink.gamma_multiply(0.85));
    }
}

/// One of the four ways, in a box `150 * 0.6` tall at most; `width` is how wide the 100 x 60 drawing is. `ink` is the text colour
/// of the labels, `font` the bold face for them.
pub fn draw(p: &Painter, origin: Pos2, width: f32, way: Way, font: &FontId, ink: Color32) {
    let m = Map { origin, k: width / 100.0 };
    let b = |x, y, w, h, rows, s, hot, label| Board { x, y, w, h, rows, s, hot, label };
    match way {
        Way::Picture => board(p, &m, b(32.0, 6.0, 36.0, 36.0, SLIME_A, 3.0, false, None), font, ink),
        Way::Animation => {
            board(p, &m, b(33.0, 2.0, 34.0, 30.0, SLIME_A, 2.8, false, None), font, ink);
            for (i, r) in [SLIME_A, SLIME_B, SLIME_C, SLIME_A].into_iter().enumerate() {
                board(p, &m, b(8.0 + i as f32 * 22.0, 38.0, 18.0, 18.0, r, 1.5, i == 0, None), font, ink);
            }
        }
        Way::Boards => {
            board(p, &m, b(4.0, 14.0, 25.0, 30.0, SLIME_A, 2.0, false, Some("1")), font, ink);
            board(p, &m, b(33.0, 14.0, 25.0, 30.0, SLIME_B, 2.0, false, Some("2")), font, ink);
            board(p, &m, b(62.0, 14.0, 25.0, 30.0, SLIME_C, 2.0, false, Some("3")), font, ink);
            p.add(egui::Shape::convex_polygon(vec![m.pt(91.0, 24.0), m.pt(97.0, 29.0), m.pt(91.0, 34.0)], hex("#9b7bff"), Stroke::NONE));
        }
        Way::Sheet => {
            board(p, &m, b(2.0, 14.0, 20.0, 26.0, SLIME_A, 1.7, false, Some("Hero")), font, ink);
            board(p, &m, b(25.0, 14.0, 20.0, 26.0, BAT, 1.7, false, Some("Bat")), font, ink);
            board(p, &m, b(48.0, 14.0, 20.0, 26.0, COIN, 1.7, false, Some("Coin")), font, ink);
            let arrow = Stroke::new(1.4 * m.k, hex("#9b7bff"));
            p.line_segment([m.pt(71.0, 27.0), m.pt(77.0, 27.0)], arrow);
            p.line_segment([m.pt(75.0, 25.0), m.pt(77.0, 27.0)], arrow);
            p.line_segment([m.pt(77.0, 27.0), m.pt(75.0, 29.0)], arrow);
            let r = m.rect(80.0, 14.0, 18.0, 26.0);
            p.rect_filled(r, 1.5 * m.k, hex("#fffaf0"));
            p.rect_stroke(r, 1.5 * m.k, Stroke::new(m.k, hex("#1d1b26")), StrokeKind::Middle);
            sprite(p, &m, &SLIME_A[1..6], 81.0, 16.0, 0.9);
            sprite(p, &m, BAT, 81.0, 23.0, 0.9);
            sprite(p, &m, COIN, 81.5, 30.0, 0.8);
        }
    }
}

/// How wide the drawing is in a card whose art box is `art_w` wide (the box has 6px of padding, and the drawing is 150 at most).
pub fn drawing_width(art_w: f32) -> f32 {
    (art_w - 12.0).min(150.0)
}

/// How tall the art box is: the drawing and 6px above and below.
pub fn art_height(art_w: f32) -> f32 {
    drawing_width(art_w) * 0.6 + 12.0
}
