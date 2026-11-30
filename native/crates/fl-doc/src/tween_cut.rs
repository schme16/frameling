//! Cutting a tween in two at a frame (drawing on an in-between, moving a property key into one) so the motion over the
//! whole span stays exactly as it was: each half plays its own part of the easing curve (`Tween.slice`), takes its share
//! of the spin and its piece of the motion path (`src/core/tweenCut.ts`).

use serde_json::Value;

use crate::ease::{cut_slice, tween_ease};
use crate::jv::{self, f_or, list, num, obj, s, with, without};
use crate::motion_path::{build_path_table, locate, points_of, PathPoint};
use crate::symbols::{is_instance, pair_instances, point_on_path};
use fl_geom::js::round;

/// The two halves of a cut tween.
#[derive(Debug, Clone, PartialEq)]
pub struct TweenCut {
    /// The tween that now ends at the cut.
    pub first: Value,
    /// The tween the new key carries on with.
    pub second: Value,
    /// Whole turns of spin already done at the cut. The new key shows the pose with those turns taken off (they look the
    /// same), so the halves can share the spin as whole turns.
    pub turns: f64,
}

/// Why a morph can't be cut.
pub const MORPH_CUT_WHY: &str = "That frame is inside a morph (one shape melting into the next), which can't be cut in two. Move the key onto a drawing key instead.";
/// Why a path can't be cut where the easing swings back.
pub const OVERSHOOT_CUT_WHY: &str = "The easing swings back and forth along the motion path around that frame, so the path can't be cut there. Pick another frame, or a smoother easing.";

/// `cutProblem`: why a tween can't be cut `at` (0..1 along its span of `length` frames), or None when it can. A morph
/// can't. A motion path can't when the easing runs back over ground it has covered (a bounce) or past the path's ends on
/// either side of the cut: each half's piece of the path runs start to end once.
pub fn cut_problem(tw: Option<&Value>, at: f64, length: f64) -> Option<&'static str> {
    let tw = tw.filter(|t| jv::truthy(Some(t)))?;
    if s(tw, "kind") == Some("shape") || !list(tw, "hints").is_empty() {
        return Some(MORPH_CUT_WHY);
    }
    if tw.get("path").is_some_and(|p| list(p, "points").len() > 1) {
        let e = tween_ease(tw, at);
        if e < 0.0 || e > 1.0 {
            return Some(OVERSHOOT_CUT_WHY);
        }
        let eps = 1e-9;
        let mut fr = 0.0;
        while fr <= length {
            let raw = fr / length;
            let t = tween_ease(tw, raw);
            let bad = if raw <= at { t < -eps || t > e + eps } else { t < e - eps || t > 1.0 + eps };
            if bad {
                return Some(OVERSHOOT_CUT_WHY);
            }
            fr += 1.0;
        }
    }
    None
}

fn tidy(n: f64) -> f64 {
    if n.abs() < 1e-9 { 0.0 } else { round(n * 1e6) / 1e6 }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn mid(a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
}

fn xy(p: (f64, f64)) -> Value {
    jv::xy(p.0, p.1)
}

fn at(v: &Value, k: &str) -> (f64, f64) {
    let c = &v[k];
    (jv::f(c, "x"), jv::f(c, "y"))
}

/// `splitPath`: cuts a motion path where the follower is when it has gone `e` (0..1) of the way by distance. The follower
/// measures distance exactly (`motion_path`), so the cut curve is split at the very point it stands on, and each piece keeps
/// its curves and plays exactly as that stretch of the whole did.
pub fn split_path(points: &[Value], e: f64) -> (Vec<Value>, Vec<Value>) {
    let whole = || (points.to_vec(), points.to_vec());
    if points.len() < 2 {
        return whole();
    }
    let pp: Vec<PathPoint> = points.iter().map(PathPoint::of).collect();
    let tab = build_path_table(&pp);
    if !(tab.total > 0.0) {
        return whole();
    }
    let Some(at0) = locate(&tab, fl_geom::js::max(0.0, fl_geom::js::min(1.0, e)) * tab.total) else { return whole() };
    let j = at0.curve + 1;
    let t = at0.t;
    let q = &points[j];
    let a = &points[j - 1];
    let mut first: Vec<Value> = points[..j].to_vec();
    let mut second: Vec<Value> = points[j + 1..].to_vec();
    let has_curve = jv::has(q, "c1") && jv::has(q, "c2");
    if has_curve {
        // De Casteljau at the curve parameter the follower had reached.
        let (a_, c1, c2, q_) = ((jv::f(a, "x"), jv::f(a, "y")), at(q, "c1"), at(q, "c2"), (jv::f(q, "x"), jv::f(q, "y")));
        let p01 = mid(a_, c1, t);
        let p12 = mid(c1, c2, t);
        let p23 = mid(c2, q_, t);
        let p012 = mid(p01, p12, t);
        let p123 = mid(p12, p23, t);
        let pt = mid(p012, p123, t);
        first.push(obj(vec![("x", num(pt.0)), ("y", num(pt.1)), ("c1", xy(p01)), ("c2", xy(p012))]));
        second.insert(0, with(&with(q, "c1", xy(p123)), "c2", xy(p23)));
        second.insert(0, jv::xy(pt.0, pt.1));
    } else {
        let pt = mid((jv::f(a, "x"), jv::f(a, "y")), (jv::f(q, "x"), jv::f(q, "y")), t);
        first.push(jv::xy(pt.0, pt.1));
        second.insert(0, q.clone());
        second.insert(0, jv::xy(pt.0, pt.1));
    }
    (first, second)
}

/// Gives a tween `x` turns: the whole ones as its spin (what the user sees and edits), the fraction as its facing.
fn keep_spin(tw: &mut Value, x: f64) {
    let whole = round(x);
    let frac = tidy(x - whole);
    if whole != 0.0 && !whole.is_nan() {
        *tw = with(tw, "spin", num(whole));
    }
    if frac != 0.0 && !frac.is_nan() {
        *tw = with(tw, "facing", num(frac));
    }
}

/// `cutTween`: the two halves of a tween cut `at` (0..1 along the span). Callers check `cut_problem` first. `faces` is false
/// for things that don't turn to face along a path (the camera).
pub fn cut_tween(tw: &Value, at_: f64, faces: bool) -> TweenCut {
    let (s1, s2) = cut_slice(tw, at_);
    // How far through the motion it is at the cut: the span's own eased progress (so with easing it is what shows).
    let e = tween_ease(tw, at_);
    let mut base = tw.clone();
    for k in ["slice", "spin", "facing", "path"] {
        base = without(&base, k);
    }
    let mut first = base.clone();
    let mut second = base;
    if let Some(a) = s1 {
        first = with(&first, "slice", Value::Array(vec![num(a[0]), num(a[1])]));
    }
    if let Some(b) = s2 {
        second = with(&second, "slice", Value::Array(vec![num(b[0]), num(b[1])]));
    }
    // The whole turns the user asked for and the path's facing fraction travel together; they are split apart again below.
    let spin = f_or(tw, "spin", 0.0) + f_or(tw, "facing", 0.0);
    // Turns the heading has gone through by the cut when the object turns to face along its path.
    let mut heading = 0.0;
    if let Some(path) = tw.get("path").filter(|p| jv::truthy(Some(p))) {
        let pts = list(path, "points");
        let (p1, p2) = if pts.len() > 1 { split_path(pts, e) } else { (pts.to_vec(), pts.to_vec()) };
        first = with(&first, "path", with(path, "points", Value::Array(p1)));
        second = with(&second, "path", with(path, "points", Value::Array(p2)));
        if faces && jv::has(path, "orient") && pts.len() > 1 {
            heading = (point_on_path(path, e).angle - point_on_path(path, 0.0).angle) / 360.0;
        }
        let _ = points_of;
    }
    // The new key shows spin*e turns (and the heading) already done. Take whole turns off it and give them to the first
    // half; the rest of the spin, and the heading it can't show, are carried as small spins so both halves line up.
    let turns = (spin * e).trunc();
    let s1n = tidy(turns - heading);
    let s2n = tidy(spin - turns + heading);
    keep_spin(&mut first, s1n);
    keep_spin(&mut second, s2n);
    TweenCut { first, second, turns }
}

/// `takeTurns`: takes the whole turns a cut gave to the first half off the new key's copies (`shown` is the in-between
/// copied into the new key). Only copies that glide to a partner on the next key spin, so only those change. `from` is
/// the key being cut and `to` the key after it, in the order `shown`'s copies were made from.
pub fn take_turns(shown: &mut Value, from: Option<&Value>, to: Option<&Value>, turns: f64) {
    if turns == 0.0 || turns.is_nan() {
        return;
    }
    let Some(from) = from.filter(|d| s(d, "kind") == Some("vector")) else { return };
    let own: Vec<&Value> = list(from, "shapes").iter().filter(|x| is_instance(x)).collect();
    let to_inst: Vec<&Value> = match to {
        Some(t) if s(t, "kind") == Some("vector") => list(t, "shapes").iter().filter(|x| is_instance(x)).collect(),
        _ => Vec::new(),
    };
    let pairs = pair_instances(&own, &to_inst);
    let mut i = 0;
    if let Some(Value::Array(shapes)) = shown.get_mut("shapes") {
        for sh in shapes.iter_mut().filter(|x| s(x, "type") == Some("instance")) {
            let paired = pairs.get(i).copied().flatten().is_some();
            if paired {
                if let Some(Value::Object(t)) = sh.get_mut("transform") {
                    let r = t.get("rotation").and_then(Value::as_f64).unwrap_or(f64::NAN) - turns * 360.0;
                    t.insert("rotation".into(), num(r));
                }
            }
            i += 1;
        }
    }
}
