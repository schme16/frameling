//! A pixel brush stroke (`src/dab/stroke.ts`): dabs laid along the pointer's path (see `path`), each one reaching the pixels under
//! its tip. The stroke keeps how much paint it has put on every pixel (flow builds it up dab by dab, opacity is the ceiling), and
//! every pixel is worked out from the picture as it was before the stroke, so a pixel is never painted over itself. With a crisp
//! edge a pixel is all or nothing: the paint is dithered, so only colours that already exist are used.

use crate::blend::{BlendMode, blend_paint};
use crate::colour::{Rgb, mix_rgb, pick_up, shift_colour};
use crate::dynamics::{Sense, touches_colour};
use crate::paper::{PaperKind, TILE};
use crate::path::{Dab, DabPath, Pt, Sampler, mirror_dabs, sampler_for};
use crate::rng::{Rng, to_i32};
use crate::soft::{EdgeMode, Mirror, mix_towards, paint_over, threshold};
use crate::spec::{DabBrush, TipShape, picture_of, snap_axis, taper_at};
use crate::pblend::blend_channel;
use crate::texture::{LAID_MAX_PIXELS, LaidShape, grain_cut, grain_is_smooth, grain_tile, dual_tile, place_tile_px, rise_cut, tile_mips, tile_side, GrainPlace, Rise};
use crate::js_round;
use std::collections::HashMap;
use std::sync::Arc;

/// Somewhere a stroke reads the old picture from and writes new pixels to: a pixel session, or any buffer.
pub trait Surface {
    fn width(&self) -> usize;
    fn height(&self) -> usize;
    /// The pixel as it was before the stroke.
    fn read(&self, x: usize, y: usize, out: &mut [u8; 4]);
    fn write(&mut self, x: usize, y: usize, px: [u8; 4]);
    /// A pixel written with how it was made: when plain paint went over the old pixel, `paint` is the colour and how much of it (0 to 1)
    /// went on, so a live picture can show the stroke over the old picture instead of copying it. Left alone: the same as `write`.
    fn write_paint(&mut self, x: usize, y: usize, px: [u8; 4], paint: Option<(&[f64; 4], f64)>) {
        let _ = paint;
        self.write(x, y, px)
    }
    /// The pixel as it is now, with what this stroke has already put there. Left alone: the same as `read`.
    fn now(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        self.read(x, y, out)
    }
}

/// A plain RGBA buffer as a surface (for pictures of a brush, and for tests). The buffer is written in place; reads see it as it was.
pub struct BufferSurface {
    pub pixels: Vec<u8>,
    was: Vec<u8>,
    width: usize,
    height: usize,
}

impl BufferSurface {
    pub fn new(pixels: Vec<u8>, width: usize, height: usize) -> BufferSurface {
        BufferSurface { was: pixels.clone(), pixels, width, height }
    }
}

impl Surface for BufferSurface {
    fn width(&self) -> usize {
        self.width
    }
    fn height(&self) -> usize {
        self.height
    }
    fn read(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        let i = (y * self.width + x) * 4;
        out.copy_from_slice(&self.was[i..i + 4]);
    }
    fn now(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        let i = (y * self.width + x) * 4;
        out.copy_from_slice(&self.pixels[i..i + 4]);
    }
    fn write(&mut self, x: usize, y: usize, px: [u8; 4]) {
        let i = (y * self.width + x) * 4;
        self.pixels[i..i + 4].copy_from_slice(&px);
    }
}

pub type Snap = Box<dyn Fn(&mut [u8; 4])>;
pub type Pick = Box<dyn FnMut(i64, i64, &[u8; 4], &mut [f64; 4])>;

#[derive(Clone, Copy, Debug)]
pub struct MirrorLines {
    pub mode: Mirror,
    pub ax2: f64,
    pub ay2: f64,
}

pub struct DabParams {
    pub brush: DabBrush,
    pub color: [u8; 4],
    /// The back colour: where a brush whose colour mixes goes toward. The paint colour when left out.
    pub back: Option<[f64; 4]>,
    pub edge: EdgeMode,
    /// The sheet's paper, for a grain that does not keep one of its own. Medium when left out.
    pub sheet: Option<PaperKind>,
    pub mirror: Option<MirrorLines>,
    /// Turns a pixel into one from the layer's palette, when the palette is locked.
    pub snap: Option<Snap>,
    /// Seeds the scatter and jitter, so a test can repeat a stroke. Left out: from the clock.
    pub seed: Option<f64>,
    /// Retouch brushes: the colour each pixel should become, given the pixel as it was before the stroke.
    pub pick: Option<Pick>,
    /// Tile mode: whatever goes off one edge comes back on the other.
    pub wrap: bool,
}

impl DabParams {
    pub fn new(brush: DabBrush, color: [u8; 4], edge: EdgeMode) -> DabParams {
        DabParams { brush, color, back: None, edge, sheet: None, mirror: None, snap: None, seed: None, pick: None, wrap: false }
    }
}

/// A brush's paint per pixel is kept in square blocks, made on first touch.
const TS: usize = 64;
const SHIFT: usize = 6;
const MASK: i64 = (TS - 1) as i64;

fn wrap_to(v: i64, n: usize) -> i64 {
    let n = n as i64;
    ((v % n) + n) % n
}

type Tiles = Vec<Option<Box<[f32]>>>;

struct Run {
    start: f64,
    saved: HashMap<usize, Option<Box<[f32]>>>,
}

struct EachDual {
    brush: DabBrush,
    share: f64,
    scatter: f64,
    turn: f64,
}

pub struct DabStroke<S: Surface> {
    surface: S,
    p: DabParams,
    path: DabPath,
    tiles: Tiles,
    mix_tiles: Option<Tiles>,
    across: usize,
    w: usize,
    h: usize,
    crisp: bool,
    keep: bool,
    blend: BlendMode,
    grain_tile: Option<Arc<Vec<u8>>>,
    grain_depth: f64,
    grain_scale: f64,
    grain_side: usize,
    grain_moving: bool,
    grain_thin: bool,
    /// A fine paper: the page pixel averages the cut over a 2 by 2 patch of a tile built at twice the scale.
    grain_fine: bool,
    grain_hold: f64,
    grain_rise: Option<Rise>,
    place: Option<GrainPlace>,
    place_mips: Arc<Vec<Vec<u8>>>,
    place_side: usize,
    place_stride: usize,
    pk: f64,
    p_level: usize,
    p_ox: f64,
    p_oy: f64,
    p_prev: Option<(f64, f64)>,
    p_cos: f64,
    p_sin: f64,
    dual: Option<Arc<Vec<u8>>>,
    dual_ox: i64,
    dual_oy: i64,
    laid_path: Option<DabPath>,
    laid_brush: Option<DabBrush>,
    laid_share: f64,
    /// The second brush laid through each dab: its tip, scatter and how much it turns (see `LaidTip::each`), and the tip placed for the dab being stamped.
    each: Option<EachDual>,
    each_now: Option<(Sampler, f64, f64)>,
    each_rng: Rng,
    mask_tiles: Option<Tiles>,
    /// How the second stroke combines with the paint (`LaidTip::blend`), and for a stroke-wide second stroke that is not the plain cap
    /// (1) the stroke's tiles each carry a second half: the paint amount before the blend, which the blend is worked out from.
    dual_blend: u8,
    tile_len: usize,
    g_ox: i64,
    g_oy: i64,
    look: Rng,
    colour_fx: bool,
    cur: Rgb,
    dab_no: i64,
    wake: i64,
    load: Rgb,
    tail_on: bool,
    tail_len: f64,
    run_len: f64,
    runs: Vec<Run>,
    tile_run: Vec<i32>,
    run_no: i32,
    tail_dabs: Vec<Dab>,
}

fn clock_seed() -> f64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
    (n % 1_000_000_000) as f64
}

impl<S: Surface> DabStroke<S> {
    pub fn new(surface: S, p: DabParams) -> DabStroke<S> {
        let (w, h) = (surface.width(), surface.height());
        let across = w.div_ceil(TS);
        let n = across * h.div_ceil(TS);
        let brush = &p.brush;
        let seed = p.seed;
        let path = DabPath::new(brush.clone(), Rng::new(seed.unwrap_or_else(clock_seed)));
        let crisp = p.edge == EdgeMode::Crisp;
        let keep = brush.keeps_colours();
        let g = brush.grain.as_ref();
        let grain_tile_ = g.filter(|g| g.depth > 0.0).map(|g| grain_tile(g, p.sheet, brush.aliased));
        let smooth = g.is_some_and(|g| grain_is_smooth(g, brush.aliased));
        let place = g.and_then(|g| g.place).filter(|_| g.is_some_and(|g| g.picture.is_some()) && grain_tile_.is_some());
        let place_mips = match (&place, &grain_tile_) {
            (Some(_), Some(t)) => Arc::new(tile_mips(t)),
            _ => Arc::new(Vec::new()),
        };
        let grain_side = if smooth { grain_tile_.as_ref().map(|t| tile_side(t)).unwrap_or(0) } else { 0 };
        let d = brush.dual.as_ref();
        let dual = d.filter(|d| d.laid.is_none()).map(dual_tile);
        let laid = d.and_then(|d| d.laid.as_ref());
        let laid_brush = laid.map(|l| DabBrush {
            tip: match l.tip {
                LaidShape::Round => TipShape::Round,
                LaidShape::Square => TipShape::Square,
                LaidShape::Picture => TipShape::Picture,
            },
            picture: l.picture.as_ref().map(|s| Arc::new(picture_of(s))),
            size: 1.0,
            hardness: l.hardness,
            roundness: l.roundness,
            spacing: l.spacing,
            scatter: l.scatter,
            angle_jitter: l.angle_jitter,
            follow: l.follow,
            aliased: false,
            ..DabBrush::default()
        });
        let each_on = laid.is_some_and(|l| l.each);
        let each = laid.filter(|l| l.each).and_then(|l| laid_brush.clone().map(|b| EachDual { brush: b, share: l.size, scatter: l.scatter, turn: l.angle_jitter }));
        // A second brush laid through each dab has no stroke-wide mask.
        let laid_brush = if each_on { None } else { laid_brush };
        let laid_path = laid_brush.as_ref().map(|b| DabPath::new(b.clone(), Rng::new(seed.unwrap_or(1.0) + 313.0)));
        let mut start = Rng::new(seed.unwrap_or(1.0) + 77.0);
        let dual_ox = to_i32(start.next() * TILE as f64) as i64;
        let dual_oy = to_i32(start.next() * TILE as f64) as i64;
        let tail_len = match brush.taper {
            Some(t) if t.end > 0.0 => t.end * brush.size,
            _ => 0.0,
        };
        let tail_on = tail_len > 0.0 && !crisp && p.pick.is_none() && !keep;
        let colour_fx = touches_colour(&brush.dynamics) || brush.wet > 0.0;
        let mix_tiles = (brush.wet > 0.0 && p.pick.is_none() && !keep).then(|| vec![None; n]);
        let c = [p.color[0] as f64, p.color[1] as f64, p.color[2] as f64];
        DabStroke {
            grain_depth: g.map_or(0.0, |g| g.depth),
            grain_scale: if smooth { 1.0 } else { g.map_or(1.0, |g| g.scale) },
            grain_moving: match place { Some(pl) => pl.drift < 0.5, None => g.is_some_and(|g| g.moving) },
            grain_thin: g.is_some_and(|g| g.thin),
            grain_fine: smooth && g.is_some_and(|g| g.fine && g.place.is_none() && g.rise.is_none()),
            grain_hold: g.map_or(0.0, |g| g.depth * g.hold.unwrap_or(1.0)),
            grain_rise: g.and_then(|g| g.rise),
            place,
            place_mips,
            place_side: g.and_then(|g| g.picture.as_ref()).map_or(256, |p| p.side),
            place_stride: grain_tile_.as_ref().map_or(TILE, |t| tile_side(t)),
            pk: 1.0,
            p_level: 0,
            p_ox: 0.0,
            p_oy: 0.0,
            p_prev: None,
            p_cos: 1.0,
            p_sin: 0.0,
            grain_tile: grain_tile_,
            grain_side,
            dual,
            dual_ox,
            dual_oy,
            mask_tiles: laid_brush.as_ref().map(|_| vec![None; n]),
            dual_blend: laid.map_or(1, |l| l.blend),
            tile_len: if laid.is_some_and(|l| l.blend != 1 && !l.each) { 2 * TS * TS } else { TS * TS },
            laid_share: laid.map_or(0.0, |l| l.size),
            each,
            each_now: None,
            each_rng: Rng::new(seed.unwrap_or(1.0) + 557.0),
            laid_brush,
            laid_path,
            look: Rng::new(seed.unwrap_or(1.0) + 991.0),
            wake: 2i64.max((1.0 / 0.05f64.max(brush.spacing)).ceil() as i64 + 1),
            run_len: 16f64.max(tail_len / 3.0),
            tail_len,
            tail_on,
            tile_run: if tail_on { vec![-1; n] } else { Vec::new() },
            colour_fx,
            cur: c,
            load: c,
            blend: brush.blend,
            keep,
            crisp,
            tiles: vec![None; n],
            mix_tiles,
            across,
            w,
            h,
            surface,
            path,
            p,
            g_ox: 0,
            g_oy: 0,
            dab_no: 0,
            runs: Vec::new(),
            run_no: 0,
            tail_dabs: Vec::new(),
        }
    }

    pub fn surface(&self) -> &S {
        &self.surface
    }

    pub fn into_surface(self) -> S {
        self.surface
    }

    pub fn params(&self) -> &DabParams {
        &self.p
    }

    /// Adds this much paint to a pixel (up to the opacity) and repaints it when its look changed.
    fn touch(&mut self, mut x: i64, mut y: i64, add: f64, cell: &[u8; 4], ceiling: f64, edge: bool, second: Option<f64>) {
        if self.p.wrap {
            x = wrap_to(x, self.w);
            y = wrap_to(y, self.h);
        } else if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let ti = (y as usize >> SHIFT) * self.across + (x as usize >> SHIFT);
        if self.tail_on && self.tile_run[ti] != self.run_no {
            // First touch of this block in this run of the line: keep what it held, so the tail can be taken back.
            self.tile_run[ti] = self.run_no;
            let held = self.tiles[ti].clone();
            if let Some(r) = self.runs.last_mut() {
                r.saved.insert(ti, held);
            }
        }
        let tile_len = self.tile_len;
        let blend = self.dual_blend as i64;
        let t = self.tiles[ti].get_or_insert_with(|| vec![0f32; tile_len].into_boxed_slice());
        let i = (y & MASK) as usize * TS + (x & MASK) as usize;
        let have = t[i] as f64;
        let cap = self.p.brush.opacity * ceiling;
        let mut next;
        if let Some(m) = second {
            // The paint piles up as it would on its own (the second half of the tile), and the second stroke is then blended with the
            // result: what shows is the blend, so it can rise as the second stroke grows over a pixel the first has finished with.
            let raw = t[TS * TS + i] as f64;
            let mut up = if edge { raw.max(add) } else { raw + add * (1.0 - raw) };
            if up > cap {
                up = cap;
            }
            if up > raw {
                t[TS * TS + i] = up as f32;
            }
            next = blend_channel(blend, up.max(raw), m).min(cap);
        } else {
            if have >= cap {
                return;
            }
            // On the anti-aliasing ramp of a hard tip the stroke keeps the widest coverage instead of piling dabs up: a line of
            // dabs a hundredth of a width apart would otherwise turn the ramp into a hard, stair-stepped edge.
            next = if edge { have.max(add) } else { have + add * (1.0 - have) };
            if next > cap {
                next = cap;
            }
        }
        if next <= have {
            return;
        }
        t[i] = next as f32;
        let mut s = next;
        // Wet: this dab's paint joins the paint the stroke already laid here, in proportion to how much of each there is.
        let mut own: Option<[f32; 3]> = None;
        if let Some(mt) = &mut self.mix_tiles {
            let m = mt[ti].get_or_insert_with(|| vec![0f32; TS * TS * 4].into_boxed_slice());
            let k = (y & MASK) as usize * TS * 4 + (x & MASK) as usize * 4;
            let share = (next - have) / next;
            let cu = self.cur;
            m[k + 3] = self.dab_no as f32;
            if have <= 0.0 {
                m[k] = cu[0] as f32;
                m[k + 1] = cu[1] as f32;
                m[k + 2] = cu[2] as f32;
            } else {
                m[k] = (m[k] as f64 + (cu[0] - m[k] as f64) * share) as f32;
                m[k + 1] = (m[k + 1] as f64 + (cu[1] - m[k + 1] as f64) * share) as f32;
                m[k + 2] = (m[k + 2] as f64 + (cu[2] - m[k + 2] as f64) * share) as f32;
            }
            own = Some([m[k], m[k + 1], m[k + 2]]);
        }
        // A smooth pixel whose paint moved by less than one step of see-through looks just the same: leave it be.
        if !self.crisp && !self.keep && (next * 255.0 + 0.5) as i64 == (have * 255.0 + 0.5) as i64 {
            return;
        }
        if self.crisp {
            // All or nothing: the pixel goes on once the paint passes its dither threshold, and stays on.
            let th = if self.grain_depth > 0.0 { threshold(x, y) * (1.0 - self.grain_depth) } else { threshold(x, y) };
            if next <= th {
                return;
            }
            if have > th && !self.keep {
                return;
            }
            s = 1.0;
        }
        let mut b = [0u8; 4];
        self.surface.read(x as usize, y as usize, &mut b);
        let pc = self.p.color;
        let mut c = [0f64; 4];
        if self.keep {
            c[0] = cell[0] as f64;
            c[1] = cell[1] as f64;
            c[2] = cell[2] as f64;
            c[3] = js_round((cell[3] as f64 * pc[3] as f64) / 255.0);
        } else if let Some(o) = own {
            c[0] = js_round(o[0] as f64);
            c[1] = js_round(o[1] as f64);
            c[2] = js_round(o[2] as f64);
            c[3] = pc[3] as f64;
        } else {
            c[0] = self.cur[0];
            c[1] = self.cur[1];
            c[2] = self.cur[2];
            c[3] = pc[3] as f64;
        }
        let mut o = [0u8; 4];
        if let Some(pick) = &mut self.p.pick {
            pick(x, y, &b, &mut c);
            mix_towards(&b, &c, s, &mut o);
        } else if self.blend != BlendMode::Normal {
            blend_paint(self.blend, &b, &c, s, &mut o);
        } else {
            paint_over(&b, &c, s, &mut o);
        }
        let plain = self.p.pick.is_none() && self.blend == BlendMode::Normal && self.p.snap.is_none();
        if let Some(snap) = &self.p.snap {
            snap(&mut o);
        }
        self.surface.write_paint(x as usize, y as usize, o, plain.then_some((&c, s)));
    }

    /// One dab that is already where it goes: every pixel its tip reaches gets its share of paint.
    fn stamp_at(&mut self, d: &Dab, sm: &mut Sampler) {
        let reach = sm.reach + 1.0;
        let y0 = (d.y - reach).floor() as i64;
        let y1 = (d.y + reach).ceil() as i64;
        let cell = sm.cell;
        let _ = cell;
        let cap = self.p.brush.opacity;
        let (w, h) = (self.w as i64, self.h as i64);
        let plain = !self.p.wrap;
        // A round tip that is not squashed is a circle, so each row only needs the pixels inside the circle's chord.
        let circle = self.p.brush.tip == TipShape::Round && self.p.brush.roundness == 1.0;
        let r2 = reach * reach;
        let gs = self.grain_scale;
        let gside = self.grain_side as i64;
        let depth = self.grain_depth;
        let thin = self.grain_thin;
        let fine = self.grain_fine;
        let hold = self.grain_hold;
        let rise = self.grain_rise;
        let dab_cap = d.cap.unwrap_or(1.0);
        let (gox, goy) = (self.g_ox, self.g_oy);
        let (dox, doy) = (self.dual_ox, self.dual_oy);
        let tmask = TILE as i64 - 1;
        let dual = self.dual.clone();
        let grain = self.grain_tile.clone();
        // Procreate's grain placing: the level of the picture to read, and where this dab starts in it.
        let pcrisp = self.place.is_none_or(|p| p.crisp);
        let pl_on = self.place.is_some();
        let plevel = self.p_level;
        let pside = (self.place_side >> plevel) as i64;
        let pmask = pside - 1;
        let pstride = (self.place_stride >> plevel) as i64;
        let pk = self.pk;
        let pox = self.p_ox / (1u64 << plevel) as f64;
        let poy = self.p_oy / (1u64 << plevel) as f64;
        let (pc, ps) = (self.p_cos, self.p_sin);
        let mips = self.place_mips.clone();
        let pmip: &[u8] = if pl_on { &mips[plevel] } else { &[] };
        let has_mask = self.mask_tiles.is_some();
        let hard_edge = sm.hard_edge && dual.is_none() && self.each_now.is_none();
        let mut each = self.each_now.take();
        for y in y0..=y1 {
            let dy = y as f64 + 0.5 - d.y;
            let mut x0 = (d.x - reach).floor() as i64;
            let mut x1 = (d.x + reach).ceil() as i64;
            if circle {
                let c = (r2 - dy * dy).max(0.0).sqrt();
                x0 = x0.max((d.x - c).floor() as i64);
                x1 = x1.min((d.x + c).ceil() as i64);
            }
            let row = if plain && y >= 0 { (y as usize >> SHIFT) * self.across } else { 0 };
            let ty = (y & MASK) as usize * TS;
            let in_row = plain && y >= 0 && y < h;
            for x in x0..=x1 {
                // A pixel that already holds all the paint it can is skipped before its coverage is even worked out.
                if in_row && x >= 0 && x < w {
                    if let Some(t) = &self.tiles[row + (x as usize >> SHIFT)] {
                        if t[ty + (x & MASK) as usize] as f64 >= cap {
                            continue;
                        }
                    }
                }
                if let Some(du) = &dual {
                    if du[(((y + doy) & tmask) as usize * TILE) + ((x + dox) & tmask) as usize] == 0 {
                        continue;
                    }
                }
                let c = sm.cov(x as f64 + 0.5 - d.x, dy);
                if c <= 0.0 {
                    continue;
                }
                let mut add = c * d.flow;
                if let Some((ds, ox, oy)) = each.as_mut() {
                    let m = ds.cov(x as f64 + 0.5 - d.x - *ox, dy - *oy);
                    if self.dual_blend == 1 {
                        if m <= 0.0 {
                            continue;
                        }
                        add *= m;
                    } else {
                        add = blend_channel(self.dual_blend as i64, add, m);
                        if add <= 0.0 {
                            continue;
                        }
                    }
                }
                let mut ceiling = dab_cap;
                if let Some(gr) = &grain {
                    let mut fine_add = -1.0;
                    let height = if pl_on {
                        let ax = x as f64 + 0.5 - d.x;
                        let fx = (ax * pc + dy * ps) * pk + pox;
                        let fy = (dy * pc - ax * ps) * pk + poy;
                        if pcrisp {
                            pmip[((fy.floor() as i64 & pmask) * pstride + (fx.floor() as i64 & pmask)) as usize] as f64 / 255.0
                        } else {
                            let (gx, gy) = (fx - 0.5, fy - 0.5);
                            let (ix, iy) = (gx.floor() as i64, gy.floor() as i64);
                            let (tx, ty) = (gx - ix as f64, gy - iy as f64);
                            let (x0, x1) = (ix & pmask, (ix + 1) & pmask);
                            let (r0, r1) = ((iy & pmask) * pstride, ((iy + 1) & pmask) * pstride);
                            let at = |r: i64, c: i64| pmip[(r + c) as usize] as f64;
                            ((at(r0, x0) * (1.0 - tx) + at(r0, x1) * tx) * (1.0 - ty) + (at(r1, x0) * (1.0 - tx) + at(r1, x1) * tx) * ty) / 255.0
                        }
                    } else if gside == 0 {
                        let sx = if gs > 1.0 { (x as f64 / gs).floor() as i64 } else { x };
                        let sy = if gs > 1.0 { (y as f64 / gs).floor() as i64 } else { y };
                        gr[(((sy + goy) & tmask) as usize * TILE) + ((sx + gox) & tmask) as usize] as f64 / 255.0
                    } else {
                        // A smooth paper, already scaled: a square `gside` across, any size, so it wraps with a remainder.
                        let mut sx = (if fine { 2 * x } else { x } + gox) % gside;
                        if sx < 0 {
                            sx += gside;
                        }
                        let mut sy = (if fine { 2 * y } else { y } + goy) % gside;
                        if sy < 0 {
                            sy += gside;
                        }
                        let h0 = gr[(sy * gside + sx) as usize] as f64 / 255.0;
                        if fine {
                            // The other three of the 2 by 2 patch, each cut on its own, then averaged.
                            let sx1 = if sx + 1 == gside { 0 } else { sx + 1 };
                            let sy1 = if sy + 1 == gside { 0 } else { sy + 1 };
                            let h1 = gr[(sy * gside + sx1) as usize] as f64 / 255.0;
                            let h2 = gr[(sy1 * gside + sx) as usize] as f64 / 255.0;
                            let h3 = gr[(sy1 * gside + sx1) as usize] as f64 / 255.0;
                            fine_add = (grain_cut(add, h0, depth) + grain_cut(add, h1, depth) + grain_cut(add, h2, depth) + grain_cut(add, h3, depth)) / 4.0;
                            (h0 + h1 + h2 + h3) / 4.0
                        } else {
                            h0
                        }
                    };
                    if let Some(rs) = rise {
                        // A blend with the picture works on the tip's own shape (`c`) before the dab's flow takes its share.
                        add = match rs {
                            Rise::Mode(_) => rise_cut(c, height, depth, rs) * d.flow,
                            _ => rise_cut(add, height, depth, rs),
                        };
                        if add <= 0.0 {
                            continue;
                        }
                    } else if thin {
                        add *= 1.0 - depth * (1.0 - height);
                        if add <= 0.0 {
                            continue;
                        }
                        if !self.grain_moving {
                            ceiling = dab_cap * (1.0 - hold * (1.0 - height));
                        }
                    } else {
                        add = if fine_add >= 0.0 { fine_add } else { grain_cut(add, height, depth) };
                        if add <= 0.0 {
                            continue;
                        }
                        if !self.grain_moving {
                            ceiling = dab_cap * (1.0 - hold * (1.0 - height));
                        }
                    }
                }
                let mut second = None;
                if has_mask {
                    let m = self.mask_at(x, y);
                    if self.dual_blend == 1 {
                        // The second brush's stroke is a mask on the whole stroke: the pixel can only get as much paint as the mask lets through.
                        if m <= 0.0 {
                            continue;
                        }
                        ceiling *= m;
                    } else {
                        second = Some(m);
                    }
                }
                let cell = sm.cell;
                self.touch(x, y, add, &cell, ceiling, hard_edge && c < 1.0 && grain.is_none(), second);
            }
        }
        self.each_now = each;
    }

    /// How much of the second brush's stroke is on a pixel so far, 0 to 1.
    fn mask_at(&self, mut x: i64, mut y: i64) -> f64 {
        if self.p.wrap {
            x = wrap_to(x, self.w);
            y = wrap_to(y, self.h);
        } else if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return 0.0;
        }
        match &self.mask_tiles.as_ref().unwrap()[(y as usize >> SHIFT) * self.across + (x as usize >> SHIFT)] {
            Some(t) => t[(y & MASK) as usize * TS + (x & MASK) as usize] as f64,
            None => 0.0,
        }
    }

    /// One dab of the second brush: adds what its tip covers to the mask (two dabs over a pixel make it more covered, never less).
    fn stamp_mask(&mut self, d: &Dab, sm: &mut Sampler) {
        let reach = sm.reach + 1.0;
        let y0 = (d.y - reach).floor() as i64;
        let y1 = (d.y + reach).ceil() as i64;
        let lb = self.laid_brush.as_ref().unwrap();
        let circle = lb.tip == TipShape::Round && lb.roundness == 1.0;
        let r2 = reach * reach;
        for y in y0..=y1 {
            let dy = y as f64 + 0.5 - d.y;
            let mut x0 = (d.x - reach).floor() as i64;
            let mut x1 = (d.x + reach).ceil() as i64;
            if circle {
                let c = (r2 - dy * dy).max(0.0).sqrt();
                x0 = x0.max((d.x - c).floor() as i64);
                x1 = x1.min((d.x + c).ceil() as i64);
            }
            let py = if self.p.wrap {
                wrap_to(y, self.h)
            } else if y < 0 || y >= self.h as i64 {
                continue;
            } else {
                y
            };
            if !self.p.wrap {
                x0 = x0.max(0);
                x1 = x1.min(self.w as i64 - 1);
            }
            for x in x0..=x1 {
                let c = sm.cov(x as f64 + 0.5 - d.x, dy);
                if c <= 0.0 {
                    continue;
                }
                let px = if self.p.wrap { wrap_to(x, self.w) } else { x };
                let ti = (py as usize >> SHIFT) * self.across + (px as usize >> SHIFT);
                let t = self.mask_tiles.as_mut().unwrap()[ti].get_or_insert_with(|| vec![0f32; TS * TS].into_boxed_slice());
                let i = (py & MASK) as usize * TS + (px & MASK) as usize;
                let have = t[i] as f64;
                if have < 1.0 {
                    t[i] = (have + c * (1.0 - have)) as f32;
                }
            }
        }
    }

    /// Lays the second brush's dabs into the mask (mirrored like the first brush's).
    fn lay_mask(&mut self, dabs: &[Dab]) {
        let b = self.laid_brush.clone().unwrap();
        let m = self.p.mirror;
        for d in dabs {
            let mut sm = sampler_for(&b, d.size, d.angle, self.crisp);
            match m {
                Some(m) if m.mode != Mirror::Off => {
                    for (i, e) in mirror_dabs(m.mode, m.ax2, m.ay2, d).iter().enumerate() {
                        if i == 0 {
                            self.stamp_mask(e, &mut sm);
                        } else {
                            let mut s2 = sampler_for(&b, e.size, e.angle, self.crisp);
                            self.stamp_mask(e, &mut s2);
                        }
                    }
                }
                _ => self.stamp_mask(d, &mut sm),
            }
        }
    }

    /// The colour this dab paints with: the one picked, mixed toward the back colour, shifted in hue, saturation and lightness,
    /// and carrying what it picked up when wet.
    fn colour_for(&mut self, d: &Dab) {
        self.dab_no += 1;
        let pc = self.p.color;
        self.cur = [pc[0] as f64, pc[1] as f64, pc[2] as f64];
        let wet = self.p.brush.wet;
        if wet > 0.0 {
            // Colour from under the middle of the dab joins the load, and the dab paints with a share of the load.
            let (x, y) = (d.x.floor() as i64, d.y.floor() as i64);
            if x >= 0 && y >= 0 && x < self.w as i64 && y < self.h as i64 {
                // Paint this stroke laid a while ago counts as paint under the brush (a loop smears its own earlier line); its wake does not.
                let stamp = self
                    .mix_tiles
                    .as_ref()
                    .and_then(|mt| mt[(y as usize >> SHIFT) * self.across + (x as usize >> SHIFT)].as_ref())
                    .map_or(0.0, |m| m[((y & MASK) as usize * TS + (x & MASK) as usize) * 4 + 3] as f64);
                let mut under = [0u8; 4];
                if stamp > 0.0 && (self.dab_no as f64 - stamp) >= self.wake as f64 {
                    self.surface.now(x as usize, y as usize, &mut under);
                } else {
                    self.surface.read(x as usize, y as usize, &mut under);
                }
                pick_up(&mut self.load, &under, crate::colour::PICKUP_RATE);
            }
            let base = [pc[0] as f64, pc[1] as f64, pc[2] as f64];
            self.cur = mix_rgb(&base, &self.load, wet);
        }
        if d.mix != 0.0 {
            let back = self.p.back.unwrap_or([pc[0] as f64, pc[1] as f64, pc[2] as f64, 255.0]);
            self.cur = mix_rgb(&self.cur, &back, d.mix);
        }
        if d.hue != 0.0 || d.sat != 0.0 || d.light != 0.0 {
            self.cur = shift_colour(self.cur[0], self.cur[1], self.cur[2], d.hue, d.sat, d.light);
        }
    }

    /// Notes a dab for the end taper, and starts a new run of the line when this one has gone far enough.
    fn note(&mut self, d: &Dab) {
        let at = d.at;
        if self.runs.is_empty() || at >= self.runs.last().unwrap().start + self.run_len {
            self.runs.push(Run { start: at, saved: HashMap::new() });
            self.run_no += 1;
            // A run is let go once the next one starts before the tail could: the tail can never reach back into it.
            while self.runs.len() > 1 && self.runs[1].start <= at - self.tail_len {
                self.runs.remove(0);
            }
            let from = self.runs[0].start;
            if !self.tail_dabs.is_empty() && self.tail_dabs[0].at < from {
                self.tail_dabs.retain(|x| x.at >= from);
            }
        }
        self.tail_dabs.push(*d);
    }

    /// The pen has lifted: takes back the last stretch of the line and draws it again thinning to its end.
    fn taper_end(&mut self) {
        let Some(tp) = self.p.brush.taper else { return };
        self.tail_on = false;
        if self.tail_dabs.is_empty() || self.runs.is_empty() {
            return;
        }
        let dabs = std::mem::take(&mut self.tail_dabs);
        let total = dabs[dabs.len() - 1].at;
        // A line shorter than its two tapers shares itself between them, so a quick flick is still a line and not a dot. A stacked
        // taper (Procreate's) thins the whole last stretch instead, on top of the start taper (see `Taper.stack` in src/dab/maths.ts).
        let start_len = tp.start * self.p.brush.size;
        let len = self.tail_len.min(if start_len > 0.0 && !tp.stack { (total * self.tail_len) / (self.tail_len + start_len) } else { total });
        if len <= 0.0 {
            return;
        }
        let from = total - len;
        let mut k = 0;
        while k + 1 < self.runs.len() && self.runs[k + 1].start <= from {
            k += 1;
        }
        // Back to how the paint stood before run k: the newest runs first, so the oldest keeping of each block wins.
        let mut was: HashMap<usize, Box<[f32]>> = HashMap::new();
        let runs = std::mem::take(&mut self.runs);
        for j in (k..runs.len()).rev() {
            for (ti, kept) in &runs[j].saved {
                if let Some(now) = self.tiles[*ti].take() {
                    was.entry(*ti).or_insert(now);
                }
                self.tiles[*ti] = Some(match kept {
                    Some(t) => t.clone(),
                    None => vec![0f32; self.tile_len].into_boxed_slice(),
                });
            }
        }
        let grit = self.p.brush.gritty();
        let gp = self.p.brush.fade_power();
        let mut again: Vec<Dab> = Vec::new();
        for d in &dabs {
            if d.at < runs[k].start {
                continue;
            }
            if d.at <= from {
                again.push(*d);
            } else {
                let (fs, fc) = taper_at(&tp, total - d.at, len, tp.opacity);
                let mut e = *d;
                e.size = (d.size * fs).max(0.5);
                if grit {
                    e.flow = d.flow * if gp == 1.0 { fc } else { libm::pow(fc, gp) };
                } else {
                    e.cap = Some(d.cap.unwrap_or(1.0) * fc);
                }
                again.push(e);
            }
        }
        self.lay(&again);
        // Any pixel left with less paint than it had is put back to what that paint makes of it.
        let pc = self.p.color;
        let mut ids: Vec<usize> = was.keys().copied().collect();
        ids.sort_unstable();
        for ti in ids {
            let old = &was[&ti];
            let Some(now) = self.tiles[ti].clone() else { continue };
            let tx = (ti % self.across) << SHIFT;
            let ty = (ti / self.across) << SHIFT;
            for i in 0..TS * TS {
                let s = now[i] as f64;
                let o = old[i] as f64;
                if s >= o || (s * 255.0 + 0.5) as i64 == (o * 255.0 + 0.5) as i64 {
                    continue;
                }
                let x = tx + (i & MASK as usize);
                let y = ty + (i >> SHIFT);
                if x >= self.w || y >= self.h {
                    continue;
                }
                let mut b = [0u8; 4];
                self.surface.read(x, y, &mut b);
                // The colour the stroke ended on (the one picked, unless a pen control was moving it).
                let c = [self.cur[0], self.cur[1], self.cur[2], pc[3] as f64];
                let mut out = [0u8; 4];
                if self.blend != BlendMode::Normal {
                    blend_paint(self.blend, &b, &c, s, &mut out);
                } else {
                    paint_over(&b, &c, s, &mut out);
                }
                let plain = self.blend == BlendMode::Normal && self.p.snap.is_none();
                if let Some(snap) = &self.p.snap {
                    snap(&mut out);
                }
                self.surface.write_paint(x, y, out, plain.then_some((&c, s)));
            }
        }
        self.tail_dabs.clear();
        self.runs.clear();
    }

    /// Works out how the grain picture lies under this dab (Procreate's moving grain): its size, and where it starts.
    fn place_for(&mut self, d: &Dab) {
        let pl = self.place.unwrap();
        let tile_px = place_tile_px(&pl, d.size / 2.0);
        let unit = self.place_side as f64 / tile_px; // picture pixels per page pixel
        let max_level = (self.place_mips.len() - 1).min(js_round((self.place_side as f64).log2()) as usize);
        let level = if pl.crisp { 0 } else { (js_round(unit.max(1e-9).log2()).max(0.0) as usize).min(max_level) };
        match self.p_prev {
            None => {
                if pl.jitter {
                    self.p_ox = self.look.next() * self.place_side as f64;
                    self.p_oy = self.look.next() * self.place_side as f64;
                } else {
                    self.p_ox = d.x * unit * pl.drift;
                    self.p_oy = d.y * unit * pl.drift;
                }
            }
            Some((px, py)) => {
                self.p_ox += (d.x - px) * unit * pl.drift;
                self.p_oy += (d.y - py) * unit * pl.drift;
            }
        }
        self.p_prev = Some((d.x, d.y));
        // Procreate turns the picture by its Rotation times the dab's angle (a quarter turn of its own on top of the tip's turn).
        let turn = -pl.turn * (std::f64::consts::FRAC_PI_4 + d.angle);
        self.p_cos = libm::cos(turn);
        self.p_sin = libm::sin(turn);
        self.pk = unit / (1u64 << level) as f64;
        self.p_level = level;
    }

    fn lay(&mut self, dabs: &[Dab]) {
        for d in dabs {
            if self.tail_on {
                self.note(d);
            }
            if self.colour_fx {
                self.colour_for(d);
            }
            if self.place.is_some() {
                self.place_for(d);
            } else if self.grain_moving {
                let span = if self.grain_side != 0 { self.grain_side } else { TILE } as f64;
                self.g_ox = to_i32(self.look.next() * span) as i64;
                self.g_oy = to_i32(self.look.next() * span) as i64;
            }
            let brush = self.p.brush.clone();
            let mut sm = sampler_for(&brush, d.size, d.angle, self.crisp);
            if let Some(e) = &self.each {
                // The second brush's tip lands somewhere new for each dab, turned any way, and speckles only that dab.
                let px = LAID_MAX_PIXELS.min(0.5f64.max(d.size * e.share));
                // It lands anywhere that still keeps the dab inside it (`scatter` is how much of that margin it may use).
                let margin = ((px - d.size) / 2.0).max(0.0);
                let (a, r) = (self.each_rng.next() * std::f64::consts::TAU, e.scatter.min(1.0) * margin * self.each_rng.next().sqrt());
                let turn = (self.each_rng.next() * 2.0 - 1.0) * std::f64::consts::PI * e.turn;
                self.each_now = Some((sampler_for(&e.brush, px, turn, false), libm::cos(a) * r, libm::sin(a) * r));
            }
            // An aliased brush puts its middle on the pixel grid, so its shape is the same wherever it lands. Snap first and
            // mirror after, so the images are snapped too (the mirror lines sit on whole or half pixels).
            let at = if brush.aliased { Dab { x: snap_axis(d.x, sm.across_x), y: snap_axis(d.y, sm.across_y), ..*d } } else { *d };
            match self.p.mirror {
                Some(m) if m.mode != Mirror::Off => {
                    for (i, e) in mirror_dabs(m.mode, m.ax2, m.ay2, &at).iter().enumerate() {
                        if i == 0 {
                            self.stamp_at(e, &mut sm);
                        } else {
                            let mut s2 = sampler_for(&brush, e.size, e.angle, self.crisp);
                            self.stamp_at(e, &mut s2);
                        }
                    }
                }
                _ => self.stamp_at(&at, &mut sm),
            }
        }
    }

    /// Moves the brush to `to` (art pixels, fractions allowed), laying dabs on the way. `size` is how wide it is now; `flow` is the
    /// paint per dab, 0 to 1; `sense` is what the pen and hand are doing, for the brush's dynamics.
    pub fn move_to(&mut self, to: Pt, size: f64, flow: f64, sense: &Sense) {
        if self.laid_path.is_some() {
            let share = self.laid_share;
            let dabs = self.laid_path.as_mut().unwrap().to(to, LAID_MAX_PIXELS.min(0.5f64.max(size * share)), 1.0, &Sense::default());
            self.lay_mask(&dabs);
        }
        let dabs = self.path.to(to, size, flow, sense);
        self.lay(&dabs);
    }

    /// The stroke is over. A click with no movement still lays its dab.
    pub fn finish(&mut self) {
        if self.laid_path.is_some() {
            let dabs = self.laid_path.as_mut().unwrap().end();
            self.lay_mask(&dabs);
        }
        let dabs = self.path.end();
        self.lay(&dabs);
        if self.tail_on {
            self.taper_end();
        }
    }

    /// How many dabs' worth of paint tiles the stroke has made (a measure for tests).
    pub fn touched_blocks(&self) -> usize {
        self.tiles.iter().filter(|t| t.is_some()).count()
    }

    /// The blocks of paint amounts (`TS` square, f32) the stroke has touched, by block number, for a caller that shows or measures them.
    pub fn block_size() -> usize {
        TS
    }
}
