//! The one way the tools change a drawing (`src/tools/edit.ts`, with the bits of `src/timeline/edit-core.ts` it leans on): find, or
//! make, the drawing on the active layer at the current frame, and run a recipe on it inside one undo step.
//!
//! If the frame has no drawing on that layer, a new key (a cel and an empty drawing) is made there first, so drawing on an empty
//! frame just works. If the frame is held from an earlier key, the `draw.heldFrame` choice decides: a new key from a copy of the
//! held drawing, or change the held drawing itself. A drawing shown in several places asks `draw.sharedDrawing`, and an in-between
//! of a tween asks `draw.tweenFrame`. The answers come from the choices (the remembered one, or the usual one: nothing asks yet).
//!
//! Vector drawings are edited here, and pixel drawings by the pixel brush (`EditOpts::pixel`); tilemaps are a later wave, and say so (`WrongKind`).

use crate::app::timeline::shared::places_of;
use fl_doc::choices::Choices;
use fl_doc::doc::{cel_at, find_layer, new_drawing_for, uid};
use fl_doc::draft::Draft;
use fl_doc::edit_core::clone_drawing;
use fl_doc::jv::{self, f, f_or, list, num, s};
use fl_doc::path;
use fl_doc::pose::{cel_offset_at, is_in_between, shown_drawing};
use fl_doc::store::{Store, UpdateOpts};
use fl_doc::symbols::next_key;
use fl_doc::tween_cut::{cut_problem, cut_tween, take_turns, OVERSHOOT_CUT_WHY};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// What an edit came to: done, or why it was not (`EditResult`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditResult {
    Ok,
    NoLayer,
    Locked,
    Hidden,
    WrongKind,
    Bones,
    Morph,
    Overshoot,
}

impl EditResult {
    /// Friendly words for why an edit didn't happen (`EDIT_HINTS`); None when it did.
    pub fn hint(self) -> Option<&'static str> {
        Some(match self {
            EditResult::Ok => return None,
            EditResult::NoLayer => "Add a layer first, then draw on it.",
            EditResult::Locked => "This layer is locked. Unlock it in the timeline to draw on it.",
            EditResult::Hidden => "This layer is hidden. Show it in the timeline to draw on it.",
            EditResult::WrongKind => "This tool doesn't work on this kind of layer.",
            EditResult::Bones => "This is the Bones layer: it holds the skeleton. Pick another layer to draw on.",
            EditResult::Morph => "This frame is inside a morph (one shape melting into the next), which can't be cut in two. Draw on one of its two keys instead.",
            EditResult::Overshoot => OVERSHOOT_CUT_WHY,
        })
    }
}

/// The layer drawn on (the picked one, else the top one) as an index, and whether it can be drawn on (`activeLayer`).
pub fn active_layer(doc: &Value, active: Option<&str>) -> (Option<usize>, Option<EditResult>) {
    let layers = list(doc, "layers");
    let li = find_layer(doc, active).and_then(|l| layers.iter().position(|x| std::ptr::eq(x, l))).or(layers.len().checked_sub(1));
    let Some(li) = li else { return (None, Some(EditResult::NoLayer)) };
    let layer = &layers[li];
    if jv::has(layer, "locked") {
        return (Some(li), Some(EditResult::Locked));
    }
    if !jv::has(layer, "visible") {
        return (Some(li), Some(EditResult::Hidden));
    }
    (Some(li), None)
}

/// The drawing showing on the active layer at the current frame, if any (read only).
/// [`active_drawing`] for the pixel and tile tools, which only ever look at drawings that are never packed.
pub fn active_drawing_plain<'a>(doc: &'a Value, active: Option<&str>, frame: f64) -> Option<&'a Value> {
    let (li, _) = active_layer(doc, active);
    let layer = &list(doc, "layers")[li?];
    let cel = &list(layer, "cels")[cel_at(layer, frame)?];
    fl_format::packed::drawing_plain(doc, s(cel, "drawingId")?)
}

pub fn active_drawing<'a>(doc: &'a Value, active: Option<&str>, frame: f64) -> Option<fl_format::packed::Drawing<'a>> {
    let (li, _) = active_layer(doc, active);
    let layer = &list(doc, "layers")[li?];
    let cel = &list(layer, "cels")[cel_at(layer, frame)?];
    fl_format::packed::drawing(doc, s(cel, "drawingId")?)
}

fn end(c: &Value) -> f64 {
    f(c, "start") + f(c, "length")
}

fn sort_cels(cels: &mut [Value]) {
    // A stable sort by start, as the array sort is.
    cels.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
}

pub const NEW_KEY_HOLD: &str = "timeline.newKeyHold";

/// True when new drawings hold until the next one (the `timeline.newKeyHold` preference, on unless set to one frame).
pub fn holds_until_next(choices: &Choices) -> bool {
    choices.current_choice(NEW_KEY_HOLD).as_deref() != Some("one-frame")
}

/// Whether how long a new drawing at `frame` holds makes a difference: an animated drawing with an empty frame straight after it.
pub fn hold_matters(doc: &Value, layer: &Value, frame: f64) -> bool {
    fl_doc::animation::is_animated(doc) && frame + 1.0 < f_or(doc, "length", 1.0) && cel_at(layer, frame + 1.0).is_none()
}

/// `autoHeldAt`: the automatic hold `frame` is a later frame of (where drawing starts a new key), if any.
fn auto_held_at(layer: &Value, frame: f64) -> Option<usize> {
    let ci = cel_at(layer, frame)?;
    let c = &list(layer, "cels")[ci];
    (jv::has(c, "autoHold") && !jv::has(c, "tween") && f(c, "start") < frame).then_some(ci)
}

/// True on a later frame of an automatic hold (a paste there starts a new drawing).
pub fn auto_held_at_frame(layer: &Value, frame: f64) -> bool {
    auto_held_at(layer, frame).is_some()
}

/// `newKeySpan`: how long a new key on the empty `frame` is. Holding until the next drawing, an automatic hold before it stretches
/// to meet it (that change is returned as the cel index and its new length) and the new key reaches the next key or the end.
fn new_key_span(doc: &Value, layer: &Value, frame: f64, hold: bool) -> (f64, bool, Option<(usize, f64)>) {
    let cels = list(layer, "cels");
    let next = cels.iter().find(|c| f(c, "start") > frame).map(|c| f(c, "start"));
    if !hold {
        return (next.map_or(1.0, |n| n - frame), false, None);
    }
    let stretch = cels.iter().rposition(|c| f(c, "start") < frame).filter(|&i| jv::has(&cels[i], "autoHold") && end(&cels[i]) < frame).map(|i| (i, frame - f(&cels[i], "start")));
    (next.map_or_else(|| 1f64.max(f(doc, "length") - frame), |n| n - frame), true, stretch)
}

/// What an edit may also ask for.
#[derive(Default, Clone, Copy)]
pub struct EditOpts<'a> {
    pub coalesce: Option<&'a str>,
    /// The edit adds to the drawing, so a later frame of an automatic hold starts a new drawing.
    pub adds: bool,
    /// The edit is to a pixel layer's drawing (the pixel brush), not a vector one.
    pub pixel: bool,
    /// The edit is to a tilemap layer's drawing (the tile tools).
    pub tilemap: bool,
}

/// What the recipe is given: where the drawing is, in the draft.
pub struct Target {
    pub drawing_id: String,
    /// The answers the edit went with, for the parts of a stroke on other boards to take as well: a held frame gets a new key
    /// (`draw.heldFrame`), and a drawing shown in several places is copied (`draw.sharedDrawing`).
    pub held_new_key: bool,
    pub shared_own: bool,
}

/// The layers that were started on over the ghost (`markTracing`): the frame they are for and which layers.
#[derive(Default, Debug, Clone)]
pub struct Tracing {
    pub frame: f64,
    pub layers: HashSet<String>,
}

/// The answers given to the questions an edit asks (`draw.heldFrame`, `draw.tweenFrame`, `draw.sharedDrawing`), by choice id.
pub type Answers = HashMap<String, String>;

/// What an edit needs from outside the document.
pub struct EditCx<'a> {
    pub choices: &'a Choices,
    pub tracing: &'a mut Option<Tracing>,
    /// Answers already given (by the sheet): they win over what the choices remember. None asks nothing new: the remembered or usual one.
    pub answers: Option<&'a Answers>,
}

fn mark_tracing(t: &mut Option<Tracing>, layer: &str, frame: f64) {
    if t.as_ref().is_none_or(|x| x.frame != frame) {
        *t = Some(Tracing { frame, layers: HashSet::new() });
    }
    t.as_mut().unwrap().layers.insert(layer.to_string());
}

/// What an edit found out about the frame it lands on, before anything is asked or changed.
pub struct Prep {
    pub frame: f64,
    pub li: usize,
    pub layer: Value,
    pub held: Option<Value>,
    /// On an in-between of a tween.
    pub tweened: bool,
    /// What shows there, for an in-between.
    shown: Option<Value>,
    /// Adding to a later frame of an automatic hold: a new drawing starts, nothing else shows it.
    auto_new: bool,
}

/// `editActiveDrawing`'s first checks: the layer can take the edit, and the frame is not inside a morph or a tween that cannot be cut.
pub fn prepare(store: &Store, opts: &EditOpts) -> Result<Prep, EditResult> {
    let (active, frame) = (store.ui().active_layer_id.clone(), store.ui().frame);
    let (li, problem) = active_layer(store.doc(), active.as_deref());
    if let Some(p) = problem {
        return Err(p);
    }
    let li = li.expect("a layer when there is no problem");
    let layer = list(store.doc(), "layers")[li].clone();
    if s(&layer, "kind") != Some(if opts.pixel { "pixel" } else if opts.tilemap { "tilemap" } else { "vector" }) {
        return Err(EditResult::WrongKind);
    }
    if jv::has(&layer, "rig") {
        return Err(EditResult::Bones);
    }
    let held_i = cel_at(&layer, frame);
    let held = held_i.map(|i| list(&layer, "cels")[i].clone());
    // On an in-between the new key starts from what shows there, not from the key before.
    let tweened = is_in_between(store.doc(), &layer, frame);
    let shown: Option<Value> = if tweened { shown_drawing(store.doc(), &layer, frame).map(|d| d.into_owned()) } else { None };
    let auto_new = opts.adds && auto_held_at(&layer, frame).is_some();
    if let Some(h) = &held {
        if f(h, "start") != frame && !auto_new {
            if s(h.get("tween").unwrap_or(&Value::Null), "kind") == Some("shape") && frame > f(h, "start") && next_key(&layer, held_i.unwrap()).is_some() {
                return Err(EditResult::Morph);
            }
            if tweened && cut_problem(h.get("tween"), (frame - f(h, "start")) / f(h, "length"), f(h, "length")).is_some() {
                return Err(EditResult::Overshoot);
            }
        }
    }
    Ok(Prep { frame, li, layer, held, tweened, shown, auto_new })
}

impl Prep {
    /// The question that asks whether to cut a new key here (a held frame or an in-between), if this frame needs one.
    fn split_question(&self) -> Option<&'static str> {
        match &self.held {
            Some(h) if f(h, "start") != self.frame && !self.auto_new => Some(if self.tweened { "draw.tweenFrame" } else { "draw.heldFrame" }),
            _ => None,
        }
    }

    /// Is the drawing shown in more places than this one (so changing it would change them too)?
    fn shared(&self, store: &Store, split: bool) -> bool {
        self.held.as_ref().is_some_and(|h| !self.auto_new && !(split && f(h, "start") < self.frame) && places_of(store.doc(), s(h, "drawingId").unwrap_or("")) > 1)
    }
}

/// The next question this edit has to ask, given the answers so far (the held-frame or in-between question first, then the shared-drawing one).
/// None when it can go ahead.
pub fn next_question(store: &Store, prep: &Prep, got: &Answers) -> Option<&'static str> {
    let split = match prep.split_question() {
        Some(q) => match got.get(q) {
            Some(v) => v == "new-key",
            None => return Some(q),
        },
        None => false,
    };
    (prep.shared(store, split) && !got.contains_key("draw.sharedDrawing")).then_some("draw.sharedDrawing")
}

/// `editActiveDrawing` for a vector drawing: changes it in one undo step. Returns why nothing happened, if nothing did. The answers to
/// its questions are the ones given in `cx.answers`, else the remembered or the usual (asking is `pending::Editor`'s job).
pub fn edit_active_drawing(store: &mut Store, cx: &mut EditCx, label: &str, opts: EditOpts, recipe: impl FnOnce(&mut Draft, &Target)) -> EditResult {
    let prep = match prepare(store, &opts) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let Prep { frame, li, layer, held, tweened, shown, auto_new } = prep;
    let lid = s(&layer, "id").unwrap_or("").to_string();

    // The answer the person gave, or the remembered one, or the usual.
    let choose = |id: &str| cx.answers.and_then(|a| a.get(id).cloned()).or_else(|| cx.choices.current_choice(id)).unwrap_or_default();
    let shared = |split: bool| -> bool { held.as_ref().is_some_and(|h| !auto_new && !(split && f(h, "start") < frame) && places_of(store.doc(), s(h, "drawingId").unwrap_or("")) > 1) };
    let (split, own) = match &held {
        Some(h) if f(h, "start") != frame && !auto_new => {
            let split = if tweened { choose("draw.tweenFrame") == "new-key" } else { choose("draw.heldFrame") == "new-key" };
            (split, shared(split) && choose("draw.sharedDrawing") == "own")
        }
        Some(_) => (false, shared(false) && choose("draw.sharedDrawing") == "own"),
        None => (false, false),
    };

    let hold = match &held {
        // A new drawing on an empty frame with frames after it: how long it holds is asked once, gently (the toast's Change sets it for the next ones).
        None if hold_matters(store.doc(), &layer, frame) => {
            let until = std::rc::Rc::new(std::cell::Cell::new(true));
            let u = until.clone();
            let gently = fl_doc::choices::Gently::Undo(Some(std::rc::Rc::new(|| {})));
            let opts = fl_doc::choices::AskOpts { gently: Some(gently), ..Default::default() };
            let _ = cx.choices.with_choice(NEW_KEY_HOLD, move |v| u.set(v != "one-frame"), &opts);
            until.get()
        }
        _ => holds_until_next(cx.choices),
    };
    let held_start = held.as_ref().map(|h| f(h, "start"));
    let (held_new_key, shared_own) = (choose("draw.heldFrame") == "new-key", choose("draw.sharedDrawing") == "own");
    let tracing = &mut *cx.tracing;
    store.update(
        label,
        |d| {
            let cels_path = path!["layers", li, "cels"];
            let mut copies = Vec::new();
            // The cels as the draft has them, taken out to be changed and put back.
            let mut cels: Vec<Value> = list(d.doc().get("layers").map(|l| &l[li]).unwrap(), "cels").to_vec();
            let layer_now = d.doc()["layers"][li].clone();
            let mut cel_i = cel_at(&layer_now, frame);
            let mut new_drawings: Vec<(String, Value)> = Vec::new();
            if let (Some(ci), true) = (cel_i, split) {
                if f(&cels[ci], "start") < frame {
                    // Make a new key here: the held cel ends just before this frame, and a copy of its drawing takes over.
                    let src_id = s(&cels[ci], "drawingId").unwrap_or("").to_string();
                    let src = fl_format::packed::drawing_cloned(d.doc(), &src_id).unwrap_or(Value::Null);
                    // The new key sits where the old one was (or where its glide had got to), so a moved drawing doesn't jump.
                    let moved = cel_offset_at(&layer_now, frame);
                    let mut copy = shown.clone().unwrap_or_else(|| src.clone());
                    let cid = uid(match s(&src, "kind") {
                        Some("pixel") => "p",
                        Some("tilemap") => "t",
                        _ => "v",
                    });
                    copy["id"] = json!(cid);
                    let cend = end(&cels[ci]);
                    // The glide carries on from the new key to the next one. Each half plays its part of the one easing curve and
                    // takes its share of the spin and its piece of the motion path, so the motion keeps looking the same.
                    let cut = if tweened && cels[ci].get("tween").is_some() { Some(cut_tween(&cels[ci]["tween"], (frame - f(&cels[ci], "start")) / f(&cels[ci], "length"), true)) } else { None };
                    if let Some(cut) = &cut {
                        let next = next_key(&layer_now, ci).map(|n| &list(&layer_now, "cels")[n]);
                        let next_d = next.and_then(|n| s(n, "drawingId")).and_then(|id| fl_format::packed::drawing_cloned(d.doc(), id));
                        take_turns(&mut copy, (s(&src, "kind") == Some("vector")).then_some(&src), next_d.as_ref(), cut.turns);
                        cels[ci]["tween"] = cut.first.clone();
                    }
                    cels[ci]["length"] = num(frame - f(&cels[ci], "start"));
                    let mut c = json!({"id": uid("c"), "start": num(frame), "length": num(cend - frame), "drawingId": cid});
                    if let Some(cut) = &cut {
                        c["tween"] = cut.second.clone();
                    }
                    if let Some(m) = moved {
                        c["offset"] = json!({"x": num(m.x), "y": num(m.y)});
                    }
                    // The copy's emitters carry on from where the hold had got to (`runFrom`), rather than start again here.
                    if let Some(r) = fl_doc::pose::run_at_cut(&layer_now["cels"][ci], frame, Some(&src)) {
                        c["runFrom"] = r;
                    }
                    new_drawings.push((cid, copy));
                    cels.push(c);
                    sort_cels(&mut cels);
                    cel_i = cels.iter().position(|c| f(c, "start") == frame);
                }
            }
            // This place gets a drawing of its own, so the other places that show the old one stay as they are.
            if own {
                if let Some(ci) = cel_i {
                    let old_id = s(&cels[ci], "drawingId").unwrap_or("").to_string();
                    let src = fl_format::packed::drawing_cloned(d.doc(), &old_id).unwrap_or(Value::Null);
                    let copy = clone_drawing(&src, &mut copies);
                    let cid = s(&copy, "id").unwrap_or("").to_string();
                    cels[ci]["drawingId"] = json!(cid);
                    new_drawings.push((cid, copy));
                }
            }
            if opts.adds {
                if let (Some(_), Some(ai)) = (cel_i, auto_held_at(&json!({"cels": cels}), frame)) {
                    // A later frame of an automatic hold works like an empty frame: a new drawing starts here.
                    let nd = new_drawing_for(d.doc(), &layer_now, &mut copies);
                    let nid = s(&nd, "id").unwrap_or("").to_string();
                    new_drawings.push((nid.clone(), nd));
                    // `splitAutoHold`: the earlier part keeps its drawing and a new key takes the rest, still held automatically.
                    let c = json!({"id": uid("c"), "start": num(frame), "length": num(end(&cels[ai]) - frame), "drawingId": nid, "autoHold": true});
                    cels[ai]["length"] = num(frame - f(&cels[ai], "start"));
                    cels.push(c);
                    sort_cels(&mut cels);
                    cel_i = cels.iter().position(|c| f(c, "start") == frame);
                    mark_tracing(tracing, &lid, frame);
                }
            }
            let mut new_length: Option<f64> = None;
            if cel_i.is_none() {
                let nd = new_drawing_for(d.doc(), &layer_now, &mut copies);
                let nid = s(&nd, "id").unwrap_or("").to_string();
                new_drawings.push((nid.clone(), nd));
                // Until the next key on this layer or the end (or for one frame, if that's the preference).
                let (length, auto, stretch) = new_key_span(d.doc(), &json!({"cels": cels}), frame, hold);
                if let Some((i, len)) = stretch {
                    cels[i]["length"] = num(len);
                }
                let mut c = json!({"id": uid("c"), "start": num(frame), "drawingId": nid, "length": num(length)});
                if auto {
                    c["autoHold"] = json!(true);
                }
                cels.push(c);
                sort_cels(&mut cels);
                if frame + length > f(d.doc(), "length") {
                    new_length = Some(frame + length);
                }
                cel_i = cels.iter().position(|c| f(c, "start") == frame);
                if cels.iter().any(|c| f(c, "start") < frame) {
                    mark_tracing(tracing, &lid, frame);
                }
            }
            let _ = f_or;
            let target = s(&cels[cel_i.expect("a cel here now")], "drawingId").unwrap_or("").to_string();
            if let Some(slot) = d.at(&cels_path) {
                *slot = Value::Array(cels);
            }
            for (id, v) in new_drawings {
                d.put_key(&path!["drawings"], &id, Some(v));
            }
            if let Some(n) = new_length {
                d.put_key(&path![], "length", Some(num(n)));
            }
            recipe(d, &Target { drawing_id: target, held_new_key, shared_own });
        },
        UpdateOpts { coalesce: opts.coalesce.map(String::from), ..Default::default() },
    );
    let _ = held_start;
    EditResult::Ok
}
