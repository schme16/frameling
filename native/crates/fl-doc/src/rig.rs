//! The pose maths a bones layer's keys need (`src/rig/math.ts`: `bonePose`, `stretchOf`, `lerpPose`, `tidyPose`; `src/rig/pose.ts`:
//! `poseKeyAt`, `rigPoseAt`). A pose is an object of bone id to `{ r, x?, y?, s? }`, as a value.

use serde_json::{Map, Value};

use crate::ease::tween_ease;
use crate::jv::{f_or, list, num, s_or_empty};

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
    let drawing = |c: &Value| doc.get("drawings").and_then(|d| d.get(s_or_empty(c, "drawingId"))).filter(|d| !d.is_null());
    let a = drawing(cel);
    let pa = pose_of(a);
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
    lerp_pose(&pa, &pose_of(b), t)
}
