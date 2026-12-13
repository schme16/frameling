//! Whether a drawing is an animation (`src/core/animation.ts`, `src/animation/ops.ts`). `doc.animated` says so when it is there; an older
//! file (no field) is an animation when it has more than one frame. Turning animation off never deletes anything: the frames stay in the
//! file. Adding and removing are one undo step each, called "Add animation" and "Turn animation off". Held to `goldens/timeline-edit`
//! (`script-animation-on-and-off`).
//!
//! Turning it off can also take the timeline out for good (`remove_animation`): every layer, on every artboard, keeps the one drawing it
//! shows on the frame you are on (frame 1 on the artboards that aren't open), and the other frames, clips, markers and play range leave
//! the file. Still one undo step.

use serde_json::{json, Map, Value};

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

/// More than one frame drawn on the open artboard or any other: there is something a full removal would take away.
pub fn has_frames_anywhere(doc: &Value) -> bool {
    if has_frames(doc) {
        return true;
    }
    list(doc, "artboards").iter().filter_map(|a| a.get("content")).any(|c| {
        if f(c, "length") <= 1.0 {
            return false;
        }
        let mut starts: Vec<f64> = Vec::new();
        let shared = c.get("cels").and_then(Value::as_object).into_iter().flat_map(|m| m.values()).flat_map(|v| v.as_array().into_iter().flatten());
        for cel in list(c, "layers").iter().flat_map(|l| list(l, "cels")).chain(shared) {
            let st = f(cel, "start");
            if !starts.contains(&st) {
                starts.push(st);
            }
        }
        starts.len() > 1
    })
}

/// The cels of one layer cut down to the one showing on `frame`, moved to frame 1 and one frame long (no tween, no hold to stretch).
fn cel_kept(cels: &[Value], frame: f64) -> Value {
    let Some(c) = cels.iter().find(|c| frame >= f(c, "start") && frame < f(c, "start") + f(c, "length").max(1.0)) else { return json!([]) };
    let mut k = Map::new();
    for key in ["id", "drawingId", "name", "offset"] {
        if let Some(v) = c.get(key) {
            k.insert(key.into(), v.clone());
        }
    }
    k.insert("start".into(), num(0.0));
    k.insert("length".into(), num(1.0));
    json!([Value::Object(k)])
}

/// A stage (the document, or an artboard's content) cut down to frame `frame`: each layer keeps the drawing it shows then, and the
/// length, clips, markers, play range and clip flow go.
pub fn keep_one_frame(stage: &mut Value, frame: f64) {
    if let Some(Value::Array(ls)) = stage.get_mut("layers") {
        for l in ls.iter_mut() {
            let kept = cel_kept(list(l, "cels"), frame);
            if let Some(o) = l.as_object_mut() {
                o.insert("cels".into(), kept);
            }
        }
    }
    // Artboards that share one layer stack keep their cels by layer id.
    if let Some(Value::Object(m)) = stage.get_mut("cels") {
        for v in m.values_mut() {
            let kept = cel_kept(v.as_array().map_or(&[][..], Vec::as_slice), frame);
            *v = kept;
        }
    }
    if let Some(o) = stage.as_object_mut() {
        o.insert("length".into(), num(1.0));
        for k in ["clips", "markers"] {
            if o.contains_key(k) {
                o.insert(k.into(), json!([]));
            }
        }
        o.shift_remove("inOut");
        o.shift_remove("flow");
    }
}

/// The words for a full removal.
pub fn removed_words(frame: f64) -> String {
    format!("Animation is off and the timeline is gone. Every layer kept its drawing from frame {}.", frame + 1.0)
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

    /// Turns animation off and takes the timeline out of the file: every layer keeps the drawing it shows on `frame` (frame 1 on the
    /// artboards that aren't open), the rest goes, and drawings nothing uses any more are dropped. False when animation is not on, or
    /// can't be changed now.
    pub fn remove_animation(&mut self, frame: f64) -> bool {
        if !is_animated(self.store.doc()) || self.why_not_animation_now().is_some() {
            return false;
        }
        self.plain("Turn animation off", None, |d, _| {
            let root = d.root();
            keep_one_frame(root, frame);
            if let Some(Value::Array(boards)) = root.get_mut("artboards") {
                for b in boards.iter_mut() {
                    if let Some(c) = b.get_mut("content") {
                        keep_one_frame(c, 0.0);
                    }
                }
            }
            if let Some(o) = root.as_object_mut() {
                o.insert("animated".into(), Value::Bool(false));
            }
            crate::boards::prune_drawings(root);
        });
        self.store.set_ui(crate::store::UiPatch { frame: Some(0.0), playing: Some(false), ..Default::default() });
        true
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
    fn one_frame_is_kept_from_each_layer_and_the_timeline_bits_go() {
        let mut d = json!({
            "length": 12, "animated": true, "inOut": {"start": 0, "end": 5}, "flow": {}, "clips": [{"id": "q"}], "markers": [{"id": "m"}],
            "layers": [
                {"id": "a", "cels": [{"id": "c1", "start": 0, "length": 4, "drawingId": "d1", "tween": true}, {"id": "c2", "start": 4, "length": 8, "drawingId": "d2", "offset": {"x": 3, "y": 0}}]},
                {"id": "b", "cels": [{"id": "c3", "start": 0, "length": 2, "drawingId": "d3"}]}
            ]
        });
        keep_one_frame(&mut d, 6.0);
        assert_eq!(d["length"], json!(1.0));
        assert_eq!(d["layers"][0]["cels"], json!([{"id": "c2", "drawingId": "d2", "offset": {"x": 3, "y": 0}, "start": 0.0, "length": 1.0}]));
        assert_eq!(d["layers"][1]["cels"], json!([]));
        assert_eq!(d["clips"], json!([]));
        assert_eq!(d["markers"], json!([]));
        assert!(d.get("inOut").is_none() && d.get("flow").is_none());
    }

    #[test]
    fn shared_layer_artboards_are_cut_by_layer_id() {
        let mut c = json!({"length": 3, "layers": [], "cels": {"a": [{"id": "x", "start": 0, "length": 1, "drawingId": "d1"}, {"id": "y", "start": 1, "length": 2, "drawingId": "d2"}]}});
        keep_one_frame(&mut c, 0.0);
        assert_eq!(c["cels"]["a"], json!([{"id": "x", "drawingId": "d1", "start": 0.0, "length": 1.0}]));
    }

    #[test]
    fn frames_on_another_artboard_count_too() {
        let one = json!({"length": 1, "layers": [{"cels": [{"start": 0, "length": 1}]}]});
        assert!(!has_frames_anywhere(&one));
        let mut two = one.clone();
        two["artboards"] = json!([{"id": "b", "content": {"length": 4, "layers": [{"cels": [{"start": 0, "length": 2}, {"start": 2, "length": 2}]}]}}]);
        assert!(has_frames_anywhere(&two));
    }

    #[test]
    fn the_words_say_what_happened() {
        assert_eq!(added_words(&Added { frames: 24.0, kept: false }), "Animation is on, with 24 frames to draw on.");
        assert_eq!(hidden_words(&Hidden { kept: 0.0 }), "Animation is off. Add animation brings the timeline back.");
    }
}
