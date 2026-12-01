//! Illustrator's own data for a .ai file (`src/export/ai-native.ts`), so layers, folders and artboards arrive as real ones.
//!
//! A .ai file is a PDF, and Adobe Illustrator reads two things from it: the PDF drawing (when it knows nothing else, it imports that, which
//! flattens layers into groups and asks for a page), and its own private data kept in the page's /PieceInfo /Illustrator /Private streams
//! (AIMetaData and AIPrivateData1..n). That data is the document as the PostScript style operators Illustrator has used since version 3
//! ("%AI5_BeginLayer", "m", "L", "c", "Xa", ...), split into 64 KB blocks. When it is there Illustrator opens it as its own file.
//!
//! This writes that data from the same drawing the PDF part holds: it reads the PDF content streams the writer made (a small set of
//! operators, see `Tr::exec`) and says the same things in Illustrator's operators. Layers and folders come from the PDF layers (optional
//! content) the writer wraps each unit in, artboards from the pages. Everything is our own text; only the names of the operators and the
//! layout of the file come from what Illustrator itself writes and reads.

use crate::ai_text::{live_font_name, text_item, text_setup_lines, AiTextFrame};
use crate::pdf::{LiveInfo, PdfWriter};
use fl_doc::gradient::{sorted_stops, Stop};
use fl_doc::jv::{f_or, list, s};
use fl_geom::js::{num_to_string, round};
use serde_json::Value;

type Mat = [f64; 6];
const IDENT: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` applied first, then `n` (PDF's cm order: new = m x current).
fn mul(m: Mat, n: Mat) -> Mat {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn apply(m: Mat, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn r4(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let r = round(v * 10000.0) / 10000.0;
    if r == 0.0 { "0".into() } else { num_to_string(r) }
}

/// A string in Illustrator's brackets: the escapes it uses, the rest as UTF-8 (a run of line breaks is one space).
pub fn ai_string(t: &str) -> String {
    let mut o = String::from("(");
    let mut in_break = false;
    for c in t.chars() {
        if c == '\r' || c == '\n' {
            if !in_break {
                o.push(' ');
            }
            in_break = true;
            continue;
        }
        in_break = false;
        if matches!(c, '\\' | '(' | ')') {
            o.push('\\');
        }
        o.push(c);
    }
    o.push(')');
    o
}

// ---------------------------------------------------------------- colour

type Rgb = [f64; 3];

/// The CMYK numbers that go with an RGB colour (the file is an RGB document; Illustrator shows the RGB part).
fn cmyk([r, g, b]: Rgb) -> [f64; 4] {
    let k = 1.0 - r.max(g).max(b);
    if k >= 1.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    [(1.0 - r - k) / (1.0 - k), (1.0 - g - k) / (1.0 - k), (1.0 - b - k) / (1.0 - k), k]
}

/// Colour numbers the way Illustrator writes a custom colour: cyan magenta yellow black, then red green blue.
fn color_ops(c: Rgb) -> String {
    let k = cmyk(c);
    k.iter().chain(c.iter()).map(|v| r4(*v)).collect::<Vec<_>>().join(" ")
}

/// `parseHex`: the colour and its opacity.
fn parse_hex(c: &str) -> (Rgb, f64) {
    let h = c.replace('#', "");
    let f: String = if h.len() == 3 || h.len() == 4 { h.chars().flat_map(|x| [x, x]).collect() } else { h };
    let v = |i: usize| -> f64 {
        match f.get(i..i + 2).and_then(|t| i64::from_str_radix(t, 16).ok()) {
            Some(n) => n as f64 / 255.0,
            None => f64::NAN,
        }
    };
    let z = |x: f64| if x.is_nan() { 0.0 } else { x };
    ([z(v(0)), z(v(2)), z(v(4))], if f.len() >= 8 { v(6) } else { 1.0 })
}

// ---------------------------------------------------------------- the tree of layers

#[derive(Clone, Debug)]
enum Item {
    Text(String),
    Group(usize),
    Raster { head: String, body: Vec<u8>, tail: String },
}

/// A group of items with its own opacity and blend (Illustrator stores them after the items).
#[derive(Debug, Default)]
struct Group {
    items: Vec<Item>,
    opacity: f64,
    blend: usize,
}

#[derive(Debug)]
struct Layer {
    name: String,
    items: Vec<Item>,
    children: Vec<usize>,
    opacity: f64,
    blend: usize,
    /// Switched off in the document.
    hidden: bool,
}

#[derive(Default)]
struct Arena {
    layers: Vec<Layer>,
    groups: Vec<Group>,
}

impl Arena {
    fn layer(&mut self, name: &str) -> usize {
        self.layers.push(Layer { name: name.to_string(), items: vec![], children: vec![], opacity: 1.0, blend: 0, hidden: false });
        self.layers.len() - 1
    }

    fn group(&mut self, opacity: f64, blend: usize) -> usize {
        self.groups.push(Group { items: vec![], opacity, blend });
        self.groups.len() - 1
    }
}

fn blend_index(b: &str) -> usize {
    match b {
        "Multiply" => 1,
        "Screen" => 2,
        "Overlay" => 3,
        "SoftLight" => 4,
        "HardLight" => 5,
        "ColorDodge" => 6,
        "ColorBurn" => 7,
        "Darken" => 8,
        "Lighten" => 9,
        "Difference" => 10,
        "Exclusion" => 11,
        "Hue" => 12,
        "Saturation" => 13,
        "Color" => 14,
        "Luminosity" => 15,
        _ => 0,
    }
}

#[derive(Clone, Debug)]
struct Sub {
    segs: Vec<(u8, Vec<f64>)>,
    closed: bool,
}

#[derive(Clone)]
struct GState {
    ctm: Mat,
    fill: Rgb,
    stroke: Rgb,
    lw: f64,
    cap: f64,
    join: f64,
    /// Dashes and gaps (as the page has them), and where the pattern starts.
    dash: Vec<f64>,
    phase: f64,
    ca: f64,
    big_ca: f64,
    blend: String,
    fade: bool,
}

fn gs_of() -> GState {
    GState { ctm: IDENT, fill: [0.0; 3], stroke: [0.0; 3], lw: 1.0, cap: 1.0, join: 1.0, dash: vec![], phase: 0.0, ca: 1.0, big_ca: 1.0, blend: "Normal".into(), fade: false }
}

/// What Illustrator needs written once for the whole file.
#[derive(Default)]
struct Resources {
    /// The gradients, by what makes two the same: name and definition.
    gradients: Vec<(String, String, Value)>,
    /// The live text frames, in the order their art items name them.
    texts: Vec<AiTextFrame>,
    /// Where the text space (y down, centred on 8191) has the first artboard's corner.
    origin: (f64, f64),
}

/// The artboards, and the drawing of each page read into layers.
pub struct AiPageInput {
    pub content: String,
    /// Page size in points.
    pub width: f64,
    pub height: f64,
}

#[derive(Clone)]
enum Mark {
    Oc,
    Live { text: bool, id: usize },
}

#[derive(Clone, Copy)]
enum BoxRef {
    Layer(usize),
    Group(usize),
}

struct PendingFill {
    key: String,
    subs: Vec<Sub>,
    rgb: Rgb,
    a: f64,
    rule: bool,
    blend: usize,
}

/// How a path is to be painted.
#[derive(Default)]
struct Paint {
    fill: Option<Rgb>,
    fill_a: f64,
    stroke: Option<Rgb>,
    stroke_a: f64,
    width: f64,
    cap: Option<f64>,
    join: Option<f64>,
    dash: Vec<f64>,
    phase: f64,
    rule: bool,
    blend: usize,
    gradient: Option<(Value, Mat)>,
    stroke_gradient: Option<(Value, Mat)>,
}

fn cap_num(c: &str) -> f64 {
    match c {
        "butt" => 0.0,
        "square" => 2.0,
        _ => 1.0,
    }
}

fn join_num(c: &str) -> f64 {
    match c {
        "miter" => 0.0,
        "bevel" => 2.0,
        _ => 1.0,
    }
}

/// One thing on the stack of a content stream: a number, or a name.
#[derive(Clone, Debug)]
enum Tok {
    Num(f64),
    Name(String),
}

impl Tok {
    fn n(&self) -> f64 {
        match self {
            Tok::Num(v) => *v,
            Tok::Name(_) => f64::NAN,
        }
    }

    fn text(&self) -> String {
        match self {
            Tok::Num(v) => num_to_string(*v),
            Tok::Name(t) => t.clone(),
        }
    }
}

/// Reads one page's content stream into layers.
struct Tr<'a> {
    w: &'a PdfWriter,
    res: &'a mut Resources,
    arena: &'a mut Arena,
    x0: f64,
    y0: f64,
    roots: Vec<usize>,
    boxes: Vec<BoxRef>,
    layer_stack: Vec<usize>,
    marks: Vec<Mark>,
    gs: GState,
    saved: Vec<GState>,
    subs: Vec<Sub>,
    cur: Option<Sub>,
    pending_clip: bool,
    pending_fill: Option<PendingFill>,
    root_name: String,
}

fn sub_key(l: &[Sub]) -> String {
    l.iter()
        .map(|s| s.segs.iter().map(|g| g.1.iter().map(|v| num_to_string(round(v * 100.0))).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";") + if s.closed { "z" } else { "" })
        .collect::<Vec<_>>()
        .join("|")
}

fn sub_text(s: &Sub) -> Vec<String> {
    let mut out = Vec::new();
    let first = &s.segs[0];
    out.push(format!("{} {} m", r4(first.1[0]), r4(first.1[1])));
    for g in &s.segs[1..] {
        if g.0 == b'c' {
            out.push(format!("{} c", g.1.iter().map(|v| r4(*v)).collect::<Vec<_>>().join(" ")));
        } else {
            out.push(format!("{} {} L", r4(g.1[0]), r4(g.1[1])));
        }
    }
    if s.closed {
        let last = &s.segs[s.segs.len() - 1];
        let lp = &last.1[last.1.len() - 2..];
        // Illustrator writes the closing point again before the closing paint operator.
        if (lp[0] - first.1[0]).abs() > 1e-6 || (lp[1] - first.1[1]).abs() > 1e-6 {
            out.push(format!("{} {} L", r4(first.1[0]), r4(first.1[1])));
        }
    }
    out
}

impl Tr<'_> {
    fn items(&mut self) -> &mut Vec<Item> {
        match self.boxes.last().copied() {
            Some(BoxRef::Layer(l)) => &mut self.arena.layers[l].items,
            Some(BoxRef::Group(g)) => &mut self.arena.groups[g].items,
            None => {
                // Drawing outside any layer (nothing the writer makes, but be safe) goes into one extra layer.
                let name = self.root_name.clone();
                let found = self.roots.iter().copied().find(|r| self.arena.layers[*r].name == name);
                let l = match found {
                    Some(l) => l,
                    None => {
                        let l = self.arena.layer(&name);
                        self.roots.push(l);
                        l
                    }
                };
                &mut self.arena.layers[l].items
            }
        }
    }

    fn push_item(&mut self, i: Item) {
        self.items().push(i);
    }

    fn pt(&self, x: f64, y: f64) -> (f64, f64) {
        let (px, py) = apply(self.gs.ctm, x, y);
        (px + self.x0, py - self.y0)
    }

    fn scale(&self) -> f64 {
        (self.gs.ctm[0] * self.gs.ctm[3] - self.gs.ctm[1] * self.gs.ctm[2]).abs().sqrt()
    }

    fn flush_fill(&mut self) {
        if let Some(f) = self.pending_fill.take() {
            self.paint_path(&f.subs, Paint { fill: Some(f.rgb), fill_a: f.a, rule: f.rule, blend: f.blend, ..Default::default() });
        }
    }

    /// Writes the paths as Illustrator items: a path, or a compound path for several.
    fn paint_path(&mut self, list_: &[Sub], p: Paint) {
        let mut out: Vec<String> = Vec::new();
        if let Some((g, ctm)) = &p.stroke_gradient {
            // A line painted with a gradient: no fill, and each path takes the gradient across itself.
            let live: Vec<&Sub> = list_.iter().filter(|s| s.segs.len() > 1).collect();
            if live.is_empty() {
                return;
            }
            out.push("0 O".into());
            out.push("0 R".into());
            out.push(format!("{} {} 0 0 0 Xy", p.blend, r4(p.stroke_a)));
            out.push(format!("{} J {} j {} w 10 M []0 d", r4(p.cap.unwrap_or(0.0)), r4(p.join.unwrap_or(0.0)), r4(p.width)));
            out.push("0 XR".into());
            if live.len() > 1 {
                out.push("*u".into());
            }
            for s in &live {
                out.extend(sub_text(s));
                out.extend(self.gradient_block(g, *ctm, s, Some((if s.closed { 's' } else { 'S' }, p.width))));
                out.push("2 BB".into());
            }
            if live.len() > 1 {
                out.push("*U".into());
            }
            out.push("0 1 0 0 0 Xy".into());
            self.push_item(Item::Text(out.join("\n")));
            return;
        }
        let opacity = if p.gradient.is_some() { p.fill_a } else { f64::max(if p.fill.is_some() { p.fill_a } else { 0.0 }, if p.stroke.is_some() { p.stroke_a } else { 0.0 }) };
        // A fill and stroke at different strengths are two items, so each keeps its own.
        if p.fill.is_some() && p.stroke.is_some() && (p.fill_a - p.stroke_a).abs() > 0.002 {
            let (a, b) = (p.fill_a, p.stroke_a);
            self.paint_path(list_, Paint { fill: p.fill, fill_a: a, stroke: None, stroke_a: b, width: p.width, cap: p.cap, join: p.join, dash: p.dash.clone(), phase: p.phase, rule: p.rule, blend: p.blend, gradient: p.gradient.clone(), stroke_gradient: None });
            self.paint_path(list_, Paint { fill: None, fill_a: a, stroke: p.stroke, stroke_a: b, width: p.width, cap: p.cap, join: p.join, dash: p.dash.clone(), phase: p.phase, rule: p.rule, blend: p.blend, gradient: p.gradient.clone(), stroke_gradient: None });
            return;
        }
        out.push("0 O".into());
        if let Some(f) = p.fill {
            out.push(format!("{} Xa", color_ops(f)));
        }
        out.push("0 R".into());
        if let Some(st) = p.stroke {
            out.push(format!("{} XA", color_ops(st)));
        }
        out.push(format!("{} {} 0 0 0 Xy", p.blend, r4(opacity)));
        out.push(format!("{} J {} j {} w 10 M [{}]{} d", r4(p.cap.unwrap_or(0.0)), r4(p.join.unwrap_or(0.0)), r4(if p.width == 0.0 && p.stroke.is_none() { 1.0 } else { p.width }), p.dash.iter().map(|v| r4(*v)).collect::<Vec<_>>().join(" "), r4(p.phase)));
        out.push(format!("{} XR", if p.rule { 1 } else { 0 }));
        let live: Vec<&Sub> = list_.iter().filter(|s| s.segs.len() > 1).collect();
        if live.is_empty() {
            return;
        }
        let paint = |s: &Sub| -> &'static str {
            match (p.fill.is_some() && p.stroke.is_some(), p.fill.is_some(), s.closed) {
                (true, _, true) => "b",
                (true, _, false) => "B",
                (false, true, true) => "f",
                (false, true, false) => "F",
                (false, false, true) => "s",
                (false, false, false) => "S",
            }
        };
        let several = live.len() > 1;
        if several {
            out.push("*u".into());
        }
        for s in &live {
            out.extend(sub_text(s));
            if let Some((g, ctm)) = &p.gradient {
                out.extend(self.gradient_block(g, *ctm, s, None));
            } else {
                out.push(paint(s).into());
            }
            if p.gradient.is_some() {
                out.push("0 BB".into());
            }
        }
        if several {
            out.push("*U".into());
        }
        out.push("0 1 0 0 0 Xy".into());
        self.push_item(Item::Text(out.join("\n")));
    }

    fn finish_path(&mut self, op: &str) {
        if let Some(c) = self.cur.take() {
            self.subs.push(c);
        }
        let list_ = std::mem::take(&mut self.subs);
        self.pending_clip = false;
        if op == "n" {
            return; // only a clip, handled with `sh`
        }
        let blend = blend_index(&self.gs.blend);
        let dash_of = |me: &Tr| -> (Vec<f64>, f64) {
            if me.gs.dash.is_empty() { (vec![], 0.0) } else { (me.gs.dash.iter().map(|v| v * me.scale()).collect(), me.gs.phase * me.scale()) }
        };
        if op == "f" || op == "f*" {
            self.flush_fill();
            self.pending_fill = Some(PendingFill { key: sub_key(&list_), subs: list_, rgb: self.gs.fill, a: self.gs.ca, rule: op == "f*", blend });
        } else if op == "S" {
            let w = self.gs.lw * self.scale();
            let (dash, phase) = dash_of(self);
            let join_it = self.pending_fill.as_ref().is_some_and(|f| f.key == sub_key(&list_) && (f.a - self.gs.big_ca).abs() < 0.002);
            if join_it {
                let f = self.pending_fill.take().unwrap();
                let p = Paint { fill: Some(f.rgb), fill_a: f.a, stroke: Some(self.gs.stroke), stroke_a: self.gs.big_ca, width: w, cap: Some(self.gs.cap), join: Some(self.gs.join), dash, phase, rule: f.rule, blend, ..Default::default() };
                self.paint_path(&list_, p);
            } else {
                self.flush_fill();
                let p = Paint { stroke: Some(self.gs.stroke), stroke_a: self.gs.big_ca, width: w, cap: Some(self.gs.cap), join: Some(self.gs.join), dash, phase, blend, ..Default::default() };
                self.paint_path(&list_, p);
            }
        }
    }

    /// Group forms (`Do`): a transparency group with opacity or blend becomes an Illustrator group; the rest is inlined.
    fn run_form(&mut self, name: &str) {
        let Some(text) = self.w.form_info.get(name).cloned() else { return };
        let wraps = !self.gs.fade && (self.gs.ca < 0.999 || self.gs.blend != "Normal");
        self.flush_fill();
        if wraps {
            let g = self.arena.group(self.gs.ca, blend_index(&self.gs.blend));
            self.push_item(Item::Group(g));
            self.boxes.push(BoxRef::Group(g));
            let outer = self.gs.clone();
            self.gs = GState { ca: 1.0, big_ca: 1.0, blend: "Normal".into(), ..self.gs.clone() };
            self.exec(&text);
            self.flush_fill();
            self.gs = outer;
            self.boxes.pop();
        } else {
            let outer = self.gs.clone();
            self.exec(&text);
            self.flush_fill();
            self.gs = outer;
        }
    }

    fn draw_image(&mut self, name: &str) {
        let Some((w, h, px)) = self.w.image_info.get(name).cloned() else { return };
        self.flush_fill();
        let blend = blend_index(&self.gs.blend);
        let item = raster_item(w, h, &px, self.gs.ctm, self.x0, self.y0, self.gs.ca, blend);
        self.push_item(item);
    }

    fn shade(&mut self, name: &str) {
        let Some(g) = self.w.shading_info.get(name).cloned() else { return };
        if self.subs.is_empty() {
            return;
        }
        self.flush_fill();
        let list_ = std::mem::take(&mut self.subs);
        self.cur = None;
        let p = Paint { fill_a: self.gs.ca, blend: blend_index(&self.gs.blend), rule: false, gradient: Some((g, self.gs.ctm)), fill: Some([0.0; 3]), ..Default::default() };
        self.paint_path(&list_, p);
    }

    /// A text the PDF part drew as outlines becomes a live Illustrator text frame.
    fn live_text(&mut self, id: usize) {
        let Some(LiveInfo::Text { text, font, weight, italic, size, color, align, line_height, letter_spacing, opacity, matrix }) = self.w.live_info.get(id.wrapping_sub(1)).cloned() else { return };
        // The text's own space to the page (points, y up), then to the file's art space.
        let mp = mul(matrix, self.gs.ctm);
        let (mut a, mut b, mut c, mut d, tx, ty) = (mp[0], -mp[1], mp[2], -mp[3], mp[4] + self.x0, mp[5] - self.y0);
        // A turned, evenly scaled text keeps its size as the font size; anything else keeps the scale in the matrix.
        let k = a.hypot(b);
        let similar = k > 1e-6 && (c.hypot(d) - k).abs() < k * 1e-3 && (a * c + b * d).abs() < k * k * 1e-3 && a * d - b * c > 0.0;
        let fsize = if similar { size * k } else { size };
        if similar {
            (a, b, c, d) = (a / k, b / k, c / k, d / k);
        }
        let (ox, oy) = self.res.origin;
        // The frame's own origin sits at the text space's origin: the matrix has to carry that to where the text goes.
        let (fx, fy) = (ox + tx, oy - ty);
        let m: Mat = [a, b, c, d, fx - (a * ox + c * oy), fy - (b * ox + d * oy)];
        let (rgb, ca) = parse_hex(&color);
        let index = self.res.texts.len();
        self.res.texts.push(AiTextFrame {
            text,
            font: live_font_name(&font, weight, italic),
            size: fsize,
            rgb,
            align: match align.as_str() {
                "center" => 2,
                "right" => 1,
                _ => 0,
            },
            leading: line_height * fsize,
            tracking: (letter_spacing / f64::max(1e-6, size)) * 1000.0,
            m,
        });
        self.push_item(Item::Text(text_item(index, 0, opacity * ca)));
    }

    /// A gradient line the PDF part drew as an outline becomes a path with a real gradient stroke.
    fn live_stroke(&mut self, id: usize) {
        let Some(LiveInfo::Stroke { paths, width, join, cap, gradient, opacity }) = self.w.live_info.get(id.wrapping_sub(1)).cloned() else { return };
        let mut list_: Vec<Sub> = Vec::new();
        for sp in &paths {
            let pts = list(sp, "points");
            if pts.is_empty() {
                continue;
            }
            let xy = |q: &Value, k: &str| -> (f64, f64) { (f_or(&q[k], "x", 0.0), f_or(&q[k], "y", 0.0)) };
            let (x, y) = self.pt(f_or(&pts[0], "x", 0.0), f_or(&pts[0], "y", 0.0));
            let mut sub = Sub { segs: vec![(b'm', vec![x, y])], closed: sp.get("closed").is_some_and(|v| fl_doc::jv::truthy(Some(v))) };
            let has_c = |q: &Value| q.get("c1").is_some_and(|v| v.is_object()) && q.get("c2").is_some_and(|v| v.is_object());
            let seg = |me: &Tr, sub: &mut Sub, q: &Value| {
                if has_c(q) {
                    let (c1, c2) = (xy(q, "c1"), xy(q, "c2"));
                    let (a, b2, e) = (me.pt(c1.0, c1.1), me.pt(c2.0, c2.1), me.pt(f_or(q, "x", 0.0), f_or(q, "y", 0.0)));
                    sub.segs.push((b'c', vec![a.0, a.1, b2.0, b2.1, e.0, e.1]));
                } else {
                    let e = me.pt(f_or(q, "x", 0.0), f_or(q, "y", 0.0));
                    sub.segs.push((b'l', vec![e.0, e.1]));
                }
            };
            for q in &pts[1..] {
                seg(self, &mut sub, q);
            }
            if sub.closed && has_c(&pts[0]) {
                seg(self, &mut sub, &pts[0]);
            }
            list_.push(sub);
        }
        if list_.is_empty() {
            return;
        }
        self.flush_fill();
        let p = Paint { stroke: Some([0.0; 3]), stroke_a: opacity, width: width * self.scale(), cap: Some(cap_num(&cap)), join: Some(join_num(&join)), blend: blend_index(&self.gs.blend), stroke_gradient: Some((gradient, self.gs.ctm)), ..Default::default() };
        self.paint_path(&list_, p);
    }

    fn exec(&mut self, text: &str) {
        let mut st: Vec<Tok> = Vec::new();
        let num = |st: &Vec<Tok>, i: usize| -> f64 { st.len().checked_sub(i).map(|k| st[k].n()).unwrap_or(f64::NAN) };
        // A dash array arrives as `[3 2] 0 d`: gather what is between the brackets.
        let mut arr: Option<Vec<f64>> = None;
        let mut last_arr: Vec<f64> = vec![];
        for t in text.split_whitespace() {
            if t.starts_with('[') || arr.is_some() {
                let body = if let Some(b) = t.strip_prefix('[') { b } else { t };
                if t.starts_with('[') {
                    arr = Some(vec![]);
                }
                let end = body.ends_with(']');
                let inner = if end { &body[..body.len() - 1] } else { body };
                if !inner.is_empty() {
                    if let Ok(v) = inner.parse::<f64>() {
                        if v.is_finite() {
                            arr.as_mut().unwrap().push(v);
                        }
                    }
                }
                if end {
                    last_arr = arr.take().unwrap();
                }
                continue;
            }
            let c = t.as_bytes()[0];
            if c == b'/' || c == b'-' || c == b'.' || c.is_ascii_digit() {
                st.push(if c == b'/' { Tok::Name(t.to_string()) } else { Tok::Num(t.parse::<f64>().unwrap_or(f64::NAN)) });
                continue;
            }
            match t {
                "q" => {
                    self.saved.push(self.gs.clone());
                }
                "Q" => {
                    self.flush_fill();
                    if let Some(g) = self.saved.pop() {
                        self.gs = g;
                    }
                }
                "cm" => {
                    let m = mul([num(&st, 6), num(&st, 5), num(&st, 4), num(&st, 3), num(&st, 2), num(&st, 1)], self.gs.ctm);
                    self.gs.ctm = m;
                }
                "rg" => self.gs.fill = [num(&st, 3), num(&st, 2), num(&st, 1)],
                "RG" => self.gs.stroke = [num(&st, 3), num(&st, 2), num(&st, 1)],
                "w" => self.gs.lw = num(&st, 1),
                "J" => self.gs.cap = num(&st, 1),
                "j" => self.gs.join = num(&st, 1),
                "d" => {
                    self.gs.dash = last_arr.clone();
                    self.gs.phase = num(&st, 1);
                }
                "gs" => {
                    let name = st.last().map(|t| t.text()).unwrap_or_default();
                    if let Some(info) = self.w.gs_info.get(name.trim_start_matches('/')) {
                        self.gs.ca = info.fill;
                        self.gs.big_ca = info.stroke;
                        self.gs.blend = info.blend.clone();
                        self.gs.fade = info.fade || self.gs.fade;
                    }
                }
                "m" => {
                    if let Some(c) = self.cur.take() {
                        self.subs.push(c);
                    }
                    let (x, y) = self.pt(num(&st, 2), num(&st, 1));
                    self.cur = Some(Sub { segs: vec![(b'm', vec![x, y])], closed: false });
                }
                "l" => {
                    let p = self.pt(num(&st, 2), num(&st, 1));
                    if let Some(c) = &mut self.cur {
                        c.segs.push((b'l', vec![p.0, p.1]));
                    }
                }
                "c" => {
                    let (a, b, e) = (self.pt(num(&st, 6), num(&st, 5)), self.pt(num(&st, 4), num(&st, 3)), self.pt(num(&st, 2), num(&st, 1)));
                    if let Some(c) = &mut self.cur {
                        c.segs.push((b'c', vec![a.0, a.1, b.0, b.1, e.0, e.1]));
                    }
                }
                "re" => {
                    if let Some(c) = self.cur.take() {
                        self.subs.push(c);
                    }
                    let (x, y, w, h) = (num(&st, 4), num(&st, 3), num(&st, 2), num(&st, 1));
                    let (p0, p1, p2, p3) = (self.pt(x, y), self.pt(x + w, y), self.pt(x + w, y + h), self.pt(x, y + h));
                    self.subs.push(Sub { segs: vec![(b'm', vec![p0.0, p0.1]), (b'l', vec![p1.0, p1.1]), (b'l', vec![p2.0, p2.1]), (b'l', vec![p3.0, p3.1])], closed: true });
                }
                "h" => {
                    if let Some(c) = &mut self.cur {
                        c.closed = true;
                    }
                }
                "f" | "f*" | "S" => self.finish_path(t),
                "W" | "W*" => self.pending_clip = true,
                "n" => {
                    if let Some(c) = self.cur.take() {
                        self.subs.push(c);
                    }
                    // A clip path followed by `sh` keeps the path for the gradient; any other clip is dropped.
                    if !self.pending_clip {
                        self.subs.clear();
                    }
                }
                "sh" => {
                    let name = st.last().map(|t| t.text()).unwrap_or_default();
                    self.shade(name.trim_start_matches('/'));
                    self.pending_clip = false;
                }
                "Do" => {
                    let name = st.last().map(|t| t.text()).unwrap_or_default();
                    let n = name.trim_start_matches('/').to_string();
                    if n.starts_with("Fm") { self.run_form(&n) } else { self.draw_image(&n) }
                }
                "<<" | ">>" => continue,
                "BDC" => {
                    self.flush_fill();
                    let first = st.first().map(|t| t.text()).unwrap_or_default();
                    if first == "/FrText" || first == "/FrStroke" {
                        // A marked piece: what the PDF part draws inside it goes nowhere; the data gets the live version at its end.
                        let sink = self.arena.group(1.0, 0);
                        let id = st.last().map(|t| t.n()).unwrap_or(f64::NAN);
                        self.marks.push(Mark::Live { text: first == "/FrText", id: if id.is_finite() { id as usize } else { 0 } });
                        self.boxes.push(BoxRef::Group(sink));
                    } else {
                        self.marks.push(Mark::Oc);
                        // `/OC /OCn BDC`: a layer, inside the layer or folder being drawn into.
                        let name = st.last().map(|t| t.text()).unwrap_or_default();
                        let idx = name.replace("/OC", "").parse::<usize>().ok().and_then(|i| i.checked_sub(1));
                        let o = idx.and_then(|i| self.w.ocgs.get(i));
                        let l = self.arena.layer(o.map(|o| o.name.as_str()).unwrap_or("Layer"));
                        if o.is_some_and(|o| o.hidden) {
                            self.arena.layers[l].hidden = true;
                        }
                        match self.layer_stack.last().copied() {
                            Some(parent) => self.arena.layers[parent].children.push(l),
                            None => self.roots.push(l),
                        }
                        self.layer_stack.push(l);
                        self.boxes.push(BoxRef::Layer(l));
                    }
                }
                "EMC" => {
                    self.flush_fill();
                    match self.marks.pop() {
                        Some(Mark::Live { text, id }) => {
                            self.boxes.pop();
                            if text { self.live_text(id) } else { self.live_stroke(id) }
                        }
                        _ => {
                            let l = self.layer_stack.pop();
                            self.boxes.pop();
                            if let Some(l) = l {
                                self.hoist(l);
                            }
                        }
                    }
                }
                _ => {}
            }
            st.clear();
        }
    }

    /// A layer whose whole content is one group takes that group's opacity and blend as its own.
    fn hoist(&mut self, l: usize) {
        if self.arena.layers[l].items.len() == 1 {
            if let Item::Group(g) = self.arena.layers[l].items[0] {
                // The group was only there to carry the layer's opacity and blend (a folder's layers sit in layers of their own).
                let items = std::mem::take(&mut self.arena.groups[g].items);
                let (opacity, blend) = (self.arena.groups[g].opacity, self.arena.groups[g].blend);
                let ly = &mut self.arena.layers[l];
                ly.items = items;
                ly.opacity = opacity;
                ly.blend = blend;
            }
        }
    }

    // ---------------------------------------------------------------- gradients

    fn gradient_name(&mut self, g: &Value) -> String {
        let key = serde_json::to_string(&serde_json::json!([g.get("kind"), g.get("stops")])).unwrap_or_default();
        if let Some(e) = self.res.gradients.iter().find(|e| e.0 == key) {
            return e.1.clone();
        }
        let name = format!("Frameling gradient {}", self.res.gradients.len() + 1);
        self.res.gradients.push((key, name.clone(), g.clone()));
        name
    }

    /// The lines that turn the path just written into a gradient filled one (up to and including `f`).
    fn gradient_block(&mut self, g: &Value, ctm: Mat, s: &Sub, line: Option<(char, f64)>) -> Vec<String> {
        // A gradient line starts "1 Bb" and ends with the stroke operator; a filled one starts "Bb" and ends with "f".
        let mut out: Vec<String> = vec![if line.is_some() { "1 Bb".into() } else { "Bb".into() }];
        let end = line.map(|l| l.0.to_string()).unwrap_or_else(|| "f".into());
        let name = self.gradient_name(g);
        let (x0, y0) = (self.x0, self.y0);
        let p = |x: f64, y: f64| -> (f64, f64) {
            let (px, py) = apply(ctm, x, y);
            (px + x0, py - y0)
        };
        let stops = sorted_stops(list(g, "stops"));
        let bg = format!("1 {} 0 0 0 1 1 0 0 1 0 0 1 Bg", ai_string(&name));
        let pt = |k: &str| (f_or(&g[k], "x", 0.0), f_or(&g[k], "y", 0.0));
        let (from, to) = (pt("from"), pt("to"));
        if s_of(g, "kind") == Some("radial") {
            let (cx, cy) = p(from.0, from.1);
            let r = (to.0 - from.0).hypot(to.1 - from.1);
            let (ex, ey) = p(from.0 + r, from.1);
            let (fx, fy) = p(from.0, from.1 + r);
            out.push("0 0 0 0 Bh".into());
            out.push(bg);
            out.push(format!("{} {} {} {} {} {} Bm", r4(ex - cx), r4(ey - cy), r4(fx - cx), r4(fy - cy), r4(cx), r4(cy)));
            out.push(end);
            return out;
        }
        let (x1, y1) = p(from.0, from.1);
        let (x2, y2) = p(to.0, to.1);
        let l = (x2 - x1).hypot(y2 - y1);
        let l = if l == 0.0 { 1.0 } else { l };
        let (ux, uy) = ((x2 - x1) / l, (y2 - y1) / l);
        // The gradient's own width across the path: anything wider than the shape works.
        let ys: Vec<f64> = s.segs.iter().flat_map(|q| q.1.iter().enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, v)| *v)).collect();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for y in &ys {
            lo = lo.min(*y);
            hi = hi.max(*y);
        }
        let h = f64::max(1.0, hi - lo) + 4.0 + line.map(|l| l.1 * 2.0).unwrap_or(0.0);
        let (cc, dd) = (h * uy, -h * ux);
        let mat = |ax: f64, ay: f64, bx: f64, by: f64| format!("{} {} {} {} {} {}", r4(bx - ax), r4(by - ay), r4(cc), r4(dd), r4(ax - cc / 2.0), r4(ay - dd / 2.0));
        const BIG: f64 = 8000.0;
        out.push(bg);
        out.push(format!("{} Xm", mat(x1, y1, x2, y2)));
        out.push(format!("{} Bc", mat(x1 - ux * BIG, y1 - uy * BIG, x1, y1)));
        for i in 0..stops.len().saturating_sub(1) {
            let (a, b) = (stops[i].at, stops[i + 1].at);
            out.push(format!("{} Bm", mat(x1 + (x2 - x1) * a, y1 + (y2 - y1) * a, x1 + (x2 - x1) * b, y1 + (y2 - y1) * b)));
        }
        out.push(format!("{} Bc", mat(x2, y2, x2 + ux * BIG, y2 + uy * BIG)));
        out.push(end);
        out
    }
}

fn s_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    s(v, k)
}

/// The definition of one gradient, written once in the document setup.
fn gradient_def(name: &str, g: &Value) -> Vec<String> {
    let stops: Vec<Stop> = sorted_stops(list(g, "stops"));
    let radial = s_of(g, "kind") == Some("radial");
    let mut out: Vec<String> = vec![format!("%AI5_BeginGradient: {}", ai_string(name)), format!("{} {} {} 0 0 Bd", ai_string(name), if radial { 1 } else { 0 }, stops.len())];
    let colour = |i: usize| parse_hex(&stops[i].color);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    // One run of 256 samples per stretch between stops, a line of hex per colour part.
    out.push("[".into());
    for seg in 0..stops.len().saturating_sub(1) {
        let a = colour(seg).0;
        let b = colour(seg + 1).0;
        let (ca, cb) = (cmyk(a), cmyk(b));
        let mut chans: Vec<Vec<f64>> = (0..4).map(|k| (0..256).map(|i| lerp(ca[k], cb[k], i as f64 / 255.0)).collect()).collect();
        chans.extend((0..3).map(|k| (0..256).map(|i| lerp(a[k], b[k], i as f64 / 255.0)).collect::<Vec<f64>>()));
        for arr in chans {
            let hex: String = arr.iter().map(|v| format!("{:02X}", round(v * 255.0).clamp(0.0, 255.0) as u8)).collect();
            out.push("<".into());
            let mut i = 0;
            while i < hex.len() {
                out.push(hex[i..(i + 80).min(hex.len())].to_string());
                i += 80;
            }
            out.push(">".into());
        }
        out.push("4 %_Br".into());
    }
    out.push("[".into());
    // Linear gradients list their stops from the far end, radial ones from the centre.
    for k in 0..stops.len() {
        let i = if radial { k } else { stops.len() - 1 - k };
        let (rgb, a) = colour(i);
        let line = format!("{} 2 {} 6 50 {}", color_ops(rgb), r4(a), r4(stops[i].at * 100.0));
        out.push(format!("{line} %_BS"));
        out.push(format!("%_{line} Bs"));
    }
    out.push("BD".into());
    out.push("%AI5_EndGradient".into());
    out
}

// ---------------------------------------------------------------- rasters

/// A picture as an Illustrator raster item: RGB, then an alpha plane when some of it is see-through.
#[allow(clippy::too_many_arguments)]
fn raster_item(w: u32, h: u32, px: &[u8], ctm: Mat, x0: f64, y0: f64, opacity: f64, blend: usize) -> Item {
    let n = w as usize * h as usize;
    let alpha = (0..n).any(|i| px[i * 4 + 3] < 255);
    // The picture's top left corner (the unit square's (0,1)) in page points; Illustrator counts its rows down from there.
    let (tx, ty) = apply(ctm, 0.0, 1.0);
    let m = format!("[ {} {} {} {} {} {} ]", r4(ctm[0] / w as f64), r4(ctm[1] / w as f64), r4(ctm[2] / h as f64), r4(ctm[3] / h as f64), r4(tx + x0), r4(ty - y0));
    let planes = if alpha { 4 } else { 3 };
    let mut body = vec![0u8; n * planes];
    for i in 0..n {
        body[i * 3] = px[i * 4];
        body[i * 3 + 1] = px[i * 4 + 1];
        body[i * 3 + 2] = px[i * 4 + 2];
        if alpha {
            body[n * 3 + i] = px[i * 4 + 3];
        }
    }
    let head = [
        "0 O".to_string(),
        "0 R".into(),
        format!("{blend} {} 0 0 0 Xy", r4(opacity)),
        "%AI5_File:".into(),
        "%AI5_BeginRaster".into(),
        "() 1 XG".into(),
        "/DeviceRGB XN".into(),
        format!("{m} {w} {h} 0 Xh"),
        format!("{m} 0 0 {w} {h} {w} {h} 8 3 {} 1 0 4 4 0 0", if alpha { "1 17" } else { "0 1" }),
        format!("%%BeginData: {}", n * 3 + 4),
        "XI".into(),
    ];
    let tail = ["%%EndData", "XH", "%AI5_EndRaster", "N", "0 1 0 0 0 Xy"];
    Item::Raster { head: head.join("\n") + "\n", body, tail: tail.join("\n") }
}

// ---------------------------------------------------------------- the document

const LAYER_COLORS: [[u8; 3]; 8] = [[79, 128, 255], [255, 79, 79], [79, 255, 79], [79, 79, 255], [255, 79, 255], [79, 255, 255], [255, 255, 79], [255, 152, 79]];

/// Joins the layers of several pages that have the same names in the same places (each page's art stays where it is).
fn merge_layers(arena: &mut Arena, into: &mut Vec<usize>, from: Vec<usize>) {
    for (i, l) in from.into_iter().enumerate() {
        let same = into.get(i).copied().filter(|t| arena.layers[*t].name == arena.layers[l].name);
        match same {
            None => into.insert(i.min(into.len()), l),
            Some(t) => {
                let items = std::mem::take(&mut arena.layers[l].items);
                arena.layers[t].items.extend(items);
                let mut kids = std::mem::take(&mut arena.layers[t].children);
                let from_kids = std::mem::take(&mut arena.layers[l].children);
                merge_layers(arena, &mut kids, from_kids);
                arena.layers[t].children = kids;
            }
        }
    }
}

#[derive(Default)]
struct Out {
    bytes: Vec<u8>,
}

impl Out {
    fn ln(&mut self, t: &str) {
        self.bytes.extend_from_slice(t.as_bytes());
        self.bytes.extend_from_slice(b"\r\n");
    }

    fn text(&mut self, t: &str) {
        self.bytes.extend_from_slice(t.as_bytes());
    }

    fn raw(&mut self, b: &[u8]) {
        self.bytes.extend_from_slice(b);
    }
}

fn write_items(o: &mut Out, arena: &Arena, items: &[Item]) {
    for it in items {
        match it {
            Item::Text(t) => o.ln(t),
            Item::Raster { head, body, tail } => {
                o.text(&head.replace('\n', "\r\n"));
                o.raw(body);
                o.ln(&tail.replace('\n', "\r\n"));
            }
            Item::Group(g) => {
                let g = &arena.groups[*g];
                o.ln("u");
                write_items(o, arena, &g.items);
                o.ln("U");
                o.ln(&format!("{} {} 0 2 0 Xy", g.blend, r4(g.opacity)));
                o.ln("0 0 Xd");
                o.ln("6 () XW");
            }
        }
    }
}

fn write_layer(o: &mut Out, arena: &Arena, l: usize, index: &mut usize) {
    let ly = &arena.layers[l];
    let [r, g, b] = LAYER_COLORS[*index % LAYER_COLORS.len()];
    o.ln("%AI5_BeginLayer");
    let shown = if ly.hidden { 0 } else { 1 };
    o.ln(&format!("{shown} 1 1 1 0 0 {shown} {} {r} {g} {b} 0 50 0 Lb", *index));
    *index += 1;
    o.ln(&format!("{} Ln", ai_string(&ly.name)));
    o.ln(&format!("{} AE", if ly.children.is_empty() { 0 } else { 1 }));
    o.ln("0 A");
    o.ln("0 Xw");
    write_items(o, arena, &ly.items);
    for c in &ly.children {
        write_layer(o, arena, *c, index);
    }
    if ly.opacity < 0.999 || ly.blend != 0 {
        o.ln(&format!("{} {} 0 2 0 Xy", ly.blend, r4(ly.opacity)));
        o.ln("0 0 Xd");
        o.ln("7 () XW");
    }
    o.ln("LB");
    o.ln("%AI5_EndLayer--");
}

pub struct AiNative {
    /// The comment header (AIMetaData).
    pub header: Vec<u8>,
    /// The whole document, cut into 64 KB blocks after a small preview block (AIPrivateData1..n).
    pub blocks: Vec<Vec<u8>>,
}

struct Board {
    x: f64,
    w: f64,
    h: f64,
}

/// Illustrator's data for the pages of a PDF the writer has made. Page k sits at artboard k, side by side with a gap.
pub fn native_data(writer: &PdfWriter, pages: &[AiPageInput], title: &str) -> AiNative {
    let gap = 24.0;
    // The text space's origin: where the file's (0, 0) sits in the text space (the ruler origin below, with the half point Illustrator keeps it off by).
    let mut res = Resources { origin: (8191.0 - pages[0].width / 2.0 + 0.5, 8191.0 + pages[0].height / 2.0 + 0.5), ..Default::default() };
    let mut arena = Arena::default();
    let mut layers: Vec<usize> = vec![];
    let mut boards: Vec<Board> = vec![];
    let mut x = 0.0;
    for (i, p) in pages.iter().enumerate() {
        boards.push(Board { x, w: p.width, h: p.height });
        let mut tr = Tr {
            w: writer,
            res: &mut res,
            arena: &mut arena,
            x0: x,
            y0: 0.0,
            roots: vec![],
            boxes: vec![],
            layer_stack: vec![],
            marks: vec![],
            gs: gs_of(),
            saved: vec![],
            subs: vec![],
            cur: None,
            pending_clip: false,
            pending_fill: None,
            root_name: "Layer 1".into(),
        };
        tr.exec(&p.content);
        tr.flush_fill();
        let roots = std::mem::take(&mut tr.roots);
        drop(tr);
        if i == 0 {
            layers = roots;
        } else {
            merge_layers(&mut arena, &mut layers, roots);
        }
        x += p.width + gap;
    }
    // Illustrator wants at least one layer.
    if layers.is_empty() {
        layers.push(arena.layer("Layer 1"));
    }
    let last = boards.last().unwrap();
    let w_all = f64::max(1.0, last.x + last.w);
    let h_all = boards.iter().fold(1.0f64, |m, b| m.max(b.h));
    let mut o = Out::default();
    let ceil = |v: f64| num_to_string(v.ceil());
    let head_lines: Vec<String> = vec![
        "%!PS-Adobe-3.0 ".into(),
        // The file format version we write. Illustrator only reads the extended lines (the "%_" ones, which hold gradient stops and
        // artboards) when the header says Illustrator 17 or newer, the way other programs that write .ai files do.
        "%%Creator: Adobe Illustrator(R) 17.0".into(),
        "%%AI8_CreatorVersion: 30.1.0".into(),
        "%%For: (Frameling) ()".into(),
        format!("%%Title: {}", ai_string(title)),
        "%%CreationDate: 1/1/2026 12:00 PM".into(),
        "%%Canvassize: 16383".into(),
        format!("%%BoundingBox: 0 0 {} {}", ceil(w_all), ceil(h_all)),
        format!("%%HiResBoundingBox: 0 0 {} {}", r4(w_all), r4(h_all)),
        "%%DocumentProcessColors: Cyan Magenta Yellow Black".into(),
        "%AI5_FileFormat 13.0".into(),
        "%AI12_BuildNumber: 136".into(),
        "%AI3_ColorUsage: Color".into(),
        "%AI7_ImageSettings: 0".into(),
        "%%RGBProcessColor: 0 0 0 ([Registration])".into(),
        format!("%AI3_Cropmarks: 0 0 {} {}", r4(boards[0].w), r4(boards[0].h)),
        format!("%AI3_TemplateBox: {} {} {} {}", r4(boards[0].w / 2.0), r4(boards[0].h / 2.0), r4(boards[0].w / 2.0), r4(boards[0].h / 2.0)),
        format!("%AI3_TileBox: 0 0 {} {}", r4(boards[0].w), r4(boards[0].h)),
        "%AI3_DocumentPreview: None".into(),
        "%AI5_ArtSize: 14400 14400".into(),
        "%AI5_RulerUnits: 2".into(),
        "%AI9_ColorModel: 1".into(),
        "%AI5_ArtFlags: 0 0 0 1 0 0 1 0 0".into(),
        "%AI5_TargetResolution: 800".into(),
        format!("%AI5_NumLayers: {}", layers.len()),
        "%AI9_OpenToView: 0 0 1 1196 905 18 0 0 46 89 0 0 0 1 1 0 1 1 0 1".into(),
        // One digit per top layer, top layer first: 7 shown, 6 hidden (bits: shown 1, preview 2, editable 4).
        format!("%AI5_OpenViewLayers: {}", layers.iter().rev().map(|l| if arena.layers[*l].hidden { '6' } else { '7' }).collect::<String>()),
        "%%PageOrigin:0 0".into(),
        "%AI9_Flatten: 1".into(),
        "%AI12_CMSettings: 00.MS".into(),
        "%%EndComments".into(),
    ];
    for l in &head_lines {
        o.ln(l);
    }
    let header = (head_lines.join("\r\n") + "\r\n").into_bytes();
    o.ln("%%BeginProlog");
    o.ln("%%EndProlog");
    o.ln("%%BeginSetup");
    // The layers are written first so the gradients they use are known.
    let mut body = Out::default();
    let mut idx = 0usize;
    for l in &layers {
        write_layer(&mut body, &arena, *l, &mut idx);
    }
    if !res.gradients.is_empty() {
        o.ln("%AI5_Begin_NonPrinting");
        o.ln("Np");
        o.ln(&format!("{} Bn", res.gradients.len()));
        for (_, name, g) in &res.gradients {
            for l in gradient_def(name, g) {
                o.ln(&l);
            }
        }
        o.ln("%AI5_End_NonPrinting--");
    }
    o.ln("%AI9_BeginDocumentData");
    for l in document_data(&boards) {
        o.ln(&format!("%_{l}"));
    }
    o.ln("%AI9_EndDocumentData");
    for l in text_setup_lines(&res.texts, res.origin) {
        o.ln(&l);
    }
    o.ln("%%EndSetup");
    o.raw(&body.bytes);
    o.ln("%%PageTrailer");
    o.ln("gsave annotatepage grestore showpage");
    o.ln("%%Trailer");
    o.ln("%%EOF");
    let all = o.bytes;
    let preview = format!("%%BoundingBox: 0 0 {} {}\r\n%%HiResBoundingBox: 0 0 {} {}\r\n%%EndData\r\n", ceil(w_all), ceil(h_all), r4(w_all), r4(h_all)).into_bytes();
    let mut blocks: Vec<Vec<u8>> = vec![preview];
    for c in all.chunks(65536) {
        blocks.push(c.to_vec());
    }
    AiNative { header, blocks }
}

/// The document data block: the artboards and the few settings that go with them.
fn document_data(boards: &[Board]) -> Vec<String> {
    let mut out: Vec<String> = ["/Document :", "/Dictionary :", "/Dictionary :", "/Dictionary :", "; (GenAIVariationsDictionary) ,", "/Array :", "; (MigratedArtList) ,", "; (GenAIRecorded) ,", "0 /Int (AI11 Document Setup Language Popup) ,", "/Array :"].iter().map(|x| x.to_string()).collect();
    for (i, b) in boards.iter().enumerate() {
        let name = if boards.len() > 1 { format!("Frame {}", i + 1) } else { "Artboard 1".to_string() };
        out.extend([
            "/Dictionary :".to_string(),
            format!("{} {} /RealPointRelToROrigin", r4(b.x), r4(b.h)),
            " (PositionPoint1) ,".into(),
            format!("{} 0 /RealPointRelToROrigin", r4(b.x + b.w)),
            " (PositionPoint2) ,".into(),
            "1 /Real (PAR) ,".into(),
            format!("{} /UnicodeString (Name) ,", ai_string(&name)),
            format!("{} /Bool (IsArtboardDefaultName) ,", if boards.len() > 1 { 0 } else { 1 }),
            "0 /Bool (IsArtboardSelected) ,".into(),
            "0 /Int (DisplayMark) ,".into(),
            format!("{} {} /RealPoint", r4(8191.0 - b.w / 2.0 + b.x), r4(8191.0 + b.h / 2.0)),
            " (RulerOrigin) ,".into(),
            "/FillStyle : 0 1 0 0 0 Xy".into(),
            "0 J 0 j 1 w 10 M []0 d".into(),
            "0 XR".into(),
            "0 0 Xd".into(),
            "/Def ; ".into(),
            " (EachArtboardColor) ,".into(),
            "0 /Bool (IsArtboardLocked) ,".into(),
            format!("({}) /String (ArtboardUUID) ,", uuid(i)),
            "; ,".into(),
        ]);
    }
    out.extend(
        [
            "; (ArtboardArray) ,".to_string(),
            "1 /Bool (AI11 Preserve Text Editability) ,".into(),
            "16383 /Int (AIDocumentCanvasSize) ,".into(),
            "; /Recorded ,".into(),
            "/Dictionary : /NotRecorded ,".into(),
            format!("{} /Int (LastArtboardID) ,", boards.len() - 1),
            "; /NotRecorded ,".into(),
            ";".into(),
        ],
    );
    out
}

fn uuid(i: usize) -> String {
    let h = |n: u64| format!("{:08x}", n & 0xffff_ffff);
    format!("{}-1c3a-4f6e-9a55-{}1234", h(0x46726d00 + i as u64), h(0x6c696e67 + i as u64))
}

/// The date the PDF part stamps on the file, as PDF writes it (`D:20261201123000Z`).
pub fn pdf_date_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("D:{y:04}{m:02}{d:02}{:02}{:02}{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture with nothing see-through, as today's writes it (the numbers are from `rasterItem` run over a 6 by 4 picture at (3, 2)).
    #[test]
    fn a_picture_is_written_as_rgb_when_nothing_is_see_through() {
        let px = vec![255u8; 6 * 4 * 4];
        let ctm: Mat = [6.0, 0.0, 0.0, 4.0, 3.0, 24.0];
        let Item::Raster { head, body, tail } = raster_item(6, 4, &px, ctm, 0.0, 0.0, 1.0, 0) else { panic!("not a raster") };
        assert_eq!(head, "0 O\n0 R\n0 1 0 0 0 Xy\n%AI5_File:\n%AI5_BeginRaster\n() 1 XG\n/DeviceRGB XN\n[ 1 0 0 1 3 28 ] 6 4 0 Xh\n[ 1 0 0 1 3 28 ] 0 0 6 4 6 4 8 3 0 1 1 0 4 4 0 0\n%%BeginData: 76\nXI\n");
        assert_eq!(body.len(), 6 * 4 * 3);
        assert!(tail.starts_with("%%EndData\nXH\n%AI5_EndRaster\nN\n"));
    }

    #[test]
    fn strings_are_in_brackets_with_the_escapes_illustrator_uses() {
        assert_eq!(ai_string("a (b) \\ c"), "(a \\(b\\) \\\\ c)");
        assert_eq!(ai_string("two\nlines"), "(two lines)");
        assert_eq!(ai_string("two\r\n\nlines"), "(two lines)");
    }

    #[test]
    fn the_date_is_written_the_way_pdf_writes_it() {
        let d = pdf_date_now();
        assert!(regex_like(&d), "{d}");
    }

    fn regex_like(d: &str) -> bool {
        d.len() == 17 && d.starts_with("D:") && d.ends_with('Z') && d[2..16].chars().all(|c| c.is_ascii_digit())
    }
}
