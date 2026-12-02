//! Quests, the gamified tutorials (`src/quests`): the catalogue (`catalogue.rs`), what counts as done for every step (`checks.rs`, `predicates.rs`),
//! the engine that plays one (`engine.rs`), what is remembered between runs (`saved.rs`) and where the card sits (`place.rs`). Held to today's
//! TypeScript by `goldens/quests` (`test/native/quests.gen.test.ts`).

pub mod catalogue;
pub mod checks;
pub mod demos;
pub mod effects;
pub mod engine;
pub mod pages;
pub mod panel;
pub mod place;
pub mod predicates;
pub mod runtime;
pub mod sentences;
pub mod saved;
pub mod targets;
pub mod types;
pub mod ui;

#[cfg(test)]
mod tests;
