//! Brush dynamics (`src/dab/dynamics.ts`): what the pen, the hand and the stroke itself do to each dab. A route takes a
//! source (0 to 1) and pushes a target by an amount.

use crate::curve::{Curve, clean_curve, same_curve};
use crate::rng::Rng;
use crate::{clamp01, r3};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynSource {
    Pressure,
    Tilt,
    Twist,
    Speed,
    Direction,
    Fade,
    Random,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynTarget {
    Size,
    Flow,
    Opacity,
    Angle,
    Scatter,
    Mix,
    Hue,
    Saturation,
    Lightness,
}

pub const DYN_SOURCES: [(&str, DynSource); 7] = [
    ("pressure", DynSource::Pressure),
    ("tilt", DynSource::Tilt),
    ("twist", DynSource::Twist),
    ("speed", DynSource::Speed),
    ("direction", DynSource::Direction),
    ("fade", DynSource::Fade),
    ("random", DynSource::Random),
];
pub const DYN_TARGETS: [(&str, DynTarget); 9] = [
    ("size", DynTarget::Size),
    ("flow", DynTarget::Flow),
    ("opacity", DynTarget::Opacity),
    ("angle", DynTarget::Angle),
    ("scatter", DynTarget::Scatter),
    ("mix", DynTarget::Mix),
    ("hue", DynTarget::Hue),
    ("saturation", DynTarget::Saturation),
    ("lightness", DynTarget::Lightness),
];

impl DynSource {
    pub fn name(self) -> &'static str {
        DYN_SOURCES.iter().find(|(_, s)| *s == self).unwrap().0
    }
}
impl DynTarget {
    pub fn name(self) -> &'static str {
        DYN_TARGETS.iter().find(|(_, s)| *s == self).unwrap().0
    }
}

/// One input driving one setting.
#[derive(Clone, Debug)]
pub struct DynRoute {
    pub from: DynSource,
    pub to: DynTarget,
    pub amount: f64,
    pub invert: bool,
    pub curve: Option<Curve>,
    /// The power the route's push is raised to (Procreate raises the pen's opacity controls to 2.5, so a light touch is lighter than the straight line says). 1 is off.
    pub power: f64,
}

pub const MAX_ROUTES: usize = 16;
pub const FADE_DEFAULT: f64 = 150.0;
pub const FADE_MIN: f64 = 10.0;
pub const FADE_MAX: f64 = 2000.0;

/// Routes read from saved or shared data: only well-formed ones, the amount held to 0 to 1, and no more than `MAX_ROUTES`.
pub fn clean_routes(raw: Option<&Value>) -> Vec<DynRoute> {
    let Some(arr) = raw.and_then(Value::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    for r in arr {
        if out.len() >= MAX_ROUTES {
            break;
        }
        let Some(o) = r.as_object() else { continue };
        let from = o.get("from").and_then(Value::as_str).and_then(|s| DYN_SOURCES.iter().find(|(n, _)| *n == s)).map(|(_, v)| *v);
        let to = o.get("to").and_then(Value::as_str).and_then(|s| DYN_TARGETS.iter().find(|(n, _)| *n == s)).map(|(_, v)| *v);
        let (Some(from), Some(to)) = (from, to) else { continue };
        let amount = match o.get("amount").and_then(Value::as_f64) {
            Some(a) if a.is_finite() => clamp01(a),
            _ => 1.0,
        };
        out.push(DynRoute { from, to, amount: r3(amount), invert: o.get("invert").and_then(Value::as_bool) == Some(true), curve: clean_curve(o.get("curve")), power: match o.get("power").and_then(Value::as_f64) { Some(p) if p.is_finite() => r3(p.clamp(1.0, 4.0)), _ => 1.0 } });
    }
    out
}

pub fn same_routes(a: &[DynRoute], b: &[DynRoute]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(r, s)| r.from == s.from && r.to == s.to && r.invert == s.invert && (r.power - s.power).abs() < 1e-6 && (r.amount - s.amount).abs() < 1e-6 && same_curve(r.curve.as_ref(), s.curve.as_ref()))
}

/// What a dab can feel right now. A source the device cannot give (a mouse has no tilt) is left None, and its routes sit out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inputs {
    pub pressure: Option<f64>,
    pub tilt: Option<f64>,
    pub twist: Option<f64>,
    pub speed: Option<f64>,
    pub heading: Option<f64>,
    pub travelled: Option<f64>,
}

/// What the pen and hand are doing at one pointer event (`Sense`).
pub type Sense = Inputs;

/// The pushes the routes add up to. Size and flow multiply the dab's own; the others add to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    pub size: f64,
    pub flow: f64,
    pub opacity: f64,
    pub angle: f64,
    pub scatter: f64,
    pub mix: f64,
    pub hue: f64,
    pub sat: f64,
    pub light: f64,
}

impl Effects {
    pub const NEUTRAL: Effects = Effects { size: 1.0, flow: 1.0, opacity: 1.0, angle: 0.0, scatter: 0.0, mix: 0.0, hue: 0.0, sat: 0.0, light: 0.0 };
}

pub fn touches_colour(routes: &[DynRoute]) -> bool {
    routes.iter().any(|r| matches!(r.to, DynTarget::Mix | DynTarget::Hue | DynTarget::Saturation | DynTarget::Lightness))
}

/// Whether any route sends one of these sources to this target (the pen page then leaves that one to the brush).
pub fn drives_from(routes: &[DynRoute], to: DynTarget, from: &[DynSource]) -> bool {
    routes.iter().any(|r| r.to == to && from.contains(&r.from))
}

pub const SPEED_REF: f64 = 1.5;
/// How fast the hand is moving as 0 to 1 (0 still, towards 1 flying). `px_per_ms` is art pixels per millisecond.
pub fn speed_value(px_per_ms: f64) -> f64 {
    if px_per_ms <= 0.0 { 0.0 } else { 1.0 - libm::exp(-px_per_ms / SPEED_REF) }
}

/// How much of a fade is left after `travelled` pixels of line.
pub fn fade_value(travelled: f64, length: f64) -> f64 {
    clamp01(1.0 - travelled / length.max(1.0))
}

/// The heading as 0 to 1 round the compass.
pub fn heading_value(radians: f64) -> f64 {
    (((radians / (std::f64::consts::PI * 2.0)) % 1.0) + 1.0) % 1.0
}

fn source_value(s: DynSource, i: &Inputs, fade: f64, rng: &mut Rng) -> Option<f64> {
    match s {
        DynSource::Pressure => i.pressure.map(clamp01),
        DynSource::Tilt => i.tilt.map(clamp01),
        DynSource::Twist => i.twist.map(|t| clamp01(t / 360.0)),
        DynSource::Speed => i.speed.map(clamp01),
        DynSource::Direction => i.heading.map(heading_value),
        DynSource::Fade => Some(fade_value(i.travelled.unwrap_or(0.0), fade)),
        DynSource::Random => Some(rng.next()),
    }
}

/// What all the routes do together at one dab (`effectsOf`). A "random" source asks the stroke's generator for a number each time.
pub fn effects_of(routes: &[DynRoute], i: &Inputs, fade: f64, rng: &mut Rng) -> Effects {
    let mut out = Effects::NEUTRAL;
    for r in routes {
        let Some(mut v) = source_value(r.from, i, fade, rng) else { continue };
        if let Some(c) = &r.curve {
            v = c.shape(v);
        }
        if r.invert {
            v = 1.0 - v;
        }
        let a = r.amount;
        let push = if r.power != 1.0 { libm::pow(1.0 - a * (1.0 - v), r.power) } else { 1.0 - a * (1.0 - v) };
        match r.to {
            DynTarget::Size => out.size *= 1.0 - a * (1.0 - v),
            DynTarget::Flow => out.flow *= push,
            DynTarget::Opacity => out.opacity *= push,
            DynTarget::Angle => out.angle += a * v * std::f64::consts::PI * 2.0,
            DynTarget::Scatter => out.scatter += a * v,
            DynTarget::Mix => out.mix = clamp01(out.mix + a * v),
            DynTarget::Hue => out.hue += a * (2.0 * v - 1.0) * 180.0,
            DynTarget::Saturation => out.sat += a * (2.0 * v - 1.0),
            DynTarget::Lightness => out.light += a * (2.0 * v - 1.0) * 0.5,
        }
    }
    out
}

/// Two senses of the same pen, blended `k` of the way from `a` to `b` (a source one of them lacks stays missing).
pub fn lerp_inputs(a: &Inputs, b: &Inputs, k: f64) -> Inputs {
    let mix = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => Some(x + (y - x) * k),
        (_, y) => y,
    };
    Inputs { pressure: mix(a.pressure, b.pressure), tilt: mix(a.tilt, b.tilt), twist: mix(a.twist, b.twist), speed: mix(a.speed, b.speed), heading: None, travelled: None }
}
