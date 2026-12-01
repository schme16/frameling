//! Inks decide what colour a painted pixel becomes: a plain colour, one step along the palette ramp (shading), or a dither pattern
//! of two colours; plus the palette lock and mirror drawing (`src/pixel/ink.ts`). Pure.

use crate::dither::{dither_on, DitherPattern};
use crate::gradient::{GradientSpec, Ramp};
use crate::palette::{exact_index, shade_step, NearestCache, Palette};

pub type Rgba = [u8; 4];

#[derive(Clone, Debug)]
pub enum Ink {
    /// Every pixel gets this one colour whatever was there.
    Solid(Rgba),
    /// A pixel whose colour is in the palette moves one step along its ramp; clear and other pixels are left alone.
    Shade { palette: Palette, rgb: Vec<u8>, lighter: bool },
    /// The pattern's "on" pixels get `a` (the stroke colour), the rest get `b` (the fill colour), or stay as they were when `b` is none.
    Dither { pattern: DitherPattern, a: Rgba, b: Option<Rgba> },
    /// A gradient (`gradient.rs`): the colour for each pixel is how far along the line it sits, stepped through a ramp with a dither.
    Gradient { spec: Box<GradientSpec>, ramp: Ramp },
    /// Every colour the inner ink paints snaps to the nearest palette colour, with that colour's own opacity; clearing stays clearing.
    Locked { inner: Box<Ink>, rgb: Vec<u8>, solid: Vec<u8>, near: NearestCache },
}

impl Ink {
    pub fn solid(c: Rgba) -> Ink {
        Ink::Solid(c)
    }

    pub fn shade(p: &Palette, lighter: bool) -> Ink {
        Ink::Shade { palette: p.clone(), rgb: p.rgb(), lighter }
    }

    pub fn dither(pattern: DitherPattern, a: Rgba, b: Option<Rgba>) -> Ink {
        Ink::Dither { pattern, a, b }
    }

    pub fn gradient(spec: GradientSpec) -> Ink {
        let ramp = spec.ramp();
        Ink::Gradient { spec: Box::new(spec), ramp }
    }

    /// Wraps an ink so every colour it paints snaps to the palette (an empty palette leaves it as it is).
    pub fn locked(inner: Ink, p: &Palette) -> Ink {
        let rgb = p.rgb();
        if rgb.is_empty() {
            return inner;
        }
        Ink::Locked { inner: Box::new(inner), solid: p.alpha(), near: NearestCache::new(rgb.clone()), rgb }
    }

    /// Set when every pixel gets this one colour, so a row can be filled in one go.
    pub fn solid_colour(&self) -> Option<Rgba> {
        match self {
            Ink::Solid(c) => Some(*c),
            _ => None,
        }
    }

    /// The colour for pixel (x, y) given the pixel as it was before the stroke; None leaves the pixel alone.
    pub fn colour(&mut self, x: i64, y: i64, base: Rgba) -> Option<Rgba> {
        match self {
            Ink::Solid(c) => Some(*c),
            Ink::Shade { palette, rgb, lighter } => {
                if base[3] == 0 {
                    return None;
                }
                let idx = exact_index(rgb, base[0], base[1], base[2]);
                if idx < 0 {
                    return None;
                }
                let n = shade_step(palette, rgb, idx as usize, *lighter);
                if n == idx as usize {
                    return None;
                }
                Some([rgb[n * 3], rgb[n * 3 + 1], rgb[n * 3 + 2], base[3]])
            }
            Ink::Dither { pattern, a, b } => {
                if dither_on(*pattern, x, y) { Some(*a) } else { *b }
            }
            Ink::Gradient { spec, ramp } => spec.colour(ramp, x, y, base),
            Ink::Locked { inner, rgb, solid, near } => {
                let c = inner.colour(x, y, base)?;
                if c[3] == 0 {
                    return Some(c);
                }
                let n = near.get(c[0], c[1], c[2]) as usize;
                Some([rgb[n * 3], rgb[n * 3 + 1], rgb[n * 3 + 2], solid[n]])
            }
        }
    }
}

/// The colour a palette lock turns `c` into (for a single colour, like the bucket's).
pub fn snap_to_palette(c: Rgba, p: &Palette) -> Rgba {
    if c[3] == 0 || p.colors.is_empty() {
        return c;
    }
    let rgb = p.rgb();
    let n = NearestCache::new(rgb.clone()).get(c[0], c[1], c[2]) as usize;
    [rgb[n * 3], rgb[n * 3 + 1], rgb[n * 3 + 2], p.alpha()[n]]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Symmetry {
    #[default]
    Off,
    H,
    V,
    Both,
}

impl Symmetry {
    pub fn of(id: &str) -> Symmetry {
        match id {
            "h" => Symmetry::H,
            "v" => Symmetry::V,
            "both" => Symmetry::Both,
            _ => Symmetry::Off,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Symmetry::Off => "off",
            Symmetry::H => "h",
            Symmetry::V => "v",
            Symmetry::Both => "both",
        }
    }
}

/// The mirror setup for a grid: twice the lines' positions, in art pixel edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mirror {
    pub mode: Symmetry,
    pub ax2: i64,
    pub ay2: i64,
}

/// The line positions default to the centre.
pub fn make_mirror(mode: Symmetry, width: usize, height: usize, axis_x: Option<f64>, axis_y: Option<f64>) -> Mirror {
    let r = |v: f64| fl_pen::js_round(2.0 * v) as i64;
    Mirror { mode, ax2: r(axis_x.unwrap_or(width as f64 / 2.0)), ay2: r(axis_y.unwrap_or(height as f64 / 2.0)) }
}

/// The pixel and its mirror images. Duplicates (a pixel on the mirror line) are left out.
pub fn mirror_points(m: &Mirror, x: i64, y: i64) -> Vec<(i64, i64)> {
    let mut out = vec![(x, y)];
    if m.mode == Symmetry::Off {
        return out;
    }
    let (mx, my) = (m.ax2 - x - 1, m.ay2 - y - 1);
    let mut push = |p: (i64, i64)| {
        if !out.contains(&p) {
            out.push(p);
        }
    };
    if matches!(m.mode, Symmetry::H | Symmetry::Both) {
        push((mx, y));
    }
    if matches!(m.mode, Symmetry::V | Symmetry::Both) {
        push((x, my));
    }
    if m.mode == Symmetry::Both {
        push((mx, my));
    }
    out
}
