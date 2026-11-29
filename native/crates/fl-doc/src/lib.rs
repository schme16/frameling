//! The document while it is being edited: the store with Undo and Redo (`src/core/store.ts`), the recipe draft that
//! records what a change did (immer's job in TypeScript), and keeping the selection across keys. No GPU, no UI.

pub mod choices;
pub mod doc;
pub mod draft;
pub mod edit_core;
pub mod jsmap;
pub mod keymap_sets;
pub mod keys;
pub mod offset;
pub mod owners;
pub mod on_path;
pub mod registry;
pub mod select;
pub mod settle;
pub mod store;
pub mod variations;

pub use draft::{Draft, produce};
pub use store::{Store, UiPatch, UiState, UpdateOpts};
