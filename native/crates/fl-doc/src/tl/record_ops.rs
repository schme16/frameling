//! Record a move, on the document (`src/symbols/recording.ts`): turns a plan from `record_motion` into keys with in-betweens (or two keys
//! and a path) on the layer, starting at the playhead. `apply_recording` is a plain function on a draft, like `apply_motion`; the live part (the
//! thing following the hand while you drag) is below it. One undo step called "Record a move". Held to today's by `goldens/timeline-edit`
//! (`script-record-*`).

use serde_json::{json, Value};

use super::motions::{cel_end, layer_value, motion_problem_with, pixel_drawing_ids, prepare, put_layer, Where};
use super::ops::Ops;
use super::pixels;
use super::symbols_make::Blocks;
use super::*;
use crate::doc::{find_layer, uid};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::jv::{f, list, num, s_or_empty};
use crate::record_motion::{plan_move, stage_scale, Keep, MovePlan, Sample};
use crate::shape_kinds::ShapeKinds;

/// When the recording runs over drawings later on the layer: take their place, or move them along (`record.room`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordRoom {
    Replace,
    Push,
}

impl RecordRoom {
    pub fn from_choice(v: &str) -> RecordRoom {
        if v == "push" { RecordRoom::Push } else { RecordRoom::Replace }
    }
}

/// What a recording made.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub start: f64,
    pub frames: f64,
    pub keys: usize,
    pub instance_ids: Vec<String>,
    pub wrapped: bool,
    pub layer_id: String,
}

/// `runsOver`: true when a move of this plan would run over keys later on the layer, so there is something to ask.
pub fn runs_over(doc: &Value, w: &Where, plan: &MovePlan) -> bool {
    let Some(layer) = find_layer(doc, Some(&w.layer_id)).filter(|l| crate::jv::s(l, "kind") == Some("vector")) else { return false };
    list(layer, "cels").iter().any(|c| f(c, "start") > w.frame && f(c, "start") <= w.frame + plan.frames)
}

/// `applyRecording`: adds the recorded move to the layer.
#[allow(clippy::too_many_arguments)]
pub fn apply_recording(d: &mut Draft, cx: &mut Cx, kinds: &ShapeKinds, blocks: &Blocks, w: &Where, plan: &MovePlan, room: RecordRoom, face: bool) -> Result<Recorded, String> {
    let prep = prepare(d, cx, kinds, blocks, w, true)?;
    let start = prep.start;
    let (li, mut layer) = layer_value(d, &prep.layer_id).ok_or("Add a layer first, then draw something to move.")?;
    let mut cel = list(&layer, "cels").iter().find(|c| id_of(c) == prep.cel_id).cloned().ok_or("Draw something first (or go to a frame with a drawing), then record its move.")?;
    let last_frame = start + plan.frames;
    del(&mut cel, "tween");
    // Keys later on the layer that the move runs over.
    let in_way: Vec<Value> = list(&layer, "cels").iter().filter(|c| id_of(c) != prep.cel_id && f(c, "start") > start && f(c, "start") <= last_frame).cloned().collect();
    let mut rest_end = cel_end(&cel).max(last_frame + 1.0);
    // The held key goes back into the list without its old in-between before the rest is worked out.
    if let Some(slot) = cels_mut(&mut layer).iter_mut().find(|c| id_of(c) == prep.cel_id) {
        *slot = cel.clone();
    }
    if !in_way.is_empty() {
        if room == RecordRoom::Push {
            let from = f(&in_way[0], "start");
            let by = last_frame + 1.0 - from;
            for c in cels_mut(&mut layer).iter_mut() {
                if id_of(c) != prep.cel_id && f(c, "start") >= from {
                    let st = f(c, "start");
                    set_num(c, "start", st + by);
                }
            }
        } else {
            rest_end = in_way.iter().map(cel_end).fold(rest_end, f64::max);
            let gone: Vec<&str> = in_way.iter().map(id_of).collect();
            cels_mut(&mut layer).retain(|c| !gone.contains(&id_of(c)));
            let after = list(&layer, "cels").iter().filter(|c| f(c, "start") > last_frame).map(|c| f(c, "start")).fold(f64::INFINITY, f64::min);
            if after.is_finite() {
                rest_end = rest_end.min(after);
            }
        }
    }

    let pristine = fl_format::packed::drawing_cloned(d.doc(), prep.base_id.as_str()).unwrap_or(Value::Null);
    let idx: Vec<usize> = prep.targets.iter().map(|t| list(&pristine, "shapes").iter().position(|x| id_of(x) == t).unwrap_or(0)).collect();
    let rests: Vec<Value> = idx.iter().map(|&i| list(&pristine, "shapes")[i]["transform"].clone()).collect();
    let keys = &plan.keys;
    let mut cels: Vec<Value> = Vec::new();
    for (ki, k) in keys.iter().enumerate() {
        let mut dr = if ki == 0 { pristine.clone() } else { clone_drawing(&pristine, &mut cx.copies) };
        for (t, &i) in idx.iter().enumerate() {
            if let Some(sh) = dr.get_mut("shapes").and_then(|a| a.get_mut(i)) {
                let mut tr = rests[t].clone();
                tr["x"] = num(f(&rests[t], "x") + k.x);
                tr["y"] = num(f(&rests[t], "y") + k.y);
                sh["transform"] = tr;
            }
        }
        let dr_id = id_of(&dr).to_string();
        if ki == 0 {
            if let Some(slot) = d.at(&crate::path!["drawings", prep.base_id.as_str()]) {
                *slot = dr;
            }
        } else {
            add_drawing(d, dr);
        }
        let last = ki == keys.len() - 1;
        let at = start + k.frame;
        let end = if last { rest_end } else { start + keys[ki + 1].frame };
        let mut c = json!({"id": if ki == 0 { prep.cel_id.clone() } else { uid("c") }, "start": num(at), "length": num(end - at), "drawingId": dr_id});
        if !last && keys[ki + 1].frame - k.frame > 1.0 {
            c["tween"] = json!({"ease": k.ease});
        }
        cels.push(c);
    }
    if let (Some((points, ease)), true) = (&plan.path, cels.len() > 1) {
        // Absolute stage points: the path is relative to the start, so it begins on the first thing's own place.
        let (ox, oy) = (f(&rests[0], "x"), f(&rests[0], "y"));
        let mv = |x: f64, y: f64| json!({"x": num(x + ox), "y": num(y + oy)});
        let pts: Vec<Value> = points
            .iter()
            .map(|p| {
                let mut o = mv(p.x, p.y);
                if let Some(c) = p.c1 {
                    o["c1"] = mv(c.x, c.y);
                }
                if let Some(c) = p.c2 {
                    o["c2"] = mv(c.x, c.y);
                }
                o
            })
            .collect();
        cels[0]["tween"] = json!({"ease": ease, "path": {"points": pts, "orient": face}});
    }
    {
        let all = cels_mut(&mut layer);
        let at = all.iter().position(|c| id_of(c) == prep.cel_id).unwrap_or(0);
        all.splice(at..at + 1, cels);
        sort_cels(all);
    }
    let longest = list(&layer, "cels").iter().map(cel_end).fold(f(d.doc(), "length"), f64::max);
    put_layer(d, li, layer);
    if longest > f(d.doc(), "length") {
        d.put_key(&[], "length", Some(num(longest)));
    }
    if !in_way.is_empty() && room == RecordRoom::Replace {
        prune_drawings(d);
    }
    Ok(Recorded { start, frames: plan.frames, keys: keys.len(), instance_ids: prep.targets.clone(), wrapped: prep.wrapped, layer_id: prep.layer_id })
}

/// The playhead, layer and picked things before recording started.
#[derive(Clone, Debug, Default)]
pub struct SavedUi {
    pub frame: f64,
    pub active_layer_id: Option<String>,
    pub selection: Vec<String>,
}

/// Detail, Keep and Face as set (`recordDetail`, `recordKeep`, `recordFace`).
#[derive(Clone, Copy, Debug)]
pub struct RecordSet {
    pub detail: f64,
    pub keep: Keep,
    pub face: bool,
}

/// What the bar over the canvas knows about the recording just made (`Take`).
#[derive(Clone, Debug)]
pub struct Take {
    pub samples: Vec<Sample>,
    pub where_: Where,
    pub start: f64,
    /// The history step the result is, so the bar only shows while that is still the latest thing done.
    pub undo_id: Option<u64>,
    pub keys: usize,
    pub frames: f64,
    pub ui: SavedUi,
}

/// Why a take was not made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TakeError {
    /// The hand was too quick to catch.
    TooQuick,
    Why(String),
}

// ---------------------------------------------------------------- live: the thing follows the hand while you drag

/// What a drag in progress holds on to (`Live`).
#[derive(Clone, Debug)]
pub struct Live {
    pub layer_id: String,
    pub cel_id: String,
    pub targets: Vec<String>,
    /// Where each target stood before the drag.
    pub rests: Vec<(f64, f64)>,
    pub start: f64,
    /// The frame the next drawing on the layer starts at (infinity: none).
    pub next: f64,
}

impl<'a> Ops<'a> {
    fn blocks_for(&self, w: &Where) -> Blocks {
        pixel_drawing_ids(self.store.doc(), w)
            .into_iter()
            .filter_map(|id| {
                let b = pixels::block_of(self.store.doc()["drawings"].get(&id)?, &self.store.blobs);
                Some((id, b))
            })
            .collect()
    }

    /// Why a move can't be recorded here, in plain words, or None (`motionProblem` with `allowTween`).
    pub fn record_problem(&self, w: &Where) -> Option<&'static str> {
        motion_problem_with(self.store.doc(), w, true)
    }

    /// `beginLive`: gets the key ready and makes it follow the hand. Err (with the reason) when there is nothing to move.
    pub fn begin_live(&mut self, kinds: &ShapeKinds, w: &Where) -> Result<Live, String> {
        let blocks = self.blocks_for(w);
        let mut out: Option<Result<Live, String>> = None;
        self.plain("Record a move", None, |d, cx| {
            out = Some((|| {
                let p = prepare(d, cx, kinds, &blocks, w, true)?;
                let (li, mut layer) = layer_value(d, &p.layer_id).ok_or("Draw something first, then record its move.")?;
                // While performing, the held drawing is what moves, so an old move on it steps aside (it is put back at the end).
                if let Some(c) = cels_mut(&mut layer).iter_mut().find(|c| id_of(c) == p.cel_id) {
                    del(c, "tween");
                }
                let next = {
                    let cel = list(&layer, "cels").iter().find(|c| id_of(c) == p.cel_id).cloned().unwrap_or(Value::Null);
                    super::motions::next_start(&layer, &cel)
                };
                put_layer(d, li, layer);
                let drawing = fl_format::packed::drawing_cloned(d.doc(), p.base_id.as_str()).unwrap_or(Value::Null);
                let drawing = &drawing;
                let rests = p
                    .targets
                    .iter()
                    .map(|t| list(drawing, "shapes").iter().find(|x| id_of(x) == t).map_or((0.0, 0.0), |s| (f(&s["transform"], "x"), f(&s["transform"], "y"))))
                    .collect();
                Ok(Live { layer_id: p.layer_id.clone(), cel_id: p.cel_id.clone(), targets: p.targets.clone(), rests, start: p.start, next })
            })());
        });
        out.unwrap_or_else(|| Err(String::new())).map_err(|why: String| if why.is_empty() { "Draw something first, then record its move.".to_string() } else { why })
    }

    /// `moveLive`: moves what is being recorded by (dx, dy) from where it started, and keeps its drawing on show up to `frame`.
    pub fn move_live(&mut self, live: &Live, dx: f64, dy: f64, frame: f64) {
        let live = live.clone();
        self.plain("Record a move", Some("record-live".into()), move |d, _| {
            let Some(li) = layer_index(d.doc(), &live.layer_id) else { return };
            let Some(cel) = list(&d.doc()["layers"][li], "cels").iter().find(|c| id_of(c) == live.cel_id).cloned() else { return };
            let did = s_or_empty(&cel, "drawingId").to_string();
            let Some(mut drawing) = fl_format::packed::drawing_cloned(d.doc(), &did).filter(|x| crate::jv::s(x, "kind") == Some("vector")) else { return };
            for (i, t) in live.targets.iter().enumerate() {
                if let Some(s) = drawing.get_mut("shapes").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|x| id_of(x) == t)) {
                    s["transform"]["x"] = num(live.rests[i].0 + dx);
                    s["transform"]["y"] = num(live.rests[i].1 + dy);
                }
            }
            if let Some(slot) = d.at(&crate::path!["drawings", did.as_str()]) {
                *slot = drawing;
            }
            let want = (frame - f(&cel, "start") + 1.0).min(live.next - f(&cel, "start"));
            let (_, mut layer) = layer_value(d, &live.layer_id).unwrap();
            if let Some(c) = cels_mut(&mut layer).iter_mut().find(|c| id_of(c) == live.cel_id) {
                if want > f(c, "length") {
                    set_num(c, "length", want);
                }
                let end = f(c, "start") + f(c, "length");
                put_layer(d, li, layer);
                if end > f(d.doc(), "length") {
                    d.put_key(&[], "length", Some(num(end)));
                }
            }
        });
    }

    /// `commitTake` (the change half): turns the readings into keys with the Detail and Keep given, as one undo step, and takes the playhead
    /// and the picked thing there. The room to make is what was answered (see `runs_over`), or the usual.
    pub fn commit_take(&mut self, kinds: &ShapeKinds, samples: &[Sample], w: &Where, saved: &SavedUi, set: &RecordSet, room: RecordRoom) -> Result<Take, TakeError> {
        let Some(plan) = self.take_plan(samples, set.detail, set.keep) else { return Err(TakeError::TooQuick) };
        let blocks = self.blocks_for(w);
        let mut out: Option<Result<Recorded, String>> = None;
        self.plain("Record a move", None, |d, cx| out = Some(apply_recording(d, cx, kinds, &blocks, w, &plan, room, set.face)));
        let made = out.ok_or_else(|| TakeError::Why(String::new()))?.map_err(TakeError::Why)?;
        self.store.set_ui(crate::store::UiPatch { frame: Some(made.start), active_layer_id: Some(Some(made.layer_id.clone())), selection: Some(made.instance_ids.clone()), playing: Some(false), ..Default::default() });
        Ok(Take { samples: samples.to_vec(), where_: w.clone(), start: made.start, undo_id: self.store.history_ids().0, keys: made.keys, frames: made.frames, ui: saved.clone() })
    }

    /// `takeIsLatest`: is the take's result still the latest step, so tidying it is safe?
    pub fn take_is_latest(&self, t: &Take) -> bool {
        t.undo_id.is_some() && self.store.history_ids().0 == t.undo_id
    }

    /// `retune`: redoes the take with the Detail and Keep as they are now (the last result is taken back first).
    pub fn retune(&mut self, kinds: &ShapeKinds, t: &Take, set: &RecordSet, room: RecordRoom) -> Option<Result<Take, TakeError>> {
        if !self.take_is_latest(t) {
            return None;
        }
        self.store.undo();
        Some(self.commit_take(kinds, &t.samples, &t.where_, &t.ui, set, room))
    }

    /// `recordAgain`: takes the last recording back and leaves things ready to record again.
    pub fn record_again(&mut self, t: Option<&Take>) {
        if let Some(t) = t.filter(|t| self.take_is_latest(t)) {
            self.store.undo();
            self.store.set_ui(crate::store::UiPatch { frame: Some(t.start), active_layer_id: Some(t.ui.active_layer_id.clone()), selection: Some(t.ui.selection.clone()), playing: Some(false), ..Default::default() });
        }
    }

    /// `backTo`: undoes what was done live, back to a mark made by `store.history_ids().0`.
    pub fn back_to(&mut self, mark: Option<u64>) {
        let mut guard = 5000;
        while self.store.history_ids().0 != mark && self.store.can_undo() && guard > 0 {
            self.store.undo();
            guard -= 1;
        }
    }

    /// What a take of these readings would be, to ask about room before it is made.
    pub fn take_plan(&self, samples: &[Sample], detail: f64, keep: Keep) -> Option<MovePlan> {
        let doc = self.store.doc();
        plan_move(samples, f(doc, "fps"), detail, keep, stage_scale(f(doc, "width"), f(doc, "height")))
    }
}
