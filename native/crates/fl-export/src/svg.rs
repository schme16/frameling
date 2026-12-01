//! One frame as an SVG (`src/export/svg.ts` and `svg-look.ts`): vector layers become real paths (brush strokes as their outline
//! shape, exactly the one the canvas fills), pixel layers become one rectangle per run of same-coloured pixels, so nothing is
//! lost. Layers combine with opacity, blend modes, clipping and masks, and folders become named groups.
//!
//! Effects are SVG filters (`fx.rs`): Soften, Glow, Shadow, Colour adjust and Outline; the rest have no SVG equivalent and are left out, said
//! in the notes. A symbol whose layers have blend modes, effects, clipping or masks is composed inside its own group (`compose_symbol`), as today's
//! is. Left for a later version, and said in the notes that come back: bent (skinned) drawings, and (in the moving SVG) the looks inside a symbol.

mod fx;
mod particles;

use fl_doc::camera::{camera_view_at, layer_camera_matrix};
use fl_doc::folders::layer_tree;
use fl_doc::gradient::{sorted_stops, Stop};
use fl_doc::jv::{self, f_or, list, s};
use fl_doc::pose::{pose_at, Kinds};
use fl_format::load::Blobs;
use fl_format::types::PathShape;
use fl_geom::js::num_to_string;
use fl_geom::line_style::{dash_px_of, expand_stroke, has_line_style, ExpandOptions};
use fl_geom::outline::stroke_outline;
use fl_render::composite::{build_plan_with, PNode, PStep};
use serde_json::Value;
use std::collections::HashSet;

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn clean_zero(v: f64) -> String {
    if v == 0.0 { "0".to_string() } else { num_to_string(v) }
}

/// A number with at most 4 decimals (matrices need more than 2).
pub fn n4(v: f64) -> String {
    clean_zero(js_round(v * 10000.0) / 10000.0)
}

/// A number with at most 2 decimals and no trailing zeros.
pub fn n2(v: f64) -> String {
    clean_zero(js_round(v * 100.0) / 100.0)
}

pub(crate) fn op(v: f64) -> String {
    num_to_string(js_round(v * 1000.0) / 1000.0)
}

pub fn esc(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` as a plain colour and an opacity (SVG tools cope badly with 8 digit hex).
pub fn split_color(c: &str) -> (String, f64) {
    let t = c.trim();
    let hex = t.strip_prefix('#').filter(|h| (3..=8).contains(&h.len()) && h.chars().all(|x| x.is_ascii_hexdigit()));
    let Some(h) = hex else { return (c.to_string(), 1.0) };
    let mut h = h.to_lowercase();
    if h.len() == 3 || h.len() == 4 {
        h = h.chars().flat_map(|x| [x, x]).collect();
    }
    if h.len() == 8 {
        let a = u8::from_str_radix(&h[6..], 16).unwrap_or(255) as f64 / 255.0;
        return (format!("#{}", &h[..6]), a);
    }
    (format!("#{}", &h[..h.len().min(6)]), 1.0)
}

pub(crate) fn paint(attr: &str, color: &str, opacity: f64) -> String {
    let (c, alpha) = split_color(color);
    let o = alpha * opacity;
    let mut out = format!(" {attr}=\"{}\"", esc(&c));
    if o < 1.0 {
        out += &format!(" {attr}-opacity=\"{}\"", op(o));
    }
    out
}

fn xy(v: &Value) -> (f64, f64) {
    (f_or(v, "x", 0.0), f_or(v, "y", 0.0))
}

fn point_xy(p: Option<&Value>) -> Option<(f64, f64)> {
    p.filter(|v| v.is_object()).map(xy)
}

pub fn sub_paths_to_path_data(paths: &[Value]) -> String {
    let mut d = String::new();
    for sp in paths {
        let pts = list(sp, "points");
        if pts.is_empty() {
            continue;
        }
        d += &format!("M{} {}", n2(f_or(&pts[0], "x", 0.0)), n2(f_or(&pts[0], "y", 0.0)));
        let seg = |d: &mut String, q: &Value| match (point_xy(q.get("c1")), point_xy(q.get("c2"))) {
            (Some(c1), Some(c2)) => *d += &format!("C{} {} {} {} {} {}", n2(c1.0), n2(c1.1), n2(c2.0), n2(c2.1), n2(f_or(q, "x", 0.0)), n2(f_or(q, "y", 0.0))),
            _ => *d += &format!("L{} {}", n2(f_or(q, "x", 0.0)), n2(f_or(q, "y", 0.0))),
        };
        for q in &pts[1..] {
            seg(&mut d, q);
        }
        if jv::truthy(sp.get("closed")) {
            if point_xy(pts[0].get("c1")).is_some() && point_xy(pts[0].get("c2")).is_some() {
                seg(&mut d, &pts[0]);
            }
            d.push('Z');
        }
    }
    d
}

/// The outline of a brush stroke, smoothed the way the canvas does it (quadratic curves through midpoints).
fn stroke_to_path_data(sh: &Value) -> String {
    let Some(typed) = fl_doc::shape_geom::typed_stroke(sh) else { return String::new() };
    let pts = stroke_outline(&typed);
    let n = pts.len();
    if n < 2 {
        return String::new();
    }
    let mut d = format!("M{} {}", n2(pts[0][0]), n2(pts[0][1]));
    if n < 4 {
        for p in &pts[1..] {
            d += &format!("L{} {}", n2(p[0]), n2(p[1]));
        }
        return d + "Z";
    }
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        d += &format!("Q{} {} {} {}", n2(a[0]), n2(a[1]), n2((a[0] + b[0]) / 2.0), n2((a[1] + b[1]) / 2.0));
    }
    d + "Z"
}

fn stop_elements(stops: &[Stop]) -> String {
    stops
        .iter()
        .map(|st| {
            let (c, alpha) = split_color(&st.color);
            format!("<stop offset=\"{}\" stop-color=\"{}\"{}/>", op(st.at), esc(&c), if alpha < 1.0 { format!(" stop-opacity=\"{}\"", op(alpha)) } else { String::new() })
        })
        .collect()
}

/// `gradientKey`: the same colours in a stable string.
fn gradient_key(g: &Value) -> String {
    let r = |v: f64| num_to_string(js_round(v * 10.0) / 10.0);
    let stops: Vec<String> = list(g, "stops").iter().map(|st| format!("{}={}", num_to_string(f_or(st, "at", f64::NAN)), s(st, "color").unwrap_or("").to_lowercase())).collect();
    let (from, to) = (g.get("from").map(xy).unwrap_or((0.0, 0.0)), g.get("to").map(xy).unwrap_or((0.0, 0.0)));
    format!("{}:{}:{},{}>{},{}", s(g, "kind").unwrap_or(""), stops.join(","), r(from.0), r(from.1), r(to.0), r(to.1))
}

fn to_base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(char::from_digit(n % 36, 36).unwrap());
        n /= 36;
    }
    out.iter().rev().collect()
}

/// How far a set of paths reaches from a point, with a margin for a line's width (an angular gradient's pieces have to cover that much).
fn reach_of(paths: &[Value], from: (f64, f64), margin: f64) -> f64 {
    let mut r = 0.0f64;
    for sp in paths {
        for p in list(sp, "points") {
            for q in [Some(xy(p)), point_xy(p.get("c1")), point_xy(p.get("c2"))].into_iter().flatten() {
                r = r.max((q.0 - from.0).hypot(q.1 - from.1));
            }
        }
    }
    r + margin
}

fn pattern_size(g: &Value, reach: f64) -> f64 {
    let (from, to) = (g.get("from").map(xy).unwrap_or((0.0, 0.0)), g.get("to").map(xy).unwrap_or((0.0, 0.0)));
    (((reach.max((to.0 - from.0).hypot(to.1 - from.1)).max(1.0)) * 1.05 + 2.0) / 10.0).ceil() * 10.0
}

/// SVG has no angular gradient, so one is a pattern: a square round the centre holding thin wedges, each one plain colour (90 of
/// them, so the steps are 4 degrees). The shape then fills with `url(#id)` like any other gradient.
fn angular_pattern(id: &str, g: &Value, reach: f64) -> String {
    use fl_geom::jsmath::{atan2, cos, sin};
    let r = pattern_size(g, reach);
    let (from, to) = (g.get("from").map(xy).unwrap_or((0.0, 0.0)), g.get("to").map(xy).unwrap_or((0.0, 0.0)));
    let start = atan2(to.1 - from.1, to.0 - from.0);
    let steps = 90usize;
    // The wedge's outer corners sit past the square, so its straight edge never shows inside it. A hair of overlap hides the seams.
    let far = (r * 1.5) / cos(std::f64::consts::PI / steps as f64);
    let pt = |turn: f64| format!("{} {}", n2(from.0 + cos(start + turn * std::f64::consts::PI * 2.0) * far), n2(from.1 + sin(start + turn * std::f64::consts::PI * 2.0) * far));
    let stops: Vec<Stop> = sorted_stops(&list(g, "stops").to_vec());
    let wedges: String = (0..steps)
        .map(|i| {
            let (a, b) = (i as f64 / steps as f64, (i + 1) as f64 / steps as f64);
            let (color, alpha) = split_color(&fl_doc::gradient::color_at(&stops, (i as f64 + 0.5) / steps as f64));
            format!("<path d=\"M{} {}L{}L{}Z\" fill=\"{}\"{}/>", n2(from.0), n2(from.1), pt(a), pt(b + 0.002), esc(&color), if alpha < 1.0 { format!(" fill-opacity=\"{}\"", op(alpha)) } else { String::new() })
        })
        .collect();
    let bx = format!("{} {} {} {}", n2(from.0 - r), n2(from.1 - r), n2(r * 2.0), n2(r * 2.0));
    format!("<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"{bx}\">{wedges}</pattern>", n2(from.0 - r), n2(from.1 - r), n2(r * 2.0), n2(r * 2.0))
}

/// SVG has no diamond gradient either, so one is a pattern too: a square round the middle holding four pieces, one in each quarter,
/// each filled with a straight gradient (the diamond is a straight gradient in each quarter, mirrored).
fn diamond_pattern(id: &str, g: &Value, reach: f64) -> String {
    let r = pattern_size(g, reach);
    let (from, to) = (g.get("from").map(xy).unwrap_or((0.0, 0.0)), g.get("to").map(xy).unwrap_or((0.0, 0.0)));
    let stops = stop_elements(&sorted_stops(&list(g, "stops").to_vec()));
    // The pieces meet exactly and are drawn without edge smoothing, so each pixel belongs to one piece: no seam, and no double painting.
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx.hypot(dy);
    let (ux, uy) = if len > 1e-9 { (dx / len, dy / len) } else { (1.0, 0.0) };
    let (vx, vy) = (-uy, ux);
    let reach_len = len.max(0.001);
    let size = r * 1.5;
    let mut defs = String::new();
    let mut paths = String::new();
    for (i, (su, sv)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        let at = |a: f64, b: f64| (from.0 + ux * a * su + vx * b * sv, from.1 + uy * a * su + vy * b * sv);
        let half = reach_len / 2.0;
        let q_to = at(half, half);
        let poly = [at(-0.0, -0.0), at(size, -0.0), at(size, size), at(-0.0, size)];
        defs += &format!("<linearGradient id=\"{id}q{i}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{stops}</linearGradient>", n2(from.0), n2(from.1), n2(q_to.0), n2(q_to.1));
        paths += &format!("<path d=\"M{}Z\" fill=\"url(#{id}q{i})\" shape-rendering=\"crispEdges\"/>", poly.iter().map(|p| format!("{} {}", n2(p.0), n2(p.1))).collect::<Vec<_>>().join("L"));
    }
    let bx = format!("{} {} {} {}", n2(from.0 - r), n2(from.1 - r), n2(r * 2.0), n2(r * 2.0));
    format!("<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"{bx}\"><defs>{defs}</defs>{paths}</pattern>", n2(from.0 - r), n2(from.1 - r), n2(r * 2.0), n2(r * 2.0))
}

/// A gradient as an SVG element with a name made from its content (the same gradient twice gets the same name). `reach` is only for
/// an angular or diamond one.
fn svg_gradient(g: &Value, reach: f64) -> (String, String) {
    let kind = s(g, "kind").unwrap_or("linear");
    let mut key = gradient_key(g);
    if kind == "angular" || kind == "diamond" {
        key += &format!("|{}", num_to_string((reach / 50.0).ceil()));
    }
    let mut h: i32 = 0;
    for u in key.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(u as i32);
    }
    let id = format!("grad{}", to_base36(h as u32));
    if kind == "angular" {
        return (id.clone(), angular_pattern(&id, g, reach));
    }
    if kind == "diamond" {
        return (id.clone(), diamond_pattern(&id, g, reach));
    }
    let stops = stop_elements(&sorted_stops(&list(g, "stops").to_vec()));
    let (from, to) = (g.get("from").map(xy).unwrap_or((0.0, 0.0)), g.get("to").map(xy).unwrap_or((0.0, 0.0)));
    let def = if kind == "radial" {
        format!("<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\">{stops}</radialGradient>", n2(from.0), n2(from.1), n2((to.0 - from.0).hypot(to.1 - from.1)))
    } else {
        format!("<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{stops}</linearGradient>", n2(from.0), n2(from.1), n2(to.0), n2(to.1))
    };
    (id, def)
}

fn with_defs(defs: &[String], el: String) -> String {
    if defs.is_empty() { el } else { format!("<defs>{}</defs>{el}", defs.join("")) }
}

/// What the SVG says about a drawing, and what it could not keep.
pub struct SvgOut {
    pub svg: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct SvgOptions {
    /// Output size as a multiple of the document size (the drawing itself always keeps its own units).
    pub scale: f64,
    /// Leave the background out.
    pub transparent: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        SvgOptions { scale: 1.0, transparent: false }
    }
}

pub(crate) struct Ctx<'a> {
    pub(crate) doc: &'a Value,
    pub(crate) blobs: &'a Blobs,
    pub(crate) frame: f64,
    pub(crate) kinds: Kinds,
    pub(crate) defs: Vec<String>,
    pub(crate) notes: Vec<String>,
    pub(crate) ids: HashSet<String>,
    pub(crate) uid_n: u32,
    pub(crate) view: Option<Value>,
    /// Set while writing the moving SVG: layers are written through `anim_body` instead.
    pub(crate) anim: Option<crate::svg_anim::AnimState>,
    /// What particles share while a file is being written: soft puff gradients by colour and symbol sprites by their picture (None: each
    /// particle carries its own, as in Copy as SVG).
    pub(crate) shared: Option<Shared>,
    /// True while a whole stage is being composed (the still SVG), so a symbol with looks of its own on its layers can be composed inside
    /// its group: its filters and masks go in the file's defs.
    pub(crate) composing: bool,
    /// While a symbol's layers are being composed: the drawings its layers show, by layer id.
    pub(crate) sym: Option<Value>,
}

/// The definitions particles share (see [`Ctx::shared`]): `(id, definition)` for the puffs, `(picture, id)` for the sprites.
#[derive(Default)]
pub(crate) struct Shared {
    pub(crate) soft: Vec<(String, String)>,
    pub(crate) sprites: Vec<(String, String)>,
}

impl Shared {
    /// The `<defs>` entries: the puffs, then the sprites.
    pub(crate) fn defs(&self) -> Vec<String> {
        self.soft.iter().map(|(_, d)| d.clone()).chain(self.sprites.iter().map(|(b, id)| format!("<g id=\"{id}\">{b}</g>"))).collect()
    }
}

/// A layer name made safe as an id, unique among `used`.
pub fn layer_id(name: &str, used: &mut HashSet<String>, fallback: &str) -> String {
    let mut id = String::new();
    let mut gap = false;
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            if gap {
                id.push('-');
                gap = false;
            }
            id.push(c);
        } else {
            gap = true;
        }
    }
    if gap {
        id.push('-');
    }
    let mut id = id.trim_matches('-').to_string();
    if id.is_empty() {
        id = fallback.to_string();
    }
    if id.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        id = format!("{fallback}-{id}");
    }
    while used.contains(&id) {
        id.push('_');
    }
    used.insert(id.clone());
    id
}

impl<'a> Ctx<'a> {
    fn uid(&mut self, p: &str) -> String {
        let id = format!("{p}{}", to_base36(self.uid_n));
        self.uid_n += 1;
        id
    }

    pub(crate) fn note(&mut self, text: String) {
        if !self.notes.contains(&text) {
            self.notes.push(text);
        }
    }

    // ------------------------------------------------------------ shapes

    fn gradient_paint(&mut self, attr: &str, gr: &Value, opacity: f64, defs: &mut Vec<String>, reach: f64) -> String {
        let (id, def) = svg_gradient(gr, reach);
        defs.push(def);
        format!(" {attr}=\"url(#{id})\"{}", if opacity < 1.0 { format!(" {attr}-opacity=\"{}\"", op(opacity)) } else { String::new() })
    }

    /// One shape as SVG, in a group with its own effects' filter when it has any.
    pub(crate) fn shape_to_svg(&mut self, sh: &Value) -> String {
        let el = self.plain_shape_to_svg(sh);
        self.shape_with_effects(sh, el)
    }

    fn plain_shape_to_svg(&mut self, sh: &Value) -> String {
        match s(sh, "type").unwrap_or("") {
            "instance" => {
                if sh.get("posed").is_some_and(|p| !p.is_null()) {
                    self.instance_to_svg(sh)
                } else {
                    String::new()
                }
            }
            "stroke" => {
                let d = stroke_to_path_data(sh);
                if d.is_empty() { String::new() } else { format!("<path d=\"{d}\"{}/>", paint("fill", s(sh, "color").unwrap_or("#000000"), f_or(sh, "opacity", 1.0))) }
            }
            "fill" => {
                let paths = list(sh, "paths");
                let d = sub_paths_to_path_data(paths);
                if d.is_empty() {
                    return String::new();
                }
                let mut defs = Vec::new();
                let opacity = f_or(sh, "opacity", 1.0);
                let a = match sh.get("gradient").filter(|g| g.is_object()) {
                    Some(g) => self.gradient_paint("fill", g, opacity, &mut defs, reach_of(paths, g.get("from").map(xy).unwrap_or((0.0, 0.0)), 0.0)),
                    None => paint("fill", s(sh, "color").unwrap_or("#000000"), opacity),
                };
                with_defs(&defs, format!("<path d=\"{d}\"{a} fill-rule=\"evenodd\"/>"))
            }
            "path" => self.path_shape_to_svg(sh),
            "text" => fl_text::svg::text_to_svg(sh),
            "particles" => self.particles_to_svg(sh),
            other => {
                self.note(format!("{other} shapes were left out of the SVG for now."));
                String::new()
            }
        }
    }

    fn path_shape_to_svg(&mut self, sh: &Value) -> String {
        // Heads and a changing width become shapes of their own; dashes stay on the line as stroke-dasharray.
        let Ok(typed) = serde_json::from_value::<PathShape>(sh.clone()) else { return self.plain_path(sh) };
        if has_line_style(typed.stroke.as_ref()) {
            let parts = expand_stroke(&typed, ExpandOptions::default());
            return parts.iter().map(|p| self.plain_path(&serde_json::to_value(&p.shape).unwrap_or(Value::Null))).collect();
        }
        self.plain_path(sh)
    }

    fn plain_path(&mut self, sh: &Value) -> String {
        let paths = list(sh, "paths");
        let d = sub_paths_to_path_data(paths);
        if d.is_empty() {
            return String::new();
        }
        let mut defs = Vec::new();
        let opacity = f_or(sh, "opacity", 1.0);
        let mut a = match sh.get("fill").and_then(Value::as_str).filter(|f| !f.is_empty()) {
            Some(fill) => {
                let p = match sh.get("fillGradient").filter(|g| g.is_object()) {
                    Some(g) => self.gradient_paint("fill", g, opacity, &mut defs, reach_of(paths, g.get("from").map(xy).unwrap_or((0.0, 0.0)), 0.0)),
                    None => paint("fill", fill, opacity),
                };
                p + " fill-rule=\"evenodd\""
            }
            None => " fill=\"none\"".to_string(),
        };
        if let Some(st) = sh.get("stroke").filter(|v| v.is_object()) {
            let width = f_or(st, "width", 1.0);
            a += &match sh.get("strokeGradient").filter(|g| g.is_object()) {
                Some(g) => self.gradient_paint("stroke", g, opacity, &mut defs, reach_of(paths, g.get("from").map(xy).unwrap_or((0.0, 0.0)), width)),
                None => paint("stroke", s(st, "color").unwrap_or("#000000"), opacity),
            };
            a += &format!(" stroke-width=\"{}\" stroke-linejoin=\"{}\" stroke-linecap=\"{}\"", n2(width), s(st, "join").unwrap_or("round"), s(st, "cap").unwrap_or("round"));
            let dash: Option<Vec<f64>> = st.get("dash").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect());
            if let Some(d) = dash_px_of(dash.as_deref(), width) {
                a += &format!(" stroke-dasharray=\"{}\"", d.iter().map(|v| n4(*v)).collect::<Vec<_>>().join(" "));
                let off = match st.get("dashOffset").and_then(Value::as_f64) {
                    Some(o) if o.is_finite() => o * width,
                    _ => 0.0,
                };
                if off != 0.0 {
                    a += &format!(" stroke-dashoffset=\"{}\"", n2(off));
                }
            }
        }
        with_defs(&defs, format!("<path d=\"{d}\"{a}/>"))
    }

    // ------------------------------------------------------------ symbols

    /// A drawing bent through a mesh: one small group for each triangle, the art at rest mapped onto where the triangle is now and
    /// cut to it (today's SVG writes it as a picture; this stays vector). Each triangle is grown a hair so none shows between them.
    fn mesh_svg(&mut self, dr: &Value, ps: f64, mesh: &Value) -> String {
        let nums = |k: &str| list(mesh, k).iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect::<Vec<f64>>();
        let (src, dst, tri) = (nums("src"), nums("dst"), nums("triangles"));
        let vector = s(dr, "kind") == Some("vector");
        let shapes: Vec<&Value> = if vector { list(dr, "shapes").iter().collect() } else { Vec::new() };
        let boxes = fl_render::mesh::reach_boxes(self.doc, &shapes);
        let mut out = String::new();
        for k in tri.chunks_exact(3) {
            let at = |i: f64| (i * 2.0) as usize;
            let (ia, ib, ic) = (at(k[0]), at(k[1]), at(k[2]));
            if [ia, ib, ic].iter().any(|i| i + 1 >= src.len() || i + 1 >= dst.len()) {
                continue;
            }
            let s6 = [src[ia], src[ia + 1], src[ib], src[ib + 1], src[ic], src[ic + 1]];
            let t6 = [dst[ia], dst[ia + 1], dst[ib], dst[ib + 1], dst[ic], dst[ic + 1]];
            if s6.iter().chain(&t6).any(|x| !x.is_finite()) {
                continue;
            }
            let Some(am) = fl_doc::rig::triangle_transform(&s6, &t6) else { continue };
            let parts: Vec<String> = if vector {
                fl_render::mesh::picked(&shapes, &boxes, &fl_render::mesh::triangle_box(&s6)).into_iter().map(|x| self.shape_to_svg(x)).filter(|x| !x.is_empty()).collect()
            } else if s(dr, "kind") == Some("pixel") {
                self.pixel_rects(dr, ps)
            } else {
                Vec::new()
            };
            if parts.is_empty() {
                continue;
            }
            let (cx, cy) = ((t6[0] + t6[2] + t6[4]) / 3.0, (t6[1] + t6[3] + t6[5]) / 3.0);
            let corner = |i: usize| {
                let (dx, dy) = (t6[i * 2] - cx, t6[i * 2 + 1] - cy);
                let len = dx.hypot(dy);
                let len = if len == 0.0 { 1.0 } else { len };
                format!("{} {}", n2(t6[i * 2] + dx / len * 0.3), n2(t6[i * 2 + 1] + dy / len * 0.3))
            };
            let id = self.uid("mt");
            let m = am.iter().map(|v| n4(*v)).collect::<Vec<_>>().join(" ");
            out += &format!("<clipPath id=\"{id}\"><path d=\"M{}L{}L{}Z\"/></clipPath><g clip-path=\"url(#{id})\"><g transform=\"matrix({m})\">{}</g></g>", corner(0), corner(1), corner(2), parts.concat());
        }
        out
    }

    pub(crate) fn posed_layer_svg(&mut self, l: &Value) -> String {
        let Some(dr) = l.get("drawing") else { return String::new() };
        let ps = f_or(l, "pixelSize", 1.0);
        if let Some(mesh) = l.get("mesh").filter(|m| !m.is_null()) {
            return self.mesh_svg(dr, ps, mesh);
        }
        let parts: Vec<String> = match s(dr, "kind") {
            Some("pixel") => self.pixel_rects(dr, ps),
            Some("vector") => list(dr, "shapes").iter().map(|x| self.shape_to_svg(x)).filter(|x| !x.is_empty()).collect(),
            Some("tilemap") => match l.get("frame").and_then(Value::as_f64) {
                Some(fr) => self.tile_rects(dr, fr, ps),
                None => Vec::new(),
            },
            _ => Vec::new(),
        };
        parts.concat()
    }

    /// A symbol whose layers have looks of their own (blend modes, effects, clipping, masks, folders), composed inside its group the way
    /// the canvas does it (`composeSymbol`): one isolated group, its filters and masks in the file's defs. None outside a whole-stage
    /// composition, where the layers are written plainly instead.
    fn compose_symbol(&mut self, look: &Value) -> Option<String> {
        if !self.composing {
            return None;
        }
        let sub = serde_json::json!({"layers": look.get("layers").cloned().unwrap_or(Value::Null), "folders": look.get("folders").cloned().unwrap_or(Value::Null)});
        let tree = layer_tree(&sub);
        let include = |l: &Value| jv::truthy(l.get("visible")) && !jv::truthy(l.get("reference"));
        let steps = build_plan_with(&tree, &include, false);
        let frame = std::mem::replace(&mut self.frame, f_or(look, "frame", 0.0));
        let outer = self.sym.replace(look.get("drawings").cloned().unwrap_or(Value::Null));
        let out = self.level(&steps);
        self.frame = frame;
        self.sym = outer;
        Some(if out.is_empty() { out } else { format!("<g style=\"isolation:isolate\">{out}</g>") })
    }

    pub(crate) fn instance_to_svg(&mut self, sh: &Value) -> String {
        let posed = &sh["posed"];
        let opacity = f_or(sh, "opacity", 1.0);
        let mut inner: Vec<String> = Vec::new();
        let look = posed.get("look").filter(|l| !l.is_null());
        let looked = look.and_then(|l| self.compose_symbol(l));
        if look.is_some() && looked.is_none() {
            self.note("Blend modes, masks and effects inside a symbol are written plainly for now.".into());
        }
        match looked {
            Some(l) => {
                if !l.is_empty() {
                    inner.push(l);
                }
            }
            None => {
                for l in list(posed, "layers") {
                    let body = self.posed_layer_svg(l);
                    if body.is_empty() {
                        continue;
                    }
                    let lo = f_or(l, "opacity", 1.0);
                    inner.push(if lo < 1.0 { format!("<g opacity=\"{}\">{body}</g>", op(lo)) } else { body });
                }
            }
        }
        if inner.is_empty() || opacity <= 0.0 {
            return String::new();
        }
        let m = posed.get("matrix").and_then(Value::as_array).map(|a| a.iter().map(|v| n2(v.as_f64().unwrap_or(0.0))).collect::<Vec<_>>().join(" ")).unwrap_or_else(|| "1 0 0 1 0 0".into());
        let tint = tint_attr(sh.get("tint"));
        format!("<g transform=\"matrix({m})\"{tint}{}>{}</g>", if opacity < 1.0 { format!(" opacity=\"{}\"", op(opacity)) } else { String::new() }, inner.concat())
    }

    // ------------------------------------------------------------ pixels

    fn pixel_bytes(&self, d: &Value) -> Option<(u32, u32, Vec<u8>)> {
        let (w, h) = (f_or(d, "width", 0.0), f_or(d, "height", 0.0));
        if !(w >= 1.0 && h >= 1.0) {
            return None;
        }
        let key = d.get("pixels")?.get("$blob")?.as_str()?;
        let bytes = self.blobs.get(key)?;
        let need = w as usize * h as usize * 4;
        let mut v = bytes.clone();
        v.resize(need, 0);
        Some((w as u32, h as u32, v))
    }

    fn pixel_rects(&mut self, d: &Value, size: f64) -> Vec<String> {
        match self.pixel_bytes(d) {
            Some((w, h, px)) => rects(&px, w, h, f_or(d, "x", 0.0), f_or(d, "y", 0.0), size),
            None => Vec::new(),
        }
    }

    fn tile_rects(&mut self, d: &Value, frame: f64, size: f64) -> Vec<String> {
        let placed = fl_render::pixels::tilemap(self.doc, self.blobs, d, frame, 1.0, &kurbo::Affine::IDENTITY, (1.0e9, 1.0e9));
        match placed.as_slice() {
            [] => Vec::new(),
            [(bmp, t)] => {
                let c = t.as_coeffs();
                rects(&bmp.rgba, bmp.width, bmp.height, c[4], c[5], size)
            }
            _ => {
                self.note("A tile map laid in pieces was left out of the SVG for now.".into());
                Vec::new()
            }
        }
    }

    // ------------------------------------------------------------ layers

    pub(crate) fn drawing_to_svg(&mut self, layer: &Value, d: &Value, frame: f64) -> Vec<String> {
        let ps = if s(layer, "kind") == Some("vector") || s(layer, "kind").is_none() { 1.0 } else { f_or(layer, "pixelSize", 1.0) };
        match s(d, "kind") {
            Some("pixel") => self.pixel_rects(d, if s(layer, "kind") == Some("pixel") { f_or(layer, "pixelSize", 1.0) } else { 1.0 }),
            Some("tilemap") => self.tile_rects(d, frame, if s(layer, "kind") == Some("tilemap") { f_or(layer, "pixelSize", 1.0) } else { 1.0 }),
            Some("vector") => {
                let _ = ps;
                list(d, "shapes").iter().map(|x| self.shape_to_svg(x)).filter(|x| !x.is_empty()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn layer_to_svg(&mut self, layer: &Value, id: &str) -> String {
        let doc = self.doc;
        let Some(d) = pose_at(&self.kinds, doc, layer, self.frame, 0) else { return String::new() };
        if s(&d, "kind") == Some("camera") {
            return String::new();
        }
        let inner = self.drawing_to_svg(layer, &d, self.frame);
        if inner.is_empty() {
            return String::new();
        }
        // Opacity, blend mode and effects go on the groups around it.
        format!("<g id=\"{}\"{}>\n{}\n</g>", esc(id), if s(&d, "kind") != Some("vector") { " shape-rendering=\"crispEdges\"" } else { "" }, inner.join("\n"))
    }

    /// A layer's content: its drawings and camera move, without its own opacity, blend or effects.
    fn body(&mut self, layer: &Value) -> String {
        // Inside a symbol's own composition a layer is just the drawing its symbol shows (no camera, no group of its own).
        if let Some(drawings) = &self.sym {
            let pl = s(layer, "id").and_then(|id| drawings.get(id)).cloned();
            return pl.map(|pl| self.posed_layer_svg(&pl)).unwrap_or_default();
        }
        if self.anim.is_some() {
            return self.anim_body(layer);
        }
        let mut ids = std::mem::take(&mut self.ids);
        let id = layer_id(s(layer, "name").unwrap_or(""), &mut ids, "layer");
        self.ids = ids;
        let g = self.layer_to_svg(layer, &id);
        if g.is_empty() {
            return g;
        }
        // Seen through the camera, like every other export.
        match layer_camera_matrix(self.doc, layer, self.view.as_ref()) {
            Some(m) => format!("<g transform=\"matrix({})\">\n{g}\n</g>", m.iter().map(|v| n4(*v)).collect::<Vec<_>>().join(" ")),
            None => g,
        }
    }

    // ------------------------------------------------------------ how layers combine

    fn silhouette(&mut self, white: bool) -> String {
        let id = if white { "fl-white" } else { "fl-black" };
        if !self.defs.iter().any(|d| d.contains(&format!("id=\"{id}\""))) {
            let v = if white { 1 } else { 0 };
            let (w, h) = (f_or(self.doc, "width", 0.0), f_or(self.doc, "height", 0.0));
            self.defs.push(format!("<filter id=\"{id}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"><feColorMatrix type=\"matrix\" values=\"0 0 0 0 {v} 0 0 0 0 {v} 0 0 0 0 {v} 0 0 0 1 0\"/></filter>", num_to_string(-w), num_to_string(-h), num_to_string(w * 3.0), num_to_string(h * 3.0)));
        }
        id.to_string()
    }

    /// A <mask> showing what `content` covers (or hiding it), in stage space.
    fn mask_of(&mut self, content: &str, hide: bool) -> String {
        let id = self.uid("mk");
        let (w, h) = (f_or(self.doc, "width", 0.0), f_or(self.doc, "height", 0.0));
        let bx = format!("x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"", num_to_string(-w), num_to_string(-h), num_to_string(w * 3.0), num_to_string(h * 3.0));
        let sil = self.silhouette(!hide);
        self.defs.push(format!("<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" {bx}>{}<g filter=\"url(#{sil})\">{content}</g></mask>", if hide { format!("<rect {bx} fill=\"#fff\"/>") } else { String::new() }));
        id
    }

    /// A layer or folder with its effects, before its own opacity and blend mode.
    fn picture(&mut self, node: &PNode) -> String {
        match node {
            PNode::Layer(l) => {
                let inner = self.body(l);
                self.with_filter(inner, l)
            }
            PNode::Folder { folder, steps, .. } => {
                let inner = self.level(steps);
                self.with_filter(inner, folder)
            }
        }
    }

    /// A picture in a group that has its look's effects as a filter (the picture itself when it has none).
    fn with_filter(&mut self, inner: String, look: &Value) -> String {
        if inner.is_empty() {
            return inner;
        }
        let name = s(look, "name").unwrap_or("").to_string();
        let filter = self.effects_filter(list(look, "effects"), Some(&name));
        look_group(&inner, &Look { filter: (!filter.is_empty()).then_some(filter), ..Look::default() })
    }

    fn step(&mut self, node: &PNode, clips: &[&Value]) -> String {
        if let PNode::Folder { folder, .. } = node {
            // The folder's group goes round everything it draws (a folder that changes nothing is a plain group).
            let out = self.step_inner(node, clips);
            if out.is_empty() {
                return out;
            }
            let mut ids = std::mem::take(&mut self.ids);
            let id = layer_id(s(folder, "name").unwrap_or(""), &mut ids, "folder");
            self.ids = ids;
            return format!("<g id=\"{}\" inkscape:label=\"{}\">{out}</g>", esc(&id), esc(s(folder, "name").unwrap_or("")));
        }
        self.step_inner(node, clips)
    }

    fn step_inner(&mut self, node: &PNode, clips: &[&Value]) -> String {
        let look: &Value = match node {
            PNode::Layer(l) => l,
            PNode::Folder { folder, .. } => folder,
        };
        let opacity = f_or(look, "opacity", 1.0);
        if opacity <= 0.0 {
            return String::new();
        }
        if let PNode::Folder { steps, isolate: false, .. } = node {
            if clips.is_empty() {
                return self.level(steps);
            }
        }
        let pic = self.picture(node);
        if pic.is_empty() {
            return String::new();
        }
        let blend = s(look, "blend");
        if clips.is_empty() {
            return look_group(&pic, &Look { opacity: Some(opacity), blend, ..Look::default() });
        }
        // Clipped layers are kept inside the base's picture: a mask made from a reference to it.
        let base_id = self.uid("base");
        let mut parts = vec![format!("<g id=\"{base_id}\">{pic}</g>")];
        for cl in clips {
            if f_or(cl, "opacity", 1.0) <= 0.0 {
                continue;
            }
            let c = self.step(&PNode::Layer(cl), &[]);
            if c.is_empty() {
                continue;
            }
            let mk = self.mask_of(&format!("<use href=\"#{base_id}\"/>"), false);
            parts.push(look_group(&c, &Look { mask: Some(mk), ..Look::default() }));
        }
        look_group(&parts.concat(), &Look { opacity: Some(opacity), blend, ..Look::default() })
    }

    pub(crate) fn level(&mut self, steps: &[PStep]) -> String {
        let mut acc = String::new();
        for st in steps {
            match st {
                PStep::Mask(l) => {
                    if acc.is_empty() {
                        continue;
                    }
                    let m = self.picture(&PNode::Layer(l));
                    let hide = s(l, "mask") == Some("hide");
                    if m.is_empty() {
                        if !hide {
                            acc.clear();
                        }
                        continue;
                    }
                    let mk = self.mask_of(&m, hide);
                    acc = look_group(&acc, &Look { mask: Some(mk), ..Look::default() });
                }
                PStep::Draw { node, clips } => {
                    let c = self.step(node, clips);
                    acc += &c;
                }
            }
        }
        acc
    }
}

#[derive(Default)]
struct Look<'a> {
    filter: Option<String>,
    opacity: Option<f64>,
    blend: Option<&'a str>,
    mask: Option<String>,
}

// CSS has no Subtract or Divide: those layers stay Normal in SVG.
fn blend_css(b: Option<&str>) -> String {
    match b {
        Some(b) if !b.is_empty() && b != "normal" && b != "subtract" && b != "divide" => format!("mix-blend-mode:{}", if b == "add" || b == "linear-dodge" { "plus-lighter" } else { b }),
        _ => String::new(),
    }
}

/// A group with a look: a filter, opacity, blend mode and a mask (attributes only where they do something).
fn look_group(inner: &str, look: &Look) -> String {
    let mut a = String::new();
    if let Some(f) = &look.filter {
        a += &format!(" filter=\"url(#{f})\"");
    }
    if let Some(o) = look.opacity {
        if o < 1.0 {
            a += &format!(" opacity=\"{}\"", n4(o));
        }
    }
    let css = blend_css(look.blend);
    if !css.is_empty() {
        a += &format!(" style=\"{css}\"");
    }
    if let Some(m) = &look.mask {
        a += &format!(" mask=\"url(#{m})\"");
    }
    if a.is_empty() { inner.to_string() } else { format!("<g{a}>{inner}</g>") }
}

pub(crate) fn tint_attr(tint: Option<&Value>) -> String {
    let Some(t) = tint.filter(|t| t.is_object() && f_or(t, "amount", 0.0) > 0.0) else { return String::new() };
    let (c, alpha) = split_color(s(t, "color").unwrap_or("#000000"));
    let a = js_round((f_or(t, "amount", 0.0) * alpha).min(1.0) * 1000.0);
    format!(" filter=\"url(#tint-{}-{})\"", c[1..].to_lowercase(), num_to_string(a))
}

/// The tint filters a finished SVG refers to (`url(#tint-rrggbb-aaaa)`), as <filter> definitions.
pub(crate) fn tint_defs(svg: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = svg;
    while let Some(i) = rest.find("url(#tint-") {
        let after = &rest[i + "url(#tint-".len()..];
        let Some(end) = after.find(')') else { break };
        let spec = &after[..end];
        rest = &after[end..];
        let Some((hex, amount)) = spec.split_once('-') else { continue };
        if hex.len() != 6 || !hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) || amount.is_empty() || amount.len() > 4 || !amount.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let id = format!("tint-{hex}-{amount}");
        if out.iter().any(|d| d.contains(&format!("id=\"{id}\""))) {
            continue;
        }
        let a: f64 = amount.parse().unwrap_or(0.0);
        out.push(format!("<filter id=\"{id}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\" color-interpolation-filters=\"sRGB\"><feFlood flood-color=\"#{hex}\" flood-opacity=\"{}\"/><feComposite in2=\"SourceGraphic\" operator=\"atop\"/></filter>", n4(a / 1000.0)));
    }
    out
}

fn hex2(v: u8) -> String {
    format!("{v:02x}")
}

/// Rectangles for a pixel drawing: runs of one colour along each row, and identical runs on following rows joined into one
/// taller rectangle.
fn rects(px: &[u8], width: u32, height: u32, ox: f64, oy: f64, size: f64) -> Vec<String> {
    #[derive(Clone)]
    struct Open {
        y: u32,
        h: u32,
        x: u32,
        w: u32,
        fill: String,
        alpha: Option<f64>,
    }
    let mut all: Vec<Open> = Vec::new();
    // Which rectangle (an index into `all`) a run on the row above belongs to.
    let mut prev: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for y in 0..height {
        let mut cur: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut x = 0;
        while x < width {
            let i = ((y * width + x) * 4) as usize;
            let a = px[i + 3];
            if a == 0 {
                x += 1;
                continue;
            }
            let mut x2 = x + 1;
            while x2 < width {
                let j = ((y * width + x2) * 4) as usize;
                if px[j] != px[i] || px[j + 1] != px[i + 1] || px[j + 2] != px[i + 2] || px[j + 3] != a {
                    break;
                }
                x2 += 1;
            }
            let fill = hex2(px[i]) + &hex2(px[i + 1]) + &hex2(px[i + 2]) + &if a < 255 { format!(":{}", n2(a as f64 / 255.0)) } else { String::new() };
            let key = format!("{x}:{}:{fill}", x2 - x);
            if let Some(&above) = prev.get(&key) {
                all[above].h += 1;
                cur.insert(key, above);
            } else {
                let alpha = (a < 255).then(|| a as f64 / 255.0);
                all.push(Open { y, h: 1, x, w: x2 - x, fill: fill.split(':').next().unwrap_or("").to_string(), alpha });
                cur.insert(key, all.len() - 1);
            }
            x = x2;
        }
        prev = cur;
    }
    all.iter()
        .map(|r| format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#{}\"{}/>", n2((r.x as f64 + ox) * size), n2((r.y as f64 + oy) * size), n2(r.w as f64 * size), n2(r.h as f64 * size), r.fill, r.alpha.map(|a| format!(" fill-opacity=\"{}\"", n2(a))).unwrap_or_default()))
        .collect()
}

/// The shapes as a small SVG document sized to the box round them (`shapesToSvg`, Edit > Copy as SVG). `bounds` is that box (left, top,
/// width, height). Gives the SVG text and how many shapes could not be written (a symbol, say), or None when nothing could be.
pub fn shapes_to_svg(doc: &Value, blobs: &Blobs, shapes: &[Value], bounds: (f64, f64, f64, f64)) -> Option<(String, usize)> {
    let (x, y, w, h) = bounds;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let mut cx = Ctx { doc, blobs, frame: 0.0, kinds: fl_particles::kind::kinds(), defs: Vec::new(), notes: Vec::new(), ids: HashSet::new(), uid_n: 0, view: None, anim: None, shared: None, composing: false, sym: None };
    let (mut body, mut left) = (Vec::new(), 0usize);
    for sh in shapes {
        let el = cx.shape_to_svg(sh);
        if el.is_empty() {
            left += 1;
        } else {
            body.push(el);
        }
    }
    if body.is_empty() {
        return None;
    }
    let defs = if cx.defs.is_empty() { String::new() } else { format!("<defs>{}</defs>", cx.defs.join("")) };
    Some((format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">{}{}</svg>", n2(x), n2(y), n2(w), n2(h), n2(w), n2(h), defs, body.join("")), left))
}

/// One frame as SVG, and plain words about anything SVG couldn't keep.
pub fn frame_svg_export(doc: &Value, blobs: &Blobs, frame: f64, opts: SvgOptions) -> SvgOut {
    let (dw, dh) = (f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
    let w = js_round(dw * opts.scale).max(1.0);
    let h = js_round(dh * opts.scale).max(1.0);
    let mut cx = Ctx { doc, blobs, frame, kinds: fl_particles::kind::kinds(), defs: Vec::new(), notes: Vec::new(), ids: HashSet::new(), uid_n: 0, view: camera_view_at(doc, frame), anim: None, shared: Some(Shared::default()), composing: true, sym: None };
    let tree = layer_tree(doc);
    let include = |l: &Value| jv::truthy(l.get("visible")) && !jv::truthy(l.get("reference")) && s(l, "kind") != Some("camera");
    let steps = build_plan_with(&tree, &include, false);
    let out = cx.level(&steps);
    // Masks at the stage level cut the layers, never the stage colour, so the stage is its own group.
    let body = if steps.iter().any(|st| matches!(st, PStep::Mask(_))) { format!("<g style=\"isolation:isolate\">{out}</g>") } else { out };
    let inkscape = if body.contains("inkscape:label=") { " xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\"" } else { "" };
    // isolation: layers blend with each other only, not with the web page behind the picture.
    let mut lines = vec![format!("<svg xmlns=\"http://www.w3.org/2000/svg\"{inkscape} width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" style=\"isolation:isolate\">", num_to_string(w), num_to_string(h), n2(dw), n2(dh))];
    let mut all_defs = cx.defs.clone();
    all_defs.extend(cx.shared.as_ref().map(Shared::defs).unwrap_or_default());
    let joined = format!("{body}{}", all_defs.join(""));
    all_defs.extend(tint_defs(&joined));
    if !all_defs.is_empty() {
        lines.push(format!("<defs>\n{}\n</defs>", all_defs.join("\n")));
    }
    if let Some(bg) = doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty()) {
        if !opts.transparent {
            lines.push(format!("<rect width=\"{}\" height=\"{}\"{}/>", n2(dw), n2(dh), paint("fill", bg, 1.0)));
        }
    }
    if !body.is_empty() {
        lines.push(body);
    }
    lines.push("</svg>".into());
    SvgOut { svg: lines.join("\n") + "\n", notes: cx.notes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_written_the_short_way() {
        assert_eq!(n2(1.005), "1");
        assert_eq!(n2(12.346), "12.35");
        assert_eq!(n2(-0.001), "0");
        assert_eq!(n4(0.123456), "0.1235");
        assert_eq!(op(0.12345), "0.123");
    }

    #[test]
    fn colours_split_into_a_plain_colour_and_an_opacity() {
        assert_eq!(split_color("#abc"), ("#aabbcc".to_string(), 1.0));
        assert_eq!(split_color("#ff000080").0, "#ff0000");
        assert!((split_color("#ff000080").1 - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(split_color("red"), ("red".to_string(), 1.0));
        assert_eq!(paint("fill", "#ff0000", 0.5), " fill=\"#ff0000\" fill-opacity=\"0.5\"");
    }

    #[test]
    fn layer_ids_are_safe_and_unique() {
        let mut used = HashSet::new();
        assert_eq!(layer_id("Hero body!", &mut used, "layer"), "Hero-body");
        assert_eq!(layer_id("Hero body", &mut used, "layer"), "Hero-body_");
        assert_eq!(layer_id("2nd", &mut used, "layer"), "layer-2nd");
        assert_eq!(layer_id("???", &mut used, "layer"), "layer");
    }

    #[test]
    fn a_pixel_picture_becomes_joined_rectangles() {
        // Two rows of two red pixels, then a green one: a red block 2 wide and 2 tall, and a green square.
        let mut px = vec![0u8; 2 * 3 * 4];
        for p in 0..4 {
            px[p * 4..p * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
        px[16..20].copy_from_slice(&[0, 255, 0, 255]);
        let r = rects(&px, 2, 3, 0.0, 0.0, 2.0);
        assert_eq!(r[0], "<rect x=\"0\" y=\"0\" width=\"4\" height=\"4\" fill=\"#ff0000\"/>");
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn a_plain_fill_is_a_path_with_its_colour() {
        let doc = json!({"width": 20, "height": 10, "background": "#ffffff", "layers": [], "drawings": {}});
        let out = frame_svg_export(&doc, &Blobs::new(), 0.0, SvgOptions::default());
        assert!(out.svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"10\" viewBox=\"0 0 20 10\""));
        assert!(out.svg.contains("<rect width=\"20\" height=\"10\" fill=\"#ffffff\"/>"));
    }
}
