//! A small PDF writer for vector frames (`src/export/pdf.ts`, `layered.ts`). Shapes stay vector (fills, strokes, curves, gradients),
//! layers become PDF layers (optional content, which Acrobat shows as layers, folders holding their layers), layer opacity and blend
//! modes become transparency groups, and anything PDF can't draw as vector (pixel layers, effects, masks, clipping) comes in as a
//! picture with its alpha. One page per frame. Streams are Flate compressed.
//!
//! The text of every object (the page's drawing operators, the layers, the transparency groups, the shadings) is held to today's.
//! Left for later: text (its own export) and layers on bones.

use crate::lottie::{get_f, js};
use crate::lottie_build::{effect_active, layer_has_shape_fx};
use fl_doc::camera::{camera_view_at, layer_camera_matrix};
use fl_doc::folders::{layer_tree, TreeNode};
use fl_doc::gradient::{color_at, sorted_stops, Stop};
use fl_doc::jv::{f, f_or, list, s, truthy, with};
use fl_doc::pose::{pose_at, Kinds};
use fl_format::load::Blobs;
use fl_format::types::{LineCap, LineJoin, PathShape, SubPath};
use fl_geom::line_style::{dash_offset_px, dash_px, expand_stroke, has_line_style, ExpandOptions};
use fl_geom::merge::{area_of_paths, flatten_ring, intersection, line_area, union, Geom};
use fl_geom::outline::{compute_outline_with, stroke_outline};
use fl_render::golden::Image;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;

/// `Math.round(v * 1000) / 1000` written the way a number is.
pub fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let r = fl_geom::js::round(v * 1000.0) / 1000.0;
    if r == 0.0 { "0".into() } else { fl_geom::js::num_to_string(r) }
}

/// A PDF text string: plain ASCII in brackets, anything else as UTF-16 with a byte order mark.
pub fn pdf_string(t: &str) -> String {
    if t.chars().all(|c| (' '..='~').contains(&c)) {
        let mut out = String::from("(");
        for c in t.chars() {
            if matches!(c, '\\' | '(' | ')') {
                out.push('\\');
            }
            out.push(c);
        }
        return out + ")";
    }
    let mut hex = String::from("FEFF");
    for u in t.encode_utf16() {
        hex += &format!("{u:04X}");
    }
    format!("<{hex}>")
}

pub fn pdf_blend(b: Option<&str>) -> &'static str {
    match b.unwrap_or("normal") {
        "multiply" => "Multiply",
        "screen" => "Screen",
        "overlay" => "Overlay",
        "darken" => "Darken",
        "lighten" => "Lighten",
        "color-dodge" => "ColorDodge",
        "color-burn" => "ColorBurn",
        "hard-light" => "HardLight",
        "soft-light" => "SoftLight",
        "difference" => "Difference",
        "exclusion" => "Exclusion",
        "hue" => "Hue",
        "saturation" => "Saturation",
        "color" => "Color",
        "luminosity" => "Luminosity",
        "add" | "linear-dodge" => "Screen",
        _ => "Normal",
    }
}

#[derive(Clone, Copy, Debug)]
struct Rgba {
    r: f64,
    g: f64,
    b: f64,
    a: f64,
}

fn raw_color(c: &str) -> Rgba {
    let h = c.replace('#', "");
    let full: String = if h.len() == 3 || h.len() == 4 { h.chars().flat_map(|x| [x, x]).collect() } else { h };
    let v = |i: usize| -> f64 {
        let t = full.get(i..i + 2).unwrap_or("");
        let n = i64::from_str_radix(t, 16).map(|x| x as f64 / 255.0).unwrap_or(f64::NAN);
        if n.is_nan() || n == 0.0 { 0.0 } else { n }
    };
    Rgba { r: v(0), g: v(2), b: v(4), a: if full.len() >= 8 { let a = v(6); a } else { 1.0 } }
}

/// A colour wash of a symbol copy being drawn: its colour and strength.
#[derive(Clone, Copy, Debug)]
pub struct Wash {
    r: f64,
    g: f64,
    b: f64,
    t: f64,
}

fn wash_color(c: Rgba, list: &[Wash]) -> Rgba {
    let Rgba { mut r, mut g, mut b, a } = c;
    for w in list {
        r = r * (1.0 - w.t) + w.r * w.t;
        g = g * (1.0 - w.t) + w.g * w.t;
        b = b * (1.0 - w.t) + w.b * w.t;
    }
    Rgba { r, g, b, a }
}

// ---------------------------------------------------------------- gradients

fn gradient_stops(gr: &Value) -> Vec<Stop> {
    let mut stops = sorted_stops(list(gr, "stops"));
    if stops[0].at > 0.0 {
        stops.insert(0, Stop { at: 0.0, color: stops[0].color.clone() });
    }
    if stops[stops.len() - 1].at < 1.0 {
        let last = stops[stops.len() - 1].color.clone();
        stops.push(Stop { at: 1.0, color: last });
    }
    stops
}

fn pt(v: &Value, k: &str) -> (f64, f64) {
    (f_or(&v[k], "x", 0.0), f_or(&v[k], "y", 0.0))
}

fn gradient_coords(gr: &Value) -> String {
    let (a, b) = (pt(gr, "from"), pt(gr, "to"));
    if s(gr, "kind") == Some("radial") {
        format!("{} {} 0 {} {} {}", num(a.0), num(a.1), num(a.0), num(a.1), num(fl_geom::js::hypot(b.0 - a.0, b.1 - a.1)))
    } else {
        format!("{} {} {} {}", num(a.0), num(a.1), num(b.0), num(b.1))
    }
}

fn stops_function(stops: &[Stop], comp: &dyn Fn(&str) -> String) -> String {
    let seg = |a: &str, b: &str| format!("<< /FunctionType 2 /Domain [0 1] /C0 {} /C1 {} /N 1 >>", comp(a), comp(b));
    if stops.len() <= 2 {
        return seg(&stops[0].color, &stops[stops.len() - 1].color);
    }
    let mut fns: Vec<String> = Vec::new();
    let mut bounds: Vec<f64> = Vec::new();
    for i in 0..stops.len() - 1 {
        fns.push(seg(&stops[i].color, &stops[i + 1].color));
        if i > 0 {
            let floor = bounds.last().copied().unwrap_or(0.0) + 1e-4;
            bounds.push(stops[i].at.max(floor));
        }
    }
    format!("<< /FunctionType 3 /Domain [0 1] /Functions [{}] /Bounds [{}] /Encode [{}] >>", fns.join(" "), bounds.iter().map(|b| num(*b)).collect::<Vec<_>>().join(" "), fns.iter().map(|_| "0 1").collect::<Vec<_>>().join(" "))
}

/// `gradientKey`: what makes two gradients the same one.
fn gradient_key(g: &Value) -> String {
    let r = |v: f64| fl_geom::js::round(v * 10.0) / 10.0;
    let (a, b) = (pt(g, "from"), pt(g, "to"));
    let stops: Vec<String> = list(g, "stops").iter().map(|st| format!("{}={}", fl_geom::js::num_to_string(f(st, "at")), s(st, "color").unwrap_or("").to_lowercase())).collect();
    format!("{}:{}:{},{}>{},{}", s(g, "kind").unwrap_or(""), stops.join(","), fl_geom::js::num_to_string(r(a.0)), fl_geom::js::num_to_string(r(a.1)), fl_geom::js::num_to_string(r(b.0)), fl_geom::js::num_to_string(r(b.1)))
}

// ---------------------------------------------------------------- the writer

pub struct PdfWriter {
    objs: Vec<(u32, Vec<u8>)>,
    next_id: u32,
    gs_keys: Vec<(String, String)>,
    pub gs: Vec<String>,
    pub xobjects: Vec<String>,
    pub(crate) ocgs: Vec<Ocg>,
    layer_stack: Vec<usize>,
    pub shadings: Vec<String>,
    shading_keys: Vec<(String, String)>,
    pub res_id: u32,
    pub images: usize,
    /// Keep what the Illustrator data needs to read the same drawing back (`record`): the pictures, the forms, the live pieces.
    record: bool,
    pub(crate) gs_info: HashMap<String, GsInfo>,
    pub(crate) shading_info: HashMap<String, Value>,
    pub(crate) form_info: HashMap<String, String>,
    pub(crate) image_info: HashMap<String, (u32, u32, Vec<u8>)>,
    pub(crate) live_info: Vec<LiveInfo>,
}

/// What a graphics state name stands for (`gsInfo` in pdf.ts).
#[derive(Clone, Debug)]
pub(crate) struct GsInfo {
    pub fill: f64,
    pub stroke: f64,
    pub blend: String,
    pub fade: bool,
}

/// What Illustrator's own data gets in place of the outlines the PDF part draws (`LiveInfo` in pdf.ts).
#[derive(Clone, Debug)]
pub(crate) enum LiveInfo {
    Text { text: String, font: String, weight: f64, italic: bool, size: f64, color: String, align: String, line_height: f64, letter_spacing: f64, opacity: f64, matrix: [f64; 6] },
    Stroke { paths: Vec<Value>, width: f64, join: String, cap: String, gradient: Value, opacity: f64 },
}

pub(crate) struct Ocg {
    pub id: u32,
    pub name: String,
    pub parent: Option<usize>,
    pub hidden: bool,
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::new(6));
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

impl PdfWriter {
    pub fn new() -> PdfWriter {
        let mut w = PdfWriter { objs: vec![], next_id: 1, gs_keys: vec![], gs: vec![], xobjects: vec![], ocgs: vec![], layer_stack: vec![], shadings: vec![], shading_keys: vec![], res_id: 0, images: 0, record: false, gs_info: HashMap::new(), shading_info: HashMap::new(), form_info: HashMap::new(), image_info: HashMap::new(), live_info: vec![] };
        w.res_id = w.reserve();
        w
    }

    pub fn reserve(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn set(&mut self, id: u32, body: Vec<u8>) {
        self.objs.push((id, body));
    }

    pub fn add(&mut self, body: impl Into<Vec<u8>>) -> u32 {
        let id = self.reserve();
        self.set(id, body.into());
        id
    }

    pub fn stream(&mut self, dict: &str, data: &[u8], compress: bool) -> u32 {
        let bytes = if compress { zlib(data) } else { data.to_vec() };
        let mut out = format!("<< {dict}{} /Length {} >>\nstream\n", if compress { " /Filter /FlateDecode" } else { "" }, bytes.len()).into_bytes();
        out.extend_from_slice(&bytes);
        out.extend_from_slice(b"\nendstream");
        self.add(out)
    }

    /// A graphics state name for fill/stroke alpha and a blend mode (shared across the file).
    pub fn state(&mut self, fill: f64, stroke: f64, blend: &str) -> String {
        let key = format!("{}|{}|{blend}", num(fill), num(stroke));
        if let Some(k) = self.gs_keys.iter().find(|k| k.0 == key) {
            return k.1.clone();
        }
        let name = format!("GS{}", self.gs_keys.len() + 1);
        self.gs_keys.push((key, name.clone()));
        self.gs.push(format!("/{name} << /Type /ExtGState /ca {} /CA {} /BM /{blend} >>", num(fill), num(stroke)));
        self.gs_info.insert(name.clone(), GsInfo { fill, stroke, blend: blend.to_string(), fade: false });
        name
    }

    /// A shading (a gradient) as a resource, shared when the same one comes up again.
    pub fn shading(&mut self, gr: &Value, washes: &[Wash]) -> String {
        let key = gradient_key(gr);
        if let Some(k) = self.shading_keys.iter().find(|k| k.0 == key) {
            return k.1.clone();
        }
        let stops = gradient_stops(gr);
        let rgb = |c: &str| {
            let p = wash_color(raw_color(c), washes);
            format!("[{} {} {}]", num(p.r), num(p.g), num(p.b))
        };
        let id = self.add(format!("<< /ShadingType {} /ColorSpace /DeviceRGB /Coords [{}] /Function {} /Extend [true true] >>", if s(gr, "kind") == Some("radial") { 3 } else { 2 }, gradient_coords(gr), stops_function(&stops, &rgb)));
        let name = format!("Sh{}", self.shading_keys.len() + 1);
        self.shading_keys.push((key, name.clone()));
        self.shadings.push(format!("/{name} {id} 0 R"));
        self.shading_info.insert(name.clone(), gr.clone());
        name
    }

    /// The graphics state that fades a gradient's colours by the alpha of its stops: a luminosity soft mask holding the same gradient in grey.
    pub fn gradient_alpha(&mut self, gr: &Value, washes: &[Wash]) -> Option<String> {
        let stops = gradient_stops(gr);
        if stops.iter().all(|st| wash_color(raw_color(&st.color), washes).a >= 0.999) {
            return None;
        }
        let key = format!("a|{}", gradient_key(gr));
        if let Some(k) = self.gs_keys.iter().find(|k| k.0 == key) {
            return Some(k.1.clone());
        }
        let grey = |c: &str| format!("[{}]", num(wash_color(raw_color(c), washes).a));
        let sh = self.add(format!("<< /ShadingType {} /ColorSpace /DeviceGray /Coords [{}] /Function {} /Extend [true true] >>", if s(gr, "kind") == Some("radial") { 3 } else { 2 }, gradient_coords(gr), stops_function(&stops, &grey)));
        let form = self.stream(&format!("/Type /XObject /Subtype /Form /BBox [-100000 -100000 100000 100000] /Group << /S /Transparency /CS /DeviceGray >> /Resources << /Shading << /ShA {sh} 0 R >> >>"), b"/ShA sh", true);
        let name = format!("GS{}", self.gs_keys.len() + 1);
        self.gs_keys.push((key, name.clone()));
        self.gs.push(format!("/{name} << /Type /ExtGState /SMask << /Type /Mask /S /Luminosity /G {form} 0 R >> >>"));
        self.gs_info.insert(name.clone(), GsInfo { fill: 1.0, stroke: 1.0, blend: "Normal".into(), fade: true });
        Some(name)
    }

    /// An image XObject (with a soft mask for its alpha). Returns its resource name.
    pub fn image(&mut self, w: u32, h: u32, rgba: &[u8], interpolate: bool) -> String {
        let n = w as usize * h as usize;
        let mut rgb = Vec::with_capacity(n * 3);
        let mut alpha = Vec::with_capacity(n);
        let mut opaque = true;
        for i in 0..n {
            let a = rgba[i * 4 + 3];
            alpha.push(a);
            if a < 255 {
                opaque = false;
            }
            rgb.extend_from_slice(&rgba[i * 4..i * 4 + 3]);
        }
        let common = format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /BitsPerComponent 8 /Interpolate {interpolate}");
        let smask = if opaque { String::new() } else { format!(" /SMask {} 0 R", self.stream(&format!("{common} /ColorSpace /DeviceGray"), &alpha, true)) };
        let id = self.stream(&format!("{common} /ColorSpace /DeviceRGB{smask}"), &rgb, true);
        let name = format!("Im{}", self.xobjects.len() + 1);
        self.xobjects.push(format!("/{name} {id} 0 R"));
        self.images += 1;
        if self.record {
            self.image_info.insert(name.clone(), (w, h, rgba.to_vec()));
        }
        name
    }

    /// A transparency group drawn as one (for opacity and blend on a whole layer or folder). Returns its name.
    pub fn group(&mut self, content: &str, bbox: [f64; 4], isolated: bool) -> String {
        let id = self.stream(&format!("/Type /XObject /Subtype /Form /BBox [{}] /Group << /S /Transparency /CS /DeviceRGB{} >> /Resources {} 0 R", bbox.iter().map(|b| num(*b)).collect::<Vec<_>>().join(" "), if isolated { " /I true" } else { "" }, self.res_id), content.as_bytes(), true);
        let name = format!("Fm{}", self.xobjects.len() + 1);
        self.xobjects.push(format!("/{name} {id} 0 R"));
        if self.record {
            self.form_info.insert(name.clone(), content.to_string());
        }
        name
    }

    /// Notes what a marked piece of the content stands for in Illustrator's data; returns its number.
    pub(crate) fn live(&mut self, info: LiveInfo) -> usize {
        self.live_info.push(info);
        self.live_info.len()
    }

    /// Keep what the Illustrator data needs (switch on before anything is drawn).
    pub fn record(&mut self) {
        self.record = true;
    }

    /// Starts a PDF layer (optional content group), inside the one being drawn into if there is one.
    pub fn begin_layer(&mut self, name: &str, hidden: bool) -> String {
        let parent = self.layer_stack.last().copied();
        let i = match self.ocgs.iter().position(|o| o.name == name && o.parent == parent && o.hidden == hidden) {
            Some(i) => i,
            None => {
                let id = self.add(format!("<< /Type /OCG /Name {} >>", pdf_string(name)));
                self.ocgs.push(Ocg { id, name: name.to_string(), parent, hidden });
                self.ocgs.len() - 1
            }
        };
        self.layer_stack.push(i);
        format!("OC{}", i + 1)
    }

    pub fn end_layer(&mut self) {
        self.layer_stack.pop();
    }

    fn layer_order(&self, parent: Option<usize>) -> String {
        let mut out: Vec<String> = Vec::new();
        for i in (0..self.ocgs.len()).rev() {
            if self.ocgs[i].parent != parent {
                continue;
            }
            out.push(format!("{} 0 R", self.ocgs[i].id));
            if self.ocgs.iter().any(|o| o.parent == Some(i)) {
                out.push(format!("[{}]", self.layer_order(Some(i))));
            }
        }
        out.join(" ")
    }

    /// The file: pages, resources, layers and the cross-reference table. `native`: Illustrator's own data goes in too (a .ai).
    pub fn finish(mut self, pages: &[(String, f64, f64)], title: &str, creator: &str, native: bool) -> Vec<u8> {
        let pages_id = self.reserve();
        let mut kids: Vec<u32> = Vec::new();
        let mut piece = String::new();
        if native {
            let when = crate::ai::pdf_date_now();
            let inputs: Vec<crate::ai::AiPageInput> = pages.iter().map(|(c, w, h)| crate::ai::AiPageInput { content: c.clone(), width: *w, height: *h }).collect();
            let data = crate::ai::native_data(&self, &inputs, title);
            let meta = self.stream("", &data.header, true);
            let mut ids: Vec<String> = vec![format!("/AIMetaData {meta} 0 R")];
            for (i, b) in data.blocks.iter().enumerate() {
                let id = self.stream("", b, true);
                ids.push(format!("/AIPrivateData{} {id} 0 R", i + 1));
            }
            let private = self.add(format!("<< {} /ContainerVersion 11 /CreatorVersion 30 /NumBlock {} /RoundtripVersion 17 >>", ids.join(" "), data.blocks.len()));
            let pi = self.add(format!("<< /LastModified ({when}) /Private {private} 0 R >>"));
            piece = format!(" /PieceInfo << /Illustrator {pi} 0 R >> /LastModified ({when})");
        }
        for (content, width, height) in pages {
            let c = self.stream("", content.as_bytes(), true);
            let res = self.res_id;
            kids.push(self.add(format!("<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {} {}] /Resources {res} 0 R /Contents {c} 0 R /Group << /S /Transparency /CS /DeviceRGB >>{piece} >>", num(*width), num(*height))));
        }
        self.set(pages_id, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.iter().map(|k| format!("{k} 0 R")).collect::<Vec<_>>().join(" "), kids.len()).into_bytes());
        let props = self.ocgs.iter().enumerate().map(|(i, o)| format!("/OC{} {} 0 R", i + 1, o.id)).collect::<Vec<_>>().join(" ");
        let res = format!("<< /ProcSet [/PDF /ImageC /ImageB] /ExtGState << {} >> /XObject << {} >> /Shading << {} >> /Properties << {props} >> >>", self.gs.join(" "), self.xobjects.join(" "), self.shadings.join(" "));
        let res_id = self.res_id;
        self.set(res_id, res.into_bytes());
        let refs = |f: &dyn Fn(&Ocg) -> bool| self.ocgs.iter().filter(|o| f(o)).map(|o| format!("{} 0 R", o.id)).collect::<Vec<_>>().join(" ");
        let (all, on, off) = (refs(&|_| true), refs(&|o| !o.hidden), refs(&|o| o.hidden));
        let order = self.layer_order(None);
        let ocp = if self.ocgs.is_empty() { String::new() } else { format!(" /OCProperties << /OCGs [{all}] /D << /Order [{order}] /ON [{on}]{} >> >>", if off.is_empty() { String::new() } else { format!(" /OFF [{off}]") }) };
        let catalog = self.add(format!("<< /Type /Catalog /Pages {pages_id} 0 R{ocp}{} >>", if self.ocgs.is_empty() { "" } else { " /PageMode /UseOC" }));
        let info = self.add(format!("<< /Title {} /Creator {} /Producer (Frameling) >>", pdf_string(title), pdf_string(creator)));
        let mut out: Vec<u8> = b"%PDF-1.7\n".to_vec();
        out.extend_from_slice(&[0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a]);
        let mut offsets: HashMap<u32, usize> = HashMap::new();
        self.objs.sort_by_key(|o| o.0);
        for (id, body) in &self.objs {
            offsets.insert(*id, out.len());
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let size = self.next_id;
        let start = out.len();
        let mut xref = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for id in 1..size {
            match offsets.get(&id) {
                Some(off) => xref += &format!("{off:010} 00000 n \n"),
                None => xref += "0000000000 65535 f \n",
            }
        }
        xref += &format!("trailer\n<< /Size {size} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{start}\n%%EOF\n");
        out.extend_from_slice(xref.as_bytes());
        out
    }
}

impl Default for PdfWriter {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- drawing operators

pub struct Content {
    pub ops: Vec<String>,
}

type PathFn<'a> = &'a dyn Fn(&mut Content);

impl Content {
    pub fn new() -> Content {
        Content { ops: vec![] }
    }

    pub fn push(&mut self, t: impl Into<String>) {
        self.ops.push(t.into());
    }

    pub fn to_text(&self) -> String {
        self.ops.join("\n")
    }

    fn fill_color(&mut self, w: &mut PdfWriter, washes: &[Wash], c: &str, opacity: f64) -> bool {
        let p = wash_color(raw_color(c), washes);
        let a = p.a * opacity;
        if a <= 0.001 {
            return false;
        }
        self.push(format!("{} {} {} rg", num(p.r), num(p.g), num(p.b)));
        if a < 0.999 {
            let n = w.state(a, 1.0, "Normal");
            self.push(format!("/{n} gs"));
        }
        true
    }

    fn stroke_color(&mut self, w: &mut PdfWriter, washes: &[Wash], c: &str, opacity: f64) -> bool {
        let p = wash_color(raw_color(c), washes);
        let a = p.a * opacity;
        if a <= 0.001 {
            return false;
        }
        self.push(format!("{} {} {} RG", num(p.r), num(p.g), num(p.b)));
        if a < 0.999 {
            let n = w.state(1.0, a, "Normal");
            self.push(format!("/{n} gs"));
        }
        true
    }

    /// Paints a gradient inside the path `path` draws (as a clip).
    fn shade(&mut self, w: &mut PdfWriter, washes: &[Wash], gr: &Value, opacity: f64, rule: &str, path: PathFn, area: Option<&dyn Fn() -> Geom>) {
        if let Some(area) = area {
            if s(gr, "kind") == Some("angular") {
                return self.sweep(w, washes, gr, opacity, &area());
            }
            if s(gr, "kind") == Some("diamond") {
                return self.diamond(w, washes, gr, opacity, &area());
            }
        }
        if opacity < 0.999 {
            let n = w.state(opacity, 1.0, "Normal");
            self.push(format!("/{n} gs"));
        }
        let fade = w.gradient_alpha(gr, washes);
        let sh = w.shading(gr, washes);
        match fade {
            None => {
                path(self);
                self.push(format!("{rule} n /{sh} sh"));
            }
            Some(fade) => {
                let mut inner = Content::new();
                path(&mut inner);
                inner.push(format!("{rule} n /{sh} sh"));
                let form = w.group(&inner.to_text(), [-1e5, -1e5, 1e5, 1e5], true);
                self.push(format!("q /{fade} gs /{form} Do Q"));
            }
        }
    }

    /// An angular gradient: the area is cut into 90 thin wedges, one plain colour each.
    fn sweep(&mut self, w: &mut PdfWriter, washes: &[Wash], gr: &Value, opacity: f64, area: &Geom) {
        if area.is_empty() {
            return;
        }
        let (from, to) = (pt(gr, "from"), pt(gr, "to"));
        let mut reach: f64 = 1.0;
        for poly in area {
            for ring in poly {
                for p in ring {
                    reach = reach.max(fl_geom::js::hypot(p[0] - from.0, p[1] - from.1));
                }
            }
        }
        let far = (reach * 1.2 + 2.0) / (std::f64::consts::PI / 90.0).cos();
        let start = fl_geom::jsmath::atan2(to.1 - from.1, to.0 - from.0);
        let at = |turn: f64| [from.0 + fl_geom::jsmath::cos(start + turn * std::f64::consts::PI * 2.0) * far, from.1 + fl_geom::jsmath::sin(start + turn * std::f64::consts::PI * 2.0) * far];
        let stops = sorted_stops(list(gr, "stops"));
        let n = 90usize;
        for i in 0..n {
            let (wf, wt) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
            let color = color_at(&stops, (i as f64 + 0.5) / n as f64);
            let p = wash_color(raw_color(&color), washes);
            let a = p.a * opacity;
            if a <= 0.001 {
                continue;
            }
            let wedge: Geom = vec![vec![vec![[from.0, from.1], at(wf), at((wt + 0.002).min(1.0)), [from.0, from.1]]]];
            let pieces = intersection(area, &[wedge]).unwrap_or_default();
            if pieces.is_empty() {
                continue;
            }
            self.push(format!("q {} {} {} rg", num(p.r), num(p.g), num(p.b)));
            if a < 0.999 {
                let n = w.state(a, 1.0, "Normal");
                self.push(format!("/{n} gs"));
            }
            for poly in &pieces {
                for ring in poly {
                    self.push(format!("{} {} m", num(ring[0][0]), num(ring[0][1])));
                    for p in &ring[1..ring.len() - 1] {
                        self.push(format!("{} {} l", num(p[0]), num(p[1])));
                    }
                    self.push("h");
                }
            }
            self.push("f* Q");
        }
    }

    /// A diamond gradient: four straight gradients, one in each quarter round the middle.
    fn diamond(&mut self, w: &mut PdfWriter, washes: &[Wash], gr: &Value, opacity: f64, area: &Geom) {
        if area.is_empty() {
            return;
        }
        let (from, to) = (pt(gr, "from"), pt(gr, "to"));
        let mut reach: f64 = 1.0;
        for poly in area {
            for ring in poly {
                for p in ring {
                    reach = reach.max(fl_geom::js::hypot(p[0] - from.0, p[1] - from.1));
                }
            }
        }
        let solid = opacity >= 0.999 && sorted_stops(list(gr, "stops")).iter().all(|st| wash_color(raw_color(&st.color), washes).a >= 0.999);
        let overlap = if solid { 0.6 } else { 0.0 };
        let size = reach * 1.2 + 2.0;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len = fl_geom::js::hypot(dx, dy);
        let (ux, uy) = if len > 1e-9 { (dx / len, dy / len) } else { (1.0, 0.0) };
        let (vx, vy) = (-uy, ux);
        let reach_g = len.max(0.001);
        for (su, sv) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            let at = |a: f64, b: f64| [from.0 + ux * a * su + vx * b * sv, from.1 + uy * a * su + vy * b * sv];
            let half = reach_g / 2.0;
            let qto = at(half, half);
            let poly = [at(-overlap, -overlap), at(size, -overlap), at(size, size), at(-overlap, size)];
            let mut ring: Vec<[f64; 2]> = poly.to_vec();
            ring.push(poly[0]);
            let piece: Geom = vec![vec![ring]];
            let pieces = intersection(area, &[piece]).unwrap_or_default();
            if pieces.is_empty() {
                continue;
            }
            let mut straight = serde_json::json!({"kind": "linear", "from": {"x": from.0, "y": from.1}, "to": {"x": qto[0], "y": qto[1]}});
            if let Value::Object(m) = &mut straight {
                m.insert("stops".into(), gr["stops"].clone());
                // `{ kind, stops, from, to }`: the stops come before the points.
                let (k, st, fr, tt) = (m["kind"].clone(), m["stops"].clone(), m["from"].clone(), m["to"].clone());
                m.clear();
                m.insert("kind".into(), k);
                m.insert("stops".into(), st);
                m.insert("from".into(), fr);
                m.insert("to".into(), tt);
            }
            self.push("q");
            let pieces2 = pieces.clone();
            self.shade(w, washes, &straight, opacity, "W*", &move |c: &mut Content| {
                for poly in &pieces2 {
                    for ring in poly {
                        c.push(format!("{} {} m", num(ring[0][0]), num(ring[0][1])));
                        for p in &ring[1..ring.len() - 1] {
                            c.push(format!("{} {} l", num(p[0]), num(p[1])));
                        }
                        c.push("h");
                    }
                }
            }, None);
            self.push("Q");
        }
    }

    pub fn sub_paths(&mut self, paths: &[Value]) {
        for sp in paths {
            let pts = list(sp, "points");
            if pts.is_empty() {
                continue;
            }
            self.push(format!("{} {} m", num(get_f(&pts[0], "x")), num(get_f(&pts[0], "y"))));
            let seg = |c: &mut Content, q: &Value| {
                let (c1, c2) = (q.get("c1").filter(|v| v.is_object()), q.get("c2").filter(|v| v.is_object()));
                match (c1, c2) {
                    (Some(c1), Some(c2)) => c.push(format!("{} {} {} {} {} {} c", num(get_f(c1, "x")), num(get_f(c1, "y")), num(get_f(c2, "x")), num(get_f(c2, "y")), num(get_f(q, "x")), num(get_f(q, "y")))),
                    _ => c.push(format!("{} {} l", num(get_f(q, "x")), num(get_f(q, "y")))),
                }
            };
            for q in &pts[1..] {
                seg(self, q);
            }
            if truthy(sp.get("closed")) {
                if pts[0].get("c1").is_some_and(|v| v.is_object()) && pts[0].get("c2").is_some_and(|v| v.is_object()) {
                    seg(self, &pts[0]);
                }
                self.push("h");
            }
        }
    }

    /// The same smoothed outline the canvas draws for a brush stroke (quadratics through midpoints, as cubics).
    pub fn outline(&mut self, points: &[[f64; 2]]) {
        let n = points.len();
        if n < 2 {
            return;
        }
        if n < 4 {
            self.push(format!("{} {} m", num(points[0][0]), num(points[0][1])));
            for p in &points[1..] {
                self.push(format!("{} {} l", num(p[0]), num(p[1])));
            }
            self.push("h");
            return;
        }
        let (mut cx, mut cy) = (points[0][0], points[0][1]);
        self.push(format!("{} {} m", num(cx), num(cy)));
        for i in 0..n {
            let (a, b) = (points[i], points[(i + 1) % n]);
            let (ex, ey) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
            let (c1x, c1y) = (cx + (2.0 / 3.0) * (a[0] - cx), cy + (2.0 / 3.0) * (a[1] - cy));
            let (c2x, c2y) = (ex + (2.0 / 3.0) * (a[0] - ex), ey + (2.0 / 3.0) * (a[1] - ey));
            self.push(format!("{} {} {} {} {} {} c", num(c1x), num(c1y), num(c2x), num(c2y), num(ex), num(ey)));
            cx = ex;
            cy = ey;
        }
        self.push("h");
    }
}

impl Default for Content {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- drawing a frame

mod particles;

/// What one frame's drawing needs to know.
struct Frame<'a> {
    w: PdfWriter,
    doc: &'a Value,
    blobs: &'a Blobs,
    kinds: Kinds,
    frame: f64,
    washes: Vec<Wash>,
    view: Option<Value>,
    picture_scale: f64,
    crisp: bool,
    notes: Vec<String>,
    cpu_threads: u16,
    /// Writing a .ai: hidden layers stay (off), and text and gradient lines are also noted for Illustrator's own data.
    native: bool,
}

const JOIN: [&str; 3] = ["miter", "round", "bevel"];
const CAP: [&str; 3] = ["butt", "round", "square"];

fn join_n(j: &str) -> &'static str {
    match JOIN.iter().position(|x| *x == j) {
        Some(0) => "0",
        Some(2) => "2",
        _ => "1",
    }
}

fn cap_n(c: &str) -> &'static str {
    match CAP.iter().position(|x| *x == c) {
        Some(0) => "0",
        Some(2) => "2",
        _ => "1",
    }
}

fn is_posed(sh: &Value) -> bool {
    s(sh, "type") == Some("instance") && sh.get("posed").is_some_and(|p| !p.is_null())
}

impl Frame<'_> {
    fn note(&mut self, t: &str) {
        if !self.notes.iter().any(|n| n == t) {
            self.notes.push(t.to_string());
        }
    }

    /// Text: the letters as outlines, filled in the text's colour (`pdf` in `src/text/exports.ts`). When writing a .ai, text that stays put is
    /// also marked for Illustrator's own data, which holds the real text.
    fn draw_text(&mut self, cx: &mut Content, sh: &Value) {
        // Words with a part in another font or size go out as outlines only: the live text holds one look.
        let live = self.native && !fl_text::anim::is_animated(sh) && fl_text::parts::of_shape(sh).is_empty() && !sh.get("onPath").is_some_and(|p| truthy(Some(p))) && s(sh, "text").is_some_and(|t| !t.trim().is_empty()) && f_or(sh, "opacity", 1.0) > 0.0;
        // One fill for each colour the words are drawn in.
        let by_colour = fl_text::convert::text_outlines_by_colour(sh);
        if by_colour.is_empty() && !live {
            return;
        }
        let washes = self.washes.clone();
        let color = s(sh, "color").unwrap_or("#000000").to_string();
        if live {
            let m = fl_text::draw::text_matrix(sh);
            let id = self.w.live(LiveInfo::Text {
                text: s(sh, "text").unwrap_or("").to_string(),
                font: s(sh, "font").unwrap_or("").to_string(),
                weight: f_or(sh, "weight", 400.0),
                italic: truthy(sh.get("italic")),
                size: f_or(sh, "size", 12.0),
                color: color.clone(),
                align: s(sh, "align").unwrap_or("left").to_string(),
                line_height: f_or(sh, "lineHeight", 1.2),
                letter_spacing: f_or(sh, "letterSpacing", 0.0),
                opacity: f_or(sh, "opacity", 1.0),
                matrix: [m[0], m[1], m[2], m[3], m[4], m[5]],
            });
            cx.push(format!("/FrText << /I {id} >> BDC"));
        }
        for (own, paths) in &by_colour {
            cx.push("q");
            if cx.fill_color(&mut self.w, &washes, own.as_deref().unwrap_or(&color), f_or(sh, "opacity", 1.0)) {
                cx.sub_paths(paths);
                cx.push("f*");
            }
            cx.push("Q");
        }
        if live {
            cx.push("EMC");
        }
    }

    fn draw_shape(&mut self, cx: &mut Content, sh: &Value, expanded: bool) {
        let ty = s(sh, "type").unwrap_or("");
        if ty == "instance" {
            if is_posed(sh) {
                self.draw_instance(cx, sh);
            }
            return;
        }
        if ty == "particles" {
            self.draw_particles(cx, sh);
            return;
        }
        if ty == "text" {
            self.draw_text(cx, sh);
            return;
        }
        if !matches!(ty, "stroke" | "fill" | "path") {
            self.note(&format!("{ty} shapes were left out of the PDF for now."));
            return;
        }
        let washes = self.washes.clone();
        let opacity = f_or(sh, "opacity", 1.0);
        if ty == "path" && !expanded {
            if let Ok(typed) = serde_json::from_value::<PathShape>(sh.clone()) {
                if has_line_style(typed.stroke.as_ref()) {
                    for part in expand_stroke(&typed, ExpandOptions { bake_dashes: truthy(sh.get("strokeGradient")), ..Default::default() }) {
                        let v = with(&serde_json::to_value(&part.shape).unwrap_or(Value::Null), "type", Value::String("path".into()));
                        self.draw_shape(cx, &v, true);
                    }
                    return;
                }
            }
        }
        if ty == "stroke" && sh.get("brush").and_then(|b| b.get("tip")).is_some_and(|t| truthy(Some(t))) {
            if let Some(typed) = fl_doc::shape_geom::typed_stroke(sh) {
                let outline_of = |st: &fl_format::types::StrokeShape, b: &fl_format::types::BrushSettings| compute_outline_with(st, b, false);
                if let Some(parts) = fl_geom::tips::stroke_parts(&typed, &outline_of) {
                    for p in parts {
                        let v = serde_json::to_value(&p).unwrap_or(Value::Null);
                        self.draw_shape(cx, &v, false);
                    }
                    return;
                }
            }
        }
        cx.push("q");
        let color = s(sh, "color").unwrap_or("#000000").to_string();
        let paths = list(sh, "paths");
        let typed_paths = || -> Vec<SubPath> { paths.iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect() };
        if ty == "stroke" {
            if cx.fill_color(&mut self.w, &washes, &color, opacity) {
                if let Some(t) = fl_doc::shape_geom::typed_stroke(sh) {
                    cx.outline(&stroke_outline(&t));
                }
                cx.push("f");
            }
        } else if ty == "fill" {
            if let Some(g) = sh.get("gradient").filter(|g| g.is_object()) {
                let area = || area_of_paths(&typed_paths(), false);
                cx.shade(&mut self.w, &washes, g, opacity, "W*", &|c: &mut Content| c.sub_paths(paths), Some(&area));
            } else if cx.fill_color(&mut self.w, &washes, &color, opacity) {
                cx.sub_paths(paths);
                cx.push("f*");
            }
        } else {
            let fill = sh.get("fill").and_then(Value::as_str).filter(|f| !f.is_empty());
            if let (Some(_), Some(g)) = (fill, sh.get("fillGradient").filter(|g| g.is_object())) {
                cx.push("q");
                let area = || area_of_paths(&typed_paths(), false);
                cx.shade(&mut self.w, &washes, g, opacity, "W*", &|c: &mut Content| c.sub_paths(paths), Some(&area));
                cx.push("Q");
            } else if let Some(fill) = fill {
                if cx.fill_color(&mut self.w, &washes, fill, opacity) {
                    cx.sub_paths(paths);
                    cx.push("f*");
                }
            }
            if let Some(st) = sh.get("stroke").filter(|v| v.is_object()).filter(|st| f_or(st, "width", 0.0) > 0.0) {
                let width = f_or(st, "width", 0.0);
                let (join, cap) = (s(st, "join").unwrap_or("round"), s(st, "cap").unwrap_or("round"));
                if let Some(g) = sh.get("strokeGradient").filter(|g| g.is_object()) {
                    let lj = serde_json::from_value::<LineJoin>(Value::String(join.into())).unwrap_or(LineJoin::Round);
                    let lc = serde_json::from_value::<LineCap>(Value::String(cap.into())).unwrap_or(LineCap::Round);
                    let tp = typed_paths();
                    let pieces: Vec<Geom> = tp.iter().map(|sp| line_area(&flatten_ring(sp), sp.closed, width, &lj, &lc)).collect();
                    // Illustrator holds a line's gradient as a real gradient stroke only for linear and radial; the others come across as the pieces drawn here.
                    let live_line = self.native && matches!(s(g, "kind"), Some("linear" | "radial"));
                    if live_line {
                        let id = self.w.live(LiveInfo::Stroke { paths: paths.to_vec(), width, join: join.to_string(), cap: cap.to_string(), gradient: g.clone(), opacity });
                        cx.push(format!("/FrStroke << /I {id} >> BDC"));
                    }
                    cx.push("q");
                    let draw = |c: &mut Content| {
                        for poly_set in &pieces {
                            for poly in poly_set {
                                for ring in poly {
                                    if ring.len() < 3 {
                                        continue;
                                    }
                                    c.push(format!("{} {} m", num(ring[0][0]), num(ring[0][1])));
                                    for p in &ring[1..] {
                                        c.push(format!("{} {} l", num(p[0]), num(p[1])));
                                    }
                                    c.push("h");
                                }
                            }
                        }
                    };
                    let area = || -> Geom {
                        let mut it = pieces.iter().filter(|g| !g.is_empty());
                        match it.next() {
                            Some(first) => union(first, &it.cloned().collect::<Vec<_>>()).unwrap_or_default(),
                            None => Vec::new(),
                        }
                    };
                    cx.shade(&mut self.w, &washes, g, opacity, "W", &draw, Some(&area));
                    cx.push("Q");
                    if live_line {
                        cx.push("EMC");
                    }
                } else if cx.stroke_color(&mut self.w, &washes, s(st, "color").unwrap_or("#000000"), opacity) {
                    cx.push(format!("{} w {} j {} J", num(width), join_n(join), cap_n(cap)));
                    if let Ok(typed) = serde_json::from_value::<PathShape>(sh.clone()) {
                        if let Some(dash) = dash_px(typed.stroke.as_ref()) {
                            cx.push(format!("[{}] {} d", dash.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" "), num(dash_offset_px(typed.stroke.as_ref().unwrap()))));
                        }
                    }
                    cx.sub_paths(paths);
                    cx.push("S");
                }
            }
        }
        cx.push("Q");
    }

    fn draw_pixels(&mut self, cx: &mut Content, d: &Value, pixel_size: f64) {
        let (w, h) = (f_or(d, "width", 0.0), f_or(d, "height", 0.0));
        if w < 1.0 || h < 1.0 {
            return;
        }
        let Some(key) = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str) else { return };
        let Some(bytes) = self.blobs.get(key) else { return };
        let px = bytes.clone();
        self.draw_pixel_bytes(cx, w as u32, h as u32, px, f_or(d, "x", 0.0), f_or(d, "y", 0.0), pixel_size);
    }

    /// A block of pixels (washed by the colour of the symbol copy it is in, if any) as a picture, `(x, y)` art pixels in.
    fn draw_pixel_bytes(&mut self, cx: &mut Content, w: u32, h: u32, mut px: Vec<u8>, x: f64, y: f64, pixel_size: f64) {
        px.resize(w as usize * h as usize * 4, 0);
        if !self.washes.is_empty() {
            for i in (0..px.len()).step_by(4) {
                if px[i + 3] == 0 {
                    continue;
                }
                let c = wash_color(Rgba { r: px[i] as f64 / 255.0, g: px[i + 1] as f64 / 255.0, b: px[i + 2] as f64 / 255.0, a: 1.0 }, &self.washes);
                px[i] = fl_geom::js::round(c.r * 255.0) as u8;
                px[i + 1] = fl_geom::js::round(c.g * 255.0) as u8;
                px[i + 2] = fl_geom::js::round(c.b * 255.0) as u8;
            }
        }
        let name = self.w.image(w, h, &px, false);
        let (wf, hf) = (w as f64, h as f64);
        cx.push(format!("q {} 0 0 {} {} {} cm /{name} Do Q", num(wf * pixel_size), num(-hf * pixel_size), num(x * pixel_size), num(y * pixel_size + hf * pixel_size)));
    }

    fn draw_drawing(&mut self, cx: &mut Content, d: &Value, pixel_size: f64) {
        match s(d, "kind") {
            Some("vector") => {
                for sh in list(d, "shapes") {
                    self.draw_shape(cx, sh, false);
                }
            }
            Some("pixel") => self.draw_pixels(cx, d, pixel_size),
            _ => {}
        }
    }

    /// Draws `inner` as one faded and blended group (or straight in when there's nothing to do).
    fn grouped(&mut self, cx: &mut Content, opacity: f64, blend: Option<&str>, inner: &mut dyn FnMut(&mut Frame, &mut Content)) {
        if opacity >= 1.0 && blend.unwrap_or("normal") == "normal" {
            return inner(self, cx);
        }
        if opacity <= 0.0 {
            return;
        }
        let mut c = Content::new();
        inner(self, &mut c);
        let name = self.w.group(&c.to_text(), [-1e5, -1e5, 1e5, 1e5], false);
        let st = self.w.state(opacity, opacity, pdf_blend(blend));
        cx.push(format!("q /{st} gs /{name} Do Q"));
    }

    /// Draws `inner` as its own transparency group, so blend modes inside it only mix with each other.
    fn isolated(&mut self, cx: &mut Content, inner: &mut dyn FnMut(&mut Frame, &mut Content)) {
        let mut c = Content::new();
        inner(self, &mut c);
        let name = self.w.group(&c.to_text(), [-1e5, -1e5, 1e5, 1e5], true);
        cx.push(format!("q /{name} Do Q"));
    }

    fn draw_instance(&mut self, cx: &mut Content, inst: &Value) {
        let opacity = f_or(inst, "opacity", 1.0);
        let posed = &inst["posed"];
        if opacity <= 0.0 || list(posed, "layers").is_empty() {
            return;
        }
        let m: Vec<f64> = list(posed, "matrix").iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        // Blend modes inside the symbol stay blend modes, in a group of the symbol's own (other looks make the layer a picture, see `needs_picture`).
        let look = posed.get("look").filter(|l| !l.is_null());
        let layers: Vec<(Value, Option<String>)> = match look {
            Some(look) => {
                let drawn = look.get("drawings");
                list(look, "layers").iter().filter(|l| !truthy(l.get("mask"))).filter_map(|l| drawn.and_then(|d| d.get(s(l, "id")?)).map(|pl| (pl.clone(), s(l, "blend").map(String::from)))).collect()
            }
            None => list(posed, "layers").iter().map(|pl| (pl.clone(), None)).collect(),
        };
        let mixes = look.is_some() && layers.iter().any(|(_, b)| b.as_deref().is_some_and(|b| b != "normal"));
        let outer = self.washes.clone();
        if let Some(t) = inst.get("tint").filter(|t| t.is_object() && f_or(t, "amount", 0.0) > 0.0) {
            let w = raw_color(s(t, "color").unwrap_or("#000000"));
            self.washes.insert(0, Wash { r: w.r, g: w.g, b: w.b, t: f_or(t, "amount", 0.0).min(1.0) * w.a });
        }
        self.grouped(cx, opacity, None, &mut |me: &mut Frame, c: &mut Content| {
            c.push(format!("q {} cm", m.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" ")));
            let mut draw = |me: &mut Frame, c2: &mut Content| {
                for (l, blend) in &layers {
                    let lo = f_or(l, "opacity", 1.0);
                    me.grouped(c2, lo, blend.as_deref(), &mut |me2: &mut Frame, cc: &mut Content| {
                        let d = &l["drawing"];
                        if s(d, "kind") == Some("tilemap") {
                            // A tile map inside a symbol goes in as its pixels, on the symbol's own frame.
                            let frame = l.get("frame").and_then(Value::as_f64).unwrap_or(me2.frame);
                            if let Some(px) = crate::lottie_build::flat_pixels_in(me2.doc, me2.blobs, d, frame) {
                                me2.draw_pixel_bytes(cc, px.w, px.h, px.rgba, px.x, px.y, f_or(l, "pixelSize", 1.0));
                            }
                        } else {
                            me2.draw_drawing(cc, d, f_or(l, "pixelSize", 1.0));
                        }
                    });
                }
            };
            // Blends mix with the symbol's own layers only, as on the canvas.
            if mixes {
                me.isolated(c, &mut draw);
            } else {
                draw(me, c);
            }
            c.push("Q");
        });
        self.washes = outer;
    }
}

// ---------------------------------------------------------------- which layers stay vector

#[derive(Debug)]
enum Unit<'a> {
    Vector { layer: &'a Value, hidden: bool },
    Picture { layers: Vec<&'a Value>, own: Option<&'a Value>, in_hidden: bool, inside: Vec<String>, hidden: bool },
    /// `held`: a folder made to hold the switched-off layers of one that became a picture (its own name, and no fade or blend).
    Folder { folder: &'a Value, units: Vec<Unit<'a>>, hidden: bool, held: Option<String> },
}

fn drawing_has_mesh(d: &Value, depth: u32) -> bool {
    if s(d, "kind") != Some("vector") || depth > 8 {
        return false;
    }
    list(d, "shapes").iter().any(|sh| is_posed(sh) && list(&sh["posed"], "layers").iter().any(|pl| truthy(pl.get("mesh")) || drawing_has_mesh(&pl["drawing"], depth + 1)))
}

fn look_needs_picture(look: &Value) -> bool {
    let frame = f_or(look, "frame", 0.0);
    list(look, "layers").iter().any(|l| {
        if !truthy(l.get("visible")) || truthy(l.get("reference")) {
            return false;
        }
        if list(l, "effects").iter().any(|e| effect_active(e, frame)) || truthy(l.get("clipToBelow")) || truthy(l.get("mask")) {
            return true;
        }
        let fo = l.get("folder").and_then(Value::as_str).and_then(|id| look.get("folders").and_then(|f| f.get(id)));
        fo.is_some_and(|fo| truthy(fo.get("visible")) && !folder_pass_through(fo, frame))
    })
}

fn folder_pass_through(f: &Value, frame: f64) -> bool {
    s(f, "blend").is_none_or(|b| b == "normal") && f_or(f, "opacity", 1.0) >= 1.0 && !list(f, "effects").iter().any(|e| effect_active(e, frame))
}

fn drawing_has_look(d: &Value, depth: u32) -> bool {
    if s(d, "kind") != Some("vector") || depth > 8 {
        return false;
    }
    list(d, "shapes").iter().any(|sh| is_posed(sh) && (sh["posed"].get("look").is_some_and(|l| !l.is_null() && look_needs_picture(l)) || list(&sh["posed"], "layers").iter().any(|pl| drawing_has_look(&pl["drawing"], depth + 1))))
}

/// PDF can't bend art on a mesh, or draw effects, clipping or masks, so such a layer comes in as a picture.
fn needs_picture(ctx: &Kinds, doc: &Value, l: &Value, frame: f64) -> bool {
    let kind = s(l, "kind");
    if (kind != Some("vector") && kind != Some("camera")) || list(l, "effects").iter().any(|e| effect_active(e, frame)) {
        return true;
    }
    if kind != Some("vector") {
        return false;
    }
    if layer_has_shape_fx(doc, l, &[frame]) {
        return true;
    }
    match pose_at(ctx, doc, l, frame, 0) {
        Some(d) => drawing_has_mesh(&d, 0) || drawing_has_look(&d, 0),
        None => false,
    }
}

fn node_layers<'a>(n: &TreeNode<'a>) -> Vec<&'a Value> {
    match n {
        TreeNode::Layer { layer, .. } => vec![layer],
        TreeNode::Folder { children, .. } => children.iter().flat_map(node_layers).collect(),
    }
}

/// A switched-off layer on its own, for the plans that keep hidden layers.
fn hidden_unit<'a>(k: &Kinds, doc: &'a Value, l: &'a Value, frame: f64) -> Unit<'a> {
    if needs_picture(k, doc, l, frame) {
        Unit::Picture { layers: vec![l], own: Some(l), in_hidden: false, inside: vec![], hidden: true }
    } else {
        Unit::Vector { layer: l, hidden: true }
    }
}

/// One level of the layer tree as units (`levelUnits` in layered.ts). A mask cuts everything under it at its level, clipped layers sit on
/// the one under them: both flatten into a picture. `include_hidden`: switched-off layers stay, marked hidden (for the Illustrator data).
fn level_units<'a>(k: &Kinds, doc: &'a Value, nodes: &[TreeNode<'a>], frame: f64, include_hidden: bool, inside: &[String], in_hidden: bool) -> Vec<Unit<'a>> {
    let mut units: Vec<Unit<'a>> = Vec::new();
    let mark = |u: Unit<'a>| -> Unit<'a> {
        match u {
            Unit::Picture { layers, own, hidden, .. } => Unit::Picture { layers, own, in_hidden, inside: inside.to_vec(), hidden },
            other => other,
        }
    };
    let is_mask = |n: &TreeNode| matches!(n, TreeNode::Layer { layer, .. } if truthy(layer.get("mask")) && truthy(layer.get("visible")));
    let last_mask = nodes.iter().rposition(is_mask);
    let mut i = 0;
    if let Some(lm) = last_mask {
        let under = &nodes[..=lm];
        if include_hidden {
            for n in under {
                match n {
                    TreeNode::Layer { layer, .. } if !truthy(layer.get("visible")) => units.push(mark(hidden_unit(k, doc, layer, frame))),
                    // A folder that is switched off keeps its own hidden layer for Illustrator, with what is in it.
                    TreeNode::Folder { folder, .. } if !truthy(folder.get("visible")) => units.extend(level_units(k, doc, std::slice::from_ref(n), frame, include_hidden, inside, in_hidden)),
                    _ => {}
                }
            }
        }
        units.push(mark(Unit::Picture { layers: under.iter().flat_map(|n| match n { TreeNode::Folder { folder, .. } if !truthy(folder.get("visible")) => vec![], _ => node_layers(n) }).collect(), own: None, in_hidden: false, inside: vec![], hidden: false }));
        i = lm + 1;
    }
    while i < nodes.len() {
        match &nodes[i] {
            TreeNode::Folder { .. } => {
                units.extend(folder_unit(k, doc, &nodes[i], frame, include_hidden, inside, in_hidden));
            }
            TreeNode::Layer { layer: l, .. } => {
                if !truthy(l.get("visible")) {
                    if include_hidden {
                        units.push(mark(hidden_unit(k, doc, l, frame)));
                    }
                    i += 1;
                    continue;
                }
                let clipped = |j: usize| matches!(nodes.get(j), Some(TreeNode::Layer { layer, .. }) if truthy(layer.get("clipToBelow")));
                if clipped(i + 1) {
                    let mut set = vec![*l];
                    while clipped(i + 1) {
                        i += 1;
                        if let TreeNode::Layer { layer, .. } = &nodes[i] {
                            set.push(layer);
                        }
                    }
                    units.push(mark(Unit::Picture { layers: set, own: None, in_hidden: false, inside: vec![], hidden: false }));
                    i += 1;
                    continue;
                }
                units.push(mark(if needs_picture(k, doc, l, frame) { Unit::Picture { layers: vec![l], own: Some(l), in_hidden: false, inside: vec![], hidden: false } } else { Unit::Vector { layer: l, hidden: false } }));
            }
        }
        i += 1;
    }
    units
}

fn folder_unit<'a>(k: &Kinds, doc: &'a Value, n: &TreeNode<'a>, frame: f64, include_hidden: bool, inside: &[String], in_hidden: bool) -> Vec<Unit<'a>> {
    let TreeNode::Folder { folder: f_, children, .. } = n else { return vec![] };
    let off = !truthy(f_.get("visible"));
    if off && !include_hidden {
        return vec![];
    }
    let hide = in_hidden || off;
    let direct: Vec<&Value> = children.iter().filter_map(|c| if let TreeNode::Layer { layer, .. } = c { Some(*layer) } else { None }).collect();
    // A folder with effects, or a mask inside it, is one picture; otherwise it stays vector, faded and blended as a group.
    if list(f_, "effects").iter().any(|e| effect_active(e, frame)) || direct.iter().any(|m| truthy(m.get("mask")) && truthy(m.get("visible"))) {
        // The picture shows the members that are on. Switched off ones would be lost in it, so plans that keep hidden layers also hold
        // them, hidden, in a folder of their own next to the picture.
        fn sort<'b>(nodes: &[TreeNode<'b>], hid: bool, on: &mut Vec<&'b Value>, off: &mut Vec<&'b Value>) {
            for c in nodes {
                match c {
                    TreeNode::Folder { folder, children, .. } => sort(children, hid || !truthy(folder.get("visible")), on, off),
                    TreeNode::Layer { layer, .. } => {
                        if hid || !truthy(layer.get("visible")) {
                            off.push(layer);
                        } else {
                            on.push(layer);
                        }
                    }
                }
            }
        }
        let (mut on, mut off_layers) = (Vec::new(), Vec::new());
        sort(children, false, &mut on, &mut off_layers);
        let mut out: Vec<Unit<'a>> = Vec::new();
        if include_hidden && !off_layers.is_empty() {
            out.push(Unit::Folder { folder: f_, units: off_layers.iter().map(|l| hidden_unit(k, doc, l, frame)).collect(), hidden: true, held: Some(format!("{} (hidden layers)", s(f_, "name").unwrap_or(""))) });
        }
        out.push(Unit::Picture { layers: on, own: None, in_hidden: hide, inside: inside.to_vec(), hidden: off });
        return out;
    }
    let mut ins = inside.to_vec();
    ins.push(s(f_, "id").unwrap_or("").to_string());
    vec![Unit::Folder { folder: f_, units: level_units(k, doc, children, frame, include_hidden, &ins, hide), hidden: off, held: None }]
}

fn non_empty(u: &mut Unit) -> bool {
    match u {
        Unit::Folder { units, .. } => {
            units.retain_mut(non_empty);
            true
        }
        Unit::Picture { layers, .. } => !layers.is_empty(),
        _ => true,
    }
}

/// Layers bottom first as PDF units. Hidden layers and folders are left out unless `include_hidden` (the Illustrator data keeps them, off).
fn flat_plan<'a>(k: &Kinds, doc: &'a Value, shown: &'a Value, frame: f64, include_hidden: bool) -> Vec<Unit<'a>> {
    let tree = layer_tree(shown);
    let mut units = level_units(k, doc, &tree, frame, include_hidden, &[], false);
    units.retain_mut(non_empty);
    units
}

// ---------------------------------------------------------------- pictures

/// A picture of some layers on their own (with their effects, clipping and masks), the stage's size at `scale`.
fn layers_picture(doc: &Value, blobs: &Blobs, frame: f64, layers: &[&Value], scale: f64, plain: bool, inside: &[String], reveal: bool, threads: u16) -> Option<Image> {
    let ids: Vec<&str> = layers.iter().filter_map(|l| s(l, "id")).collect();
    let mut d = doc.clone();
    if let Some(folders) = d.get_mut("folders").and_then(Value::as_object_mut) {
        for id in inside {
            if let Some(fo) = folders.get_mut(id) {
                if let Value::Object(m) = fo {
                    m.insert("visible".into(), Value::Bool(true));
                    m.insert("opacity".into(), fl_doc::jv::num(1.0));
                    m.shift_remove("blend");
                    m.shift_remove("effects");
                }
            }
        }
        if reveal {
            for fo in folders.values_mut() {
                if let Value::Object(m) = fo {
                    m.insert("visible".into(), Value::Bool(true));
                }
            }
        }
    }
    let solo = plain && layers.len() == 1;
    if let Some(ls) = d.get_mut("layers").and_then(Value::as_array_mut) {
        for l in ls.iter_mut() {
            let keep = s(l, "id").is_some_and(|id| ids.contains(&id)) || s(l, "kind") == Some("camera");
            if let Value::Object(m) = l {
                if keep && s_of(m, "kind") != Some("camera") {
                    m.insert("visible".into(), Value::Bool(true));
                    if solo {
                        m.insert("opacity".into(), fl_doc::jv::num(1.0));
                        m.shift_remove("blend");
                        m.insert("clipToBelow".into(), Value::Bool(false));
                        m.shift_remove("mask");
                        m.shift_remove("folder");
                    }
                } else if s_of(m, "kind") != Some("camera") {
                    m.insert("visible".into(), Value::Bool(false));
                }
            }
        }
    }
    let (w, h) = (f_or(&d, "width", 1.0), f_or(&d, "height", 1.0));
    let view = fl_render::View::export(w, h, scale);
    let opts = fl_render::RenderOptions { background: false, ..fl_render::RenderOptions::default() };
    let scene = fl_render::build_scene_blobs(&d, blobs, frame, &opts, &view);
    fl_render::render_cpu(&scene, fl_render::CpuOptions { threads, quality: true }).ok()
}

fn s_of<'a>(m: &'a serde_json::Map<String, Value>, k: &str) -> Option<&'a str> {
    m.get(k).and_then(Value::as_str)
}

// ---------------------------------------------------------------- the file

fn draw_unit(fr: &mut Frame, cx: &mut Content, u: &Unit, shown: &Value) {
    if let Unit::Folder { folder, units, hidden, held } = u {
        let name = held.as_deref().unwrap_or_else(|| s(folder, "name").unwrap_or(""));
        let oc = fr.w.begin_layer(name, *hidden);
        cx.push(format!("/OC /{oc} BDC"));
        let (opacity, blend) = if held.is_some() { (1.0, None) } else { (f_or(folder, "opacity", 1.0), s(folder, "blend")) };
        fr.grouped(cx, opacity, blend, &mut |me: &mut Frame, c: &mut Content| {
            for x in units {
                draw_unit(me, c, x, shown);
            }
        });
        cx.push("EMC");
        fr.w.end_layer();
        return;
    }
    let (name, hidden) = match u {
        Unit::Vector { layer: l, hidden } => (s(l, "name").unwrap_or("").to_string(), *hidden),
        Unit::Picture { layers, own, hidden, .. } => (
            {
                if layers.len() == 1 { s(layers[0], "name").unwrap_or("").to_string() } else if let Some(o) = own { s(o, "name").unwrap_or("").to_string() } else { layers.iter().map(|l| s(l, "name").unwrap_or("")).collect::<Vec<_>>().join(" + ") }
            },
            *hidden,
        ),
        Unit::Folder { .. } => (String::new(), false),
    };
    let oc = fr.w.begin_layer(&name, hidden);
    cx.push(format!("/OC /{oc} BDC"));
    match u {
        Unit::Vector { layer: l, .. } => {
            let d = pose_at(&fr.kinds, fr.doc, l, fr.frame, 0).map(|d| d.into_owned());
            let cam = layer_camera_matrix(fr.doc, l, fr.view.as_ref());
            if let Some(d) = d {
                fr.grouped(cx, f_or(l, "opacity", 1.0), s(l, "blend"), &mut |me: &mut Frame, c: &mut Content| {
                    if let Some(cam) = &cam {
                        c.push(format!("q {} cm", cam.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" ")));
                    }
                    me.draw_drawing(c, &d, f_or(l, "pixelSize", 1.0));
                    if cam.is_some() {
                        c.push("Q");
                    }
                });
            }
        }
        Unit::Picture { layers, own, in_hidden, inside, .. } => {
            let img = layers_picture(shown, fr.blobs, fr.frame, layers, fr.picture_scale, own.is_some(), inside, *in_hidden, fr.cpu_threads);
            let crisp = fr.crisp || layers.iter().all(|l| s(l, "kind") != Some("vector"));
            if let Some(img) = img {
                let (w, h) = (f_or(fr.doc, "width", 1.0), f_or(fr.doc, "height", 1.0));
                let mut draw = |me: &mut Frame, c: &mut Content| {
                    let name = me.w.image(img.width, img.height, &img.rgba, !crisp);
                    c.push(format!("q {} 0 0 {} 0 {} cm /{name} Do Q", num(w), num(-h), num(h)));
                };
                match own {
                    Some(o) => fr.grouped(cx, f_or(o, "opacity", 1.0), s(o, "blend"), &mut draw),
                    None => draw(fr, cx),
                }
            }
        }
        Unit::Folder { .. } => {}
    }
    cx.push("EMC");
    fr.w.end_layer();
}

/// How many layers of this drawing come into a PDF or .ai as pictures rather than shapes (looking inside folders, and at the hidden layers
/// when the plan keeps them), for the Export window to say so before anyone exports (`pictureCount`).
pub fn picture_count(doc: &Value, frame: usize, include_hidden: bool) -> usize {
    let exported: Vec<Value> = list(doc, "layers").iter().filter(|l| !truthy(l.get("reference")) && s(l, "kind") != Some("camera")).cloned().collect();
    let shown = with(doc, "layers", Value::Array(exported));
    let kinds = fl_particles::kind::kinds();
    fn count(units: &[Unit]) -> usize {
        units.iter().map(|u| match u {
            Unit::Picture { .. } => 1,
            Unit::Folder { units, .. } => count(units),
            Unit::Vector { .. } => 0,
        }).sum()
    }
    count(&flat_plan(&kinds, doc, &shown, frame as f64, include_hidden))
}

pub struct PdfOptions {
    pub frames: Vec<usize>,
    /// Points per document pixel.
    pub scale: f64,
    /// The page colour, or None for a see-through page.
    pub background: Option<String>,
    pub title: String,
    pub crisp: bool,
    pub threads: u16,
    /// A .ai: Illustrator's own data goes in with the PDF (real layers, hidden ones too, live text and artboards).
    pub native: bool,
    /// A .ai (with or without Illustrator's data) says so in the file's creator.
    pub ai: bool,
}

pub struct PdfOut {
    pub bytes: Vec<u8>,
    pub notes: Vec<String>,
    /// Pictures that went in (layers PDF can't draw as vector).
    pub pictures: usize,
}

/// A PDF with a page per frame.
pub fn write_pdf(doc: &Value, blobs: &Blobs, opts: &PdfOptions, progress: &dyn Fn(usize)) -> PdfOut {
    let (dw, dh) = (f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
    // Pictures of flattened layers are drawn at twice the page size (at least the stage size), so they print sharp.
    let picture_scale = 4.0f64.min(1.0f64.max(opts.scale * 2.0)).min(8192.0 / dw.max(dh));
    let mut w = PdfWriter::new();
    if opts.native {
        w.record();
    }
    let mut fr = Frame { w, doc, blobs, kinds: fl_particles::kind::kinds(), frame: 0.0, washes: vec![], view: None, picture_scale, crisp: opts.crisp, notes: vec![], cpu_threads: opts.threads, native: opts.native };
    let exported: Vec<Value> = list(doc, "layers").iter().filter(|l| !truthy(l.get("reference")) && s(l, "kind") != Some("camera")).cloned().collect();
    let shown = with(doc, "layers", Value::Array(exported));
    let mut pages: Vec<(String, f64, f64)> = Vec::new();
    for (i, frame) in opts.frames.iter().enumerate() {
        fr.frame = *frame as f64;
        let mut cx = Content::new();
        cx.push(format!("{} 0 0 {} 0 {} cm", num(opts.scale), num(-opts.scale), num(dh * opts.scale)));
        if let Some(bg) = &opts.background {
            let oc = fr.w.begin_layer("Background", false);
            cx.push(format!("/OC /{oc} BDC"));
            let washes: Vec<Wash> = vec![];
            cx.fill_color(&mut fr.w, &washes, bg, 1.0);
            cx.push(format!("0 0 {} {} re f", num(dw), num(dh)));
            cx.push("EMC");
            fr.w.end_layer();
        }
        fr.view = camera_view_at(doc, *frame as f64);
        let kinds = fl_particles::kind::kinds();
        let units = flat_plan(&kinds, doc, &shown, *frame as f64, opts.native);
        for u in &units {
            draw_unit(&mut fr, &mut cx, u, &shown);
        }
        pages.push((cx.to_text(), dw * opts.scale, dh * opts.scale));
        progress(i);
    }
    let pictures = fr.w.images;
    let notes = std::mem::take(&mut fr.notes);
    let bytes = fr.w.finish(&pages, &opts.title, if opts.ai { "Frameling (PDF compatible Illustrator file)" } else { "Frameling" }, opts.native);
    let _ = js;
    PdfOut { bytes, notes, pictures }
}
