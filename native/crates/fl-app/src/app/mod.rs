//! The app, one folder per part: the shell (themes, menus, palette, keys) in `shell/`, the canvas in `canvas/`, the timeline in `timeline/`.

/// Gives memory the program has freed back to the system (the allocator keeps what a big squeeze left behind otherwise).
pub fn release_memory() {
    // SAFETY: a plain call into the allocator that collects free pages; it takes no pointers.
    unsafe { libmimalloc_sys::mi_collect(true) };
}

#[cfg(test)]
mod bless;
pub mod about;
pub mod more6;
pub mod boards;
pub mod camera;
pub mod preview;
pub mod ways;
pub mod brushes;
pub mod canvas;
pub mod cmd_feed;
pub mod colours;
pub mod controls;
pub mod convert;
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
pub mod font;
pub mod history;
pub mod help_cmds;
pub mod host;
pub mod brush_import;
pub mod imports;
pub mod layers;
pub mod library;
pub mod lipsync;
pub mod marks;
pub mod mascot;
pub mod notes;
pub mod nudge;
pub mod onboarding;
pub mod palette;
pub mod particles;
pub mod pen;
pub mod pen_script;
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
pub mod status;
pub mod tiles;
pub mod wheel;
pub mod timelapse;
pub mod timers;
// Parts of the timeline ported ahead for phase 5 (editing) are tested against goldens but not called yet.
#[allow(dead_code)]
pub mod tabs;
pub mod timeline;
pub mod tool_options;
