//! Lines that draw themselves (`src/trim/model.ts` and `ops.ts`): the picked brush lines and outlines start hidden on this frame and draw
//! themselves in by the next key (or rub themselves out), how much of a line shows at a frame, and taking it all off again. Each is one
//! undo step with today's label and the plain sentence for why it can't. Held to `goldens/timeline-edit` (`script-trim-*`).

use serde_json::{json, Value};

use super::ops::Ops;
use super::offset_core::{split_cel, write_trim_of};
use super::prop_keys::own_drawing;
use super::{add_drawing, cels_of, layer_index, layer_path, set_num, set_val, sort_cels, Cx, MAX_LENGTH};
use crate::doc::{cel_at, uid};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::jv::{f, has, list, s, s_or_empty};
use crate::symbols::next_key;
use crate::trim_tween::{can_trim, shape_line, trim_of};
use crate::tween_cut::{cut_problem, MORPH_CUT_WHY};
use fl_geom::trim::{clean_trim, make_trim};

/// The first thing a new glide gets: gentle at both ends, like every other in-between.
pub const DRAW_EASE: &str = "easeInOut";

pub const NOT_A_DRAWING_LAYER: &str = "Drawing lines draw themselves on drawing layers.";
pub const LAYER_LOCKED: &str = "That layer is locked.";
pub const NO_DRAWING_HERE_PICK: &str = "There is no drawing on this frame. Pick a frame with the line on it.";
pub const NO_DRAWING_HERE: &str = "There is no drawing on this frame.";
pub const NO_KEY_HERE: &str = "A key could not be made here.";
pub const NO_LINE_PICKED: &str = "None of the picked shapes has a line to draw.";
pub const MELTING: &str = "This drawing melts into the next one (a morph). Take the morph off first, or draw the line on a drawing that is not melting.";

/// A change to a trim: the numbers given are set, the others stay as they were.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrimPatch {
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub offset: Option<f64>,
    /// `"inOrder"` or `"together"`.
    pub order: Option<String>,
}

/// Which way a line draws: on (hidden to whole) or off (whole to gone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawWay {
    On,
    Off,
}

/// The lines among these shapes that can be trimmed, as the names that follow them from key to key (`trimLines`).
pub fn trim_lines(shapes: &[Value], ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for sh in shapes {
        if ids.iter().any(|i| i == s_or_empty(sh, "id")) && can_trim(sh) {
            let l = shape_line(sh).to_string();
            if !out.contains(&l) {
                out.push(l);
            }
        }
    }
    out
}

/// The trim of a shape as plain numbers: start, end, offset (`trimNumbers`).
pub fn trim_numbers(sh: &Value) -> (f64, f64, f64) {
    match trim_of(sh) {
        Some(t) => (t.get("start").and_then(Value::as_f64).unwrap_or(0.0), t.get("end").and_then(Value::as_f64).unwrap_or(100.0), t.get("offset").and_then(Value::as_f64).unwrap_or(0.0)),
        None => (0.0, 100.0, 0.0),
    }
}

/// How many separate outlines a path shape is made of (a brush line is one).
pub fn outline_count(sh: &Value) -> usize {
    match s(sh, "type") {
        Some("path") => list(sh, "paths").len(),
        Some("stroke") => 1,
        _ => 0,
    }
}

/// Is the shape's line a loop (a circle, a rectangle)? Loops wrap round when slid; open lines stop at their ends.
pub fn is_loop(sh: &Value) -> bool {
    s(sh, "type") == Some("path") && !list(sh, "paths").is_empty() && list(sh, "paths").iter().all(|p| has(p, "closed"))
}

fn apply(sh: &mut Value, patch: &TrimPatch) {
    let (st, en, off) = trim_numbers(sh);
    let order = patch.order.clone().or_else(|| trim_of(sh).and_then(|t| s(t, "order")).map(str::to_string));
    let mut raw = json!({"start": patch.start.unwrap_or(st), "end": patch.end.unwrap_or(en), "offset": patch.offset.unwrap_or(off)});
    if let Some(o) = order {
        raw["order"] = Value::String(o);
    }
    write_trim_of(sh, clean_trim(&raw).and_then(|t| serde_json::to_value(t).ok()));
}

fn vector_layer(doc: &Value, id: &str) -> Option<usize> {
    let li = layer_index(doc, id)?;
    (s(&crate::doc::layers(doc)[li], "kind") == Some("vector")).then_some(li)
}

fn key_drawing<'a>(doc: &'a Value, cel: &Value) -> Option<fl_format::packed::Drawing<'a>> {
    fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector"))
}

/// Writes a layer copy back, with the drawing a cut made.
fn put_layer(d: &mut Draft, li: usize, layer: Value) {
    if let Some(slot) = d.at(&layer_path(li)) {
        *slot = layer;
    }
}

/// Edits the shapes of the drawing a cel holds (a copy put back by key).
fn edit_shapes(d: &mut Draft, li: usize, ci: usize, mut each: impl FnMut(&mut Value) -> bool) -> Vec<String> {
    let cel = cels_of(&crate::doc::layers(d.doc())[li])[ci].clone();
    let did = s_or_empty(&cel, "drawingId").to_string();
    let Some(mut dr) = key_drawing(d.doc(), &cel).map(fl_format::packed::Drawing::into_owned) else { return Vec::new() };
    let mut ids = Vec::new();
    if let Some(Value::Array(shapes)) = dr.get_mut("shapes") {
        for sh in shapes.iter_mut() {
            if each(sh) {
                ids.push(s_or_empty(sh, "id").to_string());
            }
        }
    }
    d.put_key(&crate::path!["drawings"], &did, Some(dr));
    ids
}

/// `setTrimAt`: sets how much of the lines shows at `frame`. On a key of its own that key changes; anywhere else a key is cut there
/// first (the picture and glide stay as they were), so the change is a key on the timeline. Gives the shapes' ids on the key that took
/// the change (cutting a key gives its shapes new ids) and whether a key was cut, or why not.
pub fn set_trim_at(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64, lines: &[String], patch: &TrimPatch) -> Result<(Vec<String>, bool), String> {
    let li = vector_layer(d.doc(), layer_id).ok_or(NOT_A_DRAWING_LAYER)?;
    let layer = crate::doc::layers(d.doc())[li].clone();
    if has(&layer, "locked") {
        return Err(LAYER_LOCKED.into());
    }
    let mut ci = cel_at(&layer, frame).ok_or(NO_DRAWING_HERE_PICK)?;
    let mut cut = false;
    let cel = cels_of(&layer)[ci].clone();
    if frame > f(&cel, "start") {
        let next = next_key(&layer, ci);
        let tw = cel.get("tween").filter(|t| crate::jv::truthy(Some(t)));
        if tw.is_some_and(|t| s(t, "kind") == Some("shape")) && next.is_some() {
            return Err(MORPH_CUT_WHY.into());
        }
        let why = if next.is_some() { tw.and_then(|t| cut_problem(Some(t), (frame - f(&cel, "start")) / f(&cel, "length"), f(&cel, "length"))) } else { None };
        if let Some(why) = why {
            return Err(why.into());
        }
        let mut cut_layer = layer.clone();
        let (idx, nd) = split_cel(d.doc(), &mut cut_layer, frame, cx).ok_or(NO_KEY_HERE)?;
        put_layer(d, li, cut_layer);
        add_drawing(d, nd);
        ci = idx;
        cut = true;
    }
    own_drawing(d, li, ci);
    let cel = cels_of(&crate::doc::layers(d.doc())[li])[ci].clone();
    if key_drawing(d.doc(), &cel).is_none() {
        return Err(NO_DRAWING_HERE.into());
    }
    let ids = edit_shapes(d, li, ci, |sh| {
        if can_trim(sh) && lines.iter().any(|l| l == shape_line(sh)) {
            apply(sh, patch);
            true
        } else {
            false
        }
    });
    if ids.is_empty() {
        return Err(NO_LINE_PICKED.into());
    }
    Ok((ids, cut))
}

/// `clearTrims`: takes the trim off these lines on every key of the layer, so the whole line shows again. Gives how many keys changed.
pub fn clear_trims(d: &mut Draft, layer_id: &str, lines: &[String]) -> usize {
    let Some(li) = vector_layer(d.doc(), layer_id) else { return 0 };
    if has(&crate::doc::layers(d.doc())[li], "locked") {
        return 0;
    }
    let cels: Vec<Value> = cels_of(&crate::doc::layers(d.doc())[li]).to_vec();
    let mut seen: Vec<String> = Vec::new();
    let mut n = 0;
    for c in &cels {
        let did = s_or_empty(c, "drawingId").to_string();
        if key_drawing(d.doc(), c).is_none() || seen.contains(&did) {
            continue;
        }
        seen.push(did);
        let ci = cels_of(&crate::doc::layers(d.doc())[li]).iter().position(|x| s_or_empty(x, "id") == s_or_empty(c, "id")).unwrap_or(0);
        let mut did_any = false;
        edit_shapes(d, li, ci, |sh| {
            if can_trim(sh) && lines.iter().any(|l| l == shape_line(sh)) && trim_of(sh).is_some() {
                write_trim_of(sh, None);
                did_any = true;
            }
            false
        });
        if did_any {
            n += 1;
        }
    }
    n
}

/// Where a "draw it on" ended up: the key it starts at and the key it finishes at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub start_frame: f64,
    pub end_frame: f64,
}

/// `drawLineOn`: makes the picked lines draw themselves from the key at `frame`: the line is hidden (or whole, for `Off`) here and whole
/// (or gone) on the next key, with a glide between. With no next key one is made, `frames` on. A key part way through a hold is cut at
/// `frame` first, so the line starts drawing right here.
pub fn draw_line_on(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64, lines: &[String], way: DrawWay, frames: f64, order: Option<&str>) -> Result<Drawn, String> {
    let li = vector_layer(d.doc(), layer_id).ok_or(NOT_A_DRAWING_LAYER)?;
    let mut layer = crate::doc::layers(d.doc())[li].clone();
    if has(&layer, "locked") {
        return Err(LAYER_LOCKED.into());
    }
    let mut ai = cel_at(&layer, frame).ok_or(NO_DRAWING_HERE_PICK)?;
    let a0 = cels_of(&layer)[ai].clone();
    let d0 = key_drawing(d.doc(), &a0).ok_or(NO_DRAWING_HERE)?;
    let d0 = &*d0;
    if !list(d0, "shapes").iter().any(|sh| can_trim(sh) && lines.iter().any(|l| l == shape_line(sh))) {
        return Err(NO_LINE_PICKED.into());
    }
    let tw = a0.get("tween").filter(|t| crate::jv::truthy(Some(t)));
    if tw.is_some_and(|t| s(t, "kind") == Some("shape")) && next_key(&layer, ai).is_some() {
        return Err(MELTING.into());
    }
    if frame > f(&a0, "start") {
        let why = if next_key(&layer, ai).is_some() { tw.and_then(|t| cut_problem(Some(t), (frame - f(&a0, "start")) / f(&a0, "length"), f(&a0, "length"))) } else { None };
        if let Some(why) = why {
            return Err(why.into());
        }
        let (idx, nd) = split_cel(d.doc(), &mut layer, frame, cx).ok_or(NO_KEY_HERE)?;
        add_drawing(d, nd);
        ai = idx;
    }
    let n = 2f64.max(MAX_LENGTH.min(fl_geom::js::round(frames)));
    let mut bi = next_key(&layer, ai);
    if bi.is_none() {
        let a_end = f(&cels_of(&layer)[ai], "start") + f(&cels_of(&layer)[ai], "length");
        let after = cels_of(&layer).iter().position(|c| f(c, "start") >= a_end);
        if let Some(af) = after {
            let new_len = f(&cels_of(&layer)[af], "start") - f(&cels_of(&layer)[ai], "start");
            set_num(&mut layer["cels"][ai], "length", new_len);
            bi = Some(af);
        } else {
            let a_start = f(&cels_of(&layer)[ai], "start");
            let end = a_start + f(&cels_of(&layer)[ai], "length").max(n + 1.0);
            set_num(&mut layer["cels"][ai], "length", end - a_start);
            let len = f(d.doc(), "length").max(end);
            if let Some(slot) = d.at(&crate::path!["length"]) {
                *slot = crate::jv::num(len);
            }
            let at = a_start + n;
            let src_id = s_or_empty(&cels_of(&layer)[ai], "drawingId").to_string();
            let src = fl_format::packed::drawing_cloned(d.doc(), &src_id).unwrap_or(Value::Null);
            let copy = clone_drawing(&src, &mut cx.copies);
            let copy_id = s_or_empty(&copy, "id").to_string();
            add_drawing(d, copy);
            set_num(&mut layer["cels"][ai], "length", at - a_start);
            let mut cel = json!({"id": uid("c"), "start": at, "length": end - at, "drawingId": copy_id});
            if let Some(off) = cels_of(&layer)[ai].get("offset").filter(|o| crate::jv::truthy(Some(o))) {
                cel["offset"] = off.clone();
            }
            if let Some(Value::Array(a)) = layer.get_mut("cels") {
                a.push(cel);
                sort_cels(a);
            }
            bi = cels_of(&layer).iter().position(|c| f(c, "start") == at);
        }
    }
    let bi = bi.ok_or(NO_KEY_HERE)?;
    if s_or_empty(&cels_of(&layer)[bi], "drawingId") == s_or_empty(&cels_of(&layer)[ai], "drawingId") {
        // The same drawing on both keys can't be drawn two ways: the end key gets its own copy.
        let src = fl_format::packed::drawing_cloned(d.doc(), s_or_empty(&cels_of(&layer)[bi], "drawingId")).unwrap_or(Value::Null);
        let copy = clone_drawing(&src, &mut cx.copies);
        let copy_id = s_or_empty(&copy, "id").to_string();
        add_drawing(d, copy);
        set_val(&mut layer["cels"][bi], "drawingId", Value::String(copy_id));
    }
    // The glide between them: the easing the other in-betweens start with, or the one already there.
    let old = layer["cels"][ai].get("tween").cloned().filter(|t| crate::jv::truthy(Some(t)));
    let mut tween = json!({"ease": old.as_ref().and_then(|t| t.get("ease")).cloned().unwrap_or_else(|| Value::String(DRAW_EASE.into()))});
    if let Some(sl) = old.as_ref().and_then(|t| t.get("slice")).filter(|x| crate::jv::truthy(Some(x))) {
        tween["slice"] = sl.clone();
    }
    set_val(&mut layer["cels"][ai], "tween", tween);
    let (start_frame, end_frame) = (f(&layer["cels"][ai], "start"), f(&layer["cels"][bi], "start"));
    put_layer(d, li, layer);
    own_drawing(d, li, ai);
    own_drawing(d, li, bi);
    let (from, to) = match way {
        DrawWay::On => (make_trim(0.0, 0.0, 0.0, None), make_trim(0.0, 100.0, 0.0, None)),
        DrawWay::Off => (make_trim(0.0, 100.0, 0.0, None), make_trim(100.0, 100.0, 0.0, None)),
    };
    for (ci, trim) in [(ai, from), (bi, to)] {
        let v = trim.map(|t| {
            let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
            if order == Some("inOrder") {
                v["order"] = Value::String("inOrder".into());
            }
            v
        });
        edit_shapes(d, li, ci, |sh| {
            if can_trim(sh) && lines.iter().any(|l| l == shape_line(sh)) {
                write_trim_of(sh, v.clone());
            }
            false
        });
    }
    Ok(Drawn { start_frame, end_frame })
}

/// What the Draw on panel needs to know about the picked lines at a frame (`TrimView`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrimView {
    /// The lines that can be trimmed among the picked shapes.
    pub lines: Vec<String>,
    /// The numbers shown right now at the frame (where a glide is under way, the in-between's): start, end, offset.
    pub now: (f64, f64, f64),
    /// Do the lines differ from each other, so the numbers are of the first one?
    pub mixed: bool,
    /// The frame is a key of its own (changing it changes that key); false means a key would be cut here.
    pub on_key: bool,
    /// The key at the frame glides into the next one.
    pub glides: bool,
    /// The frame the line next changes at, when it glides.
    pub next_key: Option<f64>,
    /// How many outlines the most-divided of the picked shapes has.
    pub outlines: usize,
    /// All the picked shapes have a loop for an outline.
    pub loops: bool,
    /// How the several outlines are taken: `"together"` or `"inOrder"`.
    pub order: String,
}

/// `trimView`.
pub fn trim_view(kinds: &crate::pose::Kinds, doc: &Value, layer_id: Option<&str>, frame: f64, ids: &[String]) -> Option<TrimView> {
    let li = vector_layer(doc, layer_id?)?;
    let layer = &crate::doc::layers(doc)[li];
    let ci = cel_at(layer, frame)?;
    let cel = &cels_of(layer)[ci];
    let dr = key_drawing(doc, cel)?;
    let dr = &*dr;
    let lines = trim_lines(list(dr, "shapes"), ids);
    if lines.is_empty() {
        return None;
    }
    let shown = crate::pose::pose_at_plain(kinds, doc, layer, frame, 0);
    let pick = |v: &Value| -> Vec<Value> { list(v, "shapes").iter().filter(|sh| can_trim(sh) && lines.iter().any(|l| l == shape_line(sh))).cloned().collect() };
    let shapes = match shown.as_deref() {
        Some(p) if s(p, "kind") == Some("vector") => pick(p),
        _ => pick(dr),
    };
    let picked = pick(dr);
    let first = trim_numbers(shapes.first()?);
    let mixed = shapes.iter().any(|sh| trim_numbers(sh) != first);
    let next = next_key(layer, ci);
    let tw = cel.get("tween").filter(|t| crate::jv::truthy(Some(t)));
    Some(TrimView {
        lines,
        now: first,
        mixed,
        on_key: frame == f(cel, "start"),
        glides: tw.is_some_and(|t| s(t, "kind") != Some("shape")) && next.is_some(),
        next_key: if tw.is_some() { next.map(|n| f(&cels_of(layer)[n], "start")) } else { None },
        outlines: picked.iter().map(outline_count).max().unwrap_or(0),
        loops: picked.iter().all(is_loop),
        order: picked.first().and_then(trim_of).and_then(|t| s(t, "order")).unwrap_or("together").to_string(),
    })
}

/// A number the way JavaScript writes it in a template: `4`, not `4.0`.
fn say_num(x: f64) -> String {
    if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x}") }
}

impl<'a> Ops<'a> {
    /// `setPickedTrim`: how much of the picked lines shows at the playhead (a key is cut there when it is not on one). One undo step that
    /// the next change to the same number joins. Gives the picked shapes' ids after (a cut key's shapes are new).
    pub fn set_trim(&mut self, layer_id: &str, frame: f64, lines: &[String], patch: &TrimPatch, label: Option<&str>) -> Result<Vec<String>, String> {
        let part = if patch.start.is_some() { "s" } else if patch.end.is_some() { "e" } else if patch.offset.is_some() { "o" } else { "x" };
        let key = format!("trim-{part}-{}-{}", say_num(frame), lines.join(","));
        let lines = lines.to_vec();
        let (layer_id, patch) = (layer_id.to_string(), patch.clone());
        let r = self.plain(label.unwrap_or("Change how much of the line shows"), Some(key), move |d, cx| set_trim_at(d, cx, &layer_id, frame, &lines, &patch));
        r.map(|(ids, _)| ids)
    }

    /// `drawPickedLine`'s edit: one step called "Make the line draw itself" or "Make the line erase itself".
    pub fn draw_line(&mut self, way: DrawWay, layer_id: &str, frame: f64, lines: &[String], frames: f64, order: Option<&str>) -> Result<Drawn, String> {
        let label = if way == DrawWay::On { "Make the line draw itself" } else { "Make the line erase itself" };
        let (layer_id, lines, order) = (layer_id.to_string(), lines.to_vec(), order.map(str::to_string));
        self.plain(label, None, move |d, cx| draw_line_on(d, cx, &layer_id, frame, &lines, way, frames, order.as_deref()))
    }

    /// `showWholeLine`'s edit: one step called "Show the whole line". Gives how many keys changed.
    pub fn show_whole_line(&mut self, layer_id: &str, lines: &[String]) -> usize {
        let (layer_id, lines) = (layer_id.to_string(), lines.to_vec());
        self.plain("Show the whole line", None, move |d, _| clear_trims(d, &layer_id, &lines))
    }
}
