//! Plugins and Scripts: JavaScript that Frameling runs for you in an embedded engine (QuickJS), with the permissions you gave it and a
//! watchdog over it (`src/plugins/`, `src/scripts/`). This crate is everything but the windows: reading and checking a plugin package,
//! the powers and the questions about them, the checked changes a plugin may make to a drawing, the host's side of a running plugin
//! (what it may ask, how fast, and what comes of it), and the engine that runs its code. No GPU, no UI.

pub mod app_rules;
pub mod diagnostics;
pub mod docwire;
pub mod drawlist;
pub mod engine;
pub mod events;
pub mod features;
pub mod fingerprint;
pub mod js;
pub mod manager;
pub mod manifest;
pub mod net;
pub mod ops;
pub mod options;
pub mod pipe;
pub mod testing;
pub mod runtime;
pub mod script_run;
pub mod scripts;
pub mod shapes;
pub mod ui_schema;
pub mod watchdog;
pub mod wire;

pub use js::js_truthy;
