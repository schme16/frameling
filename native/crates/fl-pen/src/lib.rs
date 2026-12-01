//! The pen, as pure logic: what a pen's pressure, tilt and buttons mean, and what happens to a pointer's samples before a
//! tool sees them. No window, no GPU, no system calls, so it is held to what today's TypeScript does (`src/tablet/`,
//! `src/penmods/` and the pen path of `src/canvas/engine.ts`, goldens in `native/goldens/pen/`).
//!
//! - `curve`: the pressure curve, its minimum and maximum (`curve.ts`).
//! - `tilt`: altitude, azimuth and lean from a pen's two tilt angles (`tilt.ts`).
//! - `settings`: the Pen and tablet settings, read and repaired the way `cleanPen` does (`settings.ts`).
//! - `input`: a pointer sample's pen fields: pressure through the curve, tilt and twist (`input.ts`).
//! - `buttons`: what a press means: the tip, the eraser end, a barrel button (`buttons.ts`).
//! - `tool`: which end of the pen is down when the system does not say (`tool.ts`).
//! - `dynamics`: what pressure and tilt do to a mark's size, opacity and flow (`dynamics.ts`).
//! - `stabilizer`, `wobble`, `effect`, `filter`: what steadies (or shakes) the line while a stroke is drawn (`stabilizer.ts`, `penmods/`).
//! - `touch`: palm rejection (`touch.ts`).
//! - `stream`: a pointer event in, what the tool is told out: the engine's pen path (`engine.ts`, `stream.ts`).

pub mod buttons;
pub mod curve;
pub mod dynamics;
pub mod effect;
pub mod filter;
pub mod input;
pub mod settings;
pub mod stabilizer;
pub mod stream;
pub mod tilt;
pub mod tool;
pub mod touch;
pub mod wobble;

/// `Math.round`: halves go up, so -2.5 is -2 and 2.5 is 3.
pub fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

pub(crate) fn clamp01(v: f64) -> f64 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// `Math.hypot`. V8 scales before it squares, so very large and very small values come out the same; for the sizes a pen
/// sends this is the same to the last digit or two.
pub(crate) fn hypot(a: f64, b: f64) -> f64 {
    libm::hypot(a, b)
}
