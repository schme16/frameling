//! One pixel brush: everything that makes its dab and how dabs follow each other (`DabBrush`, `cleanDab` in `src/dab/maths.ts`).
//! Colour is never part of it.

use crate::blend::BlendMode;
use crate::dynamics::{DynRoute, FADE_DEFAULT, FADE_MAX, FADE_MIN, clean_routes};
use crate::stamp::{PixelStamp, parse_colour, read_pixel_stamp};
use crate::texture::{Dual, Grain, clean_dual, clean_grain};
use crate::{js_round, num, r3};
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipShape {
    Round,
    Square,
    Picture,
}

pub const TIP_SHAPES: [(&str, TipShape); 3] = [("round", TipShape::Round), ("square", TipShape::Square), ("picture", TipShape::Picture)];

/// A line that thins to a point at its ends, whatever the pen is doing. Lengths are in brush widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taper {
    pub start: f64,
    pub end: f64,
    pub size: f64,
    pub opacity: f64,
    pub start_opacity: Option<f64>,
}

pub const TAPER_MAX: f64 = 60.0;

/// A taper read from saved data: None when there is none or it does nothing.
pub fn clean_taper(raw: Option<&Value>) -> Option<Taper> {
    let r = raw?.as_object()?;
    let n = |k: &str, hi: f64, d: f64| match r.get(k).and_then(Value::as_f64) {
        Some(v) if v.is_finite() => js_round(v.min(hi).max(0.0) * 1000.0) / 1000.0,
        _ => d,
    };
    let mut t = Taper { start: n("start", TAPER_MAX, 0.0), end: n("end", TAPER_MAX, 0.0), size: n("size", 1.0, 1.0), opacity: n("opacity", 1.0, 0.0), start_opacity: None };
    let so = match r.get("startOpacity").and_then(Value::as_f64) {
        Some(v) if v.is_finite() => n("startOpacity", 1.0, t.opacity),
        _ => t.opacity,
    };
    if so != t.opacity {
        t.start_opacity = Some(so);
    }
    ((t.start > 0.0 || t.end > 0.0) && (t.size > 0.0 || t.opacity > 0.0)).then_some(t)
}

/// How much of a dab's width and opacity is left `along` pixels into a taper `length` pixels long (the tip is at 0).
pub fn taper_at(t: &Taper, along: f64, length: f64, opacity: f64) -> (f64, f64) {
    let k = if length <= 0.0 { 1.0 } else { (along / length).clamp(0.0, 1.0) };
    (1.0 - t.size * (1.0 - k), 1.0 - opacity * (1.0 - k))
}

/// One resolution of a picture tip: which cells have paint, and the colour and see-through of each.
#[derive(Clone, Debug)]
pub struct PictureLevel {
    pub w: usize,
    pub h: usize,
    pub mask: Vec<f32>,
    pub rgba: Vec<u8>,
}

/// A picture tip made ready to sample: the tip as it is saved, and smaller copies of it for dabs much smaller than it.
#[derive(Clone, Debug)]
pub struct Picture {
    pub stamp: PixelStamp,
    pub w: usize,
    pub h: usize,
    pub keep: bool,
    pub levels: Vec<PictureLevel>,
}

const MIN_LEVELLED_SIDE: usize = 33;
const MAX_HALVINGS: usize = 2;

fn halve(l: &PictureLevel) -> PictureLevel {
    let (w, h) = (l.w.div_ceil(2), l.h.div_ceil(2));
    let mut mask = vec![0f32; w * h];
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (mut m, mut a, mut r, mut g, mut b) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for dy in 0..2 {
                for dx in 0..2 {
                    let (sx, sy) = (x * 2 + dx, y * 2 + dy);
                    if sx >= l.w || sy >= l.h {
                        continue;
                    }
                    let i = sy * l.w + sx;
                    let ca = l.rgba[i * 4 + 3] as f64;
                    m += l.mask[i] as f64;
                    a += ca;
                    r += l.rgba[i * 4] as f64 * ca;
                    g += l.rgba[i * 4 + 1] as f64 * ca;
                    b += l.rgba[i * 4 + 2] as f64 * ca;
                }
            }
            let o = y * w + x;
            // The sum of four is a double in the TypeScript, and only the stored result is rounded to a float32.
            mask[o] = (m / 4.0) as f32;
            if a > 0.0 {
                rgba[o * 4] = js_round(r / a) as u8;
                rgba[o * 4 + 1] = js_round(g / a) as u8;
                rgba[o * 4 + 2] = js_round(b / a) as u8;
                rgba[o * 4 + 3] = js_round(a / 4.0) as u8;
            }
        }
    }
    PictureLevel { w, h, mask, rgba }
}

/// A picture brush made ready for sampling (`pictureOf`).
pub fn picture_of(st: &PixelStamp) -> Picture {
    let cols: Vec<[u8; 4]> = st.colours.iter().map(|h| parse_colour(h)).collect();
    let mut mask = vec![0f32; st.w * st.h];
    let mut rgba = vec![0u8; st.w * st.h * 4];
    for i in 0..mask.len() {
        let k = st.cells[i] as usize;
        if k > 0 {
            let c = cols[k - 1];
            mask[i] = if st.soft { (c[3] as f64 / 255.0) as f32 } else { 1.0 };
            rgba[i * 4..i * 4 + 4].copy_from_slice(&c);
        }
    }
    let mut levels = vec![PictureLevel { w: st.w, h: st.h, mask, rgba }];
    if st.w.max(st.h) >= MIN_LEVELLED_SIDE {
        for i in 0..MAX_HALVINGS {
            let next = halve(&levels[i]);
            levels.push(next);
        }
    }
    Picture { stamp: st.clone(), w: st.w, h: st.h, keep: st.keep, levels }
}

/// Which copy of a picture to sample for a dab drawn `s` pixels to a cell.
pub fn level_for(pic: &Picture, s: f64) -> usize {
    let want = if s >= 0.5 { 0 } else if s >= 0.25 { 1 } else { 2 };
    want.min(pic.levels.len() - 1)
}

#[derive(Clone, Debug)]
pub struct DabBrush {
    pub tip: TipShape,
    pub picture: Option<Arc<Picture>>,
    pub size: f64,
    pub hardness: f64,
    pub angle: f64,
    pub roundness: f64,
    pub follow: bool,
    pub spacing: f64,
    pub scatter: f64,
    pub size_jitter: f64,
    pub angle_jitter: f64,
    pub flow: f64,
    pub opacity: f64,
    pub aliased: bool,
    pub dynamics: Vec<DynRoute>,
    pub fade_length: f64,
    pub grain: Option<Grain>,
    pub dual: Option<Dual>,
    pub wet: f64,
    pub blend: BlendMode,
    pub taper: Option<Taper>,
    pub sharp: bool,
}

/// The widest a pixel brush may be. Frameling's own sliders stop at `SIZE_SLIDER_MAX`; a brush brought in from another app can be wider
/// (a halftone tip drawn as big as the page), so the format holds it.
pub const SIZE_RANGE: (f64, f64) = (1.0, 2000.0);
/// Where Frameling's own size sliders end.
pub const SIZE_SLIDER_MAX: f64 = 300.0;
pub const SPACING_RANGE: (f64, f64) = (0.01, 4.0);
pub const SCATTER_RANGE: (f64, f64) = (0.0, 2.0);
pub const FLOW_RANGE: (f64, f64) = (0.05, 1.0);
pub const ROUND_RANGE: (f64, f64) = (0.05, 1.0);
/// No two dabs closer than this, in pixels, whatever the spacing says.
pub const MIN_STEP: f64 = 0.5;

impl Default for DabBrush {
    fn default() -> DabBrush {
        DabBrush {
            tip: TipShape::Round,
            picture: None,
            size: 6.0,
            hardness: 1.0,
            angle: 0.0,
            roundness: 1.0,
            follow: false,
            spacing: 0.25,
            scatter: 0.0,
            size_jitter: 0.0,
            angle_jitter: 0.0,
            flow: 1.0,
            opacity: 1.0,
            aliased: true,
            dynamics: Vec::new(),
            fade_length: FADE_DEFAULT,
            grain: None,
            dual: None,
            wet: 0.0,
            blend: BlendMode::Normal,
            taper: None,
            sharp: false,
        }
    }
}

impl DabBrush {
    /// A brush read from saved or shared data. Anything missing or odd takes its default, and nothing stays out of range.
    pub fn clean(raw: &Value) -> DabBrush {
        clean_dab(Some(raw), &DabBrush::default())
    }

    /// True when the picture tip paints in the picture's own colours.
    pub fn keeps_colours(&self) -> bool {
        self.tip == TipShape::Picture && self.picture.as_ref().is_some_and(|p| p.keep)
    }

    /// True when the brush's paper stops paint that cannot reach a pit, so faint paint is specks on the peaks.
    pub fn gritty(&self) -> bool {
        self.grain.as_ref().is_some_and(|g| g.depth > 0.0 && !g.thin)
    }
}

/// A brush read from saved or shared data (`cleanDab`).
pub fn clean_dab(raw: Option<&Value>, base: &DabBrush) -> DabBrush {
    let empty = serde_json::Map::new();
    let r = raw.and_then(Value::as_object).unwrap_or(&empty);
    let picture: Option<Arc<Picture>> = match r.get("picture") {
        Some(Value::Null) => None,
        Some(p) => read_pixel_stamp(Some(p)).map(|s| Arc::new(picture_of(&s))),
        None => base.picture.clone(),
    };
    let mut tip = r.get("tip").and_then(Value::as_str).and_then(|s| TIP_SHAPES.iter().find(|(n, _)| *n == s)).map(|(_, t)| *t).unwrap_or(base.tip);
    if tip == TipShape::Picture && picture.is_none() {
        tip = TipShape::Round;
    }
    let boolean = |k: &str, d: bool| r.get(k).and_then(Value::as_bool).unwrap_or(d);
    let n = |k: &str, lo: f64, hi: f64, d: f64| num(r.get(k), lo, hi, d);
    let taper = if r.get("taper").is_none() { base.taper } else { clean_taper(r.get("taper")) };
    let sharp = match r.get("sharp") {
        None => base.sharp,
        Some(v) => v.as_bool() == Some(true),
    };
    DabBrush {
        tip,
        picture,
        size: js_round(n("size", SIZE_RANGE.0, SIZE_RANGE.1, base.size)),
        hardness: r3(n("hardness", 0.0, 1.0, base.hardness)),
        angle: js_round(((n("angle", -3600.0, 3600.0, base.angle) % 360.0) + 360.0) % 360.0),
        roundness: r3(n("roundness", ROUND_RANGE.0, ROUND_RANGE.1, base.roundness)),
        follow: boolean("follow", base.follow),
        spacing: r3(n("spacing", SPACING_RANGE.0, SPACING_RANGE.1, base.spacing)),
        scatter: r3(n("scatter", SCATTER_RANGE.0, SCATTER_RANGE.1, base.scatter)),
        size_jitter: r3(n("sizeJitter", 0.0, 1.0, base.size_jitter)),
        angle_jitter: r3(n("angleJitter", 0.0, 1.0, base.angle_jitter)),
        flow: r3(n("flow", FLOW_RANGE.0, 1.0, base.flow)),
        opacity: r3(n("opacity", FLOW_RANGE.0, 1.0, base.opacity)),
        aliased: boolean("aliased", base.aliased),
        dynamics: if r.get("dynamics").is_none() { base.dynamics.clone() } else { clean_routes(r.get("dynamics")) },
        fade_length: js_round(n("fadeLength", FADE_MIN, FADE_MAX, base.fade_length)),
        grain: if r.get("grain").is_none() { base.grain.clone() } else { clean_grain(r.get("grain")) },
        dual: if r.get("dual").is_none() { base.dual.clone() } else { clean_dual(r.get("dual")) },
        wet: r3(n("wet", 0.0, 1.0, base.wet)),
        blend: BlendMode::clean(r.get("blend"), base.blend),
        taper,
        sharp,
    }
}

/// The distance between dabs for a brush this wide: its spacing share of the width, and never under half a pixel.
pub fn step_for(size: f64, spacing: f64) -> f64 {
    MIN_STEP.max(size.max(0.5) * spacing)
}

/// Where the middle of a dab goes on an axis when whole pixels are wanted: an odd width centres on a pixel, an even one on a pixel corner.
pub fn snap_axis(v: f64, across: f64) -> f64 {
    if js_round(across) as i64 % 2 == 1 { v.floor() + 0.5 } else { js_round(v) }
}
