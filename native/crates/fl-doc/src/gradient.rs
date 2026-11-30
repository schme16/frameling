//! The pure parts of the gradient code a shape tween and a moved shape need (`src/core/gradient.ts`): stops in order, the
//! colour part way along them, and a part way blend of two gradients. Painting a gradient is the renderer's.

use serde_json::Value;

use fl_geom::js::{max, min, round};

use crate::jv::{self, f, list, num, obj, s};

/// `clamp01` as the gradient code spells it (a NaN stays NaN).
fn clamp01(v: f64) -> f64 {
    if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
}

fn is_hex(t: &str, lens: &[usize]) -> bool {
    lens.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The colour as red, green, blue and alpha (0 to 255), or opaque black when it is not a hex colour.
pub fn rgba(c: &str) -> [f64; 4] {
    let mut t = c.trim().strip_prefix('#').unwrap_or(c.trim()).to_string();
    if is_hex(&t, &[3, 4]) {
        t = t.chars().flat_map(|x| [x, x]).collect();
    }
    if !is_hex(&t, &[6, 8]) {
        return [0.0, 0.0, 0.0, 255.0];
    }
    let n = |i: usize| i64::from_str_radix(&t[i..i + 2], 16).unwrap_or(0) as f64;
    [n(0), n(2), n(4), if t.len() == 8 { n(6) } else { 255.0 }]
}

/// `h2`: two hex digits of a number, held to 0..255.
pub fn h2(n: f64) -> String {
    format!("{:02x}", max(0.0, min(255.0, round(n))) as u32)
}

/// A gradient stop.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub at: f64,
    pub color: String,
}

/// `sortedStops`: stops in order, each clamped to 0..1. At least one.
pub fn sorted_stops(stops: &[Value]) -> Vec<Stop> {
    let mut s_: Vec<Stop> = stops.iter().map(|x| Stop { at: clamp01(f(x, "at")), color: s(x, "color").unwrap_or("").to_string() }).collect();
    s_.sort_by(|a, b| (a.at - b.at).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    if s_.is_empty() { vec![Stop { at: 0.0, color: "#000000".into() }] } else { s_ }
}

/// `colorAt`: the colour part way along a gradient's stops (t from 0 to 1).
pub fn color_at(stops: &[Stop], t: f64) -> String {
    let sorted = {
        let mut v: Vec<Stop> = stops.iter().map(|x| Stop { at: clamp01(x.at), color: x.color.clone() }).collect();
        v.sort_by(|a, b| (a.at - b.at).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
        if v.is_empty() { vec![Stop { at: 0.0, color: "#000000".into() }] } else { v }
    };
    if t <= sorted[0].at {
        return sorted[0].color.clone();
    }
    let last = sorted.last().unwrap();
    if t >= last.at {
        return last.color.clone();
    }
    for i in 1..sorted.len() {
        if t <= sorted[i].at {
            let a = &sorted[i - 1];
            let b = &sorted[i];
            let k = if b.at - a.at > 1e-9 { (t - a.at) / (b.at - a.at) } else { 0.0 };
            let ca = rgba(&a.color);
            let cb = rgba(&b.color);
            let m: Vec<f64> = (0..4).map(|j| ca[j] + (cb[j] - ca[j]) * k).collect();
            return format!("#{}{}{}{}", h2(m[0]), h2(m[1]), h2(m[2]), if m[3] < 254.5 { h2(m[3]) } else { String::new() });
        }
    }
    last.color.clone()
}

/// `blendGradient`: part way between two gradients (a shape tween). Matching ones (same kind and number of stops) blend
/// smoothly; otherwise the nearer key's gradient is used. A missing one is a plain colour: None once past halfway.
pub fn blend_gradient(a: Option<&Value>, b: Option<&Value>, t: f64) -> Option<Value> {
    let a = a.filter(|g| jv::truthy(Some(g)));
    let b = b.filter(|g| jv::truthy(Some(g)));
    let (Some(a), Some(b)) = (a, b) else { return if t < 0.5 { a.cloned() } else { b.cloned() } };
    let sa = sorted_stops(list(a, "stops"));
    let sb = sorted_stops(list(b, "stops"));
    if a.get("kind") != b.get("kind") || sa.len() != sb.len() {
        return Some(if t < 0.5 { a.clone() } else { b.clone() });
    }
    let l = |x: f64, y: f64| x + (y - x) * t;
    let stops: Vec<Value> = sa
        .iter()
        .enumerate()
        .map(|(i, st)| {
            obj(vec![
                ("at", num(l(st.at, sb[i].at))),
                ("color", Value::String(color_at(&[Stop { at: 0.0, color: st.color.clone() }, Stop { at: 1.0, color: sb[i].color.clone() }], t))),
            ])
        })
        .collect();
    let (af, bf, at_, bt) = (&a["from"], &b["from"], &a["to"], &b["to"]);
    Some(obj(vec![
        ("kind", a.get("kind").cloned().unwrap_or(Value::Null)),
        ("stops", Value::Array(stops)),
        ("from", jv::xy(l(f(af, "x"), f(bf, "x")), l(f(af, "y"), f(bf, "y")))),
        ("to", jv::xy(l(f(at_, "x"), f(bt, "x")), l(f(at_, "y"), f(bt, "y")))),
    ]))
}
