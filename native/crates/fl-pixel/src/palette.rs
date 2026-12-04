//! Palette maths for pixel art: ramps, nearest colour, shading steps, reducing a drawing to the palette, and editing a palette
//! (`src/pixel/palette.ts`). Pixels stay plain RGBA; a palette only decides which colours are allowed. Pure.

use fl_doc::colour::parse_hex;
use fl_pen::js_round;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

/// The most colours a pixel palette holds.
pub const MAX_PALETTE: usize = 256;

/// The document's palette (`DocPalette`): a name, colours as hex, where each ramp starts, optional names.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<String>,
    pub ramps: Vec<usize>,
    pub names: Option<Vec<String>>,
    pub ramp_names: BTreeMap<usize, String>,
}

impl Palette {
    pub fn new(name: &str, colors: &[&str], ramps: &[usize]) -> Palette {
        Palette { name: name.into(), colors: colors.iter().map(|c| c.to_string()).collect(), ramps: ramps.to_vec(), ..Default::default() }
    }

    /// A palette read from the file's JSON; None when there are no colours to read.
    pub fn from_json(v: &Value) -> Option<Palette> {
        let o = v.as_object()?;
        let colors: Vec<String> = o.get("colors")?.as_array()?.iter().filter_map(|c| c.as_str().map(String::from)).collect();
        let ramps = o.get("ramps").and_then(Value::as_array).map(|a| a.iter().filter_map(|n| n.as_u64().map(|n| n as usize)).collect()).unwrap_or_default();
        let names = o.get("names").and_then(Value::as_array).map(|a| a.iter().map(|n| n.as_str().unwrap_or("").to_string()).collect());
        let ramp_names = o
            .get("rampNames")
            .and_then(Value::as_object)
            .map(|m| m.iter().filter_map(|(k, v)| Some((k.parse::<usize>().ok()?, v.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        Some(Palette { name: o.get("name").and_then(Value::as_str).unwrap_or("").into(), colors, ramps, names, ramp_names })
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("colors".into(), json!(self.colors));
        if !self.ramps.is_empty() {
            m.insert("ramps".into(), json!(self.ramps));
        }
        if let Some(n) = &self.names {
            m.insert("names".into(), json!(n));
        }
        if !self.ramp_names.is_empty() {
            m.insert("rampNames".into(), Value::Object(self.ramp_names.iter().map(|(k, v)| (k.to_string(), json!(v))).collect()));
        }
        Value::Object(m)
    }

    /// The colours as packed RGB bytes (three per colour; unreadable ones are black).
    pub fn rgb(&self) -> Vec<u8> {
        palette_rgb(&self.colors)
    }

    /// How solid each colour is (255 for a plain `#rrggbb`).
    pub fn alpha(&self) -> Vec<u8> {
        palette_alpha(&self.colors)
    }
}

pub fn palette_rgb(colors: &[String]) -> Vec<u8> {
    let mut out = Vec::with_capacity(colors.len() * 3);
    for c in colors {
        let v = parse_hex(c).unwrap_or([0, 0, 0, 255]);
        out.extend_from_slice(&v[..3]);
    }
    out
}

pub fn palette_alpha(colors: &[String]) -> Vec<u8> {
    colors.iter().map(|c| parse_hex(c).map(|v| v[3]).unwrap_or(255)).collect()
}

/// A perceptual-ish distance ("redmean"), cheap and much better than plain RGB for picking the nearest colour.
pub fn colour_distance(r1: i32, g1: i32, b1: i32, r2: i32, g2: i32, b2: i32) -> i32 {
    let rm = (r1 + r2) >> 1;
    let (dr, dg, db) = (r1 - r2, g1 - g2, b1 - b2);
    (((512 + rm) * dr * dr) >> 8) + 4 * dg * dg + (((767 - rm) * db * db) >> 8)
}

/// The index of the palette colour nearest to r, g, b (-1 for an empty palette).
pub fn nearest_index(rgb: &[u8], r: u8, g: u8, b: u8) -> i64 {
    let mut best = -1i64;
    let mut best_d = i64::MAX;
    for i in 0..rgb.len() / 3 {
        let d = colour_distance(r as i32, g as i32, b as i32, rgb[i * 3] as i32, rgb[i * 3 + 1] as i32, rgb[i * 3 + 2] as i32) as i64;
        if d < best_d {
            best_d = d;
            best = i as i64;
            if d == 0 {
                break;
            }
        }
    }
    best
}

/// The exact palette index of r, g, b, or -1.
pub fn exact_index(rgb: &[u8], r: u8, g: u8, b: u8) -> i64 {
    (0..rgb.len() / 3).find(|i| rgb[i * 3] == r && rgb[i * 3 + 1] == g && rgb[i * 3 + 2] == b).map(|i| i as i64).unwrap_or(-1)
}

/// Remembers nearest colours for one palette.
#[derive(Clone, Debug)]
pub struct NearestCache {
    pub rgb: Vec<u8>,
    map: HashMap<u32, i64>,
}

impl NearestCache {
    pub fn new(rgb: Vec<u8>) -> NearestCache {
        NearestCache { rgb, map: HashMap::new() }
    }

    pub fn get(&mut self, r: u8, g: u8, b: u8) -> i64 {
        let k = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
        let rgb = &self.rgb;
        *self.map.entry(k).or_insert_with(|| nearest_index(rgb, r, g, b))
    }
}

/// Start (inclusive) and end (exclusive) of the ramp the colour at `index` belongs to.
pub fn ramp_of(p: &Palette, index: usize) -> (usize, usize) {
    let (mut start, mut end) = (0, p.colors.len());
    for &r in &p.ramps {
        if r <= index {
            start = start.max(r);
        } else {
            end = end.min(r);
        }
    }
    (start, end)
}

/// Every ramp as [start, end).
pub fn ramps(p: &Palette) -> Vec<(usize, usize)> {
    let mut starts: Vec<usize> = std::iter::once(0).chain(p.ramps.iter().copied().filter(|&r| r > 0 && r < p.colors.len())).collect();
    starts.sort();
    starts.dedup();
    (0..starts.len()).map(|i| (starts[i], starts.get(i + 1).copied().unwrap_or(p.colors.len()))).collect()
}

/// Relative brightness, 0 to 255.
pub fn luma(r: f64, g: f64, b: f64) -> f64 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// The palette index one step lighter (or darker) along the ramp, or the same index at the end of it.
pub fn shade_step(p: &Palette, rgb: &[u8], index: usize, lighter: bool) -> usize {
    let (s, e) = ramp_of(p, index);
    if e - s < 2 {
        return index;
    }
    let l = |i: usize| luma(rgb[i * 3] as f64, rgb[i * 3 + 1] as f64, rgb[i * 3 + 2] as f64);
    let up: i64 = if l(e - 1) >= l(s) { 1 } else { -1 };
    let next = index as i64 + if lighter { up } else { -up };
    if next < s as i64 || next >= e as i64 { index } else { next as usize }
}

/// Every pixel snapped to the nearest palette colour. Pixels less than half see-through become opaque; the rest clear.
/// Returns the new pixels and how many changed.
pub fn reduce_to_palette(pixels: &[u8], rgb: &[u8], alpha: Option<&[u8]>) -> (Vec<u8>, usize) {
    let mut out = vec![0u8; pixels.len()];
    let mut cache = NearestCache::new(rgb.to_vec());
    let mut changed = 0;
    for i in (0..pixels.len()).step_by(4) {
        let a = pixels[i + 3];
        if a < 128 || rgb.is_empty() {
            if a != 0 {
                changed += 1;
            }
            continue;
        }
        let n = cache.get(pixels[i], pixels[i + 1], pixels[i + 2]) as usize;
        out[i..i + 3].copy_from_slice(&rgb[n * 3..n * 3 + 3]);
        out[i + 3] = alpha.map(|a| a[n]).unwrap_or(255);
        if out[i..i + 4] != [pixels[i], pixels[i + 1], pixels[i + 2], a] {
            changed += 1;
        }
    }
    (out, changed)
}

/// Every opaque pixel of one colour changed to another; None when nothing matched.
pub fn remap_colour(pixels: &[u8], from: [u8; 3], to: [u8; 3]) -> Option<Vec<u8>> {
    let mut out: Option<Vec<u8>> = None;
    for i in (0..pixels.len()).step_by(4) {
        if pixels[i + 3] == 0 || pixels[i..i + 3] != from {
            continue;
        }
        let o = out.get_or_insert_with(|| pixels.to_vec());
        o[i..i + 3].copy_from_slice(&to);
    }
    out
}

/// True when any opaque pixel is exactly this colour.
pub fn uses_colour(pixels: &[u8], r: u8, g: u8, b: u8) -> bool {
    (0..pixels.len()).step_by(4).any(|i| pixels[i + 3] != 0 && pixels[i] == r && pixels[i + 1] == g && pixels[i + 2] == b)
}

/// A plain, quick hash for a 24 bit colour key: the colours of a picture are few and a map is asked once for every pixel, which the
/// standard map's keyed hash made the slowest thing a big pixel layer did.
#[derive(Default)]
struct ColourHasher(u64);

impl std::hash::Hasher for ColourHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_u32(&mut self, k: u32) {
        let h = (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = h ^ (h >> 29);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// How many opaque pixels use each palette colour (exact matches), for the panel's "in use" dots.
pub fn colour_use(pixels: &[u8], rgb: &[u8]) -> Vec<u32> {
    let n = rgb.len() / 3;
    let mut counts = vec![0u32; n];
    let mut seen: HashMap<u32, i64, std::hash::BuildHasherDefault<ColourHasher>> = HashMap::default();
    // Pixels come in runs of one colour: the colour just looked up is kept, so a run costs a compare.
    let (mut last_key, mut last_idx) = (u32::MAX, -1i64);
    for px in pixels.chunks_exact(4) {
        if px[3] == 0 {
            continue;
        }
        let k = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | px[2] as u32;
        if k != last_key {
            last_idx = *seen.entry(k).or_insert_with(|| exact_index(rgb, px[0], px[1], px[2]));
            last_key = k;
        }
        if last_idx >= 0 {
            counts[last_idx as usize] += 1;
        }
    }
    counts
}

// ---------------------------------------------------------------- editing a palette (pure, returns a new palette)

fn with_ramps(mut p: Palette, r: Vec<usize>) -> Palette {
    let mut clean: Vec<usize> = r.into_iter().filter(|&s| s > 0 && s < p.colors.len()).collect();
    clean.sort();
    clean.dedup();
    p.ramps = clean;
    p
}

fn moved_ramp_names(p: &Palette, f: impl Fn(usize) -> usize) -> BTreeMap<usize, String> {
    p.ramp_names.iter().map(|(k, v)| (f(*k), v.clone())).collect()
}

/// Inserts a colour after `at` (or at the end), keeping ramp starts pointing at the same colours.
pub fn insert_colour(p: &Palette, colour: &str, at: i64) -> Palette {
    let i = (at + 1).clamp(0, p.colors.len() as i64) as usize;
    let mut colors = p.colors.clone();
    colors.insert(i, colour.into());
    let shift = |s: usize| if s >= i && s > 0 { s + 1 } else { s };
    let r = p.ramps.iter().map(|&s| shift(s)).collect();
    let names = p.names.as_ref().map(|n| {
        let mut n = n.clone();
        n.insert(i.min(n.len()), String::new());
        n
    });
    let out = Palette { name: p.name.clone(), colors, ramps: p.ramps.clone(), names: names.filter(|n| n.iter().any(|s| !s.is_empty())), ramp_names: moved_ramp_names(p, shift) };
    with_ramps(out, r)
}

/// Removes the colour at `index`.
pub fn remove_colour(p: &Palette, index: usize) -> Palette {
    if index >= p.colors.len() {
        return p.clone();
    }
    let mut colors = p.colors.clone();
    colors.remove(index);
    let shift = |s: usize| if s > index { s - 1 } else { s };
    let r = p.ramps.iter().map(|&s| shift(s)).collect();
    let names = p.names.as_ref().map(|n| n.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, s)| s.clone()).collect::<Vec<_>>());
    let out = Palette { name: p.name.clone(), colors, ramps: p.ramps.clone(), names: names.filter(|n| n.iter().any(|s| !s.is_empty())), ramp_names: moved_ramp_names(p, shift) };
    with_ramps(out, r)
}

/// Moves a colour from one place to another. Ramp starts stay where they are.
pub fn move_colour(p: &Palette, from: usize, to: i64) -> Palette {
    if from as i64 == to || from >= p.colors.len() {
        return p.clone();
    }
    let mut colors = p.colors.clone();
    let c = colors.remove(from);
    colors.insert(to.clamp(0, colors.len() as i64) as usize, c);
    let mut names = p.names.clone();
    if let Some(n) = names.as_mut() {
        while n.len() < p.colors.len() {
            n.push(String::new());
        }
        let nm = n.remove(from);
        let at = to.clamp(0, n.len() as i64) as usize;
        n.insert(at, nm);
    }
    Palette { colors, names, ..p.clone() }
}

/// Starts a new ramp at `index` (or joins it to the ramp before, when one already starts there).
pub fn toggle_ramp_start(p: &Palette, index: usize) -> Palette {
    if index == 0 || index >= p.colors.len() {
        return p.clone();
    }
    let mut r = p.ramps.clone();
    let had = r.contains(&index);
    if had {
        r.retain(|&x| x != index);
    } else {
        r.push(index);
    }
    let mut out = with_ramps(p.clone(), r);
    if had {
        out.ramp_names.remove(&index);
    }
    out
}

/// A ramp of `steps` colours from dark to light through a base colour, for "Add ramp": shadows lean cooler, lights warmer.
pub fn make_ramp(base: &str, steps: usize) -> Vec<String> {
    let Some(c) = parse_hex(base) else { return vec![base.to_string()] };
    (0..steps)
        .map(|i| {
            let t = if steps == 1 { 0.0 } else { (i as f64 / (steps - 1) as f64) * 2.0 - 1.0 };
            let mix = |v: u8, target: f64, k: f64| js_round(v as f64 + (target - v as f64) * k);
            let k = t.abs() * 0.75;
            let (r, g, b) = if t < 0.0 { (mix(c[0], 24.0, k), mix(c[1], 20.0, k), mix(c[2], 48.0, k)) } else { (mix(c[0], 255.0, k), mix(c[1], 248.0, k), mix(c[2], 220.0, k)) };
            format!("#{:02x}{:02x}{:02x}", r.clamp(0.0, 255.0) as u8, g.clamp(0.0, 255.0) as u8, b.clamp(0.0, 255.0) as u8)
        })
        .collect()
}

/// A palette that comes with Frameling (`src/pixel/builtin.ts`): what it is good for, and its colours.
#[derive(Clone, Debug, PartialEq)]
pub struct StarterPalette {
    pub id: String,
    pub blurb: String,
    pub palette: Palette,
}

/// The starter palettes, in the order the panel lists them. Written by `test/native/pixel.gen.test.ts`, so the list is today's.
pub fn starter_palettes() -> &'static [StarterPalette] {
    static ALL: std::sync::OnceLock<Vec<StarterPalette>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../../data/starters/pixel.json")).expect("the starters read");
        v["palettes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some(StarterPalette { id: p["id"].as_str()?.into(), blurb: p["blurb"].as_str()?.into(), palette: Palette::from_json(&p["palette"])? }))
            .collect()
    })
}

/// The palette a document with none of its own shows: the first starter.
pub fn starter_palette() -> Palette {
    starter_palettes()[0].palette.clone()
}
