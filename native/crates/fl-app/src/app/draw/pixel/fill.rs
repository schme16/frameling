//! The paint bucket on a pixel layer (`src/tools/fill.ts`, `fillPixels`): a flood fill of the clicked colour on the whole grid.

use super::edit::doc_palette;
use crate::app::draw::bucket::{ON_LINE, OUTSIDE, SAME};
use crate::app::draw::dab::{pixel_grid, session::Placed};
use crate::app::draw::edit::active_drawing_plain;
use crate::app::draw::{Cx, Draw};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_geom::pixel_fill::{flood_fill_points, recolour_like, FillMode, PixelFillOptions};
use fl_doc::path;
use fl_doc::store::UpdateOpts;
use serde_json::json;
use fl_pen::stream::ToolPointer;
use fl_pixel::ink::{make_mirror, mirror_points, snap_to_palette};
use fl_pixel::mask::{mix_pixel, Mask};
use serde_json::Value;

/// A Colour match percentage as a per channel difference, 0 to 255 (`toleranceBytes`).
pub fn tolerance_bytes(percent: f64) -> f64 {
    percent.clamp(0.0, 100.0) / 100.0 * 255.0
}

/// The patch a fill made, with the pixels round its rim (the ones with a neighbour left as it was) only half painted over what was
/// there: a softer edge, as the paint bucket's smooth edge (anti-alias) gives.
pub fn soften_edge(base: &[u8], filled: &[u8], gw: usize, gh: usize) -> Vec<u8> {
    let changed = |x: usize, y: usize| base[(y * gw + x) * 4..(y * gw + x) * 4 + 4] != filled[(y * gw + x) * 4..(y * gw + x) * 4 + 4];
    let mut out = filled.to_vec();
    for y in 0..gh {
        for x in 0..gw {
            if !changed(x, y) {
                continue;
            }
            let rim = (x > 0 && !changed(x - 1, y)) || (x + 1 < gw && !changed(x + 1, y)) || (y > 0 && !changed(x, y - 1)) || (y + 1 < gh && !changed(x, y + 1));
            if !rim {
                continue;
            }
            let i = (y * gw + x) * 4;
            let (a0, a1) = (base[i + 3] as f32, filled[i + 3] as f32);
            let a = (a0 + (a1 - a0) * 0.5).round();
            if a <= 0.0 {
                continue;
            }
            // Mixed by how much each has to say (see-through colour counts for nothing).
            let (w0, w1) = (a0 * 0.5, a1 * 0.5);
            for c in 0..3 {
                out[i + c] = ((base[i + c] as f32 * w0 + filled[i + c] as f32 * w1) / (w0 + w1).max(1.0)).round() as u8;
            }
            out[i + 3] = a as u8;
        }
    }
    out
}

/// A block placed on the whole grid, see-through where it has nothing.
pub fn place_on_grid(block: &Placed, gw: usize, gh: usize) -> Vec<u8> {
    let mut out = vec![0u8; gw * gh * 4];
    if block.width == 0 || block.height == 0 {
        return out;
    }
    for y in 0..block.height as i64 {
        let gy = block.y + y;
        if gy < 0 || gy >= gh as i64 {
            continue;
        }
        let (x0, x1) = ((-block.x).max(0), (gw as i64 - block.x).min(block.width as i64));
        if x1 <= x0 {
            continue;
        }
        let from = (y as usize * block.width + x0 as usize) * 4;
        let to = (gy as usize * gw + (block.x + x0) as usize) * 4;
        let n = (x1 - x0) as usize * 4;
        out[to..to + n].copy_from_slice(&block.pixels[from..from + n]);
    }
    out
}

/// Only what the selection holds changes: `after` where it is selected (mixed with `before` at a soft edge), `before` elsewhere.
pub fn clip_to_mask(before: &[u8], after: &[u8], m: &Mask) -> Vec<u8> {
    let mut out = before.to_vec();
    for i in 0..m.bits.len() {
        let o = i * 4;
        match &m.soft {
            Some(soft) => {
                let k = soft[i];
                if k == 0 {
                    continue;
                }
                let c = mix_pixel([before[o], before[o + 1], before[o + 2], before[o + 3]], [after[o], after[o + 1], after[o + 2], after[o + 3]], k);
                out[o..o + 4].copy_from_slice(&c);
            }
            None => {
                if m.bits[i] != 0 {
                    out[o..o + 4].copy_from_slice(&after[o..o + 4]);
                }
            }
        }
    }
    out
}

impl Draw {
    /// The bucket on a pixel layer.
    pub(in crate::app::draw) fn pixel_fill(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let (ui_color, colour_a) = {
            let ui = cx.store.ui();
            (ui.color.clone(), fl_doc::colour::colour_a(ui))
        };
        // The bucket pours colour A. Colour A of none pours clear: the patch is wiped back to see-through.
        let colour = if self.px.opts.paint_wells && colour_a.is_some() { Some(ui_color) } else { colour_a }.filter(|c| !c.is_empty());
        let clear = colour.is_none();
        let colour = colour.unwrap_or_else(|| "#00000000".to_string());
        let (li, _) = crate::app::draw::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let Some(li) = li else { return };
        let layer = list(cx.store.doc(), "layers")[li].clone();
        if s(&layer, "kind") != Some("pixel") {
            return;
        }
        let ps = f_or(&layer, "pixelSize", 1.0).max(1.0);
        let (mut px, mut py) = ((e.x / ps).floor() as i64, (e.y / ps).floor() as i64);
        let wrap_on = self.px.opts.tile_mode;
        if wrap_on {
            let (gw, gh) = pixel_grid(cx.store.doc(), &layer);
            px = wrap(px, gw as i64);
            py = wrap(py, gh as i64);
        }
        let doc = cx.store.doc();
        let rgba = parse_hex(&colour).unwrap_or([0, 0, 0, 255]);
        // A palette-locked layer only takes palette colours.
        let color = if clear { [0, 0, 0, 0] } else if fl_doc::jv::has(&layer, "paletteLock") { snap_to_palette(rgba, &doc_palette(doc)) } else { rgba };
        let fo = self.fill;
        let (gw, gh) = pixel_grid(doc, &layer);
        let ui = cx.store.ui();
        let existing = active_drawing_plain(doc, ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).cloned();
        let mask = self.px.mask_for(gw, gh);
        let mode = if fo.all_of_colour { FillMode::All } else { FillMode::Contiguous };
        let points = fill_points(px, py, gw, gh, &self.px.opts);
        // With lines from all layers, whatever is drawn on the other layers stops the fill.
        let walls = if fo.all_layers { walls_for(doc, &cx.store.blobs, &layer, ui.frame) } else { None };
        let on_wall = |x: i64, y: i64| walls.as_ref().is_some_and(|w| w[y as usize * gw + x as usize] != 0);
        let (base, tolerance) = match &existing {
            Some(d) => {
                if px < 0 || py < 0 || px >= gw as i64 || py >= gh as i64 {
                    return self.hints.push(OUTSIDE.into());
                }
                if on_wall(px, py) {
                    return self.hints.push(ON_LINE.into());
                }
                let block = super::block_placed(d, &cx.store.blobs);
                (place_on_grid(&block, gw, gh), Some(tolerance_bytes(fo.tolerance)))
            }
            // An empty frame gets a fresh drawing, which the fill then covers (it is all one clear colour).
            None => {
                if px < 0 || py < 0 || px >= gw as i64 || py >= gh as i64 {
                    return;
                }
                if clear {
                    return self.hints.push(crate::app::draw::bucket::NOTHING_TO_CLEAR.into());
                }
                if on_wall(px, py) {
                    return self.hints.push(ON_LINE.into());
                }
                (vec![0u8; gw * gh * 4], None)
            }
        };
        // Shift reaches every frame and Ctrl every layer, when the bucket is set to recolour a whole colour.
        if fo.all_of_colour && (e.shift || e.modifier) {
            if existing.is_none() {
                return self.hints.push(EMPTY_SPOT.into());
            }
            let scope = Scope { every_frame: e.shift, every_layer: e.modifier };
            return self.recolour_everywhere(cx, &layer, &base, (gw, px, py), if clear { color } else { rgba }, tolerance.unwrap_or(0.0), scope);
        }
        let r = flood_fill_points(&base, gw, gh, &points, color, &PixelFillOptions { mode, wrap: wrap_on, tolerance, walls: walls.as_deref() });
        if existing.is_some() && r.changed == 0 {
            return self.hints.push(SAME.into());
        }
        // A smooth edge: the pixels round the rim of the patch are only half painted. A layer held to its palette stays crisp.
        let pixels = if fo.smooth && !clear && !fl_doc::jv::has(&layer, "paletteLock") { soften_edge(&base, &r.pixels, gw, gh) } else { r.pixels };
        let filled = match &mask {
            Some(m) => clip_to_mask(&base, &pixels, m),
            None => pixels,
        };
        let placed = fl_doc_trim(filled, gw, gh);
        self.commit_block(cx, "Fill", placed, false, None);
        if mode == FillMode::Contiguous && px >= 0 && py >= 0 && (px as usize) < gw && (py as usize) < gh {
            let i = (py as usize * gw + px as usize) * 4;
            if self.fill_streak.note([base[i], base[i + 1], base[i + 2], base[i + 3]], color) && tip_once(ALL_OF_COLOUR_TIP_ID) {
                self.says.push(ALL_OF_COLOUR_TIP.into());
                self.offers.push(("Turn it off".into(), "fill.onlyTouching".into()));
            }
        }
        self.pop = Some(crate::app::draw::Pop { x: px as f64 * ps + ps / 2.0, y: py as f64 * ps + ps / 2.0, color: colour, at: std::time::Instant::now() });
    }
}

/// Fills in a row on the same colour with the same Paint before the tip about Only touching comes.
pub const STREAK_FOR_TIP: u32 = 3;
pub const ALL_OF_COLOUR_TIP_ID: &str = "bucket.allOfColour";
pub const ALL_OF_COLOUR_TIP: &str = "Filling every patch of that colour one by one? Turn off Only touching on the bar and one click fills them all.";

/// The pixel bucket's run of fills: the colour clicked on, the colour poured, and how many in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streak {
    last: Option<([u8; 4], [u8; 4])>,
    count: u32,
}

impl Streak {
    /// Counts a fill of `target` with `paint`, and says whether this is the one that should bring the tip (exactly the third in a row).
    pub fn note(&mut self, target: [u8; 4], paint: [u8; 4]) -> bool {
        if self.last == Some((target, paint)) {
            self.count += 1;
        } else {
            self.last = Some((target, paint));
            self.count = 1;
        }
        self.count == STREAK_FOR_TIP
    }
}

/// True the first time a tip is asked for on this computer, false ever after (kept in `tips.json` beside the settings). With no
/// settings folder the tip stays quiet rather than coming every time.
pub fn tip_once(id: &str) -> bool {
    let Some(path) = crate::app::shell::prefs::config_dir().map(|d| d.join("tips.json")) else { return false };
    let mut seen: Vec<String> = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if seen.iter().any(|s| s == id) {
        return false;
    }
    seen.push(id.to_string());
    std::fs::write(&path, serde_json::to_string(&seen).unwrap_or_default()).is_ok()
}

/// What the scope keys reach with the bucket on "Fill all of this colour": Shift every frame, Ctrl (Cmd) every layer, both together all of both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub every_frame: bool,
    pub every_layer: bool,
}

pub const EMPTY_SPOT: &str = "That pixel is empty. Click a coloured pixel to swap its colour everywhere.";

/// The pixel drawings a scope reaches from this layer and frame, each with the layer it sits on (for its grid): this layer's cel at the frame,
/// or all of this layer's cels (every frame), on this layer or on every unlocked pixel layer (every layer). A drawing held on several cels counts once.
pub fn scope_drawings(doc: &Value, active_layer_id: &str, frame: f64, scope: Scope) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = Vec::new();
    for layer in list(doc, "layers") {
        let mine = s(layer, "id") == Some(active_layer_id);
        if s(layer, "kind") != Some("pixel") || !(mine || scope.every_layer) || (!mine && fl_doc::jv::has(layer, "locked")) {
            continue;
        }
        for c in list(layer, "cels") {
            let (start, length) = (f_or(c, "start", 0.0), f_or(c, "length", 1.0));
            if !scope.every_frame && !(frame >= start && frame < start + length) {
                continue;
            }
            let Some(id) = s(c, "drawingId") else { continue };
            if !out.iter().any(|(d, _)| d == id) && doc.get("drawings").and_then(|d| d.get(id)).is_some_and(|d| s(d, "kind") == Some("pixel")) {
                out.push((id.to_string(), layer.clone()));
            }
        }
    }
    out
}

impl Draw {
    /// Swaps the colour under the pointer for colour A in every drawing the scope reaches, as one undo step.
    #[allow(clippy::too_many_arguments)]
    fn recolour_everywhere(&mut self, cx: &mut Cx, layer: &Value, base: &[u8], at: (usize, i64, i64), colour: [u8; 4], tolerance: f64, scope: Scope) {
        let (gw, px, py) = at;
        let i = (py as usize * gw + px as usize) * 4;
        let target = [base[i], base[i + 1], base[i + 2], base[i + 3]];
        if target[3] == 0 {
            return self.hints.push(EMPTY_SPOT.into());
        }
        let frame = cx.store.ui().frame;
        let doc = cx.store.doc();
        let palette = doc_palette(doc);
        let mut swaps: Vec<(String, Placed)> = Vec::new();
        for (id, owner) in scope_drawings(doc, s(layer, "id").unwrap_or(""), frame, scope) {
            let Some(d) = fl_format::packed::drawing(doc, &id) else { continue };
            let d = &*d;
            let (w, h) = pixel_grid(doc, &owner);
            let to = if fl_doc::jv::has(&owner, "paletteLock") { snap_to_palette(colour, &palette) } else { colour };
            let grid = place_on_grid(&super::block_placed(d, &cx.store.blobs), w, h);
            let r = recolour_like(&grid, target, to, tolerance);
            if r.changed > 0 {
                swaps.push((id, fl_doc_trim(r.pixels, w, h)));
            }
        }
        if swaps.is_empty() {
            return self.hints.push(SAME.into());
        }
        let mut keyed = Vec::new();
        for (id, placed) in swaps {
            let key = format!("recolour:{}", fl_doc::doc::uid("s"));
            let (x, y, w, h) = (placed.x, placed.y, placed.width, placed.height);
            cx.store.blobs.insert(key.clone(), placed.pixels);
            keyed.push((id, key, x, y, w, h));
        }
        let label = match (scope.every_frame, scope.every_layer) {
            (true, true) => "Recolour in every layer and frame",
            (true, false) => "Recolour in every frame",
            _ => "Recolour in every layer",
        };
        cx.store.update(
            label,
            move |d| {
                for (id, key, x, y, w, h) in keyed {
                    if let Some(Value::Object(o)) = d.at(&path!["drawings", &id]) {
                        o.insert("width".into(), json!(w));
                        o.insert("height".into(), json!(h));
                        o.insert("pixels".into(), json!({"$blob": key}));
                        for (k, v) in [("x", x), ("y", y)] {
                            if v != 0 {
                                o.insert(k.into(), json!(v));
                            } else {
                                o.shift_remove(k);
                            }
                        }
                    }
                }
            },
            UpdateOpts::default(),
        );
    }
}

fn fl_doc_trim(pixels: Vec<u8>, gw: usize, gh: usize) -> Placed {
    crate::app::draw::dab::session::trim_pixels(pixels, gw, gh, 0, 0)
}

/// A whole-number position wrapped into 0..size-1 (`wrap`, `src/tiles/state.ts`).
pub fn wrap(n: i64, size: i64) -> i64 {
    n.rem_euclid(size.max(1))
}

/// The clicked pixel and its mirror images while mirror drawing is on (wrapped round in tile mode).
pub fn fill_points(x: i64, y: i64, w: usize, h: usize, opts: &super::settings::PixelOpts) -> Vec<(i64, i64)> {
    let m = make_mirror(opts.symmetry, w, h, opts.axis_x, opts.axis_y);
    mirror_points(&m, x, y)
        .into_iter()
        .map(|(px, py)| if opts.tile_mode { (wrap(px, w as i64), wrap(py, h as i64)) } else { (px, py) })
        .filter(|(px, py)| *px >= 0 && *py >= 0 && *px < w as i64 && *py < h as i64)
        .collect()
}

/// What the bucket treats as a wall when "Use lines from all layers" is on: whatever is drawn on the other visible layers, seen at the pixel
/// layer's own grid (`wallsFor`, `src/tools/fill-walls.ts`). One byte a pixel, 1 for a wall; None when there is none. Each layer is drawn on its
/// own, so a backdrop that covers the whole picture is told apart from line art (`walls_from_layers`).
pub fn walls_for(doc: &Value, blobs: &fl_format::load::Blobs, layer: &Value, frame: f64) -> Option<Vec<u8>> {
    let (gw, gh) = pixel_grid(doc, layer);
    let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
    let id = s(layer, "id")?;
    let others: Vec<String> = list(doc, "layers").iter().filter(|l| s(l, "id") != Some(id) && fl_doc::jv::has(l, "visible") && s(l, "kind") != Some("camera")).filter_map(|l| s(l, "id").map(String::from)).collect();
    let view = fl_render::View { width: gw as u32, height: gh as u32, transform: [1.0 / ps, 0.0, 0.0, 1.0 / ps, 0.0, 0.0] };
    let opts = fl_render::RenderOptions { background: false, camera: false, dither: false, ..Default::default() };
    let mut drawn: Vec<Vec<u8>> = Vec::new();
    for other in &others {
        // This layer alone: the rest are hidden.
        let mut only = doc.clone();
        for l in only.get_mut("layers").and_then(Value::as_array_mut).into_iter().flatten() {
            let on = s(l, "id") == Some(other.as_str());
            l["visible"] = Value::Bool(on);
        }
        let scene = fl_render::build_scene_blobs(&only, blobs, frame, &opts, &view);
        if let Ok(img) = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()) {
            if (img.width, img.height) == (gw as u32, gh as u32) {
                drawn.push(img.rgba);
            }
        }
    }
    let refs: Vec<&[u8]> = drawn.iter().map(Vec::as_slice).collect();
    fl_geom::pixel_fill::walls_from_layers(&refs, gw, gh)
}

#[cfg(test)]
mod soften_tests {
    use super::soften_edge;

    #[test]
    fn only_the_rim_of_a_patch_is_half_painted_and_the_middle_stays_whole() {
        // A 5 wide row of 3: the middle 3 by 1 filled in red over white.
        let (gw, gh) = (5, 3);
        let white = [255u8, 255, 255, 255];
        let red = [255u8, 0, 0, 255];
        let base: Vec<u8> = (0..gw * gh).flat_map(|_| white).collect();
        let mut filled = base.clone();
        for x in 1..4 {
            for y in 0..gh {
                filled[(y * gw + x) * 4..(y * gw + x) * 4 + 4].copy_from_slice(&red);
            }
        }
        let soft = soften_edge(&base, &filled, gw, gh);
        let px = |x: usize, y: usize| soft[(y * gw + x) * 4..(y * gw + x) * 4 + 4].to_vec();
        assert_eq!(px(2, 1), red.to_vec(), "inside stays whole");
        assert_eq!(px(0, 1), white.to_vec(), "outside untouched");
        // The rim pixel is between white and red.
        let rim = px(1, 1);
        assert_eq!(rim[0], 255);
        assert!(rim[1] > 100 && rim[1] < 160, "half way: {rim:?}");
    }

    #[test]
    fn a_rim_over_nothing_is_half_see_through() {
        let (gw, gh) = (3, 1);
        let base = vec![0u8; gw * gh * 4];
        let mut filled = base.clone();
        filled[4..8].copy_from_slice(&[0, 0, 255, 255]);
        let soft = soften_edge(&base, &filled, gw, gh);
        assert_eq!(&soft[4..8], &[0, 0, 255, 128]);
    }
}

#[cfg(test)]
mod streak_tests {
    use super::*;

    #[test]
    fn the_tip_comes_on_the_third_fill_of_the_same_colour_in_a_row_and_only_then() {
        let (red, blue, green) = ([255, 0, 0, 255], [0, 0, 255, 255], [0, 255, 0, 255]);
        let mut s = Streak::default();
        assert!(!s.note(red, blue));
        assert!(!s.note(red, blue));
        assert!(s.note(red, blue));
        assert!(!s.note(red, blue));
        // A different colour clicked, or a different colour A, starts again.
        let mut s = Streak::default();
        assert!(!s.note(red, blue));
        assert!(!s.note(green, blue));
        assert!(!s.note(red, blue));
        assert!(!s.note(red, green));
        assert!(!s.note(red, green));
        assert!(s.note(red, green));
    }
}
