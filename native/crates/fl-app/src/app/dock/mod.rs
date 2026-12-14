//! The dock: the panels in four zones around the canvas, tabs you can drag, splitters you can pull, floating windows. The pure parts
//! are ported from `src/ui` and held to goldens that today's TypeScript writes (`test/native/dock.gen.test.ts`).

#![allow(dead_code)]
#![allow(deprecated)]

pub mod back;
pub mod commands;
pub mod demo;
pub mod drag;
pub mod fit;
pub mod floats;
pub mod flow;
#[cfg(test)]
pub mod idcheck;
pub mod info;
pub mod lock;
pub mod menus;
pub mod model;
pub mod overlays;
pub mod panel;
pub mod rects;
pub mod right;
pub mod screens;
pub mod share;
pub mod stack;
pub mod still_timeline;
pub mod state;
pub mod timeline_panel;
pub mod tip;
pub mod toast;
pub mod toolrail;
pub mod ui;
pub mod view;

#[allow(unused_imports)]
pub use panel::{Panel, PanelCx};
pub use ui::{Dock, Env};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;
