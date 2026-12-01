//! Dither patterns for the dither brush and the gradient (`src/pixel/dither.ts`). Pure.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DitherPattern {
    Checker,
    Light,
    Heavy,
    Lines,
    Columns,
    Grid,
    Bayer,
}

impl DitherPattern {
    pub const ALL: [(DitherPattern, &'static str, &'static str); 7] = [
        (DitherPattern::Checker, "checker", "Checker (half and half)"),
        (DitherPattern::Light, "light", "Light (one in four)"),
        (DitherPattern::Heavy, "heavy", "Heavy (three in four)"),
        (DitherPattern::Bayer, "bayer", "Sprinkle (one in eight)"),
        (DitherPattern::Lines, "lines", "Stripes across"),
        (DitherPattern::Columns, "columns", "Stripes down"),
        (DitherPattern::Grid, "grid", "Grid"),
    ];

    pub fn of(id: &str) -> Option<DitherPattern> {
        Self::ALL.iter().find(|(_, i, _)| *i == id).map(|(p, _, _)| *p)
    }

    pub fn id(self) -> &'static str {
        Self::ALL.iter().find(|(p, _, _)| *p == self).map(|(_, i, _)| *i).unwrap_or("checker")
    }

    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(p, _, _)| *p == self).map(|(_, _, l)| *l).unwrap_or("")
    }
}

const BAYER4: [i64; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const BAYER2: [i64; 4] = [0, 2, 3, 1];

fn modulo(v: i64, n: i64) -> i64 {
    ((v % n) + n) % n
}

/// True when (x, y) takes the stroke colour. Works for negative x and y too.
pub fn dither_on(p: DitherPattern, x: i64, y: i64) -> bool {
    let (mx, my) = (modulo(x, 4), modulo(y, 4));
    match p {
        DitherPattern::Checker => (x + y) & 1 == 0,
        DitherPattern::Light => {
            if my & 1 == 0 { mx == 0 } else { mx == 2 }
        }
        DitherPattern::Heavy => {
            if my & 1 == 0 { mx != 0 } else { mx != 2 }
        }
        DitherPattern::Lines => y & 1 == 0,
        DitherPattern::Columns => x & 1 == 0,
        DitherPattern::Grid => x & 1 == 0 || y & 1 == 0,
        DitherPattern::Bayer => BAYER4[(my * 4 + mx) as usize] < 2,
    }
}

/// How a pixel gradient turns "this far between two colours" into one colour or the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientDither {
    Bands,
    Chunky,
    Classic,
    Smooth,
    Grainy,
}

impl GradientDither {
    /// Id, label and the plain-words detail, in the order the options list them.
    pub const ALL: [(GradientDither, &'static str, &'static str, &'static str); 5] = [
        (GradientDither::Classic, "classic", "Classic", "The usual ordered pattern (a 4 by 4 grid), 16 shades between two colours."),
        (GradientDither::Smooth, "smooth", "Smooth", "A finer 8 by 8 pattern, 64 shades between two colours. The softest blend."),
        (GradientDither::Chunky, "chunky", "Chunky", "A 2 by 2 checker pattern, 4 shades. Bold and retro."),
        (GradientDither::Grainy, "grainy", "Grainy", "Scattered pixels with no pattern, like film grain."),
        (GradientDither::Bands, "bands", "Bands", "No dithering: hard steps from one colour to the next."),
    ];

    pub fn of(id: &str) -> Option<GradientDither> {
        Self::ALL.iter().find(|(_, i, _, _)| *i == id).map(|(g, ..)| *g)
    }

    pub fn id(self) -> &'static str {
        Self::ALL.iter().find(|(g, ..)| *g == self).map(|(_, i, ..)| *i).unwrap_or("classic")
    }
}

fn bayer8(x: i64, y: i64) -> i64 {
    4 * BAYER4[(((y & 3) * 4) + (x & 3)) as usize] + BAYER2[(((y >> 2) * 2) + (x >> 2)) as usize]
}

/// A steady scatter in (0, 1) for a pixel.
fn scatter(x: i64, y: i64) -> f64 {
    let mut h = ((x as i32).wrapping_mul(374761393)).wrapping_add((y as i32).wrapping_mul(668265263));
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
    h ^= ((h as u32) >> 16) as i32;
    ((h as u32) as f64 + 0.5) / 4294967296.0
}

/// The cut-off for a pixel, in (0, 1): a pixel further than this between two colours takes the second one.
pub fn gradient_threshold(style: GradientDither, x: i64, y: i64) -> f64 {
    let (mx, my) = (modulo(x, 8), modulo(y, 8));
    match style {
        GradientDither::Bands => 0.5,
        GradientDither::Chunky => (BAYER2[(((my & 1) * 2) + (mx & 1)) as usize] as f64 + 0.5) / 4.0,
        GradientDither::Classic => (BAYER4[(((my & 3) * 4) + (mx & 3)) as usize] as f64 + 0.5) / 16.0,
        GradientDither::Smooth => (bayer8(mx, my) as f64 + 0.5) / 64.0,
        GradientDither::Grainy => scatter(x, y),
    }
}
