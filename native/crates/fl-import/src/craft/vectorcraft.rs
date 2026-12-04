//! A VectorCraft file (.vectorcraft, `src/import/craft/vectorcraft.ts`): plain JSON with a document of artboards, layers, swatches and
//! shapes. Paths come across as Frameling paths with their fills, strokes and gradients, text as text, artboards as artboards and swatches
//! as swatches. What has no equivalent here is counted and named, never dropped quietly. The file is somebody else's, so it is read as
//! untrusted: a size cap, a depth cap, a shape cap, bad numbers refused, and nothing in it is ever run.

use crate::common::{Problem, Res};
use crate::layered::model::{Leftovers, names_of, plural};
use crate::pieces::{VectorLayerIn, move_shape};
use crate::svg::convert::paths_value;
use crate::svg::path_data::{Pt, SubPath, V};
use crate::svg::values::{Rgba, to_hex};
use fl_doc::doc::uid;
use fl_format::load::js::n as nv;
use fl_geom::js::{clamp, hypot, max as jmax, round as jround};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::OnceLock;

const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_SHAPES: usize = 100_000;
const MAX_ANCHORS: usize = 4_000_000;
const MAX_DEPTH: usize = 48;
const MAX_ARTBOARDS: usize = 200;
const MAX_SWATCHES: usize = 512;
const LIMIT: f64 = 1e7;
/// The newest version of the file this reader was written against.
pub const KNOWN_VERSION: f64 = 4.0;

pub struct CraftBoard {
    pub name: String,
    /// Where it sits on the file's pasteboard.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Bottom first, with the shapes moved so the artboard's corner is 0, 0.
    pub layers: Vec<VectorLayerIn>,
}

pub struct VectorcraftFile {
    pub title: String,
    /// Always at least one.
    pub boards: Vec<CraftBoard>,
    pub swatches: Vec<(String, String)>,
    pub left: Vec<String>,
    pub info: Vec<String>,
    pub counts: Counts,
}

#[derive(Default)]
pub struct Counts {
    pub shapes: usize,
    pub text: usize,
    pub gradients: usize,
    pub layers: usize,
}

type Obj = Map<String, Value>;
fn obj(v: Option<&Value>) -> Option<&Obj> {
    v.and_then(Value::as_object)
}
fn str_of(v: Option<&Value>, fallback: &str) -> String {
    v.and_then(Value::as_str).unwrap_or(fallback).to_string()
}
fn num(v: Option<&Value>, fallback: f64) -> f64 {
    v.and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(fallback)
}
fn arr(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[])
}
fn clamp01(n: f64) -> f64 {
    clamp(n, 0.0, 1.0)
}
fn is_true(v: Option<&Value>) -> bool {
    v == Some(&Value::Bool(true))
}
fn is_false(v: Option<&Value>) -> bool {
    v == Some(&Value::Bool(false))
}

/// What a file that isn't VectorCraft looks like, in a few words, by its first bytes.
pub fn describe_bytes(b: &[u8]) -> String {
    let head = String::from_utf8_lossy(&b[..b.len().min(200)]).trim_start().to_lowercase();
    let at = |i: usize| b.get(i).copied();
    if at(0) == Some(0x50) && at(1) == Some(0x4b) {
        return "a zip. A Photocraft file is a zip: bring it in with File > Import > Photocraft file".into();
    }
    if b.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        return "a PNG picture".into();
    }
    if at(0) == Some(0xff) && at(1) == Some(0xd8) {
        return "a JPEG picture".into();
    }
    if head.starts_with("%pdf") {
        return "a PDF".into();
    }
    if head.starts_with("8bps") || b.starts_with(&[0x38, 0x42, 0x50, 0x53]) {
        return "a Photoshop file".into();
    }
    if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
        return "an SVG. Bring it in with File > Import > SVG or logo".into();
    }
    if head.starts_with('<') {
        return "a web or XML file".into();
    }
    "not text that Frameling can read".into()
}

fn hex255(n: f64) -> f64 {
    clamp(jround(n * 255.0), 0.0, 255.0)
}

/// A colour as the file stores it ({model: 'rgb', r, g, b} and the like, each 0 to 1) as RGBA bytes; None for a model nobody here knows.
pub fn craft_color(c: Option<&Value>, a: f64) -> Option<(Rgba, Option<&'static str>)> {
    let c = obj(c)?;
    let model = str_of(c.get("model"), "").to_lowercase();
    let nn = |k: &str| num(c.get(k), 0.0);
    let alpha = clamp01(a * if let Some(x) = c.get("a").and_then(Value::as_f64) { clamp01(x) } else if let Some(x) = c.get("alpha").and_then(Value::as_f64) { clamp01(x) } else { 1.0 });
    match model.as_str() {
        "rgb" => Some((Rgba { r: hex255(nn("r")), g: hex255(nn("g")), b: hex255(nn("b")), a: alpha }, None)),
        "gray" | "grey" => {
            let v = hex255(1.0 - clamp01(nn("k")));
            Some((Rgba { r: v, g: v, b: v, a: alpha }, None))
        }
        "cmyk" => {
            let k = clamp01(nn("k"));
            let f = |x: f64| hex255((1.0 - clamp01(x)) * (1.0 - k));
            Some((Rgba { r: f(nn("c")), g: f(nn("m")), b: f(nn("y")), a: alpha }, Some("CMYK")))
        }
        "hsb" | "hsv" => {
            let h = ((nn("h") % 360.0) + 360.0) % 360.0;
            let s = clamp01(nn("s"));
            let b = nn("b");
            let v = clamp01(if b != 0.0 { b } else { nn("v") });
            let k = |m: f64| (m + h / 60.0) % 6.0;
            let f = |m: f64| hex255(v - v * s * fl_geom::js::max(0.0, fl_geom::js::min(fl_geom::js::min(k(m), 4.0 - k(m)), 1.0)));
            Some((Rgba { r: f(5.0), g: f(3.0), b: f(1.0), a: alpha }, None))
        }
        _ => None,
    }
}

fn font_weight(style: &str) -> (f64, bool) {
    static R: OnceLock<Vec<(Regex, f64)>> = OnceLock::new();
    let s = style.to_lowercase();
    let italic = s.contains("italic") || s.contains("oblique");
    let list = R.get_or_init(|| {
        [(r"thin|hairline", 100.0), (r"extra ?light|ultra ?light", 200.0), (r"light", 300.0), (r"semi ?bold|demi", 600.0), (r"extra ?bold|ultra ?bold|heavy", 800.0), (r"black", 900.0), (r"medium", 500.0), (r"bold", 700.0)]
            .into_iter()
            .map(|(p, w)| (Regex::new(p).unwrap(), w))
            .collect()
    });
    let weight = list.iter().find(|(r, _)| r.is_match(&s)).map(|(_, w)| *w).unwrap_or(400.0);
    (weight, italic)
}

#[derive(Clone, Copy)]
struct BBox {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

struct Placed {
    layer: usize,
    shape: Value,
    bbox: Option<BBox>,
}

struct LayerIn {
    name: String,
    visible: bool,
    opacity: Option<f64>,
    locked: bool,
}

enum PaintOut {
    None,
    Some { color: String, gradient: Option<Value> },
}

struct Reader {
    left: Leftovers,
    info: Vec<String>,
    placed: Vec<Placed>,
    layers: Vec<LayerIn>,
    anchors: usize,
    shapes_seen: usize,
    over_shapes: bool,
    converted: Option<&'static str>,
    counts: Counts,
    named: Vec<String>,
}

fn point(v: Option<&Value>, bad: &mut bool) -> Option<V> {
    let a = v?.as_array().filter(|a| a.len() >= 2)?;
    match (a[0].as_f64(), a[1].as_f64()) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() && x.abs() <= LIMIT && y.abs() <= LIMIT => Some(V { x, y }),
        _ => {
            *bad = true;
            None
        }
    }
}

fn box_of(subs: &[SubPath]) -> Option<BBox> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |x: f64, y: f64| {
        if x < x0 { x0 = x; }
        if x > x1 { x1 = x; }
        if y < y0 { y0 = y; }
        if y > y1 { y1 = y; }
    };
    for sp in subs {
        let len = sp.points.len();
        for (i, p) in sp.points.iter().enumerate() {
            add(p.x, p.y);
            let prev = sp.points[(i + len - 1) % len];
            if let Some((c1, c2)) = p.c {
                if i > 0 || sp.closed {
                    // Sample the curve so the box is its real extent, not the loose box of its handles.
                    for t in 1..8 {
                        let u = t as f64 / 8.0;
                        let m = 1.0 - u;
                        add(m * m * m * prev.x + 3.0 * m * m * u * c1.x + 3.0 * m * u * u * c2.x + u * u * u * p.x, m * m * m * prev.y + 3.0 * m * m * u * c1.y + 3.0 * m * u * u * c2.y + u * u * u * p.y);
                    }
                }
            }
        }
    }
    x0.is_finite().then_some(BBox { x0, y0, x1, y1 })
}

impl Reader {
    fn paint_of(&mut self, p: Option<&Value>, b: Option<BBox>) -> PaintOut {
        let Some(p) = obj(p) else { return PaintOut::None };
        let ty = str_of(p.get("type"), "");
        if ty == "none" {
            return PaintOut::None;
        }
        if ty == "solid" {
            return match craft_color(p.get("color"), 1.0) {
                None => {
                    self.left.add("model", |n, _| format!("{} in a colour model Frameling doesn't know: painted mid grey instead.", plural(n, "colour")), "");
                    PaintOut::Some { color: "#808080".into(), gradient: None }
                }
                Some((c, conv)) => {
                    if conv.is_some() {
                        self.converted = conv;
                    }
                    PaintOut::Some { color: to_hex(c), gradient: None }
                }
            };
        }
        if ty == "gradient" {
            let g = self.gradient_of(p.get("gradient"), num(p.get("angle"), 0.0), b);
            let first = obj(p.get("gradient")).and_then(|g| arr(g.get("stops")).iter().find(|s| s.is_object()).cloned()).and_then(|s| craft_color(s.get("color"), 1.0)).map(|c| to_hex(c.0));
            return match g {
                Some((color, g)) => {
                    self.counts.gradients += 1;
                    PaintOut::Some { color, gradient: Some(g) }
                }
                None => PaintOut::Some { color: first.unwrap_or_else(|| "#808080".into()), gradient: None },
            };
        }
        let ty2 = ty.clone();
        self.left.add(&format!("paint:{ty}"), move |n, _| format!("{} painted with {}: painted mid grey instead.", plural(n, "fill or line"), if ty2.is_empty() { "something unnamed".to_string() } else { format!("a {ty2}") }), "");
        PaintOut::Some { color: "#808080".into(), gradient: None }
    }

    fn gradient_of(&mut self, g: Option<&Value>, angle: f64, b: Option<BBox>) -> Option<(String, Value)> {
        let g = obj(g)?;
        let b = b?;
        let kind = str_of(g.get("kind"), "").to_lowercase();
        if kind != "linear" && kind != "radial" {
            let k = kind.clone();
            self.left.add(&format!("grad:{kind}"), move |n, _| format!("{} of a kind Frameling doesn't have ({}): filled with its first colour instead.", plural(n, "gradient"), if k.is_empty() { "unnamed" } else { &k }), "");
            return None;
        }
        let mut stops: Vec<(f64, String)> = Vec::new();
        for s in arr(g.get("stops")).iter().filter_map(|s| s.as_object()) {
            let c = craft_color(s.get("color"), clamp01(num(s.get("opacity"), 1.0)));
            if let Some((_, Some(conv))) = &c {
                self.converted = Some(conv);
            }
            if num(s.get("midpoint"), 0.5) != 0.5 {
                self.left.add("midpoint", |n, _| format!("{} with the middle of a colour change moved: the change is even instead.", plural(n, "gradient")), "");
            }
            if let Some((c, _)) = c {
                stops.push((clamp01(num(s.get("offset"), 0.0)), to_hex(c)));
            }
        }
        stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        if stops.len() < 2 {
            return None;
        }
        let (w, h) = (b.x1 - b.x0, b.y1 - b.y0);
        let (cx, cy) = (b.x0 + w / 2.0, b.y0 + h / 2.0);
        let stops_json: Vec<Value> = stops.iter().map(|(at, c)| json!({"at": nv(*at), "color": c})).collect();
        let first = stops[0].1.clone();
        let pt = |x: f64, y: f64| json!({"x": nv(x), "y": nv(y)});
        if kind == "radial" {
            return Some((first, json!({"kind": "radial", "stops": stops_json, "from": pt(cx, cy), "to": pt(cx + jmax(w, h) / 2.0, cy)})));
        }
        // The angle runs anticlockwise from "to the right", and the line reaches the corners of the box.
        let a = (angle * std::f64::consts::PI) / 180.0;
        let (dx, dy) = (a.cos(), -a.sin());
        let half = ((w * dx).abs() + (h * dy).abs()) / 2.0;
        Some((first, json!({"kind": "linear", "stops": stops_json, "from": pt(cx - dx * half, cy - dy * half), "to": pt(cx + dx * half, cy + dy * half)})))
    }

    fn path_of(&mut self, item: &Obj, kind: &Obj, layer: usize, gid: Option<&str>, name: Option<&str>) -> Res<()> {
        let path = obj(kind.get("path"));
        let mut subs: Vec<SubPath> = Vec::new();
        for sp in arr(path.and_then(|p| p.get("subpaths"))) {
            let Some(sp) = sp.as_object() else { continue };
            let list = arr(sp.get("anchors"));
            self.anchors += list.len();
            if self.anchors > MAX_ANCHORS {
                return Err(Problem::new("That file has more points than Frameling will read for one drawing (4 million)."));
            }
            let (mut pts, mut ins, mut outs): (Vec<V>, Vec<Option<V>>, Vec<Option<V>>) = (Vec::new(), Vec::new(), Vec::new());
            let mut bad = false;
            for a in list {
                let ao = a.as_object();
                let p = ao.and_then(|a| point(a.get("p"), &mut bad));
                let (Some(p), Some(ao)) = (p, ao) else {
                    bad = true;
                    continue;
                };
                pts.push(p);
                ins.push(point(ao.get("in"), &mut bad));
                outs.push(point(ao.get("out"), &mut bad));
            }
            if bad {
                self.left.add("broken", |n, _| format!("{} with points that don't make sense: what could be read is kept.", plural(n, "shape")), "");
            }
            if pts.len() < 2 {
                continue;
            }
            let closed = is_true(sp.get("closed"));
            // A segment from one point to the next is a curve when either end has a handle (a missing one sits on its point).
            let seg = |from: usize, to: usize| -> Option<(V, V)> {
                let (o, i) = (outs[from], ins[to]);
                if o.is_none() && i.is_none() {
                    return None;
                }
                Some((o.unwrap_or(pts[from]), i.unwrap_or(pts[to])))
            };
            let mut points: Vec<Pt> = pts.iter().map(|p| Pt::new(p.x, p.y)).collect();
            for i in 1..pts.len() {
                points[i].c = seg(i - 1, i);
            }
            if closed {
                points[0].c = seg(pts.len() - 1, 0);
            }
            subs.push(SubPath { points, closed });
        }
        if subs.is_empty() {
            return Ok(());
        }
        let bx = box_of(&subs);
        let appearance = obj(item.get("appearance"));
        let items: Vec<&Obj> = arr(appearance.and_then(|a| a.get("items"))).iter().filter_map(|i| i.as_object()).collect();
        let pick = |k: &str| -> Vec<&Obj> { items.iter().copied().filter(|i| str_of(i.get("kind"), "") == k && !is_false(i.get("visible"))).collect() };
        let (fills, strokes) = (pick("fill"), pick("stroke"));
        if fills.len() > 1 {
            self.left.add("fills", |n, _| format!("{} with more than one fill: only the top fill came in.", plural(n, "shape")), "");
        }
        if strokes.len() > 1 {
            self.left.add("strokes", |n, _| format!("{} with more than one line around it: only the top line came in.", plural(n, "shape")), "");
        }
        let fill = match fills.last() {
            Some(f) => self.paint_of(f.get("paint"), bx),
            None => PaintOut::None,
        };
        let line_item = strokes.last().copied();
        let line = match line_item {
            Some(l) => self.paint_of(l.get("paint"), bx),
            None => PaintOut::None,
        };
        let width = line_item.map(|l| jmax(0.0, num(l.get("width"), 1.0))).unwrap_or(0.0);
        let mut effects: Vec<Value> = Vec::new();
        for e in arr(appearance.and_then(|a| a.get("effects"))).iter().filter_map(|e| e.as_object()) {
            if is_false(e.get("visible")) {
                continue;
            }
            let id = str_of(e.get("id"), "");
            let empty = Obj::new();
            let p = obj(e.get("params")).unwrap_or(&empty);
            if id == "stylize.outerGlow" {
                static HEX: OnceLock<Regex> = OnceLock::new();
                let col = str_of(p.get("color"), "");
                let hex = if HEX.get_or_init(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").unwrap()).is_match(&col) { col.to_lowercase() } else { "#ffd76a".to_string() };
                let mode = str_of(p.get("mode"), "normal").to_lowercase();
                if mode != "normal" {
                    self.left.add("glowblend", move |n, _| format!("{} that blends with {mode} (or another mode): it glows in the normal way here.", plural(n, "glow")), "");
                }
                effects.push(json!({"id": uid("e"), "kind": "glow", "values": {"color": hex, "size": nv(clamp(num(p.get("blur"), 12.0), 0.0, 80.0)), "strength": nv(clamp(num(p.get("opacity"), 100.0) / 100.0, 0.0, 3.0))}}));
            } else {
                let idn = id.clone();
                self.left.add(&format!("fx:{id}"), move |n, _| format!("{} ({}): the shapes came in without {}.", plural(n, "effect"), if idn.is_empty() { "unnamed" } else { &idn }, if n == 1 { "it" } else { "them" }), "");
            }
        }
        let join = str_of(line_item.and_then(|l| l.get("join")), "");
        let cap = str_of(line_item.and_then(|l| l.get("cap")), "");
        let mut o = Map::new();
        o.insert("id".into(), json!(uid("sh")));
        o.insert("type".into(), json!("path"));
        o.insert("paths".into(), paths_value(&subs));
        let (fill_colour, fill_grad) = match fill {
            PaintOut::Some { color, gradient } => (Some(color), gradient),
            PaintOut::None => (None, None),
        };
        let (line_colour, line_grad) = match line {
            PaintOut::Some { color, gradient } => (Some(color), gradient),
            PaintOut::None => (None, None),
        };
        let has_stroke = line_colour.is_some() && width != 0.0;
        o.insert("fill".into(), fill_colour.clone().map(Value::String).unwrap_or(Value::Null));
        o.insert(
            "stroke".into(),
            if has_stroke { json!({"color": line_colour.clone().unwrap(), "width": nv(width), "join": if join == "round" || join == "bevel" { join.as_str() } else { "miter" }, "cap": if cap == "round" || cap == "square" { cap.as_str() } else { "butt" }}) } else { Value::Null },
        );
        o.insert("opacity".into(), nv(clamp01(num(item.get("opacity"), 1.0))));
        if let Some(g) = fill_grad.filter(|_| fill_colour.is_some()) {
            o.insert("fillGradient".into(), g);
        }
        if let Some(g) = line_grad.filter(|_| line_colour.is_some()) {
            o.insert("strokeGradient".into(), g);
        }
        if !effects.is_empty() {
            o.insert("effects".into(), Value::Array(effects));
        }
        if fill_colour.is_none() && !has_stroke {
            self.left.add("unpainted", |n, _| format!("{} with no fill and no line: nothing to show, so they were left out.", plural(n, "shape")), "");
            return Ok(());
        }
        if line_item.is_some_and(|l| !arr(l.get("dash")).is_empty()) {
            self.left.add("dash", |n, _| format!("{} came in solid, because lines can't be dashed here yet.", plural(n, "dashed line")), "");
        }
        if let Some(g) = gid {
            o.insert("group".into(), json!(g));
        }
        if let Some(nm) = name.filter(|n| !n.is_empty()) {
            self.named.push(nm.to_string());
        }
        self.placed.push(Placed { layer, shape: Value::Object(o), bbox: bx });
        self.counts.shapes += 1;
        Ok(())
    }

    fn text_of(&mut self, item: &Obj, kind: &Obj, layer: usize, gid: Option<&str>) {
        let runs: Vec<&Obj> = arr(kind.get("runs")).iter().filter_map(|r| r.as_object()).collect();
        let text: String = runs.iter().map(|r| str_of(r.get("text"), "")).collect();
        if text.trim().is_empty() {
            return;
        }
        let empty = Obj::new();
        let style = runs.first().and_then(|r| obj(r.get("style"))).unwrap_or(&empty);
        let xf: Vec<f64> = arr(kind.get("xf")).iter().map(|v| num(Some(v), f64::NAN)).collect();
        let m: [f64; 6] = if xf.len() == 6 && xf.iter().all(|x| x.is_finite()) { [xf[0], xf[1], xf[2], xf[3], xf[4], xf[5]] } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
        let nz = |v: f64| if v == 0.0 || v.is_nan() { 1.0 } else { v };
        let (sx, sy) = (nz(hypot(m[0], m[1])), nz(hypot(m[2], m[3])));
        let size = jmax(1.0, num(style.get("size"), 16.0) * (num(style.get("v_scale"), 100.0) / 100.0) * sy);
        let fill_p = style.get("fill").filter(|f| f.is_object()).cloned().unwrap_or(json!({"type": "none"}));
        let paint = self.paint_of(Some(&fill_p), None);
        let (weight, italic) = font_weight(&str_of(style.get("font_style"), "Regular"));
        if runs.len() > 1 {
            let mut looks: Vec<String> = runs.iter().map(|r| r.get("style").map(|s| s.to_string()).unwrap_or_else(|| "undefined".into())).collect();
            looks.sort();
            looks.dedup();
            if looks.len() > 1 {
                self.left.add("runs", |n, _| format!("{} in more than one look (fonts, sizes or colours mixed): the whole text took the first look.", plural(n, "piece of text")), "");
            }
        }
        if is_true(style.get("underline")) || is_true(style.get("strikethrough")) {
            self.left.add("underline", |n, _| format!("{} with an underline or a strikethrough: they came in without it.", plural(n, "piece of text")), "");
        }
        if obj(style.get("stroke")).is_some_and(|s| s.get("type").and_then(Value::as_str) != Some("none")) {
            self.left.add("textline", |n, _| format!("{} with an outline: they came in without it.", plural(n, "piece of text")), "");
        }
        let justify = obj(kind.get("para")).map(|p| str_of(p.get("justify"), "Left")).unwrap_or_else(|| "Left".into()).to_lowercase();
        let align = if justify.starts_with("center") { "center" } else if justify.starts_with("right") { "right" } else { "left" };
        if justify.starts_with("justify") {
            self.left.add("justify", |n, _| format!("{} spread to fill the line (justified): they came in left aligned.", plural(n, "piece of text")), "");
        }
        let k = obj(kind.get("kind")).map(|k| str_of(k.get("kind"), "point")).unwrap_or_else(|| "point".into());
        if k != "point" {
            self.left.add("areatext", |n, _| format!("{} set inside a box: Frameling text has no box, so it came in as lines.", plural(n, "piece of text")), "");
        }
        let rot = (m[1].atan2(m[0]) * 180.0) / std::f64::consts::PI + num(style.get("rotation"), 0.0);
        let family = str_of(style.get("font_family"), "Inter");
        let family = family.strip_suffix(" Variable").unwrap_or(&family).to_string();
        let family = if family.is_empty() { "Inter".to_string() } else { family };
        let colour = match &paint {
            PaintOut::Some { color, .. } => color.clone(),
            PaintOut::None => "#000000".into(),
        };
        let mut t = Map::new();
        t.insert("id".into(), json!(uid("t")));
        t.insert("type".into(), json!("text"));
        t.insert("text".into(), json!(if is_true(style.get("all_caps")) { text.to_uppercase() } else { text.clone() }));
        t.insert("font".into(), json!(family));
        t.insert("size".into(), nv(size));
        t.insert("weight".into(), nv(weight));
        t.insert("color".into(), json!(colour));
        t.insert("align".into(), json!(align));
        t.insert("lineHeight".into(), json!(1.2));
        t.insert("letterSpacing".into(), nv((num(style.get("tracking"), 0.0) / 1000.0) * size));
        t.insert("opacity".into(), nv(clamp01(num(item.get("opacity"), 1.0))));
        t.insert("transform".into(), json!({"x": nv(m[4]), "y": nv(m[5]), "scaleX": nv((sx / sy) * (num(style.get("h_scale"), 100.0) / 100.0)), "scaleY": 1, "rotation": nv(rot), "skew": 0}));
        if italic {
            t.insert("italic".into(), json!(true));
        }
        if let Some(g) = gid {
            t.insert("group".into(), json!(g));
        }
        let len = text.encode_utf16().count() as f64;
        self.placed.push(Placed { layer, shape: Value::Object(t), bbox: Some(BBox { x0: m[4], y0: m[5] - size, x1: m[4] + size * 0.6 * len, y1: m[5] }) });
        self.counts.shapes += 1;
        self.counts.text += 1;
    }

    fn unknown(&mut self, kind_name: &str, name: Option<&str>) {
        static PIC: OnceLock<Regex> = OnceLock::new();
        let nm = name.unwrap_or("");
        if PIC.get_or_init(|| Regex::new(r"(?i)image|raster|placed|bitmap|picture").unwrap()).is_match(kind_name) {
            self.left.add("pictures", |n, names| format!("{}{} inside the file: left out. Bring a picture in on its own with File > Import.", plural(n, "picture"), if names.is_empty() { String::new() } else { format!(" ({})", names_of(names, n)) }), nm);
        } else {
            let k = kind_name.to_string();
            self.left.add(&format!("kind:{kind_name}"), move |n, names| format!("{}{} of a kind Frameling can't read ({}): left out.", plural(n, "object"), if names.is_empty() { String::new() } else { format!(" ({})", names_of(names, n)) }, if k.is_empty() { "unnamed" } else { &k }), nm);
        }
    }

    fn layer_in(raw: &Obj, kind: &Obj) -> LayerIn {
        let name: String = str_of(raw.get("name"), &str_of(kind.get("name"), "Layer")).chars().take(200).collect();
        LayerIn {
            name: if name.is_empty() { "Layer".into() } else { name },
            visible: !(is_false(raw.get("visible")) || is_false(kind.get("visible")) || is_true(raw.get("hidden")) || is_true(kind.get("hidden"))),
            opacity: if let Some(o) = raw.get("opacity").and_then(Value::as_f64) { Some(clamp01(o)) } else { kind.get("opacity").and_then(Value::as_f64).map(clamp01) },
            locked: is_true(raw.get("locked")) || is_true(kind.get("locked")),
        }
    }

    /// Goes through a list of objects: shapes, text, and groups (which share a group id).
    fn walk(&mut self, list: &[Value], layer: usize, depth: usize, gid: Option<&str>) -> Res<()> {
        if depth > MAX_DEPTH {
            self.left.add("deep", |_, _| format!("Groups more than {MAX_DEPTH} levels deep: what was inside them was left out."), "");
            return Ok(());
        }
        for raw in list {
            let Some(raw) = raw.as_object() else { continue };
            self.shapes_seen += 1;
            if self.shapes_seen > MAX_SHAPES * 2 {
                self.over_shapes = true;
                return Ok(());
            }
            let empty = Obj::new();
            let kind = obj(raw.get("kind")).unwrap_or(&empty);
            let ty = str_of(kind.get("type"), "");
            if ty != "layer" && (is_false(raw.get("visible")) || is_true(raw.get("hidden"))) {
                self.left.add("hidden", |n, _| format!("{} (set not to show) were not brought in.", plural(n, "hidden object")), "");
                continue;
            }
            if self.placed.len() >= MAX_SHAPES {
                self.over_shapes = true;
                return Ok(());
            }
            let name = raw.get("name").and_then(Value::as_str);
            if ty == "path" {
                self.path_of(raw, kind, layer, gid, name)?;
            } else if ty == "text" {
                self.text_of(raw, kind, layer, gid);
            } else if let Some(children) = kind.get("children").and_then(Value::as_array) {
                if ty == "layer" {
                    // A layer inside a layer is a layer of its own, after the one it sits in.
                    self.layers.push(Self::layer_in(raw, kind));
                    let at = self.layers.len() - 1;
                    self.walk(children, at, depth + 1, None)?;
                } else {
                    let g = uid("g");
                    self.walk(children, layer, depth + 1, Some(&g))?;
                }
            } else {
                self.unknown(&ty, name);
            }
        }
        Ok(())
    }
}

struct Ab {
    name: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Reads a .vectorcraft file. Gives a Problem in plain words when it can't.
pub fn read_vectorcraft(bytes: &[u8]) -> Res<VectorcraftFile> {
    if bytes.is_empty() {
        return Err(Problem::new("That file is empty: there's nothing in it to read."));
    }
    if bytes.len() > MAX_BYTES {
        return Err(Problem::new("That file is bigger than 256 MB, which is more than Frameling will read for a drawing. Something may have gone wrong when it was saved."));
    }
    let root: Option<Value> = std::str::from_utf8(bytes).ok().map(|t| t.strip_prefix('\u{feff}').unwrap_or(t)).and_then(|t| serde_json::from_str(t).ok());
    let Some(root) = root else {
        return Err(Problem::new(format!("That doesn't look like a VectorCraft file. A .vectorcraft file is plain text (JSON), and this is {}, or it is damaged.", describe_bytes(bytes))));
    };
    let Some(root) = root.as_object() else { return Err(Problem::new("That is text, but it isn't a VectorCraft file: it is not a drawing document.")) };
    if root.get("format").and_then(Value::as_str) != Some("vectorcraft") {
        let what = if root.get("document").is_some_and(Value::is_object) && root.get("format_version").is_some() {
            "It looks like a Photocraft manifest, not a VectorCraft file.".to_string()
        } else {
            format!("Its \"format\" says {}, not \"vectorcraft\".", match root.get("format").and_then(Value::as_str) { Some(f) => format!("\"{}\"", f.chars().take(30).collect::<String>()), None => "nothing".into() })
        };
        return Err(Problem::new(format!("That is JSON, but not a VectorCraft file. {what}")));
    }
    let version = num(root.get("version"), 0.0);
    if version < 1.0 {
        return Err(Problem::new("That VectorCraft file doesn't say which version it is, so Frameling can't be sure how to read it."));
    }
    let Some(doc) = obj(root.get("document")) else { return Err(Problem::new("That VectorCraft file has no drawing in it (no \"document\").")) };

    let mut r = Reader { left: Leftovers::default(), info: Vec::new(), placed: Vec::new(), layers: Vec::new(), anchors: 0, shapes_seen: 0, over_shapes: false, converted: None, counts: Counts::default(), named: Vec::new() };
    if version > KNOWN_VERSION {
        r.info.push(format!("This file is VectorCraft format version {}, newer than version {}, which Frameling was made for. What it understood is in; anything newer is listed.", fl_geom::js::num_to_string(version), fl_geom::js::num_to_string(KNOWN_VERSION)));
    }
    let units = str_of(doc.get("units"), "Points");
    static UNITS: OnceLock<Regex> = OnceLock::new();
    if !UNITS.get_or_init(|| Regex::new(r"(?i)^(points?|pixels?|px|pt)$").unwrap()).is_match(&units) {
        r.info.push(format!("The file measures in {}. Frameling counts in pixels, so the numbers in the file were used as they are, one point to one pixel.", units.to_lowercase()));
    }

    let top = arr(doc.get("layers"));
    if top.is_empty() {
        return Err(Problem::new("That VectorCraft file has no layers in it."));
    }
    for l in top {
        let Some(l) = l.as_object() else { continue };
        let empty = Obj::new();
        let kind = obj(l.get("kind")).unwrap_or(&empty);
        let idx = r.layers.len();
        r.layers.push(Reader::layer_in(l, kind));
        let name = l.get("name").and_then(Value::as_str);
        if let Some(children) = kind.get("children").and_then(Value::as_array) {
            r.walk(children, idx, 1, None)?;
        } else if matches!(kind.get("type").and_then(Value::as_str), Some("path" | "text")) {
            r.walk(&[Value::Object(l.clone())], idx, 1, None)?;
        } else {
            r.unknown(&str_of(kind.get("type"), ""), name);
        }
    }
    if r.over_shapes {
        r.left.add("many", |_, _| format!("More than {} shapes: the rest were left out.", "100,000"), "");
    }
    for nm in std::mem::take(&mut r.named) {
        r.left.add("names", |n, names| format!("{} with names ({}): Frameling shapes don't carry names, so they came in as shapes in the same order.", plural(n, "shape"), names_of(names, n)), &nm);
    }
    if !arr(doc.get("symbols")).is_empty() {
        r.left.add("symbols", |n, _| format!("{} in the file's symbol library: any used in the drawing came in as plain shapes, and the library itself wasn't kept.", plural(n, "symbol")), "");
    }
    if arr(doc.get("graphic_styles")).len() > 1 {
        r.info.push("Graphic styles the file defines were not kept; shapes keep the look they have.".into());
    }

    // ---------------------------------------------------------------- artboards
    let all_abs = arr(doc.get("artboards"));
    let mut abs: Vec<Ab> = Vec::new();
    for (i, a) in all_abs.iter().filter_map(|a| a.as_object()).take(MAX_ARTBOARDS).enumerate() {
        let empty = Obj::new();
        let rect = obj(a.get("rect")).unwrap_or(&empty);
        let (x0, y0) = (num(rect.get("x0"), 0.0), num(rect.get("y0"), 0.0));
        let name: String = str_of(a.get("name"), &format!("Artboard {}", i + 1)).chars().take(200).collect();
        let (w, h) = (jround(num(rect.get("x1"), 0.0) - x0), jround(num(rect.get("y1"), 0.0) - y0));
        if w >= 1.0 && h >= 1.0 && w <= 16384.0 && h <= 16384.0 {
            abs.push(Ab { name, x: x0, y: y0, width: w, height: h });
        }
    }
    if all_abs.len() > abs.len() {
        let d = all_abs.len() - abs.len();
        let _ = d;
        r.left.add("abs", |n, _| format!("{} with no sensible size: left out.", plural(n, "artboard")), "");
    }
    if abs.is_empty() {
        // No artboard: the picture is wherever the shapes are.
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &r.placed {
            if let Some(b) = p.bbox {
                x0 = x0.min(b.x0);
                y0 = y0.min(b.y0);
                x1 = x1.max(b.x1);
                y1 = y1.max(b.y1);
            }
        }
        if !x0.is_finite() {
            return Err(Problem::new("That VectorCraft file has no artboard and nothing drawn in it."));
        }
        abs.push(Ab { name: "Artboard 1".into(), x: x0.floor(), y: y0.floor(), width: jmax(1.0, (x1 - x0).ceil().min(16384.0)), height: jmax(1.0, (y1 - y0).ceil().min(16384.0)) });
        r.info.push("The file has no artboard, so the drawing is sized to fit everything in it.".into());
    }
    let inside = |b: Option<BBox>, a: &Ab| b.is_some_and(|b| (b.x0 + b.x1) / 2.0 >= a.x && (b.x0 + b.x1) / 2.0 <= a.x + a.width && (b.y0 + b.y1) / 2.0 >= a.y && (b.y0 + b.y1) / 2.0 <= a.y + a.height);
    let mut boards: Vec<CraftBoard> = abs.iter().map(|a| CraftBoard { name: a.name.clone(), x: a.x, y: a.y, width: a.width, height: a.height, layers: Vec::new() }).collect();
    for (bi, a) in abs.iter().enumerate() {
        for (li, l) in r.layers.iter().enumerate() {
            let own: Vec<&Placed> = r.placed.iter().filter(|p| p.layer == li && (abs.len() == 1 || inside(p.bbox, a))).collect();
            if own.is_empty() && abs.len() > 1 {
                continue;
            }
            boards[bi].layers.push(VectorLayerIn { name: l.name.clone(), visible: l.visible, opacity: l.opacity, locked: l.locked, shapes: own.iter().map(|p| move_shape(&p.shape, 1.0, -a.x, -a.y)).collect() });
        }
    }
    if abs.len() > 1 {
        let outside = r.placed.iter().filter(|p| !abs.iter().any(|a| inside(p.bbox, a))).count();
        if outside > 0 {
            r.left.add("outside", |n, _| format!("{} that sit outside every artboard: left out.", plural(n, "shape")), "");
        }
    }
    for b in boards.iter_mut() {
        if b.layers.is_empty() {
            b.layers.push(VectorLayerIn { name: "Layer 1".into(), visible: true, opacity: None, locked: false, shapes: Vec::new() });
        }
    }
    r.counts.layers = r.layers.len();

    // ---------------------------------------------------------------- swatches
    let mut swatches: Vec<(String, String)> = Vec::new();
    let (mut gradient_swatches, mut spot) = (0usize, 0usize);
    let mut add_swatch = |s: &Value, r: &mut Reader| {
        let Some(s) = s.as_object() else { return };
        let Some(paint) = obj(s.get("paint")) else { return };
        let ty = str_of(paint.get("type"), "");
        if ty == "none" {
            return;
        }
        if ty != "solid" {
            gradient_swatches += 1;
            return;
        }
        let Some((c, conv)) = craft_color(paint.get("color"), 1.0) else { return };
        if let Some(cv) = conv {
            r.converted.get_or_insert(cv);
        }
        if is_true(s.get("spot")) {
            spot += 1;
        }
        let color = to_hex(c);
        let name: String = str_of(s.get("name"), &color).chars().take(80).collect();
        let name = if name.is_empty() { color.clone() } else { name };
        if swatches.iter().any(|(n, c2)| *n == name && *c2 == color) || swatches.len() >= MAX_SWATCHES {
            return;
        }
        swatches.push((name, color));
    };
    for s in arr(doc.get("swatches")) {
        add_swatch(s, &mut r);
    }
    for g in arr(doc.get("swatch_groups")) {
        if let Some(g) = g.as_object() {
            for s in arr(g.get("swatches")) {
                add_swatch(s, &mut r);
            }
        }
    }
    if gradient_swatches > 0 {
        let g = gradient_swatches;
        r.left.add("gswatch", move |_, _| format!("{}: swatches here are single colours, so they were left out.", if g == 1 { "1 gradient or pattern swatch".to_string() } else { format!("{g} gradient or pattern swatches") }), "");
    }
    if spot > 0 {
        r.info.push(format!("{} came in as ordinary colours.", plural(spot, "spot colour")));
    }
    if let Some(c) = r.converted {
        r.info.push(format!("{c} colours were turned into screen (RGB) colours with a plain conversion, so they can look a little different from print."));
    }
    let title: String = str_of(doc.get("title"), "").chars().take(200).collect();
    Ok(VectorcraftFile { title, boards, swatches, left: r.left.sentences(), info: r.info, counts: r.counts })
}
