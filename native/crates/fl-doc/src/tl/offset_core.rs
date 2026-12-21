//! `src/timeline/offset-core.ts` (and `splitCel` from `propKeys.ts`): moving a key's drawing without redrawing it.
//!
//! The move belongs to a key. On a later frame of a held drawing the hold is cut there into two keys that share the one drawing,
//! so nothing is copied. On a glide (a tween) the cut is the usual one, which keeps the glide's motion exactly as it was.

use serde_json::Value;

use super::*;
use crate::doc::{cel_at, find_layer, uid};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::folders::layers_under;
use crate::jv::{f, f_or, has, list, num, obj, s, s_or_empty};
use crate::offset::{can_offset, clean, snap_offset, Offset};
use crate::pose::cel_offset_at;
use crate::symbols::{is_instance, next_key, pair_instances, symbol_content, tween_instance, tween_progress};
use crate::tween_cut::{cut_problem, cut_tween, take_turns};

fn offset_value(o: Offset) -> Value {
    obj(vec![("x", num(o.x)), ("y", num(o.y))])
}

/// `stepOf`: the most a layer's key can be moved at once by one step: a pixel layer moves by whole art pixels, a vector layer by pixels.
pub fn step_of(layer: &Value) -> f64 {
    if s(layer, "kind") == Some("pixel") { 1f64.max(f(layer, "pixelSize")) } else { 1.0 }
}

/// `writeTrimOf`: puts a trim on a shape (or takes it off).
pub(super) fn write_trim_of(sh: &mut Value, t: Option<Value>) {
    match s(sh, "type") {
        Some("stroke") => match t {
            Some(t) => set_val(sh, "trim", t),
            None => del(sh, "trim"),
        },
        Some("path") if has(sh, "stroke") => {
            if let Some(st) = sh.get_mut("stroke") {
                match t {
                    Some(t) => set_val(st, "trim", t),
                    None => del(st, "trim"),
                }
            }
        }
        _ => {}
    }
}

/// `splitCel`: a new drawing key at `frame`, cut out of the key holding it: the same picture, so only the edited row will change.
/// On a tween the two halves each play their own part of the one easing curve, so the motion over the span is exactly what it was.
/// Changes `layer` (a copy of the layer in the document) and returns the new key's index with the new drawing to add.
pub fn split_cel(doc: &Value, layer: &mut Value, frame: f64, cx: &mut Cx) -> Option<(usize, Value)> {
    let ci = cels_of(layer).iter().position(|c| start_of(c) < frame && frame < end_of(c))?;
    let cel = cels_of(layer)[ci].clone();
    let d = fl_format::packed::drawing(doc, s_or_empty(&cel, "drawingId")).filter(|d| !d.is_null())?.clone();
    let local = frame - start_of(&cel);
    let tw = cel.get("tween").filter(|t| crate::jv::truthy(Some(t))).cloned();
    let tp = tween_progress(layer, ci, frame);
    let here = cel_offset_at(layer, frame);
    let to_drawing: Option<Value> = tp.and_then(|(_, n)| fl_format::packed::drawing_cloned(doc, s_or_empty(&cels_of(layer)[n], "drawingId")));
    let mut nd;
    match s(&d, "kind") {
        Some("camera") => {
            nd = clone_drawing(&d, &mut cx.copies);
            let view = crate::camera::camera_view_on(doc, layer, frame).unwrap_or_else(|| d["view"].clone());
            set_val(&mut nd, "view", view);
        }
        Some("vector") => {
            nd = clone_drawing(&d, &mut cx.copies);
            let from: Vec<&Value> = list(&d, "shapes").iter().filter(|x| is_instance(x)).collect();
            let to_inst: Vec<&Value> = match &to_drawing {
                Some(t) if s(t, "kind") == Some("vector") => list(t, "shapes").iter().filter(|x| is_instance(x)).collect(),
                _ => Vec::new(),
            };
            let pairs = if tp.is_some() && tw.is_some() { pair_instances(&from, &to_inst) } else { Vec::new() };
            let mut i = 0;
            if let Some(Value::Array(shapes)) = nd.get_mut("shapes") {
                for sh in shapes.iter_mut().filter(|x| is_instance(x)) {
                    // Hold the in-between the tween had here, and the symbol's own playback where it had got to.
                    let at = match (&tw, tp) {
                        (Some(tw), Some((t, _))) => tween_instance(from[i], pairs.get(i).copied().flatten().map(|j| to_inst[j]), tw, t),
                        _ => from[i].clone(),
                    };
                    set_val(sh, "transform", at["transform"].clone());
                    set_val(sh, "opacity", at.get("opacity").cloned().unwrap_or(Value::Null));
                    match at.get("tint").filter(|t| crate::jv::truthy(Some(t))) {
                        Some(t) => set_val(sh, "tint", t.clone()),
                        None => del(sh, "tint"),
                    }
                    let n = 1f64.max(symbol_content(doc, s_or_empty(sh, "symbolId")).map_or(1.0, |c| c.length));
                    let r = fl_geom::js::round(f(sh, "firstFrame"));
                    let first = 0f64.max((n - 1.0).min(if r.is_nan() { 0.0 } else { r }));
                    match s(sh, "play") {
                        Some("once") => set_num(sh, "firstFrame", (n - 1.0).min(first + local)),
                        Some("single") => {}
                        _ => set_num(sh, "firstFrame", (((first + local) % n) + n) % n),
                    }
                    i += 1;
                }
            }
            // Lines drawing themselves hold how much they had drawn.
            if let (Some(tw), Some((t, _)), Some(to)) = (&tw, tp, &to_drawing) {
                if s(tw, "kind") != Some("shape") && s(to, "kind") == Some("vector") {
                    if let Some(ahead) = crate::trim_tween::trimmed_between(&d, to, t) {
                        let heads: Vec<Option<Value>> = list(&ahead, "shapes").iter().map(|x| crate::trim_tween::trim_of(x).cloned()).collect();
                        if let Some(Value::Array(shapes)) = nd.get_mut("shapes") {
                            for (sh, tr) in shapes.iter_mut().zip(heads) {
                                write_trim_of(sh, tr);
                            }
                        }
                    }
                }
            }
            // A bones key holds the pose the glide had reached.
            if s(layer, "kind") == Some("vector") && has(layer, "rig") {
                let pose = crate::rig::tidy_pose(&crate::rig::rig_pose_at(doc, layer, frame));
                if pose.as_object().is_some_and(|o| !o.is_empty()) {
                    set_val(&mut nd, "pose", pose);
                } else {
                    del(&mut nd, "pose");
                }
            }
        }
        _ => return None,
    }
    let nd_id = id_of(&nd).to_string();
    let mut cut = serde_json::json!({"id": uid("c"), "start": num(frame), "length": num(end_of(&cel) - frame), "drawingId": nd_id});
    if let Some(r) = crate::pose::run_at_cut(&cel, frame, Some(&nd)) {
        set_val(&mut cut, "runFrom", r);
    }
    if let (Some(tw), Some(_)) = (&tw, tp) {
        // Each half takes its part of the easing, its share of the spin and its piece of the motion path.
        let halves = cut_tween(tw, local / length_of(&cel), s(&nd, "kind") != Some("camera"));
        if halves.turns != 0.0 {
            if s(&nd, "kind") == Some("camera") {
                if let Some(v) = nd.get_mut("view") {
                    let r = f(v, "rotation") - halves.turns * 360.0;
                    set_num(v, "rotation", r);
                }
            } else if s(&nd, "kind") == Some("vector") {
                take_turns(&mut nd, Some(&d), to_drawing.as_ref(), halves.turns);
            }
        }
        set_val(&mut cut, "tween", halves.second);
        set_val(&mut cels_mut(layer)[ci], "tween", halves.first);
    }
    if flag(&cel, "autoHold") {
        set_val(&mut cut, "autoHold", Value::Bool(true));
    }
    // The new key sits where the glide had got to, so a moved drawing keeps its motion.
    if let Some(h) = here {
        set_val(&mut cut, "offset", offset_value(h));
    }
    let c = &mut cels_mut(layer)[ci];
    set_num(c, "length", local);
    del(c, "autoHold");
    cels_mut(layer).insert(ci + 1, cut);
    Some((ci + 1, nd))
}

/// Why a cut of a tween at `frame` can't be made, for the property keys (a refusal sentence), else None.
pub fn cut_why(cel: &Value, frame: f64) -> Option<&'static str> {
    let c = f(cel, "length");
    cut_problem(cel.get("tween"), (frame - start_of(cel)) / c, c)
}

/// `keyForMove`: the key to change on `frame` of the layer: the key itself on its first frame, otherwise a new key cut out of the
/// hold (sharing its drawing). None when the frame is empty or the layer can't be moved. The new drawing a glide's cut needs
/// comes back with it.
fn key_for_move(doc: &Value, layer: &mut Value, frame: f64, cx: &mut Cx) -> Option<(usize, Option<Value>)> {
    let ci = cel_at(layer, frame)?;
    if !can_offset(layer) {
        return None;
    }
    let cel = cels_of(layer)[ci].clone();
    if start_of(&cel) == frame {
        return Some((ci, None));
    }
    let in_glide = has(&cel, "tween") && cels_of(layer).iter().any(|c| start_of(c) == end_of(&cel));
    if in_glide && s(layer, "kind") == Some("vector") {
        let here = cel_offset_at(layer, frame);
        if let Some((idx, nd)) = split_cel(doc, layer, frame, cx) {
            // The new key starts where the glide had got to, so it looks as it did before the move.
            match here {
                Some(h) => set_val(&mut cels_mut(layer)[idx], "offset", offset_value(h)),
                None => del(&mut cels_mut(layer)[idx], "offset"),
            }
            return Some((idx, Some(nd)));
        }
    }
    let mut cut = serde_json::json!({"id": uid("c"), "start": num(frame), "length": num(end_of(&cel) - frame), "drawingId": s_or_empty(&cel, "drawingId")});
    if flag(&cel, "autoHold") {
        set_val(&mut cut, "autoHold", Value::Bool(true));
    }
    // Still the same drawing, so its emitters carry on rather than start again.
    if let Some(r) = crate::pose::run_at_cut(&cel, frame, fl_format::packed::drawing_cloned(doc, s_or_empty(&cel, "drawingId")).as_ref()) {
        set_val(&mut cut, "runFrom", r);
    }
    if let Some(o) = cel.get("offset").filter(|o| crate::jv::truthy(Some(o))) {
        set_val(&mut cut, "offset", o.clone());
    }
    set_num(&mut cels_mut(layer)[ci], "length", frame - start_of(&cel));
    cels_mut(layer).insert(ci + 1, cut);
    Some((ci + 1, None))
}

/// `setOffset`: sets where the key under `frame` sits (None puts it back where it was drawn). False when there is nothing to move.
pub fn set_offset(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64, to: Option<Offset>) -> bool {
    let Some(li) = layer_index(d.doc(), layer_id) else { return false };
    let mut layer = d.doc()["layers"][li].clone();
    let want = if s(&layer, "kind") == Some("pixel") { snap_offset(to, f(&layer, "pixelSize")) } else { clean(to) };
    let here = cel_offset_at(&layer, frame);
    if want.map(|o| o.x) == here.map(|o| o.x) && want.map(|o| o.y) == here.map(|o| o.y) {
        return false;
    }
    let Some((ci, nd)) = key_for_move(d.doc(), &mut layer, frame, cx) else { return false };
    let cel = &mut cels_mut(&mut layer)[ci];
    match want {
        Some(o) => set_val(cel, "offset", offset_value(o)),
        None => del(cel, "offset"),
    }
    if let Some(slot) = d.at(&layer_path(li)) {
        *slot = layer;
    }
    if let Some(nd) = nd {
        add_drawing(d, nd);
    }
    true
}

/// `nudge`: moves the key under `frame` by (dx, dy) steps (a step is a pixel, or an art pixel on a pixel layer).
pub fn nudge(d: &mut Draft, cx: &mut Cx, layer_id: &str, frame: f64, dx: f64, dy: f64) -> bool {
    let Some(layer) = find_layer(d.doc(), Some(layer_id)) else { return false };
    let step = step_of(layer);
    let here = cel_offset_at(layer, frame);
    let (hx, hy) = here.map_or((0.0, 0.0), |o| (o.x, o.y));
    set_offset(d, cx, layer_id, frame, Some(Offset { x: hx + dx * step, y: hy + dy * step }))
}

/// `folderLayers`: the layers a folder move reaches: those in the folder and in the folders inside it that have a drawing on `frame`.
pub fn folder_layers(doc: &Value, folder_id: &str, frame: f64) -> Vec<String> {
    layers_under(doc, folder_id).into_iter().filter(|l| can_offset(l) && !has(l, "locked") && cel_at(l, frame).is_some()).map(|l| id_of(l).to_string()).collect()
}

/// `nudgeFolder`: moves every drawing in the folder (and the folders inside it) on `frame` by the same amount. Returns how many moved.
pub fn nudge_folder(d: &mut Draft, cx: &mut Cx, folder_id: &str, frame: f64, dx: f64, dy: f64) -> usize {
    let mut n = 0;
    for id in folder_layers(d.doc(), folder_id, frame) {
        if nudge(d, cx, &id, frame, dx, dy) {
            n += 1;
        }
    }
    n
}

/// `resetFolder`: puts every drawing in the folder back where it was drawn on `frame`. Returns how many moved.
pub fn reset_folder(d: &mut Draft, cx: &mut Cx, folder_id: &str, frame: f64) -> usize {
    let mut n = 0;
    for id in folder_layers(d.doc(), folder_id, frame) {
        if set_offset(d, cx, &id, frame, None) {
            n += 1;
        }
    }
    n
}

#[allow(dead_code)]
fn _keep(_: f64) -> f64 {
    f_or(&Value::Null, "x", 0.0) + next_key(&Value::Null, 0).map_or(0.0, |x| x as f64)
}
