//! Easing: how in-betweens speed up and slow down (`src/core/ease.ts`). A named preset or a cubic bezier
//! `[x1, y1, x2, y2]`, as a value. The words the screen shows for each preset are left to the screen.

use fl_geom::jsmath::{pow, sin};
use serde_json::Value;

/// The preset names, in the order the screen lists them.
pub const EASE_PRESETS: [&str; 8] = ["linear", "easeIn", "easeOut", "easeInOut", "backIn", "backOut", "elasticOut", "bounceOut"];

fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64) -> impl Fn(f64) -> f64 {
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sx = move |t: f64| ((ax * t + bx) * t + cx) * t;
    let sy = move |t: f64| ((ay * t + by) * t + cy) * t;
    let dx = move |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    move |x: f64| {
        let mut t = x;
        for _ in 0..8 {
            let e = sx(t) - x;
            if e.abs() < 1e-6 {
                break;
            }
            let d = dx(t);
            if d.abs() < 1e-6 {
                break;
            }
            t -= e / d;
        }
        if t < 0.0 || t > 1.0 || (sx(t) - x).abs() > 1e-4 {
            // Newton wandered off: bisect instead.
            let (mut lo, mut hi) = (0.0, 1.0);
            t = x;
            for _ in 0..40 {
                let v = sx(t);
                if (v - x).abs() < 1e-7 {
                    break;
                }
                if v < x {
                    lo = t;
                } else {
                    hi = t;
                }
                t = (lo + hi) / 2.0;
            }
        }
        sy(t)
    }
}

/// `ease`: eased progress for `t` in 0..1. Can go past 0 or 1 (overshoot, springy). `e` is a preset name or four numbers;
/// anything else is steady.
pub fn ease(e: Option<&Value>, t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    if let Some(Value::Array(a)) = e {
        let g = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
        return cubic_bezier(g(0), g(1), g(2), g(3))(t);
    }
    let mut t = t;
    match e.and_then(Value::as_str) {
        Some("easeIn") => t * t * t,
        Some("easeOut") => 1.0 - pow(1.0 - t, 3.0),
        Some("easeInOut") => {
            if t < 0.5 { 4.0 * t * t * t } else { 1.0 - pow(-2.0 * t + 2.0, 3.0) / 2.0 }
        }
        Some("backIn") => {
            let c = 1.70158;
            (c + 1.0) * t * t * t - c * t * t
        }
        Some("backOut") => {
            let c = 1.70158;
            1.0 + (c + 1.0) * pow(t - 1.0, 3.0) + c * pow(t - 1.0, 2.0)
        }
        Some("elasticOut") => pow(2.0, -10.0 * t) * sin((t * 10.0 - 0.75) * ((2.0 * std::f64::consts::PI) / 3.0)) + 1.0,
        Some("bounceOut") => {
            let n = 7.5625;
            let d = 2.75;
            if t < 1.0 / d {
                return n * t * t;
            }
            if t < 2.0 / d {
                t -= 1.5 / d;
                return n * t * t + 0.75;
            }
            if t < 2.5 / d {
                t -= 2.25 / d;
                return n * t * t + 0.9375;
            }
            t -= 2.625 / d;
            n * t * t + 0.984375
        }
        _ => t,
    }
}

/// `tweenEase`: a span's eased progress at `raw` (0..1 along the span): its easing curve, or the part of it the span
/// plays (`tw.slice`). `tw` is a tween (`{ ease, slice? }`).
pub fn tween_ease(tw: &Value, raw: f64) -> f64 {
    let e = tw.get("ease");
    let sl = tw.get("slice").and_then(Value::as_array).filter(|a| a.len() >= 2);
    let Some(sl) = sl else { return ease(e, raw) };
    let s0 = sl[0].as_f64().unwrap_or(f64::NAN);
    let s1 = sl[1].as_f64().unwrap_or(f64::NAN);
    let a = ease(e, s0);
    let d = ease(e, s1) - a;
    if d.abs() < 1e-9 {
        return raw;
    }
    (ease(e, s0 + (s1 - s0) * fl_geom::js::clamp(raw, 0.0, 1.0)) - a) / d
}

/// `cutSlice`: the parts of the curve a span plays after being cut `at` (0..1 along the span) in two: first half, second half.
pub fn cut_slice(tw: &Value, at: f64) -> (Option<[f64; 2]>, Option<[f64; 2]>) {
    let (a, b) = match tw.get("slice").and_then(Value::as_array) {
        Some(s) if s.len() >= 2 => (s[0].as_f64().unwrap_or(f64::NAN), s[1].as_f64().unwrap_or(f64::NAN)),
        _ => (0.0, 1.0),
    };
    let m = a + (b - a) * at;
    let tidy = |x: f64, y: f64| if x == 0.0 && y == 1.0 { None } else { Some([x, y]) };
    (tidy(a, m), tidy(m, b))
}

/// `bezierFor`: the nearest cubic bezier to a preset, so dragging a curve handle starts from what was there.
pub fn bezier_for(e: &Value) -> [f64; 4] {
    if let Value::Array(a) = e {
        let g = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
        return [g(0), g(1), g(2), g(3)];
    }
    match e.as_str() {
        Some("linear") => [0.0, 0.0, 1.0, 1.0],
        Some("easeIn") => [0.42, 0.0, 1.0, 1.0],
        Some("easeOut") => [0.0, 0.0, 0.58, 1.0],
        Some("easeInOut") => [0.42, 0.0, 0.58, 1.0],
        Some("backIn") => [0.6, -0.28, 0.735, 0.045],
        Some("backOut") => [0.175, 0.885, 0.32, 1.275],
        Some("elasticOut") => [0.2, 1.6, 0.4, 1.0],
        Some("bounceOut") => [0.25, 1.3, 0.5, 1.0],
        _ => [0.25, 0.1, 0.25, 1.0],
    }
}

/// `isEasing`: true for something that can be stored as an easing (used when reading files).
pub fn is_easing(v: &Value) -> bool {
    match v {
        Value::String(s) => EASE_PRESETS.contains(&s.as_str()),
        Value::Array(a) => a.len() == 4 && a.iter().all(|x| x.as_f64().is_some_and(f64::is_finite)),
        _ => false,
    }
}

/// One of the easing presets in plain words (`EASE_PRESETS`): the id, the plain label, the industry term, what it does.
pub struct EasePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub term: &'static str,
    pub description: &'static str,
}

/// `EASE_PRESETS`, in the order the panel lists them.
pub const PRESETS: [EasePreset; 8] = [
    EasePreset { id: "linear", label: "Steady", term: "linear", description: "The same speed all the way." },
    EasePreset { id: "easeIn", label: "Gentle start", term: "ease in", description: "Starts slowly and speeds up." },
    EasePreset { id: "easeOut", label: "Gentle stop", term: "ease out", description: "Moves off quickly and slows to a stop." },
    EasePreset { id: "easeInOut", label: "Gentle start and stop", term: "ease in and out", description: "Slow at both ends, quickest in the middle." },
    EasePreset { id: "backIn", label: "Wind up", term: "anticipation", description: "Pulls back a little before it goes." },
    EasePreset { id: "backOut", label: "Overshoot", term: "back out", description: "Goes a bit too far, then settles back." },
    EasePreset { id: "elasticOut", label: "Springy", term: "elastic", description: "Wobbles like a spring before it settles." },
    EasePreset { id: "bounceOut", label: "Bouncy", term: "bounce", description: "Lands and bounces, like a dropped ball." },
];

/// `presetOf`.
pub fn preset_of(e: &Value) -> Option<&'static EasePreset> {
    e.as_str().and_then(|id| PRESETS.iter().find(|p| p.id == id))
}

/// `easeLabel`: the plain-words name of an easing ("Gentle stop", or "Custom curve").
pub fn ease_label(e: &Value) -> &'static str {
    preset_of(e).map_or("Custom curve", |p| p.label)
}
