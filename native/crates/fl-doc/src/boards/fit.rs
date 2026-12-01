//! Fitting a shot into a picture of another size (`src/artboards/fit.ts`): joining, playing and exporting shots of different
//! sizes. "bars" keeps the whole shot and fills the rest with bars (letterbox or pillarbox); "fill" covers the whole picture and
//! crops what hangs over.

/// How a shot of another size fits the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitMode {
    Bars,
    Fill,
}

impl FitMode {
    /// The remembered answer's word ("bars" or "fill"), Fit when it is anything else.
    pub fn from_word(w: &str) -> FitMode {
        if w == "fill" { FitMode::Fill } else { FitMode::Bars }
    }
}

/// How the picture is sized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureSize {
    First,
    Largest,
    Custom,
}

impl PictureSize {
    pub fn from_word(w: &str) -> PictureSize {
        match w {
            "largest" => PictureSize::Largest,
            "custom" => PictureSize::Custom,
            _ => PictureSize::First,
        }
    }
}

/// Biggest picture side a custom size can be.
pub const MAX_PICTURE_SIDE: f64 = 8192.0;

fn clamp_side(n: f64) -> f64 {
    1f64.max(MAX_PICTURE_SIDE.min(fl_geom::js::round(if n.is_finite() { n } else { 1.0 })))
}

/// `pictureSizeFor`: the picture's size for shots of these sizes (in order): the first, the one with the most area, or the custom size.
pub fn picture_size_for(sizes: &[(f64, f64)], mode: PictureSize, custom: Option<(f64, f64)>) -> (f64, f64) {
    let first = sizes.first().copied().unwrap_or((1.0, 1.0));
    match mode {
        PictureSize::Custom => custom.map(|c| (clamp_side(c.0), clamp_side(c.1))).unwrap_or(first),
        PictureSize::Largest => sizes.iter().fold(first, |best, s| if s.0 * s.1 > best.0 * best.1 { *s } else { best }),
        PictureSize::First => first,
    }
}

/// The bars' colour: what Preferences says (`background`, `black` or `white`), given the picture's own background.
pub fn bar_color_for(choice: &str, background: Option<&str>) -> Option<String> {
    match choice {
        "black" => Some("#000000".into()),
        "white" => Some("#ffffff".into()),
        _ => background.map(str::to_string),
    }
}

/// A box in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Where a shot goes in the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// Scale from the shot to the picture.
    pub k: f64,
    /// Where the shot's top-left lands in the picture.
    pub x: f64,
    pub y: f64,
    /// The shot's size as placed.
    pub w: f64,
    pub h: f64,
    /// The bars, in picture space (empty when the shot fills the picture).
    pub bars: Vec<Bar>,
}

const EPS: f64 = 1e-6;

/// `fitPlacement`: where a shot of `sw` x `sh` goes in a picture of `W` x `H`, centred.
pub fn fit_placement(sw: f64, sh: f64, pw: f64, ph: f64, mode: FitMode) -> Placement {
    let k = if mode == FitMode::Fill { (pw / sw).max(ph / sh) } else { (pw / sw).min(ph / sh) };
    let (w, h) = (sw * k, sh * k);
    let (x, y) = ((pw - w) / 2.0, (ph - h) / 2.0);
    let mut bars = Vec::new();
    if mode == FitMode::Bars {
        if y > EPS {
            bars.push(Bar { x: 0.0, y: 0.0, w: pw, h: y });
            bars.push(Bar { x: 0.0, y: ph - y, w: pw, h: y });
        }
        if x > EPS {
            bars.push(Bar { x: 0.0, y: 0.0, w: x, h: ph });
            bars.push(Bar { x: pw - x, y: 0.0, w: x, h: ph });
        }
    }
    Placement { k, x, y, w, h, bars }
}

/// `sameSize`: true when a shot of this size needs no fitting into the picture.
pub fn same_size(sw: f64, sh: f64, pw: f64, ph: f64) -> bool {
    sw == pw && sh == ph
}
