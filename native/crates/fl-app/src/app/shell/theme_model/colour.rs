//! The small colour sums for themes (`src/ui/themes/color.ts`): colours are `#rrggbb` text everywhere else, and this is where they
//! become numbers. The nudging and the lightness maths live in `shell/contrast.rs`; this adds the text side and the mixing.

use egui::Color32;

use crate::app::shell::contrast::{contrast, ensure_contrast, from_hsl, to_hsl};

/// `#rgb` or `#rrggbb` (the `#` is needed; spaces round it are fine).
pub fn parse_hex(s: &str) -> Option<Color32> {
    let h = crate::app::prefs::fields::js_trim(s).strip_prefix('#')?;
    if !h.is_ascii() || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = |a: &str| u8::from_str_radix(a, 16).ok();
    match h.len() {
        6 => Some(Color32::from_rgb(v(&h[0..2])?, v(&h[2..4])?, v(&h[4..6])?)),
        3 => Some(Color32::from_rgb(v(&h[0..1])? * 17, v(&h[1..2])? * 17, v(&h[2..3])? * 17)),
        _ => None,
    }
}

pub fn is_hex(s: &str) -> bool {
    parse_hex(s).is_some()
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// `normHex`: lowercase `#rrggbb`, or the fallback (black) when it is not a colour.
pub fn norm_hex(s: &str) -> String {
    parse_hex(s).map(to_hex).unwrap_or_else(|| "#000000".to_string())
}

/// The colour a name stands for, black when it is not one (what the TypeScript's `?? [0, 0, 0]` does).
pub fn rgb(s: &str) -> Color32 {
    parse_hex(s).unwrap_or(Color32::BLACK)
}

fn clamp01(n: f64) -> f64 {
    n.clamp(0.0, 1.0)
}

/// `share` of `a` (0 to 1) mixed with the rest of `b`, like CSS color-mix in sRGB.
pub fn mix(a: &str, b: &str, share: f64) -> String {
    let (x, y, t) = (rgb(a), rgb(b), clamp01(share));
    let ch = |p: u8, q: u8| ((p as f64 * t + q as f64 * (1.0 - t)).clamp(0.0, 255.0)).round() as u8;
    to_hex(Color32::from_rgb(ch(x.r(), y.r()), ch(x.g(), y.g()), ch(x.b(), y.b())))
}

/// `rgb(r g b / a%)`, how a shadow names its colour.
pub fn alpha(hex: &str, a: f64) -> String {
    let c = rgb(hex);
    format!("rgb({} {} {} / {}%)", c.r(), c.g(), c.b(), (clamp01(a) * 100.0).round() as i64)
}

pub fn contrast_of(a: &str, b: &str) -> f64 {
    contrast(rgb(a), rgb(b))
}

/// `ensureContrast` on text colours.
pub fn ensure(fg: &str, bg: &str, min: f64) -> String {
    to_hex(ensure_contrast(rgb(fg), rgb(bg), min))
}

pub fn hex_to_hsl(hex: &str) -> (f64, f64, f64) {
    to_hsl(rgb(hex))
}

pub fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    to_hex(from_hsl(h, s, l))
}
