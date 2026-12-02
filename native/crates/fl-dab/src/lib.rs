//! The dab engine as pure logic: a brush made of stamped dabs onto a per-pixel surface. From `src/dab/` (and the bits of
//! `src/soft/maths.ts`, `src/dry/paper.ts` and `src/effects/blendPure.ts` it leans on), held to goldens from today's
//! TypeScript (`test/native/dab.gen.test.ts` writes `native/goldens/dab/`).
//!
//! No GPU here: where the dabs go (spacing, scatter, turning, the pen's dynamics and curves), what one dab looks like
//! (round, square or picture tip, edge, grain, dual brush), the colour (mixing, wet, hue shifts) and how it joins the layer
//! (blend modes) are all maths on bytes. `app/draw/dab` in `fl-app` drives it live and puts the stroke on the card.
//!
//! - `spec`: a brush, and reading one safely from saved data (`cleanDab`).
//! - `dynamics`, `curve`: what the pen and hand do to each dab.
//! - `path`: `DabPath`, the walk of dabs along a line, and the sampler for one dab's tip.
//! - `stroke`: `DabStroke`, the stroke on a surface (paint per pixel, wet mix, taper at the end, mirror).
//! - `texture`, `paper`: the paper a grain catches on, dual dots, texture pictures.
//! - `colour`, `blend`, `soft`: colour maths, blend modes and the paint-over maths.
//! - `sense`: the speed meter and a pointer's pen fields as the brush dynamics take them.

pub mod blend;
pub mod colour;
pub mod curve;
pub mod dynamics;
pub mod packed;
pub mod paper;
pub mod path;
pub mod pblend;
pub mod retouch;
pub mod rng;
pub mod sense;
pub mod soft;
pub mod spec;
pub mod stamp;
pub mod stroke;
pub mod texture;
pub mod value;

/// `Math.round`: halves go up.
pub use fl_pen::js_round;

pub(crate) fn clamp01(v: f64) -> f64 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// `Math.round(v * 1000) / 1000`.
pub(crate) fn r3(v: f64) -> f64 {
    js_round(v * 1000.0) / 1000.0
}

/// A number from saved data held to a range, or the fallback when it is missing or not a finite number.
pub(crate) fn num(v: Option<&serde_json::Value>, lo: f64, hi: f64, fallback: f64) -> f64 {
    match v.and_then(serde_json::Value::as_f64) {
        Some(x) if x.is_finite() => x.min(hi).max(lo),
        _ => fallback,
    }
}

/// `Math.hypot(a, b)` the way V8 does it: scaled by the larger, summed with Kahan compensation, then rooted. A plain hypot can
/// differ in the last digit, and a dab's turn can hang on that (a line that doubles back has a heading near nothing to normalise).
pub fn hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let max = a.max(b);
    if max.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0f64, 0.0f64);
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}
