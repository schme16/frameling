//! Posing: what a layer shows at a frame, once instances know which of their own frames to show and tweens have moved
//! them (`poseAt` and what it reaches in `src/core/symbols.ts`).
//!
//! A posed instance is the instance with a `posed` field: `{ matrix, layers: [{ drawing, opacity, pixelSize, frame? }],
//! look? }`, the drawn matrix and the drawings its symbol shows at that frame. The renderer only has to draw them. Plain
//! drawings come back as themselves (a borrow, not a copy).
//!
//! The TypeScript keeps a cache of poses per cel so the same frame twice gives the same object, which the canvas's bitmap
//! cache keys on. Nothing here is cached: a value has no identity, and the renderer keeps its own pictures. What a cache
//! key names (`id@<progress>|<next key>|<frames>`) is still how an in-between is named, so ids match.
//!
//! Where it differs from the TypeScript: `pose_live` asks whether a live instance's transform, opacity and tint are the
//! stored ones by value (the TypeScript asks if they are the same objects). A drawing whose symbols hold each other
//! (damaged files) is cut at the same depth, but the cache that makes the TypeScript reuse a half-made answer is not here.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

use fl_format::packed::Drawing;
use serde_json::Value;

use crate::folders::folder_chain;
use crate::jv::{self, f, list, num, obj, s, s_or_empty, to_fixed, with};
use crate::layer_kinds::LayerKinds;
use crate::offset::{self, Offset};
use crate::repeats::expand_repeats;
use crate::shape_kinds::{PoseEnv, ShapeKinds, SymbolSprite};
use crate::shape_tween::{morph_shapes, Hint};
use crate::symbols::*;
use crate::trim_tween::{has_trim, trimmed_between};
use fl_format::types::{BrushSettings, StrokeShape};
use fl_geom::js::num_to_string;

/// The deepest a symbol can sit in a symbol before posing gives up.
pub const MAX_DEPTH: u32 = 12;

/// Everything that is registered: the kinds of shape and the layer binder.
#[derive(Default)]
pub struct Kinds {
    pub shapes: ShapeKinds,
    pub layers: LayerKinds,
}

impl Kinds {
    /// What is always registered: the rig's layer binder, which stays registered for good (even with the feature switched
    /// off, a file that holds bone-attached layers still draws), as the TypeScript's `rig/index.ts` registers it. Text and
    /// particles register theirs where they are drawn.
    pub fn new() -> Kinds {
        let mut k = Kinds::default();
        k.layers.register_binder(crate::rig::binder());
        k.layers.register_lean_binder(crate::rig::lean_binder());
        k
    }

    /// Nothing registered at all: every layer shows its drawing as it is.
    pub fn bare() -> Kinds {
        Kinds::default()
    }
}

fn drawing_of<'a>(doc: &'a Value, id: &str) -> Option<Drawing<'a>> {
    fl_format::packed::drawing(doc, id).filter(|d| !d.is_null())
}

fn cel_index(layer: &Value, frame: f64) -> Option<usize> {
    crate::doc::cel_at(layer, frame)
}

// ---------------------------------------------------------------- tips (src/core/tips.ts)

/// A line with Paper tooth switched on is drawn as pigment on paper straight from its points, so it is not swapped for shapes.
fn on_paper(sh: &Value) -> bool {
    list(sh, "effects").iter().any(|e| s(e, "kind") == Some("tooth") && e.get("on") != Some(&Value::Bool(false)))
}

/// A tipped line with an effect of its own (a matte finish, a blur) stays one line.
fn keeps_line(sh: &Value) -> bool {
    on_paper(sh) || list(sh, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false)))
}

fn swaps_for_tip(sh: &Value) -> bool {
    s(sh, "type") == Some("stroke") && sh.get("brush").and_then(|b| b.get("tip")).is_some_and(|t| jv::truthy(Some(t))) && !keeps_line(sh)
}

/// `withTips`, giving the new drawing only when there is one: every tipped line swapped for its shapes. None when there
/// is nothing to swap.
pub fn expand_tips(d: &Value) -> Option<Value> {
    if s(d, "kind") != Some("vector") {
        return None;
    }
    let shapes = list(d, "shapes");
    if !shapes.iter().any(swaps_for_tip) {
        return None;
    }
    let mut out: Vec<Value> = Vec::new();
    for sh in shapes {
        if swaps_for_tip(sh) {
            if let Some(parts) = tip_parts(sh) {
                // Copying thousands of stamps is most of what a new stamp line costs the frame it lands on: the cores share it.
                if parts.len() >= fl_geom::tip_shapes::PARALLEL_AT {
                    use rayon::prelude::*;
                    out.par_extend(parts.par_iter().cloned());
                } else {
                    out.extend(parts.iter().cloned());
                }
                continue;
            }
        }
        out.push(sh.clone());
    }
    Some(with(d, "shapes", Value::Array(out)))
}

/// `expand_tips`, kept: the drawing with its tipped lines swapped for their shapes is a copy of every shape in it, and making that
/// copy was the first thing every frame of a pan did (a drawing of fifty bristle lines spent 6 ms a frame on it). The copy is kept by
/// the drawing's content (128 bits of it) and the same one is handed out while the drawing is as it was. None when there is nothing to swap.
pub fn expand_tips_kept(d: &Value) -> Option<Arc<Value>> {
    if s(d, "kind") != Some("vector") || !list(d, "shapes").iter().any(swaps_for_tip) {
        return None;
    }
    let key = content_key(d);
    if let Some(hit) = EXPANDED.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
        return Some(hit);
    }
    let made = Arc::new(expand_tips(d)?);
    EXPANDED.lock().unwrap_or_else(|e| e.into_inner()).put(key, made.clone());
    Some(made)
}

/// How many bytes the kept expanded drawings may take in all (the same weighing as the kept tip shapes).
const EXPANDED_MAX: usize = 48 << 20;

static EXPANDED: LazyLock<Mutex<Expanded>> = LazyLock::new(|| Mutex::new(Expanded::default()));

#[derive(Default)]
struct Expanded {
    map: HashMap<u128, (Arc<Value>, usize)>,
    order: VecDeque<u128>,
    bytes: usize,
}

impl Expanded {
    fn get(&mut self, key: u128) -> Option<Arc<Value>> {
        let hit = self.map.get(&key)?.0.clone();
        // The one just used goes to the back, so what is shown now is the last to go.
        if self.order.back() != Some(&key) {
            self.order.retain(|k| *k != key);
            self.order.push_back(key);
        }
        Some(hit)
    }

    fn put(&mut self, key: u128, v: Arc<Value>) {
        let w = weight(&v);
        // One bigger than half the room is not kept: it would push out everything else for one drawing.
        if w > EXPANDED_MAX / 2 || self.map.contains_key(&key) {
            return;
        }
        self.bytes += w;
        self.map.insert(key, (v, w));
        self.order.push_back(key);
        while self.bytes > EXPANDED_MAX && self.order.len() > 1 {
            if let Some(old) = self.order.pop_front() {
                if let Some((_, gone)) = self.map.remove(&old) {
                    self.bytes = self.bytes.saturating_sub(gone);
                }
            }
        }
    }
}

/// What one tipped line is made of, as shapes (None when it cannot be worked out). It is a pure function of the line, and working
/// it out is the most expensive thing a held frame of a drawing with a stamp, chalk, bristle or watercolour brush does, so the
/// result is kept by the line's content (128 bits of it, so a stale hit is not possible) and found there on every later frame.
fn tip_parts(sh: &Value) -> Option<Arc<Vec<Value>>> {
    let key = content_key(sh);
    if let Some(hit) = TIP_PARTS.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
        return hit;
    }
    let outline_of = |st: &StrokeShape, b: &BrushSettings| fl_geom::outline::compute_outline_with(st, b, false);
    let made = crate::shape_geom::typed_stroke(sh)
        .and_then(|t| fl_geom::tips::stroke_parts(&t, &outline_of))
        .map(|p| Arc::new(to_values(&p)));
    TIP_PARTS.lock().unwrap_or_else(|e| e.into_inner()).put(key, made.clone());
    made
}

/// Shapes as JSON, a long list of them (thousands of stamps) shared out over the cores.
fn to_values(p: &[fl_format::types::Shape]) -> Vec<Value> {
    use rayon::prelude::*;
    let one = |x: &fl_format::types::Shape| serde_json::to_value(x).unwrap_or(Value::Null);
    if p.len() >= fl_geom::tip_shapes::PARALLEL_AT { p.par_iter().map(one).collect() } else { p.iter().map(one).collect() }
}

/// How many bytes (worked out from what the JSON values hold) the kept tip shapes may take in all.
const TIP_PARTS_MAX: usize = 64 << 20;

/// About how much memory a JSON value takes: a small object is a table and its keys, which is most of what a point is.
fn weight(v: &Value) -> usize {
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => 32,
        Value::String(t) => 32 + t.len(),
        Value::Array(a) if a.len() >= fl_geom::tip_shapes::PARALLEL_AT => {
            use rayon::prelude::*;
            32 + a.par_iter().map(weight).sum::<usize>()
        }
        Value::Array(a) => 32 + a.iter().map(weight).sum::<usize>(),
        Value::Object(m) => 96 + m.iter().map(|(k, x)| 40 + k.len() + weight(x)).sum::<usize>(),
    }
}

fn weight_all(p: &[Value]) -> usize {
    use rayon::prelude::*;
    if p.len() >= fl_geom::tip_shapes::PARALLEL_AT { p.par_iter().map(weight).sum() } else { p.iter().map(weight).sum() }
}

fn parts_weight(p: Option<&Arc<Vec<Value>>>) -> usize {
    p.map_or(64, |p| 64 + weight_all(p))
}

static TIP_PARTS: LazyLock<Mutex<TipParts>> = LazyLock::new(|| Mutex::new(TipParts::default()));

#[derive(Default)]
struct TipParts {
    map: HashMap<u128, Option<Arc<Vec<Value>>>>,
    order: VecDeque<u128>,
    bytes: usize,
}

impl TipParts {
    fn get(&self, key: u128) -> Option<Option<Arc<Vec<Value>>>> {
        self.map.get(&key).cloned()
    }

    fn put(&mut self, key: u128, v: Option<Arc<Vec<Value>>>) {
        if self.map.contains_key(&key) {
            return;
        }
        self.bytes += parts_weight(v.as_ref());
        self.map.insert(key, v);
        self.order.push_back(key);
        // The ones put in longest ago go first.
        while self.bytes > TIP_PARTS_MAX && self.order.len() > 1 {
            if let Some(old) = self.order.pop_front() {
                if let Some(gone) = self.map.remove(&old) {
                    self.bytes = self.bytes.saturating_sub(parts_weight(gone.as_ref()));
                }
            }
        }
    }
}

/// 128 bits of a value's content: two differently salted hashes of every field, number and string in it.
fn content_key(v: &Value) -> u128 {
    use std::hash::{Hash, Hasher};
    fn walk(v: &Value, a: &mut std::hash::DefaultHasher, b: &mut std::hash::DefaultHasher) {
        match v {
            Value::Null => 0u8.hash(a),
            Value::Bool(x) => (1u8, *x).hash(a),
            Value::Number(n) => {
                let bits = match (n.as_u64(), n.as_i64()) {
                    (Some(u), _) => (2u8, u),
                    (_, Some(i)) => (3u8, i as u64),
                    _ => (4u8, n.as_f64().unwrap_or(f64::NAN).to_bits()),
                };
                bits.hash(a);
            }
            Value::String(t) => {
                5u8.hash(a);
                t.hash(a);
            }
            Value::Array(items) => {
                (6u8, items.len()).hash(a);
                for i in items {
                    walk(i, a, b);
                }
            }
            Value::Object(m) => {
                (7u8, m.len()).hash(a);
                for (k, x) in m {
                    k.hash(a);
                    walk(x, a, b);
                }
            }
        }
        // The second lane sees the same stream a step behind, so the two never agree by chance.
        b.write_u64(a.finish());
    }
    let (mut a, mut b) = (std::hash::DefaultHasher::new(), std::hash::DefaultHasher::new());
    0x9e37_79b9_7f4a_7c15u64.hash(&mut b);
    walk(v, &mut a, &mut b);
    ((a.finish() as u128) << 64) | b.finish() as u128
}

/// `withTips`: the drawing with every tipped line swapped for its shapes. A drawing with no tipped lines comes back as it is.
pub fn with_tips(d: &Value) -> Cow<'_, Value> {
    match expand_tips(d) {
        Some(v) => Cow::Owned(v),
        None => Cow::Borrowed(d),
    }
}

// ---------------------------------------------------------------- a key's offset (src/core/offset.ts)

fn raw_offset(cel: &Value) -> Option<Offset> {
    cel.get("offset").filter(|o| jv::truthy(Some(o))).map(|o| Offset { x: f(o, "x"), y: f(o, "y") })
}

/// `offsetDrawing`: a drawing shifted by an offset, as a drawing holding one posed group (nothing to do for no offset, a
/// tilemap or a camera).
pub fn offset_drawing(d: &Value, off: Option<Offset>, pixel_size: f64) -> Value {
    if !offset::is_moved(off) || matches!(s(d, "kind"), Some("tilemap") | Some("camera")) {
        return d.clone();
    }
    let off = off.unwrap();
    let key = format!("{},{},{}", num_to_string(off.x), num_to_string(off.y), num_to_string(pixel_size));
    let id = format!("{}~off{}", s_or_empty(d, "id"), key);
    let group = obj(vec![
        ("id", Value::String(id.clone())),
        ("type", "instance".into()),
        ("symbolId", "".into()),
        ("transform", identity_transform(0.0, 0.0)),
        ("opacity", num(1.0)),
        ("play", "single".into()),
        ("firstFrame", num(0.0)),
        (
            "posed",
            obj(vec![
                ("matrix", jv::mat_value(&[1.0, 0.0, 0.0, 1.0, off.x, off.y])),
                ("layers", Value::Array(vec![obj(vec![("drawing", d.clone()), ("opacity", num(1.0)), ("pixelSize", num(pixel_size))])])),
            ]),
        ),
    ]);
    obj(vec![("id", Value::String(id)), ("kind", "vector".into()), ("shapes", Value::Array(vec![group]))])
}

/// `celOffsetAt`: where a key's drawing sits at `frame`: its own offset, or part way to the next key's while a tween
/// runs (None = not moved).
pub fn cel_offset_at(layer: &Value, frame: f64) -> Option<Offset> {
    if !offset::can_offset(layer) {
        return None;
    }
    let ci = cel_index(layer, frame)?;
    let cel = &list(layer, "cels")[ci];
    let tp = if jv::has(cel, "tween") && frame > f(cel, "start") { tween_progress(layer, ci, frame) } else { None };
    if let Some((t, next)) = tp {
        let next_cel = &list(layer, "cels")[next];
        if jv::has(cel, "offset") || jv::has(next_cel, "offset") {
            return offset::mix_offsets(raw_offset(cel), raw_offset(next_cel), t);
        }
    }
    offset::offset_of(Some(cel))
}

/// A layer's drawing moved by its key's offset (the drawing itself when there is none).
fn moved<'a>(layer: &Value, frame: f64, d: Drawing<'a>) -> Drawing<'a> {
    match cel_offset_at(layer, frame) {
        Some(off) => Drawing::Owned(offset_drawing(&d, Some(off), if s(layer, "kind") == Some("pixel") { f(layer, "pixelSize") } else { 1.0 })),
        None => d,
    }
}

// ---------------------------------------------------------------- moving shapes (text, particles)

/// `hasMoving`: whether a drawing has shapes that change by themselves from frame to frame (animated text, particles).
pub fn has_moving(k: &Kinds, d: Option<&Value>) -> bool {
    d.is_some_and(|d| s(d, "kind") == Some("vector") && list(d, "shapes").iter().any(|sh| k.shapes.kind_of(sh).and_then(|kd| kd.moving.as_ref()).is_some_and(|m| m(sh))))
}

struct Env<'a> {
    k: &'a Kinds,
    doc: &'a Value,
    shape_id: String,
    depth: u32,
}

impl PoseEnv for Env<'_> {
    fn symbol(&self, id: &str) -> Option<SymbolSprite<'_>> {
        let c = if self.depth < MAX_DEPTH { symbol_content(self.doc, id) } else { None }?;
        let at = obj(vec![
            ("id", Value::String(format!("{}-sprite", self.shape_id))),
            ("type", "instance".into()),
            ("symbolId", Value::String(id.to_string())),
            ("transform", identity_transform(0.0, 0.0)),
            ("opacity", num(1.0)),
            ("play", "loop".into()),
            ("firstFrame", num(0.0)),
        ]);
        let (k, doc, depth) = (self.k, self.doc, self.depth);
        Some(SymbolSprite { length: c.length, at: Box::new(move |fr| Some(pose_instance(k, doc, &at, fr, depth + 1))) })
    }
}

/// How many frames a key's emitters (and other moving shapes) had already run when it began: a key cut out of a hold carries on
/// from where the hold had got to (`runFrom`, missing = 0).
pub fn run_from(cel: &Value) -> f64 {
    cel.get("runFrom").and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(0.0, |v| v.max(0.0))
}

/// `runFrom` for a key cut out of `cel` at `frame`, showing `drawing`: what `cel` had run by then. None when that is nothing, or when
/// nothing in the drawing runs by itself (only particles do), so files without them don't gain the field.
pub fn run_at_cut(cel: &Value, frame: f64, drawing: Option<&Value>) -> Option<Value> {
    fn runs(shapes: &[Value]) -> bool {
        shapes.iter().any(|sh| s(sh, "type") == Some("particles") || runs(list(sh, "children")))
    }
    let r = run_from(cel) + (frame - f(cel, "start")).max(0.0);
    (r > 0.0 && drawing.is_some_and(|d| runs(list(d, "shapes")))).then(|| crate::jv::num(r))
}

/// `poseMovingShape`: a shape of a registered kind (text, particles) posed `local` frames after its key began; anything else as it is.
pub fn pose_moving_shape(k: &Kinds, doc: &Value, sh: &Value, local: f64, depth: u32) -> Value {
    let Some(kind) = k.shapes.kind_of(sh) else { return sh.clone() };
    let Some(pose) = &kind.pose else { return sh.clone() };
    let env = Env { k, doc, shape_id: s_or_empty(sh, "id").to_string(), depth };
    pose(doc, sh, local, &env)
}

// ---------------------------------------------------------------- posing

/// `poseInstance`: an instance with its symbol's drawings at symbol frame `inner`.
pub fn pose_instance(k: &Kinds, doc: &Value, inst: &Value, inner: f64, depth: u32) -> Value {
    let c = symbol_content(doc, s_or_empty(inst, "symbolId"));
    let Some(c) = c.filter(|_| inner >= 0.0) else {
        return with(inst, "posed", obj(vec![("matrix", jv::mat_value(&IDENTITY_MAT)), ("layers", Value::Array(Vec::new()))]));
    };
    let mut layers: Vec<Value> = Vec::new();
    let has_look = layers_have_look(c.layers);
    let mut look_drawings = serde_json::Map::new();
    for l in c.layers {
        // Reference layers and hidden folders never show. Masks only cut (through `look`), so `layers` leaves them out.
        let hidden_folder = jv::has(l, "folder") && folder_chain(doc.get("folders"), s(l, "folder")).iter().any(|fo| !jv::has(fo, "visible"));
        if !jv::has(l, "visible") || jv::has(l, "reference") || hidden_folder {
            continue;
        }
        if jv::has(l, "mask") && !has_look {
            continue;
        }
        let Some(dr) = pose_at(k, doc, l, inner, depth + 1) else { continue };
        let mut pl = obj(vec![("drawing", dr.into_owned())]);
        if let Some(o) = l.get("opacity") {
            pl = with(&pl, "opacity", o.clone());
        }
        pl = with(&pl, "pixelSize", l.get("pixelSize").cloned().unwrap_or_else(|| num(1.0)));
        pl = with(&pl, "frame", num(inner));
        if has_look {
            look_drawings.insert(s_or_empty(l, "id").to_string(), pl.clone());
        }
        if !jv::has(l, "mask") {
            layers.push(pl);
        }
    }
    let mut posed = obj(vec![("matrix", jv::mat_value(&transform_matrix(&inst["transform"], origin_of(c.def)))), ("layers", Value::Array(layers))]);
    if has_look {
        let mut look = obj(vec![("frame", num(inner)), ("layers", Value::Array(c.layers.to_vec()))]);
        if let Some(fo) = doc.get("folders") {
            look = with(&look, "folders", fo.clone());
        }
        look = with(&look, "drawings", Value::Object(look_drawings));
        posed = with(&posed, "look", look);
    }
    with(inst, "posed", posed)
}

/// `poseAt`: what a layer shows at `frame`: its drawing, with instances posed and moved by its bone if it's attached to
/// one. Plain drawings come back unchanged. `depth` is 0 for a layer on the stage.
pub fn pose_at<'a>(k: &Kinds, doc: &'a Value, layer: &'a Value, frame: f64, depth: u32) -> Option<Drawing<'a>> {
    let d = pose_at_plain(k, doc, layer, frame, depth)?;
    let d = match expand_repeats(doc, &k.shapes, &d) {
        Some(v) => Drawing::Owned(v),
        None => d,
    };
    let d = match expand_tips_kept(&d) {
        Some(v) => Drawing::Shared(v),
        None => d,
    };
    Some(moved(layer, frame, d))
}

/// A layer bent by a mesh, as it is in the document: the drawing borrowed (not copied into a posed group the way `pose_at` hands
/// it back) and the mesh it is drawn through.
pub struct Bent<'a> {
    pub drawing: Drawing<'a>,
    pub mesh: Value,
    pub pixel_size: f64,
}

/// What `pose_at` would show for a bent layer, without the copy of its drawing: a drawing of thousands of strokes was copied on every
/// frame just to be wrapped in a group, and a copy has no identity to remember a picture of it by. Some only when the layer is
/// that and nothing more (the cel's own drawing, no tween, no moving or posed shapes, no offset); anything else goes the long way.
pub fn bent_at<'a>(k: &Kinds, doc: &'a Value, layer: &'a Value, frame: f64) -> Option<Bent<'a>> {
    if !layer.get("bind").is_some_and(|b| jv::truthy(b.get("mesh"))) {
        return None;
    }
    let drawing = match pose_cel(k, doc, layer, frame, 0)? {
        d @ (Drawing::Plain(_) | Drawing::Shared(_)) => d,
        Drawing::Owned(_) => return None,
    };
    if s(&drawing, "kind") == Some("tilemap") || cel_offset_at(layer, frame).is_some() {
        return None;
    }
    let (mesh, pixel_size) = crate::rig::bent_mesh(doc, layer, frame)?;
    Some(Bent { drawing, mesh, pixel_size })
}

/// `poseAtPlain`: `pose_at` with brush tips left as the lines they were drawn as, for code that looks lines up by their id.
pub fn pose_at_plain<'a>(k: &Kinds, doc: &'a Value, layer: &'a Value, frame: f64, depth: u32) -> Option<Drawing<'a>> {
    let d = pose_cel(k, doc, layer, frame, depth)?;
    if jv::has(layer, "bind") { Some(k.layers.bind_layer_lean(doc, layer, frame, d)) } else { Some(d) }
}

fn frames_of(doc: &Value, shapes: &[Value], local: f64) -> Vec<f64> {
    shapes
        .iter()
        .filter(|sh| is_instance(sh))
        .map(|sh| symbol_content(doc, s_or_empty(sh, "symbolId")).map_or(-1.0, |c| symbol_frame(sh, local, c.length)))
        .collect()
}

fn join_frames(frames: &[f64]) -> String {
    frames.iter().map(|x| num_to_string(*x)).collect::<Vec<_>>().join(",")
}

fn pose_cel<'a>(k: &Kinds, doc: &'a Value, layer: &'a Value, frame: f64, depth: u32) -> Option<Drawing<'a>> {
    let ci = cel_index(layer, frame)?;
    let cel = &list(layer, "cels")[ci];
    let drawn = drawing_of(doc, s_or_empty(cel, "drawingId"));
    let tween = cel.get("tween").filter(|t| jv::truthy(Some(t)));
    if let Some(d) = drawn.as_deref().filter(|d| s(d, "kind") == Some("vector")) {
        if tween.is_some_and(|t| s(t, "kind") == Some("shape")) {
            if let Some(m) = morph_at(k, doc, layer, ci, d, frame, depth) {
                return Some(Drawing::Owned(m));
            }
        }
    }
    let drawn = drawn?;
    if s(&drawn, "kind") != Some("vector") {
        return Some(drawn);
    }
    let d: &Value = &drawn;
    // Lines that draw themselves: the trims blend between this key and the next, so the shapes are the in-between's.
    let blended: Option<Value> = if tween.is_some_and(|t| s(t, "kind") != Some("shape")) { trim_blend(doc, layer, ci, d, frame) } else { None };
    let src: &Value = blended.as_ref().unwrap_or(d);
    let local = frame - f(cel, "start");
    // Emitters and other moving shapes run on from where a hold they were cut from had got to.
    let run = local + run_from(cel);
    if !has_instances(Some(src)) {
        if !has_moving(k, Some(src)) {
            return Some(match blended {
                Some(b) => Drawing::Owned(b),
                None => drawn,
            });
        }
        if blended.is_none() {
            return Some(Drawing::Owned(pose_moving(k, doc, d, run, depth)));
        }
        let shapes: Vec<Value> = list(src, "shapes").iter().map(|sh| pose_moving_shape(k, doc, sh, run, depth)).collect();
        let id = format!("{}@moving{}", s_or_empty(src, "id"), num_to_string(run));
        return Some(Drawing::Owned(with(&with(src, "id", Value::String(id)), "shapes", Value::Array(shapes))));
    }
    if depth > MAX_DEPTH {
        return None;
    }

    let tp = tween_progress(layer, ci, frame);
    let to = tp.and_then(|(_, n)| drawing_of(doc, s_or_empty(&list(layer, "cels")[n], "drawingId")));
    let to_inst: Vec<&Value> = match to.as_deref() {
        Some(t) if s(t, "kind") == Some("vector") => list(t, "shapes").iter().filter(|x| is_instance(x)).collect(),
        _ => Vec::new(),
    };
    let from_inst: Vec<&Value> = list(src, "shapes").iter().filter(|x| is_instance(x)).collect();
    let pairs = if tp.is_some() { pair_instances(&from_inst, &to_inst) } else { Vec::new() };

    // Each instance's own frame, plus the tween position, names this picture.
    let frames = frames_of(doc, list(src, "shapes"), local);
    let key = match tp {
        Some((t, n)) => {
            let nc = &list(layer, "cels")[n];
            format!("{}|{}|{}|", to_fixed(t, 5), s_or_empty(nc, "id"), s_or_empty(nc, "drawingId"))
        }
        None => "-|".to_string(),
    } + &join_frames(&frames)
        + &if has_moving(k, Some(src)) { format!("|@{}", num_to_string(run)) } else { String::new() };

    let mut n = 0usize;
    let shapes: Vec<Value> = list(src, "shapes")
        .iter()
        .map(|sh| {
            if !is_instance(sh) {
                return pose_moving_shape(k, doc, sh, run, depth);
            }
            let i = n;
            n += 1;
            let at = match tp {
                Some((t, _)) => tween_instance(sh, pairs.get(i).copied().flatten().map(|j| to_inst[j]), tween.unwrap(), t),
                None => sh.clone(),
            };
            pose_instance(k, doc, &at, frames[i], depth)
        })
        .collect();
    Some(Drawing::Owned(obj(vec![("id", Value::String(format!("{}@{}", s_or_empty(d, "id"), key))), ("kind", "vector".into()), ("shapes", Value::Array(shapes))])))
}

/// The key's drawing with its lines' trims blended toward the next key's, at this frame; None when no line changes (so a
/// plain drawing comes back as itself).
fn trim_blend(doc: &Value, layer: &Value, ci: usize, d: &Value, frame: f64) -> Option<Value> {
    let (t, next) = tween_progress(layer, ci, frame)?;
    if t == 0.0 {
        return None;
    }
    let nc = &list(layer, "cels")[next];
    let to = drawing_of(doc, s_or_empty(nc, "drawingId")).filter(|x| s(x, "kind") == Some("vector"))?;
    let to: &Value = &to;
    if !has_trim(d) && !has_trim(to) {
        return None;
    }
    let key = format!("trim|{}|{}|{}", to_fixed(t, 5), s_or_empty(nc, "id"), s_or_empty(nc, "drawingId"));
    let out = trimmed_between(d, to, t)?;
    Some(with(&out, "id", Value::String(format!("{}@{}", s_or_empty(d, "id"), key))))
}

/// A shape tween's in-between at `frame`, or None on the key's own frame (or with no end key to morph to).
fn morph_at(k: &Kinds, doc: &Value, layer: &Value, ci: usize, d: &Value, frame: f64, depth: u32) -> Option<Value> {
    let (t, next) = tween_progress(layer, ci, frame)?;
    if t == 0.0 {
        return None;
    }
    let nc = &list(layer, "cels")[next];
    let to = drawing_of(doc, s_or_empty(nc, "drawingId")).filter(|x| s(x, "kind") == Some("vector"))?;
    let to: &Value = &to;
    if depth > MAX_DEPTH {
        return None;
    }
    let cel = &list(layer, "cels")[ci];
    let local = frame - f(cel, "start");
    let run = local + run_from(cel);
    let frames = frames_of(doc, list(d, "shapes"), local);
    // Moving shapes on either key (a spare emitter fading in from the end key counts) change with every frame.
    let key = format!("shape|{}|{}|{}|", to_fixed(t, 5), s_or_empty(nc, "id"), s_or_empty(nc, "drawingId")) + &join_frames(&frames) + &if has_moving(k, Some(d)) || has_moving(k, Some(to)) { format!("|@{}", num_to_string(run)) } else { String::new() };
    let tw = cel.get("tween").unwrap();
    let hints = Hint::list_of(tw.get("hints"));
    let blend = |a: &Value, b: Option<&Value>, tt: f64| tween_instance(a, b, tw, tt);
    let tf = |a: &Tf, b: &Tf, tt: f64| tween_transform(a, b, tw, tt);
    let mut n = 0usize;
    let shapes: Vec<Value> = morph_shapes(d, to, t, &hints, &blend, &tf)
        .iter()
        .map(|sh| {
            if !is_instance(sh) {
                return pose_moving_shape(k, doc, sh, run, depth);
            }
            let c = symbol_content(doc, s_or_empty(sh, "symbolId"));
            // Spare copies that grow in from the end key play from its start.
            let inner = if n < frames.len() {
                let v = frames[n];
                n += 1;
                v
            } else {
                c.map_or(-1.0, |c| symbol_frame(sh, local, c.length))
            };
            pose_instance(k, doc, sh, inner, depth)
        })
        .collect();
    Some(obj(vec![("id", Value::String(format!("{}@{}", s_or_empty(d, "id"), key))), ("kind", "vector".into()), ("shapes", Value::Array(shapes))]))
}

/// A drawing with moving shapes but no instances, posed per frame like instances are.
fn pose_moving(k: &Kinds, doc: &Value, d: &Value, local: f64, depth: u32) -> Value {
    let key = format!("moving|{}", num_to_string(local));
    let shapes: Vec<Value> = list(d, "shapes").iter().map(|sh| pose_moving_shape(k, doc, sh, local, depth)).collect();
    obj(vec![("id", Value::String(format!("{}@{}", s_or_empty(d, "id"), key))), ("kind", "vector".into()), ("shapes", Value::Array(shapes))])
}

/// `instanceAt`: where an instance on a layer actually is at `frame` (tweens applied), for overlays and the properties panel.
pub fn instance_at(doc: &Value, layer: &Value, frame: f64, id: &str) -> Option<Value> {
    let ci = cel_index(layer, frame)?;
    let cel = &list(layer, "cels")[ci];
    let d = drawing_of(doc, s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector"))?;
    let d: &Value = &d;
    let from: Vec<&Value> = list(d, "shapes").iter().filter(|x| is_instance(x)).collect();
    let i = from.iter().position(|x| s(x, "id") == Some(id))?;
    let Some((t, next)) = tween_progress(layer, ci, frame) else { return Some(from[i].clone()) };
    let to = drawing_of(doc, s_or_empty(&list(layer, "cels")[next], "drawingId"));
    let to_inst: Vec<&Value> = match to.as_deref() {
        Some(t) if s(t, "kind") == Some("vector") => list(t, "shapes").iter().filter(|x| is_instance(x)).collect(),
        _ => Vec::new(),
    };
    let pairs = pair_instances(&from, &to_inst);
    Some(tween_instance(from[i], pairs[i].map(|j| to_inst[j]), cel.get("tween").unwrap(), t))
}

/// `shownDrawing`: the drawing on a layer as it shows at `frame`: on an in-between frame of a tween, the key's drawing
/// with its instances where they are right now (plain instances, not posed). Otherwise the key's own drawing.
pub fn shown_drawing<'a>(doc: &'a Value, layer: &'a Value, frame: f64) -> Option<Drawing<'a>> {
    let ci = cel_index(layer, frame);
    let cel = ci.map(|i| &list(layer, "cels")[i]);
    let d = cel.and_then(|c| drawing_of(doc, s_or_empty(c, "drawingId")));
    let (Some(ci), Some(cel), Some(drawn)) = (ci, cel, d) else { return None };
    if s(&drawn, "kind") != Some("vector") || frame <= f(cel, "start") || !has_instances(Some(&drawn)) {
        return Some(drawn);
    }
    let d: &Value = &drawn;
    let tp = tween_progress(layer, ci, frame);
    let to = tp.and_then(|(_, n)| drawing_of(doc, s_or_empty(&list(layer, "cels")[n], "drawingId")));
    let (Some((t, _)), Some(to)) = (tp, to.filter(|t| s(t, "kind") == Some("vector"))) else { return Some(drawn) };
    let to: &Value = &to;
    let from: Vec<&Value> = list(d, "shapes").iter().filter(|x| is_instance(x)).collect();
    let to_inst: Vec<&Value> = list(to, "shapes").iter().filter(|x| is_instance(x)).collect();
    let pairs = pair_instances(&from, &to_inst);
    let tw = cel.get("tween").unwrap();
    let mut n = 0usize;
    let shapes: Vec<Value> = list(d, "shapes")
        .iter()
        .map(|sh| {
            if is_instance(sh) {
                let i = n;
                n += 1;
                tween_instance(sh, pairs[i].map(|j| to_inst[j]), tw, t)
            } else {
                sh.clone()
            }
        })
        .collect();
    Some(Drawing::Owned(with(d, "shapes", Value::Array(shapes))))
}

/// `isInBetween`: true when `frame` is an in-between of a tween on the layer (not the key itself).
pub fn is_in_between(doc: &Value, layer: &Value, frame: f64) -> bool {
    let Some(ci) = cel_index(layer, frame) else { return false };
    let cel = &list(layer, "cels")[ci];
    if frame <= f(cel, "start") || !jv::has(cel, "tween") {
        return false;
    }
    let d = drawing_of(doc, s_or_empty(cel, "drawingId"));
    tween_progress(layer, ci, frame).is_some() && has_instances(d.as_deref())
}

/// `poseLive`: a drawing being changed right now (a stroke in progress), with its instances posed like the stored one's.
pub fn pose_live(k: &Kinds, doc: &Value, layer: &Value, frame: f64, live: &Value) -> Value {
    let d = pose_live_cel(k, doc, layer, frame, live);
    let d = match expand_repeats(doc, &k.shapes, &d) {
        Some(v) => v,
        None => d,
    };
    let d = if jv::has(layer, "bind") { k.layers.bind_layer(doc, layer, frame, &d) } else { d };
    moved(layer, frame, Drawing::Owned(d)).into_owned()
}

fn pose_live_cel(k: &Kinds, doc: &Value, layer: &Value, frame: f64, live: &Value) -> Value {
    if s(live, "kind") != Some("vector") || (!has_instances(Some(live)) && !has_moving(k, Some(live))) {
        return live.clone();
    }
    let posed = pose_cel(k, doc, layer, frame, 0);
    let mut by_id: Vec<(String, Value)> = Vec::new();
    if let Some(p) = posed.as_ref().filter(|p| s(p, "kind") == Some("vector")) {
        for sh in list(p, "shapes") {
            if is_posed(sh) || k.shapes.kind_of(sh).is_some() {
                by_id.retain(|(i, _)| i != s_or_empty(sh, "id"));
                by_id.push((s_or_empty(sh, "id").to_string(), sh.clone()));
            }
        }
    }
    let (start, ran) = cel_index(layer, frame).map_or((frame, 0.0), |i| (f(&list(layer, "cels")[i], "start"), run_from(&list(layer, "cels")[i])));
    let local = frame - start;
    let run = local + ran;
    let shapes: Vec<Value> = list(live, "shapes")
        .iter()
        .map(|sh| {
            if k.shapes.kind_of(sh).is_some() {
                return pose_moving_shape(k, doc, sh, run, 0);
            }
            if !is_instance(sh) {
                return sh.clone();
            }
            let p = by_id.iter().find(|(i, _)| i == s_or_empty(sh, "id")).map(|(_, v)| v);
            let Some(p) = p.filter(|p| is_posed(p)) else { return pose_instance(k, doc, sh, 0.0, 0) };
            if p.get("symbolId") != sh.get("symbolId") {
                return pose_instance(k, doc, sh, 0.0, 0);
            }
            let same = p.get("transform") == sh.get("transform") && p.get("opacity") == sh.get("opacity") && p.get("tint") == sh.get("tint");
            if same {
                return p.clone();
            }
            // Being moved, turned or faded right now (a drag on the canvas): the stored pose's drawings, the live place.
            let c = symbol_content(doc, s_or_empty(sh, "symbolId"));
            let mut np = p["posed"].clone();
            if let Some(c) = c {
                np = with(&np, "matrix", jv::mat_value(&transform_matrix(&sh["transform"], origin_of(c.def))));
            }
            with(sh, "posed", np)
        })
        .collect();
    with(live, "shapes", Value::Array(shapes))
}

/// `sceneOf`: the document and playhead of the main stage, even while a symbol is open (for exports and thumbnails).
/// Notes are left out: nothing made from the scene (an export, a package, a plugin's file) should carry them.
pub fn scene_of(doc: &Value, frame: f64) -> (Value, f64) {
    let editing = list(doc, "editing");
    if !editing.is_empty() {
        (without_notes(&root_doc(doc)), f(&editing[0], "frame"))
    } else {
        (without_notes(doc), frame)
    }
}

/// `withoutNotes`: the document with its notes and marks taken out.
pub fn without_notes(doc: &Value) -> Value {
    jv::without(&jv::without(doc, "notes"), "marks")
}

#[cfg(test)]
mod tip_cache_tests {
    use super::*;
    use serde_json::json;

    fn line(x: f64, tip: Value) -> Value {
        json!({"id": "k1", "type": "stroke", "color": "#112233", "opacity": 1,
            "brush": {"size": 10, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": tip},
            "points": (0..12).map(|i| json!({"x": x + i as f64 * 6.0, "y": 40.0 + (i as f64 / 2.0).sin() * 9.0, "p": 0.5})).collect::<Vec<_>>()})
    }

    fn drawing(x: f64) -> Value {
        json!({"id": "d1", "kind": "vector", "shapes": [line(x, json!({"kind": "stamp", "shape": "leaf", "seed": 3})), line(x + 5.0, json!({"kind": "chalk", "seed": 4}))]})
    }

    /// The shapes of a tipped line are kept by its content: the same line gives the same shapes the second time, and a line that moved
    /// is not mistaken for it.
    #[test]
    fn a_tipped_line_is_kept_by_what_it_is() {
        let a = expand_tips(&drawing(10.0)).expect("tips swapped");
        let again = expand_tips(&drawing(10.0)).expect("tips swapped");
        assert_eq!(a, again);
        assert!(list(&a, "shapes").len() > 2, "the lines became their shapes");
        let moved = expand_tips(&drawing(11.0)).expect("tips swapped");
        assert_ne!(a, moved);
        assert_ne!(content_key(&drawing(10.0)), content_key(&drawing(10.0000001)));
        assert_eq!(content_key(&drawing(10.0)), content_key(&drawing(10.0)));
    }

    #[test]
    fn plain_lines_are_left_alone() {
        let plain = json!({"id": "d2", "kind": "vector", "shapes": [{"id": "k2", "type": "stroke", "color": "#000", "opacity": 1, "brush": {"size": 4}, "points": []}]});
        assert!(expand_tips(&plain).is_none());
    }

    /// The drawing with its tips swapped is kept: the same drawing gets the very same copy back, a changed one gets its own, and the
    /// copy is what `expand_tips` makes.
    #[test]
    fn the_swapped_drawing_is_kept_by_what_it_is() {
        let a = expand_tips_kept(&drawing(10.0)).expect("tips swapped");
        let again = expand_tips_kept(&drawing(10.0)).expect("tips swapped");
        assert!(Arc::ptr_eq(&a, &again), "the same copy twice");
        assert_eq!(*a, expand_tips(&drawing(10.0)).unwrap());
        let moved = expand_tips_kept(&drawing(11.0)).expect("tips swapped");
        assert!(!Arc::ptr_eq(&a, &moved));
        assert_eq!(*moved, expand_tips(&drawing(11.0)).unwrap());
        let plain = json!({"id": "d2", "kind": "vector", "shapes": [{"id": "k2", "type": "stroke", "color": "#000", "opacity": 1, "brush": {"size": 4}, "points": []}]});
        assert!(expand_tips_kept(&plain).is_none());
    }
}
