//! The tool rail as a part of the dock (`ToolStrip.tsx`, `toolRail.ts` and the `.ui-tools` rules of `ui.css`): how its tools are
//! grouped and ordered, how wide it is, and the buttons themselves.

pub mod arrange;
pub mod builder;
pub mod carry;
pub mod commands;
pub mod drop;
pub mod menus;
pub mod plan;
pub mod ui;
pub mod stacks;
pub mod width;

/// The tools that only mean something once a drawing has animation, so they are left off the rail on a still (`src/core/animationOnly.ts`).
pub const ANIMATION_ONLY_TOOLS: [&str; 3] = ["motion-path", "record-move", "shape-hints"];

#[cfg(test)]
mod tests;
