//! The paint bucket on a pixel layer (`src/tools/fill.ts`, `fillPixels`): a flood fill of the clicked colour on the whole grid.

use super::edit::doc_palette;
use crate::app::draw::bucket::{NO_FILL, ON_LINE, OUTSIDE, SAME};
use crate::app::draw::dab::{pixel_grid, session::Placed};
use crate::app::draw::edit::active_drawing;
use crate::app::draw::{Cx, Draw};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_geom::pixel_fill::{flood_fill_points, FillMode, PixelFillOptions};
use fl_pen::stream::ToolPointer;
use fl_pixel::ink::{make_mirror, mirror_points, snap_to_palette};
use fl_pixel::mask::{mix_pixel, Mask};
use serde_json::Value;

/// A Colour match percentage as a per channel difference, 0 to 255 (`toleranceBytes`).
pub fn tolerance_bytes(percent: f64) -> f64 {
    percent.clamp(0.0, 100.0) / 100.0 * 255.0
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
        let (ui_color, fill_color) = {
            let ui = cx.store.ui();
            (ui.color.clone(), ui.fill_color.clone())
        };
        // The bucket pours Paint in the Pixel workspace, the fill colour elsewhere.
        let colour = if self.px.opts.paint_wells { Some(ui_color) } else { fill_color }.filter(|c| !c.is_empty());
        let Some(colour) = colour else { return self.hints.push(NO_FILL.into()) };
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
        let color = if fl_doc::jv::has(&layer, "paletteLock") { snap_to_palette(rgba, &doc_palette(doc)) } else { rgba };
        let fo = self.fill;
        let (gw, gh) = pixel_grid(doc, &layer);
        let ui = cx.store.ui();
        let existing = active_drawing(doc, ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).cloned();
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
                if on_wall(px, py) {
                    return self.hints.push(ON_LINE.into());
                }
                (vec![0u8; gw * gh * 4], None)
            }
        };
        let r = flood_fill_points(&base, gw, gh, &points, color, &PixelFillOptions { mode, wrap: wrap_on, tolerance, walls: walls.as_deref() });
        if existing.is_some() && r.changed == 0 {
            return self.hints.push(SAME.into());
        }
        let filled = match &mask {
            Some(m) => clip_to_mask(&base, &r.pixels, m),
            None => r.pixels,
        };
        let placed = fl_doc_trim(filled, gw, gh);
        self.commit_block(cx, "Fill", placed, false, None);
        self.pop = Some(crate::app::draw::Pop { x: px as f64 * ps + ps / 2.0, y: py as f64 * ps + ps / 2.0, color: colour, at: std::time::Instant::now() });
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
