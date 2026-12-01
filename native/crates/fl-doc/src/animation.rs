//! Whether a drawing is an animation (`src/core/animation.ts`, `src/animation/ops.ts`). `doc.animated` says so when it is there; an older
//! file (no field) is an animation when it has more than one frame. Turning animation off never deletes anything: the frames stay in the
//! file. Adding and removing are one undo step each, called "Add animation" and "Turn animation off". Held to `goldens/timeline-edit`
//! (`script-animation-on-and-off`).

use serde_json::Value;

use crate::jv::{f, list, num, s_or_empty};
use crate::tl::ops::Ops;

/// Frames a vector drawing gets when animation is added to a single picture: two seconds at the usual rate.
pub const ANIMATION_FRAMES: f64 = 24.0;
/// Frames a pixel art drawing gets: four to play with.
pub const PIXEL_ANIMATION_FRAMES: f64 = 4.0;

/// `isAnimated`: the field when the file has one, otherwise more than one frame. Editing a symbol swaps in its own layers and length, so
/// the drawing's length is the one from before the edit began.
pub fn is_animated(doc: &Value) -> bool {
    let length = match list(doc, "editing").first() {
        Some(e) if f(e, "length") != 0.0 => f(e, "length"),
        _ => f(doc, "length"),
    };
    doc.get("animated").and_then(Value::as_bool).unwrap_or(length > 1.0)
}

/// `framesDrawn`: how many different frames hold a drawing of their own, across every layer.
pub fn frames_drawn(doc: &Value) -> usize {
    let mut starts: Vec<f64> = Vec::new();
    for l in list(doc, "layers") {
        for c in list(l, "cels") {
            let st = f(c, "start");
            if !starts.contains(&st) {
                starts.push(st);
            }
        }
    }
    starts.len()
}

/// `hasFrames`: longer than one frame and drawn on more than one.
pub fn has_frames(doc: &Value) -> bool {
    f(doc, "length") > 1.0 && frames_drawn(doc) > 1
}

/// `startFrames`: pixel art starts small, everything else gets two seconds.
pub fn start_frames(doc: &Value) -> f64 {
    let layers = list(doc, "layers");
    if !layers.is_empty() && layers.iter().all(|l| s_or_empty(l, "kind") == "pixel") { PIXEL_ANIMATION_FRAMES } else { ANIMATION_FRAMES }
}

/// What turning animation on did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Added {
    /// The frames the drawing has now.
    pub frames: f64,
    /// It already had frames (an animation turned back on) and none were added.
    pub kept: bool,
}

/// What turning animation off did: how many frames are still in the file, drawn on (0 when there were none to speak of).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hidden {
    pub kept: f64,
}

/// The words for what adding did.
pub fn added_words(a: &Added) -> String {
    if a.kept { format!("Animation is on. Your {} frames are back.", a.frames) } else { format!("Animation is on, with {} frames to draw on.", a.frames) }
}

/// The words for what hiding did, plain and with no blame.
pub fn hidden_words(h: &Hidden) -> String {
    if h.kept > 0.0 {
        format!("Animation is off. Your {} frames are kept in the file, and Add animation brings the timeline back with them.", h.kept)
    } else {
        "Animation is off. Add animation brings the timeline back.".into()
    }
}

pub const FINISH_THE_TILE: &str = "Finish editing the tile first, then add animation to the drawing.";
pub const ALREADY_ANIMATION: &str = "This drawing is already an animation.";
pub const NO_ANIMATION_TO_TURN_OFF: &str = "This drawing has no animation to turn off.";

impl<'a> Ops<'a> {
    /// `whyNotNow`: why animation can't be turned on or off right now, or None when it can.
    pub fn why_not_animation_now(&self) -> Option<&'static str> {
        self.store.nested_tag().map(|_| FINISH_THE_TILE)
    }

    /// `addAnimationNow`: turns animation on. None when it already is, or can't be changed now.
    pub fn add_animation(&mut self) -> Option<Added> {
        if is_animated(self.store.doc()) || self.why_not_animation_now().is_some() {
            return None;
        }
        self.plain("Add animation", None, |d, _| {
            d.put_key(&[], "animated", Some(Value::Bool(true)));
            if f(d.doc(), "length") > 1.0 {
                return Some(Added { frames: f(d.doc(), "length"), kept: true });
            }
            let n = start_frames(d.doc());
            d.put_key(&[], "length", Some(num(n)));
            Some(Added { frames: n, kept: false })
        })
    }

    /// `hideAnimationNow`: turns animation off: the timeline goes away and the picture stays on frame 1. None when it is not on, or can't be
    /// changed now.
    pub fn hide_animation(&mut self) -> Option<Hidden> {
        if !is_animated(self.store.doc()) || self.why_not_animation_now().is_some() {
            return None;
        }
        let out = self.plain("Turn animation off", None, |d, _| {
            let kept = if has_frames(d.doc()) { f(d.doc(), "length") } else { 0.0 };
            d.put_key(&[], "animated", Some(Value::Bool(false)));
            Some(Hidden { kept })
        });
        self.store.set_ui(crate::store::UiPatch { frame: Some(0.0), playing: Some(false), ..Default::default() });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_field_wins_and_an_old_file_goes_by_its_length() {
        assert!(!is_animated(&json!({"length": 1})));
        assert!(is_animated(&json!({"length": 5})));
        assert!(!is_animated(&json!({"length": 5, "animated": false})));
        assert!(is_animated(&json!({"length": 1, "animated": true})));
        assert!(is_animated(&json!({"length": 1, "editing": [{"length": 8}]})));
    }

    #[test]
    fn pixel_art_starts_with_four_frames_and_the_rest_with_two_seconds() {
        assert_eq!(start_frames(&json!({"layers": [{"kind": "pixel"}]})), 4.0);
        assert_eq!(start_frames(&json!({"layers": [{"kind": "pixel"}, {"kind": "vector"}]})), 24.0);
        assert_eq!(start_frames(&json!({"layers": []})), 24.0);
    }

    #[test]
    fn the_words_say_what_happened() {
        assert_eq!(added_words(&Added { frames: 24.0, kept: false }), "Animation is on, with 24 frames to draw on.");
        assert_eq!(hidden_words(&Hidden { kept: 0.0 }), "Animation is off. Add animation brings the timeline back.");
    }
}
