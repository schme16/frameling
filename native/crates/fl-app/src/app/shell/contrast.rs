//! The colour maths the theme cards need (`src/ui/themes/color.ts`, `contrast.ts`): how readable one colour is on another, and the
//! nudge that makes it readable. The card's chosen mark (its tick and edge) is the chosen colour moved only as far as it has to be
//! to stand out from the card, so a pale theme cannot lose a pale tick.

use egui::Color32;

use super::theme::Palette;

/// WCAG relative luminance, 0 (black) to 1 (white).
pub fn luminance(c: Color32) -> f64 {
    let f = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// WCAG contrast ratio, 1 (same) to 21 (black on white).
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

pub fn to_hsl(c: Color32) -> (f64, f64, f64) {
    let (r, g, b) = (c.r() as f64 / 255.0, c.g() as f64 / 255.0, c.b() as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r { ((g - b) / d) % 6.0 } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    ((h * 60.0 + 360.0) % 360.0, s.clamp(0.0, 1.0), l)
}

pub fn from_hsl(h: f64, s: f64, l: f64) -> Color32 {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hh = (((h % 360.0) + 360.0) % 360.0) / 60.0;
    let x = c * (1.0 - ((hh % 2.0) - 1.0).abs());
    let (r, g, b) = if hh < 1.0 { (c, x, 0.0) } else if hh < 2.0 { (x, c, 0.0) } else if hh < 3.0 { (0.0, c, x) } else if hh < 4.0 { (0.0, x, c) } else if hh < 5.0 { (x, 0.0, c) } else { (c, 0.0, x) };
    let m = l - c / 2.0;
    let ch = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(ch(r), ch(g), ch(b))
}

/// Moves `fg` lighter or darker (keeping its hue) until it reaches `min` contrast against `bg`, the way that changes it least; black or
/// white when nothing in between is enough.
pub fn ensure_contrast(fg: Color32, bg: Color32, min: f64) -> Color32 {
    if contrast(fg, bg) >= min {
        return fg;
    }
    let (h, s, l) = to_hsl(fg);
    let mut best: Option<Color32> = None;
    for dir in [1.0, -1.0] {
        for step in 1..=100 {
            let cand = from_hsl(h, s, l + dir * step as f64 / 100.0);
            if contrast(cand, bg) >= min {
                if best.is_none_or(|b| (to_hsl(cand).2 - l).abs() < (to_hsl(b).2 - l).abs()) {
                    best = Some(cand);
                }
                break;
            }
        }
    }
    best.unwrap_or(if contrast(Color32::BLACK, bg) >= contrast(Color32::WHITE, bg) { Color32::BLACK } else { Color32::WHITE })
}

/// A shape (a tick, a ring) has to stand out from what it sits on by this much, and words by `READABLE_MIN`.
pub const MARK_MIN: f64 = 3.0;
pub const READABLE_MIN: f64 = 4.5;

/// The chosen colour as a small mark on a card, and what is drawn on it (`--chosen-mark`, `--on-chosen-mark`).
pub fn chosen_mark(p: &Palette) -> (Color32, Color32) {
    let mark = ensure_contrast(p.chosen_bg, p.panel_2, MARK_MIN);
    (mark, ensure_contrast(p.chosen_fg, mark, READABLE_MIN))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Color32 {
        crate::app::shell::theme::parse_hex(s).unwrap()
    }

    #[test]
    fn contrast_runs_from_one_to_twenty_one() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 1e-9);
        assert!((contrast(hex("#336699"), hex("#336699")) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_colour_that_already_stands_out_is_left_alone() {
        assert_eq!(ensure_contrast(hex("#ffc94a"), hex("#2a2638"), MARK_MIN), hex("#ffc94a"));
    }

    #[test]
    fn a_pale_colour_on_a_pale_card_is_darkened_just_enough() {
        let card = hex("#fff6e5");
        let mark = ensure_contrast(hex("#ffd36b"), card, MARK_MIN);
        assert!(contrast(mark, card) >= MARK_MIN);
        assert_ne!(mark, hex("#ffd36b"));
        // Same hue family, only darker.
        assert!(luminance(mark) < luminance(hex("#ffd36b")));
    }

    #[test]
    fn nothing_in_between_is_enough_falls_back_to_black_or_white() {
        let c = ensure_contrast(hex("#777777"), hex("#777777"), 21.0);
        assert!(c == Color32::BLACK || c == Color32::WHITE);
    }
}
