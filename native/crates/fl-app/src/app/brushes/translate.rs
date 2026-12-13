//! One brush on both kinds of layer (`src/brushes/translate.ts`). A brush made for vectors is worked out as a pixel brush (`to_pixel`), and one
//! made for pixels as a vector brush (`to_vector`), as near as each side can draw it. Neither changes the brush it is given: the half you made
//! stays as it was and the other half is worked out when a layer of that kind needs it, so going there and back loses nothing. What a side
//! cannot draw is listed (`kept_on_vectors`, `kept_on_pixels`) so the panel can say so. Held to `goldens/pixelrest/translate.json.gz`.

use crate::app::draw::dab::starters as pixel_starters;
use serde_json::{json, Map, Value};

/// One thing a side cannot draw of a brush that came from the other.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// The `data-control` id of the control that is greyed for it.
    pub id: String,
    /// The control's name, as it is on the side that has it.
    pub label: String,
    /// What it was set to, in a few plain words.
    pub value: String,
    /// Why it is greyed, in a line.
    pub why: String,
    /// The look would change a lot without it.
    pub big: bool,
    /// Said in the line but with no greyed row of its own.
    pub no_row: bool,
}

fn kept(id: &str, label: &str, value: String, why: String, big: bool) -> Kept {
    Kept { id: id.into(), label: label.into(), value, why, big, no_row: false }
}

/// JavaScript's `Math.round`: halves go up.
fn jr(v: f64) -> f64 {
    (v + 0.5).floor()
}
fn r2(v: f64) -> f64 {
    jr(v * 100.0) / 100.0
}
fn r3(v: f64) -> f64 {
    jr(v * 1000.0) / 1000.0
}
fn pct(v: f64) -> String {
    format!("{}%", jr(v * 100.0))
}
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.min(hi).max(lo)
}
fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64)
}
fn fd(v: &Value, k: &str, d: f64) -> f64 {
    f(v, k).unwrap_or(d)
}
fn st<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}
fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}
/// A number as JavaScript's `String(n)` writes it.
fn say(v: f64) -> String {
    format!("{v}")
}

/// Which dry tips are charcoal (the rest are chalk), as the brushes that come with Frameling have them.
const CHARCOAL: [&str; 4] = ["vine-charcoal", "compressed-charcoal", "crayon", "sketch-pencil"];

fn route(from: &str, to: &str, amount: f64, invert: bool) -> Value {
    json!({"from": from, "to": to, "amount": amount, "invert": invert})
}

// ---------------------------------------------------------------- pictures

/// A one-colour picture from rows of text: `#` is paint, anything else is clear.
pub fn picture_from_rows(rows: &[&str]) -> Value {
    let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
    let mut cells = Vec::new();
    for r in rows {
        let c: Vec<char> = r.chars().collect();
        for x in 0..w {
            cells.push(json!(if c.get(x) == Some(&'#') { 1 } else { 0 }));
        }
    }
    json!({"w": w, "h": rows.len(), "colours": ["#000000"], "cells": cells, "keep": false})
}

/// A comb across the line: with `follow` it turns to the line, so each tooth drags a streak along it.
pub fn comb() -> Value {
    picture_from_rows(&["##", "##", "..", "##", "##", "##", "..", "##", "..", "##", "##", "##"])
}

/// A soft picture tip drawn by a rule, kept to eight steps of see-through so the picture stays small when it is saved.
pub fn soft_picture(w: usize, h: usize, paint: impl Fn(usize, usize) -> f64) -> Value {
    const STEPS: usize = 8;
    let colours: Vec<Value> = (0..STEPS).map(|i| json!(format!("#000000{:02x}", jr((i + 1) as f64 / STEPS as f64 * 255.0) as u32))).collect();
    let mut cells = Vec::new();
    for y in 0..h {
        for x in 0..w {
            cells.push(json!(jr(paint(x, y).clamp(0.0, 1.0) * STEPS as f64) as i64));
        }
    }
    json!({"w": w, "h": h, "colours": colours, "cells": cells, "keep": false, "soft": true})
}

/// How many cells across Frameling's own stamp pictures are: enough to stay crisp when a brush is drawn big (they were 32).
pub const STAMP_SIDE: usize = 128;

/// A vector stamp (a leaf, a paw, a dash) as a soft picture tip: the same outlines the vector brush draws, laid on a square of `side` cells and sampled four by four a cell.
pub fn stamp_picture(shape: &str, side: usize, custom: &[Vec<f64>]) -> Value {
    let rings = fl_geom::tip_shapes::stamp_rings(shape, custom);
    let inside = |x: f64, y: f64| -> bool {
        let mut n = 0;
        for r in &rings {
            let mut j = r.len() - 2;
            let mut i = 0;
            while i < r.len() {
                let (xi, yi, xj, yj) = (r[i], r[i + 1], r[j], r[j + 1]);
                if (yi > y) != (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi {
                    n += 1;
                }
                j = i;
                i += 2;
            }
        }
        n % 2 == 1
    };
    const SUB: usize = 4;
    soft_picture(side, side, |cx, cy| {
        let mut hit = 0;
        for sy in 0..SUB {
            for sx in 0..SUB {
                if inside((cx as f64 + (sx as f64 + 0.5) / SUB as f64) / side as f64 - 0.5, (cy as f64 + (sy as f64 + 0.5) / SUB as f64) / side as f64 - 0.5) {
                    hit += 1;
                }
            }
        }
        hit as f64 / (SUB * SUB) as f64
    })
}

/// The settings of a pixel brush that draws what a vector brush of the same name draws (`likeVector`): the dab is `1 + thinning` times the size.
fn like_vector(size: f64, thinning: f64, taper: Option<(f64, f64)>) -> Map<String, Value> {
    let big = jr(size * (1.0 + thinning)).max(1.0);
    let mut m = Map::new();
    m.insert("size".into(), num(big));
    m.insert("aliased".into(), json!(false));
    m.insert("spacing".into(), json!(0.05));
    m.insert("dynamics".into(), json!([route("pressure", "size", jr(((2.0 * thinning) / (1.0 + thinning)) * 1000.0) / 1000.0, false), route("pressure", "flow", 0.0, false)]));
    if let Some((s, e)) = taper {
        m.insert("taper".into(), json!({"start": jr(s / big * 100.0) / 100.0, "end": jr(e / big * 100.0) / 100.0, "size": 1, "opacity": 0}));
    }
    m
}

// ---------------------------------------------------------------- vector to pixel

fn default_dab() -> Map<String, Value> {
    pixel_starters::all().default_dab.as_object().cloned().unwrap_or_default()
}

/// A vector brush as a pixel brush, as close as the pixel brush draws it: `{kind: "dab", dab}` or, for a stick on paper, `{kind: "dry", ...}`.
pub fn to_pixel(b: &Value) -> Value {
    let size = fd(b, "size", 8.0);
    let thinning = fd(b, "thinning", 0.6);
    let t = b.get("tip").filter(|t| t.is_object());
    // A stick on paper is the pixel side's own dry medium.
    if let Some(t) = t {
        if matches!(st(t, "kind"), Some("chalk" | "charcoal")) {
            if let Some(dry) = st(t, "dry") {
                if let Some(m) = fl_media::dry::medium_of(dry) {
                    let mut o = Map::new();
                    o.insert("kind".into(), json!("dry"));
                    o.insert("medium".into(), json!(dry));
                    if let Some(p) = st(t, "paper").filter(|p| fl_geom::tip::is_paper(p)) {
                        o.insert("paper".into(), json!(p));
                    }
                    o.insert("size".into(), num(jr(clamp(size, 1.0, 300.0))));
                    o.insert("hardness".into(), json!(m.hardness));
                    o.insert("press".into(), json!(clamp(if thinning > 0.0 { m.press.max(0.4 + thinning * 0.6) } else { m.press }, 0.05, 1.0)));
                    // The grain is as it was set at its width on the vector line, or at the width it comes in.
                    o.insert("grainAt".into(), num(t.get("grainAt").and_then(Value::as_f64).unwrap_or_else(|| jr(clamp(size, 1.0, 300.0)))));
                    return Value::Object(o);
                }
            }
        }
    }
    let (ts, te) = (fd(b, "taperStart", 0.0), fd(b, "taperEnd", 0.0));
    let taper = (ts > 0.0 || te > 0.0).then_some((ts, te));
    let mut base = like_vector(size, thinning.max(0.0), taper);
    // A line that thins as you press harder: the same route the other way round.
    if thinning < 0.0 {
        base.insert("dynamics".into(), json!([route("pressure", "size", r2(-thinning), true), route("pressure", "flow", 0.0, false)]));
    }
    let base_size = base.get("size").and_then(Value::as_f64).unwrap_or(size);
    let mut dab = default_dab();
    for (k, v) in base {
        dab.insert(k, v);
    }
    for (k, v) in tip_dab(t, base_size) {
        dab.insert(k, v);
    }
    clean_dab_value(&mut dab);
    json!({"kind": "dab", "dab": Value::Object(dab)})
}

/// The fields `to_pixel` sets, held to the ranges and roundings `cleanDab` holds them to.
fn clean_dab_value(d: &mut Map<String, Value>) {
    let mut fix = |k: &str, lo: f64, hi: f64, round: fn(f64) -> f64| {
        if let Some(v) = d.get(k).and_then(Value::as_f64) {
            d.insert(k.into(), num(round(clamp(v, lo, hi))));
        }
    };
    fix("size", 1.0, 300.0, jr);
    fix("hardness", 0.0, 1.0, r3);
    fix("roundness", 0.05, 1.0, r3);
    fix("spacing", 0.01, 4.0, r3);
    fix("scatter", 0.0, 2.0, r3);
    fix("sizeJitter", 0.0, 1.0, r3);
    fix("angleJitter", 0.0, 1.0, r3);
    fix("flow", 0.05, 1.0, r3);
    fix("opacity", 0.05, 1.0, r3);
    if let Some(a) = d.get("angle").and_then(Value::as_f64) {
        d.insert("angle".into(), num(jr(((clamp(a, -3600.0, 3600.0) % 360.0) + 360.0) % 360.0)));
    }
    if let Some(g) = d.get_mut("grain").and_then(Value::as_object_mut) {
        if let Some(v) = g.get("depth").and_then(Value::as_f64) {
            g.insert("depth".into(), num(r3(clamp(v, 0.0, 1.0))));
        }
    }
}

/// What the tip adds to the plain dab.
fn tip_dab(t: Option<&Value>, size: f64) -> Vec<(String, Value)> {
    let Some(t) = t else { return vec![] };
    let kv = |k: &str, v: Value| (k.to_string(), v);
    match st(t, "kind") {
        Some("chalk" | "charcoal") => vec![
            kv("spacing", json!(0.12)),
            kv("flow", json!(0.5)),
            kv("grain", json!({"paper": "rough", "depth": clamp(fd(t, "amount", 0.5), 0.0, 1.0), "scale": clamp(jr(fd(t, "grain", 1.0)), 1.0, 8.0), "moving": false})),
        ],
        Some("watercolour") => vec![kv("hardness", json!(0.5)), kv("flow", json!(0.4)), kv("opacity", json!(0.9))],
        Some("stamp") => {
            let shape = st(t, "shape").unwrap_or("dot");
            let custom: Vec<Vec<f64>> = if shape == "custom" { t.get("custom").and_then(Value::as_array).into_iter().flatten().map(|r| r.as_array().into_iter().flatten().filter_map(Value::as_f64).collect()).collect() } else { vec![] };
            let angle = st(t, "angle");
            vec![
                kv("tip", json!("picture")),
                kv("picture", stamp_picture(shape, STAMP_SIDE, &custom)),
                kv("size", num(size)),
                kv("spacing", json!(clamp(fd(t, "spacing", 1.0), 0.01, 4.0))),
                kv("sizeJitter", json!(clamp(fd(t, "jitter", 0.0) * 0.7, 0.0, 1.0))),
                kv("scatter", json!(clamp(fd(t, "scatter", 0.0), 0.0, 2.0))),
                kv("follow", json!(angle == Some("follow"))),
                kv("angleJitter", json!(if angle == Some("random") { 1.0 } else { clamp(fd(t, "turn", 0.0), 0.0, 1.0) })),
            ]
        }
        Some("nib") => vec![
            kv("tip", json!("square")),
            kv("roundness", json!(clamp(fd(t, "roundness", 0.3), 0.05, 1.0))),
            kv("angle", num(jr(((fd(t, "nibAngle", 0.0) % 360.0) + 360.0) % 360.0))),
            kv("follow", json!(st(t, "angle") == Some("follow"))),
            kv("spacing", json!(0.05)),
        ],
        Some("bristle") => vec![kv("tip", json!("picture")), kv("picture", comb()), kv("spacing", json!(0.1)), kv("follow", json!(true))],
        _ => vec![],
    }
}

/// What a pixel layer cannot draw of a vector brush.
pub fn kept_on_pixels(b: &Value) -> Vec<Kept> {
    let mut out = Vec::new();
    let Some(t) = b.get("tip").filter(|t| t.is_object()) else { return out };
    let why = |w: &str| format!("Pixels do not draw {w}");
    let kind = st(t, "kind").unwrap_or("");
    if kind == "watercolour" {
        out.push(kept("wash-edge", "Edge", pct(fd(t, "amount", 0.5)), why("the darker rim of a wash"), true));
    }
    if kind == "bristle" {
        let w = why("separate bristles");
        out.push(kept("bristle-count", "Bristles", say(fd(t, "count", 12.0)), w.clone(), true));
        out.push(kept("bristle-stiffness", "Stiffness", pct(fd(t, "stiffness", 0.6)), w.clone(), true));
        out.push(kept("bristle-dry-gaps", "Dry gaps", pct(fd(t, "amount", 0.0)), w.clone(), true));
        out.push(kept("bristle-thickness", "Bristle thickness", say(r2(fd(t, "body", 0.0))), w.clone(), true));
        out.push(kept("bristle-streaks", "Light and dark streaks", pct(fd(t, "tone", 0.0)), w, true));
    }
    if kind == "along" {
        out.push(kept("along-fit", "On a long line", if st(t, "fit") == Some("repeat") { "Repeat" } else { "Stretch" }.into(), why("a drawing bent along the line"), true));
    }
    if kind == "edged" {
        out.push(kept("edged-parts", "Parts of an edged brush", "Sides and corners".into(), why("a drawing for the sides and corners"), true));
    }
    if kind == "stamp" && fd(t, "gapVary", 0.0) > 0.0 {
        out.push(kept("gap-variety", "Gap variety", pct(fd(t, "gapVary", 0.0)), why("gaps that bunch and spread"), false));
    }
    if fd(t, "matte", 0.0) > 0.0 {
        out.push(kept("matte", "Matte finish", pct(fd(t, "matte", 0.0)), why("a matte finish"), false));
    }
    out
}

// ---------------------------------------------------------------- pixel to vector

/// The width of a pixel brush's size route as a share of the line, the other way round from `like_vector`.
fn thinning_of(d: &Value) -> (f64, f64) {
    let size = fd(d, "size", 6.0);
    let a = d.get("dynamics").and_then(Value::as_array).into_iter().flatten().find(|x| st(x, "to") == Some("size") && st(x, "from") == Some("pressure"));
    let Some(a) = a else { return (0.0, size) };
    let amount = fd(a, "amount", 0.0);
    if amount <= 0.0 {
        return (0.0, size);
    }
    let amount = clamp(amount, 0.0, 1.0);
    if a.get("invert").and_then(Value::as_bool) == Some(true) {
        return (-r2(clamp(amount, 0.0, 1.0)), size);
    }
    // amount = 2t / (1 + t), so t = amount / (2 - amount), and the line is its width at full pressure over 1 + t.
    let t = amount / (2.0 - amount);
    (r2(clamp(t, 0.0, 1.0)), (r2(size / (1.0 + t))).max(1.0))
}

const DOT_GRID: f64 = 24.0;

/// A picture as closed outlines, 1 unit across and centred on 0, one rectangle for each run of filled cells in a row. None for a picture with too many runs to be a stamp.
pub fn picture_outlines(p: &Value, max_runs: usize) -> Option<Vec<Vec<f64>>> {
    let (w, h) = (fd(p, "w", 0.0) as usize, fd(p, "h", 0.0) as usize);
    // A saved picture may keep its cells packed in a string, so it is read the way the brush reads it.
    let cells: Vec<f64> = match p.get("cells") {
        Some(Value::String(_)) => fl_dab::stamp::read_pixel_stamp(Some(p)).map(|st| st.cells.iter().map(|c| *c as f64).collect()).unwrap_or_default(),
        other => other.and_then(Value::as_array).into_iter().flatten().map(|c| c.as_f64().unwrap_or(0.0)).collect(),
    };
    let biggest = cells.iter().fold(0.0f64, |m, c| if *c > m { *c } else { m });
    if biggest == 0.0 {
        return None;
    }
    let soft = p.get("soft").and_then(Value::as_bool).unwrap_or(false);
    let filled = |v: f64| if soft { v * 2.0 >= biggest } else { v > 0.0 };
    // A big picture is looked at in blocks, so a 256 square soft tip is a grid of at most DOT_GRID across.
    let step = ((w.max(h) as f64 / DOT_GRID).ceil() as usize).max(1);
    let cw = w.div_ceil(step);
    let ch = h.div_ceil(step);
    let on = |cx: usize, cy: usize| -> bool {
        let (mut hit, mut all) = (0, 0);
        for y in cy * step..h.min((cy + 1) * step) {
            for x in cx * step..w.min((cx + 1) * step) {
                all += 1;
                if filled(cells.get(y * w + x).copied().unwrap_or(0.0)) {
                    hit += 1;
                }
            }
        }
        all > 0 && hit * 2 >= all
    };
    let side = cw.max(ch) as f64;
    let mut out: Vec<Vec<f64>> = Vec::new();
    for y in 0..ch {
        let mut x = 0;
        while x < cw {
            if !on(x, y) {
                x += 1;
                continue;
            }
            let from = x;
            while x < cw && on(x, y) {
                x += 1;
            }
            let x0 = from as f64 / side - cw as f64 / side / 2.0;
            let x1 = x as f64 / side - cw as f64 / side / 2.0;
            let y0 = y as f64 / side - ch as f64 / side / 2.0;
            let y1 = (y + 1) as f64 / side - ch as f64 / side / 2.0;
            out.push(vec![x0, y0, x1, y0, x1, y1, x0, y1]);
            if out.len() > max_runs {
                return None;
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The most runs a picture may have to become a stamp outline.
pub const MAX_RUNS: usize = 160;

fn rings_value(r: &[Vec<f64>]) -> Value {
    Value::Array(r.iter().map(|ring| Value::Array(ring.iter().map(|v| json!(v)).collect())).collect())
}

/// A pixel brush as a vector brush, as close as a vector line draws it.
pub fn to_vector(s: &Value) -> Value {
    let mut b = serde_json::to_value(fl_doc::store::default_brush()).unwrap_or(Value::Null);
    let set = |b: &mut Value, k: &str, v: Value| {
        b[k] = v;
    };
    match st(s, "kind") {
        Some("dry") => {
            let medium = st(s, "medium").unwrap_or("chalk");
            let kind = if CHARCOAL.contains(&medium) { "charcoal" } else { "chalk" };
            let mut tip = json!({"kind": kind, "amount": if kind == "charcoal" { 0.4 } else { 0.35 }, "grain": 1, "dry": medium});
            if let Some(p) = st(s, "paper") {
                tip["paper"] = json!(p);
            }
            if let Some(a) = s.get("grainAt").and_then(Value::as_f64).filter(|a| *a != 0.0) {
                tip["grainAt"] = num(a);
            }
            set(&mut b, "size", num(fd(s, "size", 12.0)));
            set(&mut b, "thinning", num(r2(clamp(fd(s, "press", 0.5) * 0.5, 0.0, 1.0))));
            set(&mut b, "smoothing", json!(0.4));
            set(&mut b, "streamline", json!(0.4));
            set(&mut b, "tip", tip);
            b
        }
        Some("soft") => {
            set(&mut b, "size", num(fd(s, "size", 12.0)));
            set(&mut b, "thinning", json!(0));
            set(&mut b, "smoothing", json!(0.5));
            set(&mut b, "streamline", json!(0.5));
            b
        }
        _ => {
            let d = s.get("dab").unwrap_or(&Value::Null);
            let (thinning, size) = thinning_of(d);
            let dsize = fd(d, "size", 6.0);
            let (tstart, tend) = d.get("taper").filter(|t| t.is_object()).map_or((0.0, 0.0), |t| (fd(t, "start", 0.0), fd(t, "end", 0.0)));
            set(&mut b, "size", num(size));
            set(&mut b, "thinning", num(thinning));
            set(&mut b, "taperStart", num(if tstart > 0.0 { jr(tstart * dsize) } else { 0.0 }));
            set(&mut b, "taperEnd", num(if tend > 0.0 { jr(tend * dsize) } else { 0.0 }));
            set(&mut b, "smoothing", json!(0.6));
            set(&mut b, "streamline", json!(0.6));
            if let Some(tip) = vector_tip(d) {
                set(&mut b, "tip", tip);
            }
            b
        }
    }
}

fn vector_tip(d: &Value) -> Option<Value> {
    let follow = d.get("follow").and_then(Value::as_bool).unwrap_or(false);
    let upright = !follow;
    let (spacing, jitter_raw, scatter, ajit) = (fd(d, "spacing", 0.25), fd(d, "sizeJitter", 0.0), fd(d, "scatter", 0.0), fd(d, "angleJitter", 0.0));
    let tip = st(d, "tip").unwrap_or("round");
    let angle_word = if ajit >= 0.8 { "random" } else if follow { "follow" } else { "upright" };
    let picture = d.get("picture").filter(|p| p.is_object());
    if tip == "picture" {
        if let Some(p) = picture {
            let rings = picture_outlines(p, MAX_RUNS);
            let mut o = json!({"kind": "stamp", "shape": if rings.is_some() { "custom" } else { "dot" }, "spacing": clamp(spacing, 0.2, 4.0), "jitter": clamp(jitter_raw / 0.7, 0.0, 1.0), "angle": angle_word, "scatter": clamp(scatter, 0.0, 2.0), "turn": if ajit < 0.8 { clamp(ajit, 0.0, 1.0) } else { 0.0 }});
            if let Some(r) = rings {
                o["custom"] = rings_value(&r);
            }
            return Some(o);
        }
    }
    // Dabs far apart, or flung about the line, are stamps.
    if spacing >= 1.05 || scatter > 0.0 || jitter_raw >= 0.2 {
        let square = tip == "square";
        let mut o = json!({"kind": "stamp", "shape": if square { "custom" } else { "dot" }, "spacing": clamp(spacing, 0.2, 4.0), "jitter": clamp(jitter_raw / 0.7, 0.0, 1.0), "angle": angle_word, "scatter": clamp(scatter, 0.0, 2.0)});
        if square {
            o["custom"] = json!([[-0.5, -0.5, 0.5, -0.5, 0.5, 0.5, -0.5, 0.5]]);
        }
        return Some(o);
    }
    if let Some(g) = d.get("grain").filter(|g| g.is_object() && g.get("picture").is_none_or(Value::is_null)) {
        let mut o = json!({"kind": "chalk", "amount": clamp(fd(g, "depth", 0.8) * 0.6, 0.05, 1.0), "grain": clamp(fd(g, "scale", 1.0), 0.5, 3.0), "dry": "chalk"});
        if let Some(p) = st(g, "paper") {
            o["paper"] = json!(p);
        }
        return Some(o);
    }
    if fd(d, "roundness", 1.0) < 0.95 {
        return Some(json!({"kind": "nib", "roundness": fd(d, "roundness", 1.0), "nibAngle": fd(d, "angle", 0.0), "angle": if upright { "upright" } else { "follow" }}));
    }
    None
}

fn source_word(from: &str) -> &'static str {
    match from {
        "pressure" => "pressure",
        "tilt" => "tilt",
        "twist" => "twist",
        "speed" => "speed",
        "direction" => "direction",
        "fade" => "the length of the line",
        _ => "chance",
    }
}

/// What a vector line cannot draw of a pixel brush.
pub fn kept_on_vectors(s: &Value) -> Vec<Kept> {
    let mut out = Vec::new();
    let why = |w: &str| format!("Vectors do not draw {w}");
    match st(s, "kind") {
        Some("soft") => {
            match st(s, "tool") {
                Some("smudge") => out.push(kept("tool-smudge", "Smudge", "On".into(), why("smudging what is under the line"), true)),
                Some("soft-eraser") => out.push(kept("tool-erase", "Erases", "On".into(), why("erasing as a brush"), true)),
                Some("airbrush") => out.push(kept("builds-up", "Builds up while you hold still", "On".into(), why("paint that builds up in one spot"), false)),
                Some("highlighter") => out.push(kept("blend", "How the paint joins what is there", "Multiply".into(), why("blending with what is under it"), true)),
                _ => {}
            }
            let (hardness, flow) = (fd(s, "hardness", 1.0), fd(s, "flow", 1.0));
            if hardness < 1.0 {
                out.push(kept("hardness", "Hardness", pct(hardness), why("a soft edge"), false));
            }
            if flow < 1.0 {
                out.push(kept("flow", "Flow", pct(flow), why("flow"), false));
            }
            return out;
        }
        Some("dry") => {
            let hardness = fd(s, "hardness", 1.0);
            if hardness < 0.5 {
                out.push(kept("hardness", "Hardness", pct(hardness), why("a soft edge"), false));
            }
            return out;
        }
        _ => {}
    }
    let d = s.get("dab").unwrap_or(&Value::Null);
    let wet = fd(d, "wet", 0.0);
    if wet > 0.0 {
        out.push(kept("wet-paint", "Wet paint", pct(wet), "Wet paint picks up the pixels under the stroke, so it needs a pixel layer".into(), true));
    }
    if let Some(dual) = d.get("dual").filter(|v| v.is_object()) {
        out.push(kept("dual-tip", "Dual tip", if dual.get("cut").and_then(Value::as_bool) == Some(true) { "Cuts holes" } else { "On" }.into(), why("a second tip"), true));
    }
    let blend = st(d, "blend").unwrap_or("normal");
    if blend != "normal" {
        out.push(kept("blend", "How the paint joins what is there", blend.into(), why("blending with what is under it"), true));
    }
    let tip = st(d, "tip").unwrap_or("round");
    let hardness = fd(d, "hardness", 1.0);
    if hardness < 1.0 && tip != "picture" {
        out.push(kept("hardness", "Hardness", pct(hardness), why("a soft edge"), false));
    }
    let flow = fd(d, "flow", 1.0);
    if flow < 1.0 {
        out.push(kept("flow", "Flow", pct(flow), why("flow"), false));
    }
    let opacity = fd(d, "opacity", 1.0);
    if opacity < 1.0 {
        out.push(kept("opacity", "Opacity", pct(opacity), why("opacity on a stroke"), false));
    }
    if d.get("grain").is_some_and(|g| g.get("picture").is_some_and(|p| !p.is_null())) {
        out.push(kept("paper-picture", "A picture as the paper", "On".into(), why("a picture as the paper"), false));
    }
    let ids = |to: &str| -> (String, String) {
        let (a, b) = match to {
            "flow" => ("flow-follows", "Flow follows"),
            "opacity" => ("opacity-follows", "Opacity follows"),
            "angle" => ("angle-follows", "Angle follows"),
            "scatter" => ("scatter-follows", "Scatter follows"),
            "mix" => ("mix-follows", "Colour mixes toward colour B"),
            "hue" => ("hue-wobble", "Hue wobble"),
            "lightness" => ("lightness-wobble", "Lightness wobble"),
            "saturation" => ("saturation-wobble", "Colourfulness wobble"),
            _ => return (format!("{to}-follows"), format!("{to} follows")),
        };
        (a.to_string(), b.to_string())
    };
    let mut seen: Vec<String> = Vec::new();
    for x in d.get("dynamics").and_then(Value::as_array).into_iter().flatten() {
        let amount = fd(x, "amount", 0.0);
        if amount <= 0.0 {
            continue;
        }
        let (to, from) = (st(x, "to").unwrap_or(""), st(x, "from").unwrap_or(""));
        if to == "size" {
            if from == "pressure" {
                continue;
            }
            if !seen.iter().any(|s| s == "size-follows-extra") {
                out.push(Kept { id: "size-follows-extra".into(), label: format!("Size follows {}", source_word(from)), value: pct(amount), why: why("size that follows more than pressure"), big: false, no_row: true });
            }
            seen.push("size-follows-extra".into());
            continue;
        }
        let (id, label) = ids(to);
        if seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());
        out.push(Kept { id, label: format!("{label} {}", source_word(from)), value: pct(amount), why: why(&format!("{} {}", label.to_lowercase().replace("colour b", "colour B"), source_word(from))), big: to == "hue" || to == "mix", no_row: false });
    }
    if let Some(t) = d.get("taper").filter(|t| t.is_object()) {
        if fd(t, "opacity", 0.0) > 0.0 {
            out.push(kept("taper-faint", "How faint the tip gets", pct(fd(t, "opacity", 0.0)), why("a tip that fades out"), false));
        }
    }
    out
}

/// True when drawing the other half would look quite different (so it is worth asking once).
pub fn big_loss(k: &[Kept]) -> bool {
    k.iter().any(|k| k.big)
}

/// One plain line for what a kind of layer cannot draw: "Dual tip is kept, but vectors don't draw it". `on_vectors` is true on a vector layer.
pub fn kept_line(kept: &[Kept], on_vectors: bool) -> String {
    if kept.is_empty() {
        return String::new();
    }
    let strip = |n: &str| -> String {
        for tail in [" pressure", " tilt", " twist", " speed", " direction", " chance", " the length of the line"] {
            if let Some(s) = n.strip_suffix(tail) {
                return s.to_string();
            }
        }
        n.to_string()
    };
    let mut names: Vec<String> = Vec::new();
    for k in kept {
        let n = strip(&k.label);
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let many = names.len() > 1;
    let list = if many { format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]) } else { names[0].clone() };
    format!("{list} {} kept, but {} don't draw {}", if many { "are" } else { "is" }, if on_vectors { "vectors" } else { "pixels" }, if many { "them" } else { "it" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn golden() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest/translate.json.gz");
        let mut s = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).expect("the golden is there")).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    /// Two values the same, numbers within a hair and a missing key the same as false or null.
    /// A picture with its cells packed in a string, the same picture with them spelled out.
    fn plain(v: &Value) -> Value {
        if v.get("cells").is_some_and(Value::is_string) {
            if let Some(st) = fl_dab::stamp::read_pixel_stamp(Some(v)) {
                return json!({"w": st.w, "h": st.h, "colours": st.colours, "cells": st.cells, "keep": st.keep, "soft": st.soft});
            }
        }
        v.clone()
    }

    pub fn close(a: &Value, b: &Value, at: &str) -> Result<(), String> {
        let (a, b) = (&plain(a), &plain(b));
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                if (x - y).abs() > 1e-9 {
                    return Err(format!("{at}: {x} is not {y}"));
                }
                Ok(())
            }
            (Value::Object(x), Value::Object(y)) => {
                let falsy = |v: Option<&Value>| v.is_none_or(|v| v.is_null() || *v == Value::Bool(false));
                for k in x.keys().chain(y.keys()) {
                    match (x.get(k), y.get(k)) {
                        (Some(p), Some(q)) => close(p, q, &format!("{at}.{k}"))?,
                        (p, q) if falsy(p) && falsy(q) => {}
                        (p, q) => return Err(format!("{at}.{k}: {p:?} is not {q:?}")),
                    }
                }
                Ok(())
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    return Err(format!("{at}: {} items, not {}", x.len(), y.len()));
                }
                x.iter().zip(y).enumerate().try_for_each(|(i, (p, q))| close(p, q, &format!("{at}[{i}]")))
            }
            _ if a == b => Ok(()),
            _ => Err(format!("{at}: {a} is not {b}")),
        }
    }

    fn kept_json(k: &[Kept]) -> Value {
        Value::Array(k.iter().map(|k| json!({"id": k.id, "label": k.label, "value": k.value, "why": k.why, "big": k.big, "noRow": k.no_row})).collect())
    }

    #[test]
    fn a_vector_brush_as_a_pixel_brush_is_what_today_makes() {
        let g = golden();
        let mut n = 0;
        for c in g["toPix"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let got = to_pixel(&c["brush"]);
            close(&got, &c["pixel"], name).unwrap();
            close(&kept_json(&kept_on_pixels(&c["brush"])), &c["kept"], name).unwrap();
            assert_eq!(big_loss(&kept_on_pixels(&c["brush"])), c["big"].as_bool().unwrap(), "{name}");
            assert_eq!(kept_line(&kept_on_pixels(&c["brush"]), false), c["line"].as_str().unwrap(), "{name}");
            n += 1;
        }
        assert!(n > 100);
    }

    #[test]
    fn a_pixel_brush_as_a_vector_brush_is_what_today_makes() {
        let g = golden();
        for c in g["toVec"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            close(&to_vector(&c["spec"]), &c["brush"], name).unwrap();
            let k = kept_on_vectors(&c["spec"]);
            close(&kept_json(&k), &c["kept"], name).unwrap();
            assert_eq!(big_loss(&k), c["big"].as_bool().unwrap(), "{name}");
            assert_eq!(kept_line(&k, true), c["line"].as_str().unwrap(), "{name}");
        }
    }

    #[test]
    fn a_picture_becomes_outlines_of_its_runs() {
        let g = golden();
        for c in g["outlines"].as_array().unwrap() {
            let got = picture_outlines(&c["picture"], MAX_RUNS).map(|r| rings_value(&r)).unwrap_or(Value::Null);
            close(&got, &c["rings"], "outline").unwrap();
        }
    }
}
