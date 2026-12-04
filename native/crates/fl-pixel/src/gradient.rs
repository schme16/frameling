//! Gradients on pixel layers (`src/pixel/gradient.ts`): a gradient runs along a line you drag (or out from a middle point), and every
//! pixel takes the colour for how far along it sits. On a pixel layer that colour is one of a few real colours, mixed by an ordered
//! dither so the steps melt into each other. Pure; the tool is `fl-app`'s `app/draw/pixel/gradient.rs`.

use crate::dither::{gradient_threshold, GradientDither};
use crate::palette::palette_rgb;

pub type Rgba = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientColours {
    /// Steps through the palette colours between the two ends.
    Palette,
    /// Only the two end colours, dithered into each other.
    Two,
    /// A smooth mix of the two, with no dithering.
    Blend,
}

impl GradientColours {
    /// Id, label and plain-words detail, in the order the options list them.
    pub const ALL: [(GradientColours, &'static str, &'static str, &'static str); 3] = [
        (GradientColours::Palette, "palette", "Palette steps", "Steps through the palette colours between your two colours."),
        (GradientColours::Two, "two", "Two colours", "Only your two colours, dithered into each other."),
        (GradientColours::Blend, "blend", "Smooth", "A smooth mix of the two colours, with no dithering."),
    ];

    pub fn of(id: &str) -> GradientColours {
        Self::ALL.iter().find(|(_, i, ..)| *i == id).map(|(g, ..)| *g).unwrap_or(GradientColours::Palette)
    }

    pub fn id(self) -> &'static str {
        Self::ALL.iter().find(|(g, ..)| *g == self).map(|(_, i, ..)| *i).unwrap_or("palette")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientShape {
    Linear,
    Radial,
    Angular,
    Diamond,
}

impl GradientShape {
    pub const ALL: [(GradientShape, &'static str, &'static str); 4] = [
        (GradientShape::Linear, "linear", "Linear"),
        (GradientShape::Radial, "radial", "Radial"),
        (GradientShape::Angular, "angular", "Angular"),
        (GradientShape::Diamond, "diamond", "Diamond"),
    ];

    pub fn of(id: &str) -> GradientShape {
        Self::ALL.iter().find(|(_, i, _)| *i == id).map(|(g, ..)| *g).unwrap_or(GradientShape::Linear)
    }

    pub fn id(self) -> &'static str {
        Self::ALL.iter().find(|(g, ..)| *g == self).map(|(_, i, _)| *i).unwrap_or("linear")
    }
}

/// Where the gradient sits, in art pixels (fractions allowed): the start, and the end (or the edge of the circle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientLine {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// How far along the gradient the middle of pixel (x, y) is, from 0 (the start) to 1 (the end), clamped.
pub fn gradient_position(shape: GradientShape, g: &GradientLine, x: i64, y: i64) -> f64 {
    let (dx, dy) = (g.x1 - g.x0, g.y1 - g.y0);
    let (px, py) = (x as f64 + 0.5 - g.x0, y as f64 + 0.5 - g.y0);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return 0.0;
    }
    match shape {
        // Once round the start point, clockwise, beginning in the direction of the drag.
        GradientShape::Angular => {
            if px == 0.0 && py == 0.0 {
                return 0.0;
            }
            let turn = (py.atan2(px) - dy.atan2(dx)) / (std::f64::consts::PI * 2.0);
            ((turn % 1.0) + 1.0) % 1.0
        }
        // A square turned on its corner, with the corner where the drag ends.
        GradientShape::Diamond => {
            let len = len2.sqrt();
            let u = (px * dx + py * dy) / len;
            let v = (px * -dy + py * dx) / len;
            let t = (u.abs() + v.abs()) / len;
            if t > 1.0 { 1.0 } else { t }
        }
        GradientShape::Radial => ((px * px + py * py) / len2).sqrt().clamp(0.0, 1.0),
        GradientShape::Linear => ((px * dx + py * dy) / len2).clamp(0.0, 1.0),
    }
}

/// Colours in order along the gradient, with where each sits (0 to 1, rising).
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    pub colors: Vec<Rgba>,
    pub at: Vec<f64>,
}

pub fn two_ramp(a: Rgba, b: Rgba) -> Ramp {
    Ramp { colors: vec![a, b], at: vec![0.0, 1.0] }
}

fn js_round(v: f64) -> f64 {
    fl_pen::js_round(v)
}

/// A plain mix of two colours, `t` of the way from `a` to `b`.
pub fn mix_colors(a: Rgba, b: Rgba, t: f64) -> Rgba {
    let m = |i: usize| js_round(a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).clamp(0.0, 255.0) as u8;
    [m(0), m(1), m(2), m(3)]
}

const RAMP_SAMPLES: usize = 96;

type Lab = [f64; 3];

fn lin(v: f64) -> f64 {
    let c = v / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// A colour in OKLab, where equal steps look about equally different and a mix of two colours stays in between them in hue.
fn oklab(r: f64, g: f64, b: f64) -> Lab {
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s]
}

/// The palette colours a gradient from `a` to `b` steps through: walks the smooth mix of the two (by lightness, vividness and hue, in
/// OKLab) and notes the palette colour nearest each point; each colour that wins a stretch goes in the ramp, centred on that stretch.
pub fn palette_ramp(a: Rgba, b: Rgba, colors: &[String]) -> Ramp {
    if colors.is_empty() {
        return two_ramp(a, b);
    }
    let rgb = palette_rgb(colors);
    let labs: Vec<Lab> = (0..colors.len()).map(|i| oklab(rgb[i * 3] as f64, rgb[i * 3 + 1] as f64, rgb[i * 3 + 2] as f64)).collect();
    let la = oklab(a[0] as f64, a[1] as f64, a[2] as f64);
    let lb = oklab(b[0] as f64, b[1] as f64, b[2] as f64);
    let (ca, cb) = (la[1].hypot(la[2]), lb[1].hypot(lb[2]));
    // A grey has no hue of its own, so it takes the other end's.
    let mut ha = la[2].atan2(la[1]);
    let mut hb = lb[2].atan2(lb[1]);
    if ca < 0.02 {
        ha = hb;
    }
    if cb < 0.02 {
        hb = ha;
    }
    // The short way round the colour wheel.
    let mut dh = hb - ha;
    if dh > std::f64::consts::PI {
        dh -= 2.0 * std::f64::consts::PI;
    }
    if dh < -std::f64::consts::PI {
        dh += 2.0 * std::f64::consts::PI;
    }
    let mut out = Ramp { colors: Vec::new(), at: Vec::new() };
    let mut run: i64 = -1;
    let mut from = 0usize;
    let close = |out: &mut Ramp, run: i64, from: usize, end: usize| {
        let r = run as usize;
        out.colors.push([rgb[r * 3], rgb[r * 3 + 1], rgb[r * 3 + 2], 255]);
        out.at.push((from + end) as f64 / 2.0 / RAMP_SAMPLES as f64);
    };
    for i in 0..=RAMP_SAMPLES {
        let t = i as f64 / RAMP_SAMPLES as f64;
        let l = la[0] + (lb[0] - la[0]) * t;
        let c = ca + (cb - ca) * t;
        let aa = c * (ha + dh * t).cos();
        let bb = c * (ha + dh * t).sin();
        let mut k = 0usize;
        let mut best = f64::INFINITY;
        for (j, lab) in labs.iter().enumerate() {
            // Hue and vividness count more than lightness, so a grey never stands in for a colour.
            let d = (lab[0] - l).powi(2) + 6.0 * ((lab[1] - aa).powi(2) + (lab[2] - bb).powi(2));
            if d < best {
                best = d;
                k = j;
            }
        }
        if k as i64 != run {
            if run >= 0 {
                close(&mut out, run, from, i - 1);
            }
            run = k as i64;
            from = i;
        }
    }
    close(&mut out, run, from, RAMP_SAMPLES);
    // The two ends always sit at the very start and end.
    out.at[0] = 0.0;
    let n = out.at.len();
    out.at[n - 1] = 1.0;
    out
}

/// The colour for position `t` on a ramp, given the pixel's dither cut-off `thr`: the colour before or the one after.
pub fn ramp_colour(r: &Ramp, t: f64, thr: f64) -> Rgba {
    let n = r.colors.len();
    if n == 1 || t <= r.at[0] {
        return r.colors[0];
    }
    if t >= r.at[n - 1] {
        return r.colors[n - 1];
    }
    let mut i = 0;
    while i < n - 2 && t >= r.at[i + 1] {
        i += 1;
    }
    let f = (t - r.at[i]) / (r.at[i + 1] - r.at[i]);
    if f > thr { r.colors[i + 1] } else { r.colors[i] }
}

#[derive(Clone, Debug)]
pub struct GradientSpec {
    pub shape: GradientShape,
    pub line: GradientLine,
    /// The colour at the start, and at the end.
    pub from: Rgba,
    pub to: Rgba,
    pub colours: GradientColours,
    pub dither: GradientDither,
    /// The document palette (for palette steps).
    pub palette: Vec<String>,
    /// Leave clear pixels clear, and keep the alpha of painted ones.
    pub painted_only: bool,
    /// Where the gradient's own colour is see-through, leave the pixel as it was instead of clearing it (Aseprite paints only the coloured
    /// pixels). Off replaces whatever was there, see-through and all.
    pub keep_under: bool,
}

impl GradientSpec {
    /// The ramp this spec steps along (palette steps with fewer than two palette colours in the way fall back to the two ends).
    pub fn ramp(&self) -> Ramp {
        if self.colours == GradientColours::Palette {
            let r = palette_ramp(self.from, self.to, &self.palette);
            if r.colors.len() > 1 || self.palette.len() >= 2 {
                return r;
            }
        }
        two_ramp(self.from, self.to)
    }

    /// The colour for pixel (x, y) given the pixel as it was; None leaves it alone (only painted pixels, over a clear one).
    pub fn colour(&self, ramp: &Ramp, x: i64, y: i64, base: Rgba) -> Option<Rgba> {
        if self.painted_only && base[3] == 0 {
            return None;
        }
        let t = gradient_position(self.shape, &self.line, x, y);
        let c = if self.colours == GradientColours::Blend { mix_colors(self.from, self.to, t) } else { ramp_colour(ramp, t, gradient_threshold(self.dither, x, y)) };
        if self.keep_under && c[3] == 0 {
            return None;
        }
        Some([c[0], c[1], c[2], if self.painted_only { base[3] } else { c[3] }])
    }
}
