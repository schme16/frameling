//! A draw list: how a plugin shows something without ever touching a canvas (`src/plugins/drawlist.ts`). It sends a plain list of shapes
//! (lines, boxes, ellipses, polygons, paths, text); Frameling checks it and draws it itself, on the canvas as a guide, or turns it into
//! ordinary shapes in the drawing. This is the checking, and the pure parts (handles, dashes, snap lines).

use serde_json::{json, Map, Value};

use crate::js::{fin as fin_any, is_colour8, num, round};

pub const MAX_ITEMS: usize = 1000;
pub const MAX_POINTS: usize = 20000;
pub const MAX_TEXTS: usize = 100;
pub const MAX_HANDLES: usize = 50;
pub const COORD: f64 = 1_000_000.0;

fn fin(v: Option<&Value>) -> Option<f64> {
    fin_any(v).filter(|n| n.abs() <= COORD)
}

fn style(o: &Map<String, Value>) -> Vec<(&'static str, Value)> {
    let mut s: Vec<(&'static str, Value)> = Vec::new();
    if let Some(Value::String(c)) = o.get("stroke") {
        if is_colour8(c) {
            s.push(("stroke", json!(c)));
        }
    }
    if let Some(Value::String(c)) = o.get("fill") {
        if is_colour8(c) {
            s.push(("fill", json!(c)));
        }
    }
    if let Some(w) = fin(o.get("width")).filter(|w| *w >= 0.0) {
        s.push(("width", num(w.min(500.0))));
    }
    if let Some(x) = fin(o.get("opacity")) {
        s.push(("opacity", num(x.clamp(0.0, 1.0))));
    }
    if let Some(Value::String(j)) = o.get("join") {
        if matches!(j.as_str(), "round" | "miter" | "bevel") {
            s.push(("join", json!(j)));
        }
    }
    if let Some(Value::String(c)) = o.get("cap") {
        if matches!(c.as_str(), "round" | "butt" | "square") {
            s.push(("cap", json!(c)));
        }
    }
    if let Some(Value::Array(d)) = o.get("dash") {
        let nums: Vec<Option<f64>> = d.iter().map(|n| fin(Some(n)).filter(|x| *x >= 0.0)).collect();
        if !d.is_empty() && d.len() <= 6 && nums.iter().all(Option::is_some) && nums.iter().any(|n| n.is_some_and(|x| x > 0.0)) {
            s.push(("dash", Value::Array(d.iter().take(6).cloned().collect())));
        }
    }
    if o.get("screen") == Some(&Value::Bool(true)) {
        s.push(("screen", json!(true)));
    }
    s
}

fn item(pairs: Vec<(&str, Value)>, st: Vec<(&'static str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    for (k, v) in st {
        m.insert(k.to_string(), v);
    }
    Value::Object(m)
}

/// A font family name: letters, numbers, spaces, dots, dashes and underscores only, 1 to 60 long.
fn font_name(s: &str) -> bool {
    let n = s.chars().count();
    (1..=60).contains(&n) && s.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
}

/// The draw list, cleaned: only known items with finite numbers, at most `MAX_ITEMS` of them. Never fails.
pub fn sanitize_draw_list(raw: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let Value::Array(list) = raw else { return out };
    let (mut points, mut texts, mut handles) = (0usize, 0usize, 0usize);
    for o in list {
        if out.len() >= MAX_ITEMS {
            break;
        }
        let Some(m) = o.as_object() else { continue };
        let st = style(m);
        let t = m.get("type").and_then(Value::as_str).unwrap_or("");
        match t {
            "line" => {
                if let (Some(x1), Some(y1), Some(x2), Some(y2)) = (fin(m.get("x1")), fin(m.get("y1")), fin(m.get("x2")), fin(m.get("y2"))) {
                    out.push(item(vec![("type", json!("line")), ("x1", num(x1)), ("y1", num(y1)), ("x2", num(x2)), ("y2", num(y2))], st));
                    points += 2;
                }
            }
            "rect" => {
                if let (Some(x), Some(y), Some(w), Some(h)) = (fin(m.get("x")), fin(m.get("y")), fin(m.get("w")), fin(m.get("h"))) {
                    let mut p = vec![("type", json!("rect")), ("x", num(x)), ("y", num(y)), ("w", num(w)), ("h", num(h))];
                    if let Some(r) = fin(m.get("r")).filter(|r| *r > 0.0) {
                        p.push(("r", num(r)));
                    }
                    out.push(item(p, st));
                }
            }
            "ellipse" => {
                if let (Some(cx), Some(cy), Some(rx), Some(ry)) = (fin(m.get("cx")), fin(m.get("cy")), fin(m.get("rx")), fin(m.get("ry"))) {
                    out.push(item(vec![("type", json!("ellipse")), ("cx", num(cx)), ("cy", num(cy)), ("rx", num(rx.abs())), ("ry", num(ry.abs()))], st));
                }
            }
            "polygon" | "polyline" => {
                let Some(Value::Array(ps)) = m.get("points") else { continue };
                let mut pts: Vec<Value> = Vec::new();
                for p in ps {
                    if points + pts.len() >= MAX_POINTS {
                        break;
                    }
                    if let Value::Array(xy) = p {
                        if let (Some(x), Some(y)) = (fin(xy.first()), fin(xy.get(1))) {
                            pts.push(json!([num(x), num(y)]));
                        }
                    }
                }
                if pts.len() >= 2 {
                    points += pts.len();
                    out.push(item(vec![("type", json!(t)), ("points", Value::Array(pts))], st));
                }
            }
            "path" => {
                let Some(Value::Array(ds)) = m.get("d") else { continue };
                let mut d: Vec<Value> = Vec::new();
                for c in ds {
                    if points >= MAX_POINTS {
                        break;
                    }
                    let Value::Array(c) = c else { continue };
                    let op = c.first().and_then(Value::as_str).unwrap_or("");
                    let need = match op {
                        "M" | "L" => 2,
                        "Q" => 4,
                        "C" => 6,
                        "Z" => 0,
                        _ => continue,
                    };
                    let nums: Vec<Value> = c.iter().skip(1).take(need).cloned().collect();
                    if nums.len() != need || !nums.iter().all(|n| fin(Some(n)).is_some()) {
                        continue;
                    }
                    let mut cmd = vec![json!(op)];
                    cmd.extend(nums.iter().map(|n| num(n.as_f64().unwrap_or(0.0))));
                    d.push(Value::Array(cmd));
                    points += (need / 2).max(1);
                }
                if d.len() >= 2 && d[0][0] == "M" {
                    out.push(item(vec![("type", json!("path")), ("d", Value::Array(d))], st));
                }
            }
            "text" => {
                if let (Some(x), Some(y), Some(Value::String(text))) = (fin(m.get("x")), fin(m.get("y")), m.get("text")) {
                    if texts < MAX_TEXTS {
                        texts += 1;
                        let mut p = vec![("type", json!("text")), ("x", num(x)), ("y", num(y)), ("text", json!(crate::js::slice(&crate::js::blank_controls(text), 200)))];
                        if let Some(s) = fin(m.get("size")).filter(|s| *s > 0.0) {
                            p.push(("size", num(s.min(500.0))));
                        }
                        if let Some(a @ ("center" | "right")) = m.get("align").and_then(Value::as_str) {
                            p.push(("align", json!(a)));
                        }
                        if let Some(Value::String(f)) = m.get("font") {
                            let f = crate::js::trim(f);
                            if font_name(f) {
                                p.push(("font", json!(f)));
                            }
                        }
                        if let Some(w) = fin(m.get("weight")) {
                            p.push(("weight", num(round(w.clamp(100.0, 900.0) / 100.0) * 100.0)));
                        }
                        if m.get("italic") == Some(&Value::Bool(true)) {
                            p.push(("italic", json!(true)));
                        }
                        out.push(item(p, st));
                    }
                }
            }
            "handle" => {
                if let (Some(x), Some(y), Some(Value::String(id))) = (fin(m.get("x")), fin(m.get("y")), m.get("id")) {
                    if crate::js::is_id(id) && handles < MAX_HANDLES && !out.iter().any(|h| h["type"] == "handle" && h["id"] == id.as_str()) {
                        handles += 1;
                        let mut p = vec![("type", json!("handle")), ("id", json!(id)), ("x", num(x)), ("y", num(y))];
                        if let Some(s) = fin(m.get("size")).filter(|s| *s > 0.0) {
                            p.push(("size", num(s.clamp(4.0, 40.0))));
                        }
                        if let Some(sh @ ("circle" | "diamond")) = m.get("shape").and_then(Value::as_str) {
                            p.push(("shape", json!(sh)));
                        }
                        out.push(item(p, st));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Most a shape's settings may take once written as JSON, and how deep they may nest.
pub const PROPS_BYTES: usize = 64 * 1024;
pub const PROPS_DEPTH: usize = 12;

/// A shape's settings as plain data (a copy), or None when they are not plain, too deep or too big. A missing value is an empty object.
pub fn plain_props(v: Option<&Value>) -> Option<Map<String, Value>> {
    let Some(v) = v else { return Some(Map::new()) };
    let o = v.as_object()?;
    fn deep(x: &Value, d: usize) -> bool {
        if d > PROPS_DEPTH {
            return false;
        }
        match x {
            Value::Array(a) => a.iter().all(|i| deep(i, d + 1)),
            Value::Object(o) => o.values().all(|i| deep(i, d + 1)),
            _ => true,
        }
    }
    if !deep(v, 0) {
        return None;
    }
    let json = serde_json::to_string(v).ok()?;
    if crate::js::len16(&json) > PROPS_BYTES {
        return None;
    }
    // A copy without the names that are already on every object.
    fn scrub(x: &Value) -> Value {
        match x {
            Value::Array(a) => Value::Array(a.iter().map(scrub).collect()),
            Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| !matches!(k.as_str(), "__proto__" | "constructor" | "prototype")).map(|(k, v)| (k.clone(), scrub(v))).collect()),
            _ => x.clone(),
        }
    }
    match scrub(&Value::Object(o.clone())) {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

// ---------------------------------------------------------------- handles and dashes

/// How big a handle is on screen, and how close the pointer must come to grab one.
pub const HANDLE_SIZE: f64 = 10.0;

/// The handle under a point (the topmost), or None. `zoom` turns screen pixels into stage pixels, so a handle is as easy to grab at any zoom.
pub fn handle_at(list: &[Value], x: f64, y: f64, zoom: f64) -> Option<String> {
    let z = if zoom > 0.0 { zoom } else { 1.0 };
    for h in list.iter().rev() {
        if h["type"] != "handle" {
            continue;
        }
        let reach = HANDLE_SIZE.max(h["size"].as_f64().unwrap_or(HANDLE_SIZE)) / 2.0 + 3.0;
        if (h["x"].as_f64().unwrap_or(0.0) - x).hypot(h["y"].as_f64().unwrap_or(0.0) - y) * z <= reach {
            return h["id"].as_str().map(str::to_string);
        }
    }
    None
}

/// Smallest dash or gap that is drawn (in screen pixels) and most dashes one line may be cut into. Past either it is drawn solid.
pub const MIN_DASH_SCREEN_PX: f64 = 0.5;
pub const MAX_DASHES: f64 = 4000.0;

/// About how long an item's outline is, in stage units (an upper bound is fine: it only guards the dash count).
pub fn outline_length(item: &Value) -> f64 {
    fn along(pts: &[(f64, f64)], close: bool) -> f64 {
        let mut n = 0.0;
        for i in 1..pts.len() {
            n += (pts[i].0 - pts[i - 1].0).hypot(pts[i].1 - pts[i - 1].1);
        }
        if close && pts.len() > 1 {
            n += (pts[0].0 - pts[pts.len() - 1].0).hypot(pts[0].1 - pts[pts.len() - 1].1);
        }
        n
    }
    let f = |k: &str| item[k].as_f64().unwrap_or(0.0);
    match item["type"].as_str().unwrap_or("") {
        "line" => (f("x2") - f("x1")).hypot(f("y2") - f("y1")),
        "rect" => 2.0 * (f("w").abs() + f("h").abs()),
        "ellipse" => 2.0 * std::f64::consts::PI * f("rx").abs().max(f("ry").abs()),
        t @ ("polygon" | "polyline") => {
            let pts: Vec<(f64, f64)> = item["points"].as_array().map(|a| a.iter().map(|p| (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0))).collect()).unwrap_or_default();
            along(&pts, t == "polygon")
        }
        "path" => {
            let mut n = 0.0;
            let mut at: Option<(f64, f64)> = None;
            for c in item["d"].as_array().into_iter().flatten() {
                let c = c.as_array().cloned().unwrap_or_default();
                if c[0] == "Z" {
                    continue;
                }
                let mut pts: Vec<(f64, f64)> = Vec::new();
                let mut i = 1;
                while i + 1 < c.len() {
                    pts.push((c[i].as_f64().unwrap_or(0.0), c[i + 1].as_f64().unwrap_or(0.0)));
                    i += 2;
                }
                if c[0] == "M" {
                    at = pts.first().copied();
                } else {
                    let mut line = Vec::new();
                    if let Some(a) = at {
                        line.push(a);
                    }
                    line.extend(pts.iter().copied());
                    n += along(&line, false);
                    at = pts.last().copied();
                }
            }
            n
        }
        _ => 0.0,
    }
}

/// The dash pattern to draw an item with, in stage units, or None for a solid line. Every dash and gap is at least half a screen pixel, and
/// a line that would be cut into too many dashes is drawn solid, so a pattern like [1e-9, 1e-9] cannot stall the canvas.
pub fn safe_dash(dash: &[f64], unit: f64, zoom: f64, length: f64) -> Option<Vec<f64>> {
    let min = MIN_DASH_SCREEN_PX / if zoom > 0.0 { zoom } else { 1.0 };
    let seg: Vec<f64> = dash.iter().map(|n| if n * unit > 0.0 { (n * unit).max(min) } else { 0.0 }).collect();
    let sum: f64 = seg.iter().sum();
    if !(sum > 0.0) {
        return None;
    }
    let odd = seg.len() % 2 == 1;
    let period = sum * if odd { 2.0 } else { 1.0 };
    let per_period = if odd { (seg.len() * 2) as f64 } else { seg.len() as f64 };
    if (length / period) * per_period > MAX_DASHES { None } else { Some(seg) }
}

/// Most snap lines one guide may offer, so a busy guide cannot slow every drag.
pub const GUIDE_SNAP_LIMIT: usize = 400;

/// The straight lines a canvas guide offers to snap to: sideways and up-and-down lines (and polygon edges), the edges and middles of
/// boxes, and the sides and middle of ellipses. Slanted lines, paths, text and handles offer none.
pub fn guide_snap_lines(list: &[Value]) -> (Vec<f64>, Vec<f64>) {
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    let r2 = |n: f64| (n * 100.0 + 0.5).floor() / 100.0;
    fn add(v: &mut Vec<f64>, x: f64) {
        if !v.contains(&x) {
            v.push(x);
        }
    }
    fn seg(xs: &mut Vec<f64>, ys: &mut Vec<f64>, x1: f64, y1: f64, x2: f64, y2: f64, r: &dyn Fn(f64) -> f64) {
        if (x1 - x2).abs() < 0.01 {
            add(xs, r(x1));
        } else if (y1 - y2).abs() < 0.01 {
            add(ys, r(y1));
        }
    }
    for item in list {
        if xs.len() + ys.len() >= GUIDE_SNAP_LIMIT {
            break;
        }
        let f = |k: &str| item[k].as_f64().unwrap_or(0.0);
        match item["type"].as_str().unwrap_or("") {
            "line" => seg(&mut xs, &mut ys, f("x1"), f("y1"), f("x2"), f("y2"), &r2),
            t @ ("polygon" | "polyline") => {
                let p: Vec<(f64, f64)> = item["points"].as_array().map(|a| a.iter().map(|p| (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0))).collect()).unwrap_or_default();
                for i in 1..p.len() {
                    seg(&mut xs, &mut ys, p[i - 1].0, p[i - 1].1, p[i].0, p[i].1, &r2);
                }
                if t == "polygon" && p.len() > 2 {
                    seg(&mut xs, &mut ys, p[p.len() - 1].0, p[p.len() - 1].1, p[0].0, p[0].1, &r2);
                }
            }
            "rect" => {
                let (x, y, w, h) = (f("x"), f("y"), f("w"), f("h"));
                for v in [x, x + w / 2.0, x + w] {
                    add(&mut xs, r2(v));
                }
                for v in [y, y + h / 2.0, y + h] {
                    add(&mut ys, r2(v));
                }
            }
            "ellipse" => {
                let (cx, cy, rx, ry) = (f("cx"), f("cy"), f("rx"), f("ry"));
                for v in [cx - rx, cx, cx + rx] {
                    add(&mut xs, r2(v));
                }
                for v in [cy - ry, cy, cy + ry] {
                    add(&mut ys, r2(v));
                }
            }
            _ => {}
        }
    }
    xs.truncate(GUIDE_SNAP_LIMIT);
    ys.truncate(GUIDE_SNAP_LIMIT);
    (xs, ys)
}
