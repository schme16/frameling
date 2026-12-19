//! Pixel layers and tilemaps as images (`drawDrawing` in `src/core/render.ts` and `src/tiles/map.ts`).
//!
//! A pixel drawing is a block of straight-alpha RGBA bytes that sits at art pixel (x, y) and is drawn `pixelSize` times as
//! big with image smoothing off: every art pixel is a hard block. A tilemap is the same thing one step on: its tiles are
//! laid into one bitmap at tile-pixel size (each tile flipped or turned as its cell says) and that bitmap is drawn like a
//! pixel drawing, at the map's origin.
//!
//! Both come out as [`Bitmap`]s with the f64 matrix that takes bitmap pixels to the picture. Only the part of the bitmap the
//! picture can see is cut out and kept, so a huge drawing or map zoomed in on stays small, and the numbers in an op are
//! the size of the view (the same promise every op makes, see `scene.rs`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use crate::cache::{Fresh, Hasher, Reader};
use fl_doc::jv::{f_or, list, s};
use fl_format::blobs::Links;
use fl_format::load::Blobs;
use kurbo::{Affine, Point, Rect};
use serde_json::Value;
use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

/// The tile size a document without a tileset has (`DEFAULT_TILE_SIZE`).
pub const DEFAULT_TILE_SIZE: f64 = 16.0;
/// A map is laid into one bitmap when the part in view has at most this many pixels (`MAP_CACHE_MAX_PIXELS`); a bigger
/// one is drawn tile by tile.
pub const MAP_BITMAP_MAX_PIXELS: u64 = 16_000_000;
/// The biggest side of a bitmap the back ends are given.
pub const MAX_SIDE: u32 = 16_384;

const FLIP_X: u32 = 0x8000_0000;
const FLIP_Y: u32 = 0x4000_0000;
const FLIP_D: u32 = 0x2000_0000;
const KEY_MASK: u32 = 0x0fff_ffff;

/// Straight (not premultiplied) RGBA, 8 bits a channel, shared between the scene and the back ends.
#[derive(Clone, Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    /// The same bytes for Vello, which wants them as a blob (made once, so the card can tell it has seen them).
    pub image: ImageData,
    /// Set on a whole pixel layer's block (the document's own bytes, shared, not a copy): the card keeps these as textures of
    /// their own and sends only the rectangles that changed since it last saw this layer, which these links help it find.
    pub links: Option<Links>,
    /// For a cut taken out of a document's own bytes: keeps the address of those bytes from being used by another block while
    /// this cut is remembered by it (see `pixel_drawing_cached`). Costs no memory beyond the counter.
    pub anchor: Option<std::sync::Weak<Vec<u8>>>,
}

/// A pixel block of at least this many pixels is kept on the card as a texture of its own.
pub const LAYER_MIN_PIXELS: u64 = 1_000_000;
/// The biggest side of a layer the card keeps whole (the biggest picture Vello's atlas holds).
pub const LAYER_MAX_SIDE: u32 = 8192;

impl Bitmap {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Bitmap {
        Bitmap::shared(width, height, Arc::new(rgba), None)
    }

    /// A bitmap over bytes that live somewhere else too (a document's own pixels), not copied.
    pub fn shared(width: u32, height: u32, rgba: Arc<Vec<u8>>, links: Option<Links>) -> Bitmap {
        let image = ImageData { data: Blob::new(rgba.clone()), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width, height };
        Bitmap { width, height, rgba, image, links, anchor: None }
    }
}

/// A bitmap and the matrix that takes its pixels to the picture.
pub type Placed = (Arc<Bitmap>, Affine);

/// A pixel drawing's size and its bytes, padded with see-through pixels if the file held fewer than it should. None when the
/// drawing has nothing painted.
fn pixels_of<'a>(d: &Value, blobs: &'a Blobs) -> Option<(u32, u32, Cow<'a, [u8]>)> {
    let (w, h) = (f_or(d, "width", 0.0), f_or(d, "height", 0.0));
    if !(w >= 1.0 && h >= 1.0) || w > 65_535.0 || h > 65_535.0 {
        return None;
    }
    let (w, h) = (w as u32, h as u32);
    let key = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str)?;
    let bytes = blobs.get(key)?;
    let need = w as usize * h as usize * 4;
    Some((w, h, if bytes.len() >= need { Cow::Borrowed(&bytes[..need]) } else { Cow::Owned([bytes.as_slice(), &vec![0; need - bytes.len()]].concat()) }))
}

/// The part of a `w` x `h` pixel block a picture of `view` size can see through `t` (block pixels to picture), as whole
/// pixels with a pixel to spare each side: (x0, y0, x1, y1), end exclusive. None when none of it shows.
fn visible(t: &Affine, w: u32, h: u32, view: (f64, f64)) -> Option<(u32, u32, u32, u32)> {
    let det = t.determinant();
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let inv = t.inverse();
    let corners = [inv * Point::new(0.0, 0.0), inv * Point::new(view.0, 0.0), inv * Point::new(0.0, view.1), inv * Point::new(view.0, view.1)];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in corners {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let (x0, y0) = ((x0.floor() - 1.0).max(0.0), (y0.floor() - 1.0).max(0.0));
    let (x1, y1) = ((x1.ceil() + 1.0).min(w as f64), (y1.ceil() + 1.0).min(h as f64));
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
}

/// A pixel drawing, ready to lay on the picture: `m` is the layer's matrix to the picture, `pixel_size` the layer's.
/// None when nothing of it shows.
pub fn pixel_drawing(d: &Value, blobs: &Blobs, pixel_size: f64, m: &Affine, view: (f64, f64)) -> Option<Placed> {
    pixel_drawing_cached(d, blobs, pixel_size, m, view, None)
}

/// [`pixel_drawing`] that keeps what it made in the caches (`cache.rs`). A drawing seen whole is not copied at all: the bitmap
/// shares the document's own bytes (and is one the card keeps as a texture, see `Bitmap::links`). A drawing zoomed in on is cut
/// down to the part in view, and that cut is kept, so it is made again only when the drawing or the view's part of it changes.
pub fn pixel_drawing_cached(d: &Value, blobs: &Blobs, pixel_size: f64, m: &Affine, view: (f64, f64), cache: Option<(&Reader, &mut Fresh)>) -> Option<Placed> {
    let (w, h) = (f_or(d, "width", 0.0), f_or(d, "height", 0.0));
    if !(w >= 1.0 && h >= 1.0) || w > 65_535.0 || h > 65_535.0 {
        return None;
    }
    let (w, h) = (w as u32, h as u32);
    let key = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str)?;
    let shared = blobs.get_shared(key)?;
    let need = w as usize * h as usize * 4;
    let t = *m * Affine::translate((f_or(d, "x", 0.0) * pixel_size, f_or(d, "y", 0.0) * pixel_size)) * Affine::scale(pixel_size);
    let (x0, y0, x1, y1) = visible(&t, w, h, view)?;
    // A big drawing is the card's to keep, whole, as a texture of its own (`layers.rs`; Vello's atlas takes up to 8192 a side), so
    // the part in view is not cut out of it: nothing is copied, whatever the zoom or pan.
    if w as u64 * h as u64 >= LAYER_MIN_PIXELS && w <= LAYER_MAX_SIDE && h <= LAYER_MAX_SIDE && shared.len() == need {
        return Some((Arc::new(Bitmap::shared(w, h, shared.clone(), Some(blobs.links()))), t));
    }
    if x1 - x0 > MAX_SIDE || y1 - y0 > MAX_SIDE {
        return None;
    }
    let place = t * Affine::translate((x0 as f64, y0 as f64));
    // The bytes themselves (their address) say which drawing this is: the document never changes a blob, it makes a new one.
    let mut hs = Hasher::default();
    for v in [Arc::as_ptr(shared) as usize as u64, shared.len() as u64, w as u64, h as u64, x0 as u64, y0 as u64, x1 as u64, y1 as u64] {
        hs.u64(v);
    }
    let k = hs.key();
    if let Some((reader, _)) = &cache {
        if let Some(b) = reader.bitmap(k) {
            return Some((b, place));
        }
    }
    let (_, _, bytes) = pixels_of(d, blobs)?;
    let mut out = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
    for y in y0..y1 {
        let row = (y * w + x0) as usize * 4;
        out.extend_from_slice(&bytes[row..row + (x1 - x0) as usize * 4]);
    }
    let mut bmp = Bitmap::new(x1 - x0, y1 - y0, out);
    // The cut is remembered by the address of the bytes it came from, so that address must not be given to another block.
    bmp.anchor = Some(Arc::downgrade(shared));
    let bmp = Arc::new(bmp);
    if let Some((_, fresh)) = cache {
        fresh.bitmap(k, bmp.clone());
    }
    Some((bmp, place))
}

// ---------------------------------------------------------------- pixel text kept as words

/// The pixel text a pixel drawing keeps as words (`texts`), each turned into hard-edged pixels in its font and laid over the drawing's
/// own pixels, later ones on top. `leave` names texts not to draw (the one being typed into, which the Text tool draws itself). Each
/// text's pixels are kept in the caches by what it says, so a text is turned into pixels again only when it changes.
pub fn pixel_texts_cached(d: &Value, pixel_size: f64, m: &Affine, view: (f64, f64), mut cache: Option<(&Reader, &mut Fresh)>, leave: &dyn Fn(&str) -> bool) -> Vec<Placed> {
    let mut out = Vec::new();
    for v in list(d, "texts") {
        let Some(k) = fl_text::pixel::KeptText::from_json(v) else { continue };
        if leave(&k.id) || k.text.trim().is_empty() {
            continue;
        }
        let l = k.layout();
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for r in &l.rects {
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.x + r.w);
            y1 = y1.max(r.y + r.h);
        }
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let t = *m * Affine::translate(((k.x + x0) as f64 * pixel_size, (k.y + y0) as f64 * pixel_size)) * Affine::scale(pixel_size);
        if visible(&t, (x1 - x0) as u32, (y1 - y0) as u32, view).is_none() {
            continue;
        }
        let mut hs = Hasher::default();
        hs.str("pixel text");
        hs.value(v, &[]);
        let key = hs.key();
        if let Some((reader, _)) = &cache {
            if let Some(b) = reader.bitmap(key) {
                out.push((b, t));
                continue;
            }
        }
        let Some((_, _, w, h, px)) = fl_text::pixel::block_of(&l, &k.color) else { continue };
        let bmp = Arc::new(Bitmap::new(w, h, px));
        if let Some((_, fresh)) = cache.as_mut() {
            fresh.bitmap(key, bmp.clone());
        }
        out.push((bmp, t));
    }
    out
}

// ---------------------------------------------------------------- tilemaps

/// A tile's orientation as `[a, b, c, d]`, acting on centred coordinates: (u, v) -> (a u + c v, b u + d v). The diagonal
/// mirror goes first, then left-right, then top-bottom (`flagMatrix`).
pub fn flag_matrix(flags: u32) -> [f64; 4] {
    let mut m = [1.0, 0.0, 0.0, 1.0];
    if flags & FLIP_D != 0 {
        m = [0.0, 1.0, 1.0, 0.0];
    }
    if flags & FLIP_X != 0 {
        m = [-m[0], m[1], -m[2], m[3]];
    }
    if flags & FLIP_Y != 0 {
        m = [m[0], -m[1], m[2], -m[3]];
    }
    m
}

/// Which of a tile's frames shows at a document frame (animated tiles loop from frame 0): `tileFrameIndex`.
fn tile_frame_index(tile: &Value, frame: f64) -> usize {
    let frames = list(tile, "frames");
    if frames.len() <= 1 {
        return 0;
    }
    let dur = |f: &Value| f_or(f, "duration", 1.0).max(1.0);
    let total = frames.iter().map(dur).sum::<f64>().max(1.0);
    let mut t = ((frame % total) + total) % total;
    for (i, f) in frames.iter().enumerate() {
        t -= dur(f);
        if t < 0.0 {
            return i;
        }
    }
    0
}

/// One tile as pixels: a see-through 1 x 1 stands in for a drawing with nothing painted, as the canvas does.
struct TileSrc<'a> {
    w: u32,
    h: u32,
    bytes: Cow<'a, [u8]>,
    /// Nothing in it shows (every alpha is 0), so laying it changes nothing.
    blank: bool,
    /// Every see-through pixel is all zeros, so copying the tile onto an empty slot is the same as laying it pixel by pixel.
    clean: bool,
}

impl<'a> TileSrc<'a> {
    fn new(w: u32, h: u32, bytes: Cow<'a, [u8]>) -> Self {
        let blank = bytes.chunks_exact(4).all(|p| p[3] == 0);
        let clean = bytes.chunks_exact(4).all(|p| p[3] != 0 || p[..3] == [0, 0, 0]);
        TileSrc { w, h, bytes, blank, clean }
    }
}

/// The pixels each tile key shows at a frame, found once.
struct Tiles<'a> {
    doc: &'a Value,
    blobs: &'a Blobs,
    frame: f64,
    found: HashMap<u32, Option<TileSrc<'a>>>,
}

impl<'a> Tiles<'a> {
    fn get(&mut self, key: u32) -> Option<&mut TileSrc<'a>> {
        if !self.found.contains_key(&key) {
            let (doc, blobs, frame) = (self.doc, self.blobs, self.frame);
            let tile = doc.get("tileset").map(|t| list(t, "tiles")).and_then(|ts| ts.iter().find(|t| f_or(t, "key", -1.0) == key as f64));
            let d = tile.and_then(|t| list(t, "frames").get(tile_frame_index(t, frame))).and_then(|f| s(f, "drawingId")).and_then(|id| doc.get("drawings").and_then(|ds| ds.get(id))).filter(|d| s(d, "kind") == Some("pixel"));
            let src = d.map(|d| match pixels_of(d, blobs) {
                Some((w, h, bytes)) => TileSrc::new(w, h, bytes),
                None => TileSrc::new(1, 1, Cow::Owned(vec![0; 4])),
            });
            self.found.insert(key, src);
        }
        self.found.get_mut(&key).and_then(Option::as_mut)
    }
}

/// Lays `src` (nearest neighbour, scaled to `tw` x `th`) into the slot at (`sx`, `sy`) of a bitmap `dw` wide, turned as `flags`
/// say, as `drawTileAt` does: p = M (s - half) + half + slot, over what is already there.
#[allow(clippy::too_many_arguments)]
fn lay_tile(dst: &mut [u8], dw: i64, dh: i64, sx: i64, sy: i64, src: &TileSrc, flags: u32, tw: u32, th: u32) {
    let [a, b, c, d] = flag_matrix(flags);
    let (hw, hh) = (tw as f64 / 2.0, th as f64 / 2.0);
    // Where the turned tile lands: centred on the slot.
    let (cx, cy) = (sx as f64 + hw, sy as f64 + hh);
    let (ex, ey) = ((a.abs() * tw as f64 + c.abs() * th as f64) / 2.0, (b.abs() * tw as f64 + d.abs() * th as f64) / 2.0);
    let (x0, x1) = (((cx - ex).floor() as i64).max(0), ((cx + ex).ceil() as i64).min(dw));
    let (y0, y1) = (((cy - ey).floor() as i64).max(0), ((cy + ey).ceil() as i64).min(dh));
    for y in y0..y1 {
        for x in x0..x1 {
            // The pixel's middle, back through the turn (M is a flip or a quarter turn, so its inverse is its transpose).
            let (qx, qy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            let (u, v) = (a * qx + b * qy + hw, c * qx + d * qy + hh);
            if u < 0.0 || v < 0.0 || u >= tw as f64 || v >= th as f64 {
                continue;
            }
            let (ix, iy) = (((u * src.w as f64 / tw as f64) as usize).min(src.w as usize - 1), ((v * src.h as f64 / th as f64) as usize).min(src.h as usize - 1));
            let p = (iy * src.w as usize + ix) * 4;
            let px = &src.bytes[p..p + 4];
            if px[3] == 0 {
                continue;
            }
            let o = (y as usize * dw as usize + x as usize) * 4;
            blend_px(&mut dst[o..o + 4], px);
        }
    }
}

/// [`lay_tile`] for a tile whose pixels are the slot's own (no scaling), and whose turn keeps it inside its slot (any flip, and
/// the diagonal one too when the slot is square). Every pixel's middle lands exactly in the middle of one source pixel, so this is
/// the same answer as the general version worked with whole numbers, and it needs no clipping: the slot lies inside `band`, a
/// strip of rows `dw` wide whose first row is the slot's first row.
fn lay_tile_exact(band: &mut [u8], dw: usize, sx: usize, src: &TileSrc, flags: u32, tw: u32, th: u32) {
    let [a, b, c, d] = flag_matrix(flags).map(|v| v as i32);
    let (tw, th) = (tw as i32, th as i32);
    for dy in 0..th {
        let qy = 2 * dy + 1 - th;
        let row = dy as usize * dw + sx;
        for dx in 0..tw {
            let qx = 2 * dx + 1 - tw;
            // Twice the source coordinate is odd, so half of it rounded down is the source pixel.
            let (ix, iy) = ((a * qx + b * qy + tw) >> 1, (c * qx + d * qy + th) >> 1);
            let p = (iy * tw + ix) as usize * 4;
            let px = &src.bytes[p..p + 4];
            if px[3] == 0 {
                continue;
            }
            let o = (row + dx as usize) * 4;
            blend_px(&mut band[o..o + 4], px);
        }
    }
}

/// [`lay_tile_exact`] onto a slot that is still empty, for a `clean` tile: pixels are copied, whole rows at a time when the turn
/// leaves rows as rows.
fn lay_tile_copy(band: &mut [u8], dw: usize, sx: usize, src: &TileSrc, flags: u32, tw: u32, th: u32) {
    let (tw, th) = (tw as usize, th as usize);
    if flags & FLIP_D != 0 {
        // A diagonal turn: (dx, dy) takes the source pixel the mirror gives, the flips then decide which way along each side.
        let [a, b, c, d] = flag_matrix(flags).map(|v| v as i32);
        for dy in 0..th {
            let qy = 2 * dy as i32 + 1 - th as i32;
            for dx in 0..tw {
                let qx = 2 * dx as i32 + 1 - tw as i32;
                let (ix, iy) = ((a * qx + b * qy + tw as i32) >> 1, (c * qx + d * qy + th as i32) >> 1);
                let p = (iy as usize * tw + ix as usize) * 4;
                let o = (dy * dw + sx + dx) * 4;
                band[o..o + 4].copy_from_slice(&src.bytes[p..p + 4]);
            }
        }
        return;
    }
    for dy in 0..th {
        let sy = if flags & FLIP_Y != 0 { th - 1 - dy } else { dy };
        let from = &src.bytes[sy * tw * 4..(sy + 1) * tw * 4];
        let o = (dy * dw + sx) * 4;
        let to = &mut band[o..o + tw * 4];
        if flags & FLIP_X == 0 {
            to.copy_from_slice(from);
        } else {
            for (t, f) in to.chunks_exact_mut(4).zip(from.chunks_exact(4).rev()) {
                t.copy_from_slice(f);
            }
        }
    }
}

/// One straight-alpha pixel laid over what is at `dst`.
#[inline(always)]
fn blend_px(dst: &mut [u8], px: &[u8]) {
    if px[3] == 255 || dst[3] == 0 {
        dst.copy_from_slice(px);
    } else {
        let (sa, da) = (px[3] as f32 / 255.0, dst[3] as f32 / 255.0);
        let oa = sa + da * (1.0 - sa);
        for k in 0..3 {
            dst[k] = ((px[k] as f32 * sa + dst[k] as f32 * da * (1.0 - sa)) / oa).round() as u8;
        }
        dst[3] = (oa * 255.0).round() as u8;
    }
}

/// Where the first slot of a map starts, in art pixels (`tileOrigin`, before the pixel size).
fn tile_origin(doc: &Value) -> (f64, f64) {
    let Some(ts) = doc.get("tileset") else { return (0.0, 0.0) };
    let (gx, gy) = (f_or(ts, "gridX", 0.0), f_or(ts, "gridY", 0.0));
    (if gx > 0.0 { gx - f_or(ts, "tileWidth", DEFAULT_TILE_SIZE) } else { 0.0 }, if gy > 0.0 { gy - f_or(ts, "tileHeight", DEFAULT_TILE_SIZE) } else { 0.0 })
}

/// A tilemap drawing at `frame`: the bitmaps to lay on the picture, usually one. `m` is the layer's matrix to the picture.
pub fn tilemap(doc: &Value, blobs: &Blobs, d: &Value, frame: f64, pixel_size: f64, m: &Affine, view: (f64, f64)) -> Vec<Placed> {
    tilemap_cached(doc, blobs, d, frame, pixel_size, m, view, None)
}

/// [`tilemap`] that keeps the bitmap it lays in the caches (`cache.rs`) and finds it there the next time.
#[allow(clippy::too_many_arguments)]
pub fn tilemap_cached(doc: &Value, blobs: &Blobs, d: &Value, frame: f64, pixel_size: f64, m: &Affine, view: (f64, f64), cache: Option<(&Reader, &mut Fresh)>) -> Vec<Placed> {
    tilemap_with(doc, blobs, d, frame, pixel_size, m, view, MAP_BITMAP_MAX_PIXELS, cache)
}

/// [`tilemap`] with the biggest bitmap it will lay as an argument, so a test can force the tile-by-tile path.
#[allow(clippy::too_many_arguments)]
pub fn tilemap_with(doc: &Value, blobs: &Blobs, d: &Value, frame: f64, pixel_size: f64, m: &Affine, view: (f64, f64), max_pixels: u64, cache: Option<(&Reader, &mut Fresh)>) -> Vec<Placed> {
    let ts = doc.get("tileset");
    let tw = ts.map_or(DEFAULT_TILE_SIZE, |t| f_or(t, "tileWidth", DEFAULT_TILE_SIZE));
    let th = ts.map_or(DEFAULT_TILE_SIZE, |t| f_or(t, "tileHeight", DEFAULT_TILE_SIZE));
    let (columns, rows) = (f_or(d, "columns", 0.0), f_or(d, "rows", 0.0));
    let cells = list(d, "cells");
    if !(columns >= 1.0 && rows >= 1.0 && tw >= 1.0 && th >= 1.0) || cells.is_empty() {
        return Vec::new();
    }
    let (tw, th, columns, rows) = (tw as u32, th as u32, columns as u32, rows as u32);
    let (o, ps) = (tile_origin(doc), pixel_size);
    // Tile pixels (the whole map's bitmap) to the picture.
    let t = *m * Affine::translate((o.0 * ps, o.1 * ps)) * Affine::scale(ps);
    let Some((x0, y0, x1, y1)) = visible(&t, columns.saturating_mul(tw), rows.saturating_mul(th), view) else { return Vec::new() };
    // The slots in view.
    let (c0, c1) = (x0 / tw, x1.div_ceil(tw).min(columns));
    let (r0, r1) = (y0 / th, y1.div_ceil(th).min(rows));
    let mut tiles = Tiles { doc, blobs, frame, found: HashMap::new() };
    let cell = |col: u32, row: u32| cells.get(row as usize * columns as usize + col as usize).and_then(Value::as_f64).map_or(0, |v| v as u64 as u32);
    let mut cache = cache;
    let (bw, bh) = ((c1 - c0) as u64 * tw as u64, (r1 - r0) as u64 * th as u64);
    if bw * bh <= max_pixels && bw <= MAX_SIDE as u64 && bh <= MAX_SIDE as u64 {
        return lay_region(&mut tiles, &cell, &t, (tw, th), (c0, c1, r0, r1), &mut cache).into_iter().collect();
    }
    // Too much for one bitmap: laid in blocks of tiles, each a bitmap of its own that is kept the same way (so a big map that is not
    // being edited costs a lookup a block, not a picture of every tile each frame, and an edit lays only its own block again).
    let side = |per: u32| (((max_pixels / 4).max(1) as f64).sqrt().min(MAX_SIDE as f64) as u32 / per).max(1);
    let (cw, ch) = (side(tw), side(th));
    // The blocks sit on a grid of their own (not on the part in view), so a pan finds the blocks it had.
    let mut out = Vec::new();
    for gr in r0 / ch..r1.div_ceil(ch) {
        for gc in c0 / cw..c1.div_ceil(cw) {
            let region = (gc * cw, ((gc + 1) * cw).min(columns), gr * ch, ((gr + 1) * ch).min(rows));
            out.extend(lay_region(&mut tiles, &cell, &t, (tw, th), region, &mut cache));
        }
    }
    out
}

/// The tiles of columns `c0..c1` and rows `r0..r1` laid into one bitmap and placed on the picture (`t` takes tile pixels of the
/// whole map to the picture). The bitmap is looked up in the caches by the cells in the block and the pixels of the tiles they use.
fn lay_region(tiles: &mut Tiles, cell: &(dyn Fn(u32, u32) -> u32 + Sync), t: &Affine, (tw, th): (u32, u32), (c0, c1, r0, r1): (u32, u32, u32, u32), cache: &mut Option<(&Reader, &mut Fresh)>) -> Option<Placed> {
    // A block with nothing in it that shows (empty cells, tiles with nothing painted) draws nothing, so it is not laid at all.
    if !(r0..r1).any(|row| (c0..c1).any(|col| match cell(col, row) & KEY_MASK { 0 => false, k => tiles.get(k).is_some_and(|t| !t.blank) })) {
        return None;
    }
    let (bw, bh) = (((c1 - c0) * tw) as i64, ((r1 - r0) * th) as i64);
    let place = *t * Affine::translate(((c0 * tw) as f64, (r0 * th) as f64));
    // The bitmap is worked out from the cells in view, the size of a tile and the pixels of each tile the cells use.
    let mut key = None;
    if let Some((reader, _)) = cache {
        let mut h = Hasher::default();
        for v in [tw, th, c0, c1, r0, r1] {
            h.u64(v as u64);
        }
        let mut used: Vec<u32> = Vec::new();
        for row in r0..r1 {
            for col in c0..c1 {
                let v = cell(col, row);
                h.u64(v as u64);
                let k = v & KEY_MASK;
                if k != 0 && !used.contains(&k) {
                    used.push(k);
                }
            }
        }
        used.sort_unstable();
        for k in used {
            h.u64(k as u64);
            match tiles.get(k) {
                Some(src) => {
                    h.u64(src.w as u64 | (src.h as u64) << 32);
                    for c in src.bytes.chunks(8) {
                        let mut b = [0u8; 8];
                        b[..c.len()].copy_from_slice(c);
                        h.u64(u64::from_le_bytes(b));
                    }
                }
                None => h.u64(u64::MAX),
            }
        }
        let k = h.key();
        if let Some(bmp) = reader.bitmap(k) {
            return Some((bmp, place));
        }
        key = Some(k);
    }

    let mut out = vec![0u8; (bw * bh * 4) as usize];
    lay_all(&mut out, tiles, cell, (tw, th), (c0, c1, r0, r1));
    let bmp = Arc::new(Bitmap::new(bw as u32, bh as u32, out));
    if let (Some(k), Some((_, fresh))) = (key, cache) {
        fresh.bitmap(k, bmp.clone());
    }
    Some((bmp, place))
}

/// Lays the tiles of columns `c0..c1` and rows `r0..r1` into `out` (the block's bitmap, `(c1 - c0) * tw` wide). When every tile
/// that shows is the size of its slot (and a diagonal turn cannot spill over a non-square slot) the tiles are copied across with
/// whole numbers, a strip of tile rows to a thread; anything else goes through the general version one tile at a time. Both give
/// the same bytes.
fn lay_all(out: &mut [u8], tiles: &mut Tiles, cell: &(dyn Fn(u32, u32) -> u32 + Sync), (tw, th): (u32, u32), (c0, c1, r0, r1): (u32, u32, u32, u32)) {
    let (bw, bh) = (((c1 - c0) * tw) as i64, ((r1 - r0) * th) as i64);
    let mut used: Vec<u32> = Vec::new();
    let mut diagonal = false;
    for row in r0..r1 {
        for col in c0..c1 {
            let v = cell(col, row);
            let k = v & KEY_MASK;
            if k != 0 && !used.contains(&k) {
                used.push(k);
            }
            diagonal |= k != 0 && v & FLIP_D != 0;
        }
    }
    let mut plain = tw == th || !diagonal;
    for &k in &used {
        if let Some(src) = tiles.get(k) {
            plain &= src.blank || (src.w == tw && src.h == th);
        }
    }
    let found = &tiles.found;
    let src_of = |key: u32| found.get(&key).and_then(Option::as_ref).filter(|s| !s.blank);
    if plain {
        use rayon::prelude::*;
        let strip = (th as usize * bw as usize * 4).max(1);
        out.par_chunks_mut(strip).enumerate().for_each(|(i, band)| {
            let row = r0 + i as u32;
            for col in c0..c1 {
                let v = cell(col, row);
                if let Some(src) = src_of(v & KEY_MASK).filter(|_| v & KEY_MASK != 0) {
                    let (sx, flags) = (((col - c0) * tw) as usize, v & (FLIP_X | FLIP_Y | FLIP_D));
                    if src.clean {
                        lay_tile_copy(band, bw as usize, sx, src, flags, tw, th);
                    } else {
                        lay_tile_exact(band, bw as usize, sx, src, flags, tw, th);
                    }
                }
            }
        });
        return;
    }
    for row in r0..r1 {
        for col in c0..c1 {
            let v = cell(col, row);
            let key = v & KEY_MASK;
            if key == 0 {
                continue;
            }
            if let Some(src) = src_of(key) {
                lay_tile(out, bw, bh, ((col - c0) * tw) as i64, ((row - r0) * th) as i64, src, v & (FLIP_X | FLIP_Y | FLIP_D), tw, th);
            }
        }
    }
}

/// The rectangle of an image in the picture, for the scene to cull and to draw as a path.
pub fn image_quad(image: &Bitmap, t: &Affine) -> [Point; 4] {
    let r = Rect::new(0.0, 0.0, image.width as f64, image.height as f64);
    [*t * Point::new(r.x0, r.y0), *t * Point::new(r.x1, r.y0), *t * Point::new(r.x1, r.y1), *t * Point::new(r.x0, r.y1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole-number copy lays exactly the bytes the general version does, for every turn, square and not, with see-through,
    /// solid and half see-through pixels.
    #[test]
    fn exact_lay_matches_general_lay() {
        let mut seed = 99u64;
        let mut rnd = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        for (tw, th) in [(8u32, 8u32), (16, 16), (7, 7), (16, 8), (5, 9), (1, 1), (3, 1)] {
            let bytes: Vec<u8> = (0..tw * th * 4).map(|i| if i % 4 == 3 { [0, 255, 128, 255][rnd() as usize % 4] } else { rnd() as u8 }).collect();
            let src = TileSrc::new(tw, th, Cow::Owned(bytes));
            for flags in 0..8u32 {
                let flags = flags << 29;
                if tw != th && flags & FLIP_D != 0 {
                    continue;
                }
                // Two slots side by side, the second over a background, so the blend branch runs too.
                let (dw, dh) = (tw as usize * 2, th as usize);
                let bg: Vec<u8> = (0..dw * dh * 4).map(|i| if i % 4 == 3 { [0, 90, 255][rnd() as usize % 3] } else { rnd() as u8 }).collect();
                let (mut slow, mut fast) = (bg.clone(), bg);
                for slot in 0..2 {
                    lay_tile(&mut slow, dw as i64, dh as i64, (slot * tw) as i64, 0, &src, flags, tw, th);
                    lay_tile_exact(&mut fast, dw, (slot * tw) as usize, &src, flags, tw, th);
                }
                assert_eq!(slow, fast, "tile {tw}x{th}, flags {flags:#x}");
                // A clean tile (see-through pixels all zeros) on empty slots: the plain copy is the same again.
                let mut clean = src.bytes.to_vec();
                for p in clean.chunks_exact_mut(4).filter(|p| p[3] == 0) {
                    p.fill(0);
                }
                let src = TileSrc::new(tw, th, Cow::Owned(clean));
                assert!(src.clean);
                let (mut slow, mut copy) = (vec![0u8; dw * dh * 4], vec![0u8; dw * dh * 4]);
                for slot in 0..2 {
                    lay_tile(&mut slow, dw as i64, dh as i64, (slot * tw) as i64, 0, &src, flags, tw, th);
                    lay_tile_copy(&mut copy, dw, (slot * tw) as usize, &src, flags, tw, th);
                }
                assert_eq!(slow, copy, "copy of tile {tw}x{th}, flags {flags:#x}");
            }
        }
    }
}
