//! Reading shapes: packed points, gradients, line styles, brush tips, repeats, text, particles, ext and effects.
//! Ports of `src/io/packPoints.ts`, `ext.ts`, `shapes-extra.ts`, `core/gradient.ts`, `geometry/{lineStyle,tip,trim,repeat}.ts`,
//! `text/read.ts`, `particles/read.ts` and `effects/io.ts`.

use super::js::*;
use serde_json::Value;
use std::collections::HashSet;

pub const EASINGS: [&str; 8] = ["linear", "easeIn", "easeOut", "easeInOut", "backIn", "backOut", "elasticOut", "bounceOut"];

/// `isEasing`: a preset name, or four finite numbers.
pub fn is_easing(v: Option<&Value>) -> bool {
    match v {
        Some(Value::String(s)) => EASINGS.contains(&s.as_str()),
        Some(Value::Array(a)) => a.len() == 4 && a.iter().all(|x| fin(Some(x)).is_some()),
        _ => false,
    }
}

// ---------------------------------------------------------------- packed points

fn is_packed(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Array(a)) if matches!(a.first(), Some(Value::Number(_))))
}

fn plus(v: Option<&Value>) -> f64 {
    v.map(to_number).unwrap_or(f64::NAN)
}

fn unpack_stroke(flat: &[Value]) -> Vec<Value> {
    (0..flat.len() / 3).map(|i| Value::Object(make(vec![("x", n(plus(flat.get(i * 3)))), ("y", n(plus(flat.get(i * 3 + 1)))), ("p", n(plus(flat.get(i * 3 + 2))))]))).collect()
}

fn pt(x: Option<&Value>, y: Option<&Value>) -> Value {
    Value::Object(make(vec![("x", n(plus(x))), ("y", n(plus(y)))]))
}

fn unpack_path(flat: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < flat.len() {
        let tag = match &flat[i] {
            Value::Number(t) => t.as_f64().unwrap_or(-1.0),
            _ => break,
        };
        if tag != 0.0 && tag != 1.0 && tag != 2.0 && tag != 3.0 {
            break;
        }
        let t = tag as u32;
        let need = 3 + if t & 1 != 0 { 2 } else { 0 } + if t & 2 != 0 { 2 } else { 0 };
        if i + need > flat.len() {
            break;
        }
        let mut p = make(vec![("x", n(plus(flat.get(i + 1)))), ("y", n(plus(flat.get(i + 2))))]);
        let mut at = i + 3;
        if t & 1 != 0 {
            p.insert("c1".into(), pt(flat.get(at), flat.get(at + 1)));
            at += 2;
        }
        if t & 2 != 0 {
            p.insert("c2".into(), pt(flat.get(at), flat.get(at + 1)));
            at += 2;
        }
        out.push(Value::Object(p));
        i = at;
    }
    out
}

/// Points written as flat numbers become point objects again, in place.
pub fn unpack_raw_shape(s: &mut Obj) {
    let is_stroke = string(s.get("type")) == Some("stroke");
    if is_packed(s.get("points")) {
        let flat = arr(s.get("points")).unwrap().clone();
        s.insert("points".into(), Value::Array(if is_stroke { unpack_stroke(&flat) } else { unpack_path(&flat) }));
    }
    if let Some(Value::Array(paths)) = s.get_mut("paths") {
        for p in paths.iter_mut() {
            if let Value::Object(po) = p {
                if is_packed(po.get("points")) {
                    let flat = arr(po.get("points")).unwrap().clone();
                    po.insert("points".into(), Value::Array(unpack_path(&flat)));
                }
            }
        }
    }
    if let Some(Value::Object(op)) = s.get_mut("onPath") {
        if let Some(Value::Object(c)) = op.get_mut("curve") {
            if is_packed(c.get("points")) {
                let flat = arr(c.get("points")).unwrap().clone();
                c.insert("points".into(), Value::Array(unpack_path(&flat)));
            }
        }
    }
}

// ---------------------------------------------------------------- ext and unknown shapes

pub const EXT_MAX_DEPTH: usize = 24;
pub const EXT_MAX_NODES: i64 = 1_000_000;
pub const EXT_MAX_BYTES: usize = 8 * 1024 * 1024;
const BAD_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

fn ext_key_ok(k: &str) -> bool {
    // /^[A-Za-z0-9][A-Za-z0-9._:-]{0,79}$/
    let b = k.as_bytes();
    !b.is_empty() && b.len() <= 80 && b[0].is_ascii_alphanumeric() && b[1..].iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b':' | b'-'))
}

/// A deep copy of plain JSON, or None when it nests too deeply or holds too much. Skips keys that could poison an object.
fn copy_json(v: &Value, depth: usize, left: &mut i64) -> Option<Value> {
    *left -= 1;
    if *left < 0 || depth > EXT_MAX_DEPTH {
        return None;
    }
    match v {
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for item in a {
                out.push(copy_json(item, depth + 1, left)?);
            }
            Some(Value::Array(out))
        }
        Value::Object(o) => {
            let mut out = Obj::new();
            for (k, item) in o {
                if BAD_KEYS.contains(&k.as_str()) {
                    continue;
                }
                out.insert(k.clone(), copy_json(item, depth + 1, left)?);
            }
            Some(Value::Object(out))
        }
        _ => Some(v.clone()),
    }
}

/// `{ ext }` for spreading into what the reader builds. Each feature's entry is kept or left out as a whole.
pub fn read_ext(raw: Option<&Value>, warnings: &mut Vec<String>) -> Option<Value> {
    let o = obj(raw)?;
    let mut ext = Obj::new();
    for (id, value) in o {
        if !ext_key_ok(id) {
            continue;
        }
        let mut left = EXT_MAX_NODES;
        let copy = copy_json(value, 0, &mut left);
        let too_big = match &copy {
            None => true,
            Some(c @ (Value::Object(_) | Value::Array(_))) => serde_json::to_string(c).map(|s| utf16_len(&s) > EXT_MAX_BYTES).unwrap_or(true),
            _ => false,
        };
        if too_big {
            warnings.push("Some data kept for a feature was too big or too deep to keep and was left out.".into());
            continue;
        }
        ext.insert(id.clone(), copy.unwrap());
    }
    if ext.is_empty() { None } else { Some(Value::Object(ext)) }
}

/// Gives `shape` a clean `ext` (or none).
pub fn with_ext(shape: &mut Obj, raw: &Obj, warnings: &mut Vec<String>) {
    shape.remove("ext");
    if let Some(e) = read_ext(raw.get("ext"), warnings) {
        shape.insert("ext".into(), e);
    }
}

/// A shape of an unknown type, kept whole as `{ at, shape }`; None when it is not even an object with a type.
pub fn keep_unknown_shape(raw: &Value, at: usize, warnings: &mut Vec<String>) -> Option<Value> {
    let o = obj(Some(raw))?;
    if string(o.get("type")).map(|t| t.is_empty()).unwrap_or(true) {
        return None;
    }
    let mut left = EXT_MAX_NODES;
    match copy_json(raw, 0, &mut left) {
        Some(c @ Value::Object(_)) => Some(Value::Object(make(vec![("at", n(at as f64)), ("shape", c)]))),
        _ => {
            warnings.push("A shape of a kind Frameling does not know was too big to keep and was left out.".into());
            None
        }
    }
}

// ---------------------------------------------------------------- shapes-extra helpers

pub fn read_origin(s: &Obj) -> Option<Value> {
    match s.get("origin") {
        Some(Value::String(o)) if !o.is_empty() => Some(Value::String(slice(o, 200))),
        _ => None,
    }
}

fn clampv(v: Option<&Value>, d: f64, lo: f64, hi: f64) -> f64 {
    clamp(num(v, d), lo, hi)
}

fn is_hex_colour(s: &str) -> bool {
    // /^#[0-9a-f]{3,8}$/i
    s.strip_prefix('#').map(|h| (3..=8).contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or(false)
}

fn colour(v: Option<&Value>, d: &str) -> String {
    match string(v) {
        Some(s) if is_hex_colour(s) => s.to_string(),
        _ => d.to_string(),
    }
}

fn read_transform(t: Option<&Value>) -> Value {
    let o = obj(t);
    let g = |k: &str, d: f64| n(num(o.and_then(|o| o.get(k)), d));
    Value::Object(make(vec![("x", g("x", 0.0)), ("y", g("y", 0.0)), ("scaleX", g("scaleX", 1.0)), ("scaleY", g("scaleY", 1.0)), ("rotation", g("rotation", 0.0)), ("skew", g("skew", 0.0))]))
}

// ---------------------------------------------------------------- gradients

fn clamp01(v: f64) -> f64 {
    if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
}

fn is_pt(v: Option<&Value>) -> bool {
    match obj(v) {
        Some(o) => fin(o.get("x")).is_some() && fin(o.get("y")).is_some(),
        None => false,
    }
}

fn read_gradient(raw: Option<&Value>) -> Option<Value> {
    let r = obj(raw)?;
    let kind = string(r.get("kind"))?;
    if !matches!(kind, "linear" | "radial" | "angular" | "diamond") {
        return None;
    }
    if !is_pt(r.get("from")) || !is_pt(r.get("to")) {
        return None;
    }
    let stops_raw = arr(r.get("stops"))?;
    let mut stops: Vec<(f64, String)> = stops_raw
        .iter()
        .filter_map(|s| {
            let o = obj(Some(s))?;
            let at = fin(o.get("at"))?;
            let c = string(o.get("color"))?;
            Some((clamp01(at), c.to_string()))
        })
        .collect();
    if stops.is_empty() {
        return None;
    }
    stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let pt = |k: &str| {
        let o = obj(r.get(k)).unwrap();
        Value::Object(make(vec![("x", n(num(o.get("x"), 0.0))), ("y", n(num(o.get("y"), 0.0)))]))
    };
    Some(Value::Object(make(vec![
        ("kind", Value::String(kind.to_string())),
        ("stops", Value::Array(stops.into_iter().map(|(at, c)| Value::Object(make(vec![("at", n(at)), ("color", Value::String(c))]))).collect())),
        ("from", pt("from")),
        ("to", pt("to")),
    ])))
}

pub fn clean_gradients(s: &mut Obj) {
    let keys: &[&str] = match string(s.get("type")) {
        Some("fill") => &["gradient"],
        Some("path") => &["fillGradient", "strokeGradient"],
        _ => &[],
    };
    for k in keys {
        if !s.contains_key(*k) {
            continue;
        }
        match read_gradient(s.get(*k)) {
            Some(g) => {
                s.insert(k.to_string(), g);
            }
            None => {
                s.shift_remove(*k);
            }
        }
    }
}

/// A stroke, fill or path's `axes` (the turn and slant its box lies along, `{rotation, skew}` in degrees) read as it can be: two finite
/// numbers with the skew short of a right angle, and nothing else kept. Absent, upright or unreadable axes are no field at all, so such a
/// file reads as it always did.
pub fn clean_axes(s: &mut Obj) {
    let Some(raw) = s.shift_remove("axes") else { return };
    let o = obj(Some(&raw));
    let (r, k) = (o.and_then(|o| fin(o.get("rotation"))), o.and_then(|o| fin(o.get("skew"))));
    let (r, k) = (r.unwrap_or(0.0), k.unwrap_or(0.0));
    if o.is_none() || k.abs() >= 89.0 || (r.abs() < 1e-6 && k.abs() < 1e-6) {
        return;
    }
    s.insert("axes".into(), Value::Object(make(vec![("rotation", n(r)), ("skew", n(k))])));
}

pub fn clean_origin(s: &mut Obj) {
    if !s.contains_key("origin") {
        return;
    }
    let o = read_origin(s);
    s.shift_remove("origin");
    if let Some(o) = o {
        s.insert("origin".into(), o);
    }
}

// ---------------------------------------------------------------- trim

fn trim_active(start: f64, end: f64, offset: Option<f64>) -> bool {
    let s = clamp(start, 0.0, 100.0) / 100.0;
    let e = clamp(end, 0.0, 100.0) / 100.0;
    let (lo, hi) = (s.min(e), s.max(e));
    hi - lo < 1.0 - 1e-9 || offset.map(|o| o.abs() > 1e-9).unwrap_or(false)
}

pub fn clean_trim(raw: Option<&Value>) -> Option<Value> {
    let r = obj(raw)?;
    let start = fin(r.get("start")).map(|v| clamp(v, 0.0, 100.0)).unwrap_or(0.0);
    let end = fin(r.get("end")).map(|v| clamp(v, 0.0, 100.0)).unwrap_or(100.0);
    let offset = fin(r.get("offset")).map(|v| clamp(v, -1000.0, 1000.0)).unwrap_or(0.0);
    if !trim_active(start, end, Some(offset)) {
        return None;
    }
    let mut out = make(vec![("start", n(start)), ("end", n(end)), ("offset", n(offset))]);
    if string(r.get("order")) == Some("inOrder") {
        out.insert("order".into(), Value::String("inOrder".into()));
    }
    Some(Value::Object(out))
}

// ---------------------------------------------------------------- line style

fn clean_widths(w: &[Value]) -> Option<Vec<Value>> {
    if w.is_empty() {
        return None;
    }
    let mut ok: Vec<(f64, f64)> = w
        .iter()
        .filter_map(|s| {
            let o = obj(Some(s))?;
            let at = fin(o.get("at"))?;
            let ww = fin(o.get("w"))?;
            Some((at.max(0.0).min(1.0), ww.max(0.0).min(8.0)))
        })
        .collect();
    if ok.is_empty() {
        return None;
    }
    ok.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    ok.truncate(64);
    Some(ok.into_iter().map(|(at, w)| Value::Object(make(vec![("at", n(at)), ("w", n(w))]))).collect())
}

/// `dashPx({ dash, width: 1 })` is not null.
fn dash_usable(dash: &[Value]) -> bool {
    let mut d: Vec<f64> = dash.iter().filter_map(|v| fin(Some(v))).filter(|v| *v >= 0.0).collect();
    if d.is_empty() {
        return false;
    }
    if d.len() % 2 == 1 {
        let c = d.clone();
        d.extend(c);
    }
    d.iter().sum::<f64>() >= 0.05
}

pub fn clean_stroke_style(st: &mut Obj) {
    let dash = arr(st.get("dash")).cloned();
    match &dash {
        Some(d) if dash_usable(d) => {
            let kept: Vec<Value> = d.iter().filter(|v| fin(Some(v)).map(|f| f >= 0.0).unwrap_or(false)).take(12).cloned().collect();
            st.insert("dash".into(), Value::Array(kept));
        }
        _ => {
            st.shift_remove("dash");
        }
    }
    if fin(st.get("dashOffset")).is_none() || !st.contains_key("dash") {
        st.shift_remove("dashOffset");
    }
    let is_arrow = |v: Option<&Value>| matches!(string(v), Some("triangle" | "open" | "dot" | "bar"));
    if !is_arrow(st.get("arrowStart")) {
        st.shift_remove("arrowStart");
    }
    if !is_arrow(st.get("arrowEnd")) {
        st.shift_remove("arrowEnd");
    }
    match fin(st.get("arrowSize")) {
        Some(sz) if sz > 0.0 && (st.contains_key("arrowStart") || st.contains_key("arrowEnd")) => {
            st.insert("arrowSize".into(), n(sz.min(30.0)));
        }
        _ => {
            st.shift_remove("arrowSize");
        }
    }
    let w = arr(st.get("widths")).and_then(|w| clean_widths(w));
    match w {
        Some(w) => {
            st.insert("widths".into(), Value::Array(w));
        }
        None => {
            st.shift_remove("widths");
        }
    }
    match clean_trim(st.get("trim")) {
        Some(t) => {
            st.insert("trim".into(), t);
        }
        None => {
            st.shift_remove("trim");
        }
    }
}

/// A path shape whose outline has dashes, arrow heads or widths that make no sense gets them taken out.
pub fn clean_line_style(s: &mut Obj) {
    let ty = string(s.get("type")).map(|t| t.to_string());
    if ty.as_deref() == Some("stroke") {
        if let Some(Value::Object(brush)) = s.get("brush") {
            if brush.contains_key("tip") {
                let mut b = brush.clone();
                let tip = b.shift_remove("tip");
                if let Some(clean) = read_tip(tip.as_ref()) {
                    b.insert("tip".into(), clean);
                }
                s.insert("brush".into(), Value::Object(b));
            }
        }
    }
    if ty.as_deref() == Some("stroke") && s.contains_key("trim") {
        let t = s.shift_remove("trim");
        if let Some(clean) = clean_trim(t.as_ref()) {
            s.insert("trim".into(), clean);
        }
        return;
    }
    if ty.as_deref() != Some("path") {
        return;
    }
    if let Some(Value::Object(st)) = s.get("stroke") {
        let mut st = st.clone();
        clean_stroke_style(&mut st);
        s.insert("stroke".into(), Value::Object(st));
    }
}

// ---------------------------------------------------------------- brush tips

const MEDIA: [&str; 9] = ["vine-charcoal", "compressed-charcoal", "chalk", "soft-pastel", "oil-pastel", "crayon", "sketch-pencil", "soft-pencil", "colour-pencil"];
const PAPERS: [&str; 5] = ["smooth", "fine", "medium", "laid", "rough"];
const TIP_KINDS: [&str; 8] = ["chalk", "charcoal", "watercolour", "stamp", "nib", "along", "edged", "bristle"];
const STAMP_SHAPES: [&str; 8] = ["dot", "leaf", "star", "diamond", "dash", "heart", "paw", "custom"];
const STAMP_ANGLES: [&str; 3] = ["follow", "upright", "random"];

fn tnum(v: Option<&Value>, lo: f64, hi: f64) -> Option<f64> {
    fin(v).map(|f| hi.min(lo.max(f)))
}

fn read_custom(raw: Option<&Value>, max_points: usize, max_rings: usize, digits: f64) -> Option<Value> {
    let rings = arr(raw)?;
    let mut out = Vec::new();
    let mut points = 0usize;
    for ring in rings.iter().take(max_rings) {
        let Value::Array(ring) = ring else { continue };
        if ring.len() < 6 || ring.len() % 2 == 1 {
            continue;
        }
        if points + ring.len() / 2 > max_points {
            break;
        }
        let mut r = Vec::new();
        for v in ring {
            match tnum(Some(v), -2.0, 2.0) {
                Some(f) => r.push(n(round(f * digits) / digits)),
                None => break,
            }
        }
        if r.len() != ring.len() {
            continue;
        }
        points += r.len() / 2;
        out.push(Value::Array(r));
    }
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

pub fn read_tip(raw: Option<&Value>) -> Option<Value> {
    let r = obj(raw)?;
    let kind = string(r.get("kind"))?;
    if !TIP_KINDS.contains(&kind) {
        return None;
    }
    let mut tip = make(vec![("kind", Value::String(kind.to_string()))]);
    let put = |tip: &mut Obj, k: &str, v: Option<f64>| {
        if let Some(v) = v {
            tip.insert(k.into(), n(v));
        }
    };
    put(&mut tip, "amount", tnum(r.get("amount"), 0.0, 1.0));
    put(&mut tip, "grain", tnum(r.get("grain"), 0.5, 3.0));
    if (kind == "chalk" || kind == "charcoal") && string(r.get("dry")).map(|d| MEDIA.contains(&d)).unwrap_or(false) {
        tip.insert("dry".into(), r["dry"].clone());
        if string(r.get("paper")).map(|d| PAPERS.contains(&d)).unwrap_or(false) {
            tip.insert("paper".into(), r["paper"].clone());
        }
        put(&mut tip, "streak", tnum(r.get("streak"), 0.0, 1.0));
    }
    if kind == "stamp" {
        if let Some(s) = string(r.get("shape")).filter(|s| STAMP_SHAPES.contains(s)) {
            tip.insert("shape".into(), Value::String(s.to_string()));
        }
        put(&mut tip, "spacing", tnum(r.get("spacing"), 0.2, 4.0));
        put(&mut tip, "jitter", tnum(r.get("jitter"), 0.0, 1.0));
        if let Some(s) = string(r.get("angle")).filter(|s| STAMP_ANGLES.contains(s)) {
            tip.insert("angle".into(), Value::String(s.to_string()));
        }
        put(&mut tip, "scatter", tnum(r.get("scatter"), 0.0, 2.0));
        let custom = read_custom(r.get("custom"), 90, 8, 1000.0);
        if let Some(c) = &custom {
            tip.insert("custom".into(), c.clone());
        }
        if string(tip.get("shape")) == Some("custom") && custom.is_none() {
            tip.shift_remove("shape");
        }
        put(&mut tip, "turn", tnum(r.get("turn"), 0.0, 1.0));
        if is_true(r.get("fixedSize")) {
            tip.insert("fixedSize".into(), Value::Bool(true));
        }
        put(&mut tip, "gapVary", tnum(r.get("gapVary"), 0.0, 1.0));
    }
    if kind == "nib" {
        put(&mut tip, "roundness", tnum(r.get("roundness"), 0.05, 1.0));
        put(&mut tip, "nibAngle", tnum(r.get("nibAngle"), -90.0, 90.0).map(round));
        if is_true(r.get("flat")) {
            tip.insert("flat".into(), Value::Bool(true));
        }
        if let Some(s) = string(r.get("angle")).filter(|s| STAMP_ANGLES.contains(s)) {
            tip.insert("angle".into(), Value::String(s.to_string()));
        }
    }
    if kind == "along" || kind == "edged" {
        let custom = read_custom(r.get("custom"), 240, 12, 10000.0)?;
        tip.insert("custom".into(), custom);
        if kind == "along" {
            if let Some(f) = string(r.get("fit")).filter(|f| *f == "repeat" || *f == "stretch") {
                tip.insert("fit".into(), Value::String(f.to_string()));
            }
        }
        if kind == "edged" {
            if let Some(pr) = obj(r.get("pieces")) {
                let mut pieces = Obj::new();
                for k in ["start", "end", "inner", "outer"] {
                    if let Some(rings) = read_custom(pr.get(k), 240, 12, 10000.0) {
                        pieces.insert(k.into(), rings);
                    }
                }
                if !pieces.is_empty() {
                    tip.insert("pieces".into(), Value::Object(pieces));
                }
            }
        }
    }
    if kind == "bristle" {
        put(&mut tip, "count", tnum(r.get("count"), 3.0, 60.0).map(round));
        put(&mut tip, "stiffness", tnum(r.get("stiffness"), 0.0, 1.0));
        put(&mut tip, "body", tnum(r.get("body"), -1.0, 1.0));
        put(&mut tip, "tone", tnum(r.get("tone"), 0.0, 1.0));
    }
    if let Some(m) = tnum(r.get("matte"), 0.0, 1.0) {
        if m != 0.0 {
            tip.insert("matte".into(), n(m));
        }
    }
    if kind == "stamp" || kind == "bristle" {
        put(&mut tip, "seed", tnum(r.get("seed"), 1.0, 2147483647.0).map(round));
    }
    Some(Value::Object(tip))
}

// ---------------------------------------------------------------- repeat

const MAX_REPEAT: f64 = 400.0;

/// `Math.round(x) || 1`
fn round_or_1(x: f64) -> f64 {
    let r = round(x);
    if r == 0.0 || r.is_nan() { 1.0 } else { r }
}

pub fn clean_repeat(raw: Option<&Value>) -> Option<Value> {
    let r = obj(raw)?;
    let pos = |v: Option<&Value>, d: f64| fin(v).map(|f| clamp(f, -100000.0, 100000.0)).unwrap_or(d);
    match string(r.get("kind")) {
        Some("grid") => {
            let cols = clamp(round_or_1(num(r.get("cols"), 1.0)), 1.0, MAX_REPEAT);
            let rows = clamp(round_or_1(num(r.get("rows"), 1.0)), 1.0, 1.0f64.max((MAX_REPEAT / cols).floor()));
            Some(Value::Object(make(vec![("kind", "grid".into()), ("cols", n(cols)), ("rows", n(rows)), ("dx", n(pos(r.get("dx"), 0.0))), ("dy", n(pos(r.get("dy"), 0.0)))])))
        }
        Some("ring") => {
            let count = clamp(round_or_1(num(r.get("count"), 1.0)), 1.0, MAX_REPEAT);
            let mut out = make(vec![("kind", "ring".into()), ("count", n(count)), ("cx", n(pos(r.get("cx"), 0.0))), ("cy", n(pos(r.get("cy"), 0.0)))]);
            if let Some(sw) = fin(r.get("sweep")) {
                if sw != 360.0 {
                    out.insert("sweep".into(), n(clamp(sw, -360.0, 360.0)));
                }
            }
            if is_false(r.get("turn")) {
                out.insert("turn".into(), Value::Bool(false));
            }
            Some(Value::Object(out))
        }
        Some("mirror") => {
            let mut out = make(vec![("kind", "mirror".into()), ("x", n(pos(r.get("x"), 0.0))), ("y", n(pos(r.get("y"), 0.0)))]);
            if is_true(r.get("point")) {
                out.insert("point".into(), Value::Bool(true));
            } else if let Some(a) = fin(r.get("angle")) {
                let m = ((a % 180.0) + 180.0) % 180.0;
                if m != 90.0 {
                    out.insert("angle".into(), n(m));
                }
            }
            Some(Value::Object(out))
        }
        _ => None,
    }
}

/// Shapes that can carry a repeat: the drawn kinds, text and symbols.
fn can_repeat(s: &Obj) -> bool {
    matches!(string(s.get("type")), Some("stroke" | "fill" | "path" | "instance" | "text"))
}

/// The shape with the repeat it was saved with, when it is one that can repeat and the repeat reads as one.
pub fn with_repeat(shape: &mut Obj, raw: &Obj) {
    if !raw.contains_key("repeat") && !shape.contains_key("repeat") {
        return;
    }
    shape.shift_remove("repeat");
    if can_repeat(shape) {
        if let Some(r) = clean_repeat(raw.get("repeat")) {
            shape.insert("repeat".into(), r);
        }
    }
}

// ---------------------------------------------------------------- text and particles

fn read_point(p: Option<&Value>) -> Option<Obj> {
    let o = obj(p)?;
    let (x, y) = (fin(o.get("x"))?, fin(o.get("y"))?);
    Some(make(vec![("x", n(x)), ("y", n(y))]))
}

fn read_on_path(o: Option<&Value>) -> Option<Value> {
    let o = obj(o)?;
    let curve = obj(o.get("curve"))?;
    let pts = arr(curve.get("points"))?;
    if pts.len() < 2 || pts.len() > 5000 {
        return None;
    }
    let mut points = Vec::new();
    for raw in pts {
        let mut pt = read_point(Some(raw))?;
        let ro = obj(Some(raw))?;
        if let (Some(c1), Some(c2)) = (read_point(ro.get("c1")), read_point(ro.get("c2"))) {
            pt.insert("c1".into(), Value::Object(c1));
            pt.insert("c2".into(), Value::Object(c2));
        }
        points.push(Value::Object(pt));
    }
    let mut out = make(vec![("curve", Value::Object(make(vec![("points", Value::Array(points)), ("closed", Value::Bool(is_true(curve.get("closed"))))])))]);
    if let Some(s) = string(o.get("source")).filter(|s| !s.is_empty()) {
        out.insert("source".into(), Value::String(slice(s, 200)));
    }
    if string(o.get("side")) == Some("inside") {
        out.insert("side".into(), "inside".into());
    }
    if is_true(o.get("flip")) {
        out.insert("flip".into(), Value::Bool(true));
    }
    let start = clampv(o.get("start"), 0.0, 0.0, 1.0);
    if start != 0.0 {
        out.insert("start".into(), n(start));
    }
    let offset = clampv(o.get("offset"), 0.0, -5000.0, 5000.0);
    if offset != 0.0 {
        out.insert("offset".into(), n(offset));
    }
    Some(Value::Object(out))
}

const TEXT_ANIMS: [&str; 6] = ["fade", "slide", "scale", "rotate", "typewriter", "wave"];

fn read_animator(a: &Value) -> Option<Value> {
    let a = obj(Some(a))?;
    let id = string(a.get("id"))?;
    let kind = string(a.get("kind")).filter(|k| TEXT_ANIMS.contains(k))?;
    let by = match string(a.get("by")) {
        Some(b @ ("word" | "line")) => b,
        _ => "letter",
    };
    let mut out = make(vec![
        ("id", Value::String(id.to_string())),
        ("kind", kind.into()),
        ("by", by.into()),
        ("start", n(round(clampv(a.get("start"), 0.0, -100000.0, 100000.0)))),
        ("duration", n(1.0f64.max(round(clampv(a.get("duration"), 10.0, 1.0, 100000.0))))),
        ("stagger", n(clampv(a.get("stagger"), 2.0, 0.0, 10000.0))),
        ("amount", n(clampv(a.get("amount"), 0.0, -100000.0, 100000.0))),
    ]);
    if string(a.get("direction")) == Some("out") {
        out.insert("direction".into(), "out".into());
    }
    if let Some(o @ ("backward" | "middle" | "random")) = string(a.get("order")) {
        out.insert("order".into(), o.into());
    }
    if let Some(an) = fin(a.get("angle")) {
        out.insert("angle".into(), n(an));
    }
    if is_easing(a.get("ease")) {
        out.insert("ease".into(), a["ease"].clone());
    }
    if let Some(sd) = fin(a.get("seed")) {
        out.insert("seed".into(), n(sd));
    }
    if is_false(a.get("on")) {
        out.insert("on".into(), Value::Bool(false));
    }
    Some(Value::Object(out))
}

/// The stretches of a text with a look of their own (`parts`): in order, never overlapping, each with at least one thing of its own.
/// None when there are none.
pub fn read_text_parts(v: Option<&Value>) -> Option<Value> {
    const MOST: usize = 5000;
    let mut out: Vec<Value> = Vec::new();
    let mut after = 0.0;
    for p in arr(v)?.iter().filter_map(|p| obj(Some(p))).take(MOST) {
        let at = |k: &str| fin(p.get(k)).filter(|x| *x >= 0.0 && x.fract() == 0.0);
        let (Some(from), Some(to)) = (at("from"), at("to")) else { continue };
        if from >= to || from < after {
            continue;
        }
        let mut o = make(vec![("from", n(from)), ("to", n(to))]);
        if let Some(f) = string(p.get("font")).filter(|f| !trim(f).is_empty()) {
            o.insert("font".into(), Value::String(slice(f, 120)));
        }
        for (k, lo, hi) in [("size", 0.5, 5000.0), ("weight", 100.0, 900.0), ("scale", 1.0, 64.0), ("stretch", 50.0, 200.0)] {
            if let Some(x) = fin(p.get(k)) {
                o.insert(k.into(), n(x.clamp(lo, hi)));
            }
        }
        for k in ["italic", "bold"] {
            if let Some(b) = p.get(k).and_then(Value::as_bool) {
                o.insert(k.into(), Value::Bool(b));
            }
        }
        if let Some(c) = string(p.get("color")).filter(|c| is_hex_colour(c)) {
            o.insert("color".into(), Value::String(c.to_string()));
        }
        if o.len() > 2 {
            after = to;
            out.push(Value::Object(o));
        }
    }
    (!out.is_empty()).then_some(Value::Array(out))
}

pub fn read_text_shape(s: &Obj) -> Option<Obj> {
    let id = string(s.get("id"))?;
    let text = string(s.get("text"))?;
    let on_path = read_on_path(s.get("onPath"));
    let animators: Vec<Value> = arr(s.get("animators")).map(|a| a.iter().filter_map(read_animator).collect()).unwrap_or_default();
    let mut out = make(vec![("id", Value::String(id.to_string()))]);
    if let Some(o) = read_origin(s) {
        out.insert("origin".into(), o);
    }
    if let Some(g) = string(s.get("group")) {
        out.insert("group".into(), g.into());
    }
    out.insert("type".into(), "text".into());
    out.insert("text".into(), Value::String(slice(text, 20000)));
    let font = match string(s.get("font")) {
        Some(f) if !trim(f).is_empty() => slice(f, 120),
        _ => "Nunito".to_string(),
    };
    out.insert("font".into(), Value::String(font));
    out.insert("size".into(), n(clampv(s.get("size"), 48.0, 0.5, 5000.0)));
    out.insert("weight".into(), n(round(clampv(s.get("weight"), 400.0, 100.0, 900.0))));
    if is_true(s.get("italic")) {
        out.insert("italic".into(), Value::Bool(true));
    }
    // How wide a face of the family (optional: missing is normal, 100).
    let stretch = clampv(s.get("stretch"), 100.0, 50.0, 200.0);
    if stretch != 100.0 {
        out.insert("stretch".into(), n(stretch));
    }
    out.insert("color".into(), Value::String(colour(s.get("color"), "#000000")));
    out.insert("align".into(), match string(s.get("align")) { Some(a @ ("center" | "right")) => a.into(), _ => "left".into() });
    out.insert("lineHeight".into(), n(clampv(s.get("lineHeight"), 1.2, 0.3, 10.0)));
    out.insert("letterSpacing".into(), n(clampv(s.get("letterSpacing"), 0.0, -500.0, 5000.0)));
    out.insert("opacity".into(), n(clampv(s.get("opacity"), 1.0, 0.0, 1.0)));
    // An outline round the letters (optional: none when it is missing or 0 wide).
    let ow = clampv(s.get("outlineWidth"), 0.0, 0.0, 500.0);
    if ow > 0.0 {
        out.insert("outlineWidth".into(), n(ow));
        out.insert("outlineColor".into(), Value::String(colour(s.get("outlineColor"), "#000000")));
    }
    out.insert("transform".into(), read_transform(s.get("transform")));
    if !animators.is_empty() {
        out.insert("animators".into(), Value::Array(animators));
    }
    if let Some(o) = on_path {
        out.insert("onPath".into(), o);
    }
    if let Some(p) = read_text_parts(s.get("parts")) {
        out.insert("parts".into(), p);
    }
    Some(out)
}

/// `emitter` is part of the preset table but the reader does not use it (a file's own emitter wins).
#[allow(dead_code)]
struct Preset {
    id: &'static str,
    emitter: &'static str,
    width: f64,
    height: f64,
    rate: f64,
    burst: f64,
    life: f64,
    variance: f64,
    speed: f64,
    direction: f64,
    spread: f64,
    gravity: f64,
    wind: f64,
    drag: f64,
    size_start: f64,
    size_end: f64,
    color_start: &'static str,
    color_end: &'static str,
    opacity_start: f64,
    opacity_end: f64,
    spin: f64,
    sprite: &'static str,
}

const BASE: Preset = Preset { id: "", emitter: "point", width: 0.0, height: 0.0, rate: 20.0, burst: 0.0, life: 1.5, variance: 0.4, speed: 80.0, direction: -90.0, spread: 30.0, gravity: 0.0, wind: 0.0, drag: 0.0, size_start: 8.0, size_end: 2.0, color_start: "#ffffff", color_end: "#ffffff", opacity_start: 1.0, opacity_end: 0.0, spin: 0.0, sprite: "dot" };

fn presets() -> [Preset; 6] {
    [
        Preset { id: "sparkle", rate: 0.0, burst: 36.0, life: 0.9, variance: 0.5, speed: 260.0, spread: 180.0, drag: 3.0, size_start: 16.0, size_end: 2.0, color_start: "#fff6a8", color_end: "#ff9ad5", spin: 180.0, sprite: "spark", ..BASE },
        Preset { id: "smoke", emitter: "line", width: 24.0, rate: 14.0, life: 3.0, variance: 0.4, speed: 50.0, spread: 14.0, wind: 10.0, drag: 0.4, size_start: 22.0, size_end: 90.0, color_start: "#9a9aa6", color_end: "#d9d9e0", opacity_start: 0.55, opacity_end: 0.0, spin: 20.0, sprite: "soft", ..BASE },
        Preset { id: "rain", emitter: "line", width: 800.0, rate: 160.0, life: 1.2, variance: 0.2, speed: 700.0, direction: 90.0, spread: 3.0, wind: 30.0, size_start: 2.0, size_end: 2.0, color_start: "#9fc7ff", color_end: "#9fc7ff", opacity_start: 0.7, opacity_end: 0.7, sprite: "streak", ..BASE },
        Preset { id: "snow", emitter: "line", width: 800.0, rate: 26.0, life: 8.0, variance: 0.5, speed: 60.0, direction: 90.0, spread: 10.0, wind: 4.0, size_start: 9.0, size_end: 9.0, color_start: "#ffffff", color_end: "#eaf4ff", opacity_start: 0.95, opacity_end: 0.95, spin: 40.0, sprite: "flake", ..BASE },
        Preset { id: "confetti", rate: 0.0, burst: 90.0, life: 3.0, variance: 0.5, speed: 520.0, spread: 40.0, gravity: 420.0, drag: 1.6, size_start: 12.0, size_end: 12.0, color_start: "#ff5d8f", color_end: "#3ec7ff", opacity_start: 1.0, opacity_end: 1.0, spin: 540.0, sprite: "confetti", ..BASE },
        Preset { id: "dust", emitter: "area", width: 600.0, height: 400.0, rate: 6.0, life: 6.0, variance: 0.6, speed: 6.0, spread: 180.0, size_start: 3.0, size_end: 3.0, color_start: "#fff1c9", color_end: "#fff1c9", opacity_start: 0.8, opacity_end: 0.0, sprite: "soft", ..BASE },
    ]
}

const SPRITES: [&str; 9] = ["dot", "soft", "square", "star", "spark", "streak", "confetti", "flake", "symbol"];

pub fn read_particles_shape(s: &Obj) -> Option<Obj> {
    let id = string(s.get("id"))?;
    let all = presets();
    let want = string(s.get("preset"));
    let d = all.iter().find(|p| Some(p.id) == want).unwrap_or(&all[0]);
    let sprite = match string(s.get("sprite")) {
        Some(sp) if SPRITES.contains(&sp) => sp,
        _ => d.sprite,
    };
    let mut out = make(vec![("id", Value::String(id.to_string()))]);
    if let Some(o) = read_origin(s) {
        out.insert("origin".into(), o);
    }
    if let Some(g) = string(s.get("group")) {
        out.insert("group".into(), g.into());
    }
    let c = |k: &str, dv: f64, lo: f64, hi: f64| n(clampv(s.get(k), dv, lo, hi));
    out.insert("type".into(), "particles".into());
    out.insert("transform".into(), read_transform(s.get("transform")));
    out.insert("emitter".into(), match string(s.get("emitter")) { Some(e @ ("line" | "area")) => e.into(), _ => "point".into() });
    out.insert("width".into(), c("width", d.width, 0.0, 100000.0));
    out.insert("height".into(), c("height", d.height, 0.0, 100000.0));
    out.insert("rate".into(), c("rate", d.rate, 0.0, 5000.0));
    out.insert("burst".into(), n(round(clampv(s.get("burst"), d.burst, 0.0, 20000.0))));
    out.insert("emitFor".into(), c("emitFor", 0.0, 0.0, 100000.0));
    if is_true(s.get("prewarm")) {
        out.insert("prewarm".into(), Value::Bool(true));
    }
    if is_true(s.get("stretchFlight")) {
        out.insert("stretchFlight".into(), Value::Bool(true));
    }
    out.insert("life".into(), c("life", d.life, 0.02, 600.0));
    out.insert("variance".into(), c("variance", d.variance, 0.0, 1.0));
    out.insert("speed".into(), c("speed", d.speed, 0.0, 100000.0));
    out.insert("direction".into(), n(num(s.get("direction"), d.direction)));
    out.insert("spread".into(), c("spread", d.spread, 0.0, 180.0));
    out.insert("gravity".into(), c("gravity", d.gravity, -100000.0, 100000.0));
    out.insert("wind".into(), c("wind", d.wind, -100000.0, 100000.0));
    out.insert("drag".into(), c("drag", d.drag, 0.0, 50.0));
    if let Some(w) = fin(s.get("wobble")).filter(|w| *w > 0.0) {
        out.insert("wobble".into(), n(w.min(10000.0)));
    }
    out.insert("sizeStart".into(), c("sizeStart", d.size_start, 0.0, 10000.0));
    out.insert("sizeEnd".into(), c("sizeEnd", d.size_end, 0.0, 10000.0));
    out.insert("colorStart".into(), Value::String(colour(s.get("colorStart"), d.color_start)));
    out.insert("colorEnd".into(), Value::String(colour(s.get("colorEnd"), d.color_end)));
    if string(s.get("colorBy")) == Some("random") {
        out.insert("colorBy".into(), "random".into());
    }
    out.insert("opacityStart".into(), c("opacityStart", d.opacity_start, 0.0, 1.0));
    out.insert("opacityEnd".into(), c("opacityEnd", d.opacity_end, 0.0, 1.0));
    out.insert("spin".into(), c("spin", d.spin, -100000.0, 100000.0));
    out.insert("sprite".into(), sprite.into());
    if let Some(sy) = string(s.get("symbolId")) {
        out.insert("symbolId".into(), sy.into());
    }
    out.insert("seed".into(), n(round(num(s.get("seed"), 1.0))));
    if let Some(m) = fin(s.get("max")) {
        out.insert("max".into(), n(1.0f64.max(20000.0f64.min(round(m)))));
    }
    out.insert("opacity".into(), c("opacity", 1.0, 0.0, 1.0));
    if let Some(p) = string(s.get("preset")) {
        out.insert("preset".into(), Value::String(slice(p, 40)));
    }
    Some(out)
}

// ---------------------------------------------------------------- effects

struct Param {
    key: &'static str,
    colour: bool,
    num_default: f64,
    str_default: &'static str,
}

const fn pn(key: &'static str, d: f64) -> Param {
    Param { key, colour: false, num_default: d, str_default: "" }
}
const fn pc(key: &'static str, d: &'static str) -> Param {
    Param { key, colour: true, num_default: 0.0, str_default: d }
}

fn effect_params(kind: &str) -> Option<Vec<Param>> {
    Some(match kind {
        "blur" => vec![pn("radius", 4.0)],
        "glow" => vec![pc("color", "#ffd76a"), pn("size", 12.0), pn("strength", 1.0)],
        "shadow" => vec![pc("color", "#000000"), pn("opacity", 0.45), pn("x", 6.0), pn("y", 6.0), pn("softness", 6.0)],
        "adjust" => vec![pn("hue", 0.0), pn("saturation", 100.0), pn("brightness", 100.0), pn("contrast", 100.0)],
        "outline" => vec![pc("color", "#1d1b26"), pn("width", 3.0)],
        "pixelate" => vec![pn("size", 8.0)],
        "grain" => vec![pn("amount", 20.0), pn("size", 1.5), pn("colour", 0.0), pn("change", 1.0), pn("seed", 0.0)],
        "wave" => vec![pn("amount", 6.0), pn("length", 60.0), pn("phase", 0.0), pn("angle", 0.0), pn("ripple", 35.0)],
        "fringe" => vec![pn("distance", 4.0), pn("angle", 0.0)],
        "vignette" => vec![pn("amount", 45.0), pn("size", 65.0), pn("softness", 60.0), pc("color", "#000000")],
        "motionblur" => vec![pn("length", 16.0), pn("angle", 0.0), pn("trail", 0.0)],
        "tooth" => vec![pn("press", 80.0), pn("tooth", 100.0), pn("edge", 30.0), pn("soft", 42.0), pn("cover", 98.0), pn("streak", 35.0), pn("paper", 2.0), pn("grain", 1.0), pn("seed", 0.0)],
        _ => return None,
    })
}

pub const BLEND_MODES: [&str; 19] = [
    "normal", "multiply", "screen", "add", "overlay", "soft-light", "hard-light", "darken", "lighten", "color-dodge", "color-burn", "difference", "exclusion", "hue", "saturation", "color", "linear-dodge", "subtract", "divide",
];

fn is_blend_mode(v: Option<&Value>) -> bool {
    string(v).map(|s| BLEND_MODES.contains(&s) || s == "luminosity").unwrap_or(false)
}

/// `/^#[0-9a-f]{6}([0-9a-f]{2})?$/i`
pub fn is_hex68(s: &str) -> bool {
    s.strip_prefix('#').map(|h| (h.len() == 6 || h.len() == 8) && h.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or(false)
}

pub fn read_effects(raw: Option<&Value>) -> Option<Vec<Value>> {
    let list = arr(raw)?;
    let mut out: Vec<Value> = Vec::new();
    for e in list {
        let Some(e) = obj(Some(e)) else { continue };
        let Some(kind) = string(e.get("kind")) else { continue };
        let Some(params) = effect_params(kind) else { continue };
        let mut values = Obj::new();
        for p in &params {
            values.insert(p.key.into(), if p.colour { Value::String(p.str_default.into()) } else { n(p.num_default) });
        }
        let src = obj(e.get("values"));
        for p in &params {
            let v = src.and_then(|s| s.get(p.key));
            if !p.colour {
                if let Some(f) = fin(v) {
                    values.insert(p.key.into(), n(f));
                }
            } else if let Some(s) = string(v).filter(|s| is_hex68(s)) {
                values.insert(p.key.into(), Value::String(s.to_string()));
            }
        }
        // (frame, values) keys, one per frame, sorted
        let mut keys: Vec<(f64, Obj)> = Vec::new();
        if let Some(ks) = arr(e.get("keys")) {
            for k in ks {
                let Some(k) = obj(Some(k)) else { continue };
                let Some(frame) = fin(k.get("frame")) else { continue };
                let Some(kv_raw) = obj(k.get("values")) else { continue };
                let mut kv = Obj::new();
                for p in &params {
                    if !p.colour {
                        if let Some(f) = fin(kv_raw.get(p.key)) {
                            kv.insert(p.key.into(), n(f));
                        }
                    }
                }
                // keys.some(x => x.frame === Math.round(k.frame)): compares the stored (clamped) frame
                if !kv.is_empty() && !keys.iter().any(|(f, _)| *f == round(frame)) {
                    keys.push((0.0f64.max(round(frame)), kv));
                }
            }
        }
        keys.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let id = match string(e.get("id")) {
            Some(i) => i.to_string(),
            None => format!("fx{}", out.len()),
        };
        let mut fx = make(vec![("id", Value::String(id)), ("kind", kind.into())]);
        if is_false(e.get("on")) {
            fx.insert("on".into(), Value::Bool(false));
        }
        fx.insert("values".into(), Value::Object(values));
        if !keys.is_empty() {
            fx.insert("keys".into(), Value::Array(keys.into_iter().map(|(f, v)| Value::Object(make(vec![("frame", n(f)), ("values", Value::Object(v))]))).collect()));
        }
        out.push(Value::Object(fx));
    }
    if out.is_empty() { None } else { Some(out) }
}

/// A shape with its effects checked (keys left out: a shape's settings are the same on every frame).
pub fn with_shape_effects(shape: &mut Obj, raw: &Obj) {
    let fx = read_effects(raw.get("effects")).map(|list| {
        list.into_iter()
            .map(|e| {
                let eo = e.as_object().unwrap();
                if eo.contains_key("keys") {
                    let mut o = make(vec![("id", eo["id"].clone()), ("kind", eo["kind"].clone())]);
                    if is_false(eo.get("on")) {
                        o.insert("on".into(), Value::Bool(false));
                    }
                    o.insert("values".into(), eo["values"].clone());
                    Value::Object(o)
                } else {
                    e
                }
            })
            .collect::<Vec<_>>()
    });
    match fx {
        Some(fx) => {
            shape.insert("effects".into(), Value::Array(fx));
        }
        None => {
            shape.shift_remove("effects");
        }
    }
}

/// The look fields of a raw layer, to put on the layer being built.
pub fn read_layer_look(l: &Obj, out: &mut Obj) {
    if is_blend_mode(l.get("blend")) && string(l.get("blend")) != Some("normal") {
        out.insert("blend".into(), l["blend"].clone());
    }
    if let Some(fx) = read_effects(l.get("effects")) {
        out.insert("effects".into(), Value::Array(fx));
    }
    if is_true(l.get("clipToBelow")) {
        out.insert("clipToBelow".into(), Value::Bool(true));
    }
    if let Some(m @ ("show" | "hide")) = string(l.get("mask")) {
        out.insert("mask".into(), m.into());
    }
    if let Some(f) = string(l.get("folder")) {
        out.insert("folder".into(), f.into());
    }
}

/// How deep folders may go: far past what anyone makes by hand, so it only stops a damaged file from nesting for ever.
pub const MAX_FOLDER_DEPTH: usize = 100;

/// The folders artboards are in, checked the way layer folders are, with only what an artboard folder has: a name and where it sits.
pub fn read_board_folders(raw: Option<&Value>, boards: &mut [Obj]) -> Option<Value> {
    let Some(Value::Object(all)) = read_folders(raw, boards) else { return None };
    Some(Value::Object(
        all.into_iter()
            .map(|(id, f)| {
                let mut o = make(vec![("id", Value::String(id.clone())), ("name", Value::String(slice(string(f.get("name")).unwrap_or("Folder"), 120)))]);
                if let Some(p) = string(f.get("parent")) {
                    o.insert("parent".into(), p.into());
                }
                (id, Value::Object(o))
            })
            .collect(),
    ))
}

/// The folders, checked. Layers naming a folder that isn't there leave it.
pub fn read_folders(raw: Option<&Value>, layers: &mut [Obj]) -> Option<Value> {
    let mut folders: Vec<(String, Obj)> = Vec::new();
    let find = |folders: &Vec<(String, Obj)>, id: &str| folders.iter().position(|(k, _)| k == id);
    let raw_obj = obj(raw);
    if let Some(ro) = raw_obj {
        for (id, f) in ro {
            let Some(f) = obj(Some(f)) else { continue };
            let mut o = make(vec![
                ("id", Value::String(id.clone())),
                ("name", Value::String(string(f.get("name")).unwrap_or("Folder").to_string())),
                ("visible", Value::Bool(!is_false(f.get("visible")))),
                ("opacity", n(fin(f.get("opacity")).map(|v| v.max(0.0).min(1.0)).unwrap_or(1.0))),
            ]);
            if is_blend_mode(f.get("blend")) && string(f.get("blend")) != Some("normal") {
                o.insert("blend".into(), f["blend"].clone());
            }
            if let Some(fx) = read_effects(f.get("effects")) {
                o.insert("effects".into(), Value::Array(fx));
            }
            folders.push((id.clone(), o));
        }
        for (id, f) in ro {
            if let Some(i) = find(&folders, id) {
                if let Some(p) = string(obj(Some(f)).and_then(|f| f.get("parent"))) {
                    if p != id && find(&folders, p).is_some() {
                        folders[i].1.insert("parent".into(), p.into());
                    }
                }
            }
        }
        for start in 0..folders.len() {
            let mut seen: HashSet<String> = HashSet::new();
            seen.insert(folders[start].0.clone());
            let mut cur = start;
            let mut level = 1;
            while let Some(parent) = string(folders[cur].1.get("parent")).map(|s| s.to_string()) {
                if seen.contains(&parent) || level >= MAX_FOLDER_DEPTH {
                    folders[cur].1.shift_remove("parent");
                    break;
                }
                seen.insert(parent.clone());
                cur = find(&folders, &parent).unwrap();
                level += 1;
            }
        }
    }
    for l in layers.iter_mut() {
        if let Some(f) = string(l.get("folder")) {
            if !f.is_empty() && find(&folders, f).is_none() {
                l.shift_remove("folder");
            }
        }
    }
    // Folders nobody uses are dropped (a folder holding only folders is used).
    let mut used: HashSet<String> = HashSet::new();
    for l in layers.iter() {
        // folderChain: ancestors of the layer's folder, stopping at a missing folder or a loop
        let mut seen: HashSet<String> = HashSet::new();
        let mut cur = string(l.get("folder")).filter(|s| !s.is_empty()).and_then(|f| find(&folders, f));
        let mut count = 0;
        while let Some(i) = cur {
            let id = folders[i].0.clone();
            if seen.contains(&id) || count >= MAX_FOLDER_DEPTH {
                break;
            }
            seen.insert(id.clone());
            used.insert(id);
            count += 1;
            cur = string(folders[i].1.get("parent")).and_then(|p| find(&folders, p));
        }
    }
    folders.retain(|(id, _)| used.contains(id));
    let ids: HashSet<String> = folders.iter().map(|(k, _)| k.clone()).collect();
    for (_, f) in folders.iter_mut() {
        if let Some(p) = string(f.get("parent")) {
            if !ids.contains(p) {
                f.shift_remove("parent");
            }
        }
    }
    if folders.is_empty() {
        None
    } else {
        Some(Value::Object(folders.into_iter().map(|(k, v)| (k, Value::Object(v))).collect()))
    }
}

#[cfg(test)]
mod flat_nib_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_flat_nib_survives_opening_and_an_oval_one_stays_without_the_word() {
        let flat = read_tip(Some(&json!({"kind": "nib", "flat": true, "roundness": 1, "nibAngle": 0, "angle": "upright"}))).unwrap();
        assert_eq!(flat["flat"], json!(true));
        let oval = read_tip(Some(&json!({"kind": "nib", "roundness": 0.5}))).unwrap();
        assert!(oval.get("flat").is_none());
        let wrong = read_tip(Some(&json!({"kind": "nib", "flat": "yes"}))).unwrap();
        assert!(wrong.get("flat").is_none(), "only a true counts");
    }
}

#[cfg(test)]
mod text_outline_tests {
    use super::*;

    fn read(v: serde_json::Value) -> Obj {
        read_text_shape(v.as_object().unwrap()).unwrap()
    }

    #[test]
    fn a_text_outline_is_kept_cleaned_or_left_off() {
        let base = || serde_json::json!({"id": "t", "type": "text", "text": "Hi"});
        let mut v = base();
        v["outlineWidth"] = serde_json::json!(4);
        v["outlineColor"] = serde_json::json!("#123456");
        let o = read(v);
        assert_eq!((o["outlineWidth"].as_f64(), o["outlineColor"].as_str()), (Some(4.0), Some("#123456")));
        let o = read(base());
        assert!(o.get("outlineWidth").is_none() && o.get("outlineColor").is_none(), "older text has none");
        let mut v = base();
        v["outlineWidth"] = serde_json::json!(99999);
        v["outlineColor"] = serde_json::json!("not a colour");
        let o = read(v);
        assert_eq!((o["outlineWidth"].as_f64(), o["outlineColor"].as_str()), (Some(500.0), Some("#000000")));
        let mut v = base();
        v["outlineWidth"] = serde_json::json!(-3);
        assert!(read(v).get("outlineWidth").is_none());
    }
}

#[cfg(test)]
mod parts_and_folder_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_parts_are_checked_one_by_one() {
        let read = |v: Value| read_text_parts(Some(&v));
        let good = json!([{"from": 0, "to": 5, "font": "Lora", "size": 40}, {"from": 5, "to": 8, "weight": 700, "italic": true}]);
        assert_eq!(read(good.clone()), Some(good));
        let mixed = json!([
            {"from": 3, "to": 3, "size": 20}, {"from": -1, "to": 2, "size": 20}, {"from": 0.5, "to": 2, "size": 20}, "no", {"from": 0, "to": 2},
            {"from": 0, "to": 4, "size": 999999, "font": "  "}, {"from": 2, "to": 6, "size": 20}, {"from": 4, "to": 6, "scale": 0, "bold": true},
        ]);
        assert_eq!(read(mixed), Some(json!([{"from": 0, "to": 4, "size": 5000}, {"from": 4, "to": 6, "scale": 1, "bold": true}])), "empty, broken and overlapping ones go, and sizes are clamped");
        assert_eq!(read(json!([{"from": 0, "to": 2}])), None);
        assert_eq!(read_text_parts(None), None);
        // A colour of its own is kept; one that isn't a colour is left out.
        let coloured = json!([{"from": 0, "to": 3, "color": "#ff0000"}, {"from": 3, "to": 5, "color": "red"}]);
        assert_eq!(read(coloured), Some(json!([{"from": 0, "to": 3, "color": "#ff0000"}])));
    }

    #[test]
    fn artboard_folders_keep_a_name_and_a_place_and_the_unused_go() {
        let board = |id: &str, f: &str| make(vec![("id", id.into()), ("folder", f.into())]);
        let mut boards = vec![board("a", "in"), board("b", "gone")];
        let raw = json!({"out": {"name": "Hero", "opacity": 0.5}, "in": {"name": "Walk", "parent": "out"}, "empty": {"name": "Empty"}});
        let got = read_board_folders(Some(&raw), &mut boards);
        assert_eq!(got, Some(json!({"out": {"id": "out", "name": "Hero"}, "in": {"id": "in", "name": "Walk", "parent": "out"}})));
        assert!(boards[0].contains_key("folder") && !boards[1].contains_key("folder"), "a folder that isn't there is left");
    }

    #[test]
    fn folders_nest_far_past_eight_levels() {
        let mut raw = serde_json::Map::new();
        for i in 0..30 {
            raw.insert(format!("f{i}"), if i == 0 { json!({"name": "F"}) } else { json!({"name": "F", "parent": format!("f{}", i - 1)}) });
        }
        let mut layers = vec![make(vec![("id", "l".into()), ("folder", "f29".into())])];
        let got = read_folders(Some(&Value::Object(raw)), &mut layers).unwrap();
        assert_eq!(got.as_object().unwrap().len(), 30);
        assert_eq!(got["f29"]["parent"], json!("f28"));
    }
}
