//! The pressure curve: how hard you press (what the pen reports, 0 to 1) becomes how hard Frameling treats it. A cubic curve
//! from (0, 0) to (1, 1) with two handles, plus a minimum (below this counts as no press) and a maximum (at or above this counts
//! as full press). From `src/tablet/curve.ts`.

use crate::clamp01;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// Soft: a light touch already counts for a lot.
pub const SOFT: Curve = Curve { x1: 0.15, y1: 0.55, x2: 0.4, y2: 0.95 };
/// Normal: a straight line.
pub const NORMAL: Curve = Curve { x1: 1.0 / 3.0, y1: 1.0 / 3.0, x2: 2.0 / 3.0, y2: 2.0 / 3.0 };
/// Firm: you have to press harder.
pub const FIRM: Curve = Curve { x1: 0.6, y1: 0.05, x2: 0.85, y2: 0.4 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Soft,
    Normal,
    Firm,
}

impl Preset {
    pub const ORDER: [Preset; 3] = [Preset::Soft, Preset::Normal, Preset::Firm];
    pub fn curve(self) -> Curve {
        match self {
            Preset::Soft => SOFT,
            Preset::Normal => NORMAL,
            Preset::Firm => FIRM,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Preset::Soft => "soft",
            Preset::Normal => "normal",
            Preset::Firm => "firm",
        }
    }
}

impl Curve {
    pub fn to_json(self) -> Value {
        serde_json::json!({ "x1": self.x1, "y1": self.y1, "x2": self.x2, "y2": self.y2 })
    }
}

/// The handles kept in range: x within 0 to 1 so the curve never doubles back, y within 0 to 1 so it never overshoots. A
/// missing or odd value takes the fallback's.
pub fn clean_curve(c: &Value, fallback: Curve) -> Curve {
    let n = |k: &str, d: f64| c.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).map(clamp01).unwrap_or(d);
    Curve { x1: n("x1", fallback.x1), y1: n("y1", fallback.y1), x2: n("x2", fallback.x2), y2: n("y2", fallback.y2) }
}

/// The curve's output for an input from 0 to 1.
pub fn curve_at(c: &Curve, t: f64) -> f64 {
    let x = clamp01(t);
    if x == 0.0 || x == 1.0 {
        return x;
    }
    // Find the curve parameter s whose x is the input (the x of a bezier with ends 0 and 1 rises with s), then read its y.
    let (mut lo, mut hi, mut s) = (0.0f64, 1.0f64, x);
    for _ in 0..28 {
        let bx = 3.0 * (1.0 - s) * (1.0 - s) * s * c.x1 + 3.0 * (1.0 - s) * s * s * c.x2 + s * s * s;
        if (bx - x).abs() < 1e-6 {
            break;
        }
        if bx < x {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    clamp01(3.0 * (1.0 - s) * (1.0 - s) * s * c.y1 + 3.0 * (1.0 - s) * s * s * c.y2 + s * s * s)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressureShape {
    pub curve: Curve,
    /// Pressure at or below this counts as zero. 0 to 0.5.
    pub min: f64,
    /// Pressure at or above this counts as full. 0.5 to 1.
    pub max: f64,
}

pub const MIN_PRESSURE_LIMIT: f64 = 0.5;
pub const MAX_PRESSURE_LIMIT: f64 = 0.5;

/// Keeps min and max apart so the range never collapses.
pub fn clean_range(min: &Value, max: &Value) -> (f64, f64) {
    let mut lo = min.as_f64().filter(|v| v.is_finite()).map(|v| MIN_PRESSURE_LIMIT.min(0f64.max(v))).unwrap_or(0.0);
    let mut hi = max.as_f64().filter(|v| v.is_finite()).map(|v| MAX_PRESSURE_LIMIT.max(1f64.min(v))).unwrap_or(1.0);
    if hi - lo < 0.1 {
        lo = lo.min(hi - 0.1);
        hi = hi.max(lo + 0.1);
    }
    (lo, hi)
}

/// What the pen reported, after the minimum, the maximum and the curve.
pub fn map_pressure(raw: f64, shape: &PressureShape) -> f64 {
    let t = clamp01((raw - shape.min) / 0.01f64.max(shape.max - shape.min));
    curve_at(&shape.curve, t)
}

fn near(a: &Curve, b: &Curve) -> bool {
    (a.x1 - b.x1).abs() + (a.y1 - b.y1).abs() + (a.x2 - b.x2).abs() + (a.y2 - b.y2).abs() < 0.02
}

/// The curve is the straight line it starts as (close enough that a nudge you can't see doesn't count).
pub fn is_plain_curve(c: &Curve) -> bool {
    near(c, &NORMAL)
}

/// The preset a curve is (nearly) the same as, or none for a custom one.
pub fn preset_of(c: &Curve) -> Option<Preset> {
    Preset::ORDER.into_iter().find(|p| near(c, &p.curve()))
}
