//! The pen modifier that is on right now, and what it does to how the pen behaves (`src/penmods/active.ts`). The modifier sits
//! OVER the person's own settings, so when it ends it is simply taken away and their settings are exactly as they were.

use crate::settings::{StabMode, ToolPen};

/// What a modifier does. Anything left out is not touched.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenEffect {
    /// At least this much stabilizer (0 to 100), so a steadier setting of your own still wins.
    pub stabilizer: Option<f64>,
    /// Forces the way the stabilizer works (the pull string).
    pub stab_mode: Option<StabMode>,
    /// How shaky the hand is, 0 to 1.
    pub wobble: Option<f64>,
    /// Every tool size is multiplied by this (0.35 is thin, 2.5 is fat).
    pub size: Option<f64>,
}

/// The factor every brush, pencil, eraser and outline size is multiplied by: 1 when nothing is on.
pub fn pen_size_factor(fx: Option<&PenEffect>) -> f64 {
    match fx.and_then(|f| f.size) {
        Some(s) if s.is_finite() && s > 0.0 => s,
        _ => 1.0,
    }
}

/// A tool's pen settings as the stroke about to start should see them, with the modifier laid over.
pub fn effective_tool_pen(tp: &ToolPen, fx: Option<&PenEffect>) -> ToolPen {
    let Some(fx) = fx else { return *tp };
    if fx.stabilizer.is_none() && fx.stab_mode.is_none() {
        return *tp;
    }
    let stabilizer = match fx.stabilizer {
        None => tp.stabilizer,
        Some(s) => tp.stabilizer.max(100f64.min(0f64.max(s))),
    };
    ToolPen { stabilizer, stab_mode: fx.stab_mode.unwrap_or(tp.stab_mode), ..*tp }
}
