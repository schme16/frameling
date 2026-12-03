//! Quill: his sprite sheet and timing (`timing.rs`), who holds him when several places want him (`claims.rs`), his little performances
//! (`scripts.rs`), his words (`lines.rs`) and what he picks to say (`choices.rs`). Held to today's TypeScript by `goldens/mascot`.

pub mod choices;
pub mod claims;
pub mod lines;
pub mod pencils;
pub mod scripts;
pub mod stage;
pub mod timing;

#[cfg(test)]
mod tests;
