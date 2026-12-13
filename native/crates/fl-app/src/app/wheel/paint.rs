//! The ring's picture: a soft disc under it, a chip for each place, a line from the middle toward where the pointer is heading, and one
//! line below saying what a pick will do, so a flick is never a guess.

use egui::{Align2, Color32, Context, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::ring::{slot_at, Ring, CHIP, REACH, SLOTS};
use crate::app::shell::theme::{font, Look, Palette};

/// How long the ring takes to open, in seconds.
pub const OPEN_FOR: f64 = 0.12;

/// What one chip says. `None` for a place left empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    pub tip: String,
    /// It is what is in hand now (the tool picked, say).
    pub on: bool,
}

/// How far into opening the ring is, 0 to 1, eased out so it settles.
pub fn opened(age: f64) -> f32 {
    let t = (age / OPEN_FOR).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - t).powi(3)
}

fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// `text` cut short with an ellipsis until it fits `room` points across.
fn fit(p: &egui::Painter, text: &str, font: &egui::FontId, room: f32) -> String {
    let wide = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    if wide(text) <= room {
        return text.to_string();
    }
    let mut cut: Vec<char> = text.chars().collect();
    while cut.len() > 1 {
        cut.pop();
        let t: String = cut.iter().collect::<String>().trim_end().to_string() + "\u{2026}";
        if wide(&t) <= room {
            return t;
        }
    }
    text.chars().take(1).collect()
}

/// Draws the ring. `chips` is the twelve places; `now_name` is what is in hand, written in the middle.
pub fn paint(ctx: &Context, ring: &Ring, pointer: Option<Pos2>, chips: &[Option<Chip>], now_name: &str, pal: &Palette, look: Look, now: f64) {
    let (Some(centre), Some(age)) = (ring.centre(), ring.age(now)) else { return };
    let e = opened(age);
    if e < 1.0 {
        ctx.request_repaint();
    }
    let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::NULL.with("tool wheel")));
    let slot = ring.pointing(pointer);
    let small = font(look, 600, 11.0);
    // A soft dark disc under it all, so it reads over any drawing.
    p.circle_filled(centre, (REACH.y + 18.0) * (0.7 + 0.3 * e), Color32::from_black_alpha((70.0 * e) as u8));
    p.circle_filled(centre, 40.0, fade(pal.panel, e));
    p.circle_stroke(centre, 40.0, Stroke::new(1.0, fade(pal.line, e)));
    p.text(centre, Align2::CENTER_CENTER, now_name, small.clone(), fade(pal.muted, e));
    // The line the pointer has drawn from where it began, toward the choice.
    if let Some(dir) = ring.aim(pointer) {
        p.line_segment([centre + dir * 14.0, centre + dir * 40.0], Stroke::new(2.0, pal.accent));
    }
    for s in 0..SLOTS {
        let rect = Rect::from_center_size(centre + slot_at(s) * (0.6 + 0.4 * e), CHIP * (0.85 + 0.15 * e));
        let chip = chips.get(s).and_then(Option::as_ref);
        let lit = slot == Some(s) && chip.is_some();
        let (fill, ink, line) = match chip {
            _ if lit => (pal.chosen_bg, pal.chosen_fg, pal.accent),
            Some(c) if c.on => (pal.panel_2, pal.text, pal.accent),
            Some(_) => (pal.panel, pal.text, pal.line),
            None => (pal.panel.gamma_multiply(0.6), pal.faint, pal.line_soft),
        };
        p.rect(rect, 14.0, fade(fill, e), Stroke::new(if lit { 2.0 } else { 1.0 }, fade(line, e)), StrokeKind::Inside);
        if let Some(c) = chip {
            p.text(rect.center(), Align2::CENTER_CENTER, fit(&p, &c.label, &small, CHIP.x - 12.0), small.clone(), fade(ink, e));
        }
    }
    // What it will do, under the ring.
    let under = centre + Vec2::new(0.0, REACH.y + 44.0);
    let chosen = slot.and_then(|s| chips.get(s)).and_then(Option::as_ref);
    let (words, ink) = match chosen {
        Some(c) => (format!("{}: {}", c.label, c.tip), pal.text),
        None if ring.sticky() => ("Click one, or press Esc to put it away".to_string(), pal.muted),
        None => ("Flick the way of one and let go".to_string(), pal.muted),
    };
    let galley = p.layout_no_wrap(words, small, fade(ink, e));
    let back = Rect::from_center_size(under, galley.size() + Vec2::new(20.0, 10.0));
    p.rect_filled(back, 10.0, fade(pal.panel, 0.9 * e));
    p.galley(back.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_from_nothing_to_whole_and_settles() {
        assert_eq!(opened(0.0), 0.0);
        assert_eq!(opened(OPEN_FOR), 1.0);
        assert_eq!(opened(5.0), 1.0);
        let (a, b) = (opened(OPEN_FOR * 0.25), opened(OPEN_FOR * 0.5));
        assert!(0.0 < a && a < b && b < 1.0, "it only ever grows");
        // Eased out: most of the way there by halfway.
        assert!(b > 0.5);
    }
}
