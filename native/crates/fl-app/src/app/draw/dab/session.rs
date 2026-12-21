//! A pixel edit in progress (`src/tools/pixelSession.ts`). Nothing is copied from the drawing until a stroke first touches a tile:
//! the drawing's own block is read as it was, and a tile of it is copied (and written over) only where the stroke reaches. The stroke
//! also keeps its own picture, apart from the layer: for every pixel it touched, the colour it laid and how much of it (premultiplied,
//! the form the card wants), so the live picture is only the stroke, drawn over the page, and the layer is written once, when the pen lifts.
//!
//! The tiles are what the card is given: `take_dirty` hands over the rows that changed since the last frame, tile by tile, and the
//! tile's bytes are read from `overlay`. Only tiles the stroke reached exist at all.

use fl_dab::stroke::Surface;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

/// Blocks of at least this many bytes are copied on another thread while the stroke goes on.
const WORK_COPY_MIN: usize = 1 << 20;

/// The edge of a tile, in art pixels. A tile is 256 KB for each of the two pictures it keeps.
pub const TILE: usize = 256;

/// A block of straight RGBA bytes placed on the art grid (`Placed`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// When the block is the old one's size and place with only these rectangles changed (block pixels, end exclusive), what they are.
    /// The card sends a layer it keeps only these.
    pub changed: Option<Vec<[u32; 4]>>,
}

/// The drawing the stroke starts from: its block, where it sits on the grid. A new drawing has none.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    /// The drawing's bytes as the store holds them: shared, never copied for the stroke.
    pub pixels: Arc<Vec<u8>>,
}

/// The rows of a tile that changed since the card was last given it: inclusive, in the tile's own pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dirty {
    pub tile: usize,
    pub x0: u16,
    pub y0: u16,
    pub x1: u16,
    pub y1: u16,
}

type Box4 = (i64, i64, i64, i64);

fn widen(b: Option<Box4>, x: i64, y: i64) -> Option<Box4> {
    Some(match b {
        None => (x, y, x, y),
        Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
    })
}

pub struct Session {
    pub width: usize,
    pub height: usize,
    /// Document pixels to an art pixel, for placing the tiles on the page.
    pub pixel_size: f64,
    src: Block,
    across: usize,
    /// The finished pixels of the tiles the stroke touched (the old drawing with the stroke on it, exactly what is committed).
    result: Vec<Option<Box<[u8]>>>,
    /// The stroke alone, premultiplied: what the card draws over the page.
    overlay: Vec<Option<Box<[u8]>>>,
    dirty: BTreeMap<usize, (u16, u16, u16, u16)>,
    /// The same rows, kept for a live review (`take_share_dirty`), which asks at its own pace and must not take what the card is waiting for.
    share_dirty: BTreeMap<usize, (u16, u16, u16, u16)>,
    /// Whether a live review is following this stroke (`share_start`).
    share_on: bool,
    /// What changed in each tile since the stroke began (the part of `dirty` that is not forgotten each frame).
    changed_in: Vec<Option<(u16, u16, u16, u16)>>,
    /// A copy of the old block, made on another thread while the stroke is drawn, so the lift only lays the changed tiles onto it.
    work: Option<std::thread::JoinHandle<Vec<u8>>>,
    /// Every pixel the stroke changed, and those it left with some paint (paint only ever adds, so the second is what the block grows to).
    touched: Option<Box4>,
    painted: Option<Box4>,
    pub changed: bool,
    /// Moves every time pixels change, so the canvas knows there is something to draw.
    pub version: u64,
    /// Set for an edit that replaces pixels (the pixel pencil, the eraser, shapes): the tiles hold the whole picture, not only what the
    /// edit laid, and the canvas leaves this drawing (its id) off the page while it shows them.
    pub hide: Option<String>,
    /// Words kept on that drawing (their ids) that the tiles show themselves, as they are being moved: the page leaves them out too.
    pub words_out: Vec<String>,
    /// The pixel selection the stroke keeps to: it paints only inside it, and part way where the edge is soft (`PixelSession.clip`).
    clip: Option<fl_pixel::mask::Mask>,
}

impl Session {
    pub fn new(width: usize, height: usize, pixel_size: f64, src: Block) -> Session {
        let across = width.div_ceil(TILE);
        let n = across * height.div_ceil(TILE);
        // A big block is copied while the pen is down: the stroke takes far longer than the copy.
        let work = (src.pixels.len() >= WORK_COPY_MIN).then(|| {
            let from = src.pixels.clone();
            std::thread::spawn(move || (*from).clone())
        });
        Session { width, height, pixel_size, src, across, result: vec![None; n], overlay: vec![None; n], dirty: BTreeMap::new(), share_dirty: BTreeMap::new(), share_on: false, changed_in: vec![None; n], work, touched: None, painted: None, changed: false, version: 0, hide: None, words_out: Vec::new(), clip: None }
    }

    /// Keeps the stroke inside a selection of the same size as the grid (anything else is left alone).
    pub fn set_clip(&mut self, m: fl_pixel::mask::Mask) {
        if m.width == self.width && m.height == self.height {
            self.clip = Some(m);
        }
    }

    /// Makes this an edit that replaces pixels: every tile the old picture reaches is made now, with the old picture in both pictures of it,
    /// so what the canvas draws is the whole drawing as it will be, and `drawing` (the id of the one on the page) is left off the page.
    pub fn replace_mode(&mut self, drawing: String) {
        self.hide = Some(drawing);
        let s = &self.src;
        if s.width == 0 || s.height == 0 {
            return;
        }
        let (tx0, ty0) = (s.x.max(0) as usize / TILE, s.y.max(0) as usize / TILE);
        let tx1 = ((s.x + s.width as i64 - 1).max(0) as usize / TILE).min(self.across - 1);
        let ty1 = ((s.y + s.height as i64 - 1).max(0) as usize / TILE).min(self.result.len() / self.across - 1);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                self.fill_whole(ty * self.across + tx);
            }
        }
    }

    /// Fills tile `ti` of both pictures from the old picture and marks it all changed (for the card, not for the layer: nothing differs yet).
    fn fill_whole(&mut self, ti: usize) {
        let (tx, ty) = (ti % self.across, ti / self.across);
        let mut t = vec![0u8; TILE * TILE * 4].into_boxed_slice();
        self.fill_tile(&mut t, tx, ty);
        let mut o = t.clone();
        for p in o.chunks_exact_mut(4) {
            let a = p[3] as f64 / 255.0;
            for v in &mut p[..3] {
                *v = fl_dab::js_round(*v as f64 * a) as u8;
            }
        }
        self.result[ti] = Some(t);
        self.overlay[ti] = Some(o);
        self.dirty.insert(ti, (0, 0, (TILE - 1) as u16, (TILE - 1) as u16));
    }

    /// Puts everything back to how it was when the edit began (for a shape that is dragged out).
    pub fn reset(&mut self) {
        // A live review is told the rows that go back to how they were (a shape dragged out is made again at every move).
        if self.share_on {
            for ti in 0..self.changed_in.len() {
                if let Some(c) = self.changed_in[ti] {
                    self.share_dirty.insert(ti, c);
                }
            }
        }
        for ti in 0..self.result.len() {
            if self.result[ti].is_some() {
                self.fill_whole(ti);
            }
        }
        for c in &mut self.changed_in {
            *c = None;
        }
        self.touched = None;
        self.painted = None;
        self.changed = false;
        self.version += 1;
    }

    /// Where tile `i` is on the grid (its corner).
    pub fn tile_origin(&self, i: usize) -> (usize, usize) {
        ((i % self.across) * TILE, (i / self.across) * TILE)
    }

    /// The old picture's pixel (x, y), see-through outside the old block.
    pub fn base_at(&self, x: usize, y: usize) -> [u8; 4] {
        let s = &self.src;
        let (bx, by) = (x as i64 - s.x, y as i64 - s.y);
        if bx < 0 || by < 0 || bx >= s.width as i64 || by >= s.height as i64 {
            return [0; 4];
        }
        let i = (by as usize * s.width + bx as usize) * 4;
        [s.pixels[i], s.pixels[i + 1], s.pixels[i + 2], s.pixels[i + 3]]
    }

    fn fill_tile(&self, t: &mut [u8], tx: usize, ty: usize) {
        let s = &self.src;
        if s.width == 0 || s.height == 0 {
            return;
        }
        let (gx, gy) = ((tx * TILE) as i64, (ty * TILE) as i64);
        let (x0, x1) = (gx.max(s.x), (gx + TILE as i64).min(s.x + s.width as i64));
        if x1 <= x0 {
            return;
        }
        let (y0, y1) = (gy.max(s.y), (gy + TILE as i64).min(s.y + s.height as i64));
        for y in y0..y1 {
            let from = (((y - s.y) as usize) * s.width + (x0 - s.x) as usize) * 4;
            let to = (((y - gy) as usize) * TILE + (x0 - gx) as usize) * 4;
            let n = (x1 - x0) as usize * 4;
            t[to..to + n].copy_from_slice(&s.pixels[from..from + n]);
        }
    }

    /// The pixel as it is now: the old picture with what the stroke has put there.
    pub fn now_at(&self, x: usize, y: usize) -> [u8; 4] {
        match &self.result[(y / TILE) * self.across + x / TILE] {
            Some(t) => {
                let i = ((y % TILE) * TILE + x % TILE) * 4;
                [t[i], t[i + 1], t[i + 2], t[i + 3]]
            }
            None => self.base_at(x, y),
        }
    }

    /// Puts a finished pixel in, and (with the colour and share of paint that made it) the stroke's own picture.
    pub fn put(&mut self, x: usize, y: usize, px: [u8; 4], paint: Option<(&[f64; 4], f64)>) {
        let (mut px, mut paint) = (px, paint);
        if let Some(c) = &self.clip {
            let at = y * self.width + x;
            match &c.soft {
                Some(soft) => {
                    let k = soft[at];
                    if k == 0 {
                        return;
                    }
                    if k < 255 {
                        // A feathered edge: the new colour goes in part way, mixed with what was there.
                        px = fl_pixel::mask::mix_pixel(self.base_at(x, y), px, k);
                        paint = None;
                    }
                }
                None => {
                    if c.bits[at] == 0 {
                        return;
                    }
                }
            }
        }
        let ti = (y / TILE) * self.across + x / TILE;
        let i = ((y % TILE) * TILE + x % TILE) * 4;
        if self.result[ti].is_none() {
            if self.base_at(x, y) == px {
                return;
            }
            let mut t = vec![0u8; TILE * TILE * 4].into_boxed_slice();
            self.fill_tile(&mut t, x / TILE, y / TILE);
            self.result[ti] = Some(t);
        }
        let t = self.result[ti].as_mut().unwrap();
        if t[i..i + 4] == px {
            return;
        }
        t[i..i + 4].copy_from_slice(&px);
        // The stroke's own pixel: the colour it laid and how much (a share of its see-through), or, for paint that did not just go over
        // (a blend mode, a retouch), the pixel as it came out.
        let o = self.overlay[ti].get_or_insert_with(|| vec![0u8; TILE * TILE * 4].into_boxed_slice());
        let (r, g, b, a) = match paint {
            Some((c, s)) => {
                let sa = s.clamp(0.0, 1.0) * (c[3] / 255.0);
                let q = |v: f64| fl_dab::js_round(v.clamp(0.0, 255.0) * sa) as u8;
                (q(c[0]), q(c[1]), q(c[2]), fl_dab::js_round(sa * 255.0) as u8)
            }
            None => {
                let a = px[3] as f64 / 255.0;
                let q = |v: u8| fl_dab::js_round(v as f64 * a) as u8;
                (q(px[0]), q(px[1]), q(px[2]), px[3])
            }
        };
        o[i..i + 4].copy_from_slice(&[r, g, b, a]);
        self.changed = true;
        self.version += 1;
        let (lx, ly) = ((x % TILE) as u16, (y % TILE) as u16);
        self.dirty.entry(ti).and_modify(|d| *d = (d.0.min(lx), d.1.min(ly), d.2.max(lx), d.3.max(ly))).or_insert((lx, ly, lx, ly));
        if self.share_on {
            self.share_dirty.entry(ti).and_modify(|d| *d = (d.0.min(lx), d.1.min(ly), d.2.max(lx), d.3.max(ly))).or_insert((lx, ly, lx, ly));
        }
        let c = &mut self.changed_in[ti];
        *c = Some(match *c {
            Some(d) => (d.0.min(lx), d.1.min(ly), d.2.max(lx), d.3.max(ly)),
            None => (lx, ly, lx, ly),
        });
        let (xi, yi) = (x as i64, y as i64);
        self.touched = widen(self.touched, xi, yi);
        if px[3] != 0 {
            self.painted = widen(self.painted, xi, yi);
        }
    }

    /// The tiles' changed rows since the last call, and forgets them.
    pub fn take_dirty(&mut self) -> Vec<Dirty> {
        std::mem::take(&mut self.dirty).into_iter().map(|(tile, (x0, y0, x1, y1))| Dirty { tile, x0, y0, x1, y1 }).collect()
    }

    /// A live review starts following this stroke: from now its changes are kept for it, and everything so far counts as changed (a
    /// reviewer who comes in mid-stroke, or one that fell behind, is told it all). Calling it again does nothing.
    pub fn share_start(&mut self) {
        if self.share_on {
            return;
        }
        self.share_on = true;
        self.share_all();
    }

    /// Everything the stroke has changed so far counts as changed for the live review (it is told the stroke from the start). What a
    /// reviewer has of the old picture they have already: only the rows the stroke touched are ever sent.
    pub fn share_all(&mut self) {
        for (ti, c) in self.changed_in.iter().enumerate() {
            if let Some(c) = c {
                self.share_dirty.insert(ti, *c);
            }
        }
    }

    /// The tiles' changed rows since the live review last asked, and forgets them.
    pub fn take_share_dirty(&mut self) -> Vec<Dirty> {
        std::mem::take(&mut self.share_dirty).into_iter().map(|(tile, (x0, y0, x1, y1))| Dirty { tile, x0, y0, x1, y1 }).collect()
    }

    /// The stroke's own picture of a tile (premultiplied RGBA, `TILE` square).
    pub fn overlay(&self, tile: usize) -> Option<&[u8]> {
        self.overlay.get(tile)?.as_deref()
    }

    /// The finished drawing's block: the old block with the changed tiles on top, cut down to what is painted (`write`). Paint only ever
    /// adds, so the box is the old block and where the stroke left paint, and the block is cut again only when it is not already tight.
    /// When the box is the old one's, the copy made while the pen was down is used and only the changed tiles are laid on it, and the
    /// rectangles that changed are given back with it.
    pub fn finish(&mut self) -> Placed {
        let was = (self.src.width > 0 && self.src.height > 0).then_some((self.src.x, self.src.y, self.src.x + self.src.width as i64 - 1, self.src.y + self.src.height as i64 - 1));
        let r = match (was, self.painted) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
            (a, b) => a.or(b),
        };
        // Something was touched but nothing is left painted over an empty drawing: the drawing stays blank.
        let Some((x0, y0, x1, y1)) = r else { return Placed::default() };
        let (rx, ry, rw, rh) = (x0, y0, (x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
        let same_box = was == r;
        let s = &self.src;
        let mut out = if same_box {
            match self.work.take().map(|h| h.join()) {
                Some(Ok(v)) => v,
                _ => (*s.pixels).clone(),
            }
        } else {
            let mut out = vec![0u8; rw * rh * 4];
            // The old block, a band of rows to each thread when it is big.
            if s.width > 0 && s.height > 0 {
                let (ox, oy) = ((s.x - rx) as usize, (s.y - ry) as usize);
                let rows: Vec<(usize, &mut [u8])> = out.chunks_mut(rw * 4).enumerate().skip(oy).take(s.height).collect();
                let threads = if s.pixels.len() >= WORK_COPY_MIN { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) } else { 1 };
                let per = rows.len().div_ceil(threads).max(1);
                let src = &s.pixels;
                let width = s.width;
                std::thread::scope(|sc| {
                    let mut rows = rows;
                    while !rows.is_empty() {
                        let rest = rows.split_off(per.min(rows.len()));
                        let band = std::mem::replace(&mut rows, rest);
                        sc.spawn(move || {
                            for (y, row) in band {
                                let from = (y - oy) * width * 4;
                                row[ox * 4..(ox + width) * 4].copy_from_slice(&src[from..from + width * 4]);
                            }
                        });
                    }
                });
            }
            out
        };
        // The tiles that changed.
        for (ti, t) in self.result.iter().enumerate() {
            let Some(t) = t else { continue };
            let (gx, gy) = self.tile_origin(ti);
            let (gx, gy) = (gx as i64, gy as i64);
            let (cx0, cx1) = (gx.max(rx), (gx + TILE as i64).min(rx + rw as i64).min(self.width as i64));
            if cx1 <= cx0 {
                continue;
            }
            for y in gy.max(ry)..(gy + TILE as i64).min(ry + rh as i64).min(self.height as i64) {
                let from = (((y - gy) as usize) * TILE + (cx0 - gx) as usize) * 4;
                let to = (((y - ry) as usize) * rw + (cx0 - rx) as usize) * 4;
                let n = (cx1 - cx0) as usize * 4;
                out[to..to + n].copy_from_slice(&t[from..from + n]);
            }
        }
        let mut p = trim_pixels(out, rw, rh, rx, ry);
        if same_box && (p.x, p.y, p.width, p.height) == (rx, ry, rw, rh) {
            let rects = self.changed_in.iter().enumerate().filter_map(|(ti, c)| {
                let (x0, y0, x1, y1) = (*c)?;
                let (gx, gy) = self.tile_origin(ti);
                let (ox, oy) = (gx as i64 - rx, gy as i64 - ry);
                Some([(ox + x0 as i64) as u32, (oy + y0 as i64) as u32, (ox + x1 as i64 + 1) as u32, (oy + y1 as i64 + 1) as u32])
            });
            p.changed = Some(rects.collect());
        }
        p
    }
}

/// The side of the cells a diff is cut into, in art pixels: a small change is sent as small rectangles, not as one big box.
const DIFF_CELL: usize = 64;

/// The rectangles of `new` that differ from the old block, when it is the same size and in the same place (block pixels, end exclusive), so
/// a tool that builds the whole block (the bucket, a move, a flip) can still say what changed. None when the boxes differ: the card then
/// takes the whole block.
pub fn diff_rects(old: &Block, new: &Placed) -> Option<Vec<[u32; 4]>> {
    if old.width == 0 || old.height == 0 || (old.x, old.y, old.width, old.height) != (new.x, new.y, new.width, new.height) || old.pixels.len() != new.pixels.len() {
        return None;
    }
    let (w, h) = (new.width, new.height);
    let mut out = Vec::new();
    for cy in (0..h).step_by(DIFF_CELL) {
        for cx in (0..w).step_by(DIFF_CELL) {
            let (x1, y1) = ((cx + DIFF_CELL).min(w), (cy + DIFF_CELL).min(h));
            let (mut bx0, mut by0, mut bx1, mut by1) = (usize::MAX, usize::MAX, 0usize, 0usize);
            for y in cy..y1 {
                let row = y * w * 4;
                let (a, b) = (&old.pixels[row + cx * 4..row + x1 * 4], &new.pixels[row + cx * 4..row + x1 * 4]);
                if a == b {
                    continue;
                }
                let first = a.chunks_exact(4).zip(b.chunks_exact(4)).position(|(p, q)| p != q).unwrap_or(0);
                let last = a.chunks_exact(4).zip(b.chunks_exact(4)).rposition(|(p, q)| p != q).unwrap_or(0);
                bx0 = bx0.min(cx + first);
                bx1 = bx1.max(cx + last + 1);
                by0 = by0.min(y);
                by1 = y + 1;
            }
            if bx0 != usize::MAX {
                out.push([bx0 as u32, by0 as u32, bx1 as u32, by1 as u32]);
            }
        }
    }
    Some(out)
}

/// What the tests look at: the tiles the stroke has reached, and the box it changed.
#[cfg(test)]
impl Session {
    pub fn tiles_across(&self) -> usize {
        self.across
    }

    pub fn tiles(&self) -> Vec<usize> {
        self.overlay.iter().enumerate().filter(|(_, t)| t.is_some()).map(|(i, _)| i).collect()
    }

    pub fn touched(&self) -> Option<Box4> {
        self.touched
    }
}

/// True when painted pixels (not fully see-through) touch all four edges of the block, so it cannot be cut any smaller.
fn is_tight(pixels: &[u8], w: usize, h: usize) -> bool {
    let a = |x: usize, y: usize| pixels[(y * w + x) * 4 + 3] != 0;
    (0..w).any(|x| a(x, 0)) && (0..w).any(|x| a(x, h - 1)) && (0..h).any(|y| a(0, y)) && (0..h).any(|y| a(w - 1, y))
}

/// The smallest block holding every pixel that is not fully see-through, placed at (ox, oy). A blank picture gives 0 x 0 (`trimPixels`).
/// A block already touching all four edges with paint is let alone, without looking at the rest of it.
pub fn trim_pixels(pixels: Vec<u8>, w: usize, h: usize, ox: i64, oy: i64) -> Placed {
    if w > 0 && h > 0 && is_tight(&pixels, w, h) {
        return Placed { x: ox, y: oy, width: w, height: h, pixels, changed: None };
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1i64, -1i64);
    for y in 0..h {
        let row = &pixels[y * w * 4..(y + 1) * w * 4];
        let Some(first) = (0..w).find(|x| row[x * 4 + 3] != 0) else { continue };
        let last = (first..w).rev().find(|x| row[x * 4 + 3] != 0).unwrap_or(first);
        x0 = x0.min(first);
        x1 = x1.max(last as i64);
        if y0 == h {
            y0 = y;
        }
        y1 = y as i64;
    }
    if x1 < 0 {
        return Placed::default();
    }
    let (bw, bh) = (x1 as usize - x0 + 1, y1 as usize - y0 + 1);
    if bw == w && bh == h {
        return Placed { x: ox, y: oy, width: w, height: h, pixels, changed: None };
    }
    let mut out = Vec::with_capacity(bw * bh * 4);
    for y in 0..bh {
        let from = ((y0 + y) * w + x0) * 4;
        out.extend_from_slice(&pixels[from..from + bw * 4]);
    }
    Placed { x: ox + x0 as i64, y: oy + y0 as i64, width: bw, height: bh, pixels: out, changed: None }
}

/// The session as the surface a stroke paints on. The session is shared with the canvas, which draws its tiles.
pub struct SessionSurface(pub Rc<RefCell<Session>>);

impl Surface for SessionSurface {
    fn width(&self) -> usize {
        self.0.borrow().width
    }
    fn height(&self) -> usize {
        self.0.borrow().height
    }
    fn read(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        *out = self.0.borrow().base_at(x, y);
    }
    fn now(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        *out = self.0.borrow().now_at(x, y);
    }
    fn write(&mut self, x: usize, y: usize, px: [u8; 4]) {
        self.0.borrow_mut().put(x, y, px, None);
    }
    fn write_paint(&mut self, x: usize, y: usize, px: [u8; 4], paint: Option<(&[f64; 4], f64)>) {
        self.0.borrow_mut().put(x, y, px, paint);
    }
}
