//! From a picture and the choices about it to a pixel sprite, then a new document or layers and boards added to the open one, in one of
//! the four ways (`src/pixel/import/build.ts`). Plain data in and out.

use super::slicing::*;
use crate::aseprite::convert::{MAX_FRAMES, Timing, plan_timing};
use crate::common::{NewDoc, Placed, Problem, Res, new_doc, pixel_drawing, plain, round, trim_pixels};
use crate::picture::Picture;
use fl_doc::boards::{NewBoard, add_artboard, ensure_artboards};
use fl_doc::doc::{new_pixel_layer, uid};
use fl_format::blobs::Blobs;
use fl_format::load::js::n;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub const DEFAULT_FPS: f64 = 12.0;
const MAX_SIDE: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub enum Cutting {
    Whole,
    Grid(GridSpec),
    Auto(AutoSpec),
}

#[derive(Clone, Debug)]
pub struct CutOptions {
    pub cutting: Cutting,
    pub order: CellOrder,
    pub align: Align,
    /// Leave out cells with nothing in them (the empty end of a grid).
    pub skip_blank: bool,
}

pub fn default_cut() -> CutOptions {
    CutOptions { cutting: Cutting::Whole, order: CellOrder::Rows, align: Align::Bottom, skip_blank: true }
}

#[derive(Clone, Debug)]
pub struct SpriteFrame {
    pub image: RawImage,
    /// Milliseconds, when the file says.
    pub delay: Option<f64>,
    pub name: Option<String>,
    /// The row of the picture it came from.
    pub row: i64,
}

#[derive(Clone, Debug)]
pub struct SheetTag {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub lp: bool,
    pub direction: Option<String>,
    pub repeat: Option<u32>,
}

/// The result of cutting: equal-sized frames, and what came along with them.
#[derive(Clone, Debug)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub frames: Vec<SpriteFrame>,
    pub tags: Vec<SheetTag>,
    /// Frame numbers grouped by the row (or tag) they came from, for "a sprite for each row".
    pub groups: Vec<(String, Vec<usize>)>,
    pub notes: Vec<String>,
}

/// Cuts a picture into the frames of a sprite. A GIF's frames are taken as they are.
pub fn cut_picture(pic: &Picture, o: &CutOptions) -> Sprite {
    let mut notes = pic.notes.clone();
    if pic.width > MAX_SIDE || pic.height > MAX_SIDE {
        notes.push(format!("The picture is {} x {}, which is very big for pixel art.", pic.width, pic.height));
    }
    let whole_sprite = |notes: Vec<String>| -> Sprite {
        let frames: Vec<SpriteFrame> = pic.frames.iter().enumerate().map(|(i, f)| SpriteFrame { image: RawImage { width: pic.width, height: pic.height, pixels: f.pixels.clone() }, delay: f.delay.filter(|d| *d != 0.0), name: None, row: i as i64 }).collect();
        let groups = (0..frames.len()).map(|i| (format!("Frame {}", i + 1), vec![i])).collect();
        Sprite { width: pic.width, height: pic.height, frames, tags: Vec::new(), groups, notes }
    };
    if o.cutting == Cutting::Whole || pic.frames.len() > 1 {
        return whole_sprite(notes);
    }
    let img = RawImage { width: pic.width, height: pic.height, pixels: pic.frames[0].pixels.clone() };
    let mut cells = match &o.cutting {
        Cutting::Grid(g) => grid_cells(img.width, img.height, g),
        Cutting::Auto(a) => auto_cells(&img, a),
        Cutting::Whole => unreachable!(),
    };
    cells = order_cells(cells, o.order);
    if cells.is_empty() {
        notes.push("No cells to cut with these settings.".into());
        return Sprite { frames: Vec::new(), groups: Vec::new(), ..whole_sprite(notes) };
    }
    let mut pieces: Vec<RawImage> = cells.iter().map(|c| {
        let cut = cut_cell(&img, c);
        if c.rotated { unrotate(&cut) } else { cut }
    }).collect();
    let keep: Vec<usize> = (0..pieces.len()).filter(|i| !(o.skip_blank && is_blank(&pieces[*i]))).collect();
    if keep.len() < cells.len() {
        let dropped = cells.len() - keep.len();
        notes.push(format!("{dropped} empty {} left out.", if dropped == 1 { "cell was" } else { "cells were" }));
        cells = keep.iter().map(|k| cells[*k].clone()).collect();
        pieces = keep.iter().map(|k| pieces[*k].clone()).collect();
    }
    // Frames cut down by a packing tool go back on the full frame they came from.
    let sourced = cells.iter().any(|c| c.source.is_some());
    let (frames, width, height);
    if sourced {
        width = cells.iter().enumerate().map(|(i, c)| c.source.map(|s| s.0 as usize).unwrap_or(pieces[i].width)).max().unwrap_or(1).max(1);
        height = cells.iter().enumerate().map(|(i, c)| c.source.map(|s| s.1 as usize).unwrap_or(pieces[i].height)).max().unwrap_or(1).max(1);
        frames = pieces.iter().enumerate().map(|(i, p)| place_at(p, width, height, cells[i].offset.unwrap_or((0, 0)))).collect::<Vec<_>>();
    } else {
        let mut sizes: Vec<(usize, usize)> = pieces.iter().map(|p| (p.width, p.height)).collect();
        sizes.sort();
        sizes.dedup();
        if sizes.len() > 1 {
            notes.push(format!(
                "The cells are not all the same size, so smaller ones sit on a frame as big as the biggest ({}).",
                match o.align { Align::Bottom => "bottom middle", Align::Centre => "middle", Align::TopLeft => "top left" }
            ));
        }
        frames = on_equal_frames(pieces, o.align);
        width = frames[0].width;
        height = frames[0].height;
    }
    let mut sprite = Sprite {
        width,
        height,
        frames: frames.into_iter().enumerate().map(|(i, image)| SpriteFrame { image, row: cells[i].row, delay: cells[i].delay.filter(|d| *d != 0.0), name: cells[i].name.clone() }).collect(),
        tags: Vec::new(),
        groups: Vec::new(),
        notes,
    };
    sprite.groups = groups_of(&sprite);
    sprite
}

fn place_at(img: &RawImage, w: usize, h: usize, at: (i64, i64)) -> RawImage {
    let mut out = vec![0u8; w * h * 4];
    for y in 0..img.height {
        let ty = y as i64 + at.1;
        if ty < 0 || ty >= h as i64 {
            continue;
        }
        for x in 0..img.width {
            let tx = x as i64 + at.0;
            if tx < 0 || tx >= w as i64 {
                continue;
            }
            let (s, o) = ((y * img.width + x) * 4, (ty as usize * w + tx as usize) * 4);
            out[o..o + 4].copy_from_slice(&img.pixels[s..s + 4]);
        }
    }
    RawImage { width: w, height: h, pixels: out }
}

/// Which frames go together as one sprite: a row of the picture.
fn groups_of(s: &Sprite) -> Vec<(String, Vec<usize>)> {
    let mut rows: Vec<(i64, Vec<usize>)> = Vec::new();
    for (i, f) in s.frames.iter().enumerate() {
        match rows.iter_mut().find(|r| r.0 == f.row) {
            Some(r) => r.1.push(i),
            None => rows.push((f.row, vec![i])),
        }
    }
    rows.sort_by_key(|r| r.0);
    rows.into_iter().enumerate().map(|(n, r)| (format!("Row {}", n + 1), r.1)).collect()
}

// ---------------------------------------------------------------- timing and colours

/// How the frames' delays become a frame rate and how long each frame is held.
pub fn timing_of(frames: &[SpriteFrame], fixed_fps: Option<f64>) -> Timing {
    let count = frames.len();
    if !frames.iter().any(|f| f.delay.is_some()) {
        // No delays at all: one tick each at the chosen rate.
        return Timing { fps: fixed_fps.unwrap_or(DEFAULT_FPS), starts: (0..count).collect(), holds: vec![1; count], length: count.max(1), off: 0, worst: 0.0 };
    }
    let fallback = round(1000.0 / fixed_fps.unwrap_or(DEFAULT_FPS));
    let durs: Vec<u32> = frames.iter().map(|f| f.delay.unwrap_or(fallback) as u32).collect();
    plan_timing(&durs, fixed_fps)
}

/// The frames the colours are taken from: a long animation has few new colours after the first frames, so a sample is enough.
pub fn sampled_frames(frames: &[SpriteFrame]) -> Vec<&SpriteFrame> {
    if frames.len() > 64 {
        let step = (frames.len() as f64 / 64.0).ceil() as usize;
        frames.iter().enumerate().filter(|(i, _)| i % step == 0).map(|(_, f)| f).collect()
    } else {
        frames.iter().collect()
    }
}

/// Palette colours of a sprite: every solid colour it uses (up to 256, the most used kept). None for no colours. A picture with more
/// colours than that keeps the 256 most used (today's picker also merges close colours; that is not ported yet).
pub fn sprite_palette(s: &Sprite, name: &str) -> Option<Value> {
    let mut counts: HashMap<u32, u64> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    for f in sampled_frames(&s.frames) {
        for p in f.image.pixels.chunks_exact(4) {
            if p[3] < 128 {
                continue;
            }
            let k = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
            let e = counts.entry(k).or_insert_with(|| {
                order.push(k);
                0
            });
            *e += 1;
        }
    }
    if order.is_empty() {
        return None;
    }
    let mut keys = order.clone();
    if keys.len() > 256 {
        keys.sort_by(|a, b| counts[b].cmp(&counts[a]));
        keys.truncate(256);
    }
    let sorted = fl_pixel::palette_io::sort_for_ramps(&keys);
    Some(json!({"name": name, "colors": sorted.iter().map(|k| format!("#{:02x}{:02x}{:02x}", (k >> 16) & 255, (k >> 8) & 255, k & 255)).collect::<Vec<_>>()}))
}

/// How many different solid colours the frames use (counting stops at `cap`).
pub fn colour_count(s: &Sprite, cap: usize) -> usize {
    let mut seen = std::collections::HashSet::new();
    for f in sampled_frames(&s.frames) {
        for p in f.image.pixels.chunks_exact(4) {
            if p[3] < 128 {
                continue;
            }
            seen.insert((p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32);
            if seen.len() >= cap {
                return cap;
            }
        }
    }
    seen.len()
}

/// Adds the colours not there yet to a palette, keeping what is there (to 256).
pub fn merge_palette(have: Option<&Value>, add: &Value) -> Value {
    let mut colors: Vec<String> = have.and_then(|h| h["colors"].as_array()).map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default();
    let seen: Vec<String> = colors.iter().map(|c| c.to_lowercase()).collect();
    for c in add["colors"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !seen.contains(&c.to_lowercase()) {
            colors.push(c.to_string());
        }
    }
    colors.truncate(256);
    let mut o = have.and_then(Value::as_object).cloned().unwrap_or_else(|| {
        let mut m = Map::new();
        m.insert("name".into(), add["name"].clone());
        m
    });
    o.insert("colors".into(), json!(colors));
    Value::Object(o)
}

// ---------------------------------------------------------------- building

#[derive(Clone, Debug)]
pub struct BuildOptions {
    /// "picture", "animation", "boards" or "sheet".
    pub way: String,
    pub name: String,
    /// Sheet: a sprite for each row (its cells are its frames), or for each cell.
    pub rows_as_sprites: bool,
    /// Put the picture's colours in the palette.
    pub palette: bool,
    /// The colours already picked for that. `Some(None)` means the picture has none to take; None means pick them here.
    pub colours: Option<Option<Value>>,
    /// A new drawing plays at this rate (None = the one that fits the frames' delays best).
    pub fps: Option<f64>,
}

impl BuildOptions {
    pub fn new(way: &str, name: &str) -> BuildOptions {
        BuildOptions { way: way.into(), name: name.into(), rows_as_sprites: false, palette: false, colours: None, fps: None }
    }
}

/// Adds a drawing holding only the painted block of a whole-grid picture (what the app keeps in memory and saves).
fn drawing_of(doc: &mut Value, blobs: &mut Blobs, img: &RawImage) -> String {
    let t = trim_pixels(img.pixels.clone(), img.width, img.height, 0, 0);
    let id = uid("p");
    let d = pixel_drawing(blobs, &id, t);
    doc["drawings"].as_object_mut().unwrap().insert(id.clone(), d);
    id
}

fn same_image(a: &RawImage, b: &RawImage) -> bool {
    a.width == b.width && a.height == b.height && a.pixels == b.pixels
}

/// Lays frames on a layer, one cel each, holding each for its `holds`. Equal neighbours share a drawing.
#[allow(clippy::too_many_arguments)]
fn lay_frames(doc: &mut Value, blobs: &mut Blobs, layer: &mut Value, frames: &[&SpriteFrame], starts: &[usize], holds: &[usize], from: usize, canvas: (usize, usize), place: &dyn Fn(&RawImage) -> RawImage) {
    let mut prev: Option<(String, RawImage)> = None;
    for (i, f) in frames.iter().enumerate() {
        let img = place(&f.image);
        let id = match &prev {
            Some((pid, pimg)) if same_image(pimg, &img) => pid.clone(),
            _ => drawing_of(doc, blobs, &RawImage { width: canvas.0, height: canvas.1, pixels: img.pixels.clone() }),
        };
        let start = from + starts[i];
        let cels = layer["cels"].as_array_mut().unwrap();
        let extend = cels.last().is_some_and(|l| l["drawingId"] == id.as_str() && l["start"].as_u64().unwrap() as usize + l["length"].as_u64().unwrap() as usize == start);
        if extend {
            let last = cels.last_mut().unwrap();
            last["length"] = json!(last["length"].as_u64().unwrap() + holds[i] as u64);
        } else {
            cels.push(json!({"id": uid("c"), "start": start, "length": holds[i], "drawingId": id}));
        }
        prev = Some((id, img));
    }
}

fn clip_of(name: &str, start: usize, end: usize, lp: bool, extra: &[(&str, Value)]) -> Value {
    let mut c = Map::new();
    c.insert("id".into(), json!(uid("k")));
    c.insert("name".into(), json!(name));
    c.insert("start".into(), json!(start));
    c.insert("end".into(), json!(end));
    c.insert("loop".into(), json!(lp));
    for (k, v) in extra {
        c.insert(k.to_string(), v.clone());
    }
    Value::Object(c)
}

/// Clips for the tags of a sprite laid on a timeline from `from`.
fn tag_clips(s: &Sprite, starts: &[usize], holds: &[usize], from: usize) -> Vec<Value> {
    s.tags
        .iter()
        .map(|t| {
            let mut extra: Vec<(&str, Value)> = Vec::new();
            if let Some(d) = &t.direction {
                extra.push(("direction", json!(d)));
            }
            if let Some(r) = t.repeat.filter(|r| *r != 0) {
                extra.push(("repeat", json!(r)));
            }
            clip_of(&t.name, from + starts[t.from], from + starts[t.to] + holds[t.to] - 1, t.lp, &extra)
        })
        .collect()
}

fn name_for(s: &str) -> String {
    plain(s).chars().take(80).collect()
}

struct Board {
    content: Value,
    length: usize,
}

/// One frame's worth of a board: its own layer, drawings and a clip when it has several frames.
fn board_content(doc: &mut Value, blobs: &mut Blobs, s: &Sprite, ids: &[usize], label: &str, with_clip: bool, fps: f64) -> Board {
    let mut layer = new_pixel_layer("Sprite", 1.0);
    let frames: Vec<&SpriteFrame> = ids.iter().map(|i| &s.frames[*i]).collect();
    let owned: Vec<SpriteFrame> = frames.iter().map(|f| (*f).clone()).collect();
    let t = timing_of(&owned, Some(fps));
    let holds: Vec<usize> = if frames.len() > 1 && with_clip { t.holds.clone() } else { vec![1; frames.len()] };
    let starts: Vec<usize> = (0..holds.len()).map(|i| holds[..i].iter().sum()).collect();
    let length = holds.iter().sum::<usize>().max(1);
    lay_frames(doc, blobs, &mut layer, &frames, &starts, &holds, 0, (s.width, s.height), &|x| x.clone());
    let clips = if with_clip && frames.len() > 1 {
        let l = name_for(label);
        vec![clip_of(if l.is_empty() { "idle" } else { &l }, 0, length - 1, true, &[])]
    } else {
        Vec::new()
    };
    Board { content: json!({"width": s.width, "height": s.height, "background": null, "length": length, "layers": [layer], "clips": clips, "markers": []}), length }
}

/// A board's content on a shared stack: the picture it made goes on the stack's layer `into`, and it holds no layers.
fn on_stack(mut c: Value, into: &str) -> Value {
    let cels = c["layers"][0]["cels"].clone();
    c["layers"] = json!([]);
    c["cels"] = json!({ into: cels });
    c
}

fn set_board_content(doc: &mut Value, id: &str, content: Value) {
    if let Some(a) = doc["artboards"].as_array_mut().and_then(|l| l.iter_mut().find(|b| b["id"] == id)) {
        a["content"] = content;
    }
}

fn board_spec(name: &str, w: usize, h: usize, length: usize) -> NewBoard {
    NewBoard { name: Some(name.to_string()), width: Some(w as f64), height: Some(h as f64), background: Some(None), length: Some(length as f64), fps: None, x: None, y: None }
}

/// A new document: the sprite in one of the four ways.
pub fn sprite_doc(s: &Sprite, o: &BuildOptions) -> Res<(Value, Blobs, Vec<String>)> {
    let mut notes = s.notes.clone();
    if s.frames.is_empty() {
        return Err(Problem::new("There is nothing to import."));
    }
    let way = o.way.as_str();
    let timing = timing_of(&s.frames, o.fps);
    let mut doc = new_doc(&NewDoc { name: o.name.clone(), width: s.width as f64, height: s.height as f64, fps: timing.fps, length: 1.0, background: None, pixel_size: Some(1.0) });
    let mut blobs = Blobs::new();
    let mut layer = doc["layers"][0].clone();
    layer["name"] = json!("Sprite");
    doc["sprite"] = json!({"way": way});
    let all: Vec<&SpriteFrame> = s.frames.iter().collect();
    let place = |x: &RawImage| x.clone();
    let dim = (s.width, s.height);
    match way {
        "picture" => {
            lay_frames(&mut doc, &mut blobs, &mut layer, &all[..1], &[0], &[1], 0, dim, &place);
            doc["layers"] = json!([layer]);
            doc["length"] = json!(1);
            if s.frames.len() > 1 {
                notes.push("Only the first picture was used.".into());
            }
        }
        "animation" => {
            lay_frames(&mut doc, &mut blobs, &mut layer, &all, &timing.starts, &timing.holds, 0, dim, &place);
            doc["layers"] = json!([layer]);
            doc["length"] = json!(timing.length.max(1));
            let mut clips = tag_clips(s, &timing.starts, &timing.holds, 0);
            if clips.is_empty() && s.frames.len() > 1 {
                clips = vec![clip_of("idle", 0, timing.length.max(1) - 1, true, &[])];
            }
            doc["clips"] = Value::Array(clips);
        }
        "boards" => {
            ensure_artboards(&mut doc);
            // Boards play one frame each, so the frame rate is the one that fits the delays best.
            let first = board_content(&mut doc, &mut blobs, s, &[0], "Frame 1", false, timing.fps);
            doc["layers"] = first.content["layers"].clone();
            // Frames on boards share one stack of layers: each board holds only its own picture on them.
            doc["sharedLayers"] = json!(true);
            doc["artboards"][0]["name"] = json!("Frame 1");
            let stack = doc["layers"][0]["id"].as_str().unwrap_or("").to_string();
            for i in 1..s.frames.len() {
                let id = add_artboard(&mut doc, &board_spec(&format!("Frame {}", i + 1), s.width, s.height, 1));
                let made = board_content(&mut doc, &mut blobs, s, &[i], &format!("Frame {}", i + 1), false, timing.fps);
                set_board_content(&mut doc, &id, on_stack(made.content, &stack));
            }
            doc["length"] = json!(1);
            doc["clips"] = json!([]);
        }
        _ => {
            let groups: Vec<(String, Vec<usize>)> = if o.rows_as_sprites { s.groups.clone() } else { s.frames.iter().enumerate().map(|(i, f)| (f.name.clone().unwrap_or_else(|| format!("Sprite {}", i + 1)), vec![i])).collect() };
            ensure_artboards(&mut doc);
            let names: Vec<String> = groups.iter().enumerate().map(|(i, g)| { let n = name_for(&g.0); if n.is_empty() { format!("Sprite {}", i + 1) } else { n } }).collect();
            for (i, g) in groups.iter().enumerate() {
                let made = board_content(&mut doc, &mut blobs, s, &g.1, &names[i], true, timing.fps);
                if i == 0 {
                    doc["layers"] = made.content["layers"].clone();
                    doc["length"] = json!(made.length);
                    doc["clips"] = made.content["clips"].clone();
                    doc["artboards"][0]["name"] = json!(names[0]);
                } else {
                    let id = add_artboard(&mut doc, &board_spec(&names[i], s.width, s.height, made.length));
                    set_board_content(&mut doc, &id, made.content);
                }
            }
        }
    }
    if o.palette {
        let p = match &o.colours {
            Some(c) => c.clone(),
            None => sprite_palette(s, &o.name),
        };
        if let Some(p) = p {
            doc["palette"] = p;
        }
    }
    if doc["length"].as_u64().unwrap_or(0) as usize > MAX_FRAMES {
        doc["length"] = json!(MAX_FRAMES);
    }
    Ok((doc, blobs, notes))
}

/// Adds a sprite to an open document (a plain value): `picture` and `animation` make a new layer on the open board from frame `from`,
/// `boards` and `sheet` add boards. Pixels that fall outside the stage are cut off. Returns what to tell.
pub fn sprite_into(doc: &mut Value, blobs: &mut Blobs, s: &Sprite, o: &BuildOptions, from: usize) -> Vec<String> {
    let mut notes = s.notes.clone();
    if s.frames.is_empty() {
        return notes;
    }
    let way = o.way.as_str();
    let fps = doc["fps"].as_f64().unwrap_or(DEFAULT_FPS);
    if way == "boards" || way == "sheet" {
        let groups: Vec<(String, Vec<usize>)> = if way == "boards" {
            (0..s.frames.len()).map(|i| (format!("{} {}", o.name, i + 1), vec![i])).collect()
        } else if o.rows_as_sprites {
            s.groups.iter().map(|g| (format!("{} {}", o.name, g.0), g.1.clone())).collect()
        } else {
            s.frames.iter().enumerate().map(|(i, f)| (f.name.clone().unwrap_or_else(|| format!("{} {}", o.name, i + 1)), vec![i])).collect()
        };
        ensure_artboards(doc);
        // Boards of a drawing that shares one stack of layers draw on it: on its pixel layer of the same size, or a new one.
        let mut into: Option<String> = None;
        if doc.get("sharedLayers").is_some_and(|v| !v.is_null()) {
            let found = doc["layers"].as_array().and_then(|l| l.iter().find(|l| l["kind"] == "pixel" && l["pixelSize"] == 1)).map(|l| l["id"].as_str().unwrap_or("").to_string());
            let id = match found {
                Some(id) => id,
                None => {
                    let t = new_pixel_layer("Imported", 1.0);
                    let id = t["id"].as_str().unwrap_or("").to_string();
                    doc["layers"].as_array_mut().unwrap().push(t);
                    id
                }
            };
            into = Some(id);
        }
        for g in &groups {
            let made = board_content(doc, blobs, s, &g.1, &g.0, way == "sheet", fps);
            let id = add_artboard(doc, &board_spec(&name_for(&g.0), s.width, s.height, made.length));
            set_board_content(doc, &id, match &into { Some(i) => on_stack(made.content, i), None => made.content });
        }
        return notes;
    }
    let ps = doc["layers"].as_array().and_then(|l| l.iter().find(|l| l["kind"] == "pixel")).and_then(|l| l["pixelSize"].as_f64()).unwrap_or(1.0);
    let cw = ((doc["width"].as_f64().unwrap_or(1.0) / ps).round().max(1.0)) as usize;
    let ch = ((doc["height"].as_f64().unwrap_or(1.0) / ps).round().max(1.0)) as usize;
    let nm = name_for(&o.name);
    let mut layer = new_pixel_layer(if nm.is_empty() { "Imported" } else { &nm }, ps);
    let frames: Vec<&SpriteFrame> = if way == "picture" { s.frames.iter().take(1).collect() } else { s.frames.iter().collect() };
    let owned: Vec<SpriteFrame> = frames.iter().map(|f| (*f).clone()).collect();
    let t = timing_of(&owned, Some(fps));
    let holds = if way == "picture" { vec![1] } else { t.holds.clone() };
    let starts = if way == "picture" { vec![0] } else { t.starts.clone() };
    let place = move |img: &RawImage| place_at(img, cw, ch, ((cw as i64 - img.width as i64).div_euclid(2), (ch as i64 - img.height as i64).div_euclid(2)));
    lay_frames(doc, blobs, &mut layer, &frames, &starts, &holds, from, (cw, ch), &place);
    if s.width > cw || s.height > ch {
        notes.push(format!("The picture is bigger than the stage ({} x {} against {cw} x {ch}), so the edges were cut off.", s.width, s.height));
    }
    let end = from + starts.last().copied().unwrap_or(0) + holds.last().copied().unwrap_or(1);
    if way == "animation" {
        let extra = tag_clips(&Sprite { frames: owned, ..s.clone() }, &starts, &holds, from);
        doc["clips"].as_array_mut().unwrap().extend(extra);
    }
    doc["layers"].as_array_mut().unwrap().push(layer);
    let len = doc["length"].as_f64().unwrap_or(1.0);
    doc["length"] = n(MAX_FRAMES.min(len.max(end as f64) as usize) as f64);
    if o.palette {
        let p = match &o.colours {
            Some(c) => c.clone(),
            None => sprite_palette(s, &o.name),
        };
        if let Some(p) = p {
            let have = doc.get("palette").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| fl_pixel::palette::starter_palette().to_json());
            doc["palette"] = merge_palette(Some(&have), &p);
        }
    }
    notes
}

pub fn _placed_unused(_p: Placed) {}
