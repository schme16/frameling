//! Aseprite files (`src/aseprite/`): the reader (`parse`) and the mapping to a Frameling document (`convert`).

pub mod convert;
pub mod parse;

pub use convert::*;
pub use parse::*;
