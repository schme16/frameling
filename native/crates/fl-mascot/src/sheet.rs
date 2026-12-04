//! A mascot's Frameling document turned into the sprite sheet and the frame list the app plays.
//!
//! One animation per clip, walking the artboards in their order and each artboard's clips in theirs (a document without
//! artboards is one board). One sheet frame per different combination of drawings, laid out left to right, row after row,
//! in the order they are first used across every board. A frame lasts as long as its cels stay the same, so an exposure of
//! 50 frames at 100 fps is one 500 ms frame. A board with no clips is one looping animation named after the artboard, and
//! a document with neither is "idle". Only pixel layers are drawn.

use std::collections::{HashMap, HashSet};

use fl_doc::boards::{artboard_doc, artboards_of, has_artboards};
use fl_doc::doc::cel_at;
use fl_doc::folders::{TreeNode, folder_chain, layer_tree};
use fl_doc::jv::{f, f_or, list, s, s_or_empty, truthy};
use fl_doc::pose::cel_offset_at;
use fl_doc::tiles::edit::grid_pixels;
use fl_format::load::Blobs;
use serde_json::{Map, Value, json};

use crate::image::{Img, js_round, mix};

/// Frames per row in the built sheet.
pub const SHEET_COLUMNS: usize = 8;

pub struct BuiltSheet {
    pub image: Img,
    /// The frame list: `{frameW, frameH, anims: {name: {loop, frames: [{x, y, ms}]}}}`.
    pub meta: Value,
    /// Things that were skipped, in plain words.
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------- the pure parts

/// A clip as the builder reads it: frames `start` to `end` inclusive.
#[derive(Clone, Debug, PartialEq)]
pub struct PlainClip {
    pub name: String,
    pub start: i64,
    pub end: i64,
    pub looping: bool,
}

/// The animations on one board. A board with one clip across all of it is one animation named after the artboard (when
/// the file has artboards), so renaming an artboard or duplicating it does what it looks like. A board with no clip is one
/// looping animation named after it.
pub fn clips_of(board: &Value, board_name: &str, named: bool) -> Vec<PlainClip> {
    let length = f_or(board, "length", 1.0) as i64;
    let clips: Vec<PlainClip> = list(board, "clips")
        .iter()
        .map(|c| PlainClip { name: s_or_empty(c, "name").to_string(), start: f_or(c, "start", 0.0) as i64, end: f_or(c, "end", 0.0) as i64, looping: truthy(c.get("loop")) })
        .collect();
    if clips.is_empty() {
        return vec![PlainClip { name: board_name.to_string(), start: 0, end: length - 1, looping: true }];
    }
    if named && clips.len() == 1 && clips[0].start == 0 && clips[0].end == length - 1 {
        return vec![PlainClip { name: board_name.to_string(), ..clips[0].clone() }];
    }
    clips
}

/// One run of frames that look the same: the first frame's position in the clip, and how many frames it lasts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub first: usize,
    pub length: u32,
}

/// Groups a clip's frames into runs: a new run starts wherever the key (which cels show) changes.
pub fn runs_of(keys: &[String]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        match out.last_mut() {
            Some(last) if keys[last.first] == *k => last.length += 1,
            _ => out.push(Run { first: i, length: 1 }),
        }
    }
    out
}

/// How long a run lasts, in whole ms (at least 1), and whether that is exact.
pub fn hold_ms(length: u32, fps: f64) -> (u32, bool) {
    let exact = length as f64 * (1000.0 / fps);
    let ms = js_round(exact).max(1.0);
    (ms as u32, (ms - exact).abs() <= 1e-6)
}

/// Where tile number `n` sits on the sheet, in pixels.
pub fn tile_pos(n: usize, columns: usize, w: usize, h: usize) -> (usize, usize) {
    ((n % columns) * w, (n / columns) * h)
}

/// The size of a sheet that holds `tiles` frames of w x h in rows of `columns`.
pub fn sheet_size(tiles: usize, columns: usize, w: usize, h: usize) -> (usize, usize) {
    (columns * w, tiles.div_ceil(columns).max(1) * h)
}

// ---------------------------------------------------------------- drawing a frame

/// True when the layer sits in a folder that is switched off (or in a folder inside one).
fn in_hidden_folder(doc: &Value, l: &Value) -> bool {
    let mut id = s(l, "folder").filter(|s| !s.is_empty());
    for _ in 0..10 {
        let Some(i) = id else { return false };
        let Some(folder) = doc.get("folders").and_then(|fs| fs.get(i)).filter(|f| !f.is_null()) else { return false };
        if !truthy(folder.get("visible")) {
            return true;
        }
        id = s(folder, "parent").filter(|s| !s.is_empty());
    }
    false
}

/// The layers that make up a frame: visible ones, bottom first. Hidden layers and folders are for reference and left out.
fn source_layers(doc: &Value, warnings: &mut Vec<String>) -> Vec<Value> {
    let mut out = Vec::new();
    for l in list(doc, "layers") {
        if !truthy(l.get("visible")) || in_hidden_folder(doc, l) {
            continue;
        }
        let name = s_or_empty(l, "name");
        if s(l, "kind") != Some("pixel") {
            warnings.push(format!("Layer \"{name}\" is a vector layer, so it was left out (the mascot is pixel art)."));
            continue;
        }
        let mut chain = vec![l];
        chain.extend(folder_chain(doc.get("folders"), s(l, "folder")));
        if chain.iter().any(|x| list(x, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false)))) {
            warnings.push(format!("\"{name}\" has effects (on it or on a folder it sits in), which the sheet does not apply."));
        }
        if truthy(l.get("clipToBelow")) || truthy(l.get("mask")) {
            warnings.push(format!("\"{name}\" is a clipping or mask layer, which the sheet does not apply."));
        }
        out.push(l.clone());
    }
    out
}

/// A layer's picture for one key, at the document's size and where the key's offset puts it (None when there is nothing to draw).
fn layer_art(doc: &Value, blobs: &Blobs, l: &Value, cel: Option<&Value>) -> Option<Img> {
    let cel = cel?;
    let d = doc.get("drawings")?.get(s(cel, "drawingId")?).filter(|d| s(d, "kind") == Some("pixel"))?;
    let (dw, dh) = (f(doc, "width"), f(doc, "height"));
    let ps = f_or(l, "pixelSize", 1.0);
    let (gw, gh) = ((dw / ps).ceil() as usize, (dh / ps).ceil() as usize);
    let grid = Img { w: gw, h: gh, px: grid_pixels(d, blobs, gw, gh) };
    let mut art = grid.scale(ps);
    let (dw, dh) = (dw as usize, dh as usize);
    if art.w != dw || art.h != dh {
        let mut fit = Img::blank(dw, dh);
        fit.paste(&art.crop(0, 0, art.w.min(dw), art.h.min(dh)), 0, 0);
        art = fit;
    }
    match cel_offset_at(l, f(cel, "start")) {
        Some(o) if o.x != 0.0 || o.y != 0.0 => Some(art.shifted(js_round(o.x) as i64, js_round(o.y) as i64)),
        _ => Some(art),
    }
}

/// Draws one level of the layer tree onto `into`, bottom first. A folder that fades or blends is drawn into a picture of
/// its own first and then mixed in as one, so its layers fade together (overlaps don't show through each other), like the
/// canvas does. A plain folder just lets its layers through.
fn draw_nodes(doc: &Value, blobs: &Blobs, nodes: &[TreeNode], cel_of: &HashMap<String, Option<&Value>>, into: &mut Img) {
    for n in nodes {
        match n {
            TreeNode::Layer { layer, .. } => {
                let cel = cel_of.get(s_or_empty(layer, "id")).copied().flatten();
                if let Some(art) = layer_art(doc, blobs, layer, cel) {
                    mix(into, &art, f_or(layer, "opacity", 1.0), s(layer, "blend"));
                }
            }
            TreeNode::Folder { folder, children, .. } => {
                let (opacity, blend) = (f_or(folder, "opacity", 1.0), s(folder, "blend"));
                if opacity >= 1.0 && matches!(blend, None | Some("") | Some("normal")) {
                    draw_nodes(doc, blobs, children, cel_of, into);
                    continue;
                }
                let mut inner = Img::blank(into.w, into.h);
                draw_nodes(doc, blobs, children, cel_of, &mut inner);
                mix(into, &inner, opacity, blend);
            }
        }
    }
}

/// One frame of the document: all source layers flattened (folders faded and blended like the canvas), at the document's size.
fn flatten(doc: &Value, blobs: &Blobs, layers: &[Value], cels: &[Option<&Value>]) -> Img {
    let mut img = Img::blank(f(doc, "width") as usize, f(doc, "height") as usize);
    let cel_of: HashMap<String, Option<&Value>> = layers.iter().zip(cels).map(|(l, c)| (s_or_empty(l, "id").to_string(), *c)).collect();
    let tree_doc = json!({"folders": doc.get("folders").cloned().unwrap_or(Value::Null), "layers": layers});
    draw_nodes(doc, blobs, &layer_tree(&tree_doc), &cel_of, &mut img);
    img
}

// ---------------------------------------------------------------- the sheet

/// Each artboard of the file as a document of its own with its name, or the file itself as "idle" when it has none.
fn boards_of(doc: &Value) -> Vec<(Value, String)> {
    if !has_artboards(doc) {
        return vec![(doc.clone(), "idle".to_string())];
    }
    artboards_of(doc).iter().map(|a| (artboard_doc(doc, s_or_empty(a, "id")), s_or_empty(a, "name").to_string())).collect()
}

/// The key of a frame (which cels show, so a new sheet frame starts when it changes) and its look (which drawings, and
/// where: the same drawing in another place is another picture).
fn key_and_look(cels: &[Option<&Value>]) -> (String, String) {
    let key: Vec<String> = cels.iter().map(|c| c.map(|c| s_or_empty(c, "id").to_string()).unwrap_or_else(|| "-".into())).collect();
    let look: Vec<String> = cels
        .iter()
        .map(|c| match c {
            None => "-".to_string(),
            Some(c) => {
                let off = c.get("offset").filter(|o| truthy(Some(o))).map(|o| format!("@{},{}", o.get("x").unwrap_or(&Value::Null), o.get("y").unwrap_or(&Value::Null)));
                format!("{}{}", s_or_empty(c, "drawingId"), off.unwrap_or_default())
            }
        })
        .collect();
    (key.join("|"), look.join("|"))
}

pub fn build_sheet(doc: &Value, blobs: &Blobs, columns: usize) -> Result<BuiltSheet, String> {
    let mut warnings: Vec<String> = Vec::new();
    let boards = boards_of(doc);
    let named = has_artboards(doc);
    let (width, height) = (f(&boards[0].0, "width"), f(&boards[0].0, "height"));
    if !(width >= 1.0 && height >= 1.0) {
        return Err("The file has no size.".into());
    }
    let (tw, th) = (width as usize, height as usize);

    let mut tiles: Vec<Img> = Vec::new();
    let mut tile_of: HashMap<String, usize> = HashMap::new();
    let mut anims = Map::new();

    for (b, board_name) in &boards {
        if f(b, "width") != width || f(b, "height") != height {
            warnings.push(format!("The artboard \"{board_name}\" is {} x {}, not {width} x {height} like the first one, so it was left out.", f(b, "width"), f(b, "height")));
            continue;
        }
        let layers = source_layers(b, &mut warnings);
        let fps = f(b, "fps");
        for clip in clips_of(b, board_name, named) {
            if anims.contains_key(&clip.name) {
                warnings.push(format!("Two clips are called \"{}\". Only the first one was used.", clip.name));
            }
            if anims.contains_key(&clip.name) || clip.end < clip.start {
                continue;
            }
            let mut keys = Vec::new();
            let mut looks = Vec::new();
            let mut frame_cels: Vec<Vec<Option<&Value>>> = Vec::new();
            for fr in clip.start..=clip.end {
                let cels: Vec<Option<&Value>> = layers.iter().map(|l| cel_at(l, fr as f64).and_then(|i| list(l, "cels").get(i))).collect();
                let (key, look) = key_and_look(&cels);
                keys.push(key);
                looks.push(look);
                frame_cels.push(cels);
            }
            let mut frames = Vec::new();
            for run in runs_of(&keys) {
                let look = &looks[run.first];
                let tile = match tile_of.get(look) {
                    Some(t) => *t,
                    None => {
                        tiles.push(flatten(b, blobs, &layers, &frame_cels[run.first]));
                        tile_of.insert(look.clone(), tiles.len() - 1);
                        tiles.len() - 1
                    }
                };
                let (ms, exact) = hold_ms(run.length, fps);
                if !exact {
                    warnings.push(format!("A frame in \"{}\" lasts {:.2} ms, which was rounded to {ms} ms.", clip.name, run.length as f64 * (1000.0 / fps)));
                }
                let (x, y) = tile_pos(tile, columns, tw, th);
                frames.push(json!({"x": x, "y": y, "ms": ms}));
            }
            anims.insert(clip.name.clone(), json!({"loop": clip.looping, "frames": frames}));
        }
    }

    let (sw, sh) = sheet_size(tiles.len(), columns, tw, th);
    let mut image = Img::blank(sw, sh);
    for (i, t) in tiles.iter().enumerate() {
        let (x, y) = tile_pos(i, columns, tw, th);
        image.paste(t, x, y);
    }
    let mut seen = HashSet::new();
    warnings.retain(|w| seen.insert(w.clone()));
    Ok(BuiltSheet { image, meta: json!({"frameW": tw, "frameH": th, "anims": Value::Object(anims)}), warnings })
}

/// The animations of a built sheet, in order, with how many different poses each uses and its length in frames.
pub fn animation_list(meta: &Value) -> Vec<(String, usize, usize, bool)> {
    let Some(anims) = meta.get("anims").and_then(Value::as_object) else { return Vec::new() };
    anims
        .iter()
        .map(|(name, a)| {
            let frames = list(a, "frames");
            let poses: HashSet<(i64, i64)> = frames.iter().map(|f| (f["x"].as_i64().unwrap_or(0), f["y"].as_i64().unwrap_or(0))).collect();
            (name.clone(), poses.len(), frames.len(), truthy(a.get("loop")))
        })
        .collect()
}

#[cfg(test)]
mod tests;
