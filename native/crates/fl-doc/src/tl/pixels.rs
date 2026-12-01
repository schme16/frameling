//! The pixel-block helpers the timeline's edits lean on (`src/core/pixelBounds.ts`, `trimPixels`, `placeOnGrid`, `gridPixels`,
//! `setGridPixels`, `resizePixels` in `src/select/mask.ts`, and `hardenEdges` in `src/clipboard/plan.ts`). A pixel drawing keeps
//! only the painted part of its layer's art grid: a block of RGBA at (x, y) art pixels from the grid's top left.

use fl_format::load::img::trim_pixels;
use fl_format::load::Blobs;
use serde_json::{json, Value};

use crate::jv::{f_or, s};

/// A block of RGBA pixels placed on the art grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Block {
    pub fn is_blank(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// The bytes key of a pixel drawing.
pub fn pixels_key(d: &Value) -> Option<&str> {
    d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str)
}

/// The block a pixel drawing holds: nothing (0 by 0) when it isn't a pixel drawing, has no bytes, or the bytes are the wrong size.
pub fn block_of(d: &Value, blobs: &Blobs) -> Block {
    if s(d, "kind") != Some("pixel") {
        return Block::default();
    }
    let (w, h) = (f_or(d, "width", 0.0) as usize, f_or(d, "height", 0.0) as usize);
    match pixels_key(d).and_then(|k| blobs.get(k)) {
        Some(b) if w > 0 && h > 0 && b.len() == w * h * 4 => Block { x: f_or(d, "x", 0.0) as i64, y: f_or(d, "y", 0.0) as i64, width: w, height: h, pixels: b.clone() },
        _ => Block::default(),
    }
}

/// `drawingHasArt` for a pixel drawing: something in it that isn't fully see-through.
pub fn has_art(d: &Value, blobs: &Blobs) -> bool {
    let b = block_of(d, blobs);
    !b.is_blank() && !trim(&b.pixels, b.width, b.height, 0, 0).is_blank()
}

/// `trimPixels`: the smallest block holding every pixel that is not fully see-through, placed at (ox, oy).
pub fn trim(pixels: &[u8], w: usize, h: usize, ox: i64, oy: i64) -> Block {
    let (x, y, width, height, pixels) = trim_pixels(pixels, w, h, ox, oy);
    Block { x, y, width, height, pixels }
}

/// `placeOnGrid`: a block laid on a whole gw x gh grid, see-through where it has nothing (and cut where it runs past the edge).
pub fn place_on_grid(b: &Block, gw: usize, gh: usize) -> Vec<u8> {
    let mut out = vec![0u8; gw * gh * 4];
    if b.is_blank() {
        return out;
    }
    for y in 0..b.height as i64 {
        let gy = b.y + y;
        if gy < 0 || gy >= gh as i64 {
            continue;
        }
        let (x0, x1) = ((-b.x).max(0), (gw as i64 - b.x).min(b.width as i64));
        if x1 <= x0 {
            continue;
        }
        let from = (y as usize * b.width + x0 as usize) * 4;
        let to = (gy as usize * gw + (b.x + x0) as usize) * 4;
        let n = (x1 - x0) as usize * 4;
        out[to..to + n].copy_from_slice(&b.pixels[from..from + n]);
    }
    out
}

/// `resizePixels`: a pixel image cropped or padded to another size, kept at the top left.
pub fn resize_pixels(pixels: &[u8], width: usize, height: usize, to_w: usize, to_h: usize) -> Vec<u8> {
    if width == to_w && height == to_h {
        return pixels.to_vec();
    }
    let mut out = vec![0u8; to_w * to_h * 4];
    let w = width.min(to_w) * 4;
    for y in 0..height.min(to_h) {
        out[y * to_w * 4..y * to_w * 4 + w].copy_from_slice(&pixels[y * width * 4..y * width * 4 + w]);
    }
    out
}

/// `hardenEdges`: pixel art has no soft edges, so a pixel at least `threshold` there becomes fully there and the rest become
/// clear. Returns the pixels and how many were part see-through and got changed.
pub fn harden_edges(src: &[u8], threshold: u8) -> (Vec<u8>, usize) {
    let mut out = vec![0u8; src.len()];
    let mut softened = 0;
    for (o, p) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let a = p[3];
        if a > 0 && a < 255 {
            softened += 1;
        }
        if a >= threshold {
            o[..3].copy_from_slice(&p[..3]);
            o[3] = 255;
        }
    }
    (out, softened)
}

/// A pixel drawing from a whole gw x gh grid (`setGridPixels`): only the painted part is kept. The bytes are not put in the
/// drawing; `key` says where they will be, and the trimmed block is given back for whoever stores it.
pub fn drawing_from_grid(id: &str, key: &str, grid: &[u8], gw: usize, gh: usize) -> (Value, Block) {
    let t = trim(grid, gw, gh, 0, 0);
    let mut d = json!({"id": id, "kind": "pixel", "width": t.width, "height": t.height, "pixels": {"$blob": key}});
    if t.x != 0 {
        d["x"] = json!(t.x);
    }
    if t.y != 0 {
        d["y"] = json!(t.y);
    }
    (d, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(w: usize, h: usize, at: &[(usize, usize, [u8; 4])]) -> Vec<u8> {
        let mut v = vec![0u8; w * h * 4];
        for (x, y, c) in at {
            v[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(c);
        }
        v
    }

    #[test]
    fn a_grid_is_trimmed_to_what_is_painted_and_placed_back() {
        let g = px(6, 5, &[(2, 1, [9, 9, 9, 255]), (4, 3, [1, 2, 3, 128])]);
        let (d, b) = drawing_from_grid("p1", "k", &g, 6, 5);
        assert_eq!((d["width"].as_u64(), d["height"].as_u64(), d["x"].as_i64(), d["y"].as_i64()), (Some(3), Some(3), Some(2), Some(1)));
        assert_eq!(place_on_grid(&b, 6, 5), g);
    }

    #[test]
    fn a_blank_grid_gives_a_blank_drawing_with_no_corner() {
        let (d, b) = drawing_from_grid("p1", "k", &vec![0; 4 * 4 * 4], 4, 4);
        assert_eq!((d["width"].as_u64(), d["height"].as_u64()), (Some(0), Some(0)));
        assert!(d.get("x").is_none() && b.is_blank());
    }

    #[test]
    fn a_resize_keeps_the_top_left_and_pads_or_cuts() {
        let g = px(3, 2, &[(0, 0, [1, 1, 1, 255]), (2, 1, [2, 2, 2, 255])]);
        let bigger = resize_pixels(&g, 3, 2, 4, 3);
        assert_eq!(bigger.len(), 4 * 3 * 4);
        assert_eq!(&bigger[0..4], &[1, 1, 1, 255]);
        assert_eq!(&bigger[((4 + 2) * 4)..((4 + 2) * 4 + 4)], &[2, 2, 2, 255]);
        let smaller = resize_pixels(&g, 3, 2, 2, 1);
        assert_eq!(smaller, vec![1, 1, 1, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn edges_harden_at_half_and_count_the_softened() {
        let g = px(3, 1, &[(0, 0, [10, 20, 30, 127]), (1, 0, [10, 20, 30, 128]), (2, 0, [5, 5, 5, 255])]);
        let (out, softened) = harden_edges(&g, 128);
        assert_eq!(softened, 2);
        assert_eq!(&out[0..4], &[0, 0, 0, 0]);
        assert_eq!(&out[4..8], &[10, 20, 30, 255]);
        assert_eq!(&out[8..12], &[5, 5, 5, 255]);
    }
}
