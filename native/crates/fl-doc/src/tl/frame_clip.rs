//! `src/timeline/frameClip.ts`: copying and pasting drawing keys on the timeline. Pure: it works on a document draft and holds what
//! was copied as a value, so the same clip can be pasted again and again.
//!
//! A copy keeps each key's drawing (as its own deep copy), how long it is held and where it sits in time, and which layer it came
//! from. A paste makes new drawings from those copies, so changing a pasted drawing never changes the original. Several layers
//! copied together land on the layer you paste on and the ones below it, in the same order.
//!
//! A drawing carried between a vector layer and a pixel layer is converted by what the caller hands in (`Convert`: shapes to pixels needs
//! the renderer, which is not here), and a pixel drawing pasted on a layer with another pixel size is refitted (`fitPixelDrawing`: kept at
//! the top left, cut at the edge). A paste with nothing handed in leaves those keys out, and says so.

use serde_json::Value;

use super::edit::{ensure_length, Clash};
use super::pairs_edit::{half_together, top_and_bottom};
use super::refs::{parse_ref, ParsedRef};
use super::*;
use super::pixels::{drawing_from_grid, place_on_grid, resize_pixels, Block};
use crate::doc::{find_layer, uid, BlobCopy};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::jv::{f, list, s, s_or_empty};

#[derive(Clone, Debug, PartialEq)]
pub struct ClipLayer {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// A pixel layer's art grid.
    pub grid: Option<(f64, f64)>,
    pub pixel_size: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipItem {
    /// Which entry of `layers`.
    pub layer: usize,
    /// Frames after the clip's first key.
    pub offset: f64,
    pub length: f64,
    /// Which entry of `drawings`.
    pub drawing: usize,
    pub tween: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameClip {
    /// Top of the timeline first, so the first one lands on the layer you paste on and the rest go below it.
    pub layers: Vec<ClipLayer>,
    pub drawings: Vec<Value>,
    pub items: Vec<ClipItem>,
    /// The frame the first copied key was on.
    pub first: f64,
    /// Frames from the first key to the end of the last one.
    pub span: f64,
}

/// `pixelGrid`: the art grid size of a pixel layer.
pub fn pixel_grid(doc: &Value, layer: &Value) -> (f64, f64) {
    ((f(doc, "width") / f(layer, "pixelSize")).ceil(), (f(doc, "height") / f(layer, "pixelSize")).ceil())
}

/// What a converter makes of one clip drawing for a layer of another kind (`Converted`): the drawing itself, and what it brings along: the
/// symbols it uses, other drawings (a symbol's pictures), and the byte arrays the pixel ones need.
#[derive(Clone, Debug, Default)]
pub struct Converted {
    pub drawing: Value,
    pub symbols: Vec<(String, Value)>,
    pub drawings: Vec<Value>,
    pub blobs: Vec<BlobCopy>,
}

/// A way to turn a clip's drawing into one for the other kind of layer (`Convert`): the clip, which of its drawings, which of its layers
/// it came from, the layer it is going to, and the pixel block it holds (blank for a vector drawing). None when it can't be.
pub type ConvertFn<'a> = dyn FnMut(&FrameClip, usize, &ClipLayer, &Value, &Block) -> Option<Converted> + 'a;

/// What a paste is given to carry drawings across: the pixel blocks of the clip's drawings (aligned with `clip.drawings`, read from the
/// store's bytes before the edit begins) and the converter.
pub struct Carry<'a> {
    pub blocks: &'a [Block],
    pub convert: &'a mut ConvertFn<'a>,
}

/// The blocks of a clip's pixel drawings, in the order of `clip.drawings` (blank for the others).
pub fn clip_blocks(clip: &FrameClip, blobs: &fl_format::load::Blobs) -> Vec<Block> {
    clip.drawings.iter().map(|d| super::pixels::block_of(d, blobs)).collect()
}

/// `fitPixelDrawing` and `cloneDrawing` together: a pixel drawing laid on another layer's art grid (kept at the top left, cut at the edge)
/// as a drawing of its own. Its bytes are asked for in `copies`.
fn fitted(src: &Value, block: &Block, from: (f64, f64), to: (f64, f64), copies: &mut Vec<BlobCopy>) -> Value {
    let (fw, fh, tw, th) = (from.0 as usize, from.1 as usize, to.0 as usize, to.1 as usize);
    let grid = resize_pixels(&place_on_grid(block, fw, fh), fw, fh, tw, th);
    let id = uid("p");
    let key = super::symbols_make::made_key();
    let (mut d, trimmed) = drawing_from_grid(&id, &key, &grid, tw, th);
    copies.push(BlobCopy::made(key, trimmed.pixels));
    if let Some(pose) = src.get("pose") {
        d["pose"] = pose.clone();
    }
    d
}

/// `clipFromCels`: builds a clip from keys given as layer and cel ids. None when none of them is there.
pub fn clip_from_cels(doc: &Value, picks: &[(String, String)], cx: &mut Cx) -> Option<FrameClip> {
    let mut by_layer: Vec<(String, Vec<String>)> = Vec::new();
    fn entry<'a>(v: &'a mut Vec<(String, Vec<String>)>, k: &str) -> &'a mut Vec<String> {
        match v.iter().position(|(a, _)| a == k) {
            Some(i) => &mut v[i].1,
            None => {
                v.push((k.to_string(), Vec::new()));
                &mut v.last_mut().unwrap().1
            }
        }
    }
    for (l, c) in picks {
        let ids = entry(&mut by_layer, l);
        if !ids.contains(c) {
            ids.push(c.clone());
        }
    }
    let layers = crate::doc::layers(doc);
    // A key of a pair is copied with the other half's key in the same place, so the drawing comes whole.
    for (lid, cid) in picks {
        let layer = layers.iter().find(|l| id_of(l) == lid);
        let half = layer.and_then(|l| half_together(layers, l));
        let cel = layer.and_then(|l| cels_of(l).iter().find(|c| id_of(c) == cid));
        let mate = cel.and_then(|cel| half.and_then(|h| cels_of(h).iter().find(|c| start_of(c) == start_of(cel) && length_of(c) == length_of(cel))));
        if let (Some(h), Some(m)) = (half, mate) {
            let ids = entry(&mut by_layer, id_of(h));
            if !ids.iter().any(|x| x == id_of(m)) {
                ids.push(id_of(m).to_string());
            }
        }
    }
    // Top of the stack first: the timeline lists layers from the top.
    let mut out_layers: Vec<ClipLayer> = Vec::new();
    let mut found: Vec<(usize, Value)> = Vec::new();
    for l in layers.iter().rev() {
        let Some((_, ids)) = by_layer.iter().find(|(k, _)| k == id_of(l)) else { continue };
        let cels: Vec<&Value> = cels_of(l).iter().filter(|c| ids.iter().any(|i| i == id_of(c)) && fl_format::packed::drawing(doc, s_or_empty(c, "drawingId")).is_some_and(|d| !d.is_null())).collect();
        if cels.is_empty() {
            continue;
        }
        let mut entry = ClipLayer { id: id_of(l).to_string(), name: s_or_empty(l, "name").to_string(), kind: s_or_empty(l, "kind").to_string(), grid: None, pixel_size: None };
        if entry.kind == "pixel" {
            entry.grid = Some(pixel_grid(doc, l));
            entry.pixel_size = Some(f(l, "pixelSize"));
        }
        out_layers.push(entry);
        for c in cels {
            found.push((out_layers.len() - 1, c.clone()));
        }
    }
    if found.is_empty() {
        return None;
    }
    let first = found.iter().map(|(_, c)| start_of(c)).fold(f64::INFINITY, f64::min);
    let last = found.iter().map(|(_, c)| end_of(c)).fold(f64::NEG_INFINITY, f64::max);
    let mut drawings: Vec<Value> = Vec::new();
    let mut index: Vec<(String, usize)> = Vec::new();
    let mut items: Vec<ClipItem> = Vec::new();
    for (layer, cel) in &found {
        let did = s_or_empty(cel, "drawingId");
        let di = match index.iter().find(|(k, _)| k == did) {
            Some((_, i)) => *i,
            None => {
                drawings.push(clone_drawing(&fl_format::packed::drawing_cloned(doc, did).unwrap_or(Value::Null), &mut cx.copies));
                index.push((did.to_string(), drawings.len() - 1));
                drawings.len() - 1
            }
        };
        items.push(ClipItem { layer: *layer, offset: start_of(cel) - first, length: length_of(cel), drawing: di, tween: cel.get("tween").filter(|t| crate::jv::truthy(Some(t))).cloned() });
    }
    // A tween only means something when the key it runs to comes along, right where this one ends.
    let snapshot = items.clone();
    for it in items.iter_mut() {
        if it.tween.is_some() && !snapshot.iter().any(|o| o.layer == it.layer && o.offset == it.offset + it.length) {
            it.tween = None;
        }
    }
    items.sort_by(|a, b| a.layer.cmp(&b.layer).then(a.offset.partial_cmp(&b.offset).unwrap_or(std::cmp::Ordering::Equal)));
    Some(FrameClip { layers: out_layers, drawings, items, first, span: last - first })
}

/// `clipFromRefs`: builds a clip from picked keys. Only drawing keys are copied; `skipped` counts the picks that weren't.
pub fn clip_from_refs(doc: &Value, refs: &[&str], cx: &mut Cx) -> (Option<FrameClip>, usize) {
    let mut picks = Vec::new();
    let mut skipped = 0;
    for r in refs {
        match parse_ref(r) {
            Some(ParsedRef::Cel { layer_id, cel_id }) => picks.push((layer_id, cel_id)),
            _ => skipped += 1,
        }
    }
    (clip_from_cels(doc, &picks, cx), skipped)
}

/// `clipFromFrame`: the drawing key showing at a frame of a layer, as a clip (the copy for when no keys are picked).
pub fn clip_from_frame(doc: &Value, layer_id: &str, frame: f64, cx: &mut Cx) -> Option<FrameClip> {
    let layer = find_layer(doc, Some(layer_id))?;
    let cel = cels_of(layer).iter().find(|c| frame >= start_of(c) && frame < end_of(c))?;
    clip_from_cels(doc, &[(layer_id.to_string(), id_of(cel).to_string())], cx)
}

/// What `targetLayers` and `sourceLayers` give: the layers (ids), or why not.
pub type Targets = Result<Vec<String>, String>;

/// `targetLayers`: the layers each clip layer lands on: the first on `start`, the rest on the layers below it in the stack.
pub fn target_layers(doc: &Value, clip: &FrameClip, start_id: Option<&str>) -> Targets {
    let layers = crate::doc::layers(doc);
    let Some(mut at) = start_id.and_then(|id| layers.iter().position(|l| id_of(l) == id)) else { return Err("Pick a layer in the timeline to paste on.".into()) };
    // Keys copied from a pair land on the pair: from its top half, whichever half you are on.
    if let Some(half) = half_together(layers, &layers[at]) {
        if clip.layers.len() >= 2 {
            let (top, _) = top_and_bottom(layers, &layers[at], half);
            if clip.layers[0].kind == s_or_empty(top, "kind") {
                at = layers.iter().position(|l| id_of(l) == id_of(top)).unwrap_or(at);
            }
        }
    }
    let mut out = Vec::new();
    for i in 0..clip.layers.len() {
        let Some(l) = at.checked_sub(i).and_then(|k| layers.get(k)) else {
            let n = clip.layers.len();
            return Err(format!("You copied keys from {n} layers, so they need {n} layers from this one down, and there are only {i}. Pick a higher layer, or copy fewer."));
        };
        out.push(id_of(l).to_string());
    }
    Ok(out)
}

/// `sourceLayers`: the layers the keys came from, for pasting in place. Fails when one is gone or has changed kind.
pub fn source_layers(doc: &Value, clip: &FrameClip) -> Targets {
    let mut out = Vec::new();
    for cl in &clip.layers {
        match find_layer(doc, Some(&cl.id)) {
            Some(l) if s(l, "kind") == Some(cl.kind.as_str()) => out.push(cl.id.clone()),
            _ => return Err(format!("The layer {} isn't there any more, so there is nowhere to paste them in place. Pick a layer and paste there instead.", cl.name)),
        }
    }
    Ok(out)
}

/// `whyNotKind`: why a key from one kind of layer can't go on another (tilemap and camera keys only fit their own kind), or "" when it
/// can be converted.
pub fn why_not_kind(from: &ClipLayer, to: &Value) -> String {
    let to_kind = s_or_empty(to, "kind");
    if from.kind == to_kind {
        return String::new();
    }
    let drawn = |k: &str| k == "vector" || k == "pixel";
    if drawn(&from.kind) && drawn(to_kind) {
        return String::new();
    }
    let name = |k: &str| if k == "tilemap" { "tile".to_string() } else if k == "camera" { "camera".to_string() } else { k.to_string() };
    format!("Keys from a {} layer can only go on a {} layer. Pick one.", name(&from.kind), name(&from.kind))
}

/// `landsOnKeys`: true when pasting at `at` would land on frames that already hold drawings on any target layer.
pub fn lands_on_keys(doc: &Value, clip: &FrameClip, layers: &[String], at: f64) -> bool {
    for it in &clip.items {
        let Some(l) = layers.get(it.layer).and_then(|id| find_layer(doc, Some(id))) else { continue };
        let s0 = at + it.offset;
        if cels_of(l).iter().any(|c| start_of(c) < s0 + it.length && end_of(c) > s0) {
            return true;
        }
    }
    false
}

/// `settle`: puts the new cels in a layer and moves what was already there out of their way: pushed later (insert) or cut back
/// (cover). A drawing that runs into the start of a pasted one is cut short where it starts.
fn settle(cels: Vec<Value>, placed: &[bool], clash: Clash) -> Vec<Value> {
    let mut fixed: Vec<Value> = cels.iter().zip(placed).filter(|(_, p)| **p).map(|(c, _)| c.clone()).collect();
    let mut others: Vec<Value> = cels.iter().zip(placed).filter(|(_, p)| !**p).map(|(c, _)| c.clone()).collect();
    let by_start = |a: &Value, b: &Value| start_of(a).partial_cmp(&start_of(b)).unwrap_or(std::cmp::Ordering::Equal);
    fixed.sort_by(by_start);
    others.sort_by(by_start);
    let mut taken: Vec<(f64, f64)> = fixed.iter().map(|c| (start_of(c), end_of(c))).collect();
    let mut kept: Vec<Value> = Vec::new();
    for mut c in others {
        let mut gone = false;
        for _ in 0..10000 {
            // Running into the start of a pasted drawing: cut short there.
            if let Some(p) = fixed.iter().find(|p| start_of(&c) < start_of(p) && start_of(p) < end_of(&c)) {
                let l = start_of(p) - start_of(&c);
                set_num(&mut c, "length", l);
            }
            let Some(&(_, hit_end)) = taken.iter().find(|(os, oe)| *os < end_of(&c) && *oe > start_of(&c)) else { break };
            if clash == Clash::Push {
                set_num(&mut c, "start", hit_end);
            } else {
                let cut = hit_end - start_of(&c);
                if cut >= length_of(&c) {
                    gone = true;
                    break;
                }
                let l = length_of(&c) - cut;
                set_num(&mut c, "start", hit_end);
                set_num(&mut c, "length", l);
            }
        }
        if gone {
            continue;
        }
        taken.push((start_of(&c), end_of(&c)));
        kept.push(c);
    }
    let mut all = fixed;
    all.extend(kept);
    sort_cels(&mut all);
    all
}

/// What `pasteClip` did.
#[derive(Debug, Default, PartialEq)]
pub struct PasteResult {
    /// The new cels, as layer and cel ids (for picking them afterwards).
    pub made: Vec<(String, String)>,
    /// Keys left out because they couldn't be converted.
    pub left: usize,
    /// How many drawings were turned into the other kind: (from, to, count), in the order each pair first came up.
    pub converted: Vec<(String, String, usize)>,
}

/// `pasteClip`: pastes the clip with its first key at `at`, on `layers` (one per clip layer, from `target_layers` or
/// `source_layers`). Nothing is checked about locks here (the caller does that).
pub fn paste_clip(d: &mut Draft, cx: &mut Cx, clip: &FrameClip, layers: &[String], at: f64, clash: Clash) -> PasteResult {
    paste_clip_with(d, cx, clip, layers, at, clash, None)
}

/// `pasteClip` with a way to carry drawings between kinds of layer and between pixel sizes.
pub fn paste_clip_with(d: &mut Draft, cx: &mut Cx, clip: &FrameClip, layers: &[String], at: f64, clash: Clash, mut carry: Option<Carry>) -> PasteResult {
    let mut result = PasteResult::default();
    let mut new_symbols: Vec<(String, Value)> = Vec::new();
    // Per layer: the working copy, which of its cels are the new ones.
    struct Work {
        index: usize,
        layer: Value,
        placed: Vec<bool>,
    }
    let mut works: Vec<(String, Work)> = Vec::new();
    let mut made_drawings: Vec<((usize, String), String)> = Vec::new();
    let mut new_drawings: Vec<Value> = Vec::new();
    let mut new_cels: Vec<(usize, String, Value)> = Vec::new();
    for (ii, it) in clip.items.iter().enumerate() {
        let (Some(to_id), Some(from)) = (layers.get(it.layer), clip.layers.get(it.layer)) else { continue };
        let Some(li) = layer_index(d.doc(), to_id) else { continue };
        if !works.iter().any(|(k, _)| k == to_id) {
            works.push((to_id.clone(), Work { index: li, layer: d.doc()["layers"][li].clone(), placed: vec![false; cels_of(&d.doc()["layers"][li]).len()] }));
        }
        let to_kind = s_or_empty(&d.doc()["layers"][li], "kind").to_string();
        let key = (it.drawing, to_id.clone());
        let did = match made_drawings.iter().find(|(k, _)| *k == key) {
            Some((_, id)) => Some(id.clone()),
            None => {
                let mut out = None;
                let to_layer = d.doc()["layers"][li].clone();
                let src = &clip.drawings[it.drawing];
                if from.kind == to_kind {
                    let to_grid = pixel_grid(d.doc(), &to_layer);
                    let same_grid = !(s(src, "kind") == Some("pixel") && from.grid.is_some() && from.grid != Some(to_grid));
                    if same_grid {
                        let nd = clone_drawing(src, &mut cx.copies);
                        let id = id_of(&nd).to_string();
                        new_drawings.push(nd);
                        out = Some(id);
                    } else if let (Some(c), Some(fg)) = (carry.as_ref(), from.grid) {
                        // Another pixel size: the picture is laid on the other grid, kept at the top left and cut at the edge.
                        let nd = fitted(src, &c.blocks[it.drawing], fg, to_grid, &mut cx.copies);
                        let id = id_of(&nd).to_string();
                        new_drawings.push(nd);
                        out = Some(id);
                    }
                } else if let Some(c) = carry.as_mut() {
                    if let Some(conv) = (c.convert)(clip, it.drawing, from, &to_layer, &c.blocks[it.drawing]) {
                        let id = id_of(&conv.drawing).to_string();
                        new_symbols.extend(conv.symbols);
                        for x in conv.drawings {
                            new_drawings.push(x);
                        }
                        cx.copies.extend(conv.blobs);
                        new_drawings.push(conv.drawing);
                        let k = (from.kind.clone(), to_kind.clone());
                        match result.converted.iter_mut().find(|(a, b, _)| *a == k.0 && *b == k.1) {
                            Some(e) => e.2 += 1,
                            None => result.converted.push((k.0, k.1, 1)),
                        }
                        out = Some(id);
                    }
                }
                if let Some(id) = &out {
                    made_drawings.push((key, id.clone()));
                }
                out
            }
        };
        let Some(did) = did else {
            result.left += 1;
            continue;
        };
        let cel = serde_json::json!({"id": uid("c"), "start": crate::jv::num(0f64.max(at + it.offset)), "length": crate::jv::num(it.length), "drawingId": did});
        result.made.push((to_id.clone(), id_of(&cel).to_string()));
        let w = &mut works.iter_mut().find(|(k, _)| k == to_id).unwrap().1;
        cels_mut(&mut w.layer).push(cel.clone());
        w.placed.push(true);
        new_cels.push((ii, to_id.clone(), cel));
    }
    // Tweens come along where the key they run to did too.
    for (ii, to_id, _) in new_cels.clone() {
        let it = &clip.items[ii];
        let Some(tw) = &it.tween else { continue };
        let next = clip.items.iter().position(|o| o.layer == it.layer && o.offset == it.offset + it.length);
        if next.is_some_and(|n| new_cels.iter().any(|(k, _, _)| *k == n)) {
            let cid = new_cels.iter().find(|(k, _, _)| *k == ii).map(|(_, _, c)| id_of(c).to_string()).unwrap();
            let w = &mut works.iter_mut().find(|(k, _)| *k == to_id).unwrap().1;
            if let Some(c) = cels_mut(&mut w.layer).iter_mut().find(|c| id_of(c) == cid) {
                set_val(c, "tween", tw.clone());
            }
        }
    }
    let mut furthest = 0f64;
    for (_, mut w) in works {
        let cels = std::mem::take(cels_mut(&mut w.layer));
        let settled = settle(cels, &w.placed, clash);
        if let Some(last) = settled.last() {
            furthest = furthest.max(end_of(last));
        }
        set_val(&mut w.layer, "cels", Value::Array(settled));
        if let Some(slot) = d.at(&layer_path(w.index)) {
            *slot = w.layer;
        }
    }
    for nd in new_drawings {
        add_drawing(d, nd);
    }
    if !new_symbols.is_empty() {
        if !d.doc().get("symbols").is_some_and(Value::is_object) {
            d.set(&[], "symbols", serde_json::json!({}));
        }
        for (id, def) in new_symbols {
            d.put_key(&crate::path!["symbols"], &id, Some(def));
        }
    }
    ensure_length(d, furthest);
    prune_drawings(d);
    result
}

/// `keysWords`: "3 keys", "1 key".
pub fn keys_words(n: usize) -> String {
    format!("{n} {}", if n == 1 { "key" } else { "keys" })
}

/// `framesWords`: "frame 12" or "frames 12 to 17", 1-based, for where a paste landed.
pub fn frames_words(start: f64, length: f64) -> String {
    if length <= 1.0 {
        format!("frame {}", fl_geom::js::num_to_string(start + 1.0))
    } else {
        format!("frames {} to {}", fl_geom::js::num_to_string(start + 1.0), fl_geom::js::num_to_string(start + length))
    }
}

#[allow(dead_code)]
fn _x(doc: &Value) -> usize {
    list(doc, "layers").len()
}
