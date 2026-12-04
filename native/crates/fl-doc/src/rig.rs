//! Bones and rigs, as today's `src/rig/` poses them (`math.ts`, `pose.ts`): where every bone is in a pose, the skin matrices,
//! linear blend skinning of a mesh, which layers follow which bones, and the binder that draws a layer attached to a bone
//! (`boundDrawing`: moved rigidly by its bone, or bent through its mesh). The tools' half (IK, pins, weights painting, making
//! bones) is not here yet.
//!
//! The pose maths a bones layer's keys need (`src/rig/math.ts`: `bonePose`, `stretchOf`, `lerpPose`, `tidyPose`; `src/rig/pose.ts`:
//! `poseKeyAt`, `rigPoseAt`). A pose is an object of bone id to `{ r, x?, y?, s? }`, as a value.

use std::borrow::Cow;
use std::collections::HashMap;

use fl_geom::jsmath::{atan2, cos, sin};
use serde_json::{Map, Value};

use crate::ease::tween_ease;
use crate::jv::{self, f_or, list, num, obj, s, s_or_empty};
use crate::symbols::{apply_mat, invert, mul, Mat, IDENTITY_MAT};

/// `BONE_STRETCH`.
pub const STRETCH_MIN: f64 = 0.25;
pub const STRETCH_MAX: f64 = 3.0;

fn clamp_stretch(s: f64) -> f64 {
    STRETCH_MAX.min(STRETCH_MIN.max(s))
}

/// `stretchOf`: a bone's squash and stretch in a pose (1 when it has none), kept within the limits.
pub fn stretch_of(p: Option<&Value>) -> f64 {
    match p.and_then(|p| p.get("s")).and_then(Value::as_f64) {
        Some(s) if s.is_finite() => clamp_stretch(s),
        _ => 1.0,
    }
}

/// `bonePose`: a bone pose with only the parts that differ from rest written down.
pub fn bone_pose(r: f64, x: f64, y: f64, s: f64) -> Value {
    let mut out = Map::new();
    out.insert("r".into(), num(r));
    if x != 0.0 || y != 0.0 {
        out.insert("x".into(), num(x));
        out.insert("y".into(), num(y));
    }
    if (s - 1.0).abs() > 1e-6 {
        out.insert("s".into(), num(clamp_stretch(s)));
    }
    Value::Object(out)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// `lerpPose`: a pose `t` of the way from `a` to `b` (bones missing from one are at rest there).
pub fn lerp_pose(a: &Value, b: &Value, t: f64) -> Value {
    let mut ids: Vec<&String> = Vec::new();
    for m in [a, b] {
        if let Some(o) = m.as_object() {
            for k in o.keys() {
                if !ids.contains(&k) {
                    ids.push(k);
                }
            }
        }
    }
    let mut out = Map::new();
    for id in ids {
        let (p, q) = (a.get(id.as_str()), b.get(id.as_str()));
        let g = |v: Option<&Value>, k: &str| v.map_or(0.0, |v| f_or(v, k, 0.0));
        out.insert(id.clone(), bone_pose(lerp(g(p, "r"), g(q, "r"), t), lerp(g(p, "x"), g(q, "x"), t), lerp(g(p, "y"), g(q, "y"), t), lerp(stretch_of(p), stretch_of(q), t)));
    }
    Value::Object(out)
}

/// `tidyPose`: drops bones that are at rest, so poses stay small.
pub fn tidy_pose(p: &Value) -> Value {
    let mut out = Map::new();
    if let Some(o) = p.as_object() {
        for (id, b) in o {
            let near = |v: f64| if v.abs() < 1e-6 { 0.0 } else { v };
            let (r, x, y) = (near(f_or(b, "r", 0.0)), near(f_or(b, "x", 0.0)), near(f_or(b, "y", 0.0)));
            let s = stretch_of(Some(b));
            if r == 0.0 && x == 0.0 && y == 0.0 && (s - 1.0).abs() <= 1e-6 {
                continue;
            }
            out.insert(id.clone(), bone_pose(r, x, y, s));
        }
    }
    Value::Object(out)
}

/// `poseKeyAt`: the index of the key on a bones layer that rules `frame`: the one covering it, else the last one before it, else the first.
pub fn pose_key_at(layer: &Value, frame: f64) -> Option<usize> {
    let cels = list(layer, "cels");
    if cels.is_empty() {
        return None;
    }
    let mut k: Option<usize> = None;
    for (i, c) in cels.iter().enumerate() {
        if f_or(c, "start", f64::NAN) <= frame {
            k = Some(i);
        } else {
            break;
        }
    }
    Some(k.unwrap_or(0))
}

fn pose_of(d: Option<&Value>) -> Value {
    d.filter(|d| d.get("kind").and_then(Value::as_str) == Some("vector")).and_then(|d| d.get("pose")).filter(|p| !p.is_null()).cloned().unwrap_or_else(|| Value::Object(Map::new()))
}

/// `rigPoseAt`: the pose of a bones layer at `frame`: its key's pose, eased toward the next key's when the key tweens.
pub fn rig_pose_at(doc: &Value, layer: &Value, frame: f64) -> Value {
    let Some(index) = pose_key_at(layer, frame) else { return Value::Object(Map::new()) };
    let cels = list(layer, "cels");
    let cel = &cels[index];
    let drawing = |c: &Value| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId")).filter(|d| !d.is_null());
    let a = drawing(cel);
    let pa = pose_of(a.as_deref());
    let next = cels.get(index + 1);
    let tw = cel.get("tween").filter(|t| crate::jv::truthy(Some(t)));
    let (start, length) = (f_or(cel, "start", f64::NAN), f_or(cel, "length", f64::NAN));
    let (Some(tw), Some(next)) = (tw, next) else { return pa };
    if f_or(next, "start", f64::NAN) != start + length || frame < start || frame >= f_or(next, "start", f64::NAN) {
        return pa;
    }
    let b = drawing(next);
    if a.is_none() || b.is_none() {
        return pa;
    }
    let t = tween_ease(tw, (frame - start) / length);
    if t == 0.0 {
        return pa;
    }
    lerp_pose(&pa, &pose_of(b.as_deref()), t)
}

// ---------------------------------------------------------------- rest and pose (src/rig/math.ts)

const RAD: f64 = std::f64::consts::PI / 180.0;

/// `rot`: a turn of `deg` degrees about the origin.
fn rot(deg: f64) -> Mat {
    let (c, s) = (cos(deg * RAD), sin(deg * RAD));
    [c, s, -s, c, 0.0, 0.0]
}

/// `angleOf`, in degrees.
fn angle_of(dx: f64, dy: f64) -> f64 {
    atan2(dy, dx) / RAD
}

/// JavaScript truth of a number: not 0 and not NaN.
fn on(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// `restMatrix`: a bone's rest place, bone space (x along the bone, origin at its joint) to layer space.
pub fn rest_matrix(b: &Value) -> Mat {
    let a = jv::f(b, "angle") * RAD;
    let (c, s) = (cos(a), sin(a));
    [c, s, -s, c, jv::f(b, "x"), jv::f(b, "y")]
}

/// `BoneState`: where one bone is in a pose.
#[derive(Debug, Clone)]
pub struct BoneState {
    pub id: String,
    pub rest: Mat,
    pub posed: Mat,
    /// Rest art to posed art.
    pub skin: Mat,
    /// World angle in the pose, degrees.
    pub angle: f64,
    pub base: (f64, f64),
    pub tip: (f64, f64),
}

/// `RigState`: where every bone is, in the rig's order.
#[derive(Debug, Clone, Default)]
pub struct RigState {
    pub bones: Vec<BoneState>,
    index: HashMap<String, usize>,
}

impl RigState {
    pub fn get(&self, id: &str) -> Option<&BoneState> {
        self.index.get(id).map(|&i| &self.bones[i])
    }
}

/// `rigState` (`computeState`): where every bone of `rig` is in `pose` (an empty pose is rest).
pub fn rig_state(rig: &Value, pose: &Value) -> RigState {
    let mut out = RigState::default();
    for b in list(rig, "bones") {
        let id = s_or_empty(b, "id").to_string();
        let rest = rest_matrix(b);
        let p = pose.get(id.as_str()).filter(|p| !p.is_null());
        let parent = s(b, "parent").and_then(|pid| out.get(pid));
        // Local rest placement under the parent, then the pose: moved in the parent's space, turned about the joint.
        let local = match parent {
            Some(par) => mul(&invert(&par.rest), &rest),
            None => rest,
        };
        let (px, py) = p.map_or((0.0, 0.0), |p| (f_or(p, "x", 0.0), f_or(p, "y", 0.0)));
        let moved = if p.is_some() && (on(px) || on(py)) { mul(&[1.0, 0.0, 0.0, 1.0, px, py], &local) } else { local };
        let mut posed = mul(&parent.map_or(IDENTITY_MAT, |par| par.posed), &moved);
        if let Some(r) = p.map(|p| f_or(p, "r", 0.0)).filter(|r| on(*r)) {
            posed = mul(&posed, &rot(r));
        }
        // Squash and stretch along the bone; bones hanging from it come along.
        let st = stretch_of(p);
        if st != 1.0 {
            posed = mul(&posed, &[st, 0.0, 0.0, 1.0, 0.0, 0.0]);
        }
        let skin = mul(&posed, &invert(&rest));
        let base = (posed[4], posed[5]);
        let tip = apply_mat(&posed, jv::f(b, "length"), 0.0);
        let state = BoneState { id: id.clone(), rest, posed, skin, angle: angle_of(posed[0], posed[1]), base, tip };
        out.index.insert(id, out.bones.len());
        out.bones.push(state);
    }
    out
}

/// `deformMesh`: where every point of a skin mesh is in a pose (linear blend skinning). Bones the rig no longer has leave
/// points at rest.
pub fn deform_mesh(mesh: &Value, st: &RigState) -> Vec<f64> {
    let points = list(mesh, "points");
    let mats: Vec<Option<Mat>> = list(mesh, "bones").iter().map(|id| id.as_str().and_then(|id| st.get(id)).map(|b| b.skin)).collect();
    let weights = list(mesh, "weights");
    let mut out = vec![0.0; points.len()];
    let mut v = 0;
    let mut i = 0;
    while i < points.len() {
        let x = points[i].as_f64().unwrap_or(f64::NAN);
        let y = points.get(i + 1).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let w = weights.get(v).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let (mut ox, mut oy, mut used) = (0.0, 0.0, 0.0);
        let mut k = 0;
        while k < w.len() {
            let m = w[k].as_f64().filter(|b| *b >= 0.0).and_then(|b| mats.get(b as usize).copied().flatten());
            let wt = w.get(k + 1).and_then(Value::as_f64).unwrap_or(f64::NAN);
            k += 2;
            let Some(m) = m else { continue };
            if !(wt > 0.0) {
                continue;
            }
            ox += wt * (m[0] * x + m[2] * y + m[4]);
            oy += wt * (m[1] * x + m[3] * y + m[5]);
            used += wt;
        }
        let rest = 1.0 - used;
        out[i] = ox + rest * x;
        if i + 1 < out.len() {
            out[i + 1] = oy + rest * y;
        }
        v += 1;
        i += 2;
    }
    out
}

/// `triangleTransform`: the affine map taking triangle `src` onto `dst` (both `[x0, y0, x1, y1, x2, y2]`), or None for a flat one.
pub fn triangle_transform(src: &[f64], dst: &[f64]) -> Option<Mat> {
    let (x0, y0, x1, y1, x2, y2) = (src[0], src[1], src[2], src[3], src[4], src[5]);
    let det = x0 * (y1 - y2) - x1 * (y0 - y2) + x2 * (y0 - y1);
    if det.abs() < 1e-9 {
        return None;
    }
    let solve = |v0: f64, v1: f64, v2: f64| {
        [
            (v0 * (y1 - y2) - v1 * (y0 - y2) + v2 * (y0 - y1)) / det,
            (x0 * (v1 - v2) - x1 * (v0 - v2) + x2 * (v0 - v1)) / det,
            (x0 * (y1 * v2 - y2 * v1) - x1 * (y0 * v2 - y2 * v0) + x2 * (y0 * v1 - y1 * v0)) / det,
        ]
    };
    let [a, c, e] = solve(dst[0], dst[2], dst[4]);
    let [b, d, f] = solve(dst[1], dst[3], dst[5]);
    Some([a, b, c, d, e, f])
}

/// `unposeOnMesh`: where a posed point was at rest, through the mesh triangle it lands in (None when it is off the mesh).
pub fn unpose_on_mesh(mesh: &Value, posed: &[f64], p: (f64, f64)) -> Option<(f64, f64)> {
    let t: Vec<f64> = list(mesh, "triangles").iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
    let m: Vec<f64> = list(mesh, "points").iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
    let mut k = 0;
    while k + 2 < t.len() {
        let (a, b, c) = ((t[k] * 2.0) as usize, (t[k + 1] * 2.0) as usize, (t[k + 2] * 2.0) as usize);
        k += 3;
        let (ax, ay, bx, by, cx, cy) = (posed[a], posed[a + 1], posed[b], posed[b + 1], posed[c], posed[c + 1]);
        let det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
        if det.abs() < 1e-12 {
            continue;
        }
        let l1 = ((by - cy) * (p.0 - cx) + (cx - bx) * (p.1 - cy)) / det;
        let l2 = ((cy - ay) * (p.0 - cx) + (ax - cx) * (p.1 - cy)) / det;
        let l3 = 1.0 - l1 - l2;
        if l1 < -1e-6 || l2 < -1e-6 || l3 < -1e-6 {
            continue;
        }
        return Some((l1 * m[a] + l2 * m[b] + l3 * m[c], l1 * m[a + 1] + l2 * m[b + 1] + l3 * m[c + 1]));
    }
    None
}

// ---------------------------------------------------------------- layers and bones (src/rig/pose.ts)

/// `isRigLayer`: a vector layer that holds a skeleton.
pub fn is_rig_layer(l: Option<&Value>) -> bool {
    l.is_some_and(|l| s(l, "kind") == Some("vector") && jv::truthy(l.get("rig")))
}

/// `anyLayer`: a layer by id across the stage, open symbols and every symbol and artboard. Ids repeat across artboards (a variation keeps
/// its original's layer ids), so a layer looks for its bones in its own list first. `near` is found in a list by identity when it is a
/// reference into `doc`; a copy of a layer (what a renderer builds to move or tint one) is found by what it is: the list holding a
/// layer with its id that is equal to it. Only a layer that is in no list at all falls back to the first layer with that id.
///
/// With shared layers a closed board has no layers of its own: its list is the document's stack holding that board's cels, built on
/// the spot (`symbols::board_layers`), so what comes back for one is an owned copy, as today's `siblings` map is a list made per call.
pub fn any_layer<'a>(doc: &'a Value, id: &str, near: Option<&Value>) -> Option<Cow<'a, Value>> {
    let mut lists: Vec<Cow<'a, [Value]>> = vec![Cow::Borrowed(list(doc, "layers"))];
    lists.extend(list(doc, "editing").iter().map(|f| Cow::Borrowed(list(f, "layers"))));
    if let Some(sy) = doc.get("symbols").and_then(Value::as_object) {
        lists.extend(sy.values().map(|s| Cow::Borrowed(list(s, "layers"))));
    }
    lists.extend(list(doc, "artboards").iter().filter(|a| a.get("content").is_some_and(|c| jv::truthy(Some(c)))).map(|a| crate::symbols::board_layers(doc, a)));
    let pick = |l: &Cow<'a, [Value]>| -> Option<Cow<'a, Value>> {
        match l {
            Cow::Borrowed(sl) => sl.iter().find(|x| s(x, "id") == Some(id)).map(Cow::Borrowed),
            Cow::Owned(v) => v.iter().find(|x| s(x, "id") == Some(id)).map(|x| Cow::Owned(x.clone())),
        }
    };
    if let Some(near) = near {
        if let Some(own) = lists.iter().find(|l| l.iter().any(|x| std::ptr::eq(x, near))) {
            return pick(own);
        }
        // A copy: the list that holds a layer just like it (checked by id first, so only the few layers it could be are compared).
        let nid = s(near, "id");
        if let Some(own) = lists.iter().find(|l| l.iter().any(|x| s(x, "id") == nid && x == near)) {
            return pick(own);
        }
    }
    lists.iter().find_map(pick)
}

/// `rigStateAt`: where every bone of a bones layer is at `frame`.
pub fn rig_state_at(doc: &Value, layer: &Value, frame: f64) -> RigState {
    rig_state(layer.get("rig").unwrap_or(&Value::Null), &rig_pose_at(doc, layer, frame))
}

/// `bindRig`: the bones layer a layer is attached to, if it still exists.
pub fn bind_rig<'a>(doc: &'a Value, layer: &Value) -> Option<Cow<'a, Value>> {
    let b = layer.get("bind").filter(|b| jv::truthy(Some(b)))?;
    let r = any_layer(doc, s_or_empty(b, "rig"), Some(layer))?;
    (is_rig_layer(Some(&r)) && !std::ptr::eq(&*r, layer)).then_some(r)
}

/// `bindMatrixAt`: rest art to where it is at `frame`, for a layer attached rigidly (None when it is not, or bends with a mesh).
pub fn bind_matrix_at(doc: &Value, layer: &Value, frame: f64) -> Option<Mat> {
    let r = bind_rig(doc, layer)?;
    let bind = &layer["bind"];
    if jv::truthy(bind.get("mesh")) {
        return None;
    }
    rig_state_at(doc, &r, frame).get(s_or_empty(bind, "bone")).map(|b| b.skin)
}

/// `meshAt`: a mesh layer's points where they are at `frame` (None when the layer has no mesh).
pub fn mesh_at(doc: &Value, layer: &Value, frame: f64) -> Option<Vec<f64>> {
    let r = bind_rig(doc, layer)?;
    let mesh = layer["bind"].get("mesh").filter(|m| jv::truthy(Some(m)))?;
    Some(deform_mesh(mesh, &rig_state_at(doc, &r, frame)))
}

fn is_identity(m: &Mat) -> bool {
    (m[0] - 1.0).abs() < 1e-9 && m[1].abs() < 1e-9 && m[2].abs() < 1e-9 && (m[3] - 1.0).abs() < 1e-9 && m[4].abs() < 1e-6 && m[5].abs() < 1e-6
}

/// `wrap`: a drawing as a drawing holding one posed group, which every renderer already draws.
fn wrap(d: &Value, matrix: &Mat, pixel_size: f64, mesh: Option<Value>) -> Value {
    let id = format!("{}~bone", s_or_empty(d, "id"));
    let mut layer = vec![("drawing", d.clone()), ("opacity", num(1.0)), ("pixelSize", num(pixel_size))];
    if let Some(m) = mesh {
        layer.push(("mesh", m));
    }
    let group = obj(vec![
        ("id", Value::String(id.clone())),
        ("type", "instance".into()),
        ("symbolId", "".into()),
        ("transform", crate::symbols::identity_transform(0.0, 0.0)),
        ("opacity", num(1.0)),
        ("play", "single".into()),
        ("firstFrame", num(0.0)),
        ("posed", obj(vec![("matrix", jv::mat_value(matrix)), ("layers", Value::Array(vec![obj(layer)]))])),
    ]);
    obj(vec![("id", Value::String(id)), ("kind", "vector".into()), ("shapes", Value::Array(vec![group]))])
}

/// `boundDrawing`: what an attached layer shows: its drawing moved by its bone (or bent by its mesh), as a drawing holding one
/// posed group. Layers that are not attached come back as they are.
pub fn bound_drawing(doc: &Value, layer: &Value, frame: f64, d: &Value) -> Value {
    bound_drawing_lean(doc, layer, frame, d).unwrap_or_else(|| d.clone())
}

/// `boundDrawing` without the copy of the drawing it hands back when nothing is changed: None means "as it is" (not attached, a
/// tilemap, a bone that is not there, or a bone at rest).
pub fn bound_drawing_lean(doc: &Value, layer: &Value, frame: f64, d: &Value) -> Option<Value> {
    let r = bind_rig(doc, layer)?;
    if s(d, "kind") == Some("tilemap") {
        return None;
    }
    let bind = &layer["bind"];
    let st = rig_state_at(doc, &r, frame);
    let pixel_size = if s(layer, "kind") == Some("pixel") { f_or(layer, "pixelSize", f64::NAN) } else { 1.0 };
    if let Some(posed) = bent_mesh_in(bind, &st) {
        return Some(wrap(d, &IDENTITY_MAT, pixel_size, Some(posed)));
    }
    match st.get(s_or_empty(bind, "bone")).map(|b| b.skin) {
        Some(m) if !is_identity(&m) => Some(wrap(d, &m, pixel_size, None)),
        _ => None,
    }
}

/// The mesh a bent layer's drawing is drawn through now: `{ src, dst, triangles }` (rest points, posed points, three indices a
/// triangle), and the layer's pixel size. None when the layer isn't attached with a mesh.
pub fn bent_mesh(doc: &Value, layer: &Value, frame: f64) -> Option<(Value, f64)> {
    let r = bind_rig(doc, layer)?;
    let mesh = bent_mesh_in(&layer["bind"], &rig_state_at(doc, &r, frame))?;
    let pixel_size = if s(layer, "kind") == Some("pixel") { f_or(layer, "pixelSize", f64::NAN) } else { 1.0 };
    Some((mesh, pixel_size))
}

fn bent_mesh_in(bind: &Value, st: &RigState) -> Option<Value> {
    let mesh = bind.get("mesh").filter(|m| jv::truthy(Some(m)) && !list(m, "points").is_empty())?;
    let dst = deform_mesh(mesh, st);
    let to_list = |v: &[f64]| Value::Array(v.iter().map(|x| num(*x)).collect());
    Some(obj(vec![("src", mesh["points"].clone()), ("dst", to_list(&dst)), ("triangles", mesh.get("triangles").cloned().unwrap_or(Value::Array(Vec::new())))]))
}

/// The binder to register on `LayerKinds`: what `rig/index.ts` registers.
pub fn binder() -> crate::layer_kinds::LayerBinder {
    Box::new(bound_drawing)
}

/// The same binder in its lean form (the drawing is not copied when the bone leaves it where it is).
pub fn lean_binder() -> crate::layer_kinds::LayerBinderLean {
    Box::new(bound_drawing_lean)
}

/// `layerMatrix`: rest space to stage space for an attached layer at a frame, composed with `outer`.
pub fn layer_matrix(doc: &Value, layer: &Value, frame: f64, outer: &Mat) -> Mat {
    match bind_matrix_at(doc, layer, frame) {
        Some(m) => mul(outer, &m),
        None => *outer,
    }
}

/// `placementAt`: where a layer's own art is on the stage at a frame beyond the camera: carried by its bone (rigid attachments),
/// then moved by its key's offset. None when it sits where it was drawn.
pub fn placement_at(doc: &Value, layer: &Value, frame: f64) -> Option<Mat> {
    let bone = if jv::truthy(layer.get("bind")) && !jv::truthy(layer["bind"].get("mesh")) { bind_matrix_at(doc, layer, frame) } else { None };
    let off = crate::pose::cel_offset_at(layer, frame);
    let m = match off {
        Some(o) => Some(match bone {
            Some(b) => mul(&[1.0, 0.0, 0.0, 1.0, o.x, o.y], &b),
            None => [1.0, 0.0, 0.0, 1.0, o.x, o.y],
        }),
        None => bone,
    };
    m.filter(|m| !is_identity(m))
}

/// `STAGE_TOOLS`: tools that work on the canvas as a whole rather than on the active layer's art.
pub const STAGE_TOOLS: [&str; 6] = ["bone", "pose", "weights", "hand", "zoom", "eyedropper"];

/// `toLayerSpace`: where a point on screen (stage space) is on an attached layer's own art at rest, so drawing on a turned arm
/// lands where you see it. Unattached layers and stage tools get the point back as it is.
pub fn to_layer_space(doc: &Value, layer_id: Option<&str>, frame: f64, tool: &str, p: (f64, f64)) -> (f64, f64) {
    let Some(id) = layer_id.filter(|_| !STAGE_TOOLS.contains(&tool)) else { return p };
    let Some(layer) = list(doc, "layers").iter().find(|l| s(l, "id") == Some(id)) else { return p };
    // A key that is moved sits outside the bone, so its offset comes off first.
    let p = match crate::pose::cel_offset_at(layer, frame) {
        Some(o) => (p.0 - o.x, p.1 - o.y),
        None => p,
    };
    if !jv::truthy(layer.get("bind")) {
        return p;
    }
    let Some(r) = bind_rig(doc, layer) else { return p };
    let st = rig_state_at(doc, &r, frame);
    if let Some(mesh) = layer["bind"].get("mesh").filter(|m| jv::truthy(Some(m))) {
        if let Some(at) = unpose_on_mesh(mesh, &deform_mesh(mesh, &st), p) {
            return at;
        }
    }
    match st.get(s_or_empty(&layer["bind"], "bone")) {
        Some(b) => apply_mat(&invert(&b.skin), p.0, p.1),
        None => p,
    }
}

/// `overlayMatrix`: the extra transform a tool's overlay needs on an attached or moved layer (None when none).
pub fn overlay_matrix(doc: &Value, layer_id: Option<&str>, frame: f64, tool: &str) -> Option<Mat> {
    let id = layer_id.filter(|_| !STAGE_TOOLS.contains(&tool))?;
    let layer = list(doc, "layers").iter().find(|l| s(l, "id") == Some(id))?;
    placement_at(doc, layer, frame)
}
