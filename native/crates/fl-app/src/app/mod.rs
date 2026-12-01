//! The app, one folder per part: the shell (themes, menus, palette, keys) in `shell/`, the canvas in `canvas/`, the timeline in `timeline/`.

pub mod boards;
pub mod canvas;
pub mod cmd_feed;
pub mod colours;
pub mod controls;
pub mod ask;
pub mod dock;
pub mod draw;
pub mod edit;
pub mod drawings;
pub mod effects;
pub mod export;
pub mod extras;
pub mod files;
pub mod help;
pub mod flow;
pub mod history;
pub mod host;
pub mod brush_import;
pub mod imports;
pub mod layers;
pub mod lipsync;
pub mod mascot;
pub mod onboarding;
pub mod palette;
pub mod particles;
pub mod pen;
pub mod plugins;
pub mod perf;
pub mod prof;
pub mod quests;
pub mod prefs;
pub mod remote;
pub mod release;
pub mod rig;
pub mod shell;
pub mod sharing;
pub mod snap;
pub mod sound;
pub mod stream;
pub mod tablet;
pub mod timers;
// Parts of the timeline ported ahead for phase 5 (editing) are tested against goldens but not called yet.
#[allow(dead_code)]
pub mod timeline;
pub mod tool_options;
