//! Bringing work in from elsewhere, as plain functions: bytes in, a document out (`src/aseprite/`, `src/import/`,
//! `src/pixel/import/`). Nothing here draws or asks: the window, the dialogs and the undo steps are in fl-app
//! (`app/imports/`). Each importer is held to today's TypeScript through the goldens in `native/goldens/import/`.

pub mod aseprite;
pub mod bmp;
pub mod brushes;
pub mod common;
pub mod craft;
pub mod layered;
pub mod picture;
pub mod sequence;
pub mod pieces;
pub mod reference;
pub mod sprite;
pub mod svg;
pub mod video;

pub use common::{Made, Placed, Problem, new_doc, trim_pixels};
