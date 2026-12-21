//! `src/timeline/ops.ts` (and the store-level parts of `keys.ts`, `inout.ts`, `layerExtras.ts` and `effects/ops.ts`): the timeline's
//! edits applied to the store. Every one is a single undo step with a plain-words label ("Undo Add a frame"). The maths is in
//! [`super::edit`] and its neighbours; this adds the store, the current frame and layer as defaults, the locked-layer check, and
//! what the playhead and active layer do afterwards.
//!
//! Every function returns an [`Outcome`] instead of failing. When `ok` is false, `reason` says why and [`why_not`] gives a
//! friendly sentence for a toast. What the app has to do afterwards that needs a person (asking whether to take empty frames off the
//! end, asking about a mask that left its folder) is left in [`Ops::follow`] for the app to deal with, since this part never asks.

use serde_json::Value;

use super::blend::{self, Target};
use super::edit::{self, Clash, Repeat};
use super::effects_edit::{self as fx, FolderProps, Node};
use super::effects_list as efl;
use super::frame_clip;
use super::offset_core;
use super::pairs_edit;
use super::refs::KeyRef;
use super::retime;
use super::tidy;
use super::*;
use crate::choices::Choices;
use crate::doc::{cel_at, find_layer};
use crate::draft::Draft;
use crate::jv::{f, has, list, s, s_or_empty};
use crate::offset::{can_offset, Offset};
use crate::settle::pairs::pair_of;
use crate::store::{Store, UiPatch, UpdateOpts};

/// Why an edit did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Locked,
    PairLocked,
    NoLayer,
    NothingHere,
    LastLayer,
    NoChange,
    InSymbol,
    NotShared,
    CannotMove,
    NoFolder,
}

impl Reason {
    /// The name the TypeScript uses.
    pub fn name(self) -> &'static str {
        match self {
            Reason::Locked => "locked",
            Reason::PairLocked => "pair-locked",
            Reason::NoLayer => "no-layer",
            Reason::NothingHere => "nothing-here",
            Reason::LastLayer => "last-layer",
            Reason::NoChange => "no-change",
            Reason::InSymbol => "in-symbol",
            Reason::NotShared => "not-shared",
            Reason::CannotMove => "cannot-move",
            Reason::NoFolder => "no-folder",
        }
    }

    /// `WHY`: a friendly sentence for a toast.
    pub fn why(self) -> &'static str {
        match self {
            Reason::Locked => "This layer is locked. Unlock it (the padlock) to change its frames.",
            Reason::PairLocked => "The other half of this pair is locked, and its frames change with this one. Unlock it first (right-click its chip in Layers).",
            Reason::NoLayer => "Add a layer first.",
            Reason::NothingHere => "There is no drawing on this frame. Press N to start one.",
            Reason::LastLayer => "You need at least one layer, so this one has to stay.",
            Reason::NoChange => "Nothing to change there.",
            Reason::InSymbol => "Markers and clips belong to the main scene. Go back out of the symbol first.",
            Reason::NotShared => "This drawing is only shown here, so it's already its own.",
            Reason::CannotMove => "Only drawing layers can be moved this way, not a camera, a skeleton or tiles.",
            Reason::NoFolder => "This layer isn't in a folder. Put it in one first, then you can move the whole folder.",
        }
    }
}

/// What an edit did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub ok: bool,
    pub reason: Option<Reason>,
    /// The id of whatever was made (a cel, layer, clip or marker).
    pub id: Option<String>,
}

impl Outcome {
    fn ok(id: Option<String>) -> Outcome {
        Outcome { ok: true, reason: None, id }
    }
    fn no(reason: Reason) -> Outcome {
        Outcome { ok: false, reason: Some(reason), id: None }
    }
    /// `whyNot`: a friendly sentence for why an op did nothing.
    pub fn why_not(&self) -> &'static str {
        self.reason.map_or("", Reason::why)
    }
}

/// What a key edit did: the keys picked afterwards, or the words for why not.
pub type KeysOutcome = Result<Vec<KeyRef>, String>;

/// The behaviours the edit code reads from the remembered choices, taken once.
#[derive(Clone, Debug)]
pub struct Behave {
    /// `timeline.newKeyHold`.
    pub hold_until_next: bool,
    /// `draw.newLayerMode` is `merge`.
    pub new_layers_merge: bool,
    /// An edit that pulls the end in takes the empty frames off in the same step (`timeline.tidyEnd` is `tidy`, remembered or
    /// the usual answer where it can't be asked).
    pub fold_tail: bool,
    /// The answer to `timeline.tidyEnd` is already known (remembered, or can't be asked), so nothing needs offering.
    pub tidy_known: bool,
}

impl Default for Behave {
    fn default() -> Behave {
        Behave { hold_until_next: true, new_layers_merge: false, fold_tail: true, tidy_known: true }
    }
}

impl Behave {
    /// Reads the choices (`holdsUntilNext`, `foldTail`, `draw.newLayerMode`).
    pub fn from_choices(c: &Choices) -> Behave {
        let remembered = c.remembered_choice("timeline.tidyEnd");
        let can_ask = c.can_ask("timeline.tidyEnd");
        let answer = remembered.clone().or_else(|| if can_ask { None } else { c.current_choice("timeline.tidyEnd") });
        Behave {
            hold_until_next: c.current_choice("timeline.newKeyHold").as_deref() != Some("one-frame"),
            new_layers_merge: c.current_choice("draw.newLayerMode").as_deref() == Some("merge"),
            fold_tail: answer.as_deref() == Some("tidy"),
            tidy_known: remembered.is_some() || !can_ask,
        }
    }
}

/// What the app has to do after an edit, since this part never asks anybody anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follow {
    /// The end came in past this frame and left empty frames: offer to take them off (the first time, ask).
    pub tidy_offer: Option<f64>,
    /// Masks that left their folder in the last move: ask whether to keep them masks.
    pub masks_left: Vec<String>,
}

/// What a cel edit's recipe says.
pub enum Done {
    No,
    Yes,
    Id(String),
}

pub struct Ops<'a> {
    pub store: &'a mut Store,
    pub behave: Behave,
    pub follow: Follow,
}

/// Show-only-this-layer's memory of what was showing before, so turning it off puts things back exactly. Session only.
#[derive(Default, Debug, Clone)]
pub struct SoloMemory {
    pub saved: Option<(String, Vec<(String, bool)>)>,
}

/// True when this is the only layer showing (cameras don't count: they draw nothing).
pub fn is_solo(doc: &Value, layer_id: &str) -> bool {
    let drawn: Vec<&Value> = list(doc, "layers").iter().filter(|l| s(l, "kind") != Some("camera")).collect();
    if drawn.len() < 2 {
        return false;
    }
    drawn.iter().all(|l| if id_of(l) == layer_id { has(l, "visible") } else { !has(l, "visible") })
}

impl<'a> Ops<'a> {
    pub fn new(store: &'a mut Store, behave: Behave) -> Ops<'a> {
        Ops { store, behave, follow: Follow::default() }
    }

    fn cx(&self) -> Cx {
        Cx { hold_until_next: self.behave.hold_until_next, new_layers_merge: self.behave.new_layers_merge, copies: Vec::new() }
    }

    /// The layer edits go to when none is named: the active one, or the top one.
    pub fn current_layer_id(&self) -> Option<String> {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last()).map(|l| id_of(l).to_string())
    }

    fn target(&self, layer_id: Option<&str>, frame: Option<f64>) -> Option<(String, f64)> {
        let id = layer_id.map(str::to_string).or_else(|| self.current_layer_id())?;
        Some((id, frame.unwrap_or(self.store.ui().frame)))
    }

    fn in_symbol(&self) -> bool {
        !list(self.store.doc(), "editing").is_empty()
    }

    // ------------------------------------------------------------ the end of the animation

    /// `keepPlayheadIn`: after the end moved in, the playhead stays on a frame that is still there.
    pub fn keep_playhead_in(&mut self) {
        let len = f(self.store.doc(), "length");
        if self.store.ui().frame > len - 1.0 {
            self.store.set_ui(UiPatch { frame: Some(0f64.max(len - 1.0)), ..Default::default() });
        }
    }

    /// `offerTidyEnd`: after an edit that pulled the last thing in and left empty frames, the app takes them off and says so,
    /// until the person has chosen otherwise. Here it only works out whether that is on offer.
    fn offer_tidy_end(&mut self, was: f64) {
        let doc = self.store.doc();
        if has(doc, "editing") || !tidy::end_came_in(doc, was) {
            return;
        }
        // The end did come in. Only now is it worth asking how far, to see whether there is a tail to take off.
        if tidy::fit_length(doc) >= f(doc, "length") {
            return;
        }
        self.follow.tidy_offer = Some(was);
    }

    /// `update`: a store update that watches the end of the animation: if the edit pulls the last drawing, marker or clip in and leaves
    /// empty frames on the end, they go in the same undo step when you've said so. Opening a file never does this, and neither does
    /// an edit that leaves the end alone.
    fn update<R>(&mut self, label: &str, coalesce: Option<String>, recipe: impl FnOnce(&mut Draft, &mut Cx) -> R) -> R {
        let was = tidy::fit_length(self.store.doc());
        let mut cx = self.cx();
        let fold = self.behave.fold_tail;
        let mut out: Option<R> = None;
        let version = self.store.doc_version;
        self.store.update(
            label,
            |d| {
                out = Some(recipe(d, &mut cx));
                if tidy::end_came_in(d.doc(), was) && !has(d.doc(), "editing") && fold {
                    tidy::tidy_end(d);
                }
            },
            UpdateOpts { coalesce, ..Default::default() },
        );
        if self.store.doc_version != version {
            for c in cx.copies.drain(..) {
                c.apply(&mut self.store.blobs);
            }
        }
        self.keep_playhead_in();
        self.offer_tidy_end(was);
        out.expect("the recipe ran")
    }

    /// A plain update with no watching of the end (`store().update`).
    pub(crate) fn plain<R>(&mut self, label: &str, coalesce: Option<String>, recipe: impl FnOnce(&mut Draft, &mut Cx) -> R) -> R {
        let mut cx = self.cx();
        let mut out: Option<R> = None;
        let version = self.store.doc_version;
        self.store.update(label, |d| out = Some(recipe(d, &mut cx)), UpdateOpts { coalesce, ..Default::default() });
        if self.store.doc_version != version {
            for c in cx.copies.drain(..) {
                c.apply(&mut self.store.blobs);
            }
        }
        out.expect("the recipe ran")
    }

    fn simple(&mut self, label: &str, coalesce: Option<String>, run: impl FnOnce(&mut Draft, &mut Cx) -> bool) -> Outcome {
        if self.plain(label, coalesce, run) { Outcome::ok(None) } else { Outcome::no(Reason::NoChange) }
    }

    /// `tidyEnd`: takes the empty frames off the end now, whatever you've chosen to do after edits.
    pub fn tidy_end(&mut self) -> Outcome {
        let o = self.simple("Take the empty frames off the end", None, |d, _| !has(d.doc(), "editing") && tidy::tidy_end(d));
        self.keep_playhead_in();
        o
    }

    /// `edit`: runs a cel edit: checks the layer exists and isn't locked, applies it as one undo step. A half of a pair keeps its other
    /// half in step on its own, and the other half must not be locked either, as its keys change too. With `both` the edit is also run
    /// on the other half, for an edit that carries a drawing (a copy, a clear), so the drawing comes with it instead of a blank key.
    fn edit(&mut self, label: &str, layer_id: Option<&str>, coalesce: Option<String>, both: bool, mut run: impl FnMut(&mut Draft, &mut Cx, &str) -> Done) -> Outcome {
        let id = layer_id.map(str::to_string).or_else(|| self.current_layer_id());
        let Some(id) = id else { return Outcome::no(Reason::NoLayer) };
        let doc = self.store.doc();
        let Some(layer) = find_layer(doc, Some(&id)) else { return Outcome::no(Reason::NoLayer) };
        if has(layer, "locked") {
            return Outcome::no(Reason::Locked);
        }
        if pair_of(crate::doc::layers(doc), layer).is_some_and(|o| has(o, "locked")) {
            return Outcome::no(Reason::PairLocked);
        }
        let version = self.store.doc_version;
        let result = self.update(label, coalesce, |d, cx| {
            let r = run(d, cx, &id);
            if both && !matches!(r, Done::No) {
                let other = pair_of(crate::doc::layers(d.doc()), find_layer(d.doc(), Some(&id)).unwrap_or(&Value::Null)).map(|o| id_of(o).to_string());
                if let Some(o) = other {
                    run(d, cx, &o);
                }
            }
            r
        });
        if matches!(result, Done::No) {
            return Outcome::no(Reason::NothingHere);
        }
        // A recipe that said yes but left the doc alone (same length, say) changed nothing.
        if self.store.doc_version == version {
            return Outcome::no(Reason::NoChange);
        }
        Outcome::ok(match result {
            Done::Id(id) => Some(id),
            _ => None,
        })
    }

    fn set_ui(&mut self, p: UiPatch) {
        self.store.set_ui(p);
    }

    // ------------------------------------------------------------ keys

    /// `newBlankKey`: a new empty drawing at the current frame (splits a hold; on an empty frame makes a key).
    pub fn new_blank_key(&mut self, layer_id: Option<&str>, frame: Option<f64>, copy: bool) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        self.edit(if copy { "New drawing (copy of this one)" } else { "New blank drawing" }, Some(&id), None, true, |d, cx, lid| match edit::new_blank_key(d, cx, lid, fr, copy) {
            Some(c) => Done::Id(c),
            None => Done::No,
        })
    }

    /// `duplicateKey`: copies the drawing to the next frame and moves the playhead onto the copy. On an empty frame, copies the last
    /// drawing to it.
    pub fn duplicate_key(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        // On an empty frame, copy the last drawing to here instead, and stay put.
        let empty_with_earlier = find_layer(self.store.doc(), Some(&id)).is_some_and(|l| cel_at(l, fr).is_none() && cels_of(l).iter().any(|c| start_of(c) < fr));
        if empty_with_earlier {
            let here = self.edit("Copy the last drawing to this frame", Some(&id), None, true, |d, cx, lid| match edit::copy_earlier_key(d, cx, lid, fr) {
                Some(c) => Done::Id(c),
                None => Done::No,
            });
            if here.ok {
                self.set_ui(UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
            }
            return here;
        }
        let r = self.edit("Copy drawing to next frame", Some(&id), None, true, |d, cx, lid| match edit::duplicate_key(d, cx, lid, fr) {
            Some(c) => Done::Id(c),
            None => Done::No,
        });
        if r.ok {
            self.set_ui(UiPatch { frame: Some(fr + 1.0), active_layer_id: Some(Some(id)), ..Default::default() });
        }
        r
    }

    /// `makeOwnDrawing`: gives this drawing a copy of its own when other places show it too.
    pub fn make_own_drawing(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        let doc = self.store.doc();
        let cel = find_layer(doc, Some(&id)).and_then(|l| cel_at(l, fr).map(|i| &cels_of(l)[i]));
        let Some(cel) = cel else { return Outcome::no(Reason::NothingHere) };
        if crate::shared_drawings::places_of(doc, s_or_empty(cel, "drawingId")) < 2 {
            return Outcome::no(Reason::NotShared);
        }
        self.edit("Make this drawing its own", Some(&id), None, true, |d, cx, lid| match edit::make_own_drawing(d, cx, lid, fr) {
            Some(c) => Done::Id(c),
            None => Done::No,
        })
    }

    pub fn clear_key(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        self.edit("Clear drawing", Some(&id), None, true, |d, cx, lid| if edit::clear_key(d, cx, lid, fr) { Done::Yes } else { Done::No })
    }

    /// `deleteKey`: removes the drawing and its hold, leaving empty frames.
    pub fn delete_key(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        self.edit("Make frames empty", Some(&id), None, false, |d, _, _| if edit::delete_key(d, &id, fr) { Done::Yes } else { Done::No })
    }

    pub fn insert_frame(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        // With one layer, a frame on it is a frame of the whole animation, so the play range moves too.
        self.edit("Add a frame", Some(&id), None, false, |d, _, _| {
            let done = edit::insert_frame(d, &id, fr);
            if done && crate::doc::layers(d.doc()).len() == 1 {
                tidy::shift_in_out(d, fr, 1.0);
            }
            if done { Done::Yes } else { Done::No }
        })
    }

    pub fn remove_frame(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        self.edit("Remove a frame", Some(&id), None, false, |d, _, _| {
            let done = edit::remove_frame(d, &id, fr);
            if done && crate::doc::layers(d.doc()).len() == 1 {
                tidy::shift_in_out(d, fr, -1.0);
            }
            if done { Done::Yes } else { Done::No }
        })
    }

    /// `insertFrameAll`: adds a frame at the playhead on every unlocked layer, in one undo step.
    pub fn insert_frame_all(&mut self, frame: Option<f64>) -> Outcome {
        let at = frame.unwrap_or(self.store.ui().frame);
        let any = self.plain("Add a frame (all layers)", None, |d, _| {
            let mut any = false;
            let ids: Vec<(String, bool)> = crate::doc::layers(d.doc()).iter().map(|l| (id_of(l).to_string(), has(l, "locked"))).collect();
            for (id, locked) in ids {
                if !locked && edit::insert_frame(d, &id, at) {
                    any = true;
                }
            }
            if any {
                tidy::shift_in_out(d, at, 1.0);
            }
            any
        });
        if any { Outcome::ok(None) } else { Outcome::no(Reason::NothingHere) }
    }

    /// `removeFrameAll`: removes the frame at the playhead from every unlocked layer, in one undo step.
    pub fn remove_frame_all(&mut self, frame: Option<f64>) -> Outcome {
        let at = frame.unwrap_or(self.store.ui().frame);
        let version = self.store.doc_version;
        let any = self.update("Remove a frame (all layers)", None, |d, _| {
            let mut any = false;
            let ids: Vec<(String, bool)> = crate::doc::layers(d.doc()).iter().map(|l| (id_of(l).to_string(), has(l, "locked"))).collect();
            for (id, locked) in ids {
                if !locked && edit::remove_frame(d, &id, at) {
                    any = true;
                }
            }
            if any {
                tidy::shift_in_out(d, at, -1.0);
            }
            any
        });
        if !any || self.store.doc_version == version { Outcome::no(Reason::NothingHere) } else { Outcome::ok(None) }
    }

    /// Adds a frame to each picked drawing (`c:` key refs; the rest are ignored): each is held one frame longer and what follows it
    /// on its layer moves along. Locked layers are left alone. One undo step.
    pub fn insert_frame_picked(&mut self, refs: &[KeyRef]) -> Outcome {
        self.frame_picked(refs, true)
    }

    /// Takes a frame off each picked drawing: each is held one frame shorter (a one-frame drawing goes away) and what follows closes
    /// up. One undo step.
    pub fn remove_frame_picked(&mut self, refs: &[KeyRef]) -> Outcome {
        self.frame_picked(refs, false)
    }

    fn frame_picked(&mut self, refs: &[KeyRef], add: bool) -> Outcome {
        let doc = self.store.doc();
        // Per layer, latest first, so moving a later drawing never moves the start of one still to do.
        let mut at: Vec<(String, f64)> = Vec::new();
        for r in refs {
            let Some(super::refs::ParsedRef::Cel { layer_id, cel_id }) = super::refs::parse_ref(r) else { continue };
            let Some(l) = find_layer(doc, Some(&layer_id)).filter(|l| !has(l, "locked")) else { continue };
            if let Some(c) = list(l, "cels").iter().find(|c| s(c, "id") == Some(cel_id.as_str())) {
                at.push((layer_id, f(c, "start")));
            }
        }
        if at.is_empty() {
            return Outcome::no(Reason::NothingHere);
        }
        at.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        at.dedup();
        let n = at.len();
        let one = crate::doc::layers(doc).len() == 1;
        let label = match (add, n) {
            (true, 1) => "Add a frame".to_string(),
            (true, _) => format!("Add a frame to {n} drawings"),
            (false, 1) => "Remove a frame".to_string(),
            (false, _) => format!("Remove a frame from {n} drawings"),
        };
        let any = self.plain(&label, None, |d, _| {
            let mut any = false;
            for (id, start) in &at {
                let done = if add { edit::insert_frame(d, id, *start) } else { edit::remove_frame(d, id, *start) };
                if done && one {
                    tidy::shift_in_out(d, *start, if add { 1.0 } else { -1.0 });
                }
                any |= done;
            }
            any
        });
        if any { Outcome::ok(None) } else { Outcome::no(Reason::NothingHere) }
    }

    /// `setExposure`: holds the drawing at the frame for `frames` frames (1 = on ones, 2 = on twos...).
    pub fn set_exposure(&mut self, frames: f64, layer_id: Option<&str>, frame: Option<f64>, clash: Clash) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        if find_layer(self.store.doc(), Some(&id)).is_some_and(|l| cel_at(l, fr).is_none()) {
            return Outcome::no(Reason::NothingHere);
        }
        let on = match frames as i64 {
            1 => " (on ones)",
            2 => " (on twos)",
            3 => " (on threes)",
            4 => " (on fours)",
            _ => "",
        };
        let label = format!("Hold for {} frame{}{on}", fl_geom::js::num_to_string(frames), if frames == 1.0 { "" } else { "s" });
        self.edit(&label, Some(&id), None, false, |d, _, _| if edit::set_exposure(d, &id, fr, frames, clash) { Done::Yes } else { Done::No })
    }

    pub fn move_cel(&mut self, layer_id: &str, cel_id: &str, start: f64, clash: Clash, to_layer_id: Option<&str>) -> Outcome {
        let dest = find_layer(self.store.doc(), Some(to_layer_id.unwrap_or(layer_id)));
        if dest.is_some_and(|l| has(l, "locked")) {
            return Outcome::no(Reason::Locked);
        }
        self.edit("Move drawing", Some(layer_id), None, false, |d, _, _| if edit::move_cel(d, layer_id, cel_id, start, clash, to_layer_id) { Done::Yes } else { Done::No })
    }

    pub fn resize_cel(&mut self, layer_id: &str, cel_id: &str, length: f64, clash: Clash) -> Outcome {
        self.edit("Change how long a drawing is held", Some(layer_id), None, false, |d, _, _| if edit::resize_cel(d, layer_id, cel_id, length, clash) { Done::Yes } else { Done::No })
    }

    // ------------------------------------------------------------ layers

    pub fn add_vector_layer(&mut self, above: Option<Option<&str>>) -> Outcome {
        let above: Option<String> = match above {
            None => self.current_layer_id(),
            Some(a) => a.map(str::to_string),
        };
        let id = self.plain("Add vector layer", None, |d, cx| edit::add_vector_layer(d, cx, above.as_deref(), None));
        self.set_ui(UiPatch { active_layer_id: Some(Some(id.clone())), ..Default::default() });
        Outcome::ok(Some(id))
    }

    pub fn add_pixel_layer(&mut self, above: Option<Option<&str>>, pixel_size: Option<f64>) -> Outcome {
        let above: Option<String> = match above {
            None => self.current_layer_id(),
            Some(a) => a.map(str::to_string),
        };
        let id = self.plain("Add pixel layer", None, |d, _| edit::add_pixel_layer(d, above.as_deref(), None, pixel_size));
        self.set_ui(UiPatch { active_layer_id: Some(Some(id.clone())), ..Default::default() });
        Outcome::ok(Some(id))
    }

    /// A pixel layer from the app's buttons and menus: always as fine as the page, so a tool's size is the size it draws.
    /// (`add_pixel_layer` takes any size, as today's did, for the frozen answers.)
    pub fn add_raster_layer(&mut self, above: Option<Option<&str>>) -> Outcome {
        self.add_pixel_layer(above, Some(1.0))
    }

    pub fn delete_layer(&mut self, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Outcome::no(Reason::NoLayer) };
        if find_layer(self.store.doc(), Some(&id)).is_none() {
            return Outcome::no(Reason::NoLayer);
        }
        let next = self.update("Delete layer", None, |d, _| edit::delete_layer(d, &id));
        let Some(next) = next else { return Outcome::no(Reason::LastLayer) };
        if self.store.ui().active_layer_id.as_deref() == Some(id.as_str()) {
            self.set_ui(UiPatch { active_layer_id: Some(Some(next)), ..Default::default() });
        }
        Outcome::ok(None)
    }

    /// `deletePair`: deletes a layer and its other half too, as one undo step.
    pub fn delete_pair(&mut self, layer_id: Option<&str>) -> Outcome {
        let id = layer_id.map(str::to_string).or_else(|| self.current_layer_id());
        let doc = self.store.doc();
        let other = id.as_deref().and_then(|i| find_layer(doc, Some(i))).and_then(|l| pair_of(crate::doc::layers(doc), l)).map(|o| id_of(o).to_string());
        let (Some(id), Some(other)) = (id.clone(), other) else { return self.delete_layer(id.as_deref()) };
        if crate::doc::layers(doc).len() <= 2 {
            return Outcome::no(Reason::LastLayer);
        }
        let next = self.update("Delete both layers", None, |d, _| {
            edit::delete_layer(d, &other);
            edit::delete_layer(d, &id)
        });
        let Some(next) = next else { return Outcome::no(Reason::LastLayer) };
        let active = self.store.ui().active_layer_id.clone().unwrap_or_default();
        if active == id || active == other {
            self.set_ui(UiPatch { active_layer_id: Some(Some(next)), ..Default::default() });
        }
        Outcome::ok(None)
    }

    /// `renamePair`: renames both halves of a pair after one name: "Ink" gives "Ink (vectors)" and "Ink (pixels)".
    pub fn rename_pair(&mut self, layer_id: &str, name: &str) -> Outcome {
        let doc = self.store.doc();
        let l = find_layer(doc, Some(layer_id));
        let other = l.and_then(|l| pair_of(crate::doc::layers(doc), l));
        let (Some(l), Some(other)) = (l, other) else { return self.rename_layer(layer_id, name) };
        let n = trim_js(name);
        if n.is_empty() {
            return Outcome::no(Reason::NoChange);
        }
        let halves: Vec<(String, String)> = [l, other].iter().map(|x| (id_of(x).to_string(), pairs_edit::sibling_name(&n, if s(x, "kind") == Some("pixel") { "pixel" } else { "vector" }))).collect();
        self.simple("Rename pair", None, |d, _| {
            let mut any = false;
            for (id, named) in &halves {
                if find_layer(d.doc(), Some(id)).is_some_and(|t| s(t, "name") != Some(named.as_str())) {
                    with_layer(d, id, |t| set_val(t, "name", Value::String(named.clone())));
                    any = true;
                }
            }
            any
        })
    }

    /// `makeHalf` as one undo step: the other half of a layer, just above it with the same blank keys, joined as a pair. The id of the new
    /// layer, or None when the layer can't have one.
    pub fn make_half(&mut self, label: &str, layer_id: &str, kind: &str, pixel_size: f64) -> Option<String> {
        self.plain(label, None, |d, cx| pairs_edit::make_half(d, cx, layer_id, kind, pixel_size))
    }

    /// `makeTween` (the change half): in-betweens from the key at `frame` to the next one, as one undo step called "Make in-betweens".
    /// The reasons it can't are plain sentences. What changed on the screen (where to go, what to pick) is in what it gives back.
    pub fn make_tween(&mut self, kinds: &crate::shape_kinds::ShapeKinds, layer_id: Option<&str>, frame: Option<f64>, kind: symbols_make::TweenKind) -> Result<symbols_make::TweenMade, String> {
        let plan = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            symbols_make::plan_tween(doc, ui.active_layer_id.as_deref(), ui.frame, layer_id, frame, kind)?
        };
        let blocks: symbols_make::Blocks = symbols_make::plan_pixel_drawings(self.store.doc(), &plan)
            .into_iter()
            .filter_map(|id| {
                let b = pixels::block_of(self.store.doc()["drawings"].get(&id)?, &self.store.blobs);
                Some((id, b))
            })
            .collect();
        let mut did: Option<(f64, String, bool)> = None;
        self.plain("Make in-betweens", None, |d, cx| did = symbols_make::make_tween_edit(d, cx, kinds, &blocks, &plan));
        let Some((end_frame, layer_now, wrapped)) = did else { return Err(String::new()) };
        let first_instance = symbols_make::first_instance_at(self.store.doc(), &layer_now, end_frame);
        // Then to the end key, where the next thing to do is: move the camera, reshape the drawing, or move the symbol.
        let patch = if plan.camera {
            UiPatch { frame: Some(end_frame), active_layer_id: Some(Some(layer_now.clone())), selection: Some(Vec::new()), playing: Some(false), ..Default::default() }
        } else if plan.kind == symbols_make::TweenKind::Shape {
            UiPatch { frame: Some(end_frame), active_layer_id: Some(Some(plan.layer_id.clone())), selection: Some(Vec::new()), playing: Some(false), ..Default::default() }
        } else {
            UiPatch { frame: Some(end_frame), active_layer_id: Some(Some(layer_now.clone())), selection: Some(first_instance.iter().cloned().collect()), tool: Some("select".into()), playing: Some(false), ..Default::default() }
        };
        self.store.set_ui(patch);
        Ok(symbols_make::TweenMade { end_frame, layer_now, wrapped, camera: plan.camera, kind: plan.kind, first_instance })
    }

    /// `setTweenKind`: the in-betweens at the playhead become a morph between shapes (`shape`), or move as one piece again.
    pub fn set_tween_kind(&mut self, shape: bool) -> Result<(), String> {
        let (layer_id, cel_id, drawing_id, tweened, locked) = {
            let (doc, ui) = (self.store.doc(), self.store.ui());
            let l = crate::doc::find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| crate::doc::layers(doc).last()).ok_or("Pick a frame with in-betweens first.")?;
            let ci = crate::doc::cel_at(l, ui.frame).ok_or("Pick a frame with in-betweens first.")?;
            let c = &list(l, "cels")[ci];
            (s_or_empty(l, "id").to_string(), s_or_empty(c, "id").to_string(), s_or_empty(c, "drawingId").to_string(), has(c, "tween"), has(l, "locked"))
        };
        if !tweened {
            return Err("Pick a frame with in-betweens first.".into());
        }
        if !shape {
            let d = fl_format::packed::drawing(self.store.doc(), &drawing_id);
            if d.as_deref().is_some_and(|d| s(d, "kind") == Some("vector") && !list(d, "shapes").iter().any(crate::symbols::is_instance)) {
                return Err("Moving as one piece needs a symbol. Select the drawing and press F8 to make it one, or keep morphing.".into());
            }
        }
        if locked {
            return Err(Reason::Locked.why().into());
        }
        let label = if shape { "Morph the shapes" } else { "Move as one piece" };
        self.plain(label, None, |d, _| symbols_make::set_tween_kind_edit(d, &layer_id, &cel_id, shape));
        Ok(())
    }

    /// `unpairLayers`: makes the two halves of a pair two plain layers again. They keep their keys and drawings.
    pub fn unpair_layers(&mut self, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Outcome::no(Reason::NothingHere) };
        let doc = self.store.doc();
        if !find_layer(doc, Some(&id)).is_some_and(|l| pair_of(crate::doc::layers(doc), l).is_some()) {
            return Outcome::no(Reason::NothingHere);
        }
        self.simple("Split the pair into two layers", None, |d, _| pairs_edit::unlink_pair(d, &id))
    }

    pub fn duplicate_layer(&mut self, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Outcome::no(Reason::NoLayer) };
        if find_layer(self.store.doc(), Some(&id)).is_none() {
            return Outcome::no(Reason::NoLayer);
        }
        let copy = self.plain("Duplicate layer", None, |d, cx| edit::duplicate_layer(d, cx, &id));
        let Some(copy) = copy else { return Outcome::no(Reason::NoLayer) };
        self.set_ui(UiPatch { active_layer_id: Some(Some(copy.clone())), ..Default::default() });
        Outcome::ok(Some(copy))
    }

    /// Copies or moves a layer (with its pair's other half) to another artboard, as one undo step. The layer picked stays the one on
    /// this artboard after a copy; after a move the next one down is picked. Returns the new layer's id on that artboard.
    pub fn layer_to_artboard(&mut self, layer_id: Option<&str>, board: &str, moving: bool) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Outcome::no(Reason::NoLayer) };
        if edit::why_not_to_artboard(self.store.doc(), &id, board, moving).is_some() {
            return Outcome::no(Reason::CannotMove);
        }
        let name = fl_doc_board_name(self.store.doc(), board);
        let label = if moving { format!("Move layer to {name}") } else { format!("Copy layer to {name}") };
        let made = self.plain(&label, None, |d, cx| edit::layer_to_artboard(d, cx, &id, board, moving));
        let Some(made) = made else { return Outcome::no(Reason::CannotMove) };
        if moving {
            let next = crate::doc::layers(self.store.doc()).last().map(|l| id_of(l).to_string());
            self.set_ui(UiPatch { active_layer_id: Some(next), ..Default::default() });
        }
        Outcome::ok(made.into_iter().next())
    }

    pub fn rename_layer(&mut self, layer_id: &str, name: &str) -> Outcome {
        self.simple("Rename layer", None, |d, _| edit::rename_layer(d, layer_id, name))
    }

    /// `reorderLayer`: moves a layer to array index `to` (bottom first).
    pub fn reorder_layer(&mut self, layer_id: &str, to: f64) -> Outcome {
        self.simple("Move layer", None, |d, _| edit::reorder_layer(d, layer_id, to))
    }

    pub fn step_layer(&mut self, up: bool, layer_id: Option<&str>) -> Outcome {
        let Some(id) = layer_id.map(str::to_string).or_else(|| self.current_layer_id()) else { return Outcome::no(Reason::NoLayer) };
        let before = self.store.doc().clone();
        let r = self.simple(if up { "Move layer up" } else { "Move layer down" }, None, |d, _| edit::step_layer(d, &id, up));
        self.note_masks(&before);
        r
    }

    /// `askAboutMasks`'s finding: the masks a move took out of their folder.
    fn note_masks(&mut self, before: &Value) {
        let left = fx::masks_that_left(before, self.store.doc());
        if !left.is_empty() {
            self.follow.masks_left = left;
        }
    }

    pub fn set_layer_visible(&mut self, layer_id: &str, visible: bool) -> Outcome {
        self.simple(if visible { "Show layer" } else { "Hide layer" }, None, |d, _| edit::set_layer_visible(d, layer_id, visible))
    }

    /// `setPairVisible`: shows or hides a pair's two halves together, as one step.
    pub fn set_pair_visible(&mut self, layer_id: &str, visible: bool) -> Outcome {
        let ids = self.with_half(layer_id);
        self.simple(if visible { "Show both layers" } else { "Hide both layers" }, None, |d, _| {
            let mut any = false;
            for id in &ids {
                any = edit::set_layer_visible(d, id, visible) || any;
            }
            any
        })
    }

    /// `setPairLocked`: locks or unlocks a pair's two halves together, as one step.
    pub fn set_pair_locked(&mut self, layer_id: &str, locked: bool) -> Outcome {
        let ids = self.with_half(layer_id);
        self.simple(if locked { "Lock both layers" } else { "Unlock both layers" }, None, |d, _| {
            let mut any = false;
            for id in &ids {
                any = edit::set_layer_locked(d, id, locked) || any;
            }
            any
        })
    }

    fn with_half(&self, layer_id: &str) -> Vec<String> {
        let doc = self.store.doc();
        let other = find_layer(doc, Some(layer_id)).and_then(|l| pair_of(crate::doc::layers(doc), l));
        match other {
            Some(o) => vec![layer_id.to_string(), id_of(o).to_string()],
            None => vec![layer_id.to_string()],
        }
    }

    /// `swapPairOrder`: swaps which half of a pair is on top (the pair stays side by side).
    pub fn swap_pair_order(&mut self, layer_id: &str) -> Outcome {
        let doc = self.store.doc();
        let other = find_layer(doc, Some(layer_id)).and_then(|l| pair_of(crate::doc::layers(doc), l)).map(|o| id_of(o).to_string());
        let Some(other) = other else { return Outcome::no(Reason::NothingHere) };
        self.simple("Swap the two halves", None, |d, _| {
            let layers = crate::doc::layers(d.doc());
            let (i, j) = (layers.iter().position(|l| id_of(l) == layer_id), layers.iter().position(|l| id_of(l) == other));
            let (Some(i), Some(j)) = (i, j) else { return false };
            if i.abs_diff(j) != 1 {
                return false;
            }
            if let Some(Value::Array(a)) = d.at(&crate::path!["layers"]) {
                a.swap(i, j);
            }
            true
        })
    }

    /// The layers picked now (several when Ctrl or Shift picked them in the list, else the one you draw on), bottom first.
    pub fn picked_layers(&self) -> Vec<String> {
        crate::layer_picks::picked(self.store.doc(), self.store.ui())
    }

    /// Deletes the picked layers: several together, or the one you draw on.
    pub fn delete_picked(&mut self) -> Outcome {
        let p = self.picked_layers();
        if p.len() > 1 { self.delete_layers(&p) } else { self.delete_layer(None) }
    }

    /// Duplicates the picked layers.
    pub fn duplicate_picked(&mut self) -> Outcome {
        let p = self.picked_layers();
        if p.len() > 1 { self.duplicate_layers(&p) } else { self.duplicate_layer(None) }
    }

    /// Moves the picked layers up or down one place.
    pub fn step_picked(&mut self, up: bool) -> Outcome {
        let p = self.picked_layers();
        if p.len() > 1 { self.step_layers(&p, up) } else { self.step_layer(up, None) }
    }

    /// Shows or hides the picked layers: when several are picked and any shows, they all hide; else they all show.
    pub fn toggle_picked_visible(&mut self) -> Outcome {
        let p = self.picked_layers();
        if p.len() <= 1 {
            return self.toggle_layer_visible(None);
        }
        let any = p.iter().any(|id| find_layer(self.store.doc(), Some(id)).is_some_and(|l| has(l, "visible")));
        self.set_layers_visible(&p, !any)
    }

    /// Locks or unlocks the picked layers: when several are picked and any is unlocked, they all lock; else they all unlock.
    pub fn toggle_picked_locked(&mut self) -> Outcome {
        let p = self.picked_layers();
        if p.len() <= 1 {
            return self.toggle_layer_locked(None);
        }
        let all = p.iter().all(|id| find_layer(self.store.doc(), Some(id)).is_some_and(|l| has(l, "locked")));
        self.set_layers_locked(&p, !all)
    }

    /// Shows or hides several layers (the ones picked together), as one step.
    pub fn set_layers_visible(&mut self, ids: &[String], visible: bool) -> Outcome {
        let label = layers_label(if visible { "Show" } else { "Hide" }, ids.len());
        self.simple(&label, None, |d, _| ids.iter().fold(false, |any, id| edit::set_layer_visible(d, id, visible) || any))
    }

    /// Locks or unlocks several layers, as one step.
    pub fn set_layers_locked(&mut self, ids: &[String], locked: bool) -> Outcome {
        let label = layers_label(if locked { "Lock" } else { "Unlock" }, ids.len());
        self.simple(&label, None, |d, _| ids.iter().fold(false, |any, id| edit::set_layer_locked(d, id, locked) || any))
    }

    /// Puts several layers in the onion skin or leaves them out, as one step.
    pub fn set_layers_onion(&mut self, ids: &[String], onion: bool) -> Outcome {
        let label = if onion { format!("Show {} in onion skin", layers_word(ids.len())) } else { format!("Leave {} out of onion skin", layers_word(ids.len())) };
        self.simple(&label, None, |d, _| ids.iter().fold(false, |any, id| edit::set_layer_onion(d, id, onion) || any))
    }

    /// Deletes several layers as one step. A drawing keeps at least one layer, so when every layer is picked one stays. The layer to draw on
    /// afterwards is the one above the top deleted layer, as deleting one layer does (the top one when it was the top).
    pub fn delete_layers(&mut self, ids: &[String]) -> Outcome {
        let ids: Vec<String> = ids.iter().filter(|id| find_layer(self.store.doc(), Some(id)).is_some()).cloned().collect();
        if ids.is_empty() {
            return Outcome::no(Reason::NoLayer);
        }
        let label = layers_label("Delete", ids.len());
        let next = self.update(&label, None, |d, _| {
            let mut next = None;
            // Top first, so the place each leaves is the next one down.
            for id in ids.iter().rev() {
                match edit::delete_layer(d, id) {
                    Some(n) => next = next.or(Some(n)),
                    None => break,
                }
            }
            next
        });
        let Some(next) = next else { return Outcome::no(Reason::LastLayer) };
        let doc = self.store.doc();
        let draw_on = if find_layer(doc, Some(&next)).is_some() { Some(next) } else { crate::doc::layers(doc).last().map(|l| id_of(l).to_string()) };
        self.set_ui(UiPatch { active_layer_id: Some(draw_on), layer_picks: Some(Vec::new()), ..Default::default() });
        Outcome::ok(None)
    }

    /// Duplicates several layers as one step, each copy just above its original; the copies are what is picked afterwards. A pair is copied
    /// once, however many of its halves are picked.
    pub fn duplicate_layers(&mut self, ids: &[String]) -> Outcome {
        let doc = self.store.doc();
        let layers = crate::doc::layers(doc);
        let mut todo: Vec<String> = Vec::new();
        for id in ids {
            let Some(l) = layers.iter().find(|l| id_of(l) == id) else { continue };
            let other = pairs_edit::half_together(layers, l).map(|o| id_of(o).to_string());
            if other.is_some_and(|o| todo.contains(&o)) {
                continue;
            }
            todo.push(id.clone());
        }
        if todo.is_empty() {
            return Outcome::no(Reason::NoLayer);
        }
        let active = self.store.ui().active_layer_id.clone();
        let label = layers_label("Duplicate", todo.len());
        let copies: Vec<(String, String)> = self.plain(&label, None, |d, cx| todo.iter().filter_map(|id| edit::duplicate_layer(d, cx, id).map(|c| (id.clone(), c))).collect());
        if copies.is_empty() {
            return Outcome::no(Reason::NoLayer);
        }
        let draw_on = copies.iter().find(|(o, _)| Some(o) == active.as_ref()).or(copies.last()).map(|(_, c)| c.clone());
        let picks: Vec<String> = if copies.len() > 1 { copies.iter().map(|(_, c)| c.clone()).collect() } else { Vec::new() };
        self.set_ui(UiPatch { active_layer_id: Some(draw_on.clone()), layer_picks: Some(picks), ..Default::default() });
        Outcome::ok(draw_on)
    }

    /// Moves several layers up or down one place together, as one step. They move only if the one in front can, so they keep their order.
    pub fn step_layers(&mut self, ids: &[String], up: bool) -> Outcome {
        let doc = self.store.doc();
        // In the document's order, bottom first: going up, the top one goes first.
        let mut order: Vec<String> = crate::doc::layers(doc).iter().map(|l| id_of(l).to_string()).filter(|id| ids.contains(id)).collect();
        if up {
            order.reverse();
        }
        if order.is_empty() {
            return Outcome::no(Reason::NoLayer);
        }
        let before = doc.clone();
        let label = format!("Move {} {}", layers_word(order.len()), if up { "up" } else { "down" });
        let r = self.simple(&label, None, |d, _| {
            if !edit::step_layer(d, &order[0], up) {
                return false;
            }
            for id in &order[1..] {
                edit::step_layer(d, id, up);
            }
            true
        });
        self.note_masks(&before);
        r
    }

    /// Drags several layers to one place in the list, keeping their order: the top one lands where the drop says, the rest just below it.
    pub fn move_layers(&mut self, ids: &[String], target: &Node, wh: fx::Drop) -> bool {
        if matches!(target, Node::Layer(t) if ids.contains(t)) {
            return false;
        }
        // Top first.
        let order: Vec<String> = crate::doc::layers(self.store.doc()).iter().rev().map(|l| id_of(l).to_string()).filter(|id| ids.contains(id)).collect();
        let label = format!("Move {}", layers_word(order.len()));
        self.watch(&label, |doc| {
            let mut any = false;
            let mut prev: Option<String> = None;
            for id in &order {
                let node = Node::Layer(id.clone());
                any = match &prev {
                    None => fx::move_node(doc, &node, target, wh),
                    Some(p) => fx::move_node(doc, &node, &Node::Layer(p.clone()), fx::Drop::Below),
                } || any;
                prev = Some(id.clone());
            }
            any
        })
    }

    pub fn set_layer_locked(&mut self, layer_id: &str, locked: bool) -> Outcome {
        self.simple(if locked { "Lock layer" } else { "Unlock layer" }, None, |d, _| edit::set_layer_locked(d, layer_id, locked))
    }

    pub fn set_layer_onion(&mut self, layer_id: &str, onion: bool) -> Outcome {
        self.simple(if onion { "Show layer in onion skin" } else { "Leave layer out of onion skin" }, None, |d, _| edit::set_layer_onion(d, layer_id, onion))
    }

    pub fn set_layer_reference(&mut self, layer_id: &str, reference: bool) -> Outcome {
        self.simple(if reference { "Make reference layer (not exported)" } else { "Export this layer again" }, None, |d, _| edit::set_layer_reference(d, layer_id, reference))
    }

    pub fn toggle_layer_reference(&mut self, layer_id: Option<&str>) -> Outcome {
        let id = layer_id.map(str::to_string).or_else(|| self.current_layer_id());
        let l = id.as_deref().and_then(|i| find_layer(self.store.doc(), Some(i)));
        match l {
            Some(l) => {
                let (lid, now) = (id_of(l).to_string(), has(l, "reference"));
                self.set_layer_reference(&lid, !now)
            }
            None => Outcome::no(Reason::NoLayer),
        }
    }

    /// `setLayerOpacity`: drag a slider and it is one undo step.
    pub fn set_layer_opacity(&mut self, layer_id: &str, opacity: f64) -> Outcome {
        self.simple("Change layer opacity", Some(format!("layer-opacity:{layer_id}")), |d, _| edit::set_layer_opacity(d, layer_id, opacity))
    }

    pub fn toggle_layer_visible(&mut self, layer_id: Option<&str>) -> Outcome {
        let id = layer_id.map(str::to_string).or_else(|| self.current_layer_id());
        let l = id.as_deref().and_then(|i| find_layer(self.store.doc(), Some(i)));
        match l {
            Some(l) => {
                let (lid, now) = (id_of(l).to_string(), has(l, "visible"));
                self.set_layer_visible(&lid, !now)
            }
            None => Outcome::no(Reason::NoLayer),
        }
    }

    pub fn toggle_layer_locked(&mut self, layer_id: Option<&str>) -> Outcome {
        let id = layer_id.map(str::to_string).or_else(|| self.current_layer_id());
        let l = id.as_deref().and_then(|i| find_layer(self.store.doc(), Some(i)));
        match l {
            Some(l) => {
                let (lid, now) = (id_of(l).to_string(), has(l, "locked"));
                self.set_layer_locked(&lid, !now)
            }
            None => Outcome::no(Reason::NoLayer),
        }
    }

    /// `toggleSolo`: shows only this layer, or (when it already is the only one) brings the others back. One undo step.
    pub fn toggle_solo(&mut self, layer_id: &str, memory: &mut SoloMemory) {
        let doc = self.store.doc();
        if !list(doc, "layers").iter().any(|l| id_of(l) == layer_id) {
            return;
        }
        if is_solo(doc, layer_id) {
            let saved = memory.saved.take().filter(|(id, _)| id == layer_id).map(|(_, v)| v);
            self.plain("Show the other layers again", None, |d, _| {
                let n = crate::doc::layers(d.doc()).len();
                for i in 0..n {
                    let id = id_of(&d.doc()["layers"][i]).to_string();
                    let on = match &saved {
                        Some(sv) => sv.iter().find(|(k, _)| *k == id).map_or(true, |(_, v)| *v),
                        None => true,
                    };
                    d.put_key(&crate::path!["layers", i], "visible", Some(Value::Bool(on)));
                }
            });
            return;
        }
        memory.saved = Some((layer_id.to_string(), list(doc, "layers").iter().map(|l| (id_of(l).to_string(), has(l, "visible"))).collect()));
        self.plain("Show only this layer", None, |d, _| {
            let n = crate::doc::layers(d.doc()).len();
            for i in 0..n {
                let l = &d.doc()["layers"][i];
                let on = if id_of(l) == layer_id || s(l, "kind") == Some("camera") { if id_of(l) == layer_id { true } else { has(l, "visible") } } else { false };
                d.put_key(&crate::path!["layers", i], "visible", Some(Value::Bool(on)));
            }
        });
    }

    /// `setLayerLabel`: gives a layer a colour label on the timeline (None takes it off).
    pub fn set_layer_label(&mut self, layer_id: &str, label: Option<&str>) {
        let Some(l) = find_layer(self.store.doc(), Some(layer_id)) else { return };
        if s(l, "label") == label {
            return;
        }
        self.plain(if label.is_some() { "Colour label" } else { "Remove colour label" }, None, |d, _| {
            with_layer(d, layer_id, |x| match label {
                Some(w) => set_val(x, "label", Value::String(w.to_string())),
                None => del(x, "label"),
            });
        });
    }

    // ------------------------------------------------------------ document, clips, markers

    pub fn set_fps(&mut self, fps: f64) -> Outcome {
        self.simple("Change speed (frames per second)", Some("fps".into()), |d, _| edit::set_fps(d, fps))
    }

    pub fn set_doc_length(&mut self, length: f64) -> Outcome {
        self.simple("Change animation length", Some("doc-length".into()), |d, _| edit::set_doc_length(d, length))
    }

    pub fn add_clip(&mut self, a: f64, b: f64, name: Option<&str>) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        let id = self.plain("Add clip", None, |d, _| edit::add_clip(d, a, b, name, true));
        Outcome::ok(Some(id))
    }

    /// `duplicateClip`: copies a clip onto the end of the animation, drawings and all, as its own clip.
    pub fn duplicate_clip(&mut self, id: &str) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        match self.plain("Duplicate clip", None, |d, cx| edit::duplicate_clip(d, cx, id)) {
            Some(m) => Outcome::ok(Some(m)),
            None => Outcome::no(Reason::NoChange),
        }
    }

    /// `renameCel`: names the drawing that starts a key (or takes its name off with an empty one). A name is not a change to the
    /// picture, so a locked layer can still be named.
    pub fn rename_cel(&mut self, layer_id: &str, cel_id: &str, name: &str) -> Outcome {
        if find_layer(self.store.doc(), Some(layer_id)).is_none() {
            return Outcome::no(Reason::NoLayer);
        }
        self.simple(if trim_js(name).is_empty() { "Take the name off a drawing" } else { "Name a drawing" }, None, |d, _| edit::rename_cel(d, layer_id, cel_id, name))
    }

    pub fn rename_clip(&mut self, id: &str, name: &str) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Rename clip", None, |d, _| edit::rename_clip(d, id, name))
    }

    pub fn set_clip_range(&mut self, id: &str, a: f64, b: f64) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Change clip frames", None, |d, _| edit::set_clip_range(d, id, a, b))
    }

    pub fn set_clip_loop(&mut self, id: &str, looped: bool) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple(if looped { "Make clip loop" } else { "Make clip play once" }, None, |d, _| edit::set_clip_loop(d, id, looped))
    }

    pub fn set_clip_direction(&mut self, id: &str, direction: &str) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Change how a clip plays", None, |d, _| edit::set_clip_direction(d, id, direction))
    }

    pub fn set_clip_repeat(&mut self, id: &str, repeat: Repeat) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Change how often a clip plays", None, |d, _| edit::set_clip_repeat(d, id, repeat))
    }

    pub fn remove_clip(&mut self, id: &str) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Delete clip", None, |d, _| edit::remove_clip(d, id))
    }

    pub fn add_marker(&mut self, frame: Option<f64>, name: Option<&str>) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        let fr = frame.unwrap_or(self.store.ui().frame);
        let id = self.plain("Add marker", None, |d, _| edit::add_marker(d, fr, name));
        Outcome::ok(Some(id))
    }

    pub fn rename_marker(&mut self, id: &str, name: &str) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Rename marker", None, |d, _| edit::rename_marker(d, id, name))
    }

    pub fn move_marker(&mut self, id: &str, frame: f64) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Move marker", None, |d, _| edit::move_marker(d, id, frame))
    }

    pub fn remove_marker(&mut self, id: &str) -> Outcome {
        if self.in_symbol() {
            return Outcome::no(Reason::InSymbol);
        }
        self.simple("Delete marker", None, |d, _| edit::remove_marker(d, id))
    }

    // ------------------------------------------------------------ the play range

    fn set_range(&mut self, label: &str, next: Option<(f64, f64)>) {
        self.plain(label, None, |d, _| {
            d.put_key(&[], "inOut", next.map(|(a, b)| crate::jv::obj(vec![("start", crate::jv::num(a)), ("end", crate::jv::num(b))])));
        });
    }

    fn range_now(&self) -> Option<(f64, f64)> {
        self.store.doc().get("inOut").filter(|v| v.is_object()).map(|io| (f(io, "start"), f(io, "end")))
    }

    /// `setIn`: starts the play range at a frame (the playhead when none is given).
    pub fn set_in(&mut self, frame: Option<f64>) {
        let fr = frame.unwrap_or(self.store.ui().frame);
        let next = tidy::with_end(self.range_now(), f(self.store.doc(), "length"), true, fr);
        self.set_range("Set play range start", next);
    }

    /// `setOut`.
    pub fn set_out(&mut self, frame: Option<f64>) {
        let fr = frame.unwrap_or(self.store.ui().frame);
        let next = tidy::with_end(self.range_now(), f(self.store.doc(), "length"), false, fr);
        self.set_range("Set play range end", next);
    }

    /// `setInOut`: sets both ends at once (dragging across the ruler).
    pub fn set_in_out(&mut self, a: f64, b: f64) {
        let last = 0f64.max(f(self.store.doc(), "length") - 1.0);
        let clamp = |n: f64| 0f64.max(last.min(edit::jround(n)));
        let (start, end) = (clamp(a.min(b)), clamp(a.max(b)));
        self.set_range("Set play range", if start == 0.0 && end == last { None } else { Some((start, end)) });
    }

    /// `clearInOut`: false when there was no range to clear.
    pub fn clear_in_out(&mut self) -> bool {
        if !has(self.store.doc(), "inOut") {
            return false;
        }
        self.set_range("Clear play range", None);
        true
    }

    // ------------------------------------------------------------ moving a drawing without redrawing it

    /// `nudgeKey`: moves the drawing on the picked layer at this frame by (dx, dy) steps: a step is a pixel, or an art pixel on a
    /// pixel layer. On a later frame of a held drawing it makes a new key there that shares the drawing.
    pub fn nudge_key(&mut self, dx: f64, dy: f64, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        if let Some(l) = find_layer(self.store.doc(), Some(&id)) {
            if !can_offset(l) {
                return Outcome::no(Reason::CannotMove);
            }
            if cel_at(l, fr).is_none() {
                return Outcome::no(Reason::NothingHere);
            }
        }
        self.edit("Move drawing", Some(&id), Some(format!("offset:{id}:{}", fl_geom::js::num_to_string(fr))), false, |d, cx, lid| if offset_core::nudge(d, cx, lid, fr, dx, dy) { Done::Yes } else { Done::No })
    }

    /// `resetKeyOffset`: puts the drawing on the picked layer back where it was drawn.
    pub fn reset_key_offset(&mut self, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        self.edit("Put drawing back", Some(&id), None, false, |d, cx, lid| if offset_core::set_offset(d, cx, lid, fr, None) { Done::Yes } else { Done::No })
    }

    /// `setKeyOffset`: sets exactly where the drawing sits (document pixels from where it was drawn).
    pub fn set_key_offset(&mut self, x: f64, y: f64, layer_id: Option<&str>, frame: Option<f64>) -> Outcome {
        let Some((id, fr)) = self.target(layer_id, frame) else { return Outcome::no(Reason::NoLayer) };
        self.edit("Move drawing", Some(&id), None, false, |d, cx, lid| if offset_core::set_offset(d, cx, lid, fr, Some(Offset { x, y })) { Done::Yes } else { Done::No })
    }

    /// `pickedFolderId`: the folder the picked layer sits in, if any.
    pub fn picked_folder_id(&self) -> Option<String> {
        let doc = self.store.doc();
        let l = self.current_layer_id().and_then(|id| find_layer(doc, Some(&id)))?;
        let f = s(l, "folder").filter(|f| !f.is_empty())?;
        doc.get("folders").and_then(|fs| fs.get(f)).filter(|x| !x.is_null()).map(|_| f.to_string())
    }

    /// `nudgeFolder`: moves every drawing in the picked layer's folder at this frame by the same amount, so the group moves together.
    pub fn nudge_folder(&mut self, dx: f64, dy: f64, frame: Option<f64>) -> Outcome {
        let Some(folder) = self.picked_folder_id() else { return Outcome::no(Reason::NoFolder) };
        let at = frame.unwrap_or(self.store.ui().frame);
        let moved = self.plain("Move folder", Some(format!("offset-folder:{folder}:{}", fl_geom::js::num_to_string(at))), |d, cx| offset_core::nudge_folder(d, cx, &folder, at, dx, dy));
        if moved > 0 { Outcome::ok(None) } else { Outcome::no(Reason::NothingHere) }
    }

    /// `resetFolderOffset`: puts every drawing in the picked layer's folder back where it was drawn, at this frame.
    pub fn reset_folder_offset(&mut self, frame: Option<f64>) -> Outcome {
        let Some(folder) = self.picked_folder_id() else { return Outcome::no(Reason::NoFolder) };
        let at = frame.unwrap_or(self.store.ui().frame);
        let moved = self.plain("Put folder back", None, |d, cx| offset_core::reset_folder(d, cx, &folder, at));
        if moved > 0 { Outcome::ok(None) } else { Outcome::no(Reason::NoChange) }
    }

    /// Sets where the drawings of several layers sit at `frame`, as one step.
    pub fn set_layer_offsets(&mut self, to: &[(String, Option<Offset>)], frame: f64, label: &str, coalesce: Option<String>) -> usize {
        self.plain(label, coalesce, |d, cx| to.iter().filter(|(id, o)| offset_core::set_offset(d, cx, id, frame, *o)).count())
    }

    /// `set_layer_offsets` for a move still under the pointer, which is thrown away when it ends: a held key is moved whole instead of being
    /// cut at `frame`, so particles on it keep going. A key that glides to the next one is cut as usual, or it would lag behind.
    pub fn lend_layer_offsets(&mut self, to: &[(String, Offset)], frame: f64, label: &str, coalesce: Option<String>) -> usize {
        self.plain(label, coalesce, |d, cx| {
            let mut n = 0;
            for (id, o) in to {
                let Some(li) = list(d.doc(), "layers").iter().position(|l| s(l, "id") == Some(id)) else { continue };
                let l = &d.doc()["layers"][li];
                let whole = cel_at(l, frame).filter(|&ci| l["cels"][ci].get("tween").is_none_or(Value::is_null));
                match whole {
                    Some(ci) => {
                        d.put_key(&crate::path!["layers", li, "cels", ci], "offset", Some(serde_json::json!({"x": o.x, "y": o.y})));
                        n += 1;
                    }
                    None => n += offset_core::set_offset(d, cx, id, frame, Some(*o)) as usize,
                }
            }
            n
        })
    }

    /// The picked layers whose drawing at `frame` can be moved without redrawing it.
    fn movable_picks(&self, frame: f64) -> Vec<String> {
        let doc = self.store.doc();
        self.picked_layers().into_iter().filter(|id| find_layer(doc, Some(id)).is_some_and(|l| can_offset(l) && !has(l, "locked") && cel_at(l, frame).is_some())).collect()
    }

    /// `nudge_key` for every picked layer, as one step (just the layer you draw on when one is picked).
    pub fn nudge_picked(&mut self, dx: f64, dy: f64) -> Outcome {
        if self.picked_layers().len() < 2 {
            return self.nudge_key(dx, dy, None, None);
        }
        let at = self.store.ui().frame;
        let ids = self.movable_picks(at);
        let key = format!("offset-picked:{}:{}", ids.join(","), fl_geom::js::num_to_string(at));
        let n = self.plain("Move drawings", Some(key), |d, cx| ids.iter().filter(|id| offset_core::nudge(d, cx, id, at, dx, dy)).count());
        if n > 0 { Outcome::ok(None) } else { Outcome::no(Reason::NothingHere) }
    }

    /// `reset_key_offset` for every picked layer, as one step.
    pub fn reset_picked_offsets(&mut self) -> Outcome {
        if self.picked_layers().len() < 2 {
            return self.reset_key_offset(None, None);
        }
        let at = self.store.ui().frame;
        let to: Vec<(String, Option<Offset>)> = self.movable_picks(at).into_iter().map(|id| (id, None)).collect();
        if self.set_layer_offsets(&to, at, "Put drawings back", None) > 0 { Outcome::ok(None) } else { Outcome::no(Reason::NoChange) }
    }

    // ------------------------------------------------------------ copy and paste

    /// `pasteKeys`'s edit: pastes the clip with its first key at `at`, on `layers` (ids, one per clip layer), as one undo step.
    pub fn paste_keys(&mut self, clip: &frame_clip::FrameClip, layers: &[String], at: f64, clash: Clash) -> Option<frame_clip::PasteResult> {
        let label = if clip.items.len() == 1 { "Paste a key" } else { "Paste keys" };
        Some(self.plain(label, None, |d, cx| frame_clip::paste_clip(d, cx, clip, layers, at, clash)))
    }

    /// `pasteKeys`'s edit with a way to carry drawings between vector and pixel layers and between pixel sizes: `convert` makes one clip
    /// drawing for a layer of the other kind (see `frame_clip::Carry`). One undo step, as `paste_keys` is.
    pub fn paste_keys_carrying(&mut self, clip: &frame_clip::FrameClip, layers: &[String], at: f64, clash: Clash, convert: &mut frame_clip::ConvertFn) -> Option<frame_clip::PasteResult> {
        let label = if clip.items.len() == 1 { "Paste a key" } else { "Paste keys" };
        let blocks = frame_clip::clip_blocks(clip, &self.store.blobs);
        Some(self.plain(label, None, |d, cx| frame_clip::paste_clip_with(d, cx, clip, layers, at, clash, Some(frame_clip::Carry { blocks: &blocks, convert }))))
    }

    // ------------------------------------------------------------ keys picked on the timeline

    fn locked_among(&self, refs: &[&str]) -> Option<String> {
        let ids = retime::layers_of_refs(refs.iter().copied());
        crate::doc::layers(self.store.doc()).iter().find(|l| ids.iter().any(|i| i == id_of(l)) && has(l, "locked")).map(|l| s_or_empty(l, "name").to_string())
    }

    /// `moveKeys`: moves the keys by whole frames, as one undo step.
    pub fn move_keys(&mut self, refs: &[&str], by: f64, coalesce: Option<String>) -> KeysOutcome {
        if refs.is_empty() || by == 0.0 {
            return Err(String::new());
        }
        if let Some(name) = self.locked_among(refs) {
            return Err(locked_words(&name));
        }
        let r = self.plain(if refs.len() == 1 { "Move a key" } else { "Move keys" }, coalesce, |d, _| retime::retime_keys(d, refs, &|fr| fr + by));
        r.map_err(|why| if why.is_empty() { "Those keys would land on other keys there.".to_string() } else { why })
    }

    /// `scaleKeys`: spreads the keys out (factor above 1) or squeezes them together, from the earliest one, as one undo step.
    pub fn scale_keys(&mut self, refs: &[&str], factor: f64, anchor: Option<f64>) -> KeysOutcome {
        if refs.len() < 2 || !(factor > 0.0) || factor == 1.0 {
            return Err("Pick two or more keys to spread out or squeeze together.".into());
        }
        if let Some(name) = self.locked_among(refs) {
            return Err(locked_words(&name));
        }
        let a = anchor.or_else(|| retime::first_frame_of(self.store.doc(), refs)).unwrap_or(0.0);
        let map = retime::scale_map(a, factor);
        let r = self.plain(if factor > 1.0 { "Spread keys out" } else { "Squeeze keys together" }, None, |d, _| retime::retime_keys(d, refs, &map));
        r.map_err(|why| if why.is_empty() { "Squeezed that much, some keys would land on the same frame.".to_string() } else { why })
    }

    /// `deleteKeys`: deletes the keys, as one undo step.
    pub fn delete_keys(&mut self, refs: &[&str]) -> KeysOutcome {
        if refs.is_empty() {
            return Err(String::new());
        }
        if let Some(name) = self.locked_among(refs) {
            return Err(locked_words(&name));
        }
        let was = tidy::fit_length(self.store.doc());
        let fold = self.behave.fold_tail;
        let mut result: Result<bool, String> = Ok(false);
        let mut cx = self.cx();
        self.store.update(
            if refs.len() == 1 { "Delete a key" } else { "Delete keys" },
            |d| {
                result = retime::remove_keys(d, refs);
                if matches!(result, Ok(true)) && tidy::end_came_in(d.doc(), was) && !has(d.doc(), "editing") && fold {
                    tidy::tidy_end(d);
                }
            },
            UpdateOpts::default(),
        );
        cx.copies.clear();
        match result {
            Ok(true) => {
                self.keep_playhead_in();
                self.offer_tidy_end(was);
                Ok(Vec::new())
            }
            Ok(false) => Err(String::new()),
            Err(why) => Err(why),
        }
    }

    // ------------------------------------------------------------ layers, folders and masks (effects/ops.ts)

    fn stack(&mut self, label: &str, coalesce: Option<String>, run: impl FnOnce(&mut Value) -> bool) -> bool {
        self.plain(label, coalesce, |d, _| fx::with_stack(d, run))
    }

    pub fn set_clip(&mut self, layer_id: &str, on: bool) -> bool {
        self.stack(if on { "Clip to the layer below" } else { "Stop clipping" }, None, |doc| fx::set_clip(doc, layer_id, on))
    }

    pub fn set_mask(&mut self, layer_id: &str, mode: Option<&str>) -> bool {
        self.stack(if mode.is_some() { "Make mask" } else { "Stop being a mask" }, None, |doc| fx::set_mask(doc, layer_id, mode))
    }

    pub fn use_as_mask(&mut self, layer_id: &str, all: bool, mode: &str) -> bool {
        self.stack("Use as mask", None, |doc| fx::use_as_mask(doc, layer_id, all, mode).is_some())
    }

    pub fn set_mask_on(&mut self, layer_id: &str, on: bool) -> bool {
        self.stack(if on { "Turn mask on" } else { "Turn mask off" }, None, |doc| fx::set_mask_on(doc, layer_id, on))
    }

    pub fn flip_mask(&mut self, layer_id: &str) -> bool {
        self.stack("Flip mask", None, |doc| fx::flip_mask(doc, layer_id))
    }

    /// `addMask`: gives a layer a mask of its own and picks it, ready to paint. Returns the mask's id.
    pub fn add_mask(&mut self, layer_id: &str, mode: &str) -> Option<String> {
        let mut made: Option<String> = None;
        self.stack("Add a mask", None, |doc| {
            let r = fx::add_mask(doc, layer_id, mode);
            made = r.as_ref().map(|(m, _)| m.clone());
            r.is_some()
        });
        if let Some(m) = &made {
            self.set_ui(UiPatch { active_layer_id: Some(Some(m.clone())), ..Default::default() });
        }
        made
    }

    pub fn make_folder(&mut self, layer_ids: &[String]) -> Option<String> {
        let mut id = None;
        self.stack("Put in a folder", None, |doc| {
            id = fx::make_folder(doc, layer_ids, None);
            id.is_some()
        });
        id
    }

    /// Puts a folder in a new folder of its own.
    pub fn wrap_folder(&mut self, folder_id: &str) -> bool {
        self.stack("Put the folder in a new folder", None, |doc| fx::wrap_folder(doc, folder_id).is_some())
    }

    /// Runs a move, then looks for masks it took out of their folder (`watchMasks`).
    fn watch(&mut self, label: &str, run: impl FnOnce(&mut Value) -> bool) -> bool {
        let before = self.store.doc().clone();
        let did = self.stack(label, None, run);
        if did {
            self.note_masks(&before);
        }
        did
    }

    pub fn ungroup_folder(&mut self, folder_id: &str) -> bool {
        self.watch("Take layers out of folder", |doc| fx::ungroup_folder(doc, folder_id))
    }

    pub fn rename_folder(&mut self, folder_id: &str, name: &str) -> bool {
        let p = FolderProps { name: Some(name.to_string()), ..Default::default() };
        self.stack("Rename folder", None, |doc| fx::set_folder_props(doc, folder_id, &p))
    }

    pub fn set_folder_visible(&mut self, folder_id: &str, visible: bool) -> bool {
        let p = FolderProps { visible: Some(visible), ..Default::default() };
        self.stack(if visible { "Show folder" } else { "Hide folder" }, None, |doc| fx::set_folder_props(doc, folder_id, &p))
    }

    pub fn set_folder_opacity(&mut self, folder_id: &str, opacity: f64) -> bool {
        let p = FolderProps { opacity: Some(opacity), ..Default::default() };
        self.stack("Change folder opacity", Some(format!("folder-opacity:{folder_id}")), |doc| fx::set_folder_props(doc, folder_id, &p))
    }

    // ------------------------------------------------------------ effects on a layer or a folder (effects/ops.ts)

    /// `addEffect`: a new effect at the end of the stack, with its starting settings. The id of the new effect, none when there is no such layer.
    pub fn add_effect(&mut self, target: Target<'_>, kind: &str) -> Option<String> {
        let label = format!("Add {}", crate::effects::info(kind).map_or("effect", |i| i.label).to_lowercase());
        let mut id = None;
        self.stack(&label, None, |doc| {
            id = efl::add_effect(doc, target, kind);
            id.is_some()
        });
        id
    }

    pub fn remove_effect(&mut self, target: Target<'_>, id: &str) -> bool {
        self.stack("Remove effect", None, |doc| efl::remove_effect(doc, target, id))
    }

    /// One place earlier (-1) or later (1) in the stack.
    pub fn move_effect(&mut self, target: Target<'_>, id: &str, dir: i32) -> bool {
        self.stack("Reorder effects", None, |doc| efl::move_effect(doc, target, id, dir))
    }

    pub fn set_effect_on(&mut self, target: Target<'_>, id: &str, on: bool) -> bool {
        self.stack(if on { "Turn effect on" } else { "Turn effect off" }, None, |doc| efl::set_effect_on(doc, target, id, on))
    }

    /// `setEffectValue`: changes one setting, at the playhead's frame when the effect is animated. Dragging a slider is one undo step.
    pub fn set_effect_value(&mut self, target: Target<'_>, id: &str, key: &str, value: &Value) -> bool {
        let frame = self.store.ui().frame;
        let who = match target {
            Target::Layer(l) => format!("l:{l}"),
            Target::Folder(f) => format!("f:{f}"),
        };
        let coalesce = format!("fx:{who}:{id}:{key}:{}", crate::jv::num(frame));
        self.stack("Change effect", Some(coalesce), |doc| efl::set_effect_value(doc, target, id, key, value, frame))
    }

    pub fn set_effect_animated(&mut self, target: Target<'_>, id: &str, on: bool) -> bool {
        let frame = self.store.ui().frame;
        self.stack(if on { "Animate effect" } else { "Stop animating effect" }, None, |doc| efl::set_effect_animated(doc, target, id, on, frame))
    }

    pub fn remove_effect_key(&mut self, target: Target<'_>, id: &str) -> bool {
        let frame = self.store.ui().frame;
        self.stack("Remove effect key", None, |doc| efl::remove_effect_key(doc, target, id, frame))
    }

    pub fn reset_effect(&mut self, target: Target<'_>, id: &str) -> bool {
        self.stack("Reset effect", None, |doc| efl::reset_effect(doc, target, id))
    }

    /// `resetLook`: normal blend and no effects.
    pub fn reset_look(&mut self, target: Target<'_>) -> bool {
        self.stack("Reset blend and effects", None, |doc| efl::reset_look(doc, target))
    }

    /// `setBlend`: how a layer or a folder mixes with what is under it. Undo reads "Blend mode: Darken like ink".
    pub fn set_blend(&mut self, target: Target<'_>, mode: &str) -> bool {
        let label = format!("Blend mode: {}", blend::blend_label(mode));
        self.stack(&label, None, |doc| blend::set_blend(doc, target, mode))
    }

    pub fn move_layer_into(&mut self, layer_id: &str, to: f64, folder: Option<&str>) -> bool {
        self.watch("Move layer", |doc| fx::move_layer_into(doc, layer_id, to, folder))
    }

    pub fn move_node(&mut self, drag: &Node, target: &Node, wh: fx::Drop) -> bool {
        let label = format!("Move {}", node_word(drag));
        self.watch(&label, |doc| fx::move_node(doc, drag, target, wh))
    }

    pub fn step_node(&mut self, n: &Node, up: bool) -> bool {
        let label = format!("Move {} {}", node_word(n), if up { "up" } else { "down" });
        self.watch(&label, |doc| fx::step_node(doc, n, up))
    }

    pub fn nest_node(&mut self, n: &Node) -> bool {
        let label = format!("Put {} in the folder next to it", node_word(n));
        self.stack(&label, None, |doc| fx::nest_node(doc, n))
    }

    pub fn outdent_node(&mut self, n: &Node) -> bool {
        let label = format!("Take {} out of its folder", node_word(n));
        self.watch(&label, |doc| fx::outdent_node(doc, n))
    }

    /// The masks the user said to turn back into plain layers (`effects.maskLeavesFolder` answered "plain").
    pub fn make_plain(&mut self, ids: &[String]) {
        self.stack("Stop being a mask", None, |doc| {
            let mut any = false;
            for id in ids {
                any = fx::set_mask(doc, id, None) || any;
            }
            any
        });
    }

    /// Takes what the app has to follow up on.
    pub fn take_follow(&mut self) -> Follow {
        std::mem::take(&mut self.follow)
    }

    /// Plain access for the pure modules' callers.
    pub fn doc(&self) -> &Value {
        self.store.doc()
    }
}

fn node_word(n: &Node) -> &'static str {
    match n {
        Node::Layer(_) => "layer",
        Node::Folder(_) => "folder",
    }
}

fn locked_words(name: &str) -> String {
    format!("{name} is locked. Unlock it (the padlock) to change its keys.")
}


// ---------------------------------------------------------------- copy, cut and paste: what they check before they edit

/// `copyKeys`'s work, without the saying: the clip for the keys picked (or the drawing at `frame` of the layer when none are
/// picked), with how many picks were left out; or the words for why nothing was copied.
pub fn plan_copy(doc: &Value, refs: &[String], layer_id: Option<&str>, frame: f64, cx: &mut Cx) -> Result<(frame_clip::FrameClip, usize), String> {
    if !refs.is_empty() {
        let r: Vec<&str> = refs.iter().map(String::as_str).collect();
        let (m, skipped) = frame_clip::clip_from_refs(doc, &r, cx);
        return m.map(|c| (c, skipped)).ok_or_else(|| "Only drawing keys can be copied. Pick a drawing key (the diamond on the layer's own row), or click a frame that has a drawing.".to_string());
    }
    layer_id
        .and_then(|id| frame_clip::clip_from_frame(doc, id, frame, cx))
        .map(|c| (c, 0))
        .ok_or_else(|| "There is no drawing on this frame to copy. Click a frame that has one, or pick some keys.".to_string())
}

/// The refs of the keys a cut takes away: the ones the clip came from.
pub fn cut_refs(doc: &Value, clip: &frame_clip::FrameClip) -> Vec<String> {
    clip.items
        .iter()
        .filter_map(|it| {
            let layer = find_layer(doc, Some(&clip.layers[it.layer].id))?;
            let cel = cels_of(layer).iter().find(|c| start_of(c) == clip.first + it.offset)?;
            Some(super::refs::cel_ref(id_of(layer), id_of(cel)))
        })
        .collect()
}

/// `pasteKeys`'s checks: where the clip lands (the layers, one per clip layer, and the frame), or the words for why it can't.
pub fn plan_paste(doc: &Value, clip: &frame_clip::FrameClip, current: Option<&str>, frame: f64, in_place: bool, at_end: bool) -> Result<(Vec<String>, f64), String> {
    // After the last drawing on the layer: the playhead can't go past the end of the animation, so this is how to add on to it.
    let last = current.and_then(|id| find_layer(doc, Some(id))).and_then(|l| cels_of(l).last());
    let at = if in_place {
        clip.first
    } else if at_end {
        last.map_or(0.0, end_of)
    } else {
        frame
    };
    let layers = if in_place { frame_clip::source_layers(doc, clip)? } else { frame_clip::target_layers(doc, clip, current)? };
    if at + clip.span > MAX_LENGTH {
        return Err(format!("That would run past the longest an animation can be ({MAX_LENGTH} frames)."));
    }
    if let Some(l) = layers.iter().filter_map(|id| find_layer(doc, Some(id))).find(|l| has(l, "locked")) {
        return Err(format!("{} is locked. Unlock it (the padlock) to paste on it.", s_or_empty(l, "name")));
    }
    for (i, id) in layers.iter().enumerate() {
        if let Some(l) = find_layer(doc, Some(id)) {
            let why = frame_clip::why_not_kind(&clip.layers[i], l);
            if !why.is_empty() {
                return Err(why);
            }
        }
    }
    Ok((layers, at))
}

// ---------------------------------------------------------------- symbols made from a layer's drawings

/// What a symbol made from a layer's drawings is, for the words said after it.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolMade {
    pub symbol_id: String,
    pub instance_id: String,
    pub layer_id: String,
    pub name: String,
    /// How many drawings went in.
    pub frames: usize,
    /// The symbol sits on the layer it was made from (else on a new one just above).
    pub same_layer: bool,
}

impl<'a> Ops<'a> {
    fn pixel_blocks(&self, ids: &[String]) -> symbols_make::Blocks {
        ids.iter()
            .filter_map(|id| {
                let b = pixels::block_of(self.store.doc()["drawings"].get(id)?, &self.store.blobs);
                Some((id.clone(), b))
            })
            .collect()
    }

    /// `framesWithArt`: how many of the layer's keys in the span (the picked ones' stretch, or all) have something drawn.
    pub fn frames_with_art(&self, layer_id: &str, picked: &[String]) -> usize {
        let doc = self.store.doc();
        let Some(layer) = find_layer(doc, Some(layer_id)) else { return 0 };
        let blocks = self.pixel_blocks(&symbols_make::frames_pixel_drawings(doc, layer_id, Some(picked)));
        symbols_make::frames_with_art(doc, layer, Some(picked), &blocks)
    }

    /// `makeSymbolFromFrames`: the layer's whole animation (or the stretch between the picked keys) as one looping symbol that plays the
    /// same drawings in the same time. The picture stays where it is; the symbol sits on a vector layer. The error is the plain sentence
    /// for why not.
    pub fn make_symbol_from_frames(&mut self, kinds: &crate::shape_kinds::ShapeKinds, layer_id: Option<&str>, picked: &[String], name: Option<&str>) -> Result<SymbolMade, String> {
        let id = layer_id.map(str::to_string).or_else(|| self.store.ui().active_layer_id.clone());
        let doc = self.store.doc();
        let Some(layer) = find_layer(doc, id.as_deref()).filter(|l| matches!(s(l, "kind"), Some("pixel") | Some("vector"))) else {
            return Err("Pick a pixel or vector layer with some drawings on it first.".into());
        };
        let layer_id = id_of(layer).to_string();
        if has(layer, "locked") {
            return Err("This layer is locked. Unlock it in the timeline to draw on it.".into());
        }
        if s(layer, "kind") == Some("vector") && has(layer, "rig") {
            return Err("A bones layer holds poses, not drawings, so it cannot become a symbol. Use a layer with drawings on it.".into());
        }
        let blocks = self.pixel_blocks(&symbols_make::frames_pixel_drawings(doc, &layer_id, Some(picked)));
        let doc = self.store.doc();
        let layer = find_layer(doc, Some(&layer_id)).cloned().unwrap_or(Value::Null);
        if symbols_make::frames_with_art(doc, &layer, Some(picked), &blocks) < 1 {
            return Err("Draw something first, then make it into a symbol.".into());
        }
        if let Some(note) = crate::variations::shared_edit_note(doc, "symbols") {
            return Err(note.into());
        }
        // Vector art turns around the middle of everything drawn on any of the frames.
        let keys = crate::symbols::keys_in_span(&layer, Some(picked));
        let origin = (s(&layer, "kind") == Some("vector")).then(|| {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for c in &keys {
                let Some(dr) = fl_format::packed::drawing(doc, s_or_empty(c, "drawingId")).filter(|d| s(d, "kind") == Some("vector")) else { continue };
                let dr = &*dr;
                if let Some(b) = crate::shape_geom::shapes_bounds(doc, kinds, list(dr, "shapes")) {
                    x0 = x0.min(b.x);
                    y0 = y0.min(b.y);
                    x1 = x1.max(b.x + b.w);
                    y1 = y1.max(b.y + b.h);
                }
            }
            if x0.is_finite() { ((x0 + x1) / 2.0, (y0 + y1) / 2.0) } else { (0.0, 0.0) }
        });
        let ids: Vec<String> = keys.iter().map(|c| id_of(c).to_string()).collect();
        let mut made = None;
        self.plain("Make a symbol from the animation", None, |d, cx| made = symbols_make::make_frames_symbol(d, cx, &blocks, &layer_id, Some(&ids), name, origin));
        let Some(m) = made else { return Err(String::new()) };
        self.set_ui(UiPatch { active_layer_id: Some(Some(m.layer_id.clone())), selection: Some(vec![m.instance_id.clone()]), tool: Some("select".into()), ..Default::default() });
        let name = self.store.doc()["symbols"].get(&m.symbol_id).and_then(|y| s(y, "name")).unwrap_or("symbol").to_string();
        Ok(SymbolMade { same_layer: m.layer_id == layer_id, symbol_id: m.symbol_id, instance_id: m.instance_id, layer_id: m.layer_id, name, frames: m.frames })
    }

    /// `makeSymbolFromPixels`: the pixel drawing at the playhead as a symbol; the picture stays where it is and stays pixels.
    pub fn make_symbol_from_pixels(&mut self, layer_id: Option<&str>, name: Option<&str>) -> Result<SymbolMade, String> {
        let id = layer_id.map(str::to_string).or_else(|| self.store.ui().active_layer_id.clone());
        let frame = self.store.ui().frame;
        let doc = self.store.doc();
        let Some(layer) = find_layer(doc, id.as_deref()).filter(|l| s(l, "kind") == Some("pixel")) else {
            return Err("Pick a pixel layer with a drawing on it first.".into());
        };
        let layer_id = id_of(layer).to_string();
        if has(layer, "locked") {
            return Err("This layer is locked. Unlock it in the timeline to draw on it.".into());
        }
        if !symbols_make::pixel_key_at(doc, &layer_id, frame) {
            return Err("Draw something first, then make it into a symbol.".into());
        }
        if let Some(note) = crate::variations::shared_edit_note(doc, "symbols") {
            return Err(note.into());
        }
        let blocks = self.pixel_blocks(&symbols_make::drawing_at(doc, &layer_id, frame).into_iter().collect::<Vec<_>>());
        let mut made = None;
        self.plain("Make a symbol", None, |d, cx| made = symbols_make::make_pixel_symbol(d, cx, &blocks, &layer_id, frame, name));
        let Some(m) = made else { return Err(String::new()) };
        self.set_ui(UiPatch { active_layer_id: Some(Some(m.layer_id.clone())), selection: Some(vec![m.instance_id.clone()]), tool: Some("select".into()), ..Default::default() });
        let name = self.store.doc()["symbols"].get(&m.symbol_id).and_then(|y| s(y, "name")).unwrap_or("symbol").to_string();
        Ok(SymbolMade { same_layer: m.layer_id == layer_id, symbol_id: m.symbol_id, instance_id: m.instance_id, layer_id: m.layer_id, name, frames: 1 })
    }
}

fn fl_doc_board_name(doc: &Value, board: &str) -> String {
    crate::boards::find_artboard(doc, board).map(|a| crate::jv::s_or_empty(&a, "name").to_string()).unwrap_or_else(|| "another artboard".into())
}

/// "Hide layer" or "Hide 3 layers".
fn layers_label(verb: &str, n: usize) -> String {
    format!("{verb} {}", layers_word(n))
}

/// "layer" or "3 layers".
fn layers_word(n: usize) -> String {
    if n == 1 { "layer".to_string() } else { format!("{n} layers") }
}
