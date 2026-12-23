//! The file side of the app: New, Open, Save, Save as, Send a copy, Close, the unsaved-changes question, Open recent, the
//! autosave and Recover unsaved work. One file a concern:
//!
//! - `names.rs`: file names and the window title.
//! - `recent.rs`: the recent list (`files.json`, the shape Electron keeps).
//! - `recovery.rs`: the autosave copy and the copies put aside for a week (`autosave/`, the shape Electron keeps).

pub mod b64;
pub mod ctl;
pub mod dialogs;
pub mod disk;
pub mod favourites;
pub mod font_chooser;
pub mod git_cli;
pub mod git_setup;
pub mod new_doc;
pub mod names;
pub mod pictures;
pub mod picker;
pub mod pixel_chooser;
pub mod quill;
pub mod recent;
pub mod recovery;
pub mod saver;
pub mod sheet;
pub mod snapshot;
pub mod template_window;
pub mod templates;
pub mod ui;
pub mod way_art;
pub mod words;
pub mod yours;

#[cfg(test)]
mod roundtrip_tests;
#[cfg(test)]
mod steady_tests;
