//! Colour for the pixel brush (`src/dab/colour.ts`): swinging hue, saturation and lightness, mixing toward a back colour, and
//! the wet mode that carries colour from under the brush along the stroke. Channels are 0 to 255.

use crate::{clamp01, js_round};

pub type Rgb = [f64; 3];

/// Red, green, blue (0 to 255) to hue (0 to 360), saturation and lightness (0 to 1).
pub fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn channel(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 1.0 / 2.0 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

/// Hue (degrees), saturation and lightness (0 to 1) to red, green, blue as whole numbers 0 to 255.
pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let hh = (((h % 360.0) + 360.0) % 360.0) / 360.0;
    if s <= 1e-9 {
        let v = js_round(l * 255.0);
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    [js_round(channel(p, q, hh + 1.0 / 3.0) * 255.0), js_round(channel(p, q, hh) * 255.0), js_round(channel(p, q, hh - 1.0 / 3.0) * 255.0)]
}

/// A colour with its hue turned `hue` degrees and its saturation and lightness moved by `sat` and `light`.
pub fn shift_colour(r: f64, g: f64, b: f64, hue: f64, sat: f64, light: f64) -> Rgb {
    let (h, s, l) = rgb_to_hsl(r, g, b);
    hsl_to_rgb(h + hue, clamp01(s + sat), clamp01(l + light))
}

/// `t` of the way from one colour to another.
pub fn mix_rgb(a: &[f64], b: &[f64], t: f64) -> Rgb {
    [js_round(a[0] + (b[0] - a[0]) * t), js_round(a[1] + (b[1] - a[1]) * t), js_round(a[2] + (b[2] - a[2]) * t)]
}

/// How quickly the wet load takes on what it passes over: a fraction of the gap closed at each dab.
pub const PICKUP_RATE: f64 = 0.25;

/// The colour the brush carries after one more dab, wet mode.
pub fn pick_up(load: &mut Rgb, under: &[u8; 4], rate: f64) {
    let k = clamp01((under[3] as f64 / 255.0) * rate);
    if k <= 0.0 {
        return;
    }
    for i in 0..3 {
        load[i] += (under[i] as f64 - load[i]) * k;
    }
}
