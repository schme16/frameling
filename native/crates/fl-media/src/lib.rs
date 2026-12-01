//! The per-pixel media: soft paint and the dry media (chalk, charcoal, pastel, crayon, pencil on paper). From `src/soft/`, `src/dry/`
//! and the paper tooth effect on vector lines, as pure logic held to goldens from today's TypeScript (`test/native/media.gen.test.ts`
//! writes `native/goldens/media/`). The paper itself, the dither threshold and the paint-over maths are `fl-dab`'s.
//!
//! - `soft`: the five soft tools (airbrush, soft brush, soft eraser, highlighter, smudge): the fall-off, the strokes, the palette snap.
//! - `dry`: the nine media and their paper maths, and the dry stroke.
//! - `tooth`: paper tooth on a vector line: the dabs along it and the picture they leave, for a view.
//! - `sheet`: the paper as a thing about the sheet, and which tools carry the Paper group.

pub mod dry;
pub mod settings;
pub mod sheet;
pub mod soft;
pub mod tooth;

pub use fl_dab::js_round;
pub use fl_dab::rng::to_i32;

pub(crate) fn clamp01(v: f64) -> f64 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// The byte a colour channel is stored as: held to 0 to 255 and rounded (halves up).
pub(crate) fn byte(v: f64) -> u8 {
    if v < 0.0 {
        0
    } else if v > 255.0 {
        255
    } else {
        js_round(v) as u8
    }
}

/// A number from saved data, or the fallback when it is not a finite one.
pub(crate) fn num_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}
