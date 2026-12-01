//! `src/timeline/keys.ts` (the pure half): moving, stretching and deleting keys picked on the timeline, across layers.
//!
//! Retiming a drawing key moves where that drawing starts. A hold that ran right up to the next key keeps doing so (it grows or
//! shrinks to meet it), so tweens stay joined up. A hold that ended in empty frames slides with its key.
//!
//! Property keys (one row's value on a drawing key: a symbol's place, a bone's pose, the camera) move and go on their own, through
//! `prop_keys` (`src/timeline/propKeys.ts`).

use serde_json::Value;

use super::prop_keys::{apply_prop_edits, furthest_of, plan_prop_edits, PropPicks};
use super::refs::{cel_ref, fx_ref, parse_ref, KeyRef, ParsedRef};
use super::*;
use crate::draft::Draft;
use crate::jv::{f, list, s_or_empty};
use fl_geom::js::num_to_string;

/// Why drawing keys and property keys cannot move together.
pub const MIXED_KEYS: &str = "Move the drawing keys and the property keys one set at a time.";

/// The keys picked, grouped by layer in the order they were picked.
#[derive(Default, Debug)]
pub struct Picked {
    /// Layer, then the drawing keys on it.
    pub cels: Vec<(String, Vec<String>)>,
    /// Layer, then effect, then the frames picked.
    pub fx: Vec<(String, Vec<(String, Vec<f64>)>)>,
    /// Layer, then row, then the drawing keys the property keys sit on (after the drawing keys that carry them are taken out).
    pub props: PropPicks,
}

fn entry<'a, V: Default>(v: &'a mut Vec<(String, V)>, key: &str) -> &'a mut V {
    match v.iter().position(|(k, _)| k == key) {
        Some(i) => &mut v[i].1,
        None => {
            v.push((key.to_string(), V::default()));
            &mut v.last_mut().unwrap().1
        }
    }
}

fn add<T: PartialEq>(v: &mut Vec<T>, x: T) {
    if !v.contains(&x) {
        v.push(x);
    }
}

/// `pick`.
pub fn pick<'a>(refs: impl IntoIterator<Item = &'a str>) -> Picked {
    let mut out = Picked::default();
    let mut props: PropPicks = Vec::new();
    for r in refs {
        match parse_ref(r) {
            None => {}
            Some(ParsedRef::Prop { layer_id, prop_id, cel_id }) => {
                let by = entry(&mut props, &layer_id);
                add(entry(by, &prop_id), cel_id);
            }
            Some(ParsedRef::Cel { layer_id, cel_id }) => add(entry(&mut out.cels, &layer_id), cel_id),
            Some(ParsedRef::Fx { layer_id, effect_id, frame }) => {
                let by = entry(&mut out.fx, &layer_id);
                add(entry(by, &effect_id), frame);
            }
        }
    }
    // A drawing key that is picked takes all its property keys along, so those aren't picked a second time.
    for (layer_id, by_prop) in &mut props {
        let Some((_, own)) = out.cels.iter().find(|(l, _)| l == layer_id) else { continue };
        for (_, ids) in by_prop.iter_mut() {
            ids.retain(|i| !own.contains(i));
        }
        by_prop.retain(|(_, ids)| !ids.is_empty());
    }
    props.retain(|(_, by)| !by.is_empty());
    out.props = props;
    out
}

/// `mixed`: drawing keys and property keys picked together on one layer can't be moved in one go.
fn mixed(p: &Picked) -> bool {
    p.props.iter().any(|(l, _)| p.cels.iter().any(|(c, _)| c == l))
}

/// `layersOf`: the layers the picked keys are on.
pub fn layers_of_refs<'a>(refs: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in refs {
        let id = match parse_ref(r) {
            Some(ParsedRef::Cel { layer_id, .. } | ParsedRef::Fx { layer_id, .. } | ParsedRef::Prop { layer_id, .. }) => layer_id,
            None => continue,
        };
        add(&mut out, id);
    }
    out
}

fn is_integer(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0
}

/// `planCels`: new starts and lengths for a layer's cels when some of them move, or None when they'd run into each other.
fn plan_cels(layer: &Value, chosen: &[String], map: &dyn Fn(f64) -> f64) -> Option<Vec<(f64, f64)>> {
    let cs = cels_of(layer);
    let starts: Vec<f64> = cs.iter().map(|c| if chosen.iter().any(|i| i == id_of(c)) { map(start_of(c)) } else { start_of(c) }).collect();
    for i in 0..starts.len() {
        if !is_integer(starts[i]) || starts[i] < 0.0 || starts[i] >= MAX_LENGTH {
            return None;
        }
        if i > 0 && starts[i] <= starts[i - 1] {
            return None;
        }
    }
    Some(
        cs.iter()
            .enumerate()
            .map(|(i, c)| {
                let touches = i + 1 < cs.len() && end_of(c) == start_of(&cs[i + 1]);
                let mut length = length_of(c);
                if touches {
                    length = starts[i + 1] - starts[i];
                } else if i + 1 == cs.len() && flag(c, "autoHold") && chosen.iter().any(|x| x == id_of(c)) {
                    // The last drawing, carried on automatically to the end: it still ends where it did.
                    length = 1f64.max(end_of(c) - starts[i]);
                }
                if i + 1 < cs.len() {
                    length = length.min(starts[i + 1] - starts[i]);
                }
                (starts[i], 1f64.max(length))
            })
            .collect(),
    )
}

/// `planFx`.
fn plan_fx(frames: &[f64], chosen: &[f64], map: &dyn Fn(f64) -> f64) -> Option<Vec<f64>> {
    let next: Vec<f64> = frames.iter().map(|&fr| if chosen.contains(&fr) { map(fr) } else { fr }).collect();
    if next.iter().any(|&fr| !is_integer(fr) || fr < 0.0 || fr >= MAX_LENGTH) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    if !next.iter().all(|fr| seen.insert(fr.to_bits())) {
        return None;
    }
    Some(next)
}

fn effect_keys<'a>(layer: &'a Value, effect_id: &str) -> Option<&'a [Value]> {
    let e = list(layer, "effects").iter().find(|x| id_of(x) == effect_id)?;
    e.get("keys").and_then(Value::as_array).map(Vec::as_slice)
}

/// `retimeKeys`: moves the picked keys to `map(frame)`. Returns the refs they have afterwards (effect keys are named by their
/// frame, so theirs change), or the reason when nothing moved or the keys would collide (the document is left alone then; an empty
/// reason is just "nothing moved").
pub fn retime_keys(d: &mut Draft, refs: &[&str], map: &dyn Fn(f64) -> f64) -> Result<Vec<KeyRef>, String> {
    let picked = pick(refs.iter().copied());
    if mixed(&picked) {
        return Err(MIXED_KEYS.into());
    }
    let prop_plan = plan_prop_edits(d.doc(), &picked.props, Some(map))?;
    let collide = || "Those keys would land on other keys there.".to_string();
    let mut cel_plans: Vec<(usize, Vec<(f64, f64)>, Vec<String>)> = Vec::new();
    for (layer_id, ids) in &picked.cels {
        let Some(li) = layer_index(d.doc(), layer_id) else { continue };
        let plan = plan_cels(&d.doc()["layers"][li], ids, map).ok_or_else(String::new)?;
        cel_plans.push((li, plan, ids.clone()));
    }
    // (layer index, effect index, the keys' new frames)
    let mut fx_plans: Vec<(usize, usize, Vec<f64>)> = Vec::new();
    for (layer_id, by_effect) in &picked.fx {
        let Some(li) = layer_index(d.doc(), layer_id) else { continue };
        for (effect_id, frames) in by_effect {
            let layer = &d.doc()["layers"][li];
            let Some(ei) = list(layer, "effects").iter().position(|x| id_of(x) == *effect_id) else { continue };
            let Some(keys) = effect_keys(layer, effect_id) else { continue };
            let plan = plan_fx(&keys.iter().map(|k| f(k, "frame")).collect::<Vec<_>>(), frames, map).ok_or_else(|| collide())?;
            fx_plans.push((li, ei, plan));
        }
    }
    let mut changed = false;
    let mut furthest = 0f64;
    let mut out: Vec<KeyRef> = Vec::new();
    for (li, plan, ids) in &cel_plans {
        let mut layer = d.doc()["layers"][*li].clone();
        let lid = id_of(&layer).to_string();
        for (c, p) in cels_mut(&mut layer).iter_mut().zip(plan) {
            if start_of(c) != p.0 || length_of(c) != p.1 {
                changed = true;
            }
            set_num(c, "start", p.0);
            set_num(c, "length", p.1);
            furthest = furthest.max(end_of(c));
            if ids.iter().any(|i| i == id_of(c)) {
                out.push(cel_ref(&lid, id_of(c)));
            }
        }
        if let Some(slot) = d.at(&layer_path(*li)) {
            *slot = layer;
        }
    }
    for (layer_id, by_effect) in &picked.fx {
        let Some(layer) = crate::doc::find_layer(d.doc(), Some(layer_id)) else { continue };
        for (effect_id, frames) in by_effect {
            let keys = effect_keys(layer, effect_id);
            for &fr in frames {
                if keys.is_some_and(|ks| ks.iter().any(|k| f(k, "frame") == fr)) {
                    out.push(fx_ref(layer_id, effect_id, map(fr)));
                }
            }
        }
    }
    for (li, ei, frames) in &fx_plans {
        let mut layer = d.doc()["layers"][*li].clone();
        if let Some(Value::Array(effects)) = layer.get_mut("effects") {
            if let Some(Value::Array(keys)) = effects[*ei].get_mut("keys") {
                for (k, fr) in keys.iter_mut().zip(frames) {
                    if f(k, "frame") != *fr {
                        changed = true;
                    }
                    set_num(k, "frame", *fr);
                    furthest = furthest.max(*fr + 1.0);
                }
                keys.sort_by(|a, b| f(a, "frame").partial_cmp(&f(b, "frame")).unwrap_or(std::cmp::Ordering::Equal));
            }
        }
        if let Some(slot) = d.at(&layer_path(*li)) {
            *slot = layer;
        }
    }
    if prop_plan.changed {
        changed = true;
        out.extend(apply_prop_edits(d, &prop_plan));
        furthest = furthest.max(furthest_of(d.doc(), &prop_plan));
    }
    if !changed {
        return Err(String::new());
    }
    edit::ensure_length(d, furthest);
    Ok(out)
}

/// `firstFrameOf`: the earliest frame among the picked keys.
pub fn first_frame_of(doc: &Value, refs: &[&str]) -> Option<f64> {
    let mut first: Option<f64> = None;
    for r in refs {
        let Some(p) = parse_ref(r) else { continue };
        let (lid, fr) = match &p {
            ParsedRef::Fx { layer_id, frame, .. } => (layer_id, Some(*frame)),
            ParsedRef::Cel { layer_id, cel_id } => (layer_id, crate::doc::find_layer(doc, Some(layer_id)).and_then(|l| cels_of(l).iter().find(|c| id_of(c) == cel_id)).map(start_of)),
            ParsedRef::Prop { layer_id, cel_id, .. } => (layer_id, crate::doc::find_layer(doc, Some(layer_id)).and_then(|l| cels_of(l).iter().find(|c| id_of(c) == cel_id)).map(start_of)),
        };
        if crate::doc::find_layer(doc, Some(lid)).is_none() {
            continue;
        }
        if let Some(fr) = fr {
            if first.is_none_or(|x| fr < x) {
                first = Some(fr);
            }
        }
    }
    first
}

/// `canShift`: can the picked keys all move by `by` frames without running into anything?
pub fn can_shift(doc: &Value, refs: &[&str], by: f64) -> bool {
    let picked = pick(refs.iter().copied());
    let map = move |fr: f64| fr + by;
    if mixed(&picked) || (!picked.props.is_empty() && plan_prop_edits(doc, &picked.props, Some(&map)).is_err()) {
        return false;
    }
    for (layer_id, ids) in &picked.cels {
        if let Some(layer) = crate::doc::find_layer(doc, Some(layer_id)) {
            if plan_cels(layer, ids, &map).is_none() {
                return false;
            }
        }
    }
    for (layer_id, by_effect) in &picked.fx {
        let Some(layer) = crate::doc::find_layer(doc, Some(layer_id)) else { continue };
        for (effect_id, frames) in by_effect {
            if let Some(keys) = effect_keys(layer, effect_id) {
                if plan_fx(&keys.iter().map(|k| f(k, "frame")).collect::<Vec<_>>(), frames, &map).is_none() {
                    return false;
                }
            }
        }
    }
    true
}

/// `clampShift`: the furthest the keys can go toward `by` (stopping before they'd bump into a key that isn't moving).
pub fn clamp_shift(doc: &Value, refs: &[&str], by: f64) -> f64 {
    let mut d = by;
    while d != 0.0 {
        if can_shift(doc, refs, d) {
            return d;
        }
        d -= d.signum();
    }
    0.0
}

/// `scaleMap`: where a frame lands when the picked keys are stretched by `factor` from `anchor`.
pub fn scale_map(anchor: f64, factor: f64) -> impl Fn(f64) -> f64 {
    move |fr| anchor + edit::jround((fr - anchor) * factor)
}

/// `removeKeys`: takes the picked keys away. A drawing's frames go to the drawing before it when that one ran right up to it (it
/// holds on over them), otherwise they become empty. Returns Ok(true) when something went, Err(why) for the refusal words.
pub fn remove_keys(d: &mut Draft, refs: &[&str]) -> Result<bool, String> {
    let picked = pick(refs.iter().copied());
    let mut changed = false;
    // Property keys first: each only resets its own row to the key before it.
    let mut why: Option<String> = None;
    if !picked.props.is_empty() {
        match plan_prop_edits(d.doc(), &picked.props, None) {
            Err(w) => {
                if picked.cels.is_empty() && picked.fx.is_empty() {
                    return Err(w);
                }
                why = Some(w);
            }
            Ok(plan) if plan.changed => {
                apply_prop_edits(d, &plan);
                changed = true;
            }
            Ok(_) => {}
        }
    }
    for (layer_id, ids) in &picked.cels {
        let Some(li) = layer_index(d.doc(), layer_id) else { continue };
        let mut layer = d.doc()["layers"][li].clone();
        let mut keep: Vec<Value> = Vec::new();
        for c in cels_of(&layer) {
            if !ids.iter().any(|i| i == id_of(c)) {
                keep.push(c.clone());
                continue;
            }
            changed = true;
            if let Some(prev) = keep.last_mut() {
                if end_of(prev) == start_of(c) {
                    let l = length_of(prev) + length_of(c);
                    set_num(prev, "length", l);
                }
            }
        }
        set_val(&mut layer, "cels", Value::Array(keep));
        if let Some(slot) = d.at(&layer_path(li)) {
            *slot = layer;
        }
    }
    for (layer_id, by_effect) in &picked.fx {
        let Some(li) = layer_index(d.doc(), layer_id) else { continue };
        let mut layer = d.doc()["layers"][li].clone();
        for (effect_id, frames) in by_effect {
            let Some(Value::Array(effects)) = layer.get_mut("effects") else { continue };
            let Some(e) = effects.iter_mut().find(|x| id_of(x) == effect_id) else { continue };
            let Some(Value::Array(keys)) = e.get("keys").cloned().map(|k| k) else { continue };
            let before = keys.len();
            let kept: Vec<Value> = keys.into_iter().filter(|k| !frames.contains(&f(k, "frame"))).collect();
            if kept.len() != before {
                changed = true;
            }
            // One key left is a still value, not an animation: fold it back into the effect's settings.
            if kept.len() < 2 {
                if let Some(first) = kept.first() {
                    if let (Some(Value::Object(vals)), Some(Value::Object(from))) = (e.get_mut("values"), first.get("values")) {
                        for (k, v) in from {
                            vals.insert(k.clone(), v.clone());
                        }
                    }
                }
                del(e, "keys");
            } else {
                set_val(e, "keys", Value::Array(kept));
            }
        }
        if let Some(slot) = d.at(&layer_path(li)) {
            *slot = layer;
        }
    }
    if changed {
        prune_drawings(d);
    }
    match (changed, why) {
        (false, Some(w)) => Err(w),
        _ => Ok(changed),
    }
}

#[allow(dead_code)]
fn _words() -> (String, &'static str) {
    (num_to_string(0.0), s_or_empty(&Value::Null, "x"))
}
