//! The Frameling document and the `.frameling` file, in Rust.
//!
//! A port of `src/core/format.ts` (the types) and `src/io/file.ts` (reading and writing). It must open every file any
//! Frameling ever saved, with the same repairs, and save files today's Frameling opens. Plain data: no GPU, no UI.

pub mod json;
pub mod strenum;
pub mod types;
pub mod blobs;
pub mod load;
pub mod save;
pub mod reuse;
pub mod patch;
pub mod packed;
pub mod history;
pub mod variations;
pub mod git;
