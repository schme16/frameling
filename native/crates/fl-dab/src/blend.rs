//! How a pixel brush's paint joins what is already on the layer (`src/dab/blend.ts`, with the layer blend maths of
//! `src/effects/blendPure.ts` and `pixelBlend.ts`, the W3C compositing formula on straight RGBA bytes).

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    HardLight,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    LinearDodge,
    Subtract,
    Divide,
    Luminosity,
}

/// The modes a brush offers, in the order of the layer blend list ("add" is left out: Linear dodge does that job).
pub const BRUSH_BLENDS: [(&str, BlendMode); 19] = [
    ("normal", BlendMode::Normal),
    ("multiply", BlendMode::Multiply),
    ("screen", BlendMode::Screen),
    ("overlay", BlendMode::Overlay),
    ("soft-light", BlendMode::SoftLight),
    ("hard-light", BlendMode::HardLight),
    ("darken", BlendMode::Darken),
    ("lighten", BlendMode::Lighten),
    ("color-dodge", BlendMode::ColorDodge),
    ("color-burn", BlendMode::ColorBurn),
    ("difference", BlendMode::Difference),
    ("exclusion", BlendMode::Exclusion),
    ("hue", BlendMode::Hue),
    ("saturation", BlendMode::Saturation),
    ("color", BlendMode::Color),
    ("linear-dodge", BlendMode::LinearDodge),
    ("subtract", BlendMode::Subtract),
    ("divide", BlendMode::Divide),
    ("luminosity", BlendMode::Luminosity),
];

impl BlendMode {
    pub fn name(self) -> &'static str {
        BRUSH_BLENDS.iter().find(|(_, m)| *m == self).unwrap().0
    }
    /// The mode read from saved data, `fallback` for anything that is not one a brush offers.
    pub fn clean(v: Option<&serde_json::Value>, fallback: BlendMode) -> BlendMode {
        v.and_then(serde_json::Value::as_str).and_then(|s| BRUSH_BLENDS.iter().find(|(n, _)| *n == s)).map(|(_, m)| *m).unwrap_or(fallback)
    }
}

type Rgb = [f64; 3];

/// Rounding to a whole byte, half up, with a tiny nudge (`ROUND_NUDGE`).
fn to_byte(x: f64) -> u8 {
    (x * 255.0 + 0.5 + 1e-3).floor().clamp(0.0, 255.0) as u8
}

fn lum(c: &Rgb) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_colour(c: Rgb) -> Rgb {
    let l = lum(&c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 {
        out = out.map(|v| l + ((v - l) * l) / (l - n));
    }
    if x > 1.0 {
        out = out.map(|v| l + ((v - l) * (1.0 - l)) / (x - l));
    }
    out
}

fn set_lum(c: Rgb, l: f64) -> Rgb {
    let d = l - lum(&c);
    clip_colour([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: &Rgb) -> f64 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: &Rgb, s: f64) -> Rgb {
    let mut order = [0usize, 1, 2];
    order.sort_by(|a, b| (c[*a] - c[*b]).partial_cmp(&0.0).unwrap_or(Ordering::Equal));
    let [lo, mid, hi] = order;
    let mut out = [0.0; 3];
    if c[hi] > c[lo] {
        out[mid] = ((c[mid] - c[lo]) * s) / (c[hi] - c[lo]);
        out[hi] = s;
    }
    out
}

fn soft_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 {
        return b - (1.0 - 2.0 * s) * b * (1.0 - b);
    }
    let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
    b + (2.0 * s - 1.0) * (d - b)
}

fn hard_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 { b * 2.0 * s } else { b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0) }
}

fn channel(mode: BlendMode, b: f64, s: f64) -> f64 {
    match mode {
        BlendMode::Multiply => b * s,
        BlendMode::Screen => b + s - b * s,
        BlendMode::Overlay => hard_light(s, b),
        BlendMode::Darken => b.min(s),
        BlendMode::Lighten => b.max(s),
        BlendMode::ColorDodge => {
            if b == 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
        BlendMode::HardLight => hard_light(b, s),
        BlendMode::SoftLight => soft_light(b, s),
        BlendMode::Difference => (b - s).abs(),
        BlendMode::Exclusion => b + s - 2.0 * b * s,
        _ => s,
    }
}

fn blend_colour(mode: BlendMode, b: Rgb, s: Rgb) -> Rgb {
    match mode {
        BlendMode::Hue => set_lum(set_sat(&s, sat(&b)), lum(&b)),
        BlendMode::Saturation => set_lum(set_sat(&b, sat(&s)), lum(&b)),
        BlendMode::Color => set_lum(s, lum(&b)),
        BlendMode::Luminosity => set_lum(b, lum(&s)),
        _ => [channel(mode, b[0], s[0]), channel(mode, b[1], s[1]), channel(mode, b[2], s[2])],
    }
}

/// The mix of one colour channel for the three modes the canvas has no operation for.
fn pixel_channel(mode: BlendMode, b: f64, s: f64) -> f64 {
    match mode {
        BlendMode::LinearDodge => {
            if b + s < 1.0 { b + s } else { 1.0 }
        }
        BlendMode::Subtract => {
            if b > s { b - s } else { 0.0 }
        }
        _ => {
            if b == 0.0 {
                0.0
            } else if b >= s {
                1.0
            } else {
                b / s
            }
        }
    }
}

/// `base` with `colour` painted on it in a blend mode, `cov` (0 to 1) of the way (`blendPaint`, over `blendOnto`). Colour and base are
/// r, g, b, a bytes; the colour's own see-through counts, as it does for plain paint.
pub fn blend_paint(mode: BlendMode, base: &[u8; 4], colour: &[f64; 4], cov: f64, out: &mut [u8; 4]) {
    let alpha = cov.clamp(0.0, 1.0);
    let src: [u8; 4] = colour.map(|v| crate::js_round(v.clamp(0.0, 255.0)) as u8);
    *out = *base;
    let a_s = (src[3] as f64 / 255.0) * alpha;
    if a_s <= 0.0 {
        return;
    }
    let ab = base[3] as f64 / 255.0;
    let ar = a_s + ab - a_s * ab;
    let k = a_s / ar;
    let cb: Rgb = [base[0] as f64 / 255.0, base[1] as f64 / 255.0, base[2] as f64 / 255.0];
    let cs: Rgb = [src[0] as f64 / 255.0, src[1] as f64 / 255.0, src[2] as f64 / 255.0];
    let pixel = matches!(mode, BlendMode::LinearDodge | BlendMode::Subtract | BlendMode::Divide);
    for c in 0..3 {
        let v = if pixel {
            (1.0 - k) * cb[c] + k * ((1.0 - ab) * cs[c] + ab * pixel_channel(mode, cb[c], cs[c]))
        } else {
            let mix = if mode == BlendMode::Normal { cs } else { blend_colour(mode, cb, cs) };
            (1.0 - k) * cb[c] + k * ((1.0 - ab) * cs[c] + ab * mix[c])
        };
        out[c] = to_byte(v);
    }
    out[3] = to_byte(ar);
}
