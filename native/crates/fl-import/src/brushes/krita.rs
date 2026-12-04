//! Krita brushes (`src/brushes/import/krita.ts`): a .kpp (one preset: a PNG picture with the settings written inside it as text)
//! and a .bundle (a zip of presets and the brush pictures they use). Read from the files Krita itself writes (its own default brush
//! bundles, which are CC0) and from the options Krita documents, never from Krita's code (that is GPL, and Frameling is MIT). Every
//! inner document is read with the careful reader in xml.rs, every unpacking has a ceiling, and a preset that cannot be read well is
//! left out with its reason, never guessed at.

use super::bytes::Reader;
use super::gimp::{pipe_picks, read_gbr, read_gih_pipe, reader_of};
use super::inflate::unzlib_capped;
use super::tip::{Tip, tip_from_default};
use super::types::{BrushProblem, Format, ImportResult, ImportedBrush, R, plural_s, problem};
use super::xml::{XNode, child, parse_xml};
use super::zip::open_zip;
use super::{Route, clean, js_parse_float, shrunk_tip_note, stamp_json};
use fl_dab::curve::{MAX_CURVE_POINTS as ROUTE_CURVE_POINTS, clean_curve};
use fl_dab::dynamics::MAX_ROUTES;
use fl_dab::js_round;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashMap;

/// No side of a tip picture is longer than this, and none holds more pixels than this.
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 24 * 1024 * 1024;
const MAX_PNG_CHUNKS: usize = 4096;
/// The most one preset's settings may be (the biggest real ones, with a texture inside, are about half a megabyte).
const MAX_PRESET_BYTES: usize = 16 * 1024 * 1024;
const MAX_TIP_BYTES: usize = 32 * 1024 * 1024;
const MAX_CURVE_POINTS: usize = 64;

// ---------------------------------------------------------------- the settings inside a .kpp

/// The `preset` text of a Krita preset PNG (a text chunk, compressed or not). Walks the chunks without checking the picture.
pub fn preset_text_of(png: &[u8]) -> R<String> {
    const SIG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    if png.len() < 20 || png[..8] != SIG {
        return problem("That does not look like a Krita brush preset (it should be a PNG picture with the settings inside).");
    }
    let mut r = Reader::new(png, 8, "Krita brush preset");
    let mut n = 0;
    while n < MAX_PNG_CHUNKS && r.left() >= 12 {
        n += 1;
        let len = r.u32()? as usize;
        let kind = r.tag()?;
        if len + 4 > r.left() {
            return problem("That Krita brush preset ends too soon, so it is probably damaged or only partly downloaded.");
        }
        let body = r.take(len)?;
        r.skip(4)?;
        if kind == "IEND" {
            break;
        }
        if kind != "tEXt" && kind != "zTXt" && kind != "iTXt" {
            continue;
        }
        let Some(z) = body.iter().position(|b| *b == 0) else { continue };
        let key: String = body[..z.min(16)].iter().map(|b| *b as char).collect();
        if key != "preset" {
            continue;
        }
        let text: Vec<u8> = match kind.as_str() {
            "tEXt" => body[z + 1..].to_vec(),
            "zTXt" => unzlib_capped(body.get(z + 2..).unwrap_or(&[]), MAX_PRESET_BYTES, "the brush settings")?,
            _ => {
                // iTXt: compression flag, method, language, translated keyword, then the text.
                let compressed = body.get(z + 1) == Some(&1);
                let mut p = z + 3;
                for _ in 0..2 {
                    let Some(e) = body.get(p..).and_then(|s| s.iter().position(|b| *b == 0)) else {
                        return problem("That Krita brush preset has damaged text in it.");
                    };
                    p += e + 1;
                }
                if compressed { unzlib_capped(&body[p.min(body.len())..], MAX_PRESET_BYTES, "the brush settings")? } else { body[p.min(body.len())..].to_vec() }
            }
        };
        if text.len() > MAX_PRESET_BYTES {
            return problem("The settings in that Krita file are too big to be real.");
        }
        return Ok(String::from_utf8_lossy(&text).to_string());
    }
    problem("That picture has no Krita brush settings in it. A .kpp is a PNG with the brush written inside it; this one is only a picture.")
}

/// The settings of a preset, by name.
struct Settings {
    map: HashMap<String, String>,
    root: XNode,
}

impl Settings {
    fn new(xml: &str) -> R<Settings> {
        let root = parse_xml(xml, "brush settings")?;
        if root.name != "Preset" {
            return problem("That does not look like a Krita brush preset.");
        }
        let mut map = HashMap::new();
        for p in &root.children {
            if p.name == "param"
                && let Some(n) = p.attr("name").filter(|n| !n.is_empty())
            {
                map.insert(n.to_string(), p.text.trim().to_string());
            }
        }
        Ok(Settings { map, root })
    }
    fn str(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(String::as_str)
    }
    fn num(&self, k: &str, fallback: f64) -> f64 {
        let v = js_parse_float(self.map.get(k).map(String::as_str).unwrap_or(""));
        if v.is_finite() { v } else { fallback }
    }
    /// True when it says true, false when it says false, None when it says nothing.
    fn bool(&self, k: &str) -> Option<bool> {
        match self.map.get(k).map(String::as_str) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- the tip pictures

pub type TipLookup<'a> = &'a dyn Fn(&str) -> R<Option<Vec<u8>>>;

/// A PNG tip as pixels (RGBA), after checking its size and that it does not unpack to more than it says.
pub fn decode_tip_png(bytes: &[u8]) -> R<(usize, usize, Vec<u8>)> {
    let damaged = || problem("A tip picture in that file is damaged, so it can not be read.");
    // The chunks, as `readChunks` walks them.
    const SIG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 20 || bytes[..8] != SIG {
        return damaged();
    }
    let mut chunks: Vec<(&[u8], &[u8])> = Vec::new();
    let mut at = 8usize;
    while at + 12 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        if at + 12 + len > bytes.len() {
            return damaged();
        }
        let kind = &bytes[at + 4..at + 8];
        chunks.push((kind, &bytes[at + 8..at + 8 + len]));
        at += 12 + len;
        if kind == b"IEND" {
            break;
        }
    }
    let head = match chunks.first() {
        Some((k, d)) if *k == b"IHDR" && d.len() >= 13 => *d,
        _ => return problem("A tip picture in that file has no header."),
    };
    let w = u32::from_be_bytes(head[0..4].try_into().unwrap());
    let h = u32::from_be_bytes(head[4..8].try_into().unwrap());
    let (depth, ctype) = (head[8] as u64, head[9]);
    if w < 1 || h < 1 || w > MAX_SIDE || h > MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS {
        return problem(format!("A tip picture in that file says it is {w} by {h} pixels, which Frameling will not open."));
    }
    if head[12] == 1 {
        return problem("A tip picture in that file is an interlaced PNG, which Frameling does not read for tips.");
    }
    let channels: u64 = match ctype {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return problem("A tip picture in that file is a kind of PNG Frameling does not read."),
    };
    // The picture data may not unpack to more than the header says it should: checked before the picture is decoded for real.
    let raw = ((w as u64 * channels * depth).div_ceil(8) + 1) * h as u64;
    let joined: Vec<u8> = chunks.iter().filter(|(k, _)| *k == b"IDAT").flat_map(|(_, d)| d.iter().copied()).collect();
    unzlib_capped(&joined, raw as usize + 64, "a tip picture")?;
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let Ok(mut rd) = dec.read_info() else { return damaged() };
    let mut buf = vec![0u8; rd.output_buffer_size().unwrap_or(0)];
    let Ok(info) = rd.next_frame(&mut buf) else { return damaged() };
    let data = &buf[..info.buffer_size()];
    let px: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return damaged(),
    };
    Ok((info.width as usize, info.height as usize, px))
}

struct TipResult {
    tip: Tip,
    changed: Vec<String>,
    colour: bool,
    extra: Vec<String>,
}

fn lum(px: &[u8], i: usize) -> f64 {
    (((px[i] as u32 * 77 + px[i + 1] as u32 * 151 + px[i + 2] as u32 * 28) >> 8) & 0xffff) as f64
}

/// Krita paints an image tip as a mask when it is grey (dark is paint) and with its own colours when it is not.
fn png_tip_of(bytes: &[u8], as_mask: bool) -> R<TipResult> {
    let (w, h, px) = decode_tip_png(bytes)?;
    let grey = px.chunks_exact(4).all(|p| p[0] == p[1] && p[0] == p[2]);
    let mask = grey || as_mask;
    let mut changed = Vec::new();
    let first = if mask {
        let mut read = |x: usize, y: usize, out: &mut [f64; 4]| {
            let i = (y * w + x) * 4;
            *out = [0.0, 0.0, 0.0, ((255.0 - lum(&px, i)) * px[i + 3] as f64) / 255.0];
        };
        tip_from_default(w, h, &mut read, false)
    } else {
        let mut read = |x: usize, y: usize, out: &mut [f64; 4]| {
            let i = (y * w + x) * 4;
            *out = [px[i] as f64, px[i + 1] as f64, px[i + 2] as f64, px[i + 3] as f64];
        };
        tip_from_default(w, h, &mut read, true)
    };
    match first {
        Ok(tip) => {
            if tip.shrunk {
                changed.push(shrunk_tip_note(w, h, tip.stamp.w, tip.stamp.h));
            }
            Ok(TipResult { tip, changed, colour: !mask, extra: vec![] })
        }
        Err(e) => {
            // A white shape on see-through: Krita's dark-is-paint rule leaves nothing, so the see-through is the shape instead.
            let see_through = px.chunks_exact(4).any(|p| p[3] < 255);
            if !mask || !see_through {
                return Err(e);
            }
            let mut alpha = |x: usize, y: usize, out: &mut [f64; 4]| *out = [0.0, 0.0, 0.0, px[(y * w + x) * 4 + 3] as f64];
            let tip = tip_from_default(w, h, &mut alpha, false)?;
            changed.push("Its tip picture is light on see-through, so the see-through is used as the shape (Krita would paint dark parts only).".into());
            if tip.shrunk {
                changed.push(shrunk_tip_note(w, h, tip.stamp.w, tip.stamp.h));
            }
            Ok(TipResult { tip, changed, colour: false, extra: vec![] })
        }
    }
}

fn gbr_tip_of(bytes: &[u8], file_name: &str) -> R<TipResult> {
    let mut changed = Vec::new();
    let mut extra = Vec::new();
    let g = if file_name.to_lowercase().ends_with(".gih") {
        let pipe = read_gih_pipe(bytes, true)?;
        let how = pipe_picks(&pipe.params);
        extra.push(format!(
            "Its tip is a pipe of {}{}, and Krita switches between them {} as you paint. Frameling's brush has one tip, so only the first picture came across.",
            plural_s(pipe.count, "picture"),
            if pipe.found < pipe.count { format!(" (the file holds only {})", pipe.found) } else { String::new() },
            how.unwrap_or("by a rule")
        ));
        pipe.first
    } else {
        read_gbr(&mut Reader::new(bytes, 0, "brush tip"), true)?
    };
    let colour = g.bytes >= 3;
    let mut read = reader_of(&g);
    let tip = tip_from_default(g.w, g.h, &mut read, colour)?;
    if tip.shrunk {
        changed.push(shrunk_tip_note(g.w, g.h, tip.stamp.w, tip.stamp.h));
    }
    Ok(TipResult { tip, changed, colour, extra })
}

// ---------------------------------------------------------------- dynamics

struct Sensor {
    id: String,
    /// Pairs of x, y on the curve, sorted by x. None when it has none (a straight line).
    curve: Option<Vec<[f64; 2]>>,
    length: Option<String>,
}

fn parse_curve(text: &str) -> Option<Vec<[f64; 2]>> {
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for part in text.split(';') {
        if pts.len() >= MAX_CURVE_POINTS {
            break;
        }
        let mut it = part.split(',').map(js_parse_float);
        let (x, y) = (it.next().unwrap_or(f64::NAN), it.next().unwrap_or(f64::NAN));
        if x.is_finite() && y.is_finite() {
            pts.push([x, y]);
        }
    }
    pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    if pts.len() >= 2 { Some(pts) } else { None }
}

fn sensors_of(xml: Option<&str>) -> Vec<Sensor> {
    let Some(xml) = xml.filter(|x| !x.is_empty()) else { return vec![Sensor { id: "pressure".into(), curve: None, length: None }] };
    let Ok(root) = parse_xml(xml, "brush sensor") else { return vec![] };
    let kids: Vec<&XNode> = if root.attr("id") == Some("sensorslist") { root.children.iter().filter(|c| c.name == "ChildSensor").collect() } else { vec![&root] };
    kids.into_iter()
        .take(8)
        .map(|n| Sensor { id: n.attr("id").unwrap_or("").to_string(), curve: parse_curve(&child(n, "curve").map(|c| c.text.as_str()).unwrap_or("")), length: n.attr("length").map(str::to_string) })
        .collect()
}

fn at(pts: &[[f64; 2]], x: f64) -> f64 {
    if x <= pts[0][0] {
        return pts[0][1];
    }
    for i in 1..pts.len() {
        if x <= pts[i][0] {
            let ([x0, y0], [x1, y1]) = (pts[i - 1], pts[i]);
            return if x1 == x0 { y1 } else { y0 + ((y1 - y0) * (x - x0)) / (x1 - x0) };
        }
    }
    pts[pts.len() - 1][1]
}

pub struct RouteOf {
    pub amount: f64,
    pub invert: bool,
    pub curve: Option<Vec<[f64; 2]>>,
    pub points: usize,
    pub height: f64,
}

/// A Krita sensor curve (what the pen does to the setting: input on x, the setting's share on y) as a Frameling route.
pub fn route_of(raw: &[[f64; 2]]) -> RouteOf {
    let clamp = |v: f64| v.clamp(0.0, 1.0);
    let mut pts: Vec<[f64; 2]> = raw.iter().map(|q| [clamp(q[0]), clamp(q[1])]).collect();
    pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    // Krita's line may start after 0 or stop before 1: the first and last heights hold out to the ends.
    if pts[0][0] > 0.0 {
        pts.insert(0, [0.0, pts[0][1]]);
    }
    if pts[pts.len() - 1][0] < 1.0 {
        let y = pts[pts.len() - 1][1];
        pts.push([1.0, y]);
    }
    let y0 = pts[0][1];
    let y1 = pts[pts.len() - 1][1];
    let lo = pts.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
    let hi = pts.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    // A line that sits at nothing is not trusted as "paint nothing"; one that sits level elsewhere still scales the setting.
    if hi < 0.001 {
        return RouteOf { amount: 0.0, invert: false, curve: None, points: 0, height: 1.0 };
    }
    if hi - lo < 0.01 {
        return RouteOf { amount: 0.0, invert: false, curve: None, points: 0, height: hi };
    }
    let invert = y1 < y0;
    let flat: Vec<[f64; 2]> = pts.iter().map(|[x, y]| [*x, if invert { (hi - y) / (hi - lo) } else { (y - lo) / (hi - lo) }]).collect();
    // Points that all sit on the diagonal are a straight line however many there are.
    let curve = if flat.iter().all(|[x, y]| (y - x).abs() < 0.002) { None } else { clean_curve(Some(&json!(flat))).map(|c| c.points) };
    RouteOf { amount: (1.0 - lo / hi).clamp(0.0, 1.0), invert, curve, points: raw.len(), height: hi }
}

/// What each Krita sensor is called in words, and which Frameling input it is nearest.
fn sensor_info(id: &str) -> Option<(Option<&'static str>, &'static str, Option<&'static str>)> {
    Some(match id {
        "pressure" => (Some("pressure"), "pen pressure", None),
        "xtilt" => (Some("tilt"), "pen tilt left and right", Some("tilt left and right came as how far the pen leans in any direction")),
        "ytilt" => (Some("tilt"), "pen tilt up and down", Some("tilt up and down came as how far the pen leans in any direction")),
        "declination" => (Some("tilt"), "how far the pen leans", None),
        "ascension" => (None, "the direction the pen leans", None),
        "speed" => (Some("speed"), "drawing speed", None),
        "drawingangle" => (Some("direction"), "the direction you draw", None),
        "rotation" => (Some("twist"), "pen twist", None),
        "fuzzy" | "fuzzystroke" => (Some("random"), "chance", None),
        "fade" => (Some("fade"), "distance along the stroke", None),
        "distance" => (None, "distance along the stroke", None),
        "time" => (None, "time", None),
        "perspective" => (None, "perspective", None),
        "tangentialpressure" => (None, "the pen's barrel pressure", None),
        _ => return None,
    })
}

/// What an option is, in words, for the notes.
struct Opt {
    key: &'static str,
    label: &'static str,
    to: Option<&'static str>,
    enable: &'static [&'static str],
}
const OPTIONS: [Opt; 16] = [
    Opt { key: "Size", label: "Size", to: Some("size"), enable: &["PressureSize"] },
    Opt { key: "Opacity", label: "Opacity", to: Some("flow"), enable: &["PressureOpacity", "OpacityUseCurve"] },
    Opt { key: "Flow", label: "Flow", to: Some("flow"), enable: &["PressureFlow", "FlowUseCurve"] },
    Opt { key: "Rotation", label: "Rotation", to: Some("angle"), enable: &["PressureRotation"] },
    Opt { key: "Scatter", label: "Scatter", to: None, enable: &["PressureScatter"] },
    Opt { key: "Softness", label: "Softness", to: None, enable: &["PressureSoftness"] },
    Opt { key: "Sharpness", label: "Sharpness", to: None, enable: &["PressureSharpness"] },
    Opt { key: "Ratio", label: "Roundness", to: None, enable: &["PressureRatio"] },
    Opt { key: "Spacing", label: "Spacing", to: None, enable: &["PressureSpacing"] },
    Opt { key: "Mirror", label: "Flip", to: None, enable: &["PressureMirror"] },
    Opt { key: "Darken", label: "Darken", to: None, enable: &["PressureDarken"] },
    Opt { key: "Mix", label: "Colour mixing", to: None, enable: &["PressureMix"] },
    Opt { key: "Rate", label: "Airbrush rate", to: None, enable: &["PressureRate"] },
    Opt { key: "h", label: "Hue", to: None, enable: &["Pressureh"] },
    Opt { key: "s", label: "Saturation", to: None, enable: &["Pressures"] },
    Opt { key: "v", label: "Value (lightness)", to: None, enable: &["Pressurev"] },
];

// ---------------------------------------------------------------- one preset

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SkipKind {
    Engine,
    Tip,
    Broken,
}

/// A preset that is not brought in, with the plain reason.
#[derive(Clone, Debug)]
pub struct Skip {
    pub why: String,
    pub kind: SkipKind,
    /// For an engine skip: the engine's name in words, or None for "own".
    pub engine: Option<String>,
}

/// Why a preset did not come in: left out on purpose (`Skip`), or the file could not be read (`BrushProblem`).
#[derive(Debug)]
pub enum Why {
    Skip(Skip),
    Problem(BrushProblem),
}
impl From<BrushProblem> for Why {
    fn from(p: BrushProblem) -> Why {
        Why::Problem(p)
    }
}

fn skip(why: impl Into<String>, kind: SkipKind) -> Why {
    Why::Skip(Skip { why: why.into(), kind, engine: None })
}

fn engine_name(e: &str) -> Option<&'static str> {
    Some(match e {
        "paintbrush" => "Pixel brush",
        "colorsmudge" => "Smudge",
        "sketchbrush" => "Sketch",
        "spraybrush" => "Spray",
        "hairybrush" => "Bristle",
        "gridbrush" => "Grid",
        "experimentbrush" => "Shape",
        "duplicate" => "Clone",
        "deformbrush" => "Deform",
        "curvebrush" => "Curve",
        "hatchingbrush" => "Hatching",
        "roundmarker" => "Round marker",
        "tangentnormal" => "Tangent normal",
        "filter" => "Filter",
        "particlebrush" => "Particle",
        "mypaintbrush" => "MyPaint",
        _ => return None,
    })
}

/// `name.replace(/^[A-Za-z]\)\s*[_ ]*/, '').replace(/_/g, ' ').replace(/\s+/g, ' ').trim()`
fn tidy_name(name: &str) -> String {
    let mut s = name;
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b')' {
        s = s[2..].trim_start_matches(|c: char| c.is_whitespace());
        s = s.trim_start_matches(['_', ' ']);
    }
    let s = s.replace('_', " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn attr_f(n: &XNode, k: &str, default: &str) -> f64 {
    js_parse_float(n.attr(k).unwrap_or(default))
}

/// One preset's settings as a brush, or a `Skip` saying why not.
pub fn brush_from_preset(xml: &str, tips: Option<TipLookup>, fallback_name: &str) -> Result<ImportedBrush, Why> {
    let s = Settings::new(xml)?;
    let engine: String = match s.root.attr("paintopid").filter(|e| !e.is_empty()).or(s.str("paintop").filter(|e| !e.is_empty())) {
        Some(e) => e.chars().take(40).collect(),
        None => String::new(),
    };
    let tidy = tidy_name(s.root.attr("name").unwrap_or(""));
    let name = if tidy.is_empty() { fallback_name.to_string() } else { tidy };
    if engine != "paintbrush" && engine != "colorsmudge" {
        let label = engine_name(&engine);
        return Err(Why::Skip(Skip {
            why: format!("{name} uses Krita's {} brush engine, which Frameling has no equivalent of.", match label { Some(l) => format!("\"{l}\""), None => "own".to_string() }),
            kind: SkipKind::Engine,
            engine: label.map(str::to_string),
        }));
    }
    let Some(def) = s.str("brush_definition").filter(|d| !d.is_empty()) else { return Err(skip(format!("{name} has no brush tip in it."), SkipKind::Broken)) };
    let brush = parse_xml(def, "brush tip")?;
    if brush.name != "Brush" {
        return Err(skip(format!("{name} has a brush tip Frameling can not read."), SkipKind::Broken));
    }
    let mut dropped: Vec<String> = Vec::new();
    let mut changed: Vec<String> = Vec::new();
    let mut raw: Map<String, Value> = Map::new();
    raw.insert("aliased".into(), json!(false));
    let kind = brush.attr("type").map(str::to_string);
    let spacing_raw = attr_f(&brush, "spacing", "");
    let spacing = if spacing_raw.is_finite() { spacing_raw } else { 0.1 };
    raw.insert("spacing".into(), json!(spacing));
    let angle = attr_f(&brush, "angle", "0");
    raw.insert("angle".into(), json!(if angle.is_finite() { ((angle * 180.0) / std::f64::consts::PI) % 360.0 } else { 0.0 }));
    let size_px;
    let mut raw_tip = "round";

    match kind.as_deref() {
        Some("auto_brush") => {
            let Some(mg) = child(&brush, "MaskGenerator") else { return Err(skip(format!("{name} has a generated tip with no shape in it."), SkipKind::Broken)) };
            let diameter = attr_f(mg, "diameter", "");
            size_px = if diameter.is_finite() { diameter } else { 20.0 };
            raw_tip = if mg.attr("type") == Some("rect") { "square" } else { "round" };
            raw.insert("tip".into(), json!(raw_tip));
            let ratio = attr_f(mg, "ratio", "1");
            raw.insert("roundness".into(), json!(if ratio.is_finite() { ratio } else { 1.0 }));
            let h = attr_f(mg, "hfade", "1");
            let v = attr_f(mg, "vfade", "1");
            let id = mg.attr("id");
            if id == Some("gauss") || id == Some("soft") {
                let hardness = if id == Some("gauss") { 0.2 } else { 0.25 };
                raw.insert("hardness".into(), json!(hardness));
                changed.push(format!("Its {} soft edge came as a soft edge of hardness {}%: the exact falloff curve is not kept.", if id == Some("gauss") { "gaussian" } else { "curved" }, js_round(hardness * 100.0) as i64));
            } else {
                let hardness = (((if h.is_finite() { h } else { 1.0 }) + (if v.is_finite() { v } else { 1.0 })) / 2.0).clamp(0.0, 1.0);
                raw.insert("hardness".into(), json!(hardness));
                // A hard edge with the anti-aliasing switched off is all-or-nothing pixels.
                raw.insert("aliased".into(), json!(mg.attr("antialiasEdges") == Some("0") && hardness >= 0.999));
            }
            let spikes = js_round(js_parse_float(mg.attr("spikes").unwrap_or("2")));
            if spikes.is_finite() && spikes > 2.0 {
                dropped.push(format!("Its {} spikes. It came as a plain {}.", spikes as i64, if raw_tip == "round" { "circle" } else { "square" }));
            }
            let density = attr_f(&brush, "density", "1");
            if density.is_finite() && density < 0.99 {
                dropped.push(format!("Its density of {}% (Krita lays down only that share of the tip's pixels, at random). The tip is solid.", js_round(density * 100.0) as i64));
            }
            let randomness = attr_f(&brush, "randomness", "0");
            if randomness.is_finite() && randomness > 0.01 {
                dropped.push(format!("Its randomness of {}%.", js_round(randomness * 100.0) as i64));
            }
        }
        Some(k @ ("png_brush" | "gbr_brush")) => {
            let file: String = brush.attr("filename").unwrap_or("").chars().take(200).collect();
            let picture = match (tips, file.is_empty()) {
                (Some(t), false) => t(&file)?,
                _ => None,
            };
            let Some(picture) = picture else {
                return Err(skip(
                    format!("{name} paints with the picture \"{}\" from Krita's own brush folder, and the picture is not in this file. A bundle made in Krita's Manage Resources window carries its pictures.", file.chars().take(60).collect::<String>()),
                    SkipKind::Tip,
                ));
            };
            let r = if k == "png_brush" { png_tip_of(&picture, brush.attr("ColorAsMask") == Some("1")) } else { gbr_tip_of(&picture, &file) };
            let r = match r {
                Ok(r) => r,
                Err(e) => return Err(skip(format!("{name}: {}", e.0), SkipKind::Broken)),
            };
            let scale = attr_f(&brush, "scale", "1");
            raw.insert("tip".into(), json!("picture"));
            raw.insert("picture".into(), stamp_json(&r.tip.stamp));
            size_px = r.tip.size * (if scale.is_finite() && scale > 0.0 { scale } else { 1.0 });
            changed.extend(r.changed);
            dropped.extend(r.extra);
            let _ = r.colour;
            if ["BrightnessAdjustment", "ContrastAdjustment"].iter().any(|k| attr_f(&brush, k, "0").abs() > 0.5) {
                dropped.push("Its tip brightness and contrast adjustment: the picture came as it is.".into());
            }
        }
        Some("svg_brush") => return Err(skip(format!("{name} paints with a drawing (an SVG) as its tip, which Frameling can not draw as a tip yet."), SkipKind::Tip)),
        other => return Err(skip(format!("{name} has a kind of tip ({}) Frameling does not read.", other.unwrap_or("unknown").chars().take(20).collect::<String>()), SkipKind::Broken)),
    }
    let mut size = size_px;
    if size_px > 300.0 {
        changed.push(format!("It was wider than a pixel brush can be ({} pixels), so it came at the widest, 300.", js_round(size_px) as i64));
    }
    if brush.attr("useAutoSpacing") == Some("1") {
        changed.push(format!("Its spacing is automatic in Krita (it follows the size); it came as {}%, the spacing it was saved with.", js_round(spacing * 100.0) as i64));
    }

    // Flow and opacity as set; Krita's dynamics are applied on top of these.
    let mut flow = s.num("FlowValue", 1.0).clamp(0.05, 1.0);
    let mut opacity = s.num("OpacityValue", 1.0).clamp(0.05, 1.0);
    let mut fade_length: Option<f64> = None;
    let mut scatter: Option<f64> = None;
    let mut follow = false;

    // Dynamics: one route per sensor that Frameling has an input for.
    let mut routes: Vec<Route> = Vec::new();
    for o in &OPTIONS {
        if !o.enable.iter().any(|k| s.bool(k) == Some(true)) {
            continue;
        }
        let sensors = sensors_of(s.str(&format!("{}Sensor", o.key)));
        let use_curve = s.bool(&format!("{}UseCurve", o.key)) != Some(false);
        // Krita saves a strength beside the size curve (`SizeValue`). Every real preset we hold has it at 1, so how it combines with
        // the curve is not known and it is not applied; a preset that sets it says so rather than guessing.
        if o.key == "Size" {
            let strength = s.num("SizeValue", 1.0);
            if (strength - 1.0).abs() > 0.01 {
                dropped.push(format!("Its size strength ({}%). Frameling has not seen how Krita combines it with the size curve, so the brush came at the size it was saved with.", js_round(strength * 100.0) as i64));
            }
        }
        if o.key == "Scatter" {
            let amount = s.num("ScatterValue", 0.0);
            scatter = Some(amount.clamp(0.0, 2.0));
            let what = sensors.iter().filter_map(|x| sensor_info(&x.id).map(|i| i.1)).next();
            if let Some(what) = what
                && sensors.iter().any(|x| x.curve.as_ref().is_some_and(|c| (at(c, 0.0) - at(c, 1.0)).abs() > 0.05))
            {
                dropped.push(format!("Its scatter changing with {what}. The scatter is the same all the way."));
            }
            continue;
        }
        let Some(to) = o.to else {
            dropped.push(format!("Its {} dynamics: Frameling has no such setting to drive.", o.label.to_lowercase()));
            continue;
        };
        for sn in &sensors {
            let Some((from, what, note)) = sensor_info(&sn.id) else {
                dropped.push(format!("Its {} control by \"{}\": Frameling has no such input.", o.label.to_lowercase(), sn.id.chars().take(20).collect::<String>()));
                continue;
            };
            if to == "angle" && sn.id == "drawingangle" {
                follow = true;
                continue;
            }
            let Some(from) = from else {
                dropped.push(format!("Its {} control by {what}: Frameling has no such input.", o.label.to_lowercase()));
                continue;
            };
            let shaped = match (&sn.curve, use_curve) {
                (Some(c), true) => route_of(c),
                _ => RouteOf { amount: 1.0, invert: false, curve: None, points: 0, height: 1.0 },
            };
            if shaped.points > ROUTE_CURVE_POINTS {
                changed.push(format!("Its {} curve for {what} had {} points; it came as the nearest {ROUTE_CURVE_POINTS}.", o.label.to_lowercase(), shaped.points));
            }
            if let Some(note) = note {
                changed.push(format!("Its {} control by {note}.", o.label.to_lowercase()));
            }
            let dupe = routes.iter().any(|r| r.from == from && r.to == to);
            // The route only carries the shape of the curve. Its height (a curve that tops out at half) scales the base setting, as
            // Krita multiplies the setting by what the curve says. Sensors on one option multiply there too, so each one scales it.
            if !dupe && shaped.height < 0.999 && (o.key == "Size" || o.key == "Flow" || o.key == "Opacity") {
                match o.key {
                    "Size" => size *= shaped.height,
                    "Flow" => flow = (flow * shaped.height).max(0.05),
                    _ => opacity = (opacity * shaped.height).max(0.05),
                }
                let pct = js_round(shaped.height * 100.0) as i64;
                let what_s = if o.key == "Size" { "size".to_string() } else { o.label.to_lowercase() };
                changed.push(format!("Its {what_s} curve for {what} tops out at {pct}%, so the brush's {what_s} was set to {pct}% of what it was saved with. Raise the {what_s} to bring the full one back."));
            }
            if shaped.amount == 0.0 {
                continue;
            }
            if dupe {
                continue;
            }
            routes.push(Route { from, to, amount: shaped.amount, invert: shaped.invert, curve: shaped.curve, power: 1.0 });
            if o.key == "Opacity" {
                changed.push("Its opacity dynamics came as flow dynamics (the paint thins per dab instead of per stroke).".into());
            }
            if from == "fade" {
                let length = js_parse_float(sn.length.as_deref().unwrap_or("1000"));
                let px = (if length.is_finite() { length } else { 1000.0 }) * spacing * size_px;
                fade_length = Some(js_round(px));
            }
        }
    }
    routes.truncate(MAX_ROUTES);

    if s.bool("Texture/Pattern/Enabled") == Some(true) {
        let strength = s.num("Texture/Pattern/Strength", s.num("Texture/Strength/Value", 1.0));
        let scale = js_round(s.num("Texture/Pattern/Scale", 1.0)).clamp(1.0, 8.0);
        raw.insert("grain".into(), json!({ "depth": strength.clamp(0.0, 1.0), "scale": scale, "moving": s.bool("Texture/Pattern/isRandomOffsetX") == Some(true) }));
        let full = s.str("Texture/Pattern/Name").unwrap_or("");
        let tn: String = full.rsplit(['/', '\\']).next().unwrap_or("").chars().take(40).collect();
        changed.push(format!("Its texture{} came as your sheet's paper at the same strength. Texture pictures are not kept.", if tn.is_empty() { String::new() } else { format!(" \"{tn}\"") }));
    }
    if s.bool("MaskingBrush/Enabled") == Some(true) {
        dropped.push("Its masking brush (a second tip the first is painted through).".into());
    }
    if s.bool("EraserMode") == Some(true) {
        dropped.push("It is an eraser in Krita. Frameling's brushes paint; the Eraser tool does the erasing.".into());
    }
    if let Some(op) = s.str("CompositeOp").filter(|o| *o != "normal") {
        dropped.push(format!("Its blend mode ({}).", op.chars().take(24).collect::<String>()));
    }
    if s.bool("AirbrushOption/isAirbrushing") == Some(true) || s.bool("PaintOpSettings/isAirbrushing") == Some(true) {
        dropped.push("Its airbrush mode (the paint keeps building while you hold still).".into());
    }
    if engine == "colorsmudge" {
        dropped.push("Its smudging: Krita carries colour along as it goes; Frameling has the tip and the spacing, and its own wet setting is left as it was.".into());
    }
    let _ = raw_tip;
    raw.insert("size".into(), json!(size));
    raw.insert("flow".into(), json!(flow));
    raw.insert("opacity".into(), json!(opacity));
    if let Some(sc) = scatter {
        raw.insert("scatter".into(), json!(sc));
    }
    if follow {
        raw.insert("follow".into(), json!(true));
    }
    if let Some(f) = fade_length {
        raw.insert("fadeLength".into(), json!(f));
    }
    raw.insert("dynamics".into(), Value::Array(routes.iter().map(Route::json).collect()));
    Ok(ImportedBrush { name: name.chars().take(80).collect(), dab: clean(Value::Object(raw)), dropped, changed })
}

// ---------------------------------------------------------------- the files

const GENERAL_ERROR: &str = "Frameling could not read that Krita file. It may be damaged.";

pub fn read_kpp_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    let xml = preset_text_of(bytes)?;
    match brush_from_preset(&xml, None, file_name) {
        Ok(brush) => Ok(ImportResult::Ok { format: Format::Kpp, set_name: brush.name.clone(), brushes: vec![brush], notes: vec![] }),
        Err(Why::Skip(s)) => Ok(ImportResult::Err { format: Some(Format::Kpp), error: s.why }),
        Err(Why::Problem(p)) => Err(p),
    }
}

fn base_name(p: &str) -> &str {
    &p[p.rfind('/').map(|i| i + 1).unwrap_or(0)..]
}

fn far_more(e: &BrushProblem) -> bool {
    e.0.contains("far more than")
}

pub fn read_bundle_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    let zip = open_zip(bytes, "Krita bundle")?;
    let presets: Vec<_> = zip
        .items
        .iter()
        .filter(|i| {
            let n = i.name.to_lowercase();
            n.strip_prefix("paintoppresets/").is_some_and(|r| !r.contains('/') && r.ends_with(".kpp") && r.len() > 4)
        })
        .take(4000)
        .collect();
    if presets.is_empty() {
        return Ok(ImportResult::Err { format: Some(Format::Bundle), error: "That Krita bundle has no brush presets in it (it may hold only patterns, palettes or other things).".into() });
    }
    let mut tip_items: HashMap<String, &super::zip::ZipItem> = HashMap::new();
    for i in &zip.items {
        let n = i.name.to_lowercase();
        if n.strip_prefix("brushes/").is_some_and(|r| !r.contains('/') && !r.is_empty()) {
            tip_items.insert(base_name(&i.name).to_lowercase(), i);
        }
    }
    let tip_cache: RefCell<HashMap<String, Option<Vec<u8>>>> = RefCell::new(HashMap::new());
    let tips = |name: &str| -> R<Option<Vec<u8>>> {
        let key = base_name(name).to_lowercase();
        if let Some(have) = tip_cache.borrow().get(&key) {
            return Ok(have.clone());
        }
        let mut out = None;
        if let Some(it) = tip_items.get(&key) {
            match zip.read(it, MAX_TIP_BYTES) {
                Ok(b) => out = Some(b),
                Err(e) if far_more(&e) => return Err(e),
                Err(_) => {}
            }
        }
        tip_cache.borrow_mut().insert(key, out.clone());
        Ok(out)
    };
    let mut brushes: Vec<ImportedBrush> = Vec::new();
    let mut engines: Vec<(String, usize)> = Vec::new();
    let (mut no_tip, mut broken) = (0usize, 0usize);
    let mut first_reason = String::new();
    for it in presets {
        if brushes.len() >= 1000 {
            break;
        }
        let one = (|| -> Result<ImportedBrush, Why> {
            let png = zip.read(it, MAX_PRESET_BYTES)?;
            let fallback = base_name(&it.name);
            let fallback = if fallback.to_lowercase().ends_with(".kpp") { &fallback[..fallback.len() - 4] } else { fallback };
            brush_from_preset(&preset_text_of(&png)?, Some(&tips), fallback)
        })();
        match one {
            Ok(b) => brushes.push(b),
            Err(Why::Skip(s)) => {
                if first_reason.is_empty() {
                    first_reason = s.why.clone();
                }
                match s.kind {
                    SkipKind::Engine => {
                        let k = s.engine.unwrap_or_else(|| "other".to_string());
                        match engines.iter_mut().find(|(n, _)| *n == k) {
                            Some(e) => e.1 += 1,
                            None => engines.push((k, 1)),
                        }
                    }
                    SkipKind::Tip => no_tip += 1,
                    SkipKind::Broken => broken += 1,
                }
            }
            Err(Why::Problem(e)) => {
                // A ceiling (too much unpacked) ends the whole file: it says so.
                if far_more(&e) {
                    return Err(e);
                }
                if first_reason.is_empty() {
                    first_reason = e.0;
                }
                broken += 1;
            }
        }
    }
    let mut notes = Vec::new();
    let engine_total: usize = engines.iter().map(|e| e.1).sum();
    if engine_total > 0 {
        notes.push(format!(
            "{} use{} another Krita brush engine ({}), which Frameling has no equivalent of, so {} left out.",
            plural_s(engine_total, "preset"),
            if engine_total == 1 { "s" } else { "" },
            engines.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join(", "),
            if engine_total == 1 { "it was" } else { "they were" }
        ));
    }
    if no_tip > 0 {
        notes.push(format!(
            "{} paint{} with a tip picture (an SVG drawing, or a file that is not in the bundle) Frameling can not use, so {} left out.",
            plural_s(no_tip, "preset"),
            if no_tip == 1 { "s" } else { "" },
            if no_tip == 1 { "it was" } else { "they were" }
        ));
    }
    if broken > 0 {
        notes.push(format!("{} could not be read (damaged or not understood), so {} left out.", plural_s(broken, "preset"), if broken == 1 { "it was" } else { "they were" }));
    }
    if brushes.is_empty() {
        return Ok(ImportResult::Err { format: Some(Format::Bundle), error: if first_reason.is_empty() { GENERAL_ERROR.to_string() } else { first_reason } });
    }
    let set = tidy_name(file_name);
    Ok(ImportResult::Ok { format: Format::Bundle, set_name: if set.is_empty() { "Krita bundle".into() } else { set }, brushes, notes })
}
