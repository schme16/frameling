//! fl-particles: particle emitters, the way `src/particles/` does them.
//!
//! - `model`: the maths (seeded, so a frame is the same every time), the presets and the emitter's box.
//! - `draw`: posing an emitter for a frame, and what each particle is made of (`Piece`s, for the renderer).
//! - `sprites`: every particle as a small piece with a matrix, for the formats that can't draw them the canvas way.
//! - `kind`: the emitter as a kind of shape, registered with text's.
//!
//! Held to `native/goldens/particles` (`test/native/particles.gen.test.ts`): today's particle positions, pictures and exports.

pub mod draw;
pub mod kind;
pub mod model;
pub mod sprites;
