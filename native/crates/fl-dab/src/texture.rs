//! Texture for the pixel brush (`src/dab/texture.ts`, `texturePicture.ts`, `dualLaid.ts`): grain (a paper the paint catches on)
//! and a dual brush (a second tip that only lets paint through where its dots are), both small tiles that repeat across the page.

use crate::packed::decode_bytes;
use crate::paper::{PaperKind, TILE, paper_tile};
use crate::rng::Rng;
use crate::stamp::{PixelStamp, read_pixel_stamp};
use crate::{js_round, num, r3};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub const TEXTURE_SIDES: [usize; 8] = [8, 16, 32, 64, 128, 256, 512, 1024];
pub const GRAIN_SCALE: (f64, f64) = (1.0, 8.0);
pub const SMOOTH_GRAIN_SCALE: (f64, f64) = (0.25, 8.0);
pub const DUAL_SIZE: (f64, f64) = (1.0, 64.0);
pub const DUAL_DENSITY: (f64, f64) = (0.05, 1.0);

/// A texture picture as it is saved: `data` is how light each pixel is (0 black, 255 white), one byte a pixel, in base 64 (or packed).
#[derive(Clone, Debug, PartialEq)]
pub struct TexturePicture {
    pub side: usize,
    pub data: String,
}

/// A saved texture picture read back, or None when it is not one (wrong side, wrong length, not base 64).
pub fn clean_picture(raw: Option<&Value>) -> Option<TexturePicture> {
    let r = raw?.as_object()?;
    let side = r.get("side")?.as_f64()?;
    if !TEXTURE_SIDES.iter().any(|s| *s as f64 == side) {
        return None;
    }
    let side = side as usize;
    let data = r.get("data")?.as_str()?;
    decode_bytes(data, side * side)?;
    Some(TexturePicture { side, data: data.to_string() })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grain {
    pub paper: Option<PaperKind>,
    pub picture: Option<TexturePicture>,
    pub invert: bool,
    pub depth: f64,
    pub scale: f64,
    pub smooth: bool,
    pub moving: bool,
    pub thin: bool,
    /// A very fine smooth paper: each page pixel reads a 2 by 2 patch of the paper at twice the detail and averages what each catches, so the grit is soft grey, not dither.
    pub fine: bool,
    pub hold: Option<f64>,
    /// Procreate's own way of laying a grain picture (a moving grain): the picture is read through each dab.
    pub place: Option<GrainPlace>,
    /// Procreate's Height blends (27 and 28): the picture is a level the paint has to rise above, not a thinning.
    pub rise: Option<Rise>,
}

/// How a Procreate grain picture sits under each dab (`textureScale`, `textureZoom`, `textureMovement`, `textureRotation`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrainPlace {
    pub scale: f64,
    pub zoom: f64,
    pub drift: f64,
    pub crisp: bool,
    pub jitter: bool,
    pub turn: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rise {
    Height,
    Linear,
    /// Any other Procreate blend of the paint with the grain (`pblend::blend_channel`), by its number.
    Mode(u8),
}

fn clean_place(raw: Option<&Value>) -> Option<GrainPlace> {
    let r = raw?.as_object()?;
    let flag = |k: &str| r.get(k).and_then(Value::as_bool) == Some(true);
    let turn = match r.get("turn").and_then(Value::as_f64) {
        Some(t) if t.is_finite() && t.abs() > 1e-6 => r3(t.clamp(-1.0, 1.0)),
        _ => 0.0,
    };
    Some(GrainPlace {
        scale: r3(num(r.get("scale"), 0.03125, 16.0, 1.0)),
        zoom: r3(num(r.get("zoom"), 0.0, 1.0, 1.0)),
        drift: r3(num(r.get("drift"), 0.0, 1.0, 1.0)),
        crisp: flag("crisp"),
        jitter: flag("jitter"),
        turn,
    })
}

/// Where a Procreate grain picture lies under one dab: the width of one picture repeat in page pixels.
pub fn place_tile_px(p: &GrainPlace, radius: f64) -> f64 {
    let r = radius.max(1e-6);
    let span = (r / (p.scale * 128.0).max(0.03125)) * p.zoom + (1.0 - p.zoom) * (1.0 / p.scale.max(0.03125));
    (2.0 * r / (span * std::f64::consts::FRAC_1_SQRT_2)).max(0.05)
}

/// A 256 pixel tile and its halves down to 1 pixel (each pixel the average of four).
pub fn tile_mips(tile: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![tile.to_vec()];
    let mut side = tile_side(tile);
    while side > 1 {
        let n = side >> 1;
        let src = out.last().unwrap();
        let mut next = vec![0u8; n * n];
        for y in 0..n {
            for x in 0..n {
                let a = src[2 * y * side + 2 * x] as u32 + src[2 * y * side + 2 * x + 1] as u32 + src[(2 * y + 1) * side + 2 * x] as u32 + src[(2 * y + 1) * side + 2 * x + 1] as u32;
                next[y * n + x] = ((a + 2) >> 2) as u8;
            }
        }
        out.push(next);
        side = n;
    }
    out
}

/// What a dab's paint (0 to 1) becomes under a Height blend on a picture grey `g` (0 to 1), at the grain's depth.
pub fn rise_cut(add: f64, g: f64, depth: f64, rise: Rise) -> f64 {
    let s = add * 12.0 * depth;
    let v = match rise {
        Rise::Height => s - g,
        Rise::Linear => (s * (1.0 - g)).max((s - g).clamp(0.0, 1.0)),
        // Procreate's own: the paint mixes toward its blend with the grain by the grain's depth.
        Rise::Mode(m) => return add + (crate::pblend::blend_channel(m as i64, add, g) - add) * depth,
    };
    v.clamp(0.0, 1.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LaidTip {
    /// `round`, `square` or `picture`.
    pub tip: LaidShape,
    pub picture: Option<PixelStamp>,
    pub size: f64,
    pub hardness: f64,
    pub roundness: f64,
    pub spacing: f64,
    pub scatter: f64,
    pub angle_jitter: f64,
    pub follow: bool,
    /// Lay the second brush afresh through each dab of the first (Procreate's way: every dab is speckled its own way, so where dabs
    /// pile up the line fills in and only its fringe stays speckled), not once as a mask over the whole line.
    pub each: bool,
    /// How the second stroke combines with the first's paint (Procreate's blend number): 1, the default, caps the paint at what the
    /// second stroke holds; any other number blends the paint's amount with it (`pblend::blend_channel`; 10 is Color Burn).
    pub blend: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaidShape {
    Round,
    Square,
    Picture,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dual {
    pub square: bool,
    pub size: f64,
    pub density: f64,
    pub cut: bool,
    pub picture: Option<TexturePicture>,
    pub invert: bool,
    pub scale: Option<f64>,
    pub laid: Option<LaidTip>,
}

pub const LAID_SIZE: (f64, f64) = (0.05, 4.0);
pub const LAID_SPACING: (f64, f64) = (0.02, 4.0);
pub const LAID_SCATTER: (f64, f64) = (0.0, 2.0);
/// The widest a laid dab is drawn, in pixels, whatever the share says.
pub const LAID_MAX_PIXELS: f64 = 600.0;

/// A grain read from saved data: None when there is none, and a whole one with anything odd put right.
pub fn clean_grain(raw: Option<&Value>) -> Option<Grain> {
    let r = raw?.as_object()?;
    let picture = clean_picture(r.get("picture"));
    let flag = |k: &str| r.get(k).and_then(Value::as_bool) == Some(true);
    let smooth = flag("smooth");
    let picture_ok = picture.is_some();
    Some(Grain {
        paper: PaperKind::parse(r.get("paper")),
        invert: picture.is_some() && flag("invert"),
        picture,
        depth: r3(num(r.get("depth"), 0.0, 1.0, 0.8)),
        scale: if smooth { r3(num(r.get("scale"), SMOOTH_GRAIN_SCALE.0, SMOOTH_GRAIN_SCALE.1, 1.0)) } else { js_round(num(r.get("scale"), GRAIN_SCALE.0, GRAIN_SCALE.1, 1.0)) },
        moving: flag("moving"),
        smooth,
        thin: flag("thin"),
        fine: flag("fine") && smooth,
        hold: match r.get("hold").and_then(Value::as_f64) {
            Some(h) if h.is_finite() && h < 1.0 => Some(r3(h.max(0.0))),
            _ => None,
        },
        place: if picture_ok { clean_place(r.get("place")) } else { None },
        rise: if picture_ok { match r.get("rise") { Some(Value::String(t)) if t == "height" => Some(Rise::Height), Some(Value::String(t)) if t == "linear" => Some(Rise::Linear), Some(Value::Number(n)) => n.as_u64().filter(|m| (2..=26).contains(m)).map(|m| Rise::Mode(m as u8)), _ => None } } else { None },
    })
}

pub fn clean_laid(raw: Option<&Value>) -> Option<LaidTip> {
    let r = raw?.as_object()?;
    let tip_s = r.get("tip").and_then(Value::as_str);
    let picture = if tip_s == Some("picture") { read_pixel_stamp(r.get("picture")) } else { None };
    let tip = if tip_s == Some("square") {
        LaidShape::Square
    } else if tip_s == Some("picture") && picture.is_some() {
        LaidShape::Picture
    } else {
        LaidShape::Round
    };
    Some(LaidTip {
        tip,
        picture: if tip == LaidShape::Picture { picture } else { None },
        size: r3(num(r.get("size"), LAID_SIZE.0, LAID_SIZE.1, 0.5)),
        hardness: r3(num(r.get("hardness"), 0.0, 1.0, 1.0)),
        roundness: r3(num(r.get("roundness"), 0.05, 1.0, 1.0)),
        spacing: r3(num(r.get("spacing"), LAID_SPACING.0, LAID_SPACING.1, 0.1)),
        scatter: r3(num(r.get("scatter"), LAID_SCATTER.0, LAID_SCATTER.1, 0.0)),
        angle_jitter: r3(num(r.get("angleJitter"), 0.0, 1.0, 0.0)),
        follow: r.get("follow").and_then(Value::as_bool) == Some(true),
        each: r.get("each").and_then(Value::as_bool) == Some(true),
        blend: match r.get("blend").and_then(Value::as_u64) { Some(m) if (2..=26).contains(&m) && m != 3 => m as u8, _ => 1 },
    })
}

/// How many pixels one picture pixel covers in a dual tip: a power of two, 1 to 8, small enough that the picture fits the tile.
pub fn dual_picture_scale(side: usize, want: Option<f64>) -> f64 {
    let most = 1f64.max(8f64.min(TILE as f64 / side as f64));
    let mut s = 1.0;
    while s * 2.0 <= most.min(1f64.max(want.unwrap_or(1.0))) {
        s *= 2.0;
    }
    s
}

/// A dual brush read from saved data, same rules.
pub fn clean_dual(raw: Option<&Value>) -> Option<Dual> {
    let r = raw?.as_object()?;
    let picture = clean_picture(r.get("picture"));
    let laid = clean_laid(r.get("laid"));
    Some(Dual {
        scale: picture.as_ref().map(|p| dual_picture_scale(p.side, r.get("scale").and_then(Value::as_f64))),
        invert: picture.is_some() && r.get("invert").and_then(Value::as_bool) == Some(true),
        picture,
        laid,
        square: r.get("tip").and_then(Value::as_str) == Some("square"),
        size: js_round(num(r.get("size"), DUAL_SIZE.0, DUAL_SIZE.1, 3.0)),
        density: r3(num(r.get("density"), DUAL_DENSITY.0, DUAL_DENSITY.1, 0.4)),
        cut: r.get("cut").and_then(Value::as_bool) == Some(true),
    })
}

/// How much of a dab's paint a pixel catches, given the paint on offer (0 to 1) and the paper's height there (0 a pit, 1 a peak).
pub fn grain_cut(add: f64, height: f64, depth: f64) -> f64 {
    let lift = depth * (1.0 - height);
    if add <= lift {
        return 0.0;
    }
    (add - lift) / (1.0 - lift)
}

/// Whether a grain is drawn smoothly: it asks for it, is not at the finest size, and the brush is not a pixel (aliased) one.
pub fn grain_is_smooth(g: &Grain, aliased: bool) -> bool {
    g.smooth && !aliased && g.scale != 1.0
}

// ---------------------------------------------------------------- tiles

fn kept() -> &'static Mutex<HashMap<String, Arc<Vec<u8>>>> {
    static KEPT: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    KEPT.get_or_init(Default::default)
}

fn keep(key: String, make: impl FnOnce() -> Vec<u8>) -> Arc<Vec<u8>> {
    if let Some(t) = kept().lock().unwrap().get(&key) {
        return t.clone();
    }
    let t = Arc::new(make());
    let mut k = kept().lock().unwrap();
    // The TypeScript keeps the newest 24 (and a size cap); a map this size is bounded the same way.
    if k.len() >= 24 {
        k.clear();
    }
    k.insert(key, t.clone());
    t
}

/// How light each pixel of a picture is, flipped when asked. Always `side * side` long: a picture that does not read gives mid grey.
fn greys(pic: &TexturePicture, invert: bool) -> Vec<u8> {
    let b = decode_bytes(&pic.data, pic.side * pic.side).unwrap_or_else(|| vec![128; pic.side * pic.side]);
    if invert { b.into_iter().map(|v| 255 - v).collect() } else { b }
}

/// Spreads the greys evenly over 0 to 255 (histogram equalising), so the share of pixels a stroke reaches at a given pressure is
/// the same for any picture. Equal greys stay equal.
pub fn even_out(v: &[u8]) -> Vec<u8> {
    let mut hist = [0u32; 256];
    for x in v {
        hist[*x as usize] += 1;
    }
    let mut to = [0u8; 256];
    let mut below = 0.0;
    for g in 0..256 {
        to[g] = js_round(((below + hist[g] as f64 / 2.0) / v.len() as f64) * 255.0) as u8;
        below += hist[g] as f64;
    }
    v.iter().map(|x| to[*x as usize]).collect()
}

/// Repeats a `side` square of values across a whole tile, each value `scale` by `scale` pixels.
pub fn repeat_into(src: &[u8], side: usize, scale: usize) -> Vec<u8> {
    // A picture bigger than the tile is the tile (it repeats from its own edges).
    let big = TILE.max(side * scale);
    let mut t = vec![0u8; big * big];
    let span = side * scale;
    for y in 0..big {
        let sy = (y % span) / scale;
        for x in 0..big {
            t[y * big + x] = src[sy * side + (x % span) / scale];
        }
    }
    t
}

/// `src` (TILE square, wrapping) resampled to `n` square, wrapping (`scaled`).
pub fn scaled(src: &[u8], n: usize) -> Vec<u8> {
    let mut out = vec![0u8; n * n];
    let from = js_round((src.len() as f64).sqrt()) as usize;
    let ratio = from as f64 / n as f64;
    let taps = 1usize.max(ratio.ceil() as usize);
    let t = from as i64;
    let mut i0 = vec![0usize; n * taps];
    let mut i1 = vec![0usize; n * taps];
    let mut f = vec![0f32; n * taps];
    for i in 0..n {
        for k in 0..taps {
            let u = (i as f64 + (k as f64 + 0.5) / taps as f64) * ratio - 0.5;
            let fl = u.floor();
            i0[i * taps + k] = (((fl as i64) % t + t) % t) as usize;
            i1[i * taps + k] = ((((fl as i64) + 1) % t + t) % t) as usize;
            f[i * taps + k] = (u - fl) as f32;
        }
    }
    let share = 1.0 / (taps * taps) as f64;
    for y in 0..n {
        for x in 0..n {
            let mut sum = 0.0;
            for ky in 0..taps {
                let a = y * taps + ky;
                let (r0, r1) = (i0[a] * from, i1[a] * from);
                let fy = f[a] as f64;
                for kx in 0..taps {
                    let b = x * taps + kx;
                    let fx = f[b] as f64;
                    let top = src[r0 + i0[b]] as f64 * (1.0 - fx) + src[r0 + i1[b]] as f64 * fx;
                    let bot = src[r1 + i0[b]] as f64 * (1.0 - fx) + src[r1 + i1[b]] as f64 * fx;
                    sum += top * (1.0 - fy) + bot * fy;
                }
            }
            out[y * n + x] = js_round(sum * share).clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// A tile scaled by `scale` into one `round(TILE * scale)` across that still repeats without a seam. At scale 1 it is the tile itself.
pub fn scale_tile(key: &str, src: &Arc<Vec<u8>>, scale: f64, even: bool) -> Arc<Vec<u8>> {
    let from = tile_side(src);
    let n = 8usize.max((TILE * 8).min(js_round(from as f64 * scale) as usize));
    if n == from {
        return src.clone();
    }
    keep(format!("s|{n}|{}|{key}", even as u8), || {
        let out = scaled(src, n);
        if even { even_out(&out) } else { out }
    })
}

/// The paper tile for a grain made from a picture.
pub fn grain_tile_from_picture(pic: &TexturePicture, invert: bool, as_is: bool) -> Arc<Vec<u8>> {
    keep(format!("g|{}|{}|{}|{}", pic.side, invert as u8, as_is as u8, pic.data), || {
        let g = greys(pic, invert);
        repeat_into(&if as_is { g } else { even_out(&g) }, pic.side, 1)
    })
}

/// The dot tile for a dual tip made from a picture: 255 where paint goes through.
pub fn dual_tile_from_picture(pic: &TexturePicture, density: f64, invert: bool, cut: bool, scale: Option<f64>) -> Arc<Vec<u8>> {
    let sc = dual_picture_scale(pic.side, scale);
    keep(format!("d|{}|{}|{}|{}|{}|{}", pic.side, js_num(density), invert as u8, cut as u8, js_num(sc), pic.data), || {
        let v: Vec<u8> = greys(pic, invert).iter().map(|x| 255 - x).collect();
        let mut sorted = v.clone();
        sorted.sort_unstable();
        let d = density.clamp(0.0, 1.0);
        let at = ((((1.0 - d) * sorted.len() as f64).floor().max(0.0)) as usize).min(sorted.len() - 1);
        let cutoff = sorted[at];
        let strict = d < 1.0 && cutoff == sorted[0];
        let on: Vec<u8> = v.iter().map(|x| if if strict { *x > cutoff } else { *x >= cutoff } { 255 } else { 0 }).collect();
        let mut t = repeat_into(&on, pic.side, sc as usize);
        if cut {
            for x in t.iter_mut() {
                *x = 255 - *x;
            }
        }
        t
    })
}

fn js_num(x: f64) -> String {
    format!("{x}")
}

/// The tile a grain catches on: its own picture when it has one, else its paper, else the sheet's.
pub fn grain_tile(g: &Grain, sheet: Option<PaperKind>, aliased: bool) -> Arc<Vec<u8>> {
    if g.fine && grain_is_smooth(g, aliased) {
        // Built at twice the scale: the stroke reads it as 2 by 2 patches.
        return grain_tile(&Grain { scale: g.scale * 2.0, fine: false, ..g.clone() }, sheet, aliased);
    }
    let base = match &g.picture {
        Some(p) => grain_tile_from_picture(p, g.invert, g.thin),
        None => paper_tile(g.paper.or(sheet).unwrap_or(PaperKind::Medium)),
    };
    if g.place.is_some() {
        return base;
    }
    let big = tile_side(&base);
    // A picture finer than the tile is only for a smooth paper; one read a pixel at a time is brought back to the tile.
    if !grain_is_smooth(g, aliased) {
        return match &g.picture {
            Some(p) if big > TILE => scale_tile(&format!("b|{}|{}|{}|{}", p.side, g.invert as u8, g.thin as u8, p.data), &base, TILE as f64 / big as f64, !g.thin),
            _ => base,
        };
    }
    let key = match &g.picture {
        Some(p) => format!("{}|{}|{}|{}", p.side, g.invert as u8, g.thin as u8, p.data),
        None => format!("p|{}", g.paper.or(sheet).unwrap_or(PaperKind::Medium).name()),
    };
    scale_tile(&key, &base, g.scale, !(g.picture.is_some() && g.thin))
}

/// How many pixels across a grain tile is: 256 for a plain one, more or fewer for a smooth one that was scaled.
pub fn tile_side(t: &[u8]) -> usize {
    js_round((t.len() as f64).sqrt()) as usize
}

/// How many dots it takes to cover about `density` of the tile.
pub fn dot_count(d: &Dual) -> usize {
    let area = if !d.square { std::f64::consts::PI * (d.size / 2.0) * (d.size / 2.0) } else { d.size * d.size };
    let share = 0.98f64.min(d.density);
    1.0f64.max(js_round((-libm::log(1.0 - share) * (TILE * TILE) as f64) / 1f64.max(area))) as usize
}

/// The tile a dual brush paints through: 255 where a dot is, 0 where it is not (or the other way round for a cut).
pub fn dual_tile(d: &Dual) -> Arc<Vec<u8>> {
    if let Some(p) = &d.picture {
        return dual_tile_from_picture(p, d.density, d.invert, d.cut, d.scale);
    }
    keep(format!("dot|{}|{}|{}|{}", if d.square { "square" } else { "round" }, js_num(d.size), js_num(d.density), d.cut as u8), || {
        let mut t = vec![0u8; TILE * TILE];
        let mut rnd = Rng::new(0x51ed as f64 + d.size * 131.0 + if d.square { 2.0 } else { 1.0 });
        let r = d.size / 2.0;
        let n = dot_count(d);
        let reach = r.ceil() as i64 + 1;
        let mask = TILE as i64 - 1;
        for _ in 0..n {
            let cx = rnd.next() * TILE as f64;
            let cy = rnd.next() * TILE as f64;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let px = cx.floor() as i64 + dx;
                    let py = cy.floor() as i64 + dy;
                    let ox = px as f64 + 0.5 - cx;
                    let oy = py as f64 + 0.5 - cy;
                    let inside = if !d.square { ox * ox + oy * oy < r * r } else { ox.abs() < r && oy.abs() < r };
                    if inside || (d.size <= 1.0 && dx == 0 && dy == 0) {
                        t[((py & mask) as usize) * TILE + (px & mask) as usize] = 255;
                    }
                }
            }
        }
        if d.cut {
            for x in t.iter_mut() {
                *x = 255 - *x;
            }
        }
        t
    })
}

#[cfg(test)]
mod rise_tests {
    use super::*;

    #[test]
    fn a_blend_by_number_mixes_the_paint_toward_its_blend_with_the_picture() {
        // Subtract (7) at full depth: a light spot takes the paint away, a dark one lets it stay.
        assert!((rise_cut(1.0, 0.25, 1.0, Rise::Mode(7)) - 0.75).abs() < 1e-12);
        assert_eq!(rise_cut(1.0, 1.0, 1.0, Rise::Mode(7)), 0.0);
        // Half depth goes half the way.
        assert!((rise_cut(1.0, 0.5, 0.5, Rise::Mode(7)) - 0.75).abs() < 1e-12);
        // Linear burn (8): paint plus picture, less one.
        assert!((rise_cut(0.8, 0.5, 1.0, Rise::Mode(8)) - 0.3).abs() < 1e-12);
        // Zero depth leaves the paint alone.
        assert_eq!(rise_cut(0.6, 0.1, 0.0, Rise::Mode(8)), 0.6);
    }
}
