//! Taking in-betweens off and changing their easing (`removeTween`, `updateTween` and `setEase` in `src/symbols/ops.ts`). Each is one undo
//! step with today's label and the plain sentence for why it can't. Held to `goldens/timeline-edit` (`script-tween-ease-and-remove`).

use serde_json::Value;

use super::ops::Ops;
use super::symbols_make::{TweenKind, HINT_LOCKED};
use crate::doc::{cel_at, find_layer};
use crate::jv::{f, has, list, s, s_or_empty};
use crate::shape_kinds::ShapeKinds;
use crate::store::UiPatch;
use crate::symbols::is_instance;

pub const NO_TWEEN_HERE: &str = "There are no in-betweens here to remove.";
pub const PICK_A_TWEEN: &str = "Pick a frame with in-betweens first.";

/// The key whose in-betweens cover the playhead on the active layer (it may not have any yet).
pub struct TweenKey {
    pub layer_id: String,
    pub cel_id: String,
    pub start: f64,
    pub tweened: bool,
    pub locked: bool,
}

/// `currentTweenKey` on a store's view and document.
pub fn current_tween_key(store: &crate::store::Store) -> Option<TweenKey> {
    let (doc, ui) = (store.doc(), store.ui());
    let l = find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last())?;
    let ci = cel_at(l, ui.frame)?;
    let c = &list(l, "cels")[ci];
    Some(TweenKey { layer_id: s_or_empty(l, "id").to_string(), cel_id: s_or_empty(c, "id").to_string(), start: f(c, "start"), tweened: c.get("tween").is_some_and(|t| !t.is_null()), locked: has(l, "locked") })
}

impl<'a> Ops<'a> {
    /// `plainKeyHere`: the key at the playhead holds plain shapes (no symbols), where moving and morphing both make sense.
    pub fn plain_key_here(&self) -> bool {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        let Some(l) = find_layer(doc, ui.active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("vector")) else { return false };
        let Some(ci) = cel_at(l, ui.frame) else { return false };
        let Some(d) = doc["drawings"].get(s_or_empty(&list(l, "cels")[ci], "drawingId")) else { return false };
        s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty() && !list(d, "shapes").iter().any(is_instance)
    }

    /// `removeTween`: takes the in-betweens off the key at `frame` of the layer (or the playhead's).
    pub fn remove_tween(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Result<(), String> {
        let (li, ci) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let id = layer_id.map(str::to_string).or_else(|| ui.active_layer_id.clone());
            let layers = list(doc, "layers");
            let li = layers.iter().position(|l| Some(s_or_empty(l, "id")) == id.as_deref()).ok_or(NO_TWEEN_HERE)?;
            let ci = cel_at(&layers[li], frame.unwrap_or(ui.frame)).ok_or(NO_TWEEN_HERE)?;
            if !list(&layers[li], "cels")[ci].get("tween").is_some_and(|t| !t.is_null()) {
                return Err(NO_TWEEN_HERE.into());
            }
            if has(&layers[li], "locked") {
                return Err(HINT_LOCKED.into());
            }
            (li, ci)
        };
        self.plain("Remove in-betweens", None, move |d, _| {
            d.put_key(&crate::path!["layers", li, "cels", ci], "tween", None);
        });
        Ok(())
    }

    /// `updateTween`: changes the in-betweens on the key at the playhead, making them first if there are none (`morph_if_plain` is the
    /// remembered answer to "move it or morph it" for a plain drawing).
    pub fn update_tween(&mut self, kinds: &ShapeKinds, label: &str, coalesce: Option<&str>, morph_if_plain: bool, change: impl FnOnce(&mut Value)) -> Result<(), String> {
        let k = current_tween_key(self.store).ok_or(PICK_A_TWEEN)?;
        if k.locked {
            return Err(HINT_LOCKED.into());
        }
        if !k.tweened {
            let kind = if self.plain_key_here() && morph_if_plain { TweenKind::Shape } else { TweenKind::Classic };
            if let Err(why) = self.make_tween(kinds, Some(&k.layer_id), Some(k.start), kind) {
                if !why.is_empty() {
                    return Err(why);
                }
            }
            self.store.set_ui(UiPatch { frame: Some(k.start), ..Default::default() });
        }
        let Some(again) = current_tween_key(self.store).filter(|a| a.tweened) else { return Ok(()) };
        let (li, ci) = {
            let layers = list(self.store.doc(), "layers");
            let li = layers.iter().position(|l| s(l, "id") == Some(again.layer_id.as_str())).ok_or(PICK_A_TWEEN)?;
            let ci = list(&layers[li], "cels").iter().position(|c| s(c, "id") == Some(again.cel_id.as_str())).ok_or(PICK_A_TWEEN)?;
            (li, ci)
        };
        self.plain(label, coalesce.map(str::to_string), move |d, _| {
            if let Some(t) = d.at(&crate::path!["layers", li, "cels", ci, "tween"]) {
                change(t);
            }
        });
        Ok(())
    }

    /// `setEase`: the easing of the in-betweens here, for the whole span.
    pub fn set_ease(&mut self, kinds: &ShapeKinds, ease: Value, morph_if_plain: bool, coalesce: Option<&str>) -> Result<(), String> {
        let label = format!("Easing: {}", crate::ease::ease_label(&ease));
        self.update_tween(kinds, &label, coalesce, morph_if_plain, move |t| {
            if let Value::Object(o) = t {
                o.insert("ease".into(), ease);
                // A picked easing is for the whole span, not for what was left of an older curve.
                o.shift_remove("slice");
            }
        })
    }
}
