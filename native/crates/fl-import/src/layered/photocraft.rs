//! A Photocraft file, .pcraft or .photocraft (`src/import/layered/photocraft.ts`): a zip with a manifest.json that lists the layers, a
//! flattened preview, and the pixels in content-addressed tiles (tiles/<hash>.zst, zstandard). Every layer comes across as a picture layer,
//! with its name, order, opacity, blend mode, visibility, clipping and lock; what has no equivalent here is named, never dropped quietly.
//! The file is somebody else's, so it is read as untrusted: sizes are capped before anything is unpacked, names that point outside the
//! archive are refused, and nothing in it is ever run.

use super::model::*;
use super::zstd_safe::unzstd;
use crate::common::{Problem, Res};
use crate::picture::decode_picture;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PNG_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TILE_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TILE_SIDE: usize = 1024;
const MAX_ENTRIES: usize = 100_000;
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_TILES: usize = 60_000;
const MAX_LAYERS: usize = 2_000;
const MAX_DEPTH: usize = 24;
/// Pixels held for all the layers at once (each as RGBA), so a file of many full-size layers can't fill the memory.
const MAX_TOTAL_PIXELS: f64 = 400_000_000.0;

fn rx(c: &'static OnceLock<Regex>, p: &str) -> &'static Regex {
    c.get_or_init(|| Regex::new(p).unwrap())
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
fn int(v: Option<&Value>) -> Option<i64> {
    let n = v.and_then(Value::as_f64)?;
    (n.is_finite() && n.fract() == 0.0 && n.abs() < 9e15).then_some(n as i64)
}

/// What sort of file it is, by what is inside: a zip with a manifest.json or tiles, and no OpenRaster stack.
pub fn looks_like_photocraft(names: &[String]) -> bool {
    static T: OnceLock<Regex> = OnceLock::new();
    !names.iter().any(|n| n == "stack.xml") && !names.iter().any(|n| n == "maindoc.xml") && (names.iter().any(|n| n == "manifest.json") || names.iter().any(|n| rx(&T, r"^tiles/.+\.zst$").is_match(n)))
}

pub fn is_photocraft_name(path: &str) -> bool {
    let l = path.to_lowercase();
    l.ends_with(".pcraft") || l.ends_with(".photocraft")
}

/// A blend mode by its name, however the file spells it ("ColorDodge", "color-dodge", "Color Dodge"); None when there is no such mode here.
pub fn photocraft_blend(name: &str) -> Option<&'static str> {
    let k: String = name.to_lowercase().chars().filter(|c| c.is_ascii_lowercase()).collect();
    Some(match k.as_str() {
        "normal" | "passthrough" => "normal",
        "multiply" => "multiply",
        "screen" => "screen",
        "overlay" => "overlay",
        "darken" => "darken",
        "lighten" => "lighten",
        "colordodge" => "color-dodge",
        "colorburn" => "color-burn",
        "hardlight" => "hard-light",
        "softlight" => "soft-light",
        "difference" => "difference",
        "exclusion" => "exclusion",
        "hue" => "hue",
        "saturation" => "saturation",
        "color" => "color",
        "luminosity" => "luminosity",
        "lineardodge" | "add" => "linear-dodge",
        "subtract" => "subtract",
        "divide" => "divide",
        _ => return None,
    })
}

struct Entries {
    manifest: Vec<u8>,
    preview: Option<Vec<u8>>,
    tiles: HashMap<String, Vec<u8>>,
}

/// Unpacks only what is needed, after checking every name and size the zip's directory declares.
fn unpack(bytes: &[u8]) -> Res<Entries> {
    static TILE: OnceLock<Regex> = OnceLock::new();
    static DRIVE: OnceLock<Regex> = OnceLock::new();
    let cant = || Problem::new("Frameling couldn't open that file as a Photocraft zip. It may be damaged or locked with a password.");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| cant())?;
    let (mut count, mut total) = (0usize, 0u64);
    let mut bad: Option<String> = None;
    let mut want: Vec<(usize, String)> = Vec::new();
    for i in 0..z.len() {
        let (n, size) = {
            let f = z.by_index_raw(i).map_err(|_| cant())?;
            (f.name().map_err(|_| cant())?.into_owned(), f.size())
        };
        count += 1;
        if count > MAX_ENTRIES {
            bad.get_or_insert_with(|| format!("it holds more than {} files", "100,000"));
            continue;
        }
        if n.starts_with('/') || n.contains('\\') || n.split('/').any(|s| s == "..") || rx(&DRIVE, r"(?i)^[a-z]:").is_match(&n) || n.contains('\0') {
            let shown: String = n.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).take(60).collect();
            bad.get_or_insert_with(|| format!("it has a file named \"{shown}\", which points outside the file"));
            continue;
        }
        let tile = rx(&TILE, r"(?i)^tiles/([0-9a-f]{64})\.zst$").is_match(&n);
        let cap = if n == "manifest.json" { MAX_MANIFEST_BYTES } else if n == "composite/preview.png" { MAX_PNG_BYTES } else if tile { MAX_TILE_FILE_BYTES } else { 0 };
        if cap == 0 {
            continue;
        }
        if size > cap {
            bad.get_or_insert_with(|| format!("\"{}\" is far bigger than it should be", n.chars().take(40).collect::<String>()));
            continue;
        }
        total += size;
        if total > MAX_TOTAL_BYTES {
            bad.get_or_insert_with(|| "it would unpack to more than a gigabyte".to_string());
            continue;
        }
        want.push((i, n));
    }
    if let Some(b) = bad {
        return Err(Problem::new(format!("That Photocraft file can't be trusted, so nothing was read: {b}.")));
    }
    let mut all: HashMap<String, Vec<u8>> = HashMap::new();
    for (i, n) in want {
        let mut f = z.by_index(i).map_err(|_| cant())?;
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|_| cant())?;
        all.insert(n, data);
    }
    let mut tiles = HashMap::new();
    for (n, data) in &all {
        if let Some(c) = rx(&TILE, r"(?i)^tiles/([0-9a-f]{64})\.zst$").captures(n) {
            tiles.insert(c[1].to_lowercase(), data.clone());
        }
    }
    let Some(manifest) = all.remove("manifest.json") else { return Err(Problem::new("That zip has no manifest.json, so it is not a Photocraft file.")) };
    Ok(Entries { manifest, preview: all.remove("composite/preview.png"), tiles })
}

/// The words for a layer kind Frameling can't draw.
fn kind_words(kind: &str) -> String {
    match kind.to_lowercase().as_str() {
        "text" | "type" => "text layers".into(),
        "shape" | "vector" => "shape layers".into(),
        "adjustment" => "adjustment layers (levels, curves and the like)".into(),
        "fill" => "fill layers".into(),
        "smart_object" | "smartobject" => "smart objects".into(),
        "video" => "video layers".into(),
        "artboard" => "artboards".into(),
        _ if !kind.is_empty() => format!("layers of a kind called \"{}\"", kind.chars().take(30).collect::<String>()),
        _ => "layers with no picture data".into(),
    }
}

struct Surface {
    mode: String,
    sample: String,
    alpha: bool,
    fill: [u8; 4],
    tiles: Vec<(i64, i64, String)>,
    tile_side: Option<usize>,
}

fn read_surface(s: Option<&Value>) -> Result<Surface, String> {
    static HASH: OnceLock<Regex> = OnceLock::new();
    static H8: OnceLock<Regex> = OnceLock::new();
    static H6: OnceLock<Regex> = OnceLock::new();
    let Some(s) = obj(s) else { return Err("it has no picture data".into()) };
    let empty = Obj::new();
    let f = obj(s.get("format")).unwrap_or(&empty);
    let mode = str_of(f.get("mode"), "Rgb");
    let sample = str_of(f.get("sample"), "U8");
    let alpha = match f.get("alpha") {
        None => true,
        Some(v) => v == &Value::Bool(true),
    };
    let Some(list) = s.get("tiles").and_then(Value::as_array) else { return Err("its tile list is missing".into()) };
    let mut tiles = Vec::new();
    for t in list {
        let Some(t) = t.as_object() else { return Err("its tile list is damaged".into()) };
        let (tx, ty) = (int(t.get("tx")), int(t.get("ty")));
        let hash = t.get("hash").and_then(Value::as_str);
        match (tx, ty, hash) {
            (Some(tx), Some(ty), Some(h)) if tx.abs() <= 100_000 && ty.abs() <= 100_000 && rx(&HASH, r"(?i)^[0-9a-f]{64}$").is_match(h) => tiles.push((tx, ty, h.to_lowercase())),
            _ => return Err("its tile list is damaged".into()),
        }
    }
    // The colour of the places with no tile: RGBA as hex ("00000000" is clear).
    let mut fill = [0u8, 0, 0, 0];
    let d = str_of(s.get("default"), "");
    let d = d.strip_prefix('#').unwrap_or(&d);
    let pair = |i: usize| u8::from_str_radix(&d[i..i + 2], 16).unwrap();
    if rx(&H8, r"(?i)^[0-9a-f]{8}$").is_match(d) {
        fill = [pair(0), pair(2), pair(4), pair(6)];
    } else if rx(&H6, r"(?i)^[0-9a-f]{6}$").is_match(d) {
        fill = [pair(0), pair(2), pair(4), 255];
    }
    let side = int(s.get("tile_size")).filter(|v| *v != 0).or(int(s.get("tile_side")));
    let tile_side = side.filter(|s| *s >= 8 && *s as usize <= MAX_TILE_SIDE).map(|s| s as usize);
    Ok(Surface { mode, sample, alpha, fill, tiles, tile_side })
}

struct Budget {
    pixels: f64,
    tiles: usize,
}

struct Placed {
    x: i64,
    y: i64,
    w: usize,
    h: usize,
    pixels: Vec<u8>,
}

fn tile_problem(e: super::zstd_safe::ZstdProblem) -> String {
    format!("a tile can't be read ({})", e.0)
}

/// One raster layer's tiles, laid out as pixels over the part of the canvas they cover. Gives a reason (a sentence part) when they can't be.
fn layer_pixels(surface: &Surface, width: usize, height: usize, entries: &Entries, budget: &mut Budget) -> Result<Placed, String> {
    if surface.mode != "Rgb" && surface.mode != "Gray" {
        return Err(format!("it is in {} colour, and only RGB and grey are read", surface.mode));
    }
    if surface.sample != "U8" {
        let what = match surface.sample.as_str() {
            "U16" => "16 bit".to_string(),
            "F32" => "floating point".to_string(),
            o => o.to_string(),
        };
        return Err(format!("it is in {what} colour, and only 8 bit is read"));
    }
    let channels = (if surface.mode == "Rgb" { 3 } else { 1 }) + usize::from(surface.alpha);
    let mut side = surface.tile_side.unwrap_or(0);
    let want_all = surface.fill[3] > 0;
    let nothing = || Placed { x: 0, y: 0, w: 0, h: 0, pixels: Vec::new() };
    if surface.tiles.is_empty() && !want_all {
        return Ok(nothing());
    }
    // The tile size is not in the manifest: it is the one a decoded tile adds up to.
    let first = surface.tiles.iter().find(|t| entries.tiles.contains_key(&t.2));
    if side == 0 {
        if let Some(first) = first {
            let probe = unzstd(&entries.tiles[&first.2], (MAX_TILE_SIDE * MAX_TILE_SIDE * 4) as f64).map_err(tile_problem)?;
            let px = probe.len() as f64 / channels as f64;
            let s = fl_geom::js::round(px.sqrt());
            if px.fract() != 0.0 || s * s != px || s < 8.0 || s > MAX_TILE_SIDE as f64 {
                return Err("its tiles are not a size Frameling can place".into());
            }
            side = s as usize;
        }
    }
    if side == 0 {
        side = 256;
    }
    let tile_bytes = side * side * channels;
    // Only the part of the layer that sits on the picture is kept.
    let si = side as i64;
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for t in &surface.tiles {
        x0 = x0.min(t.0 * si);
        y0 = y0.min(t.1 * si);
        x1 = x1.max((t.0 + 1) * si);
        y1 = y1.max((t.1 + 1) * si);
    }
    if want_all {
        (x0, y0, x1, y1) = (0, 0, width as i64, height as i64);
    }
    x0 = x0.max(0);
    y0 = y0.max(0);
    x1 = x1.min(width as i64);
    y1 = y1.min(height as i64);
    if x1 <= x0 || y1 <= y0 {
        return Ok(nothing());
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    budget.pixels += (w * h) as f64;
    if budget.pixels > MAX_TOTAL_PIXELS {
        return Err("the layers together are bigger than Frameling can hold".into());
    }
    let mut out = vec![0u8; w * h * 4];
    if surface.fill[3] > 0 {
        for i in 0..w * h {
            out[i * 4..i * 4 + 4].copy_from_slice(&surface.fill);
        }
    }
    for t in &surface.tiles {
        let (tx, ty) = (t.0 * si, t.1 * si);
        if tx >= x1 || ty >= y1 || tx + si <= x0 || ty + si <= y0 {
            continue;
        }
        let Some(bytes) = entries.tiles.get(&t.2) else { return Err("some of its tiles are not in the file".into()) };
        budget.tiles += 1;
        if budget.tiles > MAX_TILES {
            return Err("it has more tiles than Frameling will read".into());
        }
        let data = unzstd(bytes, tile_bytes as f64).map_err(tile_problem)?;
        if data.len() != tile_bytes {
            return Err("its tiles are not all the same size".into());
        }
        let (l, tp, r, b) = (tx.max(x0), ty.max(y0), (tx + si).min(x1), (ty + si).min(y1));
        let (ox, oy, tw, th, tx0, ty0) = ((l - x0) as usize, (tp - y0) as usize, (r - l) as usize, (b - tp) as usize, (l - tx) as usize, (tp - ty) as usize);
        for y in 0..th {
            for x in 0..tw {
                let s = ((ty0 + y) * side + tx0 + x) * channels;
                let d = ((oy + y) * w + ox + x) * 4;
                if surface.mode == "Rgb" {
                    out[d] = data[s];
                    out[d + 1] = data[s + 1];
                    out[d + 2] = data[s + 2];
                    out[d + 3] = if surface.alpha { data[s + 3] } else { 255 };
                } else {
                    out[d] = data[s];
                    out[d + 1] = data[s];
                    out[d + 2] = data[s];
                    out[d + 3] = if surface.alpha { data[s + 1] } else { 255 };
                }
            }
        }
    }
    Ok(Placed { x: x0, y: y0, w, h, pixels: out })
}

struct Ctx<'a> {
    left: Leftovers,
    budget: Budget,
    seen: usize,
    width: usize,
    height: usize,
    entries: &'a Entries,
}

fn walk(list: &[Value], depth: usize, c: &mut Ctx) -> Vec<Node> {
    let mut out = Vec::new();
    if depth > MAX_DEPTH {
        c.left.add("deep", |_, _| format!("Groups more than {MAX_DEPTH} levels deep: the layers inside them were left out."), "");
        return out;
    }
    for raw in list {
        let Some(raw) = raw.as_object() else { continue };
        c.seen += 1;
        if c.seen > MAX_LAYERS {
            c.left.add("many", |_, _| format!("More than {} layers: the rest were left out.", "2,000"), "");
            break;
        }
        let name: String = str_of(raw.get("name"), "Layer").chars().take(200).collect();
        let name = if name.is_empty() { "Layer".to_string() } else { name };
        let empty = Obj::new();
        let content = obj(raw.get("content")).unwrap_or(&empty);
        let kind = str_of(content.get("kind"), "");
        let hidden = raw.get("visible") == Some(&Value::Bool(false));
        let locks = obj(raw.get("locks")).unwrap_or(&empty);
        let locked = locks.get("all") == Some(&Value::Bool(true)) || locks.get("pixels") == Some(&Value::Bool(true));
        let fill_opacity = fl_geom::js::clamp(num(raw.get("fill_opacity"), 1.0), 0.0, 1.0);
        let opacity = fl_geom::js::clamp(num(raw.get("opacity"), 1.0), 0.0, 1.0) * fill_opacity;
        let blend_name = str_of(raw.get("blend"), "Normal");
        let blend = match photocraft_blend(&blend_name) {
            Some(b) => b.to_string(),
            None => {
                let bn = blend_name.clone();
                c.left.add(&format!("blend:{blend_name}"), move |n, names| format!("{} ({}) used the blend mode \"{bn}\", which Frameling doesn't have: they came in as normal.", plural(n, "layer"), names_of(names, n)), &name);
                "normal".to_string()
            }
        };
        let fx = obj(raw.get("effects")).unwrap_or(&empty);
        if fx.get("enabled") != Some(&Value::Bool(false)) && fx.get("items").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
            c.left.add("styles", |n, names| format!("{} ({}) with layer styles (shadows, glows, strokes): they came in without the styles.", plural(n, "layer"), names_of(names, n)), &name);
        }
        let truthy = |k: &str| raw.get(k).is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)) && v != &Value::from(0) && v.as_str() != Some(""));
        if truthy("mask") {
            c.left.add("mask", |n, names| format!("{} on {}: the layers show in full, not cut by the mask.", plural(n, "layer mask"), names_of(names, n)), &name);
        }
        if truthy("vector_mask") {
            c.left.add("vmask", |n, names| format!("{} on {}: the layers show in full, not cut by the mask.", plural(n, "vector mask"), names_of(names, n)), &name);
        }
        let children = content.get("layers").and_then(Value::as_array).or(content.get("children").and_then(Value::as_array));
        if kind == "group" || (children.is_some() && kind != "raster") {
            let kids = walk(children.map(|v| v.as_slice()).unwrap_or(&[]), depth + 1, c);
            out.push(Node::Group(Group { name, hidden, opacity, blend, children: kids }));
            continue;
        }
        if kind != "raster" {
            let words = kind_words(&kind);
            c.left.add(&format!("kind:{kind}"), move |n, names| format!("{} ({}) that are {words}: Frameling has nothing to draw them with, so they were left out.", plural(n, "layer"), names_of(names, n)), &name);
            continue;
        }
        let surface = match read_surface(content.get("surface")) {
            Ok(s) => s,
            Err(why) => {
                c.left.add("unreadable", move |n, names| format!("{} ({}) whose picture can't be read: {why}.", plural(n, "layer"), names_of(names, n)), &name);
                continue;
            }
        };
        match layer_pixels(&surface, c.width, c.height, c.entries, &mut c.budget) {
            Ok(got) => out.push(Node::Layer(Raster { name, hidden, locked, opacity, blend, clip: raw.get("clipped") == Some(&Value::Bool(true)), x: got.x, y: got.y, width: got.w, height: got.h, pixels: got.pixels })),
            Err(why) => {
                c.left.add(&format!("unreadable:{why}"), move |n, names| format!("{} ({}) whose picture can't be read: {why}.", plural(n, "layer"), names_of(names, n)), &name);
            }
        }
    }
    out
}

fn has_picture(ns: &[Node]) -> bool {
    ns.iter().any(|n| match n {
        Node::Group(g) => has_picture(&g.children),
        _ => true,
    })
}

/// Reads a Photocraft file. Gives a Problem in plain words when it can't.
pub fn read_photocraft(bytes: &[u8]) -> Res<LayeredFile> {
    let entries = unpack(bytes)?;
    let text = std::str::from_utf8(&entries.manifest).ok().map(|t| t.strip_prefix('\u{feff}').unwrap_or(t));
    let root: Option<Value> = text.and_then(|t| serde_json::from_str(t).ok());
    let Some(root) = root else {
        return Err(Problem::new("The layer list (manifest.json) in that Photocraft file can't be read: it isn't valid text. The file may be damaged."));
    };
    let Some(doc) = obj(root.get("document")).filter(|_| root.is_object()) else {
        return Err(Problem::new("That file's manifest.json isn't a Photocraft one: it has no document in it."));
    };
    let version = num(root.get("format_version"), 1.0);
    if version < 1.0 {
        return Err(Problem::new(format!("That Photocraft file says it is format version {}, which isn't one Frameling knows.", fl_geom::js::num_to_string(version))));
    }
    let empty = Obj::new();
    let size = obj(doc.get("size")).unwrap_or(&empty);
    let width = fl_geom::js::round(num(size.get("width"), 0.0));
    let height = fl_geom::js::round(num(size.get("height"), 0.0));
    if width < 1.0 || height < 1.0 {
        return Err(Problem::new("That file does not say how big the picture is: it is damaged."));
    }
    if width > MAX_CANVAS_SIDE as f64 || height > MAX_CANVAS_SIDE as f64 || width * height > MAX_CANVAS_PIXELS as f64 {
        return Err(Problem::new(format!("That picture is {} x {}, which is bigger than Frameling can hold. Make it smaller first.", fl_geom::js::num_to_string(width), fl_geom::js::num_to_string(height))));
    }
    let Some(layers) = doc.get("layers").and_then(Value::as_array) else { return Err(Problem::new("That file has no layer list.")) };

    let mut info: Vec<String> = Vec::new();
    if version > 1.0 {
        info.push(format!("This file is Photocraft format version {}, newer than the one Frameling was made for. What it understood is in; anything newer is listed.", fl_geom::js::num_to_string(version)));
    }
    if let Some(m) = doc.get("mode").and_then(Value::as_str).filter(|m| *m != "Rgb") {
        info.push(format!("The document is in {m} colour. Layers in RGB and grey come across; others are listed."));
    }
    let truthy = |v: Option<&Value>| v.is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)) && v != &Value::from(0) && v.as_str() != Some(""));
    if truthy(doc.get("icc_profile")) {
        info.push("The file carries a colour profile (ICC). Frameling used the colours as stored, without converting them.".into());
    }
    let (w, h) = (width as usize, height as usize);
    let mut c = Ctx { left: Leftovers::default(), budget: Budget { pixels: 0.0, tiles: 0 }, seen: 0, width: w, height: h, entries: &entries };
    if truthy(doc.get("timeline")) {
        c.left.add("timeline", |_, _| "An animation timeline: the layers came in as a still picture.".into(), "");
    }
    let nodes = walk(layers, 0, &mut c);

    if !has_picture(&nodes) {
        if let Some(prev) = &entries.preview {
            // No layer could be read: the flattened picture the file keeps is better than nothing, and it says so.
            if let Ok(pic) = decode_picture(prev) {
                if pic.width == w && pic.height == h {
                    info.push("None of the layers could be read, so this is the flattened picture the file keeps (its preview), on one layer.".into());
                    let px = pic.frames.into_iter().next().map(|f| f.pixels).unwrap_or_default();
                    let name = str_of(doc.get("name"), "Preview");
                    return Ok(LayeredFile {
                        format: "photocraft", width: w, height: h,
                        nodes: vec![Node::Layer(Raster { name, hidden: false, locked: false, opacity: 1.0, blend: "normal".into(), clip: false, x: 0, y: 0, width: w, height: h, pixels: px })],
                        left: c.left.sentences(), info,
                    });
                }
            }
        }
    }
    if !has_picture(&nodes) {
        let first = c.left.sentences().first().map(|s| format!(" {s}")).unwrap_or_default();
        return Err(Problem::new(format!("That Photocraft file has no layers that Frameling can read.{first}")));
    }
    Ok(LayeredFile { format: "photocraft", width: w, height: h, nodes, left: c.left.sentences(), info })
}
