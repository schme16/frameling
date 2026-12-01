//! Turns a parsed Aseprite file into pieces of a Frameling document: layers, folders, drawings, clips, palette, tiles
//! (`src/aseprite/convert.ts`). `aseprite_doc` makes a whole new document; `merge_pieces` adds the pieces to a draft of an open one.
//! Everything that could not be carried over exactly is said in `notes`, in plain words. The ids are made in the order today's
//! code makes them, so a held-down id source gives the same document.

use super::parse::*;
use crate::common::{Made, NewDoc, Placed, Problem, Res, hex2, new_doc, pixel_drawing, plain, round, trim_pixels};
use fl_doc::doc::uid;
use fl_doc::draft::Draft;
use fl_doc::folders::{MAX_FOLDER_DEPTH, folder_chain};
use fl_format::blobs::Blobs;
use fl_format::load::js::{n, num_str};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub const MAX_FRAMES: usize = 10000;
/// All the pictures of one file together, as Frameling holds them (only each cel's painted part).
const MAX_PIXEL_BYTES: usize = 16 * 1024 * 1024 * 1024;
pub const MAX_REPEAT: u32 = 999;

const BLEND_NAMES: [&str; 19] = ["Normal", "Multiply", "Screen", "Overlay", "Darken", "Lighten", "Color Dodge", "Color Burn", "Hard Light", "Soft Light", "Difference", "Exclusion", "Hue", "Saturation", "Color", "Luminosity", "Addition", "Subtract", "Divide"];
const BLEND_MODES: [&str; 19] = ["normal", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity", "linear-dodge", "subtract", "divide"];
const DIRECTIONS: [&str; 4] = ["forward", "reverse", "ping-pong", "ping-pong reverse"];
const CLIP_DIRECTIONS: [&str; 4] = ["forward", "reverse", "pingpong", "pingpong-reverse"];

pub const TILE_FLIP_X: u32 = 0x8000_0000;
pub const TILE_FLIP_Y: u32 = 0x4000_0000;
pub const TILE_FLIP_D: u32 = 0x2000_0000;

/// Frameling's blend mode for Aseprite's (None when there is none).
pub fn blend_for(n: u32) -> Option<&'static str> {
    BLEND_MODES.get(n as usize).copied()
}

pub fn blend_name(n: u32) -> String {
    BLEND_NAMES.get(n as usize).map(|s| s.to_string()).unwrap_or_else(|| format!("mode {n}"))
}

/// A tag's direction and repeat count as a clip's: (loops, direction other than forward, repeat).
pub fn tag_play(dir: u32, repeat: u32) -> (bool, Option<&'static str>, u32) {
    let direction = CLIP_DIRECTIONS.get(dir as usize).copied();
    let lp = repeat == 0;
    let kept = direction.filter(|d| *d != "forward");
    (lp, kept, if lp { 1 } else { repeat.min(MAX_REPEAT) })
}

// ---------------------------------------------------------------- timing

#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    pub fps: f64,
    /// First Frameling frame of each Aseprite frame.
    pub starts: Vec<usize>,
    /// How many Frameling frames each Aseprite frame is held for.
    pub holds: Vec<usize>,
    pub length: usize,
    /// Frames whose time came out more than 1 ms off, and the worst miss.
    pub off: usize,
    pub worst: f64,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b != 0 { gcd(b, a % b) } else { a }
}

fn fit(durs: &[u32], fps: f64) -> Timing {
    let count = durs.len();
    let mut starts: Vec<usize> = Vec::new();
    let mut cum = 0f64;
    let mut prev: i64 = -1;
    for d in durs {
        let s = (prev + 1).max(round(cum * fps / 1000.0) as i64);
        starts.push(s as usize);
        prev = s;
        cum += *d as f64;
    }
    let total = (starts[count - 1] + 1).max(round(cum * fps / 1000.0) as usize);
    let holds: Vec<usize> = starts.iter().enumerate().map(|(i, s)| (if i + 1 < count { starts[i + 1] } else { total }) - s).collect();
    let (mut off, mut worst) = (0, 0f64);
    let tick = 1000.0 / fps;
    for (i, h) in holds.iter().enumerate() {
        let e = (*h as f64 * tick - durs[i] as f64).abs();
        if e > 1.0 {
            off += 1;
        }
        worst = worst.max(e);
    }
    Timing { fps, starts, holds, length: total, off, worst }
}

/// Picks the frame rate and how long each frame is held. With `fixed_fps` (adding to a drawing that has its own rate) that rate is
/// used; otherwise the rate that reproduces every duration within a millisecond with the fewest frames, else the one nearest the
/// most common duration.
pub fn plan_timing(durs: &[u32], fixed_fps: Option<f64>) -> Timing {
    if let Some(f) = fixed_fps.filter(|f| *f != 0.0) {
        return fit(durs, f);
    }
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for d in durs {
        match counts.iter_mut().find(|c| c.0 == *d) {
            Some(c) => c.1 += 1,
            None => counts.push((*d, 1)),
        }
    }
    let mut sorted = counts.clone();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mode = sorted[0].0;
    let clamp_fps = |x: f64| round(x).clamp(1.0, 120.0);
    let g = durs.iter().fold(0, |a, b| gcd(a, *b));
    let mut cands: Vec<f64> = Vec::new();
    let mut add = |f: f64| {
        if !cands.contains(&f) {
            cands.push(f);
        }
    };
    add(clamp_fps(1000.0 / mode as f64));
    add(clamp_fps(1000.0 / g as f64));
    if counts.len() <= 6 {
        for (d, _) in &counts {
            add(clamp_fps(1000.0 / *d as f64));
        }
    }
    let mode_fit = fit(durs, clamp_fps(1000.0 / mode as f64));
    if mode_fit.off == 0 && mode_fit.length <= MAX_FRAMES {
        return mode_fit;
    }
    // Another rate that fits every time exactly, when it doesn't make the animation far longer to work with.
    let mut exact: Vec<Timing> = cands.iter().map(|f| fit(durs, *f)).filter(|t| t.off == 0 && t.fps <= 60.0 && t.length <= MAX_FRAMES && t.length <= mode_fit.length * 3).collect();
    exact.sort_by(|a, b| a.length.cmp(&b.length).then(a.fps.partial_cmp(&b.fps).unwrap()));
    exact.into_iter().next().unwrap_or(mode_fit)
}

// ---------------------------------------------------------------- pixels

pub fn palette_colors(p: &[AseColor]) -> Vec<String> {
    p.iter()
        .map(|c| {
            let (r, g, b) = (hex2(c.r as f64), hex2(c.g as f64), hex2(c.b as f64));
            if c.a == 255 { format!("#{r}{g}{b}") } else { format!("#{r}{g}{b}{}", hex2(c.a as f64)) }
        })
        .collect()
}

/// `Uint8ClampedArray`'s way of taking a number: clamped, and halves go to the even one.
pub fn clamped_byte(v: f64) -> u8 {
    if v.is_nan() {
        return 0;
    }
    let v = v.clamp(0.0, 255.0);
    let f = v.floor();
    let d = v - f;
    (if d < 0.5 {
        f
    } else if d > 0.5 {
        f + 1.0
    } else if f % 2.0 == 0.0 {
        f
    } else {
        f + 1.0
    }) as u8
}

/// Scales an RGBA image with bilinear sampling (colour weighted by alpha).
pub fn scale_rgba(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let fy = (((y as f64 + 0.5) * sh as f64) / dh as f64 - 0.5).clamp(0.0, sh as f64 - 1.0).max(0.0);
        let y0 = fy.floor() as usize;
        let y1 = (sh - 1).min(y0 + 1);
        let ty = fy - y0 as f64;
        for x in 0..dw {
            let fx = (((x as f64 + 0.5) * sw as f64) / dw as f64 - 0.5).clamp(0.0, sw as f64 - 1.0).max(0.0);
            let x0 = fx.floor() as usize;
            let x1 = (sw - 1).min(x0 + 1);
            let tx = fx - x0 as f64;
            let (mut a, mut r, mut g, mut b) = (0f64, 0f64, 0f64, 0f64);
            for (px, py, w) in [(x0, y0, (1.0 - tx) * (1.0 - ty)), (x1, y0, tx * (1.0 - ty)), (x0, y1, (1.0 - tx) * ty), (x1, y1, tx * ty)] {
                let o = (py * sw + px) * 4;
                let wa = w * src[o + 3] as f64;
                a += wa;
                r += src[o] as f64 * wa;
                g += src[o + 1] as f64 * wa;
                b += src[o + 2] as f64 * wa;
            }
            let o = (y * dw + x) * 4;
            if a > 0.0 {
                out[o] = clamped_byte(r / a);
                out[o + 1] = clamped_byte(g / a);
                out[o + 2] = clamped_byte(b / a);
                out[o + 3] = clamped_byte(a);
            }
        }
    }
    out
}

/// A cel's RGBA as the block of the canvas it covers, with its opacity baked into the alpha and trimmed to what is painted. Only the
/// cel's own bounds are held, never a canvas-sized picture. `cropped` is true when painted pixels fall off the canvas.
#[allow(clippy::too_many_arguments)]
fn place_cel(src: &[u8], sw: usize, sh: usize, x: i64, y: i64, opacity: u32, dw: usize, dh: usize) -> (Placed, bool) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (dw as i64).min(x + sw as i64);
    let y1 = (dh as i64).min(y + sh as i64);
    let bw = (x1 - x0).max(0) as usize;
    let bh = (y1 - y0).max(0) as usize;
    let mut cropped = false;
    let mut out = vec![0u8; bw * bh * 4];
    for j in 0..sh {
        let ty = y + j as i64;
        let row_in = ty >= y0 && ty < y1;
        for i in 0..sw {
            let s = (j * sw + i) * 4;
            let a = src[s + 3];
            if a == 0 {
                continue;
            }
            let tx = x + i as i64;
            if !row_in || tx < x0 || tx >= x1 {
                cropped = true;
                continue;
            }
            let o = (((ty - y0) as usize) * bw + (tx - x0) as usize) * 4;
            out[o..o + 3].copy_from_slice(&src[s..s + 3]);
            out[o + 3] = if opacity == 255 { a } else { round(a as f64 * opacity as f64 / 255.0) as u8 };
        }
    }
    let placed = if bw > 0 && bh > 0 { trim_pixels(out, bw, bh, x0, y0) } else { Placed::default() };
    (placed, cropped)
}

/// Turns a tile's flags into Frameling's.
fn flags_of(v: u32, t: &AseTilemap) -> u32 {
    let mut f = 0;
    if t.flip_x != 0 && v & t.flip_x != 0 {
        f |= TILE_FLIP_X;
    }
    if t.flip_y != 0 && v & t.flip_y != 0 {
        f |= TILE_FLIP_Y;
    }
    if t.flip_d != 0 && v & t.flip_d != 0 {
        f |= TILE_FLIP_D;
    }
    f
}

/// Copies a tile into an RGBA image at a slot, turned as the flags say (a diagonal flip needs a square tile).
#[allow(clippy::too_many_arguments)]
fn blit_tile(dst: &mut [u8], dw: usize, tile: &[u8], tw: usize, th: usize, flags: u32, ox: usize, oy: usize) {
    let d = flags & TILE_FLIP_D != 0 && tw == th;
    for y in 0..th {
        for x in 0..tw {
            let (mut sx, mut sy) = (x, y);
            if flags & TILE_FLIP_Y != 0 {
                sy = th - 1 - sy;
            }
            if flags & TILE_FLIP_X != 0 {
                sx = tw - 1 - sx;
            }
            if d {
                std::mem::swap(&mut sx, &mut sy);
            }
            let s = (sy * tw + sx) * 4;
            if tile[s + 3] == 0 {
                continue;
            }
            let o = ((oy + y) * dw + ox + x) * 4;
            dst[o..o + 4].copy_from_slice(&tile[s..s + 4]);
        }
    }
}

// ---------------------------------------------------------------- building

/// What an add is fitted to: the open drawing.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub width: f64,
    pub height: f64,
    /// A fixed frame rate (adding to an open drawing).
    pub fps: Option<f64>,
    /// The open drawing's tiles, when adding: new tiles get keys after its own, and must be the same size.
    pub tileset: Option<TargetTileset>,
}

#[derive(Clone, Debug, Default)]
pub struct TargetTileset {
    pub tile_width: usize,
    pub tile_height: usize,
    pub next_key: i64,
    pub grid_x: i32,
    pub grid_y: i32,
}

#[derive(Clone, Debug, Default)]
pub struct PieceTiles {
    pub tile_width: usize,
    pub tile_height: usize,
    pub tiles: Vec<Value>,
    pub next_key: i64,
    pub grid_x: i32,
    pub grid_y: i32,
}

pub struct Pieces {
    pub width: usize,
    pub height: usize,
    pub fps: f64,
    pub length: usize,
    pub layers: Vec<Value>,
    pub folders: Map<String, Value>,
    pub drawings: Map<String, Value>,
    pub blobs: Blobs,
    pub clips: Vec<Value>,
    pub palette: Option<Value>,
    pub tiles: Option<PieceTiles>,
    /// `ext.aseprite`.
    pub ext: Value,
    pub notes: Vec<String>,
}

fn hex_of(c: Option<[u8; 4]>) -> Option<String> {
    let c = c?;
    (c[0] != 0 || c[1] != 0 || c[2] != 0).then(|| format!("#{}{}{}", hex2(c[0] as f64), hex2(c[1] as f64), hex2(c[2] as f64)))
}

/// An Aseprite slice as a Frameling one: its first key's rectangle, with the middle and pivot made absolute. A slice whose keys differ
/// keeps them all as keys at the timeline frames where those frames start (`starts` is where each Aseprite frame starts on the
/// timeline; without it every key is at its own frame number).
pub fn slice_from(s: &AseSlice, starts: Option<&[usize]>) -> (Value, bool) {
    let mut keys: Vec<&AseSliceKey> = s.keys.iter().collect();
    keys.sort_by_key(|k| k.frame);
    let fallback = AseSliceKey { frame: 0, x: 0, y: 0, width: 1, height: 1, center: None, pivot: None };
    let k = keys.first().copied().unwrap_or(&fallback);
    let (w, h) = ((k.width.max(1)) as i64, (k.height.max(1)) as i64);
    let mut slice = Map::new();
    slice.insert("id".into(), json!(uid("sl")));
    let name = plain(&s.name);
    slice.insert("name".into(), json!(if name.is_empty() { "Slice".to_string() } else { name }));
    slice.insert("x".into(), json!(k.x));
    slice.insert("y".into(), json!(k.y));
    slice.insert("w".into(), json!(w));
    slice.insert("h".into(), json!(h));
    // In the file the middle and the pivot are measured from the slice's own top left corner.
    if let Some(c) = k.center {
        slice.insert("center".into(), json!({"x": k.x + c.x, "y": k.y + c.y, "w": c.width.max(1), "h": c.height.max(1)}));
    }
    if let Some((px, py)) = k.pivot {
        slice.insert("pivot".into(), json!({"x": k.x + px, "y": k.y + py}));
    }
    if let Some(c) = hex_of(s.user_data.as_ref().and_then(|u| u.color)) {
        slice.insert("color".into(), json!(c));
    }
    type Look = (i32, i32, u32, u32, Option<(i32, i32, u32, u32)>, Option<(i32, i32)>);
    let look = |o: &AseSliceKey| -> Look { (o.x, o.y, o.width.max(1), o.height.max(1), o.center.map(|c| (c.x, c.y, c.width, c.height)), o.pivot) };
    let moves = keys.iter().any(|o| look(o) != look(k));
    if moves {
        let mut out: Vec<Value> = Vec::new();
        for o in &keys {
            let frame = match starts {
                Some(st) => st[(o.frame as usize).min(st.len() - 1)] as i64,
                None => o.frame as i64,
            };
            let mut key = Map::new();
            key.insert("frame".into(), json!(frame));
            key.insert("x".into(), json!(o.x));
            key.insert("y".into(), json!(o.y));
            key.insert("w".into(), json!(o.width.max(1)));
            key.insert("h".into(), json!(o.height.max(1)));
            if let Some(c) = o.center {
                key.insert("center".into(), json!({"x": o.x + c.x, "y": o.y + c.y, "w": c.width.max(1), "h": c.height.max(1)}));
            }
            if let Some((px, py)) = o.pivot {
                key.insert("pivot".into(), json!({"x": o.x + px, "y": o.y + py}));
            }
            // Two Aseprite frames on one timeline frame cannot both key it: the later one wins.
            match out.last_mut() {
                Some(last) if last["frame"] == key["frame"] => *last = Value::Object(key),
                _ => out.push(Value::Object(key)),
            }
        }
        slice.insert("keys".into(), Value::Array(out));
    }
    (Value::Object(slice), moves)
}

fn note_blend(map: &mut Vec<(u32, Vec<String>)>, mode: u32, layer: &str, group: bool) {
    let label = if group { format!("the group \"{layer}\"") } else { format!("\"{layer}\"") };
    let at = match map.iter().position(|m| m.0 == mode) {
        Some(i) => i,
        None => {
            map.push((mode, Vec::new()));
            map.len() - 1
        }
    };
    if !map[at].1.contains(&label) {
        map[at].1.push(label);
    }
}

fn list_of(names: &[String]) -> String {
    let q: Vec<String> = names.iter().map(|n| if n.starts_with("the group") || n.starts_with('"') { n.clone() } else { format!("\"{n}\"") }).collect();
    if q.len() > 6 { format!("{} and {} more", q[..6].join(", "), q.len() - 6) } else { q.join(", ") }
}


fn layer_has_cels(file: &AseFile, index: usize) -> bool {
    file.frames.iter().any(|f| f.cels.iter().any(|c| c.layer == index))
}

fn md(v: i64, m: i64) -> i64 {
    ((v % m) + m) % m
}

/// Where a cel's block of tiles sits and how the tiles it holds are read; shared by the layer loop.
struct Build<'a> {
    file: &'a AseFile,
    w: usize,
    h: usize,
    first_palette: Option<&'a Vec<AseColor>>,
    drawings: Map<String, Value>,
    blobs: Blobs,
    pixel_bytes: usize,
    start_x: i64,
    start_y: i64,
    tile_base: HashMap<usize, i64>,
    new_tiles: Vec<Value>,
    next_key: i64,
    tile_rgba: HashMap<usize, Vec<u8>>,
    scaled_refs: usize,
    cropped_layers: Vec<String>,
}

impl Build<'_> {
    fn grab(&mut self, n: usize) -> Res<()> {
        self.pixel_bytes += n;
        if self.pixel_bytes > MAX_PIXEL_BYTES {
            return Err(Problem::new("This drawing is too big to open: all its pictures together would need more memory than Frameling can use."));
        }
        Ok(())
    }

    fn tileset_rgba(&mut self, ti: usize) -> Res<&Vec<u8>> {
        if !self.tile_rgba.contains_key(&ti) {
            let ts = &self.file.tilesets[ti];
            let t = match &ts.image {
                Some(img) => image_rgba(self.file, img, self.first_palette, false)?,
                None => vec![0u8; ts.tile_width * ts.tile_height * ts.tile_count * 4],
            };
            self.tile_rgba.insert(ti, t);
        }
        Ok(&self.tile_rgba[&ti])
    }

    /// Adds a tileset's tiles on first use; returns its key offset.
    fn use_tileset(&mut self, ti: usize) -> Res<i64> {
        if let Some(b) = self.tile_base.get(&ti) {
            return Ok(*b);
        }
        let base = self.next_key - 1;
        let px = self.tileset_rgba(ti)?.clone();
        let ts = &self.file.tilesets[ti];
        let size = ts.tile_width * ts.tile_height * 4;
        let zero_empty = ts.zero_empty;
        let (tw, th, count) = (ts.tile_width, ts.tile_height, ts.tile_count);
        let tname = plain(&ts.name);
        let tname = if tname.is_empty() { "Tileset".to_string() } else { tname };
        for i in (if zero_empty { 1 } else { 0 })..count {
            let id = uid("p");
            let slice = px.get(i * size..(i + 1) * size).map(|s| s.to_vec()).unwrap_or_else(|| px.get(i * size..).map(|s| s.to_vec()).unwrap_or_default());
            let d = pixel_drawing(&mut self.blobs, &id, Placed { x: 0, y: 0, width: tw, height: th, pixels: slice });
            self.pixel_bytes += size;
            self.drawings.insert(id.clone(), d);
            let key = base + if zero_empty { i as i64 } else { i as i64 + 1 };
            self.new_tiles.push(json!({"key": key, "name": format!("{tname} {i}"), "frames": [{"drawingId": id, "duration": 1}]}));
        }
        self.tile_base.insert(ti, base);
        self.next_key = base + if zero_empty { count.saturating_sub(1) as i64 } else { count as i64 } + 1;
        Ok(base)
    }
}

/// `asepritePieces`. `name` is the file's name without its ending.
pub fn aseprite_pieces(file: &AseFile, name: &str, target: Option<&Target>) -> Res<Pieces> {
    let mut notes: Vec<String> = Vec::new();
    let w = target.map(|t| t.width as usize).unwrap_or(file.width);
    let h = target.map(|t| t.height as usize).unwrap_or(file.height);
    let adding = target.is_some();
    let durs: Vec<u32> = file.frames.iter().map(|f| f.duration).collect();
    let timing = plan_timing(&durs, target.and_then(|t| t.fps));
    if timing.length > MAX_FRAMES {
        return Err(Problem(format!("This drawing would need {} frames, and Frameling's limit is {MAX_FRAMES}.", timing.length)));
    }
    if adding && (file.width != w || file.height != h) {
        notes.push(format!(
            "The Aseprite canvas is {} x {} and this drawing is {w} x {h}, so the picture sits at the top left{}.",
            file.width,
            file.height,
            if file.width > w || file.height > h { " and anything past the edge is cropped" } else { "" }
        ));
    }
    if timing.off > 0 {
        notes.push(format!(
            "Frame timing: Frameling plays at {} fps, and {} of {} frames are held for a slightly different time than in Aseprite (up to {} ms off).",
            num_str(timing.fps),
            timing.off,
            file.frames.len(),
            num_str(round(timing.worst))
        ));
    }

    // The palette at the first frame.
    let first_palette = palette_at(file, 0);
    let mut palette: Option<Value> = None;
    if let Some(fp) = first_palette.filter(|p| !p.is_empty()) {
        let colors = palette_colors(fp);
        if colors.len() > 256 {
            notes.push(format!("The palette has {} colours and Frameling keeps the first 256.", colors.len()));
        }
        let pn = plain(name);
        palette = Some(json!({"name": if pn.is_empty() { "Aseprite palette".to_string() } else { pn }, "colors": colors.into_iter().take(256).collect::<Vec<_>>()}));
    }
    if file.palette_changes {
        notes.push("The palette changes partway through the animation. Each frame was drawn with its own palette, and the first one is kept as the drawing's palette.".into());
    }
    if file.color_profile.is_some_and(|c| c.kind == 2) {
        notes.push("The file has an embedded colour profile. Frameling treats the colours as sRGB.".into());
    }

    let mut folders: Map<String, Value> = Map::new();
    let mut layers: Vec<Value> = Vec::new();
    let mut blend_missing: Vec<(u32, Vec<String>)> = Vec::new();
    let mut flattened: Vec<String> = Vec::new();
    let mut z_indexed = 0usize;
    let mut deep = 0usize;

    // Which cel a layer has at a frame, and where a linked cel's picture really is.
    let mut cel_of: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    for (fi, f) in file.frames.iter().enumerate() {
        for (ci, c) in f.cels.iter().enumerate() {
            cel_of.insert((c.layer, c.frame), (fi, ci));
        }
    }
    let source = |fi: usize, ci: usize| -> (usize, usize) {
        let mut cur = (fi, ci);
        for _ in 0..64 {
            let c = &file.frames[cur.0].cels[cur.1];
            let Some(link) = c.link else { break };
            match cel_of.get(&(c.layer, link)) {
                Some(next) => cur = *next,
                None => break,
            }
        }
        cur
    };
    let cel = |p: (usize, usize)| &file.frames[p.0].cels[p.1];

    // Tiles: the first tileset a tilemap layer uses sets the size; the rest join it when they are the same size.
    let tileset_of = |l: &AseLayer| -> Option<usize> { file.tilesets.iter().position(|t| t.id == l.tileset).or(if (l.tileset as usize) < file.tilesets.len() { Some(l.tileset as usize) } else { None }) };
    let mut tile_w = target.and_then(|t| t.tileset.as_ref()).map(|t| t.tile_width).unwrap_or(0);
    let mut tile_h = target.and_then(|t| t.tileset.as_ref()).map(|t| t.tile_height).unwrap_or(0);
    if tile_w == 0 {
        for l in &file.layers {
            let ts = if l.kind == LAYER_TILEMAP { tileset_of(l).map(|i| &file.tilesets[i]) } else { None };
            if let Some(ts) = ts {
                if ts.tile_width > 0 && ts.tile_height > 0 && layer_has_cels(file, l.index) {
                    tile_w = ts.tile_width;
                    tile_h = ts.tile_height;
                    break;
                }
            }
        }
    }
    // Where tiles start: Aseprite draws a tilemap cel's tiles from the cel's own position, and its tile grid starts at the header's
    // grid x and y. Cels on that grid come across as tiles whether or not it starts at the corner.
    let fits = |l: &AseLayer, ox: i64, oy: i64| -> bool {
        let Some(ts) = tileset_of(l).map(|i| &file.tilesets[i]) else { return false };
        if ts.tile_width != tile_w || ts.tile_height != tile_h {
            return false;
        }
        file.frames.iter().enumerate().filter_map(|(fi, f)| f.cels.iter().position(|c| c.layer == l.index).map(|ci| (fi, ci))).all(|(fi, ci)| {
            let c = cel(source(fi, ci));
            c.tilemap.is_some() && md(c.x as i64 - ox, tile_w as i64) == 0 && md(c.y as i64 - oy, tile_h as i64) == 0
        })
    };
    let mut grid_x: i64 = target.and_then(|t| t.tileset.as_ref()).map(|t| t.grid_x as i64).unwrap_or(0);
    let mut grid_y: i64 = target.and_then(|t| t.tileset.as_ref()).map(|t| t.grid_y as i64).unwrap_or(0);
    if target.and_then(|t| t.tileset.as_ref()).is_none() && tile_w != 0 {
        if let Some(g) = file.grid {
            let gx = md(g.x as i64, tile_w as i64);
            let gy = md(g.y as i64, tile_h as i64);
            if gx != 0 || gy != 0 {
                let maps: Vec<&AseLayer> = file.layers.iter().filter(|l| l.kind == LAYER_TILEMAP && layer_has_cels(file, l.index)).collect();
                if maps.iter().filter(|l| fits(l, gx, gy)).count() > maps.iter().filter(|l| fits(l, 0, 0)).count() {
                    grid_x = gx;
                    grid_y = gy;
                }
            }
        }
    }
    // The first slot starts at the corner, or a little before it when the grid starts after.
    let start_x = if grid_x > 0 { grid_x - tile_w as i64 } else { 0 };
    let start_y = if grid_y > 0 { grid_y - tile_h as i64 } else { 0 };

    let mut b = Build {
        file,
        w,
        h,
        first_palette,
        drawings: Map::new(),
        blobs: Blobs::new(),
        pixel_bytes: 0,
        start_x,
        start_y,
        tile_base: HashMap::new(),
        new_tiles: Vec::new(),
        next_key: target.and_then(|t| t.tileset.as_ref()).map(|t| t.next_key).unwrap_or(1),
        tile_rgba: HashMap::new(),
        scaled_refs: 0,
        cropped_layers: Vec::new(),
    };
    if file.tilesets.iter().any(|t| t.external) {
        notes.push("A tileset is stored in another file that was not found, so its tiles are blank.".into());
    }

    // Folders: every group, inside its parent group's folder. Groups deeper than the folder limit fold into the folder at the limit
    // (hiding, fading and the name carry over).
    let mut stack: Vec<usize> = Vec::new();
    let mut folder_of: HashMap<usize, String> = HashMap::new();

    for l in &file.layers {
        while stack.last().is_some_and(|s| file.layers[*s].level >= l.level) {
            stack.pop();
        }
        // The groups around this one that have folders, and the ones too deep to.
        let held: Vec<usize> = stack.iter().copied().filter(|g| folder_of.contains_key(g)).collect();
        let inner: Vec<usize> = stack.iter().copied().filter(|g| !folder_of.contains_key(g)).collect();
        let lname = plain(&l.name);
        if l.kind == LAYER_GROUP {
            if held.len() < MAX_FOLDER_DEPTH {
                let id = uid("f");
                let mode = blend_for(l.blend);
                if l.blend != 0 && mode.is_none() {
                    note_blend(&mut blend_missing, l.blend, &lname, false);
                }
                let parent = held.last().map(|g| folder_of[g].clone());
                let mut f = Map::new();
                f.insert("id".into(), json!(id));
                f.insert("name".into(), json!(if lname.is_empty() { "Group".to_string() } else { lname.clone() }));
                f.insert("visible".into(), json!(l.visible));
                f.insert("opacity".into(), n(l.opacity as f64 / 255.0));
                if let Some(m) = mode.filter(|m| *m != "normal") {
                    f.insert("blend".into(), json!(m));
                }
                if let Some(p) = parent {
                    f.insert("parent".into(), json!(p));
                }
                folders.insert(id.clone(), Value::Object(f));
                folder_of.insert(l.index, id);
            } else {
                deep += 1;
            }
            stack.push(l.index);
            continue;
        }
        // A layer hides, fades and is named by the groups too deep to be folders.
        let mut visible = l.visible;
        let mut opacity = l.opacity as f64 / 255.0;
        let mut label = if lname.is_empty() { "Layer".to_string() } else { lname.clone() };
        for gi in &inner {
            let g = &file.layers[*gi];
            visible = visible && g.visible;
            opacity *= g.opacity as f64 / 255.0;
            if g.blend != 0 {
                note_blend(&mut blend_missing, g.blend, &plain(&g.name), true);
            }
        }
        if !inner.is_empty() {
            label = format!("{} / {label}", inner.iter().map(|g| plain(&file.layers[*g].name)).collect::<Vec<_>>().join(" / "));
        }
        let folder = held.last().map(|g| folder_of[g].clone());

        let mut base = Map::new();
        base.insert("id".into(), json!(uid("l")));
        base.insert("name".into(), json!(label));
        base.insert("visible".into(), json!(visible));
        base.insert("locked".into(), json!(!l.editable));
        base.insert("opacity".into(), n(opacity));
        if l.reference {
            base.insert("reference".into(), json!(true));
        }
        if let Some(f) = &folder {
            base.insert("folder".into(), json!(f));
        }
        let mode = blend_for(l.blend);
        if l.blend != 0 && mode.is_none() {
            note_blend(&mut blend_missing, l.blend, &label, false);
        }
        let blend = mode.filter(|m| *m != "normal");
        let mut ase = Map::new();
        ase.insert("layer".into(), json!(l.index));
        if l.background {
            ase.insert("background".into(), json!(true));
        }
        if l.blend != 0 {
            ase.insert("blendMode".into(), json!(l.blend));
        }
        if l.lock_movement {
            ase.insert("lockMovement".into(), json!(true));
        }
        if let Some(u) = &l.user_data {
            ase.insert("userData".into(), u.to_json());
        }
        let ext = json!({"aseprite": Value::Object(ase)});
        let finish = |mut base: Map<String, Value>, kind: &str, cels: Vec<Value>| -> Value {
            base.insert("cels".into(), Value::Array(cels));
            base.insert("kind".into(), json!(kind));
            base.insert("pixelSize".into(), json!(1));
            if let Some(m) = blend {
                base.insert("blend".into(), json!(m));
            }
            base.insert("ext".into(), ext.clone());
            Value::Object(base)
        };

        // Which cels this layer has, by frame.
        let per_frame: Vec<Option<(usize, usize)>> = file.frames.iter().enumerate().map(|(fi, f)| f.cels.iter().position(|c| c.layer == l.index).map(|ci| (fi, ci))).collect();
        if per_frame.iter().all(|c| c.is_none()) {
            layers.push(finish(base, if l.kind == LAYER_TILEMAP { "tilemap" } else { "pixel" }, Vec::new()));
            continue;
        }

        // A tilemap layer stays tiles when its tileset fits and every cel sits on the tile grid at full strength.
        let ts_idx = if l.kind == LAYER_TILEMAP { tileset_of(l) } else { None };
        let mut as_tiles = false;
        if l.kind == LAYER_TILEMAP {
            let cels: Vec<&AseCel> = per_frame.iter().flatten().map(|p| cel(source(p.0, p.1))).collect();
            let why = match ts_idx.map(|i| &file.tilesets[i]) {
                None => "its tileset is missing".to_string(),
                Some(ts) => {
                    if tile_w == 0 || ts.tile_width != tile_w || ts.tile_height != tile_h {
                        format!("its tiles are {} x {} and the drawing's tiles are {} x {}", ts.tile_width, ts.tile_height, tile_w, tile_h)
                    } else if cels.iter().any(|c| c.tilemap.is_none() || md(c.x as i64 - grid_x, tile_w as i64) != 0 || md(c.y as i64 - grid_y, tile_h as i64) != 0) {
                        "its tiles don't line up with the tile grid".to_string()
                    } else if cels.iter().any(|c| c.opacity != 255) {
                        "a tile cel is partly see-through".to_string()
                    } else if ts.external {
                        "its tileset is in another file".to_string()
                    } else {
                        String::new()
                    }
                }
            };
            if !why.is_empty() {
                flattened.push(format!("{label} ({why})"));
            }
            as_tiles = why.is_empty();
        }

        let mut made: HashMap<(usize, usize), String> = HashMap::new();
        // One Frameling cel per run of frames that show the same drawing.
        let mut cels: Vec<Value> = Vec::new();
        let mut last_drawing: Option<String> = None;
        for (f, p) in per_frame.iter().enumerate() {
            let Some(p) = p else { continue };
            let c = cel(*p);
            if c.z != 0 {
                z_indexed += 1;
            }
            let src = source(p.0, p.1);
            let drawing_id = match made.get(&src) {
                Some(id) => id.clone(),
                None => {
                    let id = make_drawing(&mut b, cel(src), l, as_tiles, ts_idx, tile_w, tile_h, &label)?;
                    made.insert(src, id.clone());
                    id
                }
            };
            let start = timing.starts[f];
            let length = timing.holds[f];
            let extend = match (cels.last(), &last_drawing) {
                (Some(prev), Some(ld)) => *ld == drawing_id && prev["start"].as_u64().unwrap() as usize + prev["length"].as_u64().unwrap() as usize == start,
                _ => false,
            };
            if extend {
                let prev = cels.last_mut().unwrap();
                let nl = prev["length"].as_u64().unwrap() + length as u64;
                prev["length"] = json!(nl);
            } else {
                cels.push(json!({"id": uid("c"), "start": start, "length": length, "drawingId": drawing_id}));
            }
            last_drawing = Some(drawing_id);
        }
        layers.push(finish(base, if as_tiles { "tilemap" } else { "pixel" }, cels));
    }

    // Tags become clips.
    let mut clips: Vec<Value> = Vec::new();
    let last_frame = file.frames.len() - 1;
    for t in &file.tags {
        let from = (t.from as usize).min(last_frame);
        let to = (t.to as usize).max(from).min(last_frame);
        let (lp, dir, repeat) = tag_play(t.direction, t.repeat);
        let tn = plain(&t.name);
        let mut c = Map::new();
        c.insert("id".into(), json!(uid("k")));
        c.insert("name".into(), json!(if tn.is_empty() { "Tag".to_string() } else { tn }));
        c.insert("start".into(), json!(timing.starts[from]));
        c.insert("end".into(), json!(timing.starts[to] + timing.holds[to] - 1));
        c.insert("loop".into(), json!(lp));
        if let Some(d) = dir {
            c.insert("direction".into(), json!(d));
        }
        if repeat > 1 {
            c.insert("repeat".into(), json!(repeat));
        }
        clips.push(Value::Object(c));
    }

    for (mode, names) in &blend_missing {
        notes.push(format!("Frameling has no \"{}\" blend mode, so {} blend{} normally.", blend_name(*mode), list_of(names), if names.len() == 1 { "s" } else { "" }));
    }
    if !flattened.is_empty() {
        notes.push(format!("Tilemap layers drawn as flat pixels instead of tiles: {}.", flattened.join("; ")));
    }
    if !b.cropped_layers.is_empty() {
        notes.push(format!("Drawing outside the canvas was cropped on: {}.", list_of(&b.cropped_layers)));
    }
    if deep > 0 {
        notes.push(format!(
            "Frameling folders go {MAX_FOLDER_DEPTH} levels deep, so {deep} group{} nested deeper became part of the folder around {} (hiding, fading and the name carry over).",
            if deep == 1 { "" } else { "s" },
            if deep == 1 { "it" } else { "them" }
        ));
    }
    if z_indexed > 0 {
        notes.push(format!("{z_indexed} cel{} a custom stacking order, which is ignored.", if z_indexed == 1 { " has" } else { "s have" }));
    }
    if b.scaled_refs > 0 {
        notes.push(format!("{} scaled reference picture{} resized to the size shown in Aseprite.", b.scaled_refs, if b.scaled_refs == 1 { " was" } else { "s were" }));
    }
    // Slices become Frameling slices on the top pixel layer (a slice that moves between frames keeps a key for each place).
    if !file.slices.is_empty() {
        let top = layers.iter().rposition(|l| l["kind"] == "pixel" && l.get("reference").is_none_or(|r| !r.as_bool().unwrap_or(false)));
        let made: Vec<Value> = file.slices.iter().map(|sl| slice_from(sl, Some(&timing.starts)).0).collect();
        match top {
            Some(i) => layers[i]["slices"] = Value::Array(made),
            None => notes.push(format!(
                "{} slice{} could not be shown because the file has no pixel layer; {} kept in the drawing's notes.",
                file.slices.len(),
                if file.slices.len() == 1 { "" } else { "s" },
                if file.slices.len() == 1 { "it is" } else { "they are" }
            )),
        }
    }
    if file.pixel_width != file.pixel_height {
        notes.push(format!("The pixels are {}:{} in Aseprite and show square here.", file.pixel_width, file.pixel_height));
    }

    let mut ase = Map::new();
    ase.insert("version".into(), json!(1));
    ase.insert("colorDepth".into(), json!(file.depth.bits()));
    if file.depth == Depth::Indexed {
        ase.insert("indexed".into(), json!(true));
        ase.insert("transparentIndex".into(), json!(file.transparent_index));
    }
    if file.pixel_width != file.pixel_height {
        ase.insert("pixelRatio".into(), json!([file.pixel_width, file.pixel_height]));
    }
    if let Some(g) = file.grid {
        ase.insert("grid".into(), json!({"x": g.x, "y": g.y, "width": g.width, "height": g.height}));
    }
    ase.insert("frameDurations".into(), json!(durs));
    let tags: Vec<Value> = file
        .tags
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut o = Map::new();
            o.insert("name".into(), json!(t.name));
            o.insert("from".into(), json!(t.from));
            o.insert("to".into(), json!(t.to));
            o.insert("direction".into(), DIRECTIONS.get(t.direction as usize).map(|d| json!(d)).unwrap_or(json!(t.direction)));
            o.insert("repeat".into(), json!(t.repeat));
            if let Some(c) = clips.get(i) {
                o.insert("clip".into(), c["id"].clone());
            }
            if let Some(c) = t.color {
                o.insert("color".into(), json!(c));
            }
            if let Some(u) = &t.user_data {
                o.insert("userData".into(), u.to_json());
            }
            Value::Object(o)
        })
        .collect();
    ase.insert("tags".into(), Value::Array(tags));
    let slices: Vec<Value> = file
        .slices
        .iter()
        .map(|s| {
            let mut o = Map::new();
            o.insert("name".into(), json!(s.name));
            if s.nine {
                o.insert("nineSlice".into(), json!(true));
            }
            if s.has_pivot {
                o.insert("pivot".into(), json!(true));
            }
            o.insert("keys".into(), Value::Array(s.keys.iter().map(|k| k.to_json()).collect()));
            if let Some(u) = &s.user_data {
                o.insert("userData".into(), u.to_json());
            }
            Value::Object(o)
        })
        .collect();
    ase.insert("slices".into(), Value::Array(slices));
    if let Some(u) = &file.user_data {
        ase.insert("userData".into(), u.to_json());
    }

    // Only the folders some layer sits in (or under).
    let all_folders = Value::Object(folders.clone());
    let kept: Map<String, Value> = folders
        .into_iter()
        .filter(|(id, _)| layers.iter().any(|l| folder_chain(Some(&all_folders), l.get("folder").and_then(Value::as_str)).iter().any(|f| f["id"] == id.as_str())))
        .collect();

    let tiles = (!b.new_tiles.is_empty()).then(|| PieceTiles { tile_width: tile_w, tile_height: tile_h, tiles: std::mem::take(&mut b.new_tiles), next_key: b.next_key, grid_x: grid_x as i32, grid_y: grid_y as i32 });
    Ok(Pieces { width: w, height: h, fps: timing.fps, length: timing.length, layers, folders: kept, drawings: b.drawings, blobs: b.blobs, clips, palette, tiles, ext: Value::Object(ase), notes })
}

/// Makes the Frameling drawing for one cel (the one the link points at), returning its id.
#[allow(clippy::too_many_arguments)]
fn make_drawing(b: &mut Build, c: &AseCel, l: &AseLayer, as_tiles: bool, ts_idx: Option<usize>, tile_w: usize, _tile_h: usize, label: &str) -> Res<String> {
    let file = b.file;
    let (w0, h0) = (b.w, b.h);
    if as_tiles && c.tilemap.is_some() && ts_idx.is_some() {
        let ti = ts_idx.unwrap();
        let tm = c.tilemap.as_ref().unwrap();
        let base_key = b.use_tileset(ti)?;
        let ts = &file.tilesets[ti];
        let tile_h = ts.tile_height;
        let columns = (((w0 as i64 - b.start_x) as f64 / tile_w as f64).ceil() as i64).max(1);
        let rows = (((h0 as i64 - b.start_y) as f64 / tile_h as f64).ceil() as i64).max(1);
        let mut cells = vec![0u32; (columns * rows) as usize];
        let ox = (c.x as i64 - b.start_x) / tile_w as i64;
        let oy = (c.y as i64 - b.start_y) / tile_h as i64;
        for j in 0..tm.height as i64 {
            for i in 0..tm.width as i64 {
                let (col, row) = (ox + i, oy + j);
                if col < 0 || row < 0 || col >= columns || row >= rows {
                    continue;
                }
                let v = tm.tiles[j as usize * tm.width + i as usize];
                let tid = v & tm.id_mask;
                if if ts.zero_empty { tid == 0 } else { tid == tm.id_mask } {
                    continue;
                }
                let key = base_key + if ts.zero_empty { tid as i64 } else { tid as i64 + 1 };
                cells[(row * columns + col) as usize] = (((key as u32) & 0x0fff_ffff) | flags_of(v, tm)) as u32;
            }
        }
        b.grab(cells.len() * 4)?;
        let id = uid("t");
        b.drawings.insert(id.clone(), json!({"id": id, "kind": "tilemap", "columns": columns, "rows": rows, "cells": cells}));
        return Ok(id);
    }
    // Pixels: the cel's own image, or the tiles drawn flat.
    let (mut px, mut w, mut h);
    let (mut x, mut y) = (c.x as i64, c.y as i64);
    if let Some(img) = &c.image {
        w = img.width;
        h = img.height;
        px = image_rgba(file, img, palette_at(file, c.frame), l.background)?;
        // Aseprite draws an indexed background layer opaque, whatever the palette's alpha says.
        if l.background && file.depth == Depth::Indexed {
            for i in (3..px.len()).step_by(4) {
                px[i] = 255;
            }
        }
    } else if let Some(t) = &c.tilemap {
        let tsx = ts_idx;
        let (tw, th) = tsx.map(|i| (file.tilesets[i].tile_width, file.tilesets[i].tile_height)).unwrap_or((1, 1));
        w = t.width * tw;
        h = t.height * th;
        b.grab(w * h * 4)?;
        px = vec![0u8; w * h * 4];
        if let Some(ti) = tsx {
            let all = b.tileset_rgba(ti)?.clone();
            let ts = &file.tilesets[ti];
            let size = tw * th * 4;
            for j in 0..t.height {
                for i in 0..t.width {
                    let v = t.tiles[j * t.width + i];
                    let tid = v & t.id_mask;
                    if if ts.zero_empty { tid == 0 } else { tid == t.id_mask } {
                        continue;
                    }
                    if tid as usize >= ts.tile_count {
                        continue;
                    }
                    blit_tile(&mut px, w, &all[tid as usize * size..(tid as usize + 1) * size], tw, th, flags_of(v, t), i * tw, j * th);
                }
            }
        }
    } else {
        w = 0;
        h = 0;
        px = Vec::new();
    }
    if let Some(e) = c.extra {
        if w > 0 && h > 0 && l.reference {
            let ew = round(e.width).max(1.0) as usize;
            let eh = round(e.height).max(1.0) as usize;
            if (ew != w || eh != h) && ew * eh <= 64_000_000 {
                px = scale_rgba(&px, w, h, ew, eh);
                w = ew;
                h = eh;
                x = round(e.x) as i64;
                y = round(e.y) as i64;
                b.scaled_refs += 1;
            }
        }
    }
    // The drawing holds just the cel's own bounds (cut to the canvas and to what is painted).
    let (placed, cropped) = place_cel(&px, w, h, x, y, c.opacity, w0, h0);
    b.grab(placed.pixels.len())?;
    let id = uid("p");
    let d = pixel_drawing(&mut b.blobs, &id, placed);
    if cropped && !b.cropped_layers.iter().any(|n| n == label) {
        b.cropped_layers.push(label.to_string());
    }
    b.drawings.insert(id.clone(), d);
    Ok(id)
}

/// A whole new document from an Aseprite file.
pub fn aseprite_doc(file: &AseFile, name: &str) -> Res<Made> {
    let p = aseprite_pieces(file, name, None)?;
    let mut doc = new_doc(&NewDoc { name: name.to_string(), width: p.width as f64, height: p.height as f64, fps: p.fps, length: p.length as f64, background: None, pixel_size: None });
    doc["layers"] = Value::Array(p.layers);
    doc["drawings"] = Value::Object(p.drawings);
    doc["clips"] = Value::Array(p.clips);
    if !p.folders.is_empty() {
        doc["folders"] = Value::Object(p.folders);
    }
    if let Some(pal) = p.palette {
        doc["palette"] = pal;
    }
    if let Some(t) = p.tiles {
        doc["tileset"] = tileset_value(&t);
    }
    doc["ext"] = json!({"aseprite": p.ext});
    Ok(Made { doc, blobs: p.blobs, notes: p.notes })
}

fn tileset_value(t: &PieceTiles) -> Value {
    let mut o = Map::new();
    o.insert("tileWidth".into(), json!(t.tile_width));
    o.insert("tileHeight".into(), json!(t.tile_height));
    o.insert("tiles".into(), Value::Array(t.tiles.clone()));
    o.insert("nextKey".into(), json!(t.next_key));
    if t.grid_x != 0 {
        o.insert("gridX".into(), json!(t.grid_x));
    }
    if t.grid_y != 0 {
        o.insert("gridY".into(), json!(t.grid_y));
    }
    Value::Object(o)
}

/// Adds the pieces to a draft of an open document (layers go on top; the length grows to fit; the palette is added to). The pieces'
/// bytes go into the store's blobs with the caller.
pub fn merge_pieces(d: &mut Draft, p: &Pieces, name: &str) {
    use fl_doc::path;
    let push_all = |d: &mut Draft, key: &str, items: &[Value]| {
        if let Some(Value::Array(a)) = d.at(&path![key]) {
            a.extend(items.iter().cloned());
        }
    };
    push_all(d, "layers", &p.layers);
    if let Some(Value::Object(o)) = d.at(&path!["drawings"]) {
        for (k, v) in &p.drawings {
            o.insert(k.clone(), v.clone());
        }
    }
    if !p.folders.is_empty() {
        let mut merged = d.get(&path!["folders"]).and_then(Value::as_object).cloned().unwrap_or_default();
        for (k, v) in &p.folders {
            merged.insert(k.clone(), v.clone());
        }
        d.set(&path![], "folders", Value::Object(merged));
    }
    push_all(d, "clips", &p.clips);
    let length = d.get(&path!["length"]).and_then(Value::as_f64).unwrap_or(0.0);
    d.set(&path![], "length", n(length.max((MAX_FRAMES).min(p.length) as f64)));
    if let Some(t) = &p.tiles {
        let mut ts = d.get(&path!["tileset"]).cloned().unwrap_or_else(|| {
            let mut v = tileset_value(&PieceTiles { tile_width: t.tile_width, tile_height: t.tile_height, tiles: Vec::new(), next_key: 1, grid_x: t.grid_x, grid_y: t.grid_y });
            v.as_object_mut().unwrap().insert("tiles".into(), json!([]));
            v
        });
        if let Some(a) = ts["tiles"].as_array_mut() {
            a.extend(t.tiles.iter().cloned());
        }
        let nk = ts["nextKey"].as_i64().unwrap_or(1).max(t.next_key);
        ts["nextKey"] = json!(nk);
        d.set(&path![], "tileset", ts);
    }
    if let Some(pal) = &p.palette {
        let existing = d.get(&path!["palette"]).cloned();
        let have: Vec<String> = existing.as_ref().and_then(|e| e["colors"].as_array()).map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default();
        let seen: Vec<String> = have.iter().map(|c| c.to_lowercase()).collect();
        let add: Vec<String> = pal["colors"].as_array().unwrap().iter().filter_map(|c| c.as_str()).filter(|c| !seen.contains(&c.to_lowercase())).map(String::from).collect();
        if !add.is_empty() || existing.is_none() {
            let mut colors = have;
            colors.extend(add);
            colors.truncate(256);
            let mut o = Map::new();
            o.insert("name".into(), existing.as_ref().and_then(|e| e.get("name").cloned()).unwrap_or_else(|| pal["name"].clone()));
            o.insert("colors".into(), json!(colors));
            if let Some(r) = existing.as_ref().and_then(|e| e.get("ramps")) {
                o.insert("ramps".into(), r.clone());
            }
            d.set(&path![], "palette", Value::Object(o));
        }
    }
    let pn = plain(name);
    let safe: String = pn.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' }).collect();
    let safe: String = safe.chars().take(60).collect();
    let key = format!("aseprite:{}", if safe.is_empty() { "file" } else { &safe });
    let mut ext = d.get(&path!["ext"]).and_then(Value::as_object).cloned().unwrap_or_default();
    ext.insert(key, p.ext.clone());
    d.set(&path![], "ext", Value::Object(ext));
}
