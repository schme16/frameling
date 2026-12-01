//! Particles (`src/particles/`): sparkles, smoke, rain, snow, confetti and dust that move on their own. The emitter is a kind of shape
//! (`fl-particles`: where every particle is at any moment, from the seed), drawn by the renderer like everything else. Here are the ways to
//! make and change one: the commands (`commands.rs`), the edits with today's undo names (`ops.rs`) and the Particles panel (`panel.rs`).
//!
//! Left for later: the emitter's own on-canvas handle (select it by its box and move it like any shape), and the Particles quest.

pub mod commands;
pub mod ops;
pub mod panel;

#[cfg(test)]
mod tests;
