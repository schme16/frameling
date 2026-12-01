//! An SVG as Frameling shapes (`src/import/svg/convert.ts`): paths, rectangles, ellipses, lines and polygons with fills, strokes, gradients
//! and transforms; groups kept as groups; Inkscape and Illustrator layers as layers; text as text. What it can't carry (filters, masks, clip
//! paths, patterns, pictures, markers, dashes, animation) is counted and said, never dropped quietly.

use super::css::{Decls, Sheet, add_sheet, parse_decls, sheet_style};
use super::path_data::{Pt, SubPath, V, parse_path_data};
use super::values::*;
use super::xml::{XmlEl, element_kids, local_name, parse_xml, text_of};
use crate::common::Problem;
use fl_doc::doc::uid;
use fl_format::load::js::n as num_value;
use fl_geom::js::{clamp, hypot, max as js_max, round as js_round};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::OnceLock;

const MAX_SHAPES: usize = 60_000;
const MAX_USE_DEPTH: usize = 24;
/// Elements looked at in all, so a file whose <use> copies copies of copies can't run for ever.
const MAX_VISITS: usize = 1_500_000;

pub struct SvgLayerOut {
    pub name: String,
    pub visible: bool,
    pub shapes: Vec<Value>,
}

pub struct Counts {
    pub shapes: usize,
    pub groups: usize,
    pub text: usize,
    pub gradients: usize,
}

pub struct SvgImport {
    /// The size of the drawing in pixels, from the file's width and height (or its viewBox).
    pub width: f64,
    pub height: f64,
    /// Bottom first. Never empty.
    pub layers: Vec<SvgLayerOut>,
    /// Sentences about what could not come across, in plain words.
    pub left: Vec<String>,
    /// Good to know, not a loss.
    pub info: Vec<String>,
    pub counts: Counts,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
fn pl(n: usize, one: &str) -> String {
    plural(n, one, &format!("{one}s"))
}

/// The sentence for each kind of leftover, in the order they are listed in; the last flag says it is only approximate.
const KEYS: [(&str, bool); 21] = [
    ("filter", false), ("mask", false), ("clip", false), ("pattern", false), ("image", false), ("marker", false), ("dash", false), ("anim", false), ("textPath", false),
    ("blend", false), ("groupOpacity", true), ("fillRule", true), ("spread", true), ("focal", true), ("broken", false), ("css", false), ("hidden", false), ("missing", false),
    ("nested", true), ("foreign", false), ("tooMany", false),
];

fn said(k: &str, n: usize) -> String {
    match k {
        "filter" => format!("{} (blurs, shadows and the like): the shapes are there without the effect.", pl(n, "filter effect")),
        "mask" => format!("{}: the masked shapes show in full.", pl(n, "mask")),
        "clip" => format!("{}: the shapes show in full, not cut to the clip.", pl(n, "clipping path")),
        "pattern" => format!("{}: filled with plain grey instead.", pl(n, "pattern fill")),
        "image" => format!("{} inside the file. Bring a picture in on its own with File > Import.", pl(n, "picture")),
        "marker" => format!("{} (arrowheads and the like).", pl(n, "line end marker")),
        "dash" => format!("{} came in solid, because lines can't be dashed here yet.", pl(n, "dashed line")),
        "anim" => format!("{} inside the file: you get the drawing as it starts.", pl(n, "animation")),
        "textPath" => format!("{} of text along a curve: left out.", pl(n, "piece")),
        "blend" => format!("{} with a blend mode (multiply, screen and the like) came in as normal.", pl(n, "shape")),
        "groupOpacity" => format!("{} with see-through set on the whole group: each shape inside took the same see-through on its own, so overlaps may look a little different.", pl(n, "group")),
        "fillRule" => format!("{} filled with the \"nonzero\" rule where parts overlap: they fill the even-odd way here, so an overlap may show as a hole.", pl(n, "shape")),
        "spread" => format!("{} that repeats or reflects: it stretches once instead.", pl(n, "gradient")),
        "focal" => format!("{} with an off-centre focal point: centred instead.", pl(n, "radial gradient")),
        "broken" => format!("{} with path data that stops making sense part way: what could be read is kept.", pl(n, "shape")),
        "css" => format!("{} too complicated to apply (rules about children, hover and the like).", pl(n, "style rule")),
        "hidden" => format!("{} (set not to show) were not brought in.", pl(n, "hidden shape")),
        "missing" => format!("{} to something that isn't in the file (a gradient or a shape): left out.", pl(n, "reference")),
        "nested" => format!("{} inside another group: groups come in one level deep.", pl(n, "group")),
        "foreign" => format!("{} (foreignObject): left out.", pl(n, "embedded web element")),
        _ => format!("{} past the limit of {}: left out.", pl(n, "shape"), "60,000"),
    }
}

// ---------------------------------------------------------------- styles

const PRES: [&str; 27] = [
    "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity", "stroke-linejoin", "stroke-linecap", "stroke-dasharray", "opacity", "color", "display", "visibility",
    "font-family", "font-size", "font-weight", "font-style", "text-anchor", "letter-spacing", "mix-blend-mode", "filter", "clip-path", "mask", "stop-color", "stop-opacity", "marker-start",
    "marker-mid",
];

#[derive(Clone, Debug)]
struct Style {
    fill: String,
    fill_opacity: f64,
    fill_rule: String,
    stroke: String,
    stroke_opacity: f64,
    stroke_width: String,
    linejoin: String,
    linecap: String,
    dash: bool,
    color: String,
    font_family: String,
    font_size: f64,
    font_weight: f64,
    italic: bool,
    anchor: String,
    letter_spacing: f64,
    visibility: bool,
}

fn base_style() -> Style {
    Style {
        fill: "black".into(), fill_opacity: 1.0, fill_rule: "nonzero".into(), stroke: "none".into(), stroke_opacity: 1.0, stroke_width: "1".into(), linejoin: "miter".into(), linecap: "butt".into(), dash: false,
        color: "black".into(), font_family: "sans-serif".into(), font_size: 16.0, font_weight: 400.0, italic: false, anchor: "start".into(), letter_spacing: 0.0, visibility: true,
    }
}

fn num01(v: Option<&str>, fallback: f64) -> f64 {
    let Some(v) = v else { return fallback };
    let t = v.trim();
    let n = if t.ends_with('%') { parse_float(t) / 100.0 } else { parse_float(t) };
    if n.is_finite() { clamp(n, 0.0, 1.0) } else { fallback }
}

fn weight_of(v: &str) -> f64 {
    match v {
        "bold" => 700.0,
        "bolder" => 800.0,
        "lighter" => 300.0,
        "normal" => 400.0,
        _ => {
            let n = parse_int(v);
            if n.is_finite() { n.min(900.0).max(100.0) } else { 400.0 }
        }
    }
}

fn inherit(parent: &Style, d: &Decls) -> Style {
    let mut s = parent.clone();
    let get = |k: &str| d.get(k).filter(|v| *v != "inherit");
    if let Some(v) = get("color") { s.color = v.into(); }
    if let Some(v) = get("fill") { s.fill = v.into(); }
    s.fill_opacity = num01(get("fill-opacity"), s.fill_opacity);
    if let Some(v) = get("fill-rule") { s.fill_rule = v.into(); }
    if let Some(v) = get("stroke") { s.stroke = v.into(); }
    s.stroke_opacity = num01(get("stroke-opacity"), s.stroke_opacity);
    if let Some(v) = get("stroke-width") { s.stroke_width = v.into(); }
    if let Some(v) = get("stroke-linejoin") { s.linejoin = v.into(); }
    if let Some(v) = get("stroke-linecap") { s.linecap = v.into(); }
    if let Some(dash) = get("stroke-dasharray") {
        s.dash = dash != "none" && parse_numbers(Some(dash)).iter().any(|n| *n > 0.0);
    }
    if let Some(ff) = get("font-family").filter(|v| !v.is_empty()) {
        let first = ff.split(',').next().unwrap_or("").trim();
        let first = first.strip_prefix(['\'', '"']).unwrap_or(first);
        let first = first.strip_suffix(['\'', '"']).unwrap_or(first);
        let first = first.strip_suffix(" Variable").unwrap_or(first);
        if !first.is_empty() {
            s.font_family = first.into();
        }
    }
    if let Some(fs) = get("font-size").filter(|v| !v.is_empty()) {
        s.font_size = parse_length(Some(fs), s.font_size, s.font_size).unwrap_or(s.font_size);
    }
    if let Some(fw) = get("font-weight").filter(|v| !v.is_empty()) {
        s.font_weight = weight_of(fw);
    }
    if let Some(fst) = get("font-style").filter(|v| !v.is_empty()) {
        s.italic = fst == "italic" || fst == "oblique";
    }
    if let Some(v) = get("text-anchor") { s.anchor = v.into(); }
    if let Some(ls) = get("letter-spacing").filter(|v| !v.is_empty() && *v != "normal") {
        s.letter_spacing = parse_length(Some(ls), 0.0, s.font_size).unwrap_or(s.letter_spacing);
    }
    if let Some(vis) = get("visibility").filter(|v| !v.is_empty()) {
        s.visibility = vis != "hidden" && vis != "collapse";
    }
    s
}

// ---------------------------------------------------------------- geometry helpers

fn transform_paths(paths: &[SubPath], m: Matrix) -> Vec<SubPath> {
    let tp = |x: f64, y: f64| apply(m, x, y);
    paths
        .iter()
        .map(|sp| SubPath {
            closed: sp.closed,
            points: sp
                .points
                .iter()
                .map(|p| {
                    let q = tp(p.x, p.y);
                    Pt { x: q.0, y: q.1, c: p.c.map(|(a, b)| (V { x: tp(a.x, a.y).0, y: tp(a.x, a.y).1 }, V { x: tp(b.x, b.y).0, y: tp(b.x, b.y).1 })) }
                })
                .collect(),
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The box of a shape, sampling its curves so a bulge is counted.
pub fn bounds_of(paths: &[SubPath]) -> Option<Bounds> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |x: f64, y: f64| {
        if x < x0 { x0 = x; }
        if x > x1 { x1 = x; }
        if y < y0 { y0 = y; }
        if y > y1 { y1 = y; }
    };
    for sp in paths {
        let mut prev: Option<Pt> = None;
        for (i, p) in sp.points.iter().enumerate() {
            add(p.x, p.y);
            if let (Some(pr), Some((c1, c2))) = (prev, p.c) {
                for k in 1..12 {
                    let t = k as f64 / 12.0;
                    let u = 1.0 - t;
                    add(u * u * u * pr.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * p.x, u * u * u * pr.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * p.y);
                }
            }
            if i == 0 {
                if let Some((c1, c2)) = p.c {
                    // A closing curve into the first point.
                    let last = sp.points[sp.points.len() - 1];
                    for k in 1..12 {
                        let t = k as f64 / 12.0;
                        let u = 1.0 - t;
                        add(u * u * u * last.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * p.x, u * u * u * last.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * p.y);
                    }
                }
            }
            prev = Some(*p);
        }
    }
    x0.is_finite().then(|| Bounds { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

fn signed_area(sp: &SubPath) -> f64 {
    let p = &sp.points;
    let mut a = 0.0;
    for i in 0..p.len() {
        let q = p[(i + 1) % p.len()];
        a += p[i].x * q.y - q.x * p[i].y;
    }
    a / 2.0
}

fn sign(x: f64) -> f64 {
    if x.is_nan() { f64::NAN } else if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }
}

/// True when an even-odd fill would show a hole that a nonzero fill wouldn't: one part inside another, turning the same way.
pub fn nonzero_differs(paths: &[SubPath]) -> bool {
    if paths.len() < 2 {
        return false;
    }
    let info: Vec<(Option<Bounds>, f64)> = paths.iter().map(|sp| (bounds_of(std::slice::from_ref(sp)), sign(signed_area(sp)))).collect();
    for i in 0..info.len() {
        for j in 0..info.len() {
            if i == j {
                continue;
            }
            let (Some(a), Some(b)) = (info[i].0, info[j].0) else { continue };
            if info[i].1 == 0.0 || info[i].1.is_nan() || info[i].1 != info[j].1 {
                continue;
            }
            if b.x >= a.x - 1e-6 && b.y >= a.y - 1e-6 && b.x + b.w <= a.x + a.w + 1e-6 && b.y + b.h <= a.y + a.h + 1e-6 {
                return true;
            }
        }
    }
    false
}

fn js(x: f64) -> String {
    fl_geom::js::num_to_string(x)
}

fn rect_paths(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64) -> Vec<SubPath> {
    let rx = rx.min(w / 2.0);
    let ry = ry.min(h / 2.0);
    if rx <= 0.0 || ry <= 0.0 {
        return vec![SubPath { closed: true, points: vec![Pt::new(x, y), Pt::new(x + w, y), Pt::new(x + w, y + h), Pt::new(x, y + h)] }];
    }
    let (rxs, rys) = (js(rx), js(ry));
    let d = format!(
        "M{} {}H{}A{rxs} {rys} 0 0 1 {} {}V{}A{rxs} {rys} 0 0 1 {} {}H{}A{rxs} {rys} 0 0 1 {} {}V{}A{rxs} {rys} 0 0 1 {} {}Z",
        js(x + rx), js(y), js(x + w - rx), js(x + w), js(y + ry), js(y + h - ry), js(x + w - rx), js(y + h), js(x + rx), js(x), js(y + h - ry), js(y + ry), js(x + rx), js(y)
    );
    parse_path_data(&d).paths
}

fn ellipse_paths(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<SubPath> {
    let (rxs, rys) = (js(rx), js(ry));
    let d = format!("M{} {}A{rxs} {rys} 0 1 1 {} {}A{rxs} {rys} 0 1 1 {} {}Z", js(cx + rx), js(cy), js(cx - rx), js(cy), js(cx + rx), js(cy));
    parse_path_data(&d).paths
}

// ---------------------------------------------------------------- reading a file

/// The text of an SVG file's bytes: plain, or gzip packed (.svgz), in UTF-8 or UTF-16.
pub fn svg_text_of(bytes: &[u8]) -> Result<String, Problem> {
    use std::io::Read;
    let mut b: Vec<u8> = bytes.to_vec();
    if b.len() > 2 && b[0] == 0x1f && b[1] == 0x8b {
        let mut out = Vec::new();
        if flate2::read::GzDecoder::new(&bytes[..]).read_to_end(&mut out).is_err() {
            return Err(Problem::new("That file looks like a packed SVG (.svgz), but it is damaged and can't be unpacked."));
        }
        b = out;
    }
    if b.len() > 1 && ((b[0] == 0xff && b[1] == 0xfe) || (b[0] == 0xfe && b[1] == 0xff)) {
        let le = b[0] == 0xff;
        let units: Vec<u16> = b[2..].chunks(2).map(|c| if c.len() == 2 { if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) } } else { 0xfffd }).collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    let s = String::from_utf8_lossy(&b).into_owned();
    Ok(s.strip_prefix('\u{feff}').map(String::from).unwrap_or(s))
}

/// Reads an SVG document. Gives a Problem in plain words when it is not one or can't be read.
pub fn import_svg(text: &str, fallback_name: &str) -> Result<SvgImport, Problem> {
    let root = match parse_xml(text) {
        Ok(r) => r,
        Err(e) => {
            let m = e.0;
            let mut c = m.chars();
            let first = c.next().map(|f| f.to_lowercase().collect::<String>()).unwrap_or_default();
            return Err(Problem::new(format!("That file isn't a readable SVG: {first}{}", c.as_str())));
        }
    };
    if local_name(&root) != "svg" {
        let what = if root.name.chars().count() > 30 { "something else".to_string() } else { format!("<{}>", root.name) };
        return Err(Problem::new(format!("That file isn't an SVG: it starts with {what} instead of <svg>.")));
    }
    Reader::new(&root, fallback_name).run()
}

enum Paint<'a> {
    None,
    Color(Rgba),
    Gradient(&'a XmlEl),
    Pattern,
}

#[derive(Clone)]
struct PathShape {
    id: String,
    paths: Vec<SubPath>,
    fill: Option<String>,
    stroke: Option<(String, f64, &'static str, &'static str)>,
    opacity: f64,
    fill_gradient: Option<Value>,
    stroke_gradient: Option<Value>,
}

enum Shape {
    Path(PathShape),
    Text(Value),
}

struct Placed {
    shape: Shape,
    gid: Option<String>,
}

struct Layer {
    name: String,
    visible: bool,
    shapes: Vec<usize>,
}

struct Reader<'a> {
    root: &'a XmlEl,
    fallback_name: String,
    counts: HashMap<&'static str, usize>,
    ids: HashMap<String, &'a XmlEl>,
    sheet: Sheet,
    layers: Vec<Layer>,
    shapes: usize,
    texts: usize,
    gradients: usize,
    text_seen: bool,
    vw: f64,
    vh: f64,
    group_parent: HashMap<String, Option<String>>,
    group_opacity_at: Vec<(String, f64)>,
    all: Vec<Placed>,
    cur: Option<usize>,
    visits: usize,
    named_groups: bool,
}

type Fail = Result<(), Problem>;

fn first_token(v: Option<&str>) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"[\s,]+").unwrap());
    v.map(|s| r.split(s).next().unwrap_or("").to_string())
}

impl<'a> Reader<'a> {
    fn new(root: &'a XmlEl, fallback_name: &str) -> Reader<'a> {
        Reader {
            root, fallback_name: fallback_name.into(), counts: HashMap::new(), ids: HashMap::new(), sheet: Sheet::default(), layers: Vec::new(), shapes: 0, texts: 0, gradients: 0, text_seen: false, vw: 0.0, vh: 0.0,
            group_parent: HashMap::new(), group_opacity_at: Vec::new(), all: Vec::new(), cur: None, visits: 0, named_groups: false,
        }
    }

    fn bump(&mut self, k: &'static str) {
        *self.counts.entry(k).or_insert(0) += 1;
    }

    fn index(&mut self, el: &'a XmlEl, depth: usize) {
        if depth > 220 {
            return;
        }
        if let Some(id) = el.attr("id").filter(|i| !i.is_empty()) {
            self.ids.entry(id.to_string()).or_insert(el);
        }
        let ln = local_name(el);
        if ln == "style" {
            add_sheet(&mut self.sheet, &text_of(el));
        }
        if matches!(ln, "animate" | "animateTransform" | "animateMotion" | "set") {
            self.bump("anim");
        }
        for k in element_kids(el) {
            self.index(k, depth + 1);
        }
    }

    /// The viewBox and size: a matrix from the file's units to pixels, and the size in pixels.
    fn viewport(&self) -> (Matrix, f64, f64) {
        let a = self.root;
        let vb = parse_numbers(a.attr("viewBox"));
        let has_vb = vb.len() == 4 && vb[2] > 0.0 && vb[3] > 0.0;
        let (vw, vh) = if has_vb { (vb[2], vb[3]) } else { (0.0, 0.0) };
        let mut w = parse_length(a.attr("width"), vw, 16.0);
        let mut h = parse_length(a.attr("height"), vh, 16.0);
        if a.attr("width").is_some_and(|x| x.trim().ends_with('%')) {
            w = None;
        }
        if a.attr("height").is_some_and(|x| x.trim().ends_with('%')) {
            h = None;
        }
        if has_vb {
            let (w, h) = match (w, h) {
                (None, None) => (vw, vh),
                (None, Some(h)) => (h * (vw / vh), h),
                (Some(w), None) => (w, w * (vh / vw)),
                (Some(w), Some(h)) => (w, h),
            };
            let par: Vec<&str> = a.attr("preserveAspectRatio").unwrap_or("").trim().split_whitespace().collect();
            let p0 = par.first().copied().unwrap_or("");
            if p0 == "none" {
                return ([w / vw, 0.0, 0.0, h / vh, (-vb[0] * w) / vw, (-vb[1] * h) / vh], w, h);
            }
            let slice = par.get(1) == Some(&"slice");
            let sc = if slice { js_max(w / vw, h / vh) } else { (w / vw).min(h / vh) };
            let align = if !p0.is_empty() && p0 != "defer" { p0 } else { "xMidYMid" };
            let ax = if align.contains("xMin") { 0.0 } else if align.contains("xMax") { 1.0 } else { 0.5 };
            let ay = if align.contains("YMin") { 0.0 } else if align.contains("YMax") { 1.0 } else { 0.5 };
            return ([sc, 0.0, 0.0, sc, (w - vw * sc) * ax - vb[0] * sc, (h - vh * sc) * ay - vb[1] * sc], w, h);
        }
        if let (Some(w), Some(h)) = (w, h) {
            if w > 0.0 && h > 0.0 {
                return (IDENTITY, w, h);
            }
        }
        (IDENTITY, w.filter(|x| *x > 0.0).unwrap_or(0.0), h.filter(|x| *x > 0.0).unwrap_or(0.0))
    }

    fn run(mut self) -> Result<SvgImport, Problem> {
        let root = self.root;
        self.index(root, 0);
        let (vm, vpw, vph) = self.viewport();
        self.vw = if vpw != 0.0 { vpw } else { 800.0 };
        self.vh = if vph != 0.0 { vph } else { 600.0 };

        static AUTO_ID: OnceLock<Regex> = OnceLock::new();
        let auto = AUTO_ID.get_or_init(|| Regex::new(r"^[A-Za-z]+-?\d+(-\d+)*$").unwrap());
        let tops: Vec<&XmlEl> = element_kids(root).filter(|k| is_drawn(local_name(k))).collect();
        self.named_groups = !tops.is_empty() && tops.iter().all(|k| local_name(k) == "g" && k.attr("id").is_some_and(|i| !i.is_empty() && !auto.is_match(i)));
        let decl = self.declared(root);
        let style = inherit(&base_style(), &decl);
        self.layers = Vec::new();
        self.walk_children(root, vm, &style, 1.0, None, 0, true, 0)?;

        let (mut width, mut height) = (vpw, vph);
        if width == 0.0 || height == 0.0 {
            // No size in the file: take the drawing's own extent.
            let mut x1: f64 = 1.0;
            let mut y1: f64 = 1.0;
            for l in &self.layers {
                for &si in &l.shapes {
                    if let Shape::Path(p) = &self.all[si].shape {
                        if let Some(b) = bounds_of(&p.paths) {
                            x1 = js_max(x1, b.x + b.w);
                            y1 = js_max(y1, b.y + b.h);
                        }
                    }
                }
            }
            if width == 0.0 { width = x1.ceil(); }
            if height == 0.0 { height = y1.ceil(); }
        }
        width = js_max(1.0, js_round(width));
        height = js_max(1.0, js_round(height));

        // Groups with a single shape are not groups; nested ones come in one level deep.
        let mut size: Vec<(String, usize)> = Vec::new();
        for a in &self.all {
            if let Some(g) = &a.gid {
                match size.iter_mut().find(|s| &s.0 == g) {
                    Some(s) => s.1 += 1,
                    None => size.push((g.clone(), 1)),
                }
            }
        }
        let size_of = |g: &str| size.iter().find(|s| s.0 == g).map(|s| s.1).unwrap_or(0);
        for a in self.all.iter_mut() {
            if a.gid.as_ref().is_some_and(|g| size_of(g) < 2) {
                a.gid = None;
            }
        }
        let real: Vec<String> = size.iter().filter(|s| s.1 >= 2).map(|s| s.0.clone()).collect();
        let groups = real.len();
        let mut nested = 0;
        for g in &real {
            let mut p = self.group_parent.get(g).cloned().flatten();
            while let Some(pp) = p.clone() {
                if size_of(&pp) >= 2 {
                    break;
                }
                p = self.group_parent.get(&pp).cloned().flatten();
            }
            if p.is_some() {
                nested += 1;
            }
        }
        if nested > 0 {
            *self.counts.entry("nested").or_insert(0) += nested;
        }
        for (g, o) in &self.group_opacity_at {
            if size_of(g) >= 2 && *o < 1.0 {
                *self.counts.entry("groupOpacity").or_insert(0) += 1;
            }
        }
        if !self.sheet.skipped.is_empty() {
            *self.counts.entry("css").or_insert(0) += self.sheet.skipped.len();
        }

        let mut order: Vec<Layer> = Vec::new();
        let layers = std::mem::take(&mut self.layers);
        let first = layers.first().map(|l| (l.name.clone(), l.visible, l.shapes.clone()));
        for l in layers {
            if !l.shapes.is_empty() {
                order.push(l);
            }
        }
        if order.is_empty() {
            let (name, visible, shapes) = first.unwrap_or((self.fallback_name.clone(), true, Vec::new()));
            order.push(Layer { name, visible, shapes });
        }
        let mut left = Vec::new();
        let mut info = Vec::new();
        for (k, approx) in KEYS {
            if let Some(&n) = self.counts.get(k).filter(|n| **n > 0) {
                if approx { info.push(said(k, n)) } else { left.push(said(k, n)) }
            }
        }
        // `left` and `info` keep the order of KEYS: the approximate ones are filtered into their own list in the same pass.
        if self.text_seen {
            info.push("Text came in as text, so it shows in a font this computer has. If the original font is missing it will look a little different.".into());
        }
        let all: Vec<Placed> = std::mem::take(&mut self.all);
        let mut values: Vec<Option<Value>> = all.into_iter().map(|p| Some(shape_value(p))).collect();
        let layers: Vec<SvgLayerOut> = order.into_iter().map(|l| SvgLayerOut { name: l.name, visible: l.visible, shapes: l.shapes.iter().map(|&i| values[i].take().unwrap_or(Value::Null)).collect() }).collect();
        Ok(SvgImport { width, height, layers, left, info, counts: Counts { shapes: self.shapes, groups, text: self.texts, gradients: self.gradients } })
    }

    fn declared(&self, el: &XmlEl) -> Decls {
        let mut d = Decls::default();
        for (k, v) in &el.attrs {
            if PRES.contains(&k.as_str()) || k == "marker-end" {
                d.set(k, v.trim());
            }
        }
        d.assign(&sheet_style(&self.sheet, el));
        if let Some(s) = el.attr("style").filter(|s| !s.is_empty()) {
            d.assign(&parse_decls(s));
        }
        d
    }

    fn layer_for(&mut self, name: String, visible: bool) -> usize {
        self.layers.push(Layer { name, visible, shapes: Vec::new() });
        self.layers.len() - 1
    }

    fn default_layer(&mut self) -> usize {
        if let Some(last) = self.layers.last() {
            if last.name == self.fallback_name {
                return self.layers.len() - 1;
            }
        }
        let n = self.fallback_name.clone();
        self.layer_for(n, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_children(&mut self, el: &'a XmlEl, ctm: Matrix, style: &Style, opacity: f64, group: Option<&str>, depth: usize, top: bool, use_depth: usize) -> Fail {
        if depth > 200 {
            return Ok(());
        }
        for k in element_kids(el) {
            self.walk(k, ctm, style, opacity, group, depth + 1, top, use_depth)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(&mut self, el: &'a XmlEl, ctm: Matrix, parent: &Style, opacity: f64, group: Option<&str>, depth: usize, top: bool, use_depth: usize) -> Fail {
        self.visits += 1;
        if self.visits > MAX_VISITS {
            return Err(Problem::new("That SVG is too complicated to bring in: it repeats shapes inside shapes so many times that Frameling gave up. Simplify it, or flatten the repeats, in the program that made it."));
        }
        if self.shapes >= MAX_SHAPES {
            self.bump("tooMany");
            return Ok(());
        }
        let name = local_name(el);
        if is_skipped(name) {
            if name == "image" {
                self.bump("image");
            }
            if name == "foreignObject" {
                self.bump("foreign");
            }
            return Ok(());
        }
        if !is_drawn(name) {
            return Ok(());
        }
        let d = self.declared(el);
        if d.get("display") == Some("none") && !(top && self.is_layer(el)) {
            self.bump("hidden");
            return Ok(());
        }
        let tr = parse_transform(el.attr("transform"));
        let mut m = ctm;
        if let Some(tr) = tr {
            m = mul(ctm, tr);
        }
        let style = inherit(parent, &d);
        let own = num01(d.get("opacity"), 1.0);
        let op = opacity * own;

        // Things the shape asks for that are not brought in.
        let set = |k: &str| d.get(k).is_some_and(|v| !v.is_empty() && v != "none");
        if set("filter") {
            self.bump("filter");
        }
        if set("mask") {
            self.bump("mask");
        }
        if set("clip-path") && !self.clip_is_frame(d.get("clip-path").unwrap(), m) {
            self.bump("clip");
        }
        if d.get("mix-blend-mode").is_some_and(|v| !v.is_empty() && v != "normal") {
            self.bump("blend");
        }

        if matches!(name, "g" | "a" | "switch" | "svg") {
            // Inkscape and Illustrator layers at the top level become layers.
            if top && self.is_layer(el) {
                let visible = d.get("display") != Some("none") && !el.attr("visibility").unwrap_or("").contains("hidden");
                let nm = self.layer_name(el);
                let l = self.layer_for(nm, visible);
                self.cur = Some(l);
                let kids: Vec<&XmlEl> = if name == "switch" { element_kids(el).take(1).collect() } else { element_kids(el).collect() };
                for k in kids {
                    self.walk(k, m, &style, op, None, depth + 1, false, use_depth)?;
                }
                self.cur = None;
                return Ok(());
            }
            let gid = uid("g");
            self.group_parent.insert(gid.clone(), group.map(String::from));
            if op < 1.0 && own < 1.0 {
                self.group_opacity_at.push((gid.clone(), own));
            }
            let mut mm = m;
            if name == "svg" && depth > 1 {
                mm = mul(m, [1.0, 0.0, 0.0, 1.0, parse_length(el.attr("x"), self.vw, 16.0).unwrap_or(0.0), parse_length(el.attr("y"), self.vh, 16.0).unwrap_or(0.0)]);
            }
            let kids: Vec<&XmlEl> = if name == "switch" { element_kids(el).take(1).collect() } else { element_kids(el).collect() };
            for k in kids {
                self.walk(k, mm, &style, op, Some(&gid), depth + 1, false, use_depth)?;
            }
            return Ok(());
        }
        if name == "use" {
            let href = el.attr("xlink:href").or(el.attr("href")).filter(|h| !h.is_empty());
            let target = href.filter(|h| h.starts_with('#')).and_then(|h| self.ids.get(&h[1..]).copied());
            let Some(target) = target.filter(|_| use_depth < MAX_USE_DEPTH) else {
                self.bump("missing");
                return Ok(());
            };
            let at = mul(m, [1.0, 0.0, 0.0, 1.0, parse_length(el.attr("x"), self.vw, 16.0).unwrap_or(0.0), parse_length(el.attr("y"), self.vh, 16.0).unwrap_or(0.0)]);
            let tn = local_name(target);
            let gid = uid("g");
            self.group_parent.insert(gid.clone(), group.map(String::from));
            if tn == "symbol" {
                for k in element_kids(target) {
                    self.walk(k, at, &style, op, Some(&gid), depth + 1, false, use_depth + 1)?;
                }
            } else {
                // The referenced element is drawn in place, even though it sits in <defs>.
                self.draw(target, at, &style, op, Some(&gid), use_depth + 1, depth, None)?;
            }
            return Ok(());
        }
        self.draw(el, m, &style, op, group, use_depth, depth, Some(d))
    }

    fn is_layer(&self, el: &XmlEl) -> bool {
        if local_name(el) != "g" {
            return false;
        }
        el.attr("inkscape:groupmode") == Some("layer") || (el.attr("data-name").is_some() && el.attr("id").is_some()) || self.named_groups
    }

    fn layer_name(&self, el: &XmlEl) -> String {
        static HEX: OnceLock<Regex> = OnceLock::new();
        let given = el.attr("inkscape:label").or(el.attr("data-name"));
        let fallback = format!("Layer {}", self.layers.len() + 1);
        let n = given.or(el.attr("id")).map(String::from).unwrap_or_else(|| fallback.clone());
        let hex = HEX.get_or_init(|| Regex::new(r"_x([0-9A-Fa-f]{2})_").unwrap());
        let plain = hex.replace_all(&n, |c: &regex::Captures| char::from(u8::from_str_radix(&c[1], 16).unwrap()).to_string()).into_owned();
        static SEP: OnceLock<Regex> = OnceLock::new();
        let plain = if given.is_none() { SEP.get_or_init(|| Regex::new(r"[_-]+").unwrap()).replace_all(&plain, " ").into_owned() } else { plain };
        let t: String = plain.trim().chars().take(80).collect();
        if t.is_empty() { fallback } else { t }
    }

    /// A clip that is just the whole picture (Figma and others wrap everything in one) cuts nothing.
    fn clip_is_frame(&self, value: &str, m: Matrix) -> bool {
        static R: OnceLock<Regex> = OnceLock::new();
        let id = R.get_or_init(|| Regex::new(r#"url\(\s*['"]?#([^)'"]+)['"]?\s*\)"#).unwrap()).captures(value).map(|c| c[1].to_string());
        let Some(clip) = id.and_then(|i| self.ids.get(&i).copied()) else { return false };
        if local_name(clip) != "clipPath" {
            return false;
        }
        let kids: Vec<&XmlEl> = element_kids(clip).collect();
        if kids.len() != 1 || local_name(kids[0]) != "rect" {
            return false;
        }
        let r = kids[0];
        let tr = parse_transform(r.attr("transform")).unwrap_or(IDENTITY);
        let x = parse_length(r.attr("x"), self.vw, 16.0).unwrap_or(0.0);
        let y = parse_length(r.attr("y"), self.vh, 16.0).unwrap_or(0.0);
        let (Some(w), Some(h)) = (parse_length(r.attr("width"), self.vw, 16.0), parse_length(r.attr("height"), self.vh, 16.0)) else { return false };
        let full = mul(m, tr);
        let p0 = apply(full, x, y);
        let p1 = apply(full, x + w, y + h);
        let eps = 1.5;
        p0.0.min(p1.0) <= eps && p0.1.min(p1.1) <= eps && p0.0.max(p1.0) >= self.vw - eps && p0.1.max(p1.1) >= self.vh - eps
    }

    fn place(&mut self, shape: Shape, gid: Option<&str>) {
        if self.shapes >= MAX_SHAPES {
            self.bump("tooMany");
            return;
        }
        self.shapes += 1;
        let layer = match self.cur {
            Some(c) => c,
            None => self.default_layer(),
        };
        self.all.push(Placed { shape, gid: gid.map(String::from) });
        let at = self.all.len() - 1;
        self.layers[layer].shapes.push(at);
    }

    fn paint(&mut self, value: &str, style: &Style) -> Paint<'a> {
        static R: OnceLock<Regex> = OnceLock::new();
        let v = value.trim();
        if v.is_empty() || v == "none" {
            return Paint::None;
        }
        if let Some(c) = R.get_or_init(|| Regex::new(r#"^url\(\s*['"]?#([^)'"]+)['"]?\s*\)\s*(.*)$"#).unwrap()).captures(v) {
            let el = self.ids.get(&c[1]).copied();
            let ln = el.map(local_name).unwrap_or("");
            if ln == "linearGradient" || ln == "radialGradient" {
                return Paint::Gradient(el.unwrap());
            }
            if ln == "pattern" {
                return Paint::Pattern;
            }
            self.bump("missing");
            return if c[2].is_empty() { Paint::None } else { self.paint(&c[2], style) };
        }
        if v == "currentColor" || v == "currentcolor" {
            return Paint::Color(parse_color(&style.color).unwrap_or(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
        }
        match parse_color(v) {
            Some(c) => Paint::Color(c),
            None => Paint::None,
        }
    }

    /// A paint as a colour string and, for gradients, the gradient in shape space.
    fn resolve_paint(&mut self, p: &Paint<'a>, opacity: f64, local: &[SubPath], m: Matrix) -> Option<(String, Option<Value>)> {
        match p {
            Paint::None => None,
            Paint::Pattern => {
                self.bump("pattern");
                Some((to_hex(Rgba { r: 128.0, g: 128.0, b: 128.0, a: opacity }), None))
            }
            Paint::Color(c) => Some((to_hex(Rgba { a: c.a * opacity, ..*c }), None)),
            Paint::Gradient(el) => self.gradient(el, opacity, local, m),
        }
    }

    fn gradient_attr(&self, el: &'a XmlEl, name: &str, seen: &mut Vec<*const XmlEl>) -> Option<&'a str> {
        if let Some(v) = el.attr(name) {
            return Some(v);
        }
        let href = el.attr("xlink:href").or(el.attr("href")).filter(|h| !h.is_empty());
        let next = href.filter(|h| h.starts_with('#')).and_then(|h| self.ids.get(&h[1..]).copied());
        let next = next.filter(|n| !seen.contains(&(*n as *const XmlEl)))?;
        seen.push(el as *const XmlEl);
        let ln = local_name(next);
        // Geometry only carries between gradients of the same kind.
        if ["x1", "y1", "x2", "y2", "cx", "cy", "r", "fx", "fy"].contains(&name) && ln != local_name(el) {
            return None;
        }
        self.gradient_attr(next, name, seen)
    }

    fn gradient_stops(&self, el: &'a XmlEl, seen: &mut Vec<*const XmlEl>) -> Vec<&'a XmlEl> {
        let own: Vec<&XmlEl> = element_kids(el).filter(|k| local_name(k) == "stop").collect();
        if !own.is_empty() {
            return own;
        }
        let href = el.attr("xlink:href").or(el.attr("href")).filter(|h| !h.is_empty());
        let next = href.filter(|h| h.starts_with('#')).and_then(|h| self.ids.get(&h[1..]).copied());
        let Some(next) = next.filter(|n| !seen.contains(&(*n as *const XmlEl))) else { return Vec::new() };
        seen.push(el as *const XmlEl);
        self.gradient_stops(next, seen)
    }

    fn gradient(&mut self, el: &'a XmlEl, opacity: f64, local: &[SubPath], m: Matrix) -> Option<(String, Option<Value>)> {
        let mut stops: Vec<(f64, String)> = Vec::new();
        let mut last: f64 = 0.0;
        for s in self.gradient_stops(el, &mut Vec::new()) {
            let d = self.declared(s);
            let off = num01(s.attr("offset"), 0.0);
            last = js_max(last, off);
            let c = parse_color(d.get("stop-color").unwrap_or("black")).unwrap_or(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 });
            stops.push((last, to_hex(Rgba { a: c.a * num01(d.get("stop-opacity"), 1.0) * opacity, ..c })));
        }
        if stops.is_empty() {
            return None;
        }
        if stops.len() == 1 {
            return Some((stops[0].1.clone(), None));
        }
        let radial = local_name(el) == "radialGradient";
        let attr = |this: &Self, name: &str| this.gradient_attr(el, name, &mut Vec::new());
        let spread = attr(self, "spreadMethod");
        if spread == Some("repeat") || spread == Some("reflect") {
            self.bump("spread");
        }
        let units = attr(self, "gradientUnits").unwrap_or("objectBoundingBox").to_string();
        let gt = parse_transform(attr(self, "gradientTransform")).unwrap_or(IDENTITY);
        let bbox = bounds_of(local);
        let mut space = m;
        let obb = units == "objectBoundingBox";
        let (vw, vh) = (self.vw, self.vh);
        let len = |this: &Self, name: &str, fallback: f64| -> f64 {
            let Some(raw) = attr(this, name) else { return fallback };
            let t = raw.trim();
            if obb {
                return if t.ends_with('%') { parse_float(t) / 100.0 } else { let f = parse_float(t); if f.is_nan() || f == 0.0 { 0.0 } else { f } };
            }
            let r = if name.starts_with('x') || name == "cx" || name == "fx" { vw } else if name == "r" { hypot(vw, vh) / std::f64::consts::SQRT_2 } else { vh };
            parse_length(Some(t), r, 16.0).unwrap_or(fallback)
        };
        if obb {
            match bbox {
                Some(b) if b.w > 0.0 && b.h > 0.0 => space = mul(m, [b.w, 0.0, 0.0, b.h, b.x, b.y]),
                _ => return Some((stops[0].1.clone(), None)),
            }
        }
        space = mul(space, gt);
        let stops_json: Vec<Value> = stops.iter().map(|(at, c)| json!({"at": num_value(*at), "color": c})).collect();
        let pt = |p: (f64, f64)| json!({"x": num_value(p.0), "y": num_value(p.1)});
        let gradient = if radial {
            let cx = len(self, "cx", if obb { 0.5 } else { vw / 2.0 });
            let cy = len(self, "cy", if obb { 0.5 } else { vh / 2.0 });
            let r = len(self, "r", if obb { 0.5 } else { vw.min(vh) / 2.0 });
            let fx = attr(self, "fx");
            let fy = attr(self, "fy");
            if (fx.is_some() && (len(self, "fx", cx) - cx).abs() > 1e-6) || (fy.is_some() && (len(self, "fy", cy) - cy).abs() > 1e-6) {
                self.bump("focal");
            }
            json!({"kind": "radial", "stops": stops_json, "from": pt(apply(space, cx, cy)), "to": pt(apply(space, cx + r, cy))})
        } else {
            let x1 = len(self, "x1", 0.0);
            let y1 = len(self, "y1", 0.0);
            let x2 = len(self, "x2", if obb { 1.0 } else { vw });
            let y2 = len(self, "y2", 0.0);
            json!({"kind": "linear", "stops": stops_json, "from": pt(apply(space, x1, y1)), "to": pt(apply(space, x2, y2))})
        };
        self.gradients += 1;
        Some((stops[0].1.clone(), Some(gradient)))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, el: &'a XmlEl, m: Matrix, parent_style: &Style, opacity: f64, gid: Option<&str>, use_depth: usize, depth: usize, declared: Option<Decls>) -> Fail {
        let name = local_name(el);
        let had = declared.is_some();
        let d = declared.unwrap_or_else(|| self.declared(el));
        // A referenced element (from <use>) brings its own transform, style and opacity along.
        let (mut mm, mut style, mut op) = (m, parent_style.clone(), opacity);
        if !had {
            if let Some(tr) = parse_transform(el.attr("transform")) {
                mm = mul(m, tr);
            }
            style = inherit(parent_style, &d);
            op = opacity * num01(d.get("opacity"), 1.0);
        }
        if matches!(name, "g" | "svg" | "symbol" | "a") {
            for k in element_kids(el) {
                self.walk(k, mm, &style, op, gid, depth + 1, false, use_depth)?;
            }
            return Ok(());
        }
        if name == "text" {
            self.text(el, mm, &style, op, gid);
            return Ok(());
        }
        if name == "textPath" {
            self.bump("textPath");
            return Ok(());
        }
        let (w_, h_) = (self.vw, self.vh);
        let fs = style.font_size;
        let len = |v: Option<&str>, of: f64| parse_length(v, of, fs).unwrap_or(0.0);
        let a = |k: &str| el.attr(k);
        let mut broken = false;
        let paths: Vec<SubPath>;
        match name {
            "path" => {
                let r = parse_path_data(a("d").unwrap_or(""));
                if r.problem.is_some() {
                    broken = true;
                }
                paths = r.paths;
            }
            "rect" => {
                let w = len(a("width"), w_);
                let h = len(a("height"), h_);
                if w <= 0.0 || h <= 0.0 || w.is_nan() || h.is_nan() {
                    return Ok(());
                }
                let rx0 = a("rx").map(|v| len(Some(v), w_));
                let ry0 = a("ry").map(|v| len(Some(v), h_));
                let rx = rx0.or(ry0).unwrap_or(0.0);
                let ry = ry0.unwrap_or(rx);
                paths = rect_paths(len(a("x"), w_), len(a("y"), h_), w, h, rx, ry);
            }
            "circle" => {
                let r = len(a("r"), hypot(w_, h_) / std::f64::consts::SQRT_2);
                if r <= 0.0 || r.is_nan() {
                    return Ok(());
                }
                paths = ellipse_paths(len(a("cx"), w_), len(a("cy"), h_), r, r);
            }
            "ellipse" => {
                let rx = len(a("rx"), w_);
                let ry = len(a("ry"), h_);
                if rx <= 0.0 || ry <= 0.0 || rx.is_nan() || ry.is_nan() {
                    return Ok(());
                }
                paths = ellipse_paths(len(a("cx"), w_), len(a("cy"), h_), rx, ry);
            }
            "line" => paths = vec![SubPath { closed: false, points: vec![Pt::new(len(a("x1"), w_), len(a("y1"), h_)), Pt::new(len(a("x2"), w_), len(a("y2"), h_))] }],
            "polyline" | "polygon" => {
                let nums = parse_numbers(a("points"));
                let pts: Vec<Pt> = nums.chunks_exact(2).map(|c| Pt::new(c[0], c[1])).collect();
                paths = if pts.len() >= 2 { vec![SubPath { closed: name == "polygon", points: pts }] } else { Vec::new() };
                if nums.len() % 2 == 1 {
                    broken = true;
                }
            }
            _ => return Ok(()),
        }
        if broken {
            self.bump("broken");
        }
        if paths.is_empty() {
            return Ok(());
        }
        if !style.visibility {
            self.bump("hidden");
            return Ok(());
        }

        let fill_paint = self.paint(&style.fill, &style);
        let stroke_paint = self.paint(&style.stroke, &style);
        let sw = parse_length(Some(&style.stroke_width), hypot(w_, h_) / std::f64::consts::SQRT_2, style.font_size).unwrap_or(1.0);
        let want_stroke = !matches!(stroke_paint, Paint::None) && sw > 0.0;
        // One see-through for the whole shape when fill and line share it (that is how Frameling holds it); otherwise each keeps its own.
        let fo = if matches!(fill_paint, Paint::None) { None } else { Some(style.fill_opacity) };
        let so = if want_stroke { Some(style.stroke_opacity) } else { None };
        let shared: Option<f64> = match fo {
            None => Some(so.unwrap_or(1.0)),
            Some(f) => if so.is_none() || so == Some(f) { Some(f) } else { None },
        };
        let fill = self.resolve_paint(&fill_paint, if shared.is_none() { style.fill_opacity } else { 1.0 }, &paths, mm);
        let stroke = if want_stroke { self.resolve_paint(&stroke_paint, if shared.is_none() { style.stroke_opacity } else { 1.0 }, &paths, mm) } else { None };
        if fill.is_none() && stroke.is_none() {
            return Ok(());
        }
        if want_stroke && style.dash {
            self.bump("dash");
        }
        if ["marker-start", "marker-mid", "marker-end"].iter().any(|k| d.get(k).is_some_and(|v| !v.is_empty() && v != "none")) && !matches!(name, "rect" | "circle" | "ellipse") {
            self.bump("marker");
        }
        if fill.is_some() && style.fill_rule != "evenodd" && nonzero_differs(&paths) {
            self.bump("fillRule");
        }

        let world = transform_paths(&paths, mm);
        if world.iter().any(|sp| sp.points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite())) {
            self.bump("broken");
            return Ok(());
        }
        let k = { let s = mean_scale(mm); if s == 0.0 || s.is_nan() { 1.0 } else { s } };
        let shape = PathShape {
            id: uid("sh"),
            paths: world,
            fill: fill.as_ref().map(|f| f.0.clone()),
            stroke: stroke.as_ref().map(|s| (s.0.clone(), sw * k, if style.linejoin == "round" { "round" } else if style.linejoin == "bevel" { "bevel" } else { "miter" }, if style.linecap == "round" { "round" } else if style.linecap == "square" { "square" } else { "butt" })),
            opacity: clamp(op * shared.unwrap_or(1.0), 0.0, 1.0),
            fill_gradient: fill.and_then(|f| f.1),
            stroke_gradient: stroke.and_then(|s| s.1),
        };
        self.place(Shape::Path(shape), gid);
        Ok(())
    }

    fn text(&mut self, el: &'a XmlEl, m: Matrix, style: &Style, op: f64, gid: Option<&str>) {
        if !style.visibility {
            return;
        }
        // Lines: a child span that starts a new line (its own y, or a dy) begins one.
        static WS: OnceLock<Regex> = OnceLock::new();
        let ws = WS.get_or_init(|| Regex::new(r"\s+").unwrap());
        let mut lines: Vec<String> = Vec::new();
        let mut buf = String::new();
        let mut dy_first: f64 = 0.0;
        let mut last_y: Option<String> = el.attr("y").map(String::from);
        let mut last_yn: Option<f64> = parse_length(first_token(el.attr("y")).as_deref(), self.vh, style.font_size);
        let flush = |buf: &mut String, lines: &mut Vec<String>| {
            if !buf.trim().is_empty() {
                lines.push(ws.replace_all(buf, " ").trim().to_string());
            }
            buf.clear();
        };
        struct St<'s> {
            buf: &'s mut String,
            lines: &'s mut Vec<String>,
            dy_first: &'s mut f64,
            last_y: &'s mut Option<String>,
            last_yn: &'s mut Option<f64>,
        }
        fn visit(this: &mut Reader, e: &XmlEl, style: &Style, st: &mut St, flush: &dyn Fn(&mut String, &mut Vec<String>)) {
            for k in &e.kids {
                match k {
                    super::xml::Kid::Text(t) => st.buf.push_str(t),
                    super::xml::Kid::El(k) => {
                        let ln = local_name(k);
                        if ln == "textPath" {
                            this.bump("textPath");
                            continue;
                        }
                        if ln != "tspan" {
                            continue;
                        }
                        let dy = parse_length(first_token(k.attr("dy")).as_deref(), 0.0, style.font_size);
                        let new_line = dy.is_some_and(|d| d != 0.0) || (k.attr("y").is_some() && k.attr("y") != st.last_y.as_deref());
                        let ny = k.attr("y").and_then(|y| parse_length(first_token(Some(y)).as_deref(), this.vh, style.font_size));
                        if new_line {
                            let had = !st.buf.trim().is_empty();
                            flush(st.buf, st.lines);
                            if had && (*st.dy_first == 0.0 || st.dy_first.is_nan()) {
                                let dyv = dy.filter(|d| *d != 0.0 && !d.is_nan());
                                *st.dy_first = dyv.unwrap_or(match (ny, *st.last_yn) { (Some(a), Some(b)) => a - b, _ => 0.0 });
                            }
                        }
                        if let Some(y) = k.attr("y") {
                            *st.last_y = Some(y.to_string());
                            if ny.is_some() {
                                *st.last_yn = ny;
                            }
                        }
                        visit(this, k, style, st, flush);
                    }
                }
            }
        }
        {
            let mut st = St { buf: &mut buf, lines: &mut lines, dy_first: &mut dy_first, last_y: &mut last_y, last_yn: &mut last_yn };
            visit(self, el, style, &mut st, &flush);
        }
        flush(&mut buf, &mut lines);
        if lines.is_empty() {
            return;
        }
        let text = lines.join("\n");
        let x = parse_length(first_token(el.attr("x")).as_deref(), self.vw, style.font_size).unwrap_or(0.0);
        let y = parse_length(first_token(el.attr("y")).as_deref(), self.vh, style.font_size).unwrap_or(0.0);
        let o = apply(m, x, y);
        let [a, b, c, dd, _, _] = m;
        let nz = |v: f64| if v == 0.0 || v.is_nan() { 1.0 } else { v };
        let sx = nz(hypot(a, b));
        let rot = b.atan2(a);
        let sy = nz((a * dd - b * c) / sx);
        let k = (c * rot.cos() + dd * rot.sin()) / nz(sy);
        let fill_paint = self.paint(&style.fill, style);
        let mut color = "#000000".to_string();
        match &fill_paint {
            Paint::Color(c) => color = to_hex(Rgba { a: c.a * style.fill_opacity, ..*c }),
            Paint::Gradient(el) => {
                if let Some(g) = self.gradient(el, style.fill_opacity, &[], m) {
                    color = g.0;
                }
            }
            Paint::None => return,
            Paint::Pattern => {}
        }
        self.text_seen = true;
        self.texts += 1;
        let mut s = Map::new();
        s.insert("id".into(), json!(uid("sh")));
        s.insert("type".into(), json!("text"));
        s.insert("text".into(), json!(text));
        s.insert("font".into(), json!(style.font_family));
        s.insert("size".into(), num_value(style.font_size));
        s.insert("weight".into(), num_value(style.font_weight));
        if style.italic {
            s.insert("italic".into(), json!(true));
        }
        s.insert("color".into(), json!(color));
        s.insert("align".into(), json!(if style.anchor == "middle" { "center" } else if style.anchor == "end" { "right" } else { "left" }));
        if dy_first != 0.0 && !dy_first.is_nan() && style.font_size != 0.0 {
            s.insert("lineHeight".into(), num_value(js_round((dy_first.abs() / style.font_size) * 100.0) / 100.0));
        }
        if style.letter_spacing != 0.0 {
            s.insert("letterSpacing".into(), num_value(style.letter_spacing));
        }
        s.insert("opacity".into(), num_value(clamp(op, 0.0, 1.0)));
        s.insert("transform".into(), json!({"x": num_value(o.0), "y": num_value(o.1), "scaleX": num_value(sx), "scaleY": num_value(sy), "rotation": num_value((rot * 180.0) / std::f64::consts::PI), "skew": num_value((k.atan() * 180.0) / std::f64::consts::PI)}));
        self.place(Shape::Text(Value::Object(s)), gid);
    }
}

/// A shape as the document holds it (the key order is today's).
fn shape_value(p: Placed) -> Value {
    let mut v = match p.shape {
        Shape::Text(v) => v,
        Shape::Path(s) => {
            let mut o = Map::new();
            o.insert("id".into(), json!(s.id));
            o.insert("type".into(), json!("path"));
            o.insert("paths".into(), paths_value(&s.paths));
            o.insert("fill".into(), s.fill.map(Value::String).unwrap_or(Value::Null));
            o.insert("stroke".into(), s.stroke.map(|(color, width, join, cap)| json!({"color": color, "width": num_value(width), "join": join, "cap": cap})).unwrap_or(Value::Null));
            o.insert("opacity".into(), num_value(s.opacity));
            if let Some(g) = s.fill_gradient {
                o.insert("fillGradient".into(), g);
            }
            if let Some(g) = s.stroke_gradient {
                o.insert("strokeGradient".into(), g);
            }
            Value::Object(o)
        }
    };
    if let (Some(g), Value::Object(o)) = (p.gid, &mut v) {
        o.insert("group".into(), json!(g));
    }
    v
}

/// What is never drawn by being met in the tree.
fn is_skipped(n: &str) -> bool {
    matches!(
        n,
        "defs" | "symbol" | "clipPath" | "mask" | "marker" | "pattern" | "linearGradient" | "radialGradient" | "style" | "title" | "desc" | "metadata" | "filter" | "script" | "image" | "foreignObject" | "stop"
            | "animate" | "animateTransform" | "animateMotion" | "set" | "font" | "font-face" | "view" | "cursor" | "sodipodi:namedview"
    )
}

fn is_drawn(n: &str) -> bool {
    matches!(n, "g" | "a" | "switch" | "svg" | "use" | "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "text")
}

/// Sub-paths as the document holds them: points with their curve controls.
pub fn paths_value(paths: &[SubPath]) -> Value {
    Value::Array(
        paths
            .iter()
            .map(|sp| {
                json!({"closed": sp.closed, "points": sp.points.iter().map(|pt| {
                    let mut q = Map::new();
                    q.insert("x".into(), num_value(pt.x));
                    q.insert("y".into(), num_value(pt.y));
                    if let Some((c1, c2)) = pt.c {
                        q.insert("c1".into(), json!({"x": num_value(c1.x), "y": num_value(c1.y)}));
                        q.insert("c2".into(), json!({"x": num_value(c2.x), "y": num_value(c2.y)}));
                    }
                    Value::Object(q)
                }).collect::<Vec<_>>()})
            })
            .collect(),
    )
}
