//! `src/animation/settle.ts`: a still that gains frames turns animation on, in the same step, so what was added is
//! there to see and Undo takes both back. Switching to a longer artboard is not that, and neither is turning animation
//! off.

use fl_format::patch::Patch;
use serde_json::Value;

use crate::draft::Draft;
use crate::path;
use crate::store::{Before, SettleContext};

/// `stillGainedFrames`: true when this change made a drawing that was a hidden-animation still longer than one frame.
/// `before` is asked for only when the document now could be such a still.
pub fn still_gained_frames<'a>(doc: &Value, patches: &[Patch], before: impl FnOnce() -> &'a Value) -> bool {
    let off = |d: &Value| d.get("animated") == Some(&Value::Bool(false));
    let editing = |d: &Value| d.get("editing").is_some_and(|e| !e.is_null() && *e != Value::Bool(false));
    let len = |d: &Value| d.get("length").and_then(Value::as_f64).unwrap_or(f64::NAN);
    // The cheap half first: most documents are animated, and never need their earlier self looked at.
    if !off(doc) || editing(doc) || len(doc) <= 1.0 {
        return false;
    }
    let before = before();
    if !off(before) || editing(before) || len(before) > 1.0 {
        return false;
    }
    // Another artboard opening brings its own length with it.
    !patches.iter().any(|p| p.path.first().is_some_and(|s| s.is_key("activeArtboard")))
}

/// `settleAnimation`.
pub fn settle_animation(doc: &Value, ctx: &SettleContext) -> Option<Box<dyn FnOnce(&mut Draft)>> {
    let before: &Before = ctx.before;
    still_gained_frames(doc, ctx.patches, || before.get()).then(|| {
        Box::new(|d: &mut Draft| {
            if let Some(v) = d.at(&path!["animated"]) {
                *v = Value::Bool(true);
            }
        }) as Box<dyn FnOnce(&mut Draft)>
    })
}
