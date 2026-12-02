//! One-click motions (`src/core/motions.ts` and `src/symbols/motions.ts`, `motion-ops.ts`): Make it bounce, wobble, float, pop in, shake and
//! fade in. A motion is a short list of poses, each an offset from where the thing already is, with the easing to the next; it always
//! ends back at rest, so it can loop and leaves the drawing as it was found. `apply_motion` turns the poses into keys with in-betweens on
//! the layer from the playhead, on what is picked (symbols move as they are, plain shapes and pixel art become a symbol first) or the
//! whole drawing. One undo step, called "Make it <word>". Held to today's by `goldens/timeline-edit`.

use serde_json::{json, Value};

use super::ops::Ops;
use super::pixels;
use super::symbols_make::{make_pixel_symbol, make_symbol, pixel_key_at, Blocks};
use super::*;
use crate::doc::{cel_at, find_layer, layers, uid};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::jv::{f, list, num, s, s_or_empty, truthy};
use crate::shape_kinds::ShapeKinds;
use crate::symbols::{free_symbol_name, is_instance, symbol_content};

/// The six motions, in the order the menu lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionId {
    Bounce,
    Wobble,
    Float,
    PopIn,
    Shake,
    FadeIn,
}

pub const MOTION_IDS: [MotionId; 6] = [MotionId::Bounce, MotionId::Wobble, MotionId::Float, MotionId::PopIn, MotionId::Shake, MotionId::FadeIn];

impl MotionId {
    /// The word the commands and the document use (`motion.<id>`).
    pub fn id(self) -> &'static str {
        match self {
            MotionId::Bounce => "bounce",
            MotionId::Wobble => "wobble",
            MotionId::Float => "float",
            MotionId::PopIn => "popIn",
            MotionId::Shake => "shake",
            MotionId::FadeIn => "fadeIn",
        }
    }

    pub fn from_id(id: &str) -> Option<MotionId> {
        MOTION_IDS.into_iter().find(|m| m.id() == id)
    }

    /// The name in plain words, as on the menu.
    pub fn label(self) -> &'static str {
        match self {
            MotionId::Bounce => "Bounce",
            MotionId::Wobble => "Wobble",
            MotionId::Float => "Float",
            MotionId::PopIn => "Pop in",
            MotionId::Shake => "Shake",
            MotionId::FadeIn => "Fade in",
        }
    }

    pub fn seconds(self) -> f64 {
        match self {
            MotionId::Bounce | MotionId::Wobble => 0.8,
            MotionId::Float => 2.0,
            MotionId::PopIn => 0.4,
            MotionId::Shake => 0.5,
            MotionId::FadeIn => 0.6,
        }
    }
}

/// A pose: how far from rest, at `at` (0 to 1) of the way through, easing into the next pose.
#[derive(Clone, Debug)]
pub struct Pose {
    pub at: f64,
    pub dx: f64,
    pub dy: f64,
    /// Multiplies the rest scale.
    pub sx: f64,
    pub sy: f64,
    /// Added to the rest turn, degrees.
    pub rot: f64,
    /// Multiplies the rest opacity.
    pub op: f64,
    pub ease: &'static str,
}

fn pose(at: f64, ease: &'static str) -> Pose {
    Pose { at, dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, op: 1.0, ease }
}

/// The poses of a motion for something `w` by `h` stage pixels big. The last one is always rest (`motionPoses`).
pub fn motion_poses(id: MotionId, w: f64, h: f64) -> Vec<Pose> {
    let m = w.min(h);
    let size = 8f64.max(if m.is_finite() && m != 0.0 { m } else { 0.0 });
    match id {
        MotionId::Bounce => {
            let up = 12f64.max(h * 0.6);
            vec![
                pose(0.0, "easeOut"),
                Pose { sx: 1.08, sy: 0.92, ..pose(0.12, "easeOut") },
                Pose { dy: -up, sx: 0.95, sy: 1.06, ..pose(0.45, "easeIn") },
                Pose { sx: 1.15, sy: 0.85, ..pose(0.75, "easeOut") },
                pose(1.0, "linear"),
            ]
        }
        MotionId::Wobble => vec![
            pose(0.0, "easeInOut"),
            Pose { rot: -12.0, ..pose(0.2, "easeInOut") },
            Pose { rot: 9.0, ..pose(0.4, "easeInOut") },
            Pose { rot: -5.0, ..pose(0.6, "easeInOut") },
            Pose { rot: 2.0, ..pose(0.8, "easeInOut") },
            pose(1.0, "linear"),
        ],
        MotionId::Float => vec![pose(0.0, "easeInOut"), Pose { dy: -(4f64.max(size * 0.15)), ..pose(0.5, "easeInOut") }, pose(1.0, "linear")],
        MotionId::PopIn => vec![Pose { sx: 0.3, sy: 0.3, op: 0.0, ..pose(0.0, "backOut") }, pose(1.0, "linear")],
        MotionId::Shake => {
            let amp = 3f64.max(size * 0.08);
            let swing = [-1.0, 1.0, -0.75, 0.75, -0.4, 0.4];
            let mut v = vec![pose(0.0, "easeInOut")];
            v.extend(swing.iter().enumerate().map(|(i, m)| Pose { dx: m * amp, ..pose((i + 1) as f64 / (swing.len() + 1) as f64, "easeInOut") }));
            v.push(pose(1.0, "linear"));
            v
        }
        MotionId::FadeIn => vec![Pose { op: 0.0, ..pose(0.0, "easeOut") }, pose(1.0, "linear")],
    }
}

/// How many frames a motion takes at `fps` (enough for each pose to get its own frame).
pub fn motion_frames(id: MotionId, fps: f64) -> f64 {
    let poses = motion_poses(id, 100.0, 100.0);
    ((poses.len() - 1) as f64).max((id.seconds() * fps).round())
}

/// A key of a motion: the frame it lands on (from the start), the easing to the next, and the instance's pose there.
pub struct Key {
    pub frame: f64,
    pub ease: &'static str,
    pub transform: Value,
    pub opacity: f64,
}

/// The keys for a motion `frames` long, from a rest transform and opacity (`motionKeys`).
pub fn motion_keys(id: MotionId, rest_transform: &Value, rest_opacity: f64, w: f64, h: f64, frames: f64) -> Vec<Key> {
    let poses = motion_poses(id, w, h);
    let n = ((poses.len() - 1) as f64).max(frames.round());
    let mut out = Vec::new();
    let mut last = -1.0f64;
    for (i, p) in poses.iter().enumerate() {
        let left = (poses.len() - 1 - i) as f64;
        let fr = (n - left).min((last + 1.0).max((p.at * n).round()));
        last = fr;
        let mut t = rest_transform.clone();
        let g = |k: &str, d: f64| rest_transform.get(k).and_then(Value::as_f64).unwrap_or(d);
        t["x"] = num(g("x", 0.0) + p.dx);
        t["y"] = num(g("y", 0.0) + p.dy);
        t["scaleX"] = num(g("scaleX", 1.0) * p.sx);
        t["scaleY"] = num(g("scaleY", 1.0) * p.sy);
        t["rotation"] = num(g("rotation", 0.0) + p.rot);
        out.push(Key { frame: fr, ease: p.ease, transform: t, opacity: 0f64.max(1f64.min(rest_opacity * p.op)) });
    }
    out
}

/// When the motion runs into the next drawing on the layer: make it quicker to fit, or move later drawings along (`motion.room`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    Squeeze,
    Push,
}

/// Where a motion goes: a layer, a frame, and what is picked there (nothing picked means the whole drawing).
#[derive(Clone, Debug)]
pub struct Where {
    pub layer_id: String,
    pub frame: f64,
    pub selection: Vec<String>,
}

/// What a motion did, for the screen to say.
#[derive(Clone, Debug)]
pub struct Made {
    pub start: f64,
    pub frames: f64,
    pub instance_ids: Vec<String>,
    pub wrapped: bool,
    pub layer_id: String,
}

const NOTHING_DRAWN: &str = "Draw something first (or go to a frame with a drawing), then make it move.";
const ALREADY_MOVING: &str = "This drawing is already moving (it has in-betweens). Pick a frame without them, or remove them first.";

pub(crate) fn cel_end(c: &Value) -> f64 {
    f(c, "start") + f(c, "length")
}

/// Why a motion can't go here, in plain words, or None when it can (`motionProblem`).
pub fn motion_problem(doc: &Value, w: &Where) -> Option<&'static str> {
    motion_problem_with(doc, w, false)
}

/// `motionProblem` with `allowTween`: a drawing that starts an in-between is fine when the playhead is on its key (Record a move works there).
pub fn motion_problem_with(doc: &Value, w: &Where, allow_tween: bool) -> Option<&'static str> {
    let Some(layer) = find_layer(doc, Some(&w.layer_id)) else { return Some("Add a layer first, then draw something to move.") };
    if truthy(layer.get("locked")) {
        return Some("This layer is locked. Unlock it in the timeline to animate it.");
    }
    if s(layer, "kind") == Some("pixel") {
        if cel_at(layer, w.frame).is_some_and(|i| list(layer, "cels")[i].get("tween").is_some_and(|t| truthy(Some(t)))) {
            return Some(ALREADY_MOVING);
        }
        return if pixel_key_at(doc, &w.layer_id, w.frame) { None } else { Some(NOTHING_DRAWN) };
    }
    if s(layer, "kind") != Some("vector") {
        return Some("One-click motions work on drawing layers.");
    }
    if truthy(layer.get("rig")) {
        return Some("This is the Bones layer. Pick the layer with your drawing on it.");
    }
    let cel = cel_at(layer, w.frame).map(|i| &list(layer, "cels")[i]);
    let d = cel.and_then(|c| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId")));
    let (Some(cel), Some(d)) = (cel, d) else { return Some(NOTHING_DRAWN) };
    let d = &*d;
    if s(d, "kind") != Some("vector") || list(d, "shapes").is_empty() {
        return Some(NOTHING_DRAWN);
    }
    if cel.get("tween").is_some_and(|t| truthy(Some(t))) && !(allow_tween && w.frame == f(cel, "start")) {
        return Some(ALREADY_MOVING);
    }
    None
}

/// The next drawing after the one at the playhead, on the same layer (where the motion would run into it).
pub(crate) fn next_start(layer: &Value, cel: &Value) -> f64 {
    list(layer, "cels").iter().find(|c| f(c, "start") >= cel_end(cel)).map_or(f64::INFINITY, |c| f(c, "start"))
}

/// True when the motion fits before the next drawing on the layer, so there is nothing to ask (`motionFits`).
pub fn motion_fits(doc: &Value, w: &Where, id: MotionId) -> bool {
    let Some(layer) = find_layer(doc, Some(&w.layer_id)) else { return true };
    let Some(ci) = cel_at(layer, w.frame) else { return true };
    w.frame + motion_frames(id, f(doc, "fps")) < next_start(layer, &list(layer, "cels")[ci])
}

/// Cels inside symbols that show this drawing (a key copied into a symbol).
fn shared_in_symbols(doc: &Value, cel_id: &str, drawing_id: &str) -> bool {
    let Some(syms) = doc.get("symbols").and_then(Value::as_object) else { return false };
    syms.keys().any(|id| symbol_content(doc, id).is_some_and(|c| c.layers.iter().any(|l| list(l, "cels").iter().any(|x| s_or_empty(x, "id") != cel_id && s_or_empty(x, "drawingId") == drawing_id))))
}

pub(crate) struct Prepared {
    pub(crate) layer_id: String,
    pub(crate) cel_id: String,
    pub(crate) base_id: String,
    pub(crate) targets: Vec<String>,
    pub(crate) wrapped: bool,
    pub(crate) start: f64,
}

pub(crate) fn layer_value(d: &Draft, layer_id: &str) -> Option<(usize, Value)> {
    let i = layer_index(d.doc(), layer_id)?;
    Some((i, d.doc()["layers"][i].clone()))
}

pub(crate) fn put_layer(d: &mut Draft, i: usize, l: Value) {
    if let Some(slot) = d.at(&layer_path(i)) {
        *slot = l;
    }
}

/// Gets the key at the playhead ready to be moved: a pixel key made into a symbol, a hold split so the move starts at the playhead, a
/// drawing shared with other frames given its own copy, and plain shapes made into a symbol (`prepareTargets`).
pub(crate) fn prepare(d: &mut Draft, cx: &mut Cx, kinds: &ShapeKinds, blocks: &Blocks, w: &Where, allow_tween: bool) -> Result<Prepared, String> {
    if let Some(why) = motion_problem_with(d.doc(), w, allow_tween) {
        return Err(why.into());
    }
    let mut w = w.clone();
    let layer_kind = s_or_empty(find_layer(d.doc(), Some(&w.layer_id)).unwrap(), "kind").to_string();
    let mut lifted = false;
    if layer_kind == "pixel" {
        let name = free_symbol_name(d.doc(), "Moving part");
        let made = make_pixel_symbol(d, cx, blocks, &w.layer_id, w.frame, Some(&name)).ok_or_else(|| NOTHING_DRAWN.to_string())?;
        w.layer_id = made.layer_id.clone();
        w.selection = vec![made.instance_id.clone()];
        lifted = true;
    }
    let (li, mut layer) = layer_value(d, &w.layer_id).ok_or_else(|| NOTHING_DRAWN.to_string())?;
    let ci = cel_at(&layer, w.frame).ok_or_else(|| NOTHING_DRAWN.to_string())?;
    let start = w.frame;
    let mut cel = list(&layer, "cels")[ci].clone();

    if start > f(&cel, "start") {
        // Start at the playhead: split a hold there. The held part keeps its look.
        let old_id = s_or_empty(&cel, "drawingId").to_string();
        let copy = clone_drawing(&fl_format::packed::drawing_cloned(d.doc(), old_id.as_str()).unwrap_or(Value::Null), &mut cx.copies);
        let copy_id = id_of(&copy).to_string();
        let before = fl_format::packed::drawing_cloned(d.doc(), old_id.as_str()).unwrap_or(Value::Null);
        let sel: Vec<&String> = w.selection.iter().collect();
        w.selection = list(&before, "shapes").iter().enumerate().flat_map(|(i, sh)| if sel.iter().any(|x| x.as_str() == s_or_empty(sh, "id")) { list(&copy, "shapes").get(i).map(|c| id_of(c).to_string()) } else { None }).collect();
        add_drawing(d, copy);
        let tail = json!({"id": uid("c"), "start": num(start), "length": num(cel_end(&cel) - start), "drawingId": copy_id});
        let first = f(&cel, "start");
        set_num(&mut cel, "length", start - first);
        if let Some(o) = cel.as_object_mut() {
            o.remove("autoHold");
        }
        {
            let cels = cels_mut(&mut layer);
            cels[ci] = cel.clone();
            cels.push(tail.clone());
            sort_cels(cels);
        }
        put_layer(d, li, layer.clone());
        cel = tail;
    } else {
        let did = s_or_empty(&cel, "drawingId").to_string();
        let others = layers(d.doc()).iter().any(|l| list(l, "cels").iter().any(|c| id_of(c) != id_of(&cel) && s_or_empty(c, "drawingId") == did)) || shared_in_symbols(d.doc(), id_of(&cel), &did);
        if others {
            // Another frame shows this same drawing: give this key its own copy, keeping the picked shapes' places.
            let old = fl_format::packed::drawing_cloned(d.doc(), did.as_str()).unwrap_or(Value::Null);
            let copy = clone_drawing(&old, &mut cx.copies);
            let copy_id = id_of(&copy).to_string();
            let sel: Vec<&String> = w.selection.iter().collect();
            w.selection = list(&old, "shapes").iter().enumerate().flat_map(|(i, sh)| if sel.iter().any(|x| x.as_str() == s_or_empty(sh, "id")) { list(&copy, "shapes").get(i).map(|c| id_of(c).to_string()) } else { None }).collect();
            add_drawing(d, copy);
            let cels = cels_mut(&mut layer);
            if let Some(c) = cels.iter_mut().find(|c| id_of(c) == id_of(&cel)) {
                set_val(c, "drawingId", Value::String(copy_id.clone()));
            }
            set_val(&mut cel, "drawingId", Value::String(copy_id));
            put_layer(d, li, layer.clone());
        }
    }

    // What moves: picked symbols as they are, picked plain shapes (or the whole drawing) made into one symbol.
    let base_id = s_or_empty(&cel, "drawingId").to_string();
    let base = fl_format::packed::drawing_cloned(d.doc(), base_id.as_str()).unwrap_or(Value::Null);
    let shapes = list(&base, "shapes");
    let sel: Vec<&String> = w.selection.iter().filter(|sid| shapes.iter().any(|x| s_or_empty(x, "id") == sid.as_str())).collect();
    let picked: Vec<&Value> = if sel.is_empty() { shapes.iter().collect() } else { shapes.iter().filter(|x| sel.iter().any(|i| i.as_str() == s_or_empty(x, "id"))).collect() };
    let loose: Vec<Value> = picked.iter().filter(|x| !is_instance(x)).map(|x| (*x).clone()).collect();
    let mut targets: Vec<String> = picked.iter().filter(|x| is_instance(x)).map(|x| id_of(x).to_string()).collect();
    let mut wrapped = lifted;
    if !loose.is_empty() {
        let origin = crate::shape_geom::shapes_bounds(d.doc(), kinds, &loose).map_or((0.0, 0.0), |b| (b.x + b.w / 2.0, b.y + b.h / 2.0));
        let ids: Vec<String> = loose.iter().map(|x| id_of(x).to_string()).collect();
        let name = free_symbol_name(d.doc(), "Moving part");
        if let Some(made) = make_symbol(d, &base_id, &ids, origin, Some(&name)) {
            targets.push(made.instance_id);
            wrapped = true;
        }
    }
    if targets.is_empty() {
        return Err("Select something to move first.".into());
    }
    Ok(Prepared { layer_id: w.layer_id, cel_id: id_of(&cel).to_string(), base_id, targets, wrapped, start })
}

/// Adds the motion (`applyMotion`). `room` says what to do when it runs into the next drawing.
pub fn apply_motion(d: &mut Draft, cx: &mut Cx, kinds: &ShapeKinds, blocks: &Blocks, w: &Where, id: MotionId, room: Room) -> Result<Made, String> {
    let prep = prepare(d, cx, kinds, blocks, w, false)?;
    let start = prep.start;
    let (li, mut layer) = layer_value(d, &prep.layer_id).ok_or("Add a layer first, then draw something to move.")?;
    let cel = list(&layer, "cels").iter().find(|c| id_of(c) == prep.cel_id).cloned().ok_or(NOTHING_DRAWN)?;

    // How long, and room for it.
    let fps = f(d.doc(), "fps");
    let mut frames = motion_frames(id, fps);
    let min_frames = (motion_poses(id, 1.0, 1.0).len() - 1) as f64;
    let next = next_start(&layer, &cel);
    if start + frames >= next {
        if room == Room::Squeeze && next - start - 1.0 >= min_frames {
            frames = next - start - 1.0;
        } else {
            // Move everything after it along, on this layer only.
            let by = start + frames + 1.0 - next;
            for c in cels_mut(&mut layer).iter_mut() {
                if f(c, "start") >= next {
                    let st = f(c, "start");
                    set_num(c, "start", st + by);
                }
            }
        }
    }
    let rest_end = cel_end(&cel).max(start + frames + 1.0);

    // The keys. Every target shares the frames (they depend only on the motion); each has its own rest pose.
    let pristine = fl_format::packed::drawing_cloned(d.doc(), prep.base_id.as_str()).unwrap_or(Value::Null);
    let idx: Vec<usize> = prep.targets.iter().map(|t| list(&pristine, "shapes").iter().position(|x| id_of(x) == t).unwrap_or(0)).collect();
    let plans: Vec<Vec<Key>> = idx
        .iter()
        .map(|&i| {
            let sh = &list(&pristine, "shapes")[i];
            let size = crate::shape_geom::symbol_bounds(d.doc(), kinds, s_or_empty(sh, "symbolId")).map_or((40.0, 40.0), |r| (r.w * sh["transform"]["scaleX"].as_f64().unwrap_or(1.0).abs(), r.h * sh["transform"]["scaleY"].as_f64().unwrap_or(1.0).abs()));
            motion_keys(id, &sh["transform"], sh.get("opacity").and_then(Value::as_f64).unwrap_or(1.0), size.0, size.1, frames)
        })
        .collect();
    let key_frames: Vec<f64> = plans[0].iter().map(|k| k.frame).collect();
    let old_tween = cel.get("tween").cloned().filter(|t| truthy(Some(t)));
    let mut cels: Vec<Value> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for (k, kf) in key_frames.iter().enumerate() {
        let mut dr = if k == 0 { pristine.clone() } else { clone_drawing(&pristine, &mut cx.copies) };
        for (t, &i) in idx.iter().enumerate() {
            let key = &plans[t][k];
            if let Some(sh) = dr.get_mut("shapes").and_then(|a| a.get_mut(i)) {
                sh["transform"] = key.transform.clone();
                sh["opacity"] = num(key.opacity);
                if k == 0 {
                    ids.push(id_of(sh).to_string());
                }
            }
        }
        let dr_id = id_of(&dr).to_string();
        if k == 0 {
            if let Some(slot) = d.at(&crate::path!["drawings", prep.base_id.as_str()]) {
                *slot = dr;
            }
        } else {
            add_drawing(d, dr);
        }
        let last = k == key_frames.len() - 1;
        let at = start + kf;
        let end = if last { rest_end } else { start + key_frames[k + 1] };
        let mut c = json!({"id": if k == 0 { prep.cel_id.clone() } else { uid("c") }, "start": num(at), "length": num(end - at), "drawingId": dr_id});
        if !last {
            c["tween"] = json!({"ease": plans[0][k].ease});
        } else if let Some(t) = &old_tween {
            c["tween"] = t.clone();
        }
        cels.push(c);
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
    Ok(Made { start, frames, instance_ids: ids, wrapped: prep.wrapped, layer_id: prep.layer_id })
}

/// The pixel block a motion may need: what the caller reads out of the store's bytes before the edit starts.
pub fn pixel_drawing_ids(doc: &Value, w: &Where) -> Vec<String> {
    let Some(l) = find_layer(doc, Some(&w.layer_id)).filter(|l| s(l, "kind") == Some("pixel")) else { return Vec::new() };
    cel_at(l, w.frame).map(|i| s_or_empty(&list(l, "cels")[i], "drawingId").to_string()).into_iter().collect()
}

impl<'a> Ops<'a> {
    /// `makeMotion` (the change half): the motion on the layer at the frame, as one undo step called "Make it <word>". The reasons it can't
    /// are plain sentences. Where to go afterwards (the playhead, the picked symbols) is set on the store's view, as `make_tween` does.
    pub fn make_motion(&mut self, kinds: &ShapeKinds, id: MotionId, layer_id: Option<&str>, frame: Option<f64>, room: Room) -> Result<Made, String> {
        let w = where_of(self.store, layer_id, frame).ok_or("Add a layer first, then draw something to move.")?;
        if let Some(why) = motion_problem(self.store.doc(), &w) {
            return Err(why.into());
        }
        let blocks: Blocks = pixel_drawing_ids(self.store.doc(), &w)
            .into_iter()
            .filter_map(|id| {
                let b = pixels::block_of(self.store.doc()["drawings"].get(&id)?, &self.store.blobs);
                Some((id, b))
            })
            .collect();
        let label = format!("Make it {}", id.label().to_lowercase());
        let mut out: Option<Result<Made, String>> = None;
        self.plain(&label, None, |d, cx| out = Some(apply_motion(d, cx, kinds, &blocks, &w, id, room)));
        let made = out.ok_or_else(String::new)??;
        self.store.set_ui(crate::store::UiPatch { frame: Some(made.start), active_layer_id: Some(Some(made.layer_id.clone())), selection: Some(made.instance_ids.clone()), playing: Some(false), ..Default::default() });
        Ok(made)
    }

}

/// `where`: the layer (named, else the active one, else the top one), the frame (named, else the playhead's) and what is picked there.
pub fn where_of(store: &crate::store::Store, layer_id: Option<&str>, frame: Option<f64>) -> Option<Where> {
    let (doc, ui) = (store.doc(), store.ui());
    let layer = find_layer(doc, layer_id.or(ui.active_layer_id.as_deref())).or_else(|| layers(doc).last())?;
    let same_key = layer_id.is_none() || layer_id == ui.active_layer_id.as_deref();
    Some(Where { layer_id: s_or_empty(layer, "id").to_string(), frame: frame.unwrap_or(ui.frame), selection: if same_key { ui.selection.clone() } else { Vec::new() } })
}
