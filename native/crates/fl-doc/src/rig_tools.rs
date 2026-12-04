//! The rig tools' maths, as today's `src/rig/math.ts` has it past posing (`rig.rs` is the posing half): IK, pins, turning one bone,
//! moving and stretching one, mirroring a pose, the nearest bone to a point, automatic weights, a mesh over a box, skinning a mesh,
//! and making and stepping through bones. A pose is the same plain value as in `rig.rs` (`{ boneId: { r, x?, y?, s? } }`), a rig is
//! its plain `{ bones: [...] }`. Each function returns a new pose and leaves the one it was given alone.
//!
//! Held to `native/goldens/rig` (`test/native/rig.gen.test.ts`): numbers that went through trigonometry to `TOLERANCE` of 1e-12.

use std::collections::HashMap;

use fl_geom::js::{hypot, max, min};
use fl_geom::jsmath::{atan2, cos, pow, sin};
use serde_json::{Map, Value};

use crate::jv::{f, f_or, list, num, obj, s, s_or_empty};
use crate::rig::{bone_pose, rig_state, stretch_of, RigState, STRETCH_MAX, STRETCH_MIN};
use crate::symbols::{apply_mat, invert, Mat};

pub type Pt = (f64, f64);

const RAD: f64 = std::f64::consts::PI / 180.0;

/// `angleOf`, in degrees.
fn angle_of(dx: f64, dy: f64) -> f64 {
    atan2(dy, dx) / RAD
}

/// `wrapAngle`: an angle wrapped into -180..180.
pub fn wrap_angle(a: f64) -> f64 {
    let x = ((a + 180.0) % 360.0 + 360.0) % 360.0 - 180.0;
    if x == -180.0 { 180.0 } else { x }
}

fn nonzero(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

fn no_pose() -> Value {
    Value::Object(Map::new())
}

/// `pose[id] ?? { r: 0 }`.
fn bone_of(pose: &Value, id: &str) -> Value {
    pose.get(id).filter(|p| !p.is_null()).cloned().unwrap_or_else(|| obj(vec![("r", num(0.0))]))
}

/// `{ ...pose, [id]: value }`: the pose with one bone's entry put in (at its place if it had one, else at the end).
fn put(pose: &Value, id: &str, value: Value) -> Value {
    let mut out = pose.clone();
    match &mut out {
        Value::Object(m) => {
            m.insert(id.to_string(), value);
        }
        _ => {
            let mut m = Map::new();
            m.insert(id.to_string(), value);
            out = Value::Object(m);
        }
    }
    out
}

/// `{ ...p, [key]: value }`.
fn with_key(p: &Value, key: &str, value: Value) -> Value {
    let mut out = p.clone();
    if let Value::Object(m) = &mut out {
        m.insert(key.to_string(), value);
    }
    out
}

fn bones(rig: &Value) -> &[Value] {
    list(rig, "bones")
}

fn bone_by_id<'a>(rig: &'a Value, id: &str) -> Option<&'a Value> {
    bones(rig).iter().find(|b| s(b, "id") == Some(id))
}

fn parent_of(b: &Value) -> Option<&str> {
    s(b, "parent")
}

fn pinned(b: &Value) -> bool {
    crate::jv::truthy(b.get("pin"))
}

// ---------------------------------------------------------------- the skeleton's shape

/// `childrenOf`: the bones hanging straight from `id` (None: the roots).
pub fn children_of<'a>(rig: &'a Value, id: Option<&str>) -> Vec<&'a Value> {
    bones(rig).iter().filter(|b| parent_of(b) == id).collect()
}

/// `descendants`: a bone and every bone hanging below it (in the rig's order).
pub fn descendants(rig: &Value, id: &str) -> Vec<String> {
    let mut out = vec![id.to_string()];
    for b in bones(rig) {
        if let Some(p) = parent_of(b) {
            if out.iter().any(|x| x == p) {
                out.push(s_or_empty(b, "id").to_string());
            }
        }
    }
    out
}

/// `ikChain`: the bones IK bends when the tip of `id` is dragged, root first: `id` and its parents, up to `max` bones, stopping before a
/// pinned bone or a bone where the skeleton branches.
pub fn ik_chain(rig: &Value, id: &str, max_len: usize) -> Vec<String> {
    let mut chain = vec![id.to_string()];
    let mut cur = bone_by_id(rig, id);
    while let Some(c) = cur {
        let Some(pid) = parent_of(c) else { break };
        if chain.len() >= max_len {
            break;
        }
        let Some(p) = bone_by_id(rig, pid) else { break };
        if pinned(p) || children_of(rig, Some(pid)).len() > 1 {
            break;
        }
        chain.insert(0, pid.to_string());
        cur = Some(p);
    }
    chain
}

// ---------------------------------------------------------------- IK

/// `solvePoints`: moves a chain of points (bases of n segments, then the end) so the end reaches `target`, keeping the first point and
/// every segment's length. One segment points at it; two are solved exactly (keeping the side the middle joint bends to); longer
/// chains use CCD. A target out of reach straightens the chain toward it.
pub fn solve_points(joints: &[Pt], target: Pt, iterations: usize, bend_hint: f64) -> Vec<Pt> {
    let mut p: Vec<Pt> = joints.to_vec();
    if p.len() < 2 {
        return p;
    }
    let n = p.len() - 1;
    let root = p[0];
    let lens: Vec<f64> = (0..n).map(|i| hypot(p[i + 1].0 - p[i].0, p[i + 1].1 - p[i].1)).collect();
    let (dx, dy) = (target.0 - root.0, target.1 - root.1);
    let dist = hypot(dx, dy);
    if dist < 1e-9 {
        return p;
    }
    let phi = atan2(dy, dx);
    if n == 1 {
        return vec![root, (root.0 + cos(phi) * lens[0], root.1 + sin(phi) * lens[0])];
    }
    if n == 2 {
        let (l1, l2) = (lens[0], lens[1]);
        let d = max((l1 - l2).abs(), min(l1 + l2, dist));
        let cross = (p[1].0 - root.0) * (p[2].1 - root.1) - (p[1].1 - root.1) * (p[2].0 - root.0);
        // Keep the elbow on the side it's on now. A straight limb bends the way it was drawn (the hint), else clockwise.
        let side = if cross.abs() > 1e-6 * (l1 + l2) * (l1 + l2) { cross } else { bend_hint };
        let bend = if side > 0.0 { -1.0 } else { 1.0 };
        let mut a = 0.0;
        if l1 > 1e-9 && d > 1e-9 {
            a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0).acos();
        }
        let mid = (root.0 + cos(phi + bend * a) * l1, root.1 + sin(phi + bend * a) * l1);
        let end = (root.0 + cos(phi) * d, root.1 + sin(phi) * d);
        return vec![root, mid, end];
    }
    // CCD: from the last joint back to the root, turn everything past the joint so the end points at the target.
    for _ in 0..iterations {
        for i in (0..n).rev() {
            let j = p[i];
            let e = p[n];
            let da = atan2(target.1 - j.1, target.0 - j.0) - atan2(e.1 - j.1, e.0 - j.0);
            if da.abs() < 1e-7 {
                continue;
            }
            let (c, s) = (cos(da), sin(da));
            for k in i + 1..=n {
                let (vx, vy) = (p[k].0 - j.0, p[k].1 - j.1);
                p[k] = (j.0 + vx * c - vy * s, j.1 + vx * s + vy * c);
            }
        }
        if hypot(p[n].0 - target.0, p[n].1 - target.1) < 0.01 {
            break;
        }
    }
    p
}

/// `chainPoints`: the points IK works on for a chain: each bone's joint, then the end (the last bone's tip, or `end`).
pub fn chain_points(st: &RigState, chain: &[String], end: Option<Pt>) -> Vec<Pt> {
    let mut pts: Vec<Pt> = chain.iter().map(|id| st.get(id).map_or((f64::NAN, f64::NAN), |b| b.base)).collect();
    pts.push(end.unwrap_or_else(|| chain.last().and_then(|id| st.get(id)).map_or((f64::NAN, f64::NAN), |b| b.tip)));
    pts
}

/// What names the chain's end other than the last bone's tip (`endOf`): the joint of a bone, for a pin.
pub type EndOf<'a> = &'a dyn Fn(&RigState) -> Pt;

/// `solveIK`: the pose with the chain bent so its end (the last bone's tip, or the point `end_of` names) reaches `target`. Only the
/// chain's bones turn.
pub fn solve_ik(rig: &Value, pose: &Value, chain: &[String], target: Pt, end_of: Option<EndOf>) -> Value {
    if chain.is_empty() {
        return pose.clone();
    }
    let st0 = rig_state(rig, pose);
    let joints = chain_points(&st0, chain, end_of.map(|f| f(&st0)));
    let mut hint = 0.0;
    if chain.len() == 2 {
        // Which way the limb bends as drawn, for when it's straight now.
        let rest = rig_state(rig, &no_pose());
        let r = chain_points(&rest, chain, end_of.map(|f| f(&rest)));
        hint = (r[1].0 - r[0].0) * (r[2].1 - r[0].1) - (r[1].1 - r[0].1) * (r[2].0 - r[0].0);
    }
    let want = solve_points(&joints, target, 24, hint);
    turn_chain_to(rig, pose, chain, &want, end_of)
}

/// `turnChainTo`: turns each bone of the chain, root first, so the chain's points line up with `want`.
fn turn_chain_to(rig: &Value, pose: &Value, chain: &[String], want: &[Pt], end_of: Option<EndOf>) -> Value {
    let mut out = pose.clone();
    for (i, id) in chain.iter().enumerate() {
        let st = rig_state(rig, &out);
        let pts = chain_points(&st, chain, end_of.map(|f| f(&st)));
        let cur = angle_of(pts[i + 1].0 - pts[i].0, pts[i + 1].1 - pts[i].1);
        let next = angle_of(want[i + 1].0 - want[i].0, want[i + 1].1 - want[i].1);
        let d = wrap_angle(next - cur);
        if d.abs() < 1e-9 {
            continue;
        }
        let now = bone_of(&out, id);
        // `out[id]?.r ?? 0`, with the key kept where it was.
        let r = out.get(id.as_str()).filter(|p| !p.is_null()).map_or(0.0, |p| f_or(p, "r", 0.0));
        out = put(&out, id, with_key(&now, "r", num(r + d)));
    }
    out
}

/// `aimBone`: turns one bone (FK) so that it points at `at`, as when its body is dragged.
pub fn aim_bone(rig: &Value, pose: &Value, id: &str, from: Pt, at: Pt) -> Value {
    let st = rig_state(rig, pose);
    let Some(s) = st.get(id) else { return pose.clone() };
    let d = wrap_angle(angle_of(at.0 - s.base.0, at.1 - s.base.1) - angle_of(from.0 - s.base.0, from.1 - s.base.1));
    let now = bone_of(pose, id);
    let r = pose.get(id).filter(|p| !p.is_null()).map_or(0.0, |p| f_or(p, "r", 0.0));
    put(pose, id, with_key(&now, "r", num(r + d)))
}

/// `moveBone`: moves a bone's joint by a world-space amount (in its parent's space underneath).
pub fn move_bone(rig: &Value, pose: &Value, id: &str, dx: f64, dy: f64) -> Value {
    let Some(b) = bone_by_id(rig, id) else { return pose.clone() };
    let (mut lx, mut ly) = (dx, dy);
    if let Some(parent) = parent_of(b) {
        let st = rig_state(rig, pose);
        if let Some(ps) = st.get(parent) {
            let inv = invert(&[ps.posed[0], ps.posed[1], ps.posed[2], ps.posed[3], 0.0, 0.0]);
            let l = apply_mat(&inv, dx, dy);
            lx = l.0;
            ly = l.1;
        }
    }
    let p = bone_of(pose, id);
    let x = f_or(&p, "x", 0.0) + lx;
    let y = f_or(&p, "y", 0.0) + ly;
    put(pose, id, with_key(&with_key(&p, "x", num(x)), "y", num(y)))
}

/// `stretchBone`: squashes or stretches one bone so its tip lands as near `at` as it can along the bone (the pointer's distance from the
/// joint over the bone's length at rest), within the stretch limits.
pub fn stretch_bone(rig: &Value, pose: &Value, id: &str, at: Pt) -> Value {
    let st = rig_state(rig, pose);
    let Some(s) = st.get(id) else { return pose.clone() };
    let bone = bone_by_id(rig, id).unwrap_or(&Value::Null);
    let len = {
        let l = f(bone, "length");
        if nonzero(l) { l } else { 1.0 }
    };
    // How far along the bone's own line the pointer is, in the parent's (possibly stretched) units.
    let (ux, uy) = (cos(s.angle * RAD), sin(s.angle * RAD));
    let along = (at.0 - s.base.0) * ux + (at.1 - s.base.1) * uy;
    let cur = stretch_of(pose.get(id));
    let tip_now = {
        let h = hypot(s.tip.0 - s.base.0, s.tip.1 - s.base.1);
        if nonzero(h) { h } else { len }
    };
    // Scale relative to now, so a stretched parent's own scale is taken into account.
    let want = STRETCH_MAX.min(STRETCH_MIN.max(cur * along / tip_now));
    let p = bone_of(pose, id);
    put(pose, id, bone_pose(f_or(&p, "r", 0.0), f_or(&p, "x", 0.0), f_or(&p, "y", 0.0), want))
}

/// `setStretch`: sets one bone's squash and stretch directly (1 = as drawn).
pub fn set_stretch(pose: &Value, id: &str, st: f64) -> Value {
    let p = bone_of(pose, id);
    put(pose, id, bone_pose(f_or(&p, "r", 0.0), f_or(&p, "x", 0.0), f_or(&p, "y", 0.0), st))
}

// ---------------------------------------------------------------- pins

/// `PinHold`: where a pinned bone was, to hold it there through a drag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinHold {
    pub base: Pt,
    pub angle: f64,
}

/// `capturePins`: where every pinned bone is now, in the rig's order.
pub fn capture_pins(rig: &Value, pose: &Value) -> Vec<(String, PinHold)> {
    let st = rig_state(rig, pose);
    bones(rig).iter().filter(|b| pinned(b)).filter_map(|b| st.get(s_or_empty(b, "id")).map(|s| (s.id.clone(), PinHold { base: s.base, angle: s.angle }))).collect()
}

/// `applyPins`: puts pinned bones back where they were held: the two bones above each one bend (IK) so its joint lands back in place, then
/// it turns to keep its own angle. Pins whose bones are in `skip` (being dragged) are left alone.
pub fn apply_pins(rig: &Value, pose: &Value, holds: &[(String, PinHold)], skip: &[String]) -> Value {
    let mut out = pose.clone();
    for (id, h) in holds {
        let Some(b) = bone_by_id(rig, id) else { continue };
        if skip.contains(id) {
            continue;
        }
        let mut chain: Vec<String> = Vec::new();
        let mut p = parent_of(b).and_then(|pid| bone_by_id(rig, pid));
        while let Some(pb) = p {
            let pid = s_or_empty(pb, "id");
            if chain.len() >= 2 || skip.iter().any(|x| x == pid) || pinned(pb) {
                break;
            }
            chain.insert(0, pid.to_string());
            p = parent_of(pb).and_then(|x| bone_by_id(rig, x));
        }
        if !chain.is_empty() {
            let own = id.clone();
            let end = move |st: &RigState| st.get(&own).map_or((f64::NAN, f64::NAN), |s| s.base);
            out = solve_ik(rig, &out, &chain, h.base, Some(&end));
        }
        let st = rig_state(rig, &out);
        let Some(s) = st.get(id) else { continue };
        let d = wrap_angle(h.angle - s.angle);
        if d.abs() > 1e-9 {
            let now = bone_of(&out, id);
            let r = out.get(id.as_str()).filter(|p| !p.is_null()).map_or(0.0, |p| f_or(p, "r", 0.0));
            out = put(&out, id, with_key(&now, "r", num(r + d)));
        }
    }
    out
}

// ---------------------------------------------------------------- mirror

fn match_case(src: &str, word: &str) -> String {
    if src == src.to_uppercase() {
        return word.to_uppercase();
    }
    if src.chars().next().is_some_and(|c| c.to_string() == c.to_uppercase().to_string()) {
        let mut cs = word.chars();
        return cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default();
    }
    word.to_string()
}

/// `mirrorName`: the name of the other side's bone ("Left arm" and "Right arm", "arm.L" and "arm.R", "L thigh"...), or None.
pub fn mirror_name(name: &str) -> Option<String> {
    use std::sync::OnceLock;
    static RES: OnceLock<[regex::Regex; 3]> = OnceLock::new();
    let res = RES.get_or_init(|| [regex::Regex::new(r"(?i)\bleft\b").unwrap(), regex::Regex::new(r"(?i)\bright\b").unwrap(), regex::Regex::new(r"(^|[\s._-])([LR])($|[\s._-])").unwrap()]);
    for (re, other) in [(&res[0], "right"), (&res[1], "left")] {
        if let Some(m) = re.find(name) {
            let word = match_case(m.as_str(), other);
            return Some(format!("{}{}{}", &name[..m.start()], word, &name[m.end()..]));
        }
    }
    let caps = res[2].captures(name)?;
    let side = caps.get(2)?;
    let flipped = if side.as_str() == "L" { "R" } else { "L" };
    Some(format!("{}{}{}", &name[..side.start()], flipped, &name[side.end()..]))
}

fn by_lower_name(rig: &Value) -> HashMap<String, String> {
    bones(rig).iter().map(|b| (s_or_empty(b, "name").to_lowercase(), s_or_empty(b, "id").to_string())).collect()
}

/// `swapSides`: the pose with left and right swapped and nothing turned around: the near leg takes the far leg's pose.
pub fn swap_sides(rig: &Value, pose: &Value) -> Value {
    let by_name = by_lower_name(rig);
    let mut out = Map::new();
    for b in bones(rig) {
        let id = s_or_empty(b, "id");
        let src = mirror_name(s_or_empty(b, "name")).and_then(|o| by_name.get(&o.to_lowercase()).cloned()).unwrap_or_else(|| id.to_string());
        if let Some(p) = pose.get(src.as_str()).filter(|p| crate::jv::truthy(Some(p))) {
            out.insert(id.to_string(), p.clone());
        }
    }
    Value::Object(out)
}

/// `mirrorPose`: the pose flipped left for right: paired bones swap poses, and every turn reverses (as in a mirror). Bones without a
/// pair keep their place but turn the other way, and joint moves flip sideways.
pub fn mirror_pose(rig: &Value, pose: &Value) -> Value {
    let by_name = by_lower_name(rig);
    let mut out = Map::new();
    for b in bones(rig) {
        let id = s_or_empty(b, "id");
        let src = mirror_name(s_or_empty(b, "name")).and_then(|o| by_name.get(&o.to_lowercase()).cloned()).unwrap_or_else(|| id.to_string());
        let Some(p) = pose.get(src.as_str()).filter(|p| !p.is_null()) else { continue };
        out.insert(id.to_string(), bone_pose(-f_or(p, "r", f64::NAN), -f_or(p, "x", 0.0), f_or(p, "y", 0.0), stretch_of(Some(p))));
    }
    Value::Object(out)
}

// ---------------------------------------------------------------- weights, meshes and skinning

/// `distanceToSegment`.
pub fn distance_to_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if nonzero(l2) { max(0.0, min(1.0, ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2)) } else { 0.0 };
    hypot(p.0 - (a.0 + dx * t), p.1 - (a.1 + dy * t))
}

/// `nearestBone`: the bone nearest a point at rest (by distance to the bone's line), or None for an empty rig.
pub fn nearest_bone<'a>(rig: &'a Value, p: Pt) -> Option<&'a Value> {
    let st = rig_state(rig, &no_pose());
    let mut best: Option<&Value> = None;
    let mut bd = f64::INFINITY;
    for b in bones(rig) {
        let Some(s) = st.get(s_or_empty(b, "id")) else { continue };
        let d = distance_to_segment(p, s.base, s.tip);
        if d < bd {
            bd = d;
            best = Some(b);
        }
    }
    best
}

/// A box, as the art's bounds give it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box4 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `boneForBox`: the bone a part drawn in `box` most likely belongs to: the one that runs closest along the box's long middle line (so a
/// forearm drawn over the top of a thigh still picks the forearm).
pub fn bone_for_box<'a>(rig: &'a Value, bx: &Box4) -> Option<&'a Value> {
    let st = rig_state(rig, &no_pose());
    let (cx, cy) = (bx.x + bx.w / 2.0, bx.y + bx.h / 2.0);
    let tall = bx.h >= bx.w;
    let pts: Vec<Pt> = (0..=4)
        .map(|k| {
            let t = 0.1 + (0.8 * k as f64) / 4.0;
            if tall { (cx, bx.y + bx.h * t) } else { (bx.x + bx.w * t, cy) }
        })
        .collect();
    let mut best: Option<&Value> = None;
    let mut bd = f64::INFINITY;
    for b in bones(rig) {
        let Some(s) = st.get(s_or_empty(b, "id")) else { continue };
        // The middle counts double, so a small part sits with the bone right under it.
        let mut d = distance_to_segment((cx, cy), s.base, s.tip);
        for p in &pts {
            d += distance_to_segment(*p, s.base, s.tip) / 2.0;
        }
        if d < bd - 1e-6 {
            bd = d;
            best = Some(b);
        }
    }
    best
}

/// `autoWeights`: automatic weights for one point: the (up to `max`) nearest bones pull it in proportion to 1 / distance^3, so a point on a
/// bone follows it rigidly and one between two bones blends them. Flat pairs [bone index, weight], summing to 1.
pub fn auto_weights(p: Pt, segs: &[(Pt, Pt)], max_bones: usize, falloff: f64) -> Vec<f64> {
    if segs.is_empty() {
        return Vec::new();
    }
    let mut ds: Vec<(usize, f64)> = segs.iter().enumerate().map(|(i, s)| (i, distance_to_segment(p, s.0, s.1))).collect();
    ds.sort_by(|a, b| (a.1 - b.1).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    let keep = max_bones.max(1).min(ds.len());
    let raw: Vec<(usize, f64)> = ds[..keep].iter().map(|e| (e.0, 1.0 / pow(e.1 + 1.0, falloff))).collect();
    let sum: f64 = raw.iter().fold(0.0, |a, e| a + e.1);
    let kept: Vec<&(usize, f64)> = raw.iter().filter(|e| e.1 / sum >= 0.02).collect();
    let s2: f64 = kept.iter().fold(0.0, |a, e| a + e.1);
    let mut out = Vec::new();
    for e in kept {
        out.push(e.0 as f64);
        out.push(e.1 / s2);
    }
    out
}

/// A triangle mesh: `points` as flat x, y pairs and `triangles` as indices into them.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub points: Vec<f64>,
    pub triangles: Vec<usize>,
}

/// `gridMesh`: a triangle mesh over a box: a grid of about `cells` squares along the longer side, two triangles each, keeping only squares
/// `keep` says have art in them (all of them when it's missing). Points nobody uses are dropped.
pub fn grid_mesh(bx: &Box4, cells: f64, keep: Option<&dyn Fn(f64, f64, f64, f64) -> bool>) -> Grid {
    let step = max(bx.w, bx.h) / max(1.0, cells);
    let cols = max(1.0, (bx.w / step).ceil()) as usize;
    let rows = max(1.0, (bx.h / step).ceil()) as usize;
    let (cw, ch) = (bx.w / cols as f64, bx.h / rows as f64);
    let mut index: HashMap<usize, usize> = HashMap::new();
    let mut points: Vec<f64> = Vec::new();
    let mut triangles: Vec<usize> = Vec::new();
    let mut at = |i: usize, j: usize, points: &mut Vec<f64>| -> usize {
        let k = j * (cols + 1) + i;
        *index.entry(k).or_insert_with(|| {
            let v = points.len() / 2;
            points.push(bx.x + i as f64 * cw);
            points.push(bx.y + j as f64 * ch);
            v
        })
    };
    for j in 0..rows {
        for i in 0..cols {
            if let Some(keep) = keep {
                if !keep(bx.x + i as f64 * cw, bx.y + j as f64 * ch, cw, ch) {
                    continue;
                }
            }
            let a = at(i, j, &mut points);
            let b = at(i + 1, j, &mut points);
            let c = at(i, j + 1, &mut points);
            let d = at(i + 1, j + 1, &mut points);
            triangles.extend([a, b, c, b, d, c]);
        }
    }
    Grid { points, triangles }
}

impl Grid {
    pub fn to_value(&self) -> Value {
        obj(vec![("points", Value::Array(self.points.iter().map(|x| num(*x)).collect())), ("triangles", Value::Array(self.triangles.iter().map(|x| num(*x as f64)).collect()))])
    }
}

/// `SkinMesh`: points, triangles, the bones that pull on them and each point's weights (flat pairs of bone index and weight).
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub points: Vec<f64>,
    pub triangles: Vec<usize>,
    pub bones: Vec<String>,
    pub weights: Vec<Vec<f64>>,
}

impl Mesh {
    pub fn from_value(v: &Value) -> Mesh {
        let nums = |k: &str| -> Vec<f64> { list(v, k).iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect() };
        Mesh {
            points: nums("points"),
            triangles: nums("triangles").iter().map(|x| *x as usize).collect(),
            bones: list(v, "bones").iter().map(|x| x.as_str().unwrap_or("").to_string()).collect(),
            weights: list(v, "weights").iter().map(|w| w.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default()).collect(),
        }
    }

    pub fn to_value(&self) -> Value {
        let floats = |v: &[f64]| Value::Array(v.iter().map(|x| num(*x)).collect());
        obj(vec![
            ("points", floats(&self.points)),
            ("triangles", Value::Array(self.triangles.iter().map(|x| num(*x as f64)).collect())),
            ("bones", Value::Array(self.bones.iter().map(|b| Value::String(b.clone())).collect())),
            ("weights", Value::Array(self.weights.iter().map(|w| floats(w)).collect())),
        ])
    }
}

/// `skinMesh`: a mesh with automatic weights for every bone of the rig, as it is at rest.
pub fn skin_mesh(rig: &Value, grid: &Grid, max_bones: usize) -> Mesh {
    let st = rig_state(rig, &no_pose());
    let ids: Vec<String> = bones(rig).iter().map(|b| s_or_empty(b, "id").to_string()).collect();
    let segs: Vec<(Pt, Pt)> = ids.iter().map(|id| st.get(id).map_or(((f64::NAN, f64::NAN), (f64::NAN, f64::NAN)), |s| (s.base, s.tip))).collect();
    let weights = grid.points.chunks(2).map(|p| auto_weights((p[0], p[1]), &segs, max_bones, 3.0)).collect();
    Mesh { points: grid.points.clone(), triangles: grid.triangles.clone(), bones: ids, weights }
}

/// A mesh from its value, rebuilt with automatic weights (`skinMesh(rig, mesh)` over a stored mesh's points and triangles).
pub fn reskin(rig: &Value, mesh: &Value) -> Value {
    let m = Mesh::from_value(mesh);
    skin_mesh(rig, &Grid { points: m.points, triangles: m.triangles }, 4).to_value()
}

// ---------------------------------------------------------------- making bones

/// `boneBetween`: a bone from `a` to `b`.
pub fn bone_between(id: &str, name: &str, a: Pt, b: Pt, parent: Option<&str>) -> Value {
    obj(vec![
        ("id", Value::String(id.into())),
        ("name", Value::String(name.into())),
        ("parent", parent.map_or(Value::Null, |p| Value::String(p.into()))),
        ("x", num(a.0)),
        ("y", num(a.1)),
        ("angle", num(angle_of(b.0 - a.0, b.1 - a.1))),
        ("length", num(max(1.0, hypot(b.0 - a.0, b.1 - a.1)))),
    ])
}

/// `restTip`: the bone's tip at rest.
pub fn rest_tip(b: &Value) -> Pt {
    let (a, l) = (f(b, "angle"), f(b, "length"));
    (f(b, "x") + cos(a * RAD) * l, f(b, "y") + sin(a * RAD) * l)
}

/// `nextBoneFrom`: where the next bone in a chain goes when a person asks for one instead of dragging it: from the tip of this bone,
/// carrying on the way it points, a little shorter. Document space.
pub fn next_bone_from(base: Pt, tip: Pt) -> (Pt, Pt) {
    let (dx, dy) = (tip.0 - base.0, tip.1 - base.1);
    let len = {
        let h = hypot(dx, dy);
        if nonzero(h) { h } else { 1.0 }
    };
    let next = max(16.0, min(len * 0.85, 160.0));
    (tip, (tip.0 + (dx / len) * next, tip.1 + (dy / len) * next))
}

/// `stepBone`: the bone to pick when stepping through the skeleton: up to its parent, or down to its first child.
pub fn step_bone(rig: &Value, id: &str, parent: bool) -> Option<String> {
    let b = bone_by_id(rig, id)?;
    if parent {
        return parent_of(b).map(str::to_string);
    }
    bones(rig).iter().find(|x| parent_of(x) == Some(id)).map(|x| s_or_empty(x, "id").to_string())
}

/// Where the bone's matrix puts a point, for callers that hold a `Mat`.
pub fn map_point(m: &Mat, p: Pt) -> Pt {
    apply_mat(m, p.0, p.1)
}
