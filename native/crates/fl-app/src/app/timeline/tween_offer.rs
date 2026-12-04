//! The offer of in-betweens (`src/timeline/tweenOffer.ts`): click a frame between two keys and a small offer to make them appears on
//! that span. Detection is pure; what is offered and what was turned down is a little state the grid draws.
//!
//! Making the in-betweens is still to come, and it is a day or two, not a one-liner: `makeTween` (`src/symbols/ops.ts`) wraps a plain
//! drawing in a symbol first (`makeSymbol`, `wrapIfPlain`; `shape_geom::shapes_bounds` and `symbols::new_instance` are
//! already here), cuts or adds the end key, and for pixel layers goes through `makePixelSymbol` (trim the pixels, make a symbol with a
//! pixel layer inside, put the instance on a vector layer in the same place). The offer chip itself (`TweenOfferView` in `Grid.tsx`:
//! where it sits, the two buttons, closing when the playhead leaves the span) is not drawn here yet either. The detection below is
//! the same as today's and held to its goldens.

use fl_doc::jv::{has, list, s, s_or_empty, truthy};
use fl_doc::symbols::is_instance;
use serde_json::Value;

/// What to offer for a click: the key the in-betweens would start from and the one they would end on.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenOffer {
    pub layer_id: String,
    pub cel_id: String,
    pub next_id: String,
    /// The span on the timeline: from the first key's frame to the frame before the next key.
    pub start: f64,
    pub end: f64,
    /// Both keys are plain drawings (no symbols), so morphing makes sense too.
    pub morph: bool,
}

fn plain(doc: &Value, cel: &Value) -> bool {
    let d = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId"));
    d.as_deref().is_some_and(|d| s(d, "kind") == Some("vector") && !list(d, "shapes").iter().any(is_instance))
}

/// What to offer for a click on `frame` of `layer` (`tweenOfferAt`): a frame after a key (held, or empty) with another key later
/// on, and no in-betweens there yet. Clicking a key itself offers nothing; that is where you draw. `pixel_art` says whether a
/// pixel drawing has anything painted in it.
pub fn tween_offer_at(doc: &Value, layer: &Value, frame: f64, pixel_art: &dyn Fn(Option<&Value>) -> bool) -> Option<TweenOffer> {
    let kind = s_or_empty(layer, "kind");
    if has(layer, "locked") || !matches!(kind, "vector" | "camera" | "pixel") {
        return None;
    }
    if kind == "vector" && has(layer, "rig") {
        return None;
    }
    let (mut prev, mut next): (Option<&Value>, Option<&Value>) = (None, None);
    for c in list(layer, "cels") {
        if fl_doc::jv::f(c, "start") <= frame {
            prev = Some(c);
        } else {
            next = Some(c);
            break;
        }
    }
    let (prev, next) = (prev?, next?);
    if fl_doc::jv::f(prev, "start") == frame || truthy(prev.get("tween")) {
        return None;
    }
    let drawn = fl_format::packed::drawing(doc, s_or_empty(prev, "drawingId"));
    let d = drawn.as_deref();
    if kind == "vector" && !d.is_some_and(|d| s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty()) {
        return None;
    }
    // Pixel art moves between two drawings that both have something painted (each becomes a symbol when you accept).
    if kind == "pixel" && !(pixel_art(d) && pixel_art(fl_format::packed::drawing(doc, s_or_empty(next, "drawingId")).as_deref())) {
        return None;
    }
    Some(TweenOffer {
        layer_id: s_or_empty(layer, "id").to_string(),
        cel_id: s_or_empty(prev, "id").to_string(),
        next_id: s_or_empty(next, "id").to_string(),
        start: fl_doc::jv::f(prev, "start"),
        end: fl_doc::jv::f(next, "start") - 1.0,
        morph: kind == "vector" && plain(doc, prev) && plain(doc, next),
    })
}

/// What is offered now, and the spans that were turned down (by the layer as it was then: any change to the layer makes it
/// different, so it can offer again).
#[derive(Default)]
pub struct OfferState {
    pub offer: Option<TweenOffer>,
    dismissed: Vec<(Value, String)>,
}

impl OfferState {
    /// Offers in-betweens for a click, if there is something to offer and it was not turned down (`offerTweenAt`). `on` is the
    /// "show the offer" choice, and it never shows inside a symbol.
    pub fn offer_at(&mut self, doc: &Value, layer: &Value, frame: f64, on: bool, pixel_art: &dyn Fn(Option<&Value>) -> bool) {
        let o = if on && !doc.get("editing").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) { tween_offer_at(doc, layer, frame, pixel_art) } else { None };
        let no = o.as_ref().is_some_and(|o| self.dismissed.iter().any(|(l, c)| l == layer && *c == o.cel_id));
        self.offer = if no { None } else { o };
    }

    /// "No thanks": it will not offer this span again until something changes (`dismissTweenOffer`).
    pub fn dismiss(&mut self, doc: &Value) {
        let Some(o) = self.offer.take() else { return };
        if let Some(layer) = list(doc, "layers").iter().find(|l| s(l, "id") == Some(o.layer_id.as_str())) {
            // The ones for layers that have changed since can never match again.
            let layers = list(doc, "layers");
            self.dismissed.retain(|(l, _)| layers.iter().any(|x| x == l));
            self.dismissed.push((layer.clone(), o.cel_id));
        }
    }

    /// Closes the offer without remembering anything (playback started, the frame moved away).
    pub fn close(&mut self) {
        self.offer = None;
    }

    /// Closes the offer when it no longer fits (`installTweenOffer`): playing, the playhead or layer moved off the span, or the
    /// span changed.
    pub fn keep_if_fits(&mut self, doc: &Value, playing: bool, frame: f64, active_layer: Option<&str>, pixel_art: &dyn Fn(Option<&Value>) -> bool) {
        let Some(o) = &self.offer else { return };
        let layer = list(doc, "layers").iter().find(|l| s(l, "id") == Some(o.layer_id.as_str()));
        let still = layer.and_then(|l| tween_offer_at(doc, l, (o.start + 1.0).max(o.end.min(frame)), pixel_art));
        if playing || active_layer != Some(o.layer_id.as_str()) || frame <= o.start || frame > o.end || still.is_none_or(|s| s.cel_id != o.cel_id) {
            self.offer = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn art(d: Option<&Value>) -> bool {
        d.is_some_and(|d| s(d, "kind") == Some("pixel") && has(d, "painted"))
    }

    fn doc() -> Value {
        json!({
            "length": 10,
            "layers": [{
                "id": "l1", "kind": "vector",
                "cels": [
                    { "id": "a", "start": 0, "length": 3, "drawingId": "d1" },
                    { "id": "b", "start": 6, "length": 2, "drawingId": "d2" }
                ]
            }],
            "drawings": {
                "d1": { "kind": "vector", "shapes": [{ "id": "s", "type": "stroke" }] },
                "d2": { "kind": "vector", "shapes": [{ "id": "t", "type": "stroke" }] }
            },
        })
    }

    #[test]
    fn a_frame_after_a_key_with_another_key_later_is_offered() {
        let d = doc();
        let l = &list(&d, "layers")[0];
        let o = tween_offer_at(&d, l, 1.0, &art).expect("offered");
        assert_eq!((o.start, o.end, o.cel_id.as_str(), o.next_id.as_str(), o.morph), (0.0, 5.0, "a", "b", true));
        // The empty frames after the held drawing count too.
        assert!(tween_offer_at(&d, l, 4.0, &art).is_some());
    }

    #[test]
    fn a_key_itself_the_last_key_and_a_tweened_key_offer_nothing() {
        let mut d = doc();
        let l = list(&d, "layers")[0].clone();
        assert!(tween_offer_at(&d, &l, 0.0, &art).is_none(), "clicking a key is where you draw");
        assert!(tween_offer_at(&d, &l, 7.0, &art).is_none(), "nothing after the last key");
        d["layers"][0]["cels"][0]["tween"] = json!({ "kind": "classic" });
        let l = list(&d, "layers")[0].clone();
        assert!(tween_offer_at(&d, &l, 1.0, &art).is_none(), "already has in-betweens");
    }

    #[test]
    fn locked_ruled_empty_and_other_kinds_offer_nothing() {
        let mut d = doc();
        d["layers"][0]["locked"] = json!(true);
        assert!(tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).is_none());
        d["layers"][0]["locked"] = json!(false);
        d["layers"][0]["rig"] = json!({ "bones": [] });
        assert!(tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).is_none(), "a puppet layer");
        d["layers"][0]["rig"] = Value::Null;
        d["drawings"]["d1"]["shapes"] = json!([]);
        assert!(tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).is_none(), "a blank drawing has nothing to move");
        d["layers"][0]["kind"] = json!("tilemap");
        assert!(tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).is_none());
    }

    #[test]
    fn pixel_art_needs_something_painted_on_both() {
        let mut d = doc();
        d["layers"][0]["kind"] = json!("pixel");
        d["drawings"]["d1"] = json!({ "kind": "pixel", "painted": true });
        d["drawings"]["d2"] = json!({ "kind": "pixel" });
        assert!(tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).is_none());
        d["drawings"]["d2"]["painted"] = json!(true);
        let o = tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).expect("both painted");
        assert!(!o.morph, "pixel art does not morph");
    }

    #[test]
    fn a_symbol_in_either_drawing_takes_morph_away() {
        let mut d = doc();
        d["drawings"]["d2"]["shapes"] = json!([{ "id": "i", "type": "instance" }]);
        let o = tween_offer_at(&d, &list(&d, "layers")[0].clone(), 1.0, &art).expect("still offered");
        assert!(!o.morph);
    }

    #[test]
    fn turning_it_down_sticks_until_the_layer_changes() {
        let mut d = doc();
        let mut st = OfferState::default();
        let layer = list(&d, "layers")[0].clone();
        st.offer_at(&d, &layer, 1.0, true, &art);
        assert!(st.offer.is_some());
        st.dismiss(&d);
        assert!(st.offer.is_none());
        st.offer_at(&d, &layer, 2.0, true, &art);
        assert!(st.offer.is_none(), "it won't ask again here");
        d["layers"][0]["cels"][1]["start"] = json!(7);
        let layer = list(&d, "layers")[0].clone();
        st.offer_at(&d, &layer, 2.0, true, &art);
        assert!(st.offer.is_some(), "the layer changed, so it can offer again");
        st.offer_at(&d, &layer, 2.0, false, &art);
        assert!(st.offer.is_none(), "the choice can turn it off");
    }

    #[test]
    fn it_goes_when_the_playhead_leaves_the_span_or_playing_starts() {
        let d = doc();
        let layer = list(&d, "layers")[0].clone();
        let mut st = OfferState::default();
        st.offer_at(&d, &layer, 2.0, true, &art);
        st.keep_if_fits(&d, false, 3.0, Some("l1"), &art);
        assert!(st.offer.is_some(), "still inside the span");
        st.keep_if_fits(&d, false, 6.0, Some("l1"), &art);
        assert!(st.offer.is_none(), "the playhead went past the next key");
        st.offer_at(&d, &layer, 2.0, true, &art);
        st.keep_if_fits(&d, true, 3.0, Some("l1"), &art);
        assert!(st.offer.is_none(), "playing");
        st.offer_at(&d, &layer, 2.0, true, &art);
        st.keep_if_fits(&d, false, 0.0, Some("l1"), &art);
        assert!(st.offer.is_none(), "back on the key");
        st.offer_at(&d, &layer, 2.0, true, &art);
        st.keep_if_fits(&d, false, 3.0, Some("other"), &art);
        assert!(st.offer.is_none(), "another layer");
    }

    #[test]
    fn nothing_is_offered_inside_a_symbol() {
        let mut d = doc();
        d["editing"] = json!(["sym1"]);
        let mut st = OfferState::default();
        let layer = list(&d, "layers")[0].clone();
        st.offer_at(&d, &layer, 1.0, true, &art);
        assert!(st.offer.is_none());
    }
}
