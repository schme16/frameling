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

// ---------------------------------------------------------------- what the colour boxes hold

/// `GradientStyle`: the colours and the direction a colour box holds, but no position (that comes from the shape).
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// `linear`, `radial`, `angular` or `diamond`.
    pub kind: String,
    pub stops: Vec<Stop>,
    /// Degrees, 0 = left to right, 90 = top to bottom. For angular, the direction the sweep starts in.
    pub angle: f64,
}

impl Style {
    /// A style from its saved form, or None when it isn't one (a kind we don't know, fewer than two stops, a stop that isn't right).
    pub fn from_json(v: &Value) -> Option<Style> {
        let kind = s(v, "kind").filter(|k| matches!(*k, "linear" | "radial" | "angular" | "diamond"))?;
        let stops = v.get("stops").and_then(Value::as_array).filter(|a| a.len() >= 2)?;
        if !stops.iter().all(|x| x.get("at").is_some_and(Value::is_number) && x.get("color").is_some_and(Value::is_string)) {
            return None;
        }
        let angle = v.get("angle").and_then(Value::as_f64).filter(|a| a.is_finite()).unwrap_or(0.0);
        Some(Style { kind: kind.to_string(), stops: sorted_stops(stops), angle })
    }

    pub fn to_json(&self) -> Value {
        obj(vec![("kind", Value::String(self.kind.clone())), ("stops", stops_json(&self.stops)), ("angle", num(self.angle))])
    }

    /// `firstColor`: the colour the box's plain colour follows.
    pub fn first_color(&self) -> String {
        first_color(&self.stops)
    }
}

pub fn stops_json(stops: &[Stop]) -> Value {
    Value::Array(stops.iter().map(|x| obj(vec![("at", num(x.at)), ("color", Value::String(x.color.clone()))])).collect())
}

/// `firstColor`: the colour of the first stop in order.
pub fn first_color(stops: &[Stop]) -> String {
    let mut v: Vec<Stop> = stops.to_vec();
    v.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    v.first().map_or("#000000".to_string(), |x| x.color.clone())
}

/// `placeGradient`: lays a style over a box (x0, y0, x1, y1). Linear runs edge to edge through the middle at the style's angle, radial
/// starts in the middle and reaches the furthest corner's side, and an angular or diamond one starts in the middle too.
pub fn place_gradient(style: &Style, b: (f64, f64, f64, f64)) -> Value {
    let (cx, cy) = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
    let a = style.angle * std::f64::consts::PI / 180.0;
    let (dx, dy) = (fl_geom::jsmath::cos(a), fl_geom::jsmath::sin(a));
    let (hw, hh) = ((b.2 - b.0) / 2.0, (b.3 - b.1) / 2.0);
    let stops: Vec<Stop> = {
        let mut v = style.stops.clone();
        v.iter_mut().for_each(|x| x.at = clamp01(x.at));
        v.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    if matches!(style.kind.as_str(), "radial" | "angular" | "diamond") {
        let r = max(max(hw, hh), 0.5);
        return obj(vec![("kind", Value::String(style.kind.clone())), ("stops", stops_json(&stops)), ("from", jv::xy(cx, cy)), ("to", jv::xy(cx + dx * r, cy + dy * r))]);
    }
    // Half the box's extent along the direction, so the first and last colours land exactly on the edges.
    let reach = max(0.5, dx.abs() * hw + dy.abs() * hh);
    obj(vec![("kind", "linear".into()), ("stops", stops_json(&stops)), ("from", jv::xy(cx - dx * reach, cy - dy * reach)), ("to", jv::xy(cx + dx * reach, cy + dy * reach))])
}

/// `styleOf`: the style (no position) of a placed gradient.
pub fn style_of(g: &Value) -> Style {
    let (fr, to) = (&g["from"], &g["to"]);
    let angle = round(fl_geom::jsmath::atan2(f(to, "y") - f(fr, "y"), f(to, "x") - f(fr, "x")) * 180.0 / std::f64::consts::PI);
    Style { kind: s(g, "kind").unwrap_or("linear").to_string(), stops: sorted_stops(list(g, "stops")), angle }
}

/// `stopsKey`: the colours and kind of a gradient, in a stable string. Where the ends sit is left out: it belongs to each shape.
pub fn stops_key(g: &Value) -> String {
    let parts: Vec<String> = sorted_stops(list(g, "stops")).iter().map(|x| format!("{}={}", fl_geom::js::num_to_string(round(x.at * 1000.0) / 1000.0), x.color.to_lowercase())).collect();
    format!("{}:{}", s(g, "kind").unwrap_or(""), parts.join(","))
}

/// What a set of shapes holds for one side (fill or stroke): nothing to edit, plain colours, one shared gradient, or a mix.
#[derive(Debug, Clone, PartialEq)]
pub enum SharedPaint {
    None,
    Plain,
    Same(Style),
    Differ(usize),
}

/// `sharedPaint`: `list` has one entry per shape that can have that paint (a gradient, or None for a plain colour). Shapes with the same
/// colours count as one gradient, wherever their ends sit.
pub fn shared_paint(list_: &[Option<&Value>]) -> SharedPaint {
    if list_.is_empty() {
        return SharedPaint::None;
    }
    let Some(first) = list_.iter().find_map(|g| g.filter(|g| jv::truthy(Some(g)))) else { return SharedPaint::Plain };
    let key = stops_key(first);
    if list_.iter().all(|g| g.filter(|g| jv::truthy(Some(g))).is_some_and(|g| stops_key(g) == key)) {
        return SharedPaint::Same(style_of(first));
    }
    SharedPaint::Differ(list_.len())
}

/// What a set of shapes holds for one side when it is a plain colour: nothing, one shared colour, or a mix.
#[derive(Debug, Clone, PartialEq)]
pub enum SharedColour {
    None,
    Same(String),
    Differ(usize),
}

/// `sharedColour`: the same colour in any letter case counts as the same.
pub fn shared_colour(list_: &[String]) -> SharedColour {
    let Some(first) = list_.first() else { return SharedColour::None };
    let key = first.to_lowercase();
    if list_.iter().all(|c| c.to_lowercase() == key) {
        return SharedColour::Same(first.clone());
    }
    SharedColour::Differ(list_.len())
}

/// `starterStops`: two stops, the other colour to the base one, as a first gradient to start from.
pub fn starter_stops(base: &str, other: &str) -> Vec<Stop> {
    vec![Stop { at: 0.0, color: other.to_string() }, Stop { at: 1.0, color: base.to_string() }]
}

/// A lighter version of a colour, for the second colour of a new gradient (65 percent of the way to white).
pub fn lighter(c: &str) -> String {
    let base: String = c.chars().take(7).collect();
    color_at(&[Stop { at: 0.0, color: base }, Stop { at: 1.0, color: "#ffffff".into() }], 0.65)
}

/// A new two-colour style that starts from one plain colour. An angular one comes back to its first colour, so the sweep has no seam.
pub fn new_style(kind: &str, plain: &str) -> Style {
    let (p, l) = (plain.to_string(), lighter(plain));
    let stops = match kind {
        "angular" => vec![Stop { at: 0.0, color: p.clone() }, Stop { at: 0.5, color: l }, Stop { at: 1.0, color: p }],
        "radial" | "diamond" => vec![Stop { at: 0.0, color: l }, Stop { at: 1.0, color: p }],
        _ => vec![Stop { at: 0.0, color: p }, Stop { at: 1.0, color: l }],
    };
    Style { kind: kind.to_string(), stops, angle: 0.0 }
}
