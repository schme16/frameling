//! `src/timeline/edit-core.ts`: the timeline's edit operations as plain functions on a document draft. Each one keeps every
//! layer's cels sorted and non-overlapping and says what it did through its return value. Nothing here knows about the store,
//! locking or labels: [`super::ops`] wraps these with undo labels and the friendly refusals.
//!
//! Frames are 0-based in the data. Ids come from `uid` in the order the TypeScript asks for them, so a counter makes the same ones.

use serde_json::{json, Value};

use super::*;
use fl_format::patch::Seg;
use crate::doc::{cel_at, find_layer, new_drawing_for, new_pixel_layer, new_vector_layer, uid};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::jv::{f, has, list, s, s_or_empty};
use crate::path;
use fl_geom::js::round;

/// What to do when a cel lands on top of others: shove them later (push) or cut them back (trim).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    Push,
    Trim,
}

// ---------------------------------------------------------------- the draft's layers, read and written whole

/// A copy of layer `i` to work on; [`put_layer`] writes it back.
fn take_layer(d: &Draft, i: usize) -> Value {
    d.doc()["layers"][i].clone()
}

fn put_layer(d: &mut Draft, i: usize, layer: Value) {
    if let Some(slot) = d.at(&layer_path(i)) {
        *slot = layer;
    }
}

/// JavaScript's `Math.round`.
pub fn jround(x: f64) -> f64 {
    round(x)
}

// ---------------------------------------------------------------- length and holds

/// `ensureLength`: makes sure the document is at least `frames` long.
pub fn ensure_length(d: &mut Draft, frames: f64) {
    let was = doc_length(d);
    if frames <= was {
        return;
    }
    d.put_key(&[], "length", Some(crate::jv::num(MAX_LENGTH.min(frames))));
    follow_end(d, was);
}

fn ensure_fits(d: &mut Draft, layer_id: &str) {
    let last = find_layer(d.doc(), Some(layer_id)).and_then(|l| cels_of(l).last().map(end_of));
    if let Some(e) = last {
        ensure_length(d, e);
    }
}

/// `followEnd`: after the animation length changes, automatic holds that reached the old end reach the new one.
pub fn follow_end(d: &mut Draft, old_length: f64) {
    let len = doc_length(d);
    let n = crate::doc::layers(d.doc()).len();
    for i in 0..n {
        let layer = &d.doc()["layers"][i];
        let cels = cels_of(layer);
        let Some(last) = cels.last() else { continue };
        if flag(last, "autoHold") && end_of(last) >= old_length && len > start_of(last) {
            let (at, to) = (cels.len() - 1, len - start_of(last));
            d.put_key(&path!["layers", i, "cels", at], "length", Some(crate::jv::num(to)));
        }
    }
}

/// `resolve`: puts `placed` (already in `cels`, at index `placed`) where it says it is and moves the others out of its way.
/// Cels that start before it get their tail cut. Cels from it onwards are pushed later, or trimmed (and removed if nothing is left).
pub fn resolve(cels: &mut Vec<Value>, placed: usize, clash: Clash) {
    let mut tagged: Vec<(Value, bool)> = std::mem::take(cels).into_iter().enumerate().map(|(i, c)| (c, i == placed)).collect();
    tagged.sort_by(|(a, ap), (b, bp)| {
        start_of(a).partial_cmp(&start_of(b)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| if *ap { std::cmp::Ordering::Less } else if *bp { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal })
    });
    let at = tagged.iter().position(|(_, p)| *p).unwrap_or(0);
    let mut list: Vec<Value> = tagged.into_iter().map(|(c, _)| c).collect();
    let placed_start = start_of(&list[at]);
    for c in list.iter_mut().take(at) {
        if end_of(c) > placed_start {
            set_num(c, "length", placed_start - start_of(c));
        }
    }
    let mut cursor = end_of(&list[at]);
    let mut keep: Vec<Value> = list[..=at].to_vec();
    for mut c in list.drain(at + 1..) {
        if start_of(&c) >= cursor {
            cursor = end_of(&c);
        } else if clash == Clash::Push {
            set_num(&mut c, "start", cursor);
            cursor = end_of(&c);
        } else {
            let cut = cursor - start_of(&c);
            if cut >= length_of(&c) {
                continue;
            }
            let (l, st) = (length_of(&c) - cut, cursor);
            set_num(&mut c, "start", st);
            set_num(&mut c, "length", l);
            cursor = end_of(&c);
        }
        keep.push(c);
    }
    *cels = keep;
}

/// `shiftFrom`.
fn shift_from(cels: &mut [Value], from_start: f64, by: f64) {
    for c in cels.iter_mut() {
        if start_of(c) >= from_start {
            let s = start_of(c) + by;
            set_num(c, "start", s);
        }
    }
}

fn next_key_start(cels: &[Value], frame: f64) -> Option<f64> {
    cels.iter().find(|c| start_of(c) > frame).map(start_of)
}

/// `newKeySpan`: makes room for a new key on the empty `frame` and says how long it should be (and whether it holds on its
/// own). Holding until the next drawing: an automatic hold before it stretches to meet it, and the new key reaches the next key
/// or the end of the animation. Otherwise it is the old rule: until the next key, or one frame.
pub fn new_key_span(doc_len: f64, layer: &mut Value, frame: f64, hold: bool) -> (f64, bool) {
    let next = next_key_start(cels_of(layer), frame);
    if !hold {
        return (next.map_or(1.0, |n| n - frame), false);
    }
    let cels = cels_mut(layer);
    if let Some(prev) = cels.iter_mut().rev().find(|c| start_of(c) < frame) {
        if flag(prev, "autoHold") && end_of(prev) < frame {
            let l = frame - start_of(prev);
            set_num(prev, "length", l);
        }
    }
    (next.map_or(1f64.max(doc_len - frame), |n| n - frame), true)
}

/// `autoHeldAt`: the index of the automatic hold `frame` is a later frame of (where drawing starts a new key), if any.
pub fn auto_held_at(layer: &Value, frame: f64) -> Option<usize> {
    let i = cel_at(layer, frame)?;
    let c = &cels_of(layer)[i];
    (flag(c, "autoHold") && !has(c, "tween") && start_of(c) < frame).then_some(i)
}

/// `splitAutoHold`: cuts the automatic hold at `frame`: the earlier part keeps its drawing, and a new key with `drawing_id`
/// takes the rest (still held automatically). Returns the new cel.
pub fn split_auto_hold(layer: &mut Value, cel: usize, frame: f64, drawing_id: &str) -> Value {
    let (start, e) = (start_of(&cels_of(layer)[cel]), end_of(&cels_of(layer)[cel]));
    let c = json!({"id": uid("c"), "start": crate::jv::num(frame), "length": crate::jv::num(e - frame), "drawingId": drawing_id, "autoHold": true});
    let cels = cels_mut(layer);
    set_num(&mut cels[cel], "length", frame - start);
    cels.push(c.clone());
    sort_cels(cels);
    c
}

// ---------------------------------------------------------------- keys

/// `newBlankKey`: a new, empty drawing at `frame`. On a held frame it cuts the hold in two (the later part gets the new
/// drawing). On the first frame of a key it swaps in an empty drawing. On an empty frame it makes a new key that holds until the
/// next key (or for one frame). With `copy` the new drawing starts as a copy of the one it replaces. Returns the new cel's id.
pub fn new_blank_key(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64, mut copy: bool) -> Option<String> {
    let li = layer_index(d.doc(), layer_id)?;
    if frame < 0.0 {
        return None;
    }
    let mut layer = take_layer(d, li);
    // A blank camera key would jump back to the plain view; carry on from where it was instead.
    if s(&layer, "kind") == Some("camera") {
        copy = true;
    }
    let doc_len = doc_length(d);
    let mut made: Vec<Value> = Vec::new();
    let cel = cel_at(&layer, frame);
    let mut make = |d: &Draft, layer: &Value, src: Option<&Value>, cx: &mut Cx| -> String {
        let nd = match src {
            Some(src) if copy => clone_drawing(src, &mut cx.copies),
            _ => new_drawing_for(d.doc(), layer, &mut cx.copies),
        };
        let id = id_of(&nd).to_string();
        made.push(nd);
        id
    };
    let id: String;
    match cel {
        None => {
            let (length, auto) = new_key_span(doc_len, &mut layer, frame, cx.hold_until_next);
            let did = make(d, &layer, None, cx);
            let mut c = json!({"id": uid("c"), "start": crate::jv::num(frame), "drawingId": did, "length": crate::jv::num(length)});
            if auto {
                set_val(&mut c, "autoHold", Value::Bool(true));
            }
            id = id_of(&c).to_string();
            let cels = cels_mut(&mut layer);
            cels.push(c);
            sort_cels(cels);
        }
        Some(ci) if start_of(&cels_of(&layer)[ci]) == frame => {
            let src_id = s_or_empty(&cels_of(&layer)[ci], "drawingId").to_string();
            let src = fl_format::packed::drawing_cloned(d.doc(), &src_id);
            let did = make(d, &layer, src.as_ref(), cx);
            let cel = &mut cels_mut(&mut layer)[ci];
            set_val(cel, "drawingId", Value::String(did));
            // A fresh blank drawing starts where it was drawn; a copy stays where it was moved to (see core/offset.ts).
            if !copy {
                del(cel, "offset");
            }
            id = id_of(cel).to_string();
        }
        Some(ci) => {
            let (old_end, src_id, auto, offset) = {
                let c = &cels_of(&layer)[ci];
                (end_of(c), s_or_empty(c, "drawingId").to_string(), flag(c, "autoHold"), c.get("offset").cloned())
            };
            let src = fl_format::packed::drawing_cloned(d.doc(), &src_id);
            let did = make(d, &layer, src.as_ref(), cx);
            let first_start = start_of(&cels_of(&layer)[ci]);
            set_num(&mut cels_mut(&mut layer)[ci], "length", frame - first_start);
            let mut c = json!({"id": uid("c"), "start": crate::jv::num(frame), "length": crate::jv::num(old_end - frame), "drawingId": did});
            if auto {
                set_val(&mut c, "autoHold", Value::Bool(true));
            }
            if let (true, Some(o)) = (copy, offset.filter(|o| !o.is_null())) {
                set_val(&mut c, "offset", o);
            }
            // A copy carries on from where the hold had got to, so its emitters don't start again.
            if let Some(r) = copy.then(|| crate::pose::run_at_cut(&cels_of(&layer)[ci], frame, src.as_ref())).flatten() {
                set_val(&mut c, "runFrom", r);
            }
            id = id_of(&c).to_string();
            let cels = cels_mut(&mut layer);
            cels.push(c);
            sort_cels(cels);
        }
    }
    put_layer(d, li, layer);
    for nd in made {
        add_drawing(d, nd);
    }
    ensure_fits(d, layer_id);
    prune_drawings(d);
    Some(id)
}

/// `duplicateKey`: copies the drawing at `frame` to the next frame. If the next frame is still part of the same hold the hold
/// is split. If it is empty the copy gets one frame. If another key is there the later keys shift right to make room. Returns
/// the new cel's id, or None when there is no drawing at `frame`.
pub fn duplicate_key(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64) -> Option<String> {
    let li = layer_index(d.doc(), layer_id)?;
    let mut layer = take_layer(d, li);
    let ci = cel_at(&layer, frame)?;
    let target = frame + 1.0;
    let src_id = s_or_empty(&cels_of(&layer)[ci], "drawingId").to_string();
    let src = fl_format::packed::drawing_cloned(d.doc(), &src_id)?;
    let copy = clone_drawing(&src, &mut cx.copies);
    let copy_id = id_of(&copy).to_string();
    let (cel_end, auto, offset) = {
        let c = &cels_of(&layer)[ci];
        (end_of(c), flag(c, "autoHold"), c.get("offset").cloned().filter(|o| !o.is_null()))
    };
    let mut c;
    if target < cel_end {
        c = json!({"id": uid("c"), "start": crate::jv::num(target), "length": crate::jv::num(cel_end - target), "drawingId": copy_id});
        if auto {
            set_val(&mut c, "autoHold", Value::Bool(true));
        }
        if let Some(o) = offset {
            set_val(&mut c, "offset", o);
        }
        let st = start_of(&cels_of(&layer)[ci]);
        set_num(&mut cels_mut(&mut layer)[ci], "length", target - st);
    } else {
        if cel_at(&layer, target).is_some() {
            shift_from(cels_mut(&mut layer), target, 1.0);
        }
        c = json!({"id": uid("c"), "start": crate::jv::num(target), "length": 1, "drawingId": copy_id});
        if let Some(o) = offset {
            set_val(&mut c, "offset", o);
        }
    }
    let id = id_of(&c).to_string();
    let cels = cels_mut(&mut layer);
    cels.push(c);
    sort_cels(cels);
    put_layer(d, li, layer);
    add_drawing(d, copy);
    ensure_fits(d, layer_id);
    Some(id)
}

/// `copyEarlierKey`: on an empty frame, brings the last drawing before it forward: a copy lands on `frame`, holding until the
/// next key (or for one frame). Returns the new cel's id, or None when the frame isn't empty or there is nothing earlier to copy.
pub fn copy_earlier_key(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64) -> Option<String> {
    let li = layer_index(d.doc(), layer_id)?;
    let mut layer = take_layer(d, li);
    if frame < 0.0 || cel_at(&layer, frame).is_some() {
        return None;
    }
    let before = cels_of(&layer).iter().rev().find(|c| end_of(c) <= frame)?.clone();
    let src = fl_format::packed::drawing_cloned(d.doc(), s_or_empty(&before, "drawingId"))?;
    let copy = clone_drawing(&src, &mut cx.copies);
    let copy_id = id_of(&copy).to_string();
    let mut c = json!({"id": uid("c"), "start": crate::jv::num(frame), "drawingId": copy_id});
    let (length, auto) = new_key_span(doc_length(d), &mut layer, frame, cx.hold_until_next);
    set_num(&mut c, "length", length);
    if auto {
        set_val(&mut c, "autoHold", Value::Bool(true));
    }
    let id = id_of(&c).to_string();
    let cels = cels_mut(&mut layer);
    cels.push(c);
    sort_cels(cels);
    put_layer(d, li, layer);
    add_drawing(d, copy);
    ensure_fits(d, layer_id);
    Some(id)
}

/// `clearKey`: wipes the drawing at `frame` (the key stays, with the same hold, but the drawing is empty).
pub fn clear_key(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64) -> bool {
    let Some(li) = layer_index(d.doc(), layer_id) else { return false };
    let mut layer = take_layer(d, li);
    let Some(ci) = cel_at(&layer, frame) else { return false };
    let nd = new_drawing_for(d.doc(), &layer, &mut cx.copies);
    set_val(&mut cels_mut(&mut layer)[ci], "drawingId", Value::String(id_of(&nd).to_string()));
    put_layer(d, li, layer);
    add_drawing(d, nd);
    prune_drawings(d);
    true
}

/// `makeOwnDrawing`: gives the drawing at `frame` a copy of its own, so changing it no longer changes the other places that
/// show it. Returns the copy's id, or None with no drawing there.
pub fn make_own_drawing(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64) -> Option<String> {
    let li = layer_index(d.doc(), layer_id)?;
    let mut layer = take_layer(d, li);
    let ci = cel_at(&layer, frame)?;
    let src = fl_format::packed::drawing_cloned(d.doc(), s_or_empty(&cels_of(&layer)[ci], "drawingId"))?;
    let copy = clone_drawing(&src, &mut cx.copies);
    let id = id_of(&copy).to_string();
    set_val(&mut cels_mut(&mut layer)[ci], "drawingId", Value::String(id.clone()));
    put_layer(d, li, layer);
    add_drawing(d, copy);
    Some(id)
}

/// `deleteKey`: takes the key (and its whole hold) away, leaving empty frames.
pub fn delete_key(d: &mut Draft, layer_id: &str, frame: f64) -> bool {
    let Some(li) = layer_index(d.doc(), layer_id) else { return false };
    let mut layer = take_layer(d, li);
    let Some(ci) = cel_at(&layer, frame) else { return false };
    let cels = cels_mut(&mut layer);
    let gone = cels.remove(ci);
    // An automatic hold right before it carries on over the frames it leaves.
    if let Some(prev) = cels.iter_mut().find(|c| end_of(c) == start_of(&gone)) {
        if flag(prev, "autoHold") {
            let l = length_of(prev) + length_of(&gone);
            set_num(prev, "length", l);
        }
    }
    put_layer(d, li, layer);
    prune_drawings(d);
    true
}

/// `insertFrame`: holds the drawing at `frame` one frame longer and shifts everything after it on this layer right. On an empty
/// frame it adds an empty frame instead. False if `frame` is before the start.
pub fn insert_frame(d: &mut Draft, layer_id: &str, frame: f64) -> bool {
    let Some(li) = layer_index(d.doc(), layer_id) else { return false };
    if frame < 0.0 {
        return false;
    }
    let mut layer = take_layer(d, li);
    match cel_at(&layer, frame) {
        Some(ci) => {
            let e = end_of(&cels_of(&layer)[ci]);
            let cels = cels_mut(&mut layer);
            shift_from(cels, e, 1.0);
            let l = length_of(&cels[ci]) + 1.0;
            set_num(&mut cels[ci], "length", l);
            del(&mut cels[ci], "autoHold");
        }
        None => shift_from(cels_mut(&mut layer), frame, 1.0),
    }
    put_layer(d, li, layer);
    ensure_fits(d, layer_id);
    true
}

/// `removeFrame`: takes one frame out: a held drawing gets one frame shorter (a one-frame key goes away) and everything after it
/// shifts left. On an empty frame the empty frame closes up. False when there is nothing to take out.
pub fn remove_frame(d: &mut Draft, layer_id: &str, frame: f64) -> bool {
    let Some(li) = layer_index(d.doc(), layer_id) else { return false };
    if frame < 0.0 {
        return false;
    }
    let mut layer = take_layer(d, li);
    if let Some(ci) = cel_at(&layer, frame) {
        let was_end = end_of(&cels_of(&layer)[ci]);
        let cels = cels_mut(&mut layer);
        del(&mut cels[ci], "autoHold");
        if length_of(&cels[ci]) > 1.0 {
            let l = length_of(&cels[ci]) - 1.0;
            set_num(&mut cels[ci], "length", l);
        } else {
            cels.remove(ci);
        }
        shift_from(cels, was_end, -1.0);
        put_layer(d, li, layer);
        prune_drawings(d);
        return true;
    }
    if !cels_of(&layer).iter().any(|c| start_of(c) > frame) {
        return false;
    }
    shift_from(cels_mut(&mut layer), frame + 1.0, -1.0);
    put_layer(d, li, layer);
    true
}

/// `setExposure`: sets how long the drawing at `frame` is held (1 = on ones, 2 = on twos...).
pub fn set_exposure(d: &mut Draft, layer_id: &str, frame: f64, frames: f64, clash: Clash) -> bool {
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    let Some(ci) = cel_at(l, frame) else { return false };
    let cel_id = id_of(&cels_of(l)[ci]).to_string();
    resize_cel(d, layer_id, &cel_id, frames, clash)
}

/// `resizeCel`: changes the length of a cel (dragging its end). False if nothing changed.
pub fn resize_cel(d: &mut Draft, layer_id: &str, cel_id: &str, length: f64, clash: Clash) -> bool {
    let Some(li) = layer_index(d.doc(), layer_id) else { return false };
    let mut layer = take_layer(d, li);
    let Some(ci) = cels_of(&layer).iter().position(|c| id_of(c) == cel_id) else { return false };
    let n = 1f64.max(jround(length));
    if length_of(&cels_of(&layer)[ci]) == n {
        return false;
    }
    let cels = cels_mut(&mut layer);
    set_num(&mut cels[ci], "length", n);
    del(&mut cels[ci], "autoHold");
    resolve(cels, ci, clash);
    put_layer(d, li, layer);
    ensure_fits(d, layer_id);
    true
}

/// `moveCel`: moves a cel so it starts at `start`, optionally onto another layer. False if nothing changed.
pub fn move_cel(d: &mut Draft, layer_id: &str, cel_id: &str, start: f64, clash: Clash, to_layer_id: Option<&str>) -> bool {
    let to_id = to_layer_id.unwrap_or(layer_id);
    let (Some(fi), Some(ti)) = (layer_index(d.doc(), layer_id), layer_index(d.doc(), to_id)) else { return false };
    let from = take_layer(d, fi);
    let Some(ci) = cels_of(&from).iter().position(|c| id_of(c) == cel_id) else { return false };
    let at = 0f64.max(jround(start));
    if fi == ti && start_of(&cels_of(&from)[ci]) == at {
        return false;
    }
    if s(&from, "kind") != s(&d.doc()["layers"][ti], "kind") {
        return false;
    }
    if fi == ti {
        let mut layer = from;
        let cels = cels_mut(&mut layer);
        set_num(&mut cels[ci], "start", at);
        resolve(cels, ci, clash);
        put_layer(d, fi, layer);
    } else {
        let mut from = from;
        let mut cel = cels_mut(&mut from).remove(ci);
        set_num(&mut cel, "start", at);
        let mut to = take_layer(d, ti);
        let cels = cels_mut(&mut to);
        cels.push(cel);
        let placed = cels.len() - 1;
        resolve(cels, placed, clash);
        put_layer(d, fi, from);
        put_layer(d, ti, to);
    }
    ensure_fits(d, to_id);
    true
}

// ---------------------------------------------------------------- layers

fn unique_layer_name(doc: &Value, base: &str) -> String {
    let names: std::collections::HashSet<&str> = crate::doc::layers(doc).iter().map(|l| s_or_empty(l, "name")).collect();
    let mut n = crate::doc::layers(doc).len() + 1;
    loop {
        let name = format!("{base} {n}");
        if !names.contains(name.as_str()) {
            return name;
        }
        n += 1;
    }
}

/// `slotAbove`: the index a new layer goes at: just above `above_id`, or on top.
fn slot_above(doc: &Value, above_id: Option<&str>) -> usize {
    let layers = crate::doc::layers(doc);
    match above_id.filter(|s| !s.is_empty()).and_then(|id| layers.iter().position(|l| id_of(l) == id)) {
        Some(i) => i + 1,
        None => layers.len(),
    }
}

fn insert_layer_at(d: &mut Draft, at: usize, layer: Value) {
    if let Some(Value::Array(a)) = d.at(&path!["layers"]) {
        a.insert(at, layer);
    }
}

/// `addVectorLayer`.
pub fn add_vector_layer(d: &mut Draft, cx: &Cx, above_id: Option<&str>, name: Option<&str>) -> String {
    let name = name.map(str::to_string).unwrap_or_else(|| unique_layer_name(d.doc(), "Layer"));
    let mut l = new_vector_layer(&name);
    // Preferences > Behaviour can make new vector layers merge shapes.
    if cx.new_layers_merge {
        set_val(&mut l, "drawMode", Value::String("merge".into()));
    }
    let id = id_of(&l).to_string();
    let at = slot_above(d.doc(), above_id);
    insert_layer_at(d, at, l);
    id
}

/// `defaultPixelSize`: the pixel size a new pixel layer starts with: the one the active (or top) pixel layer uses, else 8.
pub fn default_pixel_size(doc: &Value, above_id: Option<&str>) -> f64 {
    if let Some(active) = find_layer(doc, above_id) {
        if s(active, "kind") == Some("pixel") {
            return f(active, "pixelSize");
        }
    }
    for l in crate::doc::layers(doc).iter().rev() {
        if s(l, "kind") == Some("pixel") {
            return f(l, "pixelSize");
        }
    }
    8.0
}

/// `addPixelLayer`.
pub fn add_pixel_layer(d: &mut Draft, above_id: Option<&str>, name: Option<&str>, pixel_size: Option<f64>) -> String {
    let name = name.map(str::to_string).unwrap_or_else(|| unique_layer_name(d.doc(), "Layer"));
    let size = pixel_size.unwrap_or_else(|| default_pixel_size(d.doc(), above_id));
    let l = new_pixel_layer(&name, size);
    let id = id_of(&l).to_string();
    let at = slot_above(d.doc(), above_id);
    insert_layer_at(d, at, l);
    id
}

/// True when the boards share one layer stack and the stack on show is the document's (not a symbol's).
fn shared_boards(doc: &Value) -> bool {
    has(doc, "sharedLayers") && list(doc, "editing").is_empty() && !list(doc, "artboards").is_empty()
}

/// `deleteLayer`: deletes a layer and its drawings. Refuses to delete the last one. Returns the layer that should be active next.
pub fn delete_layer(d: &mut Draft, layer_id: &str) -> Option<String> {
    let layers = crate::doc::layers(d.doc());
    let i = layers.iter().position(|l| id_of(l) == layer_id)?;
    if layers.len() <= 1 {
        return None;
    }
    // Its other half, if it had one, is a layer on its own again.
    if layers[i].get("pair").is_some_and(|p| crate::jv::truthy(Some(p))) {
        pairs_edit::unlink_pair(d, layer_id);
    }
    if let Some(Value::Array(a)) = d.at(&path!["layers"]) {
        a.remove(i);
    }
    // One stack for every board: the layer goes from all of them, with what they drew on it.
    if shared_boards(d.doc()) {
        let n = list(d.doc(), "artboards").len();
        for b in 0..n {
            if d.doc()["artboards"][b].get("content").and_then(|c| c.get("cels")).and_then(|c| c.get(layer_id)).is_some() {
                d.put_key(&path!["artboards", b, "content", "cels"], layer_id, None);
            }
        }
    }
    prune_drawings(d);
    let layers = crate::doc::layers(d.doc());
    Some(id_of(&layers[i.min(layers.len() - 1)]).to_string())
}

/// `duplicateLayer`: a full copy of a layer (its drawings are copied too), placed just above it. A layer that is half of a pair
/// is copied with its other half, and the two copies are a pair. Returns the copy of `layer_id`.
pub fn duplicate_layer(d: &mut Draft, cx: &mut Cx, layer_id: &str) -> Option<String> {
    let layers = crate::doc::layers(d.doc());
    let me = layers.iter().find(|l| id_of(l) == layer_id);
    let other = me.and_then(|l| pairs_edit::half_together(layers, l)).map(|o| id_of(o).to_string());
    let Some(other) = other else { return copy_layer(d, cx, layer_id) };
    // Copy the lower one first, so each copy lands just above its own original and the two stay side by side.
    let (top, bottom) = {
        let layers = crate::doc::layers(d.doc());
        let a = layers.iter().find(|l| id_of(l) == layer_id)?;
        let b = layers.iter().find(|l| id_of(l) == other)?;
        let (t, bt) = pairs_edit::top_and_bottom(layers, a, b);
        (id_of(t).to_string(), id_of(bt).to_string())
    };
    let low = copy_layer(d, cx, &bottom)?;
    let high = copy_layer(d, cx, &top)?;
    pairs_edit::link_pair(d, &low, &high);
    // The copy of the lower half sits just above it; the copy of the upper half just above the upper one: gather them.
    pairs_edit::gather_half(d, &high, &low, pairs_edit::Side::Below);
    Some(if layer_id == top { high } else { low })
}

fn copy_layer(d: &mut Draft, cx: &mut Cx, layer_id: &str) -> Option<String> {
    let i = layer_index(d.doc(), layer_id)?;
    let src = take_layer(d, i);
    let mut copy = src.clone();
    let new_id = uid("l");
    set_val(&mut copy, "id", Value::String(new_id.clone()));
    set_val(&mut copy, "name", Value::String(format!("{} copy", s_or_empty(&src, "name"))));
    // A copy is not half of the original's pair.
    del(&mut copy, "pair");
    let mut made_ids: Vec<(String, String)> = Vec::new();
    let mut made: Vec<Value> = Vec::new();
    for c in cels_mut(&mut copy).iter_mut() {
        set_val(c, "id", Value::String(uid("c")));
        let from = s_or_empty(c, "drawingId").to_string();
        let to = match made_ids.iter().find(|(a, _)| *a == from) {
            Some((_, b)) => b.clone(),
            None => {
                let Some(src_d) = fl_format::packed::drawing_cloned(d.doc(), &from) else { continue };
                let nd = clone_drawing(&src_d, &mut cx.copies);
                let id = id_of(&nd).to_string();
                made.push(nd);
                made_ids.push((from.clone(), id.clone()));
                id
            }
        };
        set_val(c, "drawingId", Value::String(to));
    }
    insert_layer_at(d, i + 1, copy);
    for nd in made {
        add_drawing(d, nd);
    }
    // One stack for every board: each board gets its own copy of what it drew on the layer, drawings copied too.
    if shared_boards(d.doc()) {
        let n = list(d.doc(), "artboards").len();
        for b in 0..n {
            let cels = d.doc()["artboards"][b].get("content").and_then(|c| c.get("cels")).and_then(|c| c.get(layer_id)).and_then(Value::as_array).cloned().unwrap_or_default();
            if cels.is_empty() {
                continue;
            }
            let mut mine: Vec<(String, String)> = Vec::new();
            let mut out: Vec<Value> = Vec::new();
            for c in cels {
                let from = s_or_empty(&c, "drawingId").to_string();
                let mut to = mine.iter().find(|(a, _)| *a == from).map(|(_, b)| b.clone());
                if to.is_none() {
                    if let Some(src_d) = fl_format::packed::drawing_cloned(d.doc(), &from) {
                        let nd = clone_drawing(&src_d, &mut cx.copies);
                        let id = id_of(&nd).to_string();
                        add_drawing(d, nd);
                        mine.push((from.clone(), id.clone()));
                        to = Some(id);
                    }
                }
                let mut c2 = c.clone();
                set_val(&mut c2, "id", Value::String(uid("c")));
                set_val(&mut c2, "drawingId", Value::String(to.unwrap_or(from)));
                out.push(c2);
            }
            d.put_key(&path!["artboards", b, "content", "cels"], &new_id, Some(Value::Array(out)));
        }
    }
    Some(new_id)
}

/// `renameLayer`.
/// Why a layer can't go to another artboard right now, in words for a toast, or None when it can. `moving` is a move (the layer
/// leaves this artboard) rather than a copy.
pub fn why_not_to_artboard(doc: &Value, layer_id: &str, board: &str, moving: bool) -> Option<&'static str> {
    if !list(doc, "editing").is_empty() {
        return Some("Go back out of the symbol first: its layers belong to it.");
    }
    if has(doc, "sharedLayers") {
        return Some("Every artboard shares one stack of layers here, so this layer is on all of them already.");
    }
    let layers = crate::doc::layers(doc);
    let Some(me) = layers.iter().find(|l| id_of(l) == layer_id) else { return Some("Pick a layer first.") };
    let boards = list(doc, "artboards");
    let open = crate::boards::active_id(doc);
    if board == open {
        return Some("That's the artboard this layer is on already.");
    }
    let Some(target) = boards.iter().find(|a| s_or_empty(a, "id") == board) else { return Some("That artboard isn't there any more.") };
    if has(target, "variationOf") {
        return Some("That artboard is a variation: it follows its original. Send the layer to the original instead.");
    }
    if moving {
        if boards.iter().find(|a| s_or_empty(a, "id") == open).is_some_and(|a| has(a, "variationOf")) {
            return Some("This artboard is a variation, so its layers come from the original. Copy the layer instead.");
        }
        let going = 1 + usize::from(crate::settle::pairs::pair_of(layers, me).is_some());
        if layers.len() <= going {
            return Some("An artboard needs at least one layer, so this one has to stay. Copy it instead.");
        }
    }
    None
}

/// Copies a layer (and the other half of its pair, if it has one) onto the top of another artboard's stack, with its own copies of
/// the drawings, so the two never change together. With `moving` the original then leaves this artboard. Things that point at
/// this artboard's other layers (its folder, clipping to the layer below, a bone it hangs from) are left behind. Returns the new
/// layer ids, bottom first, or None when [`why_not_to_artboard`] says no.
pub fn layer_to_artboard(d: &mut Draft, cx: &mut Cx, layer_id: &str, board: &str, moving: bool) -> Option<Vec<String>> {
    if why_not_to_artboard(d.doc(), layer_id, board, moving).is_some() {
        return None;
    }
    let layers = crate::doc::layers(d.doc());
    let me = layers.iter().find(|l| id_of(l) == layer_id)?;
    let other = crate::settle::pairs::pair_of(layers, me).map(|o| id_of(o).to_string());
    // Bottom first, as the stack is stored.
    let going: Vec<Value> = layers.iter().filter(|l| id_of(l) == layer_id || other.as_deref() == Some(id_of(l))).cloned().collect();
    let b = list(d.doc(), "artboards").iter().position(|a| s_or_empty(a, "id") == board)?;
    let mut new_ids: Vec<(String, String)> = going.iter().map(|l| (id_of(l).to_string(), uid("l"))).collect();
    let mut made_ids: Vec<(String, String)> = Vec::new();
    let mut copies: Vec<Value> = Vec::new();
    for src in &going {
        let mut copy = src.clone();
        let old = id_of(src).to_string();
        let nid = new_ids.iter().find(|(a, _)| *a == old).map(|(_, b)| b.clone())?;
        set_val(&mut copy, "id", Value::String(nid));
        for k in ["folder", "clipToBelow", "bind"] {
            del(&mut copy, k);
        }
        if let Some(p) = s(src, "pair").map(str::to_string) {
            match new_ids.iter().find(|(a, _)| *a == p) {
                Some((_, np)) => set_val(&mut copy, "pair", Value::String(np.clone())),
                None => del(&mut copy, "pair"),
            }
        }
        for c in cels_mut(&mut copy).iter_mut() {
            set_val(c, "id", Value::String(uid("c")));
            let from = s_or_empty(c, "drawingId").to_string();
            let to = match made_ids.iter().find(|(a, _)| *a == from) {
                Some((_, b)) => b.clone(),
                None => {
                    let Some(src_d) = fl_format::packed::drawing_cloned(d.doc(), &from) else { continue };
                    let nd = clone_drawing(&src_d, &mut cx.copies);
                    let id = id_of(&nd).to_string();
                    add_drawing(d, nd);
                    made_ids.push((from.clone(), id.clone()));
                    id
                }
            };
            set_val(c, "drawingId", Value::String(to));
        }
        copies.push(copy);
    }
    for copy in copies {
        d.append(&path!["artboards", b, "content", "layers"], copy);
    }
    if moving {
        for l in &going {
            let id = id_of(l).to_string();
            if crate::doc::layers(d.doc()).iter().any(|x| id_of(x) == id) {
                delete_layer(d, &id);
            }
        }
    }
    Some(new_ids.drain(..).map(|(_, n)| n).collect())
}

pub fn rename_layer(d: &mut Draft, layer_id: &str, name: &str) -> bool {
    let n = trim_js(name);
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    if n.is_empty() || s(l, "name") == Some(n.as_str()) {
        return false;
    }
    with_layer(d, layer_id, |l| set_val(l, "name", Value::String(n)));
    true
}

/// `reorderLayer`: moves a layer to array index `to` (bottom first).
pub fn reorder_layer(d: &mut Draft, layer_id: &str, to: f64) -> bool {
    let layers = crate::doc::layers(d.doc());
    let Some(from) = layers.iter().position(|l| id_of(l) == layer_id) else { return false };
    let dest = 0f64.max(((layers.len() - 1) as f64).min(jround(to))) as usize;
    if from == dest {
        return false;
    }
    let other = pairs_edit::half_together(layers, &layers[from]).map(|o| (id_of(o).to_string(), layers.iter().position(|l| id_of(l) == id_of(o)).is_some_and(|j| j < from)));
    if let Some(Value::Array(a)) = d.at(&path!["layers"]) {
        let l = a.remove(from);
        a.insert(dest, l);
    }
    // A pair moves as one: its other half comes along.
    if let Some((oid, below)) = other {
        pairs_edit::gather_half(d, layer_id, &oid, if below { pairs_edit::Side::Below } else { pairs_edit::Side::Above });
    }
    // Layer folders stay in one piece.
    effects_edit::tidy_folders(d, Some(layer_id));
    true
}

/// `stepLayer`: one step towards the top (`up`) or the bottom of the picture. Steps into and out of layer folders on the way.
pub fn step_layer(d: &mut Draft, layer_id: &str, up: bool) -> bool {
    let layers = crate::doc::layers(d.doc());
    let Some(layer) = layers.iter().find(|l| id_of(l) == layer_id) else { return false };
    let Some(other) = pairs_edit::half_together(layers, layer) else {
        return effects_edit::step_layer_through_folders(d, layer_id, up);
    };
    // A pair steps as one: the half at the front edge of the move leads, and the other follows it.
    let (top, bottom) = pairs_edit::top_and_bottom(layers, layer, other);
    let (lead, rest) = if up { (id_of(top).to_string(), id_of(bottom).to_string()) } else { (id_of(bottom).to_string(), id_of(top).to_string()) };
    if !effects_edit::step_layer_through_folders(d, &lead, up) {
        return false;
    }
    pairs_edit::gather_half(d, &lead, &rest, if up { pairs_edit::Side::Below } else { pairs_edit::Side::Above });
    effects_edit::tidy_folders(d, Some(&lead));
    true
}

/// `setLayerVisible`.
pub fn set_layer_visible(d: &mut Draft, layer_id: &str, visible: bool) -> bool {
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    if has(l, "visible") == visible {
        return false;
    }
    with_layer(d, layer_id, |l| set_val(l, "visible", Value::Bool(visible)));
    true
}

/// `setLayerLocked`.
pub fn set_layer_locked(d: &mut Draft, layer_id: &str, locked: bool) -> bool {
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    if has(l, "locked") == locked {
        return false;
    }
    with_layer(d, layer_id, |l| set_val(l, "locked", Value::Bool(locked)));
    true
}

/// `setLayerOnion`: whether a layer shows in the onion skin (missing counts as on).
pub fn set_layer_onion(d: &mut Draft, layer_id: &str, onion: bool) -> bool {
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    if (l.get("onion") != Some(&Value::Bool(false))) == onion {
        return false;
    }
    with_layer(d, layer_id, |l| if onion { del(l, "onion") } else { set_val(l, "onion", Value::Bool(false)) });
    true
}

/// `setLayerReference`: a reference layer shows while drawing and is left out of exports (missing counts as off).
pub fn set_layer_reference(d: &mut Draft, layer_id: &str, reference: bool) -> bool {
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    if (l.get("reference") == Some(&Value::Bool(true))) == reference {
        return false;
    }
    with_layer(d, layer_id, |l| if reference { set_val(l, "reference", Value::Bool(true)) } else { del(l, "reference") });
    true
}

/// `setLayerOpacity`.
pub fn set_layer_opacity(d: &mut Draft, layer_id: &str, opacity: f64) -> bool {
    let Some(l) = find_layer(d.doc(), Some(layer_id)) else { return false };
    let o = 0f64.max(1f64.min(opacity));
    if opacity.is_nan() || l.get("opacity").and_then(Value::as_f64) == Some(o) {
        return false;
    }
    with_layer(d, layer_id, |l| set_num(l, "opacity", o));
    true
}

// ---------------------------------------------------------------- document, clips, markers

/// `setFps`.
pub fn set_fps(d: &mut Draft, fps: f64) -> bool {
    let n = 1f64.max(MAX_FPS.min(jround(fps)));
    if n.is_nan() || f(d.doc(), "fps") == n {
        return false;
    }
    d.put_key(&[], "fps", Some(crate::jv::num(n)));
    true
}

/// `setDocLength`.
pub fn set_doc_length(d: &mut Draft, length: f64) -> bool {
    let n = 1f64.max(MAX_LENGTH.min(jround(length)));
    if n.is_nan() || doc_length(d) == n {
        return false;
    }
    let was = doc_length(d);
    d.put_key(&[], "length", Some(crate::jv::num(n)));
    follow_end(d, was);
    true
}

fn clamp_frame(d: &Draft, x: f64) -> f64 {
    0f64.max((doc_length(d) - 1.0).min(jround(x)))
}

fn push_to(d: &mut Draft, key: &str, v: Value) {
    if d.doc().get(key).is_some_and(Value::is_array) {
        if let Some(Value::Array(a)) = d.at(&[Seg::from(key)]) {
            a.push(v);
        }
    } else {
        d.put_key(&[], key, Some(Value::Array(vec![v])));
    }
}

/// `addClip`: adds a named frame range. The ends can be given in either order and are kept inside the document.
pub fn add_clip(d: &mut Draft, a: f64, b: f64, name: Option<&str>, looped: bool) -> String {
    let start = clamp_frame(d, a.min(b));
    let last = clamp_frame(d, a.max(b));
    let n = trim_js(name.unwrap_or(""));
    let nth = list(d.doc(), "clips").len() + 1;
    let clip = json!({"id": uid("k"), "name": if n.is_empty() { format!("Clip {nth}") } else { n }, "start": crate::jv::num(start), "end": crate::jv::num(last), "loop": looped});
    let id = id_of(&clip).to_string();
    push_to(d, "clips", clip);
    id
}

/// `copyName`: "Run", then "Run copy", then "Run copy 2": a name no clip has yet.
pub fn copy_name(doc: &Value, name: &str) -> String {
    let taken: std::collections::HashSet<String> = list(doc, "clips").iter().map(|c| s_or_empty(c, "name").to_lowercase()).collect();
    let base = regex::Regex::new(r"(?i) copy( \d+)?$").unwrap().replace(name, "").to_string();
    let mut n = format!("{base} copy");
    let mut i = 2;
    while taken.contains(&n.to_lowercase()) {
        n = format!("{base} copy {i}");
        i += 1;
    }
    n
}

/// `duplicateClip`: copies a clip onto the end of the animation: every drawing it shows is cloned (one drawn twice stays one
/// drawing), so painting on the copy never touches the original. Markers inside the clip come along. The copy keeps how it plays.
/// Returns the new clip's id, or None when the clip is missing or the animation would pass its longest length.
pub fn duplicate_clip(d: &mut Draft, cx: &mut Cx, id: &str) -> Option<String> {
    let src = list(d.doc(), "clips").iter().find(|c| id_of(c) == id)?.clone();
    let size = f(&src, "end") - f(&src, "start") + 1.0;
    let len = doc_length(d);
    if len + size > MAX_LENGTH {
        return None;
    }
    let shift = len - f(&src, "start");
    let n_layers = crate::doc::layers(d.doc()).len();
    for li in 0..n_layers {
        let mut layer = take_layer(d, li);
        let mut clones: Vec<(String, String)> = Vec::new();
        let mut made: Vec<Value> = Vec::new();
        let mut new_drawings: Vec<Value> = Vec::new();
        for cel in cels_of(&layer) {
            let a = start_of(cel).max(f(&src, "start"));
            let b = (start_of(cel) + length_of(cel) - 1.0).min(f(&src, "end"));
            if b < a {
                continue;
            }
            let from_id = s_or_empty(cel, "drawingId").to_string();
            let did = match clones.iter().find(|(x, _)| *x == from_id) {
                Some((_, y)) => y.clone(),
                None => {
                    let Some(from) = fl_format::packed::drawing_cloned(d.doc(), &from_id) else { continue };
                    let nd = clone_drawing(&from, &mut cx.copies);
                    let nid = id_of(&nd).to_string();
                    new_drawings.push(nd);
                    clones.push((from_id.clone(), nid.clone()));
                    nid
                }
            };
            let mut m = cel.clone();
            set_val(&mut m, "id", Value::String(uid("c")));
            set_num(&mut m, "start", a + shift);
            set_num(&mut m, "length", b - a + 1.0);
            set_val(&mut m, "drawingId", Value::String(did));
            made.push(m);
        }
        if made.is_empty() && new_drawings.is_empty() {
            continue;
        }
        cels_mut(&mut layer).extend(made);
        put_layer(d, li, layer);
        for nd in new_drawings {
            add_drawing(d, nd);
        }
    }
    let marks: Vec<Value> = list(d.doc(), "markers").to_vec();
    for m in marks {
        if f(&m, "frame") >= f(&src, "start") && f(&m, "frame") <= f(&src, "end") {
            let mut m2 = m.clone();
            set_val(&mut m2, "id", Value::String(uid("m")));
            set_num(&mut m2, "frame", f(&m, "frame") + shift);
            push_to(d, "markers", m2);
        }
    }
    d.put_key(&[], "length", Some(crate::jv::num(len + size)));
    let mut clip = src.clone();
    let cid = uid("k");
    set_val(&mut clip, "id", Value::String(cid.clone()));
    let nm = copy_name(d.doc(), s_or_empty(&src, "name"));
    set_val(&mut clip, "name", Value::String(nm));
    set_num(&mut clip, "start", f(&src, "start") + shift);
    set_num(&mut clip, "end", f(&src, "end") + shift);
    push_to(d, "clips", clip);
    Some(cid)
}

/// `renameCel`: names a drawing (an empty name takes the name off). False when nothing changed.
pub fn rename_cel(d: &mut Draft, layer_id: &str, cel_id: &str, name: &str) -> bool {
    let Some(l) = crate::doc::layers(d.doc()).iter().find(|l| id_of(l) == layer_id) else { return false };
    let Some(ci) = cels_of(l).iter().position(|c| id_of(c) == cel_id) else { return false };
    let n = fl_format::load::read::clean_cel_name(Some(&Value::String(name.to_string())));
    if cels_of(l)[ci].get("name").and_then(Value::as_str).map(str::to_string) == n {
        return false;
    }
    with_layer(d, layer_id, |l| {
        let c = &mut cels_mut(l)[ci];
        match n {
            Some(n) => set_val(c, "name", Value::String(n)),
            None => del(c, "name"),
        }
    });
    true
}

fn clip_index(d: &Draft, id: &str) -> Option<usize> {
    list(d.doc(), "clips").iter().position(|c| id_of(c) == id)
}

/// `renameClip`.
pub fn rename_clip(d: &mut Draft, id: &str, name: &str) -> bool {
    let Some(i) = clip_index(d, id) else { return false };
    let n = trim_js(name);
    if n.is_empty() || s(&d.doc()["clips"][i], "name") == Some(n.as_str()) {
        return false;
    }
    d.put_key(&path!["clips", i], "name", Some(Value::String(n)));
    true
}

/// `setClipRange`.
pub fn set_clip_range(d: &mut Draft, id: &str, a: f64, b: f64) -> bool {
    let Some(i) = clip_index(d, id) else { return false };
    let start = clamp_frame(d, a.min(b));
    let last = clamp_frame(d, a.max(b));
    let c = &d.doc()["clips"][i];
    if start == f(c, "start") && last == f(c, "end") {
        return false;
    }
    d.put_key(&path!["clips", i], "start", Some(crate::jv::num(start)));
    d.put_key(&path!["clips", i], "end", Some(crate::jv::num(last)));
    true
}

/// `setClipLoop`.
pub fn set_clip_loop(d: &mut Draft, id: &str, looped: bool) -> bool {
    let Some(i) = clip_index(d, id) else { return false };
    if has(&d.doc()["clips"][i], "loop") == looped {
        return false;
    }
    d.put_key(&path!["clips", i], "loop", Some(Value::Bool(looped)));
    true
}

/// `setClipDirection`: sets which way a clip plays. Forward is the default, so it is stored as no value.
pub fn set_clip_direction(d: &mut Draft, id: &str, direction: &str) -> bool {
    let Some(i) = clip_index(d, id) else { return false };
    let now = clip_direction_word(&d.doc()["clips"][i]);
    if now == direction {
        return false;
    }
    d.put_key(&path!["clips", i], "direction", if direction == "forward" { None } else { Some(Value::String(direction.to_string())) });
    true
}

/// A clip's repeat count asked for: forever, or a number of times.
#[derive(Clone, Copy, Debug)]
pub enum Repeat {
    Forever,
    Times(f64),
}

/// `setClipRepeat`: how often a clip plays: forever, or a number of times (1 = once, then it holds its last frame).
pub fn set_clip_repeat(d: &mut Draft, id: &str, repeat: Repeat) -> bool {
    let Some(i) = clip_index(d, id) else { return false };
    let c = d.doc()["clips"][i].clone();
    match repeat {
        Repeat::Forever => {
            if has(&c, "loop") {
                return false;
            }
            d.put_key(&path!["clips", i], "loop", Some(Value::Bool(true)));
            true
        }
        Repeat::Times(t) => {
            let Some(n) = clean_repeat_count(t) else { return false };
            if !has(&c, "loop") && c.get("repeat").and_then(Value::as_f64).unwrap_or(1.0) == n {
                return false;
            }
            d.put_key(&path!["clips", i], "loop", Some(Value::Bool(false)));
            d.put_key(&path!["clips", i], "repeat", if n == 1.0 { None } else { Some(crate::jv::num(n)) });
            true
        }
    }
}

/// `removeClip`.
pub fn remove_clip(d: &mut Draft, id: &str) -> bool {
    let n = list(d.doc(), "clips").len();
    let keep: Vec<Value> = list(d.doc(), "clips").iter().filter(|c| id_of(c) != id).cloned().collect();
    if keep.len() == n {
        return false;
    }
    d.put_key(&[], "clips", Some(Value::Array(keep)));
    true
}

/// `addMarker`.
pub fn add_marker(d: &mut Draft, frame: f64, name: Option<&str>) -> String {
    let n = trim_js(name.unwrap_or(""));
    let nth = list(d.doc(), "markers").len() + 1;
    let m = json!({"id": uid("m"), "name": if n.is_empty() { format!("Marker {nth}") } else { n }, "frame": crate::jv::num(clamp_frame(d, frame))});
    let id = id_of(&m).to_string();
    push_to(d, "markers", m);
    id
}

fn marker_index(d: &Draft, id: &str) -> Option<usize> {
    list(d.doc(), "markers").iter().position(|c| id_of(c) == id)
}

/// `renameMarker`.
pub fn rename_marker(d: &mut Draft, id: &str, name: &str) -> bool {
    let Some(i) = marker_index(d, id) else { return false };
    let n = trim_js(name);
    if n.is_empty() || s(&d.doc()["markers"][i], "name") == Some(n.as_str()) {
        return false;
    }
    d.put_key(&path!["markers", i], "name", Some(Value::String(n)));
    true
}

/// `moveMarker`.
pub fn move_marker(d: &mut Draft, id: &str, frame: f64) -> bool {
    let Some(i) = marker_index(d, id) else { return false };
    let fr = clamp_frame(d, frame);
    if f(&d.doc()["markers"][i], "frame") == fr {
        return false;
    }
    d.put_key(&path!["markers", i], "frame", Some(crate::jv::num(fr)));
    true
}

/// `removeMarker`.
pub fn remove_marker(d: &mut Draft, id: &str) -> bool {
    let n = list(d.doc(), "markers").len();
    let keep: Vec<Value> = list(d.doc(), "markers").iter().filter(|c| id_of(c) != id).cloned().collect();
    if keep.len() == n {
        return false;
    }
    d.put_key(&[], "markers", Some(Value::Array(keep)));
    true
}
