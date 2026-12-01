//! The document while it is being edited: the store with Undo and Redo (`src/core/store.ts`), the recipe draft that
//! records what a change did (immer's job in TypeScript), and keeping the selection across keys. No GPU, no UI.

pub mod animation;
pub mod choices;
pub mod doc;
pub mod draft;
pub mod edit_core;
pub mod effects;
pub mod edit_ops;
pub mod page_resize;
pub mod jsmap;
pub mod keymap_sets;
pub mod keys;
pub mod new_doc;
pub mod notes;
pub mod offset;
pub mod owners;
pub mod on_path;
pub mod registry;
pub mod select;
pub mod settle;
pub mod store;
pub mod tl;
pub mod variations;
pub mod boards;
pub mod flow;
pub mod flow_ops;

pub mod camera;
pub mod colour;
pub mod brush_library;
pub mod tool_options;
pub mod ui_memory;
pub mod ease;
pub mod folders;
pub mod gradient;
pub mod jv;
pub mod layer_kinds;
pub mod motion_path;
pub mod pose;
pub mod repeats;
pub mod rig;
pub mod rig_ops;
pub mod rig_tool;
pub mod rig_tools;
pub mod rig_weights;
pub mod shape_geom;
pub mod shape_kinds;
pub mod shape_tween;
pub mod shared_layers;
pub mod shared_drawings;
pub mod symbols;
pub mod trim_tween;
pub mod tween_cut;
pub mod slice;

pub use draft::{Draft, produce};
pub use store::{Store, UiPatch, UiState, UpdateOpts};
