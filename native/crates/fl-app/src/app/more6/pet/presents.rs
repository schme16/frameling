//! The ways Quill makes a present. The first is the crayon copy (`crayon.rs`); as you two get to know each other he learns four more. Each
//! is arithmetic over the shapes you already drew, seeded, so the same drawing and the same seed always give the same present and a present
//! can be kept as a recipe:
//!
//! - **rainbow** (Friends): every shape picks up one of the pencil colours he has tasted, in order, so the drawing comes out in his colours.
//! - **stamp** (Good friends): one ink, a light wobble and a tiny tilt, pressed on cream paper like a rubber stamp.
//! - **sticker** (Best friends): a thick white die-cut edge round the lot, with a soft shadow just off to one side.
//! - **postcard** (Inseparable): the drawing shrunk into a postcard with a border and a tiny stamp the colour of the sky that day.
//!
//! A kind he doesn't know (a present from a newer Frameling) reads as a crayon one, so nothing ever fails to open.

use fl_doc::doc::{new_vector_layer, uid};
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::new_doc::{new_doc, NewDoc};
use fl_format::load::js::n as nv;
use serde_json::{json, Map, Value};

use super::crayon::{crayon_doc, crayon_shapes, rng, scale_for, CrayonFeel, CRAYON};
use super::model::{stage_of, PetState};
use super::sky;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Crayon,
    Rainbow,
    Stamp,
    Sticker,
    Postcard,
}

pub const STYLES: [Style; 5] = [Style::Crayon, Style::Rainbow, Style::Stamp, Style::Sticker, Style::Postcard];

impl Style {
    pub fn id(self) -> &'static str {
        match self {
            Style::Crayon => "crayon",
            Style::Rainbow => "rainbow",
            Style::Stamp => "stamp",
            Style::Sticker => "sticker",
            Style::Postcard => "postcard",
        }
    }

    /// What a kind in a saved file means. One he doesn't know is a crayon copy.
    pub fn from_kind(kind: &str) -> Style {
        STYLES.into_iter().find(|s| s.id() == kind).unwrap_or(Style::Crayon)
    }

    /// The word for it in his things: "in crayon", "as a postcard".
    pub fn title(self, name: &str) -> String {
        match self {
            Style::Crayon => format!("{name} in crayon"),
            Style::Rainbow => format!("{name} in rainbow"),
            Style::Stamp => format!("{name} as a stamp"),
            Style::Sticker => format!("{name} as a sticker"),
            Style::Postcard => format!("{name} as a postcard"),
        }
    }

    /// How close you need to be before he can make this kind.
    pub fn closeness(self) -> f64 {
        match self {
            Style::Crayon => 0.0,
            Style::Rainbow => 30.0,
            Style::Stamp => 120.0,
            Style::Sticker => 350.0,
            Style::Postcard => 900.0,
        }
    }
}

/// The kinds he can make now: every one up to the step you have reached.
pub fn unlocked_styles(closeness: f64) -> Vec<Style> {
    let at = stage_of(closeness).at;
    STYLES.into_iter().filter(|s| s.closeness() <= at).collect()
}

/// Which kind he makes this time. One of the ones he knows, a little more likely to be the newest, and a little leaning to what he is
/// like: a painterly Quill to rainbows, a pixel one to stamps and stickers, a cosy one to postcards. `roll` is 0 up to 1.
pub fn pick_style(pet: &PetState, roll: f64) -> Style {
    let have = unlocked_styles(pet.closeness);
    let p = &pet.personality;
    let weights: Vec<f64> = have
        .iter()
        .map(|s| {
            let base = 1.0 + 0.25 * STYLES.iter().position(|x| x == s).unwrap_or(0) as f64;
            let lean = match s {
                Style::Rainbow => (-p.craft_style as f64).max(0.0) * 0.8,
                Style::Stamp | Style::Sticker => (p.craft_style as f64).max(0.0) * 0.8,
                Style::Postcard => (-p.energy_style as f64).max(0.0) * 0.8,
                Style::Crayon => 0.0,
            };
            base + lean
        })
        .collect();
    let total: f64 = weights.iter().sum();
    let mut at = if roll.is_finite() { roll.clamp(0.0, 1.0) } else { 0.0 } * total;
    for (s, w) in have.iter().zip(&weights) {
        if at < *w {
            return *s;
        }
        at -= w;
    }
    *have.last().unwrap_or(&Style::Crayon)
}

/// The colour of the sky outside his window at an hour, as `#rrggbb`: the middle of the glass, before any weather.
pub fn sky_hex(hour: f32) -> String {
    let (top, bottom) = sky::sky_palette(hour);
    let c = |i: usize| (((top[i] + bottom[i]) / 2.0).round().clamp(0.0, 255.0)) as u8;
    format!("#{:02x}{:02x}{:02x}", c(0), c(1), c(2))
}

// ---------------------------------------------------------------- small helpers

fn rgb_of(hex: &str) -> Option<(f64, f64, f64)> {
    let h = hex.trim_start_matches('#');
    let p = |i: usize, w: usize| u8::from_str_radix(h.get(i..i + w)?, 16).ok().map(|v| if w == 1 { v as f64 * 17.0 } else { v as f64 });
    match h.len() {
        3 => Some((p(0, 1)?, p(1, 1)?, p(2, 1)?)),
        6 | 8 => Some((p(0, 2)?, p(2, 2)?, p(4, 2)?)),
        _ => None,
    }
}

/// Where on the colour wheel a colour is, 0 to 360. Greys come out as 0.
fn hue_of(hex: &str) -> f64 {
    let Some((r, g, b)) = rgb_of(hex) else { return 0.0 };
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx - mn < 1.0 {
        return 0.0;
    }
    let d = mx - mn;
    let h = if mx == r { ((g - b) / d).rem_euclid(6.0) } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    h * 60.0
}

fn darken(hex: &str, k: f64) -> String {
    let (r, g, b) = rgb_of(hex).unwrap_or((40.0, 50.0, 100.0));
    format!("#{:02x}{:02x}{:02x}", (r * k) as u8, (g * k) as u8, (b * k) as u8)
}

fn num(v: &Value, k: &str, or: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(or)
}

fn point(x: f64, y: f64) -> Value {
    json!({"x": nv(x), "y": nv(y)})
}

fn path_shape(id: String, paths: Vec<Value>, fill: Option<&str>, stroke: Option<(&str, f64)>, opacity: f64) -> Value {
    json!({"id": id, "type": "path", "paths": paths, "fill": fill, "opacity": nv(opacity),
           "stroke": stroke.map(|(c, w)| json!({"color": c, "width": nv(w), "join": "round", "cap": "round"}))})
}

fn rect_sub(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
    json!({"points": [point(x0, y0), point(x1, y0), point(x1, y1), point(x0, y1)], "closed": true})
}

fn ring_sub(cx: f64, cy: f64, r: f64) -> Value {
    let pts: Vec<Value> = (0..28).map(|i| {
        let a = i as f64 / 28.0 * std::f64::consts::TAU;
        point(cx + a.cos() * r, cy + a.sin() * r)
    }).collect();
    json!({"points": pts, "closed": true})
}

/// Moves every point of the shapes he can hold a pen to (strokes, fills, paths) through `at`, and scales their line widths by `grow`.
/// Instances, text and particles can't be moved this way and come through untouched.
fn transform(shapes: &[Value], at: &dyn Fn(f64, f64) -> (f64, f64), grow: f64) -> Vec<Value> {
    let pt = |p: &Value| -> Value {
        let (x, y) = at(num(p, "x", 0.0), num(p, "y", 0.0));
        let mut o = Map::new();
        o.insert("x".into(), nv(x));
        o.insert("y".into(), nv(y));
        if let Some(q) = p.get("p") {
            o.insert("p".into(), q.clone());
        }
        for k in ["c1", "c2"] {
            if let Some(c) = p.get(k).filter(|c| c.is_object()) {
                let (cx, cy) = at(num(c, "x", 0.0), num(c, "y", 0.0));
                o.insert(k.into(), point(cx, cy));
            }
        }
        Value::Object(o)
    };
    let subpaths = |s: &Value| -> Value {
        Value::Array(list(s, "paths").iter().map(|sp| {
            let mut o = sp.as_object().cloned().unwrap_or_default();
            o.insert("points".into(), Value::Array(list(sp, "points").iter().map(pt).collect()));
            Value::Object(o)
        }).collect())
    };
    shapes
        .iter()
        .map(|s| {
            let mut o = s.as_object().cloned().unwrap_or_default();
            match s_or_empty(s, "type") {
                "stroke" => {
                    o.insert("points".into(), Value::Array(list(s, "points").iter().map(pt).collect()));
                    if let Some(b) = s.get("brush").and_then(Value::as_object) {
                        let mut b = b.clone();
                        b.insert("size".into(), nv((num(&Value::Object(b.clone()), "size", 1.0) * grow).max(0.3)));
                        o.insert("brush".into(), Value::Object(b));
                    }
                }
                "fill" => {
                    o.insert("paths".into(), subpaths(s));
                }
                "path" => {
                    o.insert("paths".into(), subpaths(s));
                    if let Some(st) = s.get("stroke").and_then(Value::as_object) {
                        let mut st = st.clone();
                        st.insert("width".into(), nv((num(&Value::Object(st.clone()), "width", 1.0) * grow).max(0.3)));
                        o.insert("stroke".into(), Value::Object(st));
                    }
                }
                _ => return s.clone(),
            }
            Value::Object(o)
        })
        .collect()
}

/// The same shapes with one function deciding each colour: `pick(index)` is the new colour for the shape at that place, or None to keep it.
fn recolour(shapes: &[Value], pick: &dyn Fn(usize) -> Option<String>) -> Vec<Value> {
    shapes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let Some(c) = pick(i) else { return s.clone() };
            let mut o = s.as_object().cloned().unwrap_or_default();
            match s_or_empty(s, "type") {
                "stroke" | "fill" => {
                    o.insert("color".into(), json!(c));
                    o.remove("gradient");
                }
                "path" => {
                    if !s.get("fill").is_none_or(Value::is_null) {
                        o.insert("fill".into(), json!(c));
                    }
                    if let Some(st) = s.get("stroke").and_then(Value::as_object) {
                        let mut st = st.clone();
                        st.insert("color".into(), json!(c));
                        o.insert("stroke".into(), Value::Object(st));
                    }
                    o.remove("fillGradient");
                    o.remove("strokeGradient");
                }
                _ => return s.clone(),
            }
            Value::Object(o)
        })
        .collect()
}

fn is_vector(s: &Value) -> bool {
    matches!(s_or_empty(s, "type"), "stroke" | "fill" | "path")
}

/// A document of one frame with one layer of shapes, ready to open and carry on in.
fn one_layer_doc(src: &Value, name: &str, layer: &str, shapes: Vec<Value>, background: Option<&str>) -> Value {
    let bg = match background {
        Some(c) => Some(Some(c.to_string())),
        None => match src.get("background") {
            Some(Value::String(s)) => Some(Some(s.clone())),
            _ => Some(None),
        },
    };
    let mut doc = new_doc(&NewDoc { name: Some(name.into()), width: Some(f(src, "width")), height: Some(f(src, "height")), length: Some(1.0), background: bg, ..Default::default() });
    let mut l = new_vector_layer(layer);
    let drawing_id = uid("v");
    let drawing = json!({"id": drawing_id, "kind": "vector", "shapes": shapes});
    l["cels"] = json!([{"id": uid("c"), "start": 0, "length": 1, "drawingId": drawing_id}]);
    doc["drawings"] = json!({ drawing_id.clone(): drawing });
    doc["layers"] = json!([l]);
    doc
}

fn shapes_of(src: &Value) -> &[Value] {
    list(src, "shapes")
}

// ---------------------------------------------------------------- rainbow

/// The pencil colours he has, sorted round the colour wheel so one shape melts into the next. A handful of defaults when he has none.
pub fn rainbow_palette(colours: &[String]) -> Vec<String> {
    let mut have: Vec<String> = colours.iter().rev().take(6).filter(|c| rgb_of(c).is_some()).map(|c| c.to_lowercase()).collect();
    have.dedup();
    if have.len() < 2 {
        return ["#e5484d", "#f5a524", "#f2d03b", "#22a559", "#3b82f6", "#8b5cf6"].iter().map(|s| s.to_string()).collect();
    }
    have.sort_by(|a, b| hue_of(a).total_cmp(&hue_of(b)));
    have
}

pub fn rainbow_shapes(shapes: &[Value], seed: u32, scale: f64, colours: &[String]) -> Vec<Value> {
    let palette = rainbow_palette(colours);
    let turn = (seed as usize) % palette.len();
    let hand = crayon_shapes(shapes, seed, scale, &CrayonFeel { wobble: 2.4, off_register: 2.0, uneven: 0.25, ..CRAYON });
    let vector = shapes.iter().filter(|s| is_vector(s)).count().max(1);
    // The colours run through the drawing in the order it was drawn, so it reads as a sweep and not a scatter.
    let mut seen = 0usize;
    let order: Vec<Option<usize>> = shapes.iter().map(|s| if is_vector(s) { seen += 1; Some(seen - 1) } else { None }).collect();
    recolour(&hand, &|i| order[i].map(|k| palette[(k * palette.len() / vector + k + turn) % palette.len()].clone()))
}

pub fn rainbow_doc(src: &Value, name: &str, seed: u32, colours: &[String]) -> Value {
    one_layer_doc(src, name, "Quill\u{2019}s rainbow", rainbow_shapes(shapes_of(src), seed, scale_for(src), colours), None)
}

// ---------------------------------------------------------------- stamp

/// The cream paper a stamp is pressed on.
pub const CREAM: &str = "#f6efd9";

/// How far a stamp is turned, in degrees: never more than three either way.
pub fn stamp_tilt(seed: u32) -> f64 {
    (rng(seed ^ 0x57a3_9c01)() * 2.0 - 1.0) * 3.0
}

/// The one ink: the deepest of the colours he has tasted, darkened, or a deep blue when he has none.
pub fn stamp_ink(colours: &[String]) -> String {
    let deepest = colours.iter().filter_map(|c| rgb_of(c).map(|(r, g, b)| (c, r * 0.3 + g * 0.59 + b * 0.11))).min_by(|a, b| a.1.total_cmp(&b.1));
    match deepest {
        Some((c, _)) => darken(c, 0.55),
        None => "#27346b".to_string(),
    }
}

pub fn stamp_shapes(shapes: &[Value], seed: u32, scale: f64, colours: &[String], w: f64, h: f64) -> Vec<Value> {
    let ink = stamp_ink(colours);
    let a = stamp_tilt(seed).to_radians();
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (s, c) = (a.sin(), a.cos());
    let turn = move |x: f64, y: f64| (cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c);
    let hand = crayon_shapes(shapes, seed, scale, &CrayonFeel { wobble: 1.3, grain: 0.5, off_register: 0.0, uneven: 0.12 });
    let mut out = recolour(&hand, &|i| is_vector(&shapes[i]).then(|| ink.clone()));
    out = transform(&out, &turn, 1.0);
    // The frame of the stamp, turned with it.
    let m = w.min(h) * 0.035;
    let frame = path_shape(format!("stamp-{seed:x}-frame"), vec![rect_sub(m, m, w - m, h - m)], None, Some((&ink, (w.min(h) * 0.012).max(1.5))), 0.9);
    let mut frame_t = transform(&[frame], &turn, 1.0);
    out.append(&mut frame_t);
    out
}

pub fn stamp_doc(src: &Value, name: &str, seed: u32, colours: &[String]) -> Value {
    let (w, h) = (f(src, "width"), f(src, "height"));
    one_layer_doc(src, name, "Quill\u{2019}s stamp", stamp_shapes(shapes_of(src), seed, scale_for(src), colours, w, h), Some(CREAM))
}

// ---------------------------------------------------------------- sticker

/// How far the white edge stands out from the drawing, in pixels at the size it was made.
pub const STICKER_EDGE: f64 = 10.0;

pub fn sticker_shapes(shapes: &[Value], seed: u32, k: f64) -> Vec<Value> {
    let edge = STICKER_EDGE * k;
    // One copy of everything he can hold a pen to, thickened into a white backing: a stroke gets fatter, a filled area gets a thick white
    // outline round it.
    let backing = |colour: &str, opacity: f64, tag: &str, dx: f64, dy: f64| -> Vec<Value> {
        let mut out = Vec::new();
        for (i, s) in shapes.iter().enumerate() {
            let id = format!("sticker-{seed:x}-{tag}{i}");
            let moved = transform(std::slice::from_ref(s), &|x, y| (x + dx, y + dy), 1.0);
            let s = &moved[0];
            match s_or_empty(s, "type") {
                "stroke" => {
                    let mut o = s.as_object().cloned().unwrap_or_default();
                    let mut b = s.get("brush").and_then(Value::as_object).cloned().unwrap_or_default();
                    let size = num(&Value::Object(b.clone()), "size", 1.0) + 2.0 * edge;
                    b.insert("size".into(), nv(size));
                    b.insert("thinning".into(), nv(0.0));
                    b.insert("taperStart".into(), nv(0.0));
                    b.insert("taperEnd".into(), nv(0.0));
                    b.insert("capStart".into(), json!(true));
                    b.insert("capEnd".into(), json!(true));
                    o.insert("brush".into(), Value::Object(b));
                    o.insert("color".into(), json!(colour));
                    o.insert("opacity".into(), nv(opacity));
                    o.insert("id".into(), json!(id));
                    o.remove("realPressure");
                    o.remove("effects");
                    o.remove("trim");
                    out.push(Value::Object(o));
                }
                "fill" | "path" => {
                    let width = if s_or_empty(s, "type") == "path" { num(s.get("stroke").unwrap_or(&Value::Null), "width", 0.0) } else { 0.0 };
                    out.push(path_shape(id, list_of(s), Some(colour), Some((colour, width + 2.0 * edge)), opacity));
                }
                _ => {}
            }
        }
        out
    };
    let mut out = backing("#1f2433", 0.2, "shadow", edge * 0.35, edge * 0.55);
    out.extend(backing("#ffffff", 1.0, "edge", 0.0, 0.0));
    out.extend(shapes.iter().cloned());
    out
}

fn list_of(s: &Value) -> Vec<Value> {
    list(s, "paths").to_vec()
}

pub fn sticker_doc(src: &Value, name: &str, seed: u32) -> Value {
    one_layer_doc(src, name, "Quill\u{2019}s sticker", sticker_shapes(shapes_of(src), seed, scale_for(src)), Some("#e6e2ee"))
}

// ---------------------------------------------------------------- postcard

pub const POSTCARD_PAPER: &str = "#f8f1dd";

/// How much of the card the drawing takes.
pub const POSTCARD_FIT: f64 = 0.76;

pub fn postcard_shapes(shapes: &[Value], seed: u32, w: f64, h: f64, sky: &str) -> Vec<Value> {
    let (cx, cy) = (w / 2.0, h / 2.0 + h * 0.02);
    let fit = POSTCARD_FIT;
    let mut out = transform(shapes, &|x, y| (cx + (x - w / 2.0) * fit, cy + (y - h / 2.0) * fit), fit);
    let m = w.min(h) * 0.04;
    let line = (w.min(h) * 0.006).max(1.0);
    let red = "#c8514a";
    let blue = "#3f6fb5";
    // The airmail edge: dashes of red and blue, one laid over the other.
    let mut card = vec![
        path_shape(format!("card-{seed:x}-red"), vec![rect_sub(m, m, w - m, h - m)], None, Some((red, line * 5.0)), 1.0),
        path_shape(format!("card-{seed:x}-paper"), vec![rect_sub(m * 1.9, m * 1.9, w - m * 1.9, h - m * 1.9)], Some(POSTCARD_PAPER), None, 1.0),
    ];
    if let Some(st) = card[0].get_mut("stroke").and_then(Value::as_object_mut) {
        st.insert("dash".into(), json!([2.0, 2.0]));
    }
    let mut blue_dash = path_shape(format!("card-{seed:x}-blue"), vec![rect_sub(m, m, w - m, h - m)], None, Some((blue, line * 5.0)), 1.0);
    if let Some(st) = blue_dash.get_mut("stroke").and_then(Value::as_object_mut) {
        st.insert("dash".into(), json!([2.0, 2.0]));
        st.insert("dashOffset".into(), nv(2.0));
    }
    card.push(blue_dash);
    // The paper goes over the dashes' inner half so only the edge shows; the drawing goes on top of the paper.
    let mut all = vec![card[0].clone(), card[2].clone(), card[1].clone()];
    all.append(&mut out);
    // The stamp, top right: a little sky-coloured square with a white edge, a hill, and a postmark ringed beside it.
    let sz = w.min(h) * 0.2;
    let (sx1, sy0) = (w - m * 2.6, m * 2.6);
    let (sx0, sy1) = (sx1 - sz, sy0 + sz * 1.15);
    let hill = darken(sky, 0.62);
    all.push(path_shape(format!("card-{seed:x}-stamp"), vec![rect_sub(sx0, sy0, sx1, sy1)], Some("#ffffff"), Some((sky, line * 2.0)), 1.0));
    all.push(path_shape(format!("card-{seed:x}-sky"), vec![rect_sub(sx0 + sz * 0.07, sy0 + sz * 0.07, sx1 - sz * 0.07, sy1 - sz * 0.07)], Some(sky), None, 1.0));
    all.push(path_shape(
        format!("card-{seed:x}-hill"),
        vec![json!({"points": [point(sx0 + sz * 0.07, sy1 - sz * 0.07), point(sx0 + sz * 0.4, sy1 - sz * 0.38), point(sx0 + sz * 0.62, sy1 - sz * 0.22), point(sx0 + sz * 0.8, sy1 - sz * 0.4), point(sx1 - sz * 0.07, sy1 - sz * 0.07)], "closed": true})],
        Some(&hill),
        None,
        0.9,
    ));
    all.push(path_shape(format!("card-{seed:x}-mark"), vec![ring_sub(sx0 - sz * 0.35, sy0 + sz * 0.6, sz * 0.38)], None, Some(("#5b4a3a", line * 1.4)), 0.45));
    all
}

pub fn postcard_doc(src: &Value, name: &str, seed: u32, sky: &str) -> Value {
    let sky = if rgb_of(sky).is_some() { sky.to_string() } else { sky_hex(15.0) };
    one_layer_doc(src, name, "Quill\u{2019}s postcard", postcard_shapes(shapes_of(src), seed, f(src, "width"), f(src, "height"), &sky), Some(POSTCARD_PAPER))
}

// ---------------------------------------------------------------- all of them

/// The document of a present of this kind, rebuilt from its recipe so it is always the same present. `colours` and `sky` are what he had
/// when he made it.
pub fn doc_for(kind: &str, src: &Value, name: &str, seed: u32, colours: &[String], sky: Option<&str>) -> Value {
    match Style::from_kind(kind) {
        Style::Crayon => crayon_doc(src, name, seed),
        Style::Rainbow => rainbow_doc(src, name, seed, colours),
        Style::Stamp => stamp_doc(src, name, seed, colours),
        Style::Sticker => sticker_doc(src, name, seed),
        Style::Postcard => postcard_doc(src, name, seed, sky.unwrap_or("")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke() -> Value {
        json!({"id": "s1", "type": "stroke", "points": (0..14).map(|i| json!({"x": 30 + i * 12, "y": 70 + (i % 3) * 9, "p": 0.6})).collect::<Vec<_>>(),
               "brush": {"size": 8, "thinning": 0.3, "smoothing": 0.3, "streamline": 0.5, "taperStart": 4, "taperEnd": 4, "capStart": true, "capEnd": true}, "color": "#204060", "opacity": 1})
    }

    fn fill() -> Value {
        json!({"id": "f1", "type": "fill", "paths": [{"points": [{"x": 40, "y": 20}, {"x": 120, "y": 20, "c1": {"x": 60, "y": 10}, "c2": {"x": 100, "y": 10}}, {"x": 120, "y": 60}], "closed": true}], "color": "#c0d080", "opacity": 1})
    }

    fn pathy() -> Value {
        json!({"id": "p1", "type": "path", "paths": [{"points": [{"x": 20, "y": 110}, {"x": 140, "y": 110}], "closed": false}], "fill": null, "stroke": {"color": "#aa3355", "width": 4, "join": "round", "cap": "round"}, "opacity": 1})
    }

    fn text() -> Value {
        json!({"id": "t1", "type": "text", "text": "hello", "font": "Nunito", "size": 20, "weight": 400, "color": "#000000", "align": "left"})
    }

    fn src() -> Value {
        json!({"width": 240, "height": 160, "background": "#ffffff", "shapes": [stroke(), fill(), pathy(), text()]})
    }

    const COLOURS: [&str; 4] = ["#e5484d", "#3b82f6", "#22a559", "#f5a524"];

    fn colours() -> Vec<String> {
        COLOURS.iter().map(|s| s.to_string()).collect()
    }

    fn doc_of(kind: &str, seed: u32) -> Value {
        doc_for(kind, &src(), "Sunset", seed, &colours(), Some("#78a8e6"))
    }

    fn shapes_in(doc: &Value) -> Vec<Value> {
        doc["drawings"].as_object().unwrap().values().next().unwrap()["shapes"].as_array().unwrap().clone()
    }

    /// A document that can be opened: it has a size, one layer whose frame points at a drawing that is there, and every shape has a type and
    /// an id that no other shape in its drawing has.
    fn check_valid(doc: &Value) {
        assert!(f(doc, "width") > 0.0 && f(doc, "height") > 0.0 && f(doc, "length") >= 1.0);
        let layers = list(doc, "layers");
        assert_eq!(layers.len(), 1);
        let did = s_or_empty(&list(&layers[0], "cels")[0], "drawingId");
        let d = &doc["drawings"][did];
        assert_eq!(s_or_empty(d, "kind"), "vector");
        let mut ids = std::collections::HashSet::new();
        for s in list(d, "shapes") {
            assert!(matches!(s_or_empty(s, "type"), "stroke" | "fill" | "path" | "text" | "instance" | "particles"), "{s}");
            assert!(ids.insert(s_or_empty(s, "id").to_string()), "a shape id is used twice: {}", s_or_empty(s, "id"));
            // Every number is a real number.
            let text = s.to_string();
            assert!(!text.contains("null,\"y\"") && !text.contains("NaN"), "{text}");
        }
        // And it draws something.
        let png = crate::app::files::saver::preview_png(doc, &fl_format::load::Blobs::default(), 0.0, &[96.0], 60_000).expect("a picture");
        assert!(png.len() > 100);
    }

    #[test]
    fn all_five_open_as_drawings_and_draw_something() {
        for s in STYLES {
            let doc = doc_of(s.id(), 11);
            check_valid(&doc);
            assert_eq!(f(&doc, "width"), 240.0);
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_present_and_another_seed_a_different_one() {
        for s in [Style::Rainbow, Style::Stamp, Style::Sticker, Style::Postcard, Style::Crayon] {
            let (a, b) = (shapes_in(&doc_of(s.id(), 5)), shapes_in(&doc_of(s.id(), 5)));
            assert_eq!(a, b, "{}", s.id());
        }
        // Where a seed has any say (a hand, a tilt, a start colour), another seed changes the result.
        for s in [Style::Rainbow, Style::Stamp, Style::Crayon] {
            assert_ne!(shapes_in(&doc_of(s.id(), 5)), shapes_in(&doc_of(s.id(), 6)), "{}", s.id());
        }
    }

    #[test]
    fn what_he_cannot_hold_a_pen_to_comes_through_untouched_in_every_style() {
        for s in STYLES {
            let shapes = shapes_in(&doc_of(s.id(), 3));
            assert!(shapes.contains(&text()), "{} keeps the words", s.id());
        }
    }

    #[test]
    fn a_kind_he_does_not_know_is_a_crayon_present() {
        assert_eq!(Style::from_kind("hologram"), Style::Crayon);
        assert_eq!(Style::from_kind(""), Style::Crayon);
        for s in STYLES {
            assert_eq!(Style::from_kind(s.id()), s);
        }
        assert_eq!(shapes_in(&doc_of("hologram", 4)), shapes_in(&doc_of("crayon", 4)));
    }

    #[test]
    fn the_rainbow_wears_only_his_colours_in_order() {
        let shapes = rainbow_shapes(&[stroke(), fill(), pathy(), text()], 2, 1.0, &colours());
        let want = rainbow_palette(&colours());
        assert_eq!(want.len(), 4);
        let used: Vec<String> = vec![s_or_empty(&shapes[0], "color").to_string(), s_or_empty(&shapes[1], "color").to_string(), s_or_empty(&shapes[2]["stroke"], "color").to_string()];
        for u in &used {
            assert!(want.contains(u), "{u}");
        }
        assert_ne!(used[0], used[1]);
        assert_eq!(shapes[3], text());
        // With none tasted yet there are still colours to wear.
        assert!(rainbow_palette(&[]).len() >= 5);
        // The palette goes round the wheel.
        let hues: Vec<f64> = want.iter().map(|c| hue_of(c)).collect();
        assert!(hues.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn the_stamp_is_one_ink_on_cream_and_tilts_a_few_degrees_at_most() {
        let ink = stamp_ink(&colours());
        let doc = doc_of("stamp", 9);
        assert_eq!(doc["background"], json!(CREAM));
        for s in shapes_in(&doc).iter().filter(|s| is_vector(s)) {
            let c = match s_or_empty(s, "type") {
                "path" => s["stroke"]["color"].as_str().unwrap_or("").to_string(),
                _ => s_or_empty(s, "color").to_string(),
            };
            assert_eq!(c, ink);
        }
        for seed in 0..400u32 {
            assert!(stamp_tilt(seed).abs() <= 3.0);
        }
        assert!((0..400u32).any(|s| stamp_tilt(s) > 2.0) && (0..400u32).any(|s| stamp_tilt(s) < -2.0), "it uses the whole range");
        assert_eq!(stamp_ink(&[]), "#27346b");
    }

    #[test]
    fn the_sticker_has_a_white_edge_ten_pixels_out_and_a_shadow_under_it() {
        let shapes = sticker_shapes(&[stroke(), fill()], 1, 1.0);
        // Shadow copies, white copies, then the drawing itself, last and on top.
        assert_eq!(shapes.len(), 6);
        assert_eq!(shapes[4], stroke());
        assert_eq!(shapes[5], fill());
        let edge = &shapes[2];
        assert_eq!(s_or_empty(edge, "color"), "#ffffff");
        assert_eq!(edge["brush"]["size"].as_f64(), Some(8.0 + 2.0 * STICKER_EDGE));
        assert_eq!(shapes[3]["stroke"]["width"].as_f64(), Some(2.0 * STICKER_EDGE));
        assert_eq!(shapes[3]["stroke"]["join"], "round");
        // The shadow is soft grey and sits a little down and to the right.
        let sh = &shapes[0];
        assert!(sh["opacity"].as_f64().unwrap() < 0.4);
        assert!(f(&list(sh, "points")[0], "x") > f(&list(&stroke(), "points")[0], "x"));
        // A bigger drawing gets a bigger edge.
        let big = sticker_shapes(&[stroke()], 1, 2.0);
        assert_eq!(big[1]["brush"]["size"].as_f64(), Some(8.0 + 4.0 * STICKER_EDGE));
    }

    #[test]
    fn the_postcard_keeps_the_drawing_inside_a_border_and_stamps_the_sky() {
        let shapes = postcard_shapes(&[stroke(), fill()], 1, 240.0, 160.0, "#78a8e6");
        let ours: Vec<&Value> = shapes.iter().filter(|s| s_or_empty(s, "type") == "stroke").collect();
        assert_eq!(ours.len(), 1);
        for p in list(ours[0], "points") {
            assert!(f(p, "x") > 12.0 && f(p, "x") < 228.0 && f(p, "y") > 12.0 && f(p, "y") < 148.0, "{p}");
        }
        assert_eq!(ours[0]["brush"]["size"].as_f64(), Some(8.0 * POSTCARD_FIT));
        assert!(shapes.iter().any(|s| s["fill"] == "#78a8e6"), "the stamp is the sky's colour");
        // A different sky is a different stamp.
        let other = postcard_shapes(&[stroke()], 1, 240.0, 160.0, "#2c2a60");
        assert!(!other.iter().any(|s| s["fill"] == "#78a8e6") && other.iter().any(|s| s["fill"] == "#2c2a60"));
        // A sky that isn't a colour falls back to a day sky.
        check_valid(&postcard_doc(&src(), "x", 1, "not a colour"));
    }

    #[test]
    fn the_sky_of_the_day_is_a_real_colour_that_changes_with_the_hour() {
        let (noon, night) = (sky_hex(12.0), sky_hex(2.0));
        assert!(rgb_of(&noon).is_some() && rgb_of(&night).is_some());
        assert_ne!(noon, night);
        assert_eq!(sky_hex(f32::NAN).len(), 7);
    }

    #[test]
    fn each_style_comes_with_a_step_and_he_picks_among_the_ones_he_knows() {
        assert_eq!(unlocked_styles(0.0), vec![Style::Crayon]);
        assert_eq!(unlocked_styles(30.0), vec![Style::Crayon, Style::Rainbow]);
        assert_eq!(unlocked_styles(120.0).len(), 3);
        assert_eq!(unlocked_styles(350.0).len(), 4);
        assert_eq!(unlocked_styles(900.0), STYLES.to_vec());
        for (c, only) in [(0.0, Style::Crayon)] {
            let pet = PetState { closeness: c, ..Default::default() };
            for r in [0.0, 0.5, 0.999, 1.0, f64::NAN] {
                assert_eq!(pick_style(&pet, r), only);
            }
        }
        let top = PetState { closeness: 900.0, ..Default::default() };
        let mut seen = std::collections::HashSet::new();
        for i in 0..100 {
            seen.insert(pick_style(&top, i as f64 / 100.0));
        }
        assert_eq!(seen.len(), 5, "every one can come up");
        // A painterly Quill reaches for the rainbow more than a pixel one does.
        let mut painterly = top.clone();
        painterly.personality.craft_style = -1.0;
        let mut pixel = top.clone();
        pixel.personality.craft_style = 1.0;
        let count = |p: &PetState, s: Style| (0..200).filter(|i| pick_style(p, *i as f64 / 200.0) == s).count();
        assert!(count(&painterly, Style::Rainbow) > count(&pixel, Style::Rainbow));
        assert!(count(&pixel, Style::Stamp) > count(&painterly, Style::Stamp));
        for s in STYLES {
            assert!(!s.title("A drawing").contains('\u{2014}'));
        }
    }

    /// Not a check: makes a picture of each kind from a sample drawing, for the evidence and the help pictures.
    /// `FRAMELING_PRESENT_PICS=<folder> cargo test -p fl-app pictures_of_each_kind -- --ignored`; `FRAMELING_PRESENT_SRC=<json>` is the
    /// drawing (what a thing keeps: width, height, background, shapes).
    #[test]
    #[ignore]
    fn pictures_of_each_kind() {
        let Ok(dir) = std::env::var("FRAMELING_PRESENT_PICS") else { return };
        let src: Value = match std::env::var("FRAMELING_PRESENT_SRC").ok().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(t) => serde_json::from_str(&t).unwrap(),
            None => src(),
        };
        std::fs::create_dir_all(&dir).unwrap();
        for s in STYLES {
            let doc = doc_for(s.id(), &src, "Little house", 7, &colours(), Some(&sky_hex(12.0)));
            let png = crate::app::files::saver::preview_png(&doc, &fl_format::load::Blobs::default(), 0.0, &[360.0], 2_000_000).unwrap();
            std::fs::write(format!("{dir}/{}.png", s.id()), png).unwrap();
        }
    }
}
