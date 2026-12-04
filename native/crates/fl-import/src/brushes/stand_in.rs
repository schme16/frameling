//! Tips and papers to stand in for the built in ones of Procreate's that a .brush only names (`standInTip.ts`, `standInPaper.ts`,
//! `standInGrit.ts`). Each is drawn from a fixed recipe, so it is the same every time, and was matched by eye against Procreate's own
//! picture of a stroke made with it, never copied from it.

use fl_dab::js_round;
use fl_dab::packed::packed_data;
use serde_json::{Value, json};
use std::sync::OnceLock;

// ---------------------------------------------------------------- small helpers (the same in all three files)

/// A number from two whole numbers and a seed, the same every time, 0 to 1.
fn hash(a: i32, b: i32, seed: i32) -> f64 {
    let mut h = a.wrapping_mul(374761393).wrapping_add(b.wrapping_mul(668265263)).wrapping_add(seed.wrapping_mul(2147483647));
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
    (((h ^ ((h as u32) >> 16) as i32) as u32) as f64) / 4294967296.0
}
fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}
fn clamp01(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

fn mix4(a: f64, b: f64, c: f64, d: f64, fx: f64, fy: f64) -> f64 {
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}

// ---------------------------------------------------------------- tips

pub struct StandInTip {
    pub w: usize,
    pub h: usize,
    /// How much paint the tip lays at pixel (x, y), 0 to 255.
    pub paint: Box<dyn Fn(usize, usize) -> f64>,
    pub what: &'static str,
    /// Sample the tip as it is, without smoothing it down: a tip of fine specks keeps them as crisp pixels, the way Procreate lays it.
    pub sharp: bool,
    /// Bristle streaks that lie along the stroke: the random turn the file asks for is left off (turned at random each dab they would fill in as mush).
    pub streaks: bool,
    /// How much bigger than measured the brush is drawn, for a tip whose sparse fringe shows less than its outline (1 when plain).
    pub grow: f64,
}

/// Smooth noise with a grid `s` pixels apart (no wrapping: a tip is drawn once, not repeated).
fn tip_noise(x: f64, y: f64, s: f64, seed: i32) -> f64 {
    let (gx, gy) = (x / s, y / s);
    let (ix, iy) = (gx.floor(), gy.floor());
    let (fx, fy) = (ease(gx - ix), ease(gy - iy));
    let (ix, iy) = (ix as i32, iy as i32);
    mix4(hash(ix, iy, seed), hash(ix + 1, iy, seed), hash(ix, iy + 1, seed), hash(ix + 1, iy + 1, seed), fx, fy)
}

/// Ragged: speck sized and blotch sized bumps together, 0 to 1, with 0.5 the middle.
fn ragged(x: f64, y: f64, seed: i32) -> f64 {
    tip_noise(x, y, 2.0, seed) * 0.45 + tip_noise(x, y, 5.0, seed + 1) * 0.35 + tip_noise(x, y, 11.0, seed + 2) * 0.2
}
/// Dust: a finer ragged, for the edge of a tip that is meant to look rubbed rather than blotted.
fn dust(x: f64, y: f64, seed: i32) -> f64 {
    tip_noise(x, y, 1.5, seed) * 0.45 + tip_noise(x, y, 3.0, seed + 1) * 0.35 + tip_noise(x, y, 7.0, seed + 2) * 0.2
}
/// A coarser dust, for a tip that is drawn small.
fn grist(x: f64, y: f64, seed: i32) -> f64 {
    tip_noise(x, y, 2.5, seed) * 0.4 + tip_noise(x, y, 5.0, seed + 1) * 0.35 + tip_noise(x, y, 10.0, seed + 2) * 0.25
}

/// The paint at a spot `d` of the way out to the rim, fading over the last `ramp` of the way, with `grit` shoving the fade in and out.
fn edge(d: f64, ramp: f64, grit: f64, rough: f64) -> f64 {
    ease(clamp01((1.0 - d) / ramp + (grit - 0.5) * rough))
}

const SIDE: usize = 128;

fn blotch() -> StandInTip {
    let half = SIDE as f64 / 2.0;
    StandInTip {
        w: SIDE,
        h: SIDE,
        what: "a blotch with a ragged soft edge",
        sharp: false,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let dx = (x as f64 + 0.5 - half) / half;
            let dy = (y as f64 + 0.5 - half) / half;
            let d = fl_dab::hypot(dx, dy);
            let t = libm::atan2(dy, dx);
            let rim = 0.94 + 0.04 * libm::sin(3.0 * t + 0.6) + 0.03 * libm::sin(5.0 * t + 2.1) + 0.02 * libm::sin(9.0 * t + 4.0) + 0.012 * libm::sin(17.0 * t + 1.3);
            js_round(255.0 * edge(d / rim, 0.3, ragged(x as f64, y as f64, 71), 1.1))
        }),
    }
}

fn brick() -> StandInTip {
    let (w, h) = (SIDE as f64, SIDE as f64);
    StandInTip {
        w: SIDE,
        h: SIDE,
        what: "a blunt block with a rough edge",
        sharp: false,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let nx = (x as f64 + 0.5 - w / 2.0) / (w / 2.0);
            let ny = (y as f64 + 0.5 - h / 2.0) / (h / 2.0);
            // A rounded box: its corners are cut so that a tip that turns as it goes does not show them.
            let d = libm::pow(libm::pow(nx.abs(), 2.5) + libm::pow(ny.abs(), 2.5), 1.0 / 2.5);
            js_round(255.0 * edge(d, 0.4, dust(x as f64, y as f64, 81), 1.5))
        }),
    }
}

/// A round with a rough edge, nearly hard: a pen that is not quite clean, as an ink pen on rough paper.
fn rough_round() -> StandInTip {
    let half = SIDE as f64 / 2.0;
    StandInTip {
        w: SIDE,
        h: SIDE,
        what: "a round with a rough edge",
        sharp: false,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let d = fl_dab::hypot((x as f64 + 0.5 - half) / half, (y as f64 + 0.5 - half) / half);
            js_round(255.0 * edge(d, 0.16, grist(x as f64, y as f64, 91), 1.1))
        }),
    }
}

/// A splatter: a round of small hard blots, big and close in the middle and finer and further apart toward the rim, as Gouache-Splatter and
/// Artery Splatters stamp. Procreate's own picture of a stroke made with it is a cloud of specks a few pixels across, dense at the middle.
fn splatter() -> StandInTip {
    const S: usize = 256;
    const CELL: f64 = 16.0;
    let half = S as f64 / 2.0;
    StandInTip {
        w: S,
        h: S,
        what: "a round of small blots, thick in the middle and thinning toward the rim",
        sharp: false,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let (cx, cy) = ((px / CELL).floor() as i32, (py / CELL).floor() as i32);
            let mut best = 0f64;
            for j in -1..=1 {
                for i in -1..=1 {
                    let (gx, gy) = (cx + i, cy + j);
                    // Where this cell's blot sits and how big it is.
                    let (bx, by) = ((gx as f64 + 0.15 + 0.7 * hash(gx, gy, 101)) * CELL, (gy as f64 + 0.15 + 0.7 * hash(gx, gy, 102)) * CELL);
                    let d = fl_dab::hypot((bx - half) / half, (by - half) / half);
                    // Thinner toward the rim: a blot is kept with the chance of (1 - d^2), and is smaller the further out it is.
                    if d >= 0.97 || hash(gx, gy, 103) > 0.95 - 0.5 * d * d {
                        continue;
                    }
                    let r = (1.4 + 2.6 * hash(gx, gy, 104)) * (1.0 - 0.4 * d);
                    // Some blots are faint, as the specks in Procreate's pictures are.
                    let weight = 0.6 + 0.4 * hash(gx, gy, 106);
                    let dist = fl_dab::hypot(px - bx, py - by);
                    // A blot with a ragged rim, a pixel soft.
                    let rim = r * (0.85 + 0.3 * tip_noise(px, py, 2.0, 105));
                    best = best.max(clamp01(rim + 0.5 - dist) * weight);
                }
            }
            js_round(255.0 * best)
        }),
    }
}

/// Ink2: a round pen with no clean edge, a solid core with a fringe of pixel sized specks thinning outwards, black and grey together
/// (see `ink2` in standInTip.ts, which this matches). Sampled as it is, and drawn a little bigger than measured.
fn ink2() -> StandInTip {
    const S: usize = 384;
    let half = S as f64 / 2.0;
    let core = 0.2;
    StandInTip {
        w: S,
        h: S,
        what: "a round with a ragged fringe of specks",
        sharp: true,
        streaks: false,
        grow: 1.12,
        paint: Box::new(move |x, y| {
            let (xf, yf) = (x as f64, y as f64);
            let d = fl_dab::hypot((xf + 0.5 - half) / half, (yf + 0.5 - half) / half);
            let wander = (tip_noise(xf, yf, 14.0, 301) - 0.5) * 0.14 + (tip_noise(xf, yf, 5.0, 302) - 0.5) * 0.08;
            let t = (d - (core + wander)) / (1.0 - core);
            if t <= 0.0 {
                return 255.0;
            }
            if t >= 1.0 {
                return 0.0;
            }
            if hash(x as i32, y as i32, 303) >= 1.0 - ease(t) {
                return 0.0;
            }
            js_round(255.0 * (0.35 + 0.65 * hash(x as i32, y as i32, 304)))
        }),
    }
}

/// Chinese ink: a round tip whose edge is all hair (see `chineseInk` in standInTip.ts, which this matches).
fn chinese_ink() -> StandInTip {
    let half = SIDE as f64 / 2.0;
    StandInTip {
        w: SIDE,
        h: SIDE,
        what: "a round with a fuzzy hairy edge",
        sharp: false,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let dx = (x as f64 + 0.5 - half) / half;
            let dy = (y as f64 + 0.5 - half) / half;
            let d = fl_dab::hypot(dx, dy);
            let t = libm::atan2(dy, dx);
            let rim = 0.9 + 0.05 * libm::sin(7.0 * t + 1.1) + 0.03 * libm::sin(13.0 * t + 0.4) + 0.02 * libm::sin(29.0 * t + 2.2);
            js_round(255.0 * edge(d / rim, 0.22, dust(x as f64, y as f64, 111), 1.9))
        }),
    }
}

/// A rough blob: a solid paint dab with a torn edge (`paintDab` in standInTip.ts).
fn paint_dab() -> StandInTip {
    let half = SIDE as f64 / 2.0;
    StandInTip {
        w: SIDE,
        h: SIDE,
        what: "a solid dab with a torn edge",
        sharp: false,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let d = fl_dab::hypot((x as f64 + 0.5 - half) / half, (y as f64 + 0.5 - half) / half);
            js_round(255.0 * edge(d, 0.2, ragged(x as f64, y as f64, 121), 3.0))
        }),
    }
}

/// A sponge: a big blot with holes in it, its edge broken up in lumps (`sponge` in standInTip.ts).
fn sponge() -> StandInTip {
    const S: usize = 192;
    let half = S as f64 / 2.0;
    StandInTip {
        w: S,
        h: S,
        what: "a sponge dab, a blot with holes",
        sharp: true,
        streaks: false,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let (xf, yf) = (x as f64, y as f64);
            let d = fl_dab::hypot((xf + 0.5 - half) / half, (yf + 0.5 - half) / half);
            if d >= 1.0 {
                return 0.0;
            }
            let n = tip_noise(xf, yf, 7.0, 131) * 0.5 + tip_noise(xf, yf, 3.0, 132) * 0.3 + tip_noise(xf, yf, 14.0, 133) * 0.2;
            // The holes grow toward the rim: the middle is nearly solid.
            let keep = n + 0.55 * (1.0 - d) - 0.3;
            if keep > 0.45 { js_round(255.0 * clamp01(0.7 + 0.3 * (keep - 0.45) * 4.0)) } else { 0.0 }
        }),
    }
}

/// Bristles: rows of hairs, each its own strength and length, leaving streaks along the line (`bristles` in standInTip.ts, which this matches).
/// `bare` is the share of rows left out, `weak` the share left at half their strength (a paper then cuts them into dotted lines rather than bare ones), `width` how many rows a hair is wide, `fray` how much the hairs' lengths differ, `dry` how much weaker some rows are.
fn bristles(seed: i32, what: &'static str, width: f64, bare: f64, fray: f64, rim: f64, length: usize, dry: f64, weak: f64) -> StandInTip {
    const SIDE_B: usize = 192;
    let half = SIDE_B as f64 / 2.0;
    let lhalf = length as f64 / 2.0;
    StandInTip {
        w: length,
        h: SIDE_B,
        what,
        sharp: false,
        streaks: true,
        grow: 1.0,
        paint: Box::new(move |x, y| {
            let (xf, yf) = (x as f64, y as f64);
            let dy = (yf + 0.5 - half) / half;
            let dx = (xf + 0.5 - lhalf) / lhalf;
            let hair = ((yf + 0.5) / width).floor() as i32;
            let weak_row = hash(hair, 3, seed + 17) < weak;
            let strength = (1.0 - dry * hash(hair, 0, seed)) * if weak_row { 0.5 } else { 1.0 };
            if hash(hair, 1, seed + 5) < bare {
                return 0.0;
            }
            let reach = 1.0 - fray * hash(hair, 2, seed + 9) - rim * dy.abs().powi(2);
            let t = dx.abs() / reach.max(0.05);
            if t >= 1.0 {
                return 0.0;
            }
            let along = ease(clamp01((1.0 - t) / 0.18));
            let wob = 0.85 + 0.15 * tip_noise(xf, yf, 9.0, seed + 13);
            js_round(255.0 * clamp01(strength * along * wob * (1.0 - 0.6 * dy.abs().powi(6))))
        }),
    }
}

/// The tip drawn for a named Procreate shape (`on_soft_paper`: the brush's paper is a soft one), or None when none is drawn for it.
pub fn stand_in_tip(name: &str, on_soft_paper: bool) -> Option<StandInTip> {
    let n = name.to_lowercase();
    // The same Blotch is under a soft paper's brush and under the inking pens: soft and frayed in one, a rough clean line in the other.
    if n.contains("blotch") {
        return Some(if on_soft_paper { blotch() } else { rough_round() });
    }
    if n.contains("splatter") {
        return Some(splatter());
    }
    if n.contains("brick") {
        return Some(brick());
    }
    if n.contains("ink2") || n.contains("ink-2") {
        return Some(ink2());
    }
    // Mess: finer hairs in a rounder fan, so Circle Paint Brush and Gouache Wet read as a dragged tuft.
    if n.starts_with("brush-preset-mess") {
        return Some(bristles(411, "a tuft of fine bristles", 2.0, 0.0, 0.9, 0.55, 160, 0.35, 0.0));
    }
    if n.contains("chinese-ink") || n.contains("chineseink") {
        return Some(chinese_ink());
    }
    if n.contains("paint-dab-2") || n.contains("paintdab2") {
        return Some(paint_dab());
    }
    if n.contains("acrylic-dab-6") || n.contains("acrylicdab6") {
        return Some(sponge());
    }
    if n.contains("flat-marker") || n.contains("flatmarker") {
        return Some(bristles(421, "a marker with fine streaks", 3.0, 0.0, 0.5, 0.02, 64, 0.3, 0.0));
    }
    // Oval: a hard edge, a little torn under a soft paper (Gouache Flat); the line art pens that name it are clean, so they keep the plain round.
    if n.starts_with("brush-preset-oval") {
        return if on_soft_paper { Some(rough_round()) } else { None };
    }
    if n.contains("flat-brush-2") || n.contains("flat-brush2") || n.contains("flatbrush2") {
        return Some(bristles(401, "a flat brush of bristles with a few bare lines", 4.0, 0.03, 0.9, 0.1, 140, 0.45, 0.05));
    }
    None
}

// ---------------------------------------------------------------- papers

const PSIDE: usize = 256;

/// Smooth noise on a grid `sx` by `sy` pixels apart, wrapping at the edge so the paper repeats without a seam.
fn fibre_noise(x: f64, y: f64, sx: f64, sy: f64, seed: i32) -> f64 {
    let (cx, cy) = ((PSIDE as f64 / sx) as i64, (PSIDE as f64 / sy) as i64);
    let (gx, gy) = (x / sx, y / sy);
    let (ix, iy) = (gx.floor(), gy.floor());
    let (fx, fy) = (ease(gx - ix), ease(gy - iy));
    let (ix, iy) = (ix as i64, iy as i64);
    let at = |i: i64, j: i64| hash((((i % cx) + cx) % cx) as i32, (((j % cy) + cy) % cy) as i32, seed);
    mix4(at(ix, iy), at(ix + 1, iy), at(ix, iy + 1), at(ix + 1, iy + 1), fx, fy)
}

/// A soft fibrous paper (pastel paper, watercolour paper, cotton): long fibres lying across the sheet, wavy rather than ruled, with a fine tooth over them.
fn fibre_bytes() -> Vec<u8> {
    let mut out = vec![0u8; PSIDE * PSIDE];
    for y in 0..PSIDE {
        for x in 0..PSIDE {
            let (xf, yf) = (x as f64, y as f64);
            // The fibres wander up and down a little as they cross the sheet, so they never line up into a grid.
            let wy = yf + (fibre_noise(xf, yf, 32.0, 32.0, 11) - 0.5) * 6.0;
            let long = fibre_noise(xf, wy, 32.0, 4.0, 1) * 0.55 + fibre_noise(xf, wy, 16.0, 2.0, 2) * 0.35 + fibre_noise(xf, wy, 64.0, 8.0, 3) * 0.1;
            let tooth = fibre_noise(xf, yf, 2.0, 2.0, 4) * 0.6 + hash(x as i32, y as i32, 5) * 0.4;
            let h = long * 0.62 + tooth * 0.38;
            // Stretched so the ridges reach full height and the troughs go right down, the way a rubbing of paper does.
            out[y * PSIDE + x] = js_round(255.0 * ((h - 0.2) / 0.42).max(0.0).min(1.0)) as u8;
        }
    }
    out
}

/// Smooth noise with `cx` by `cy` cells across the tile (whole numbers, so it wraps at the edge and the paper repeats without a seam).
fn cell_noise(x: f64, y: f64, cx: i64, cy: i64, seed: i32) -> f64 {
    let gx = (x / PSIDE as f64) * cx as f64;
    let gy = (y / PSIDE as f64) * cy as f64;
    let (ix, iy) = (gx.floor(), gy.floor());
    let (fx, fy) = (ease(gx - ix), ease(gy - iy));
    let (ix, iy) = (ix as i64, iy as i64);
    let at = |i: i64, j: i64| hash((((i % cx) + cx) % cx) as i32, (((j % cy) + cy) % cy) as i32, seed);
    mix4(at(ix, iy), at(ix + 1, iy), at(ix, iy + 1), at(ix + 1, iy + 1), fx, fy)
}

/// A paper from a function of the pixel: it runs 0 to 1 and is made seamless by the noise it is built from. Held as 32 bit floats, as the TypeScript does.
fn draw(f: impl Fn(f64, f64) -> f64) -> Vec<f32> {
    let mut out = vec![0f32; PSIDE * PSIDE];
    for y in 0..PSIDE {
        for x in 0..PSIDE {
            out[y * PSIDE + x] = f(x as f64, y as f64) as f32;
        }
    }
    out
}

/// Pours a field into a target spread: the pixel at rank u (0 lowest, 1 highest) gets the height `curve` gives there.
pub fn spread(field: &[f32], curve: &[(f64, f64)]) -> Vec<u8> {
    let mut order: Vec<usize> = (0..field.len()).collect();
    order.sort_by(|a, b| (field[*a] as f64).partial_cmp(&(field[*b] as f64)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
    let mut out = vec![0u8; field.len()];
    let last = order.len() - 1;
    let mut seg = 0;
    for (r, idx) in order.iter().enumerate() {
        let u = r as f64 / last as f64;
        while seg < curve.len() - 2 && u > curve[seg + 1].0 {
            seg += 1;
        }
        let (u0, h0) = curve[seg];
        let (u1, h1) = curve[seg + 1];
        let t = if u1 > u0 { ((u - u0) / (u1 - u0)).max(0.0).min(1.0) } else { 0.0 };
        out[*idx] = js_round(255.0 * (h0 + (h1 - h0) * t)) as u8;
    }
    out
}

const KNIT_ROWS: f64 = 18.0;
const KNIT_STITCHES: f64 = 13.0;
const KNIT_LEAN: f64 = 0.6;
const KNIT_ROW: f64 = 0.55;
const PASTEL_KNIT: f64 = 0.24;
fn knit(x: f64, y: f64) -> f64 {
    let gy = (y / PSIDE as f64) * KNIT_ROWS;
    let row = gy.floor();
    let v = gy - row;
    let lean = (if row % 2.0 == 0.0 { 1.0 } else { -1.0 }) * (v - 0.5) * KNIT_LEAN;
    let u = (x / PSIDE as f64) * KNIT_STITCHES + (row % 2.0) * 0.5 + lean;
    libm::sin(std::f64::consts::PI * v) * (KNIT_ROW + (1.0 - KNIT_ROW) * libm::sin(std::f64::consts::PI * (u - u.floor())))
}

fn pastel_bytes() -> Vec<u8> {
    let field = draw(|x, y| {
        let wx = x + (cell_noise(x, y, 8, 8, 21) - 0.5) * 6.0;
        cell_noise(wx, y, 100, 170, 31) * 0.28 + cell_noise(wx, y, 64, 128, 32) * 0.28 + cell_noise(wx, y, 28, 85, 35) * 0.2 + cell_noise(wx, y, 12, 48, 33) * 0.12 + hash(x as i32, y as i32, 34) * 0.25 + knit(x, y) * PASTEL_KNIT
    });
    spread(&field, &[(0.0, 0.3), (0.02, 0.4), (0.06, 0.5), (0.15, 0.6), (0.29, 0.7), (0.47, 0.8), (0.73, 0.9), (1.0, 1.0)])
}

fn charcoal_bytes() -> Vec<u8> {
    let field = draw(|x, y| cell_noise(x, y, 128, 128, 41) * 0.3 + cell_noise(x, y, 64, 64, 42) * 0.26 + cell_noise(x, y, 32, 32, 43) * 0.05 + hash(x as i32, y as i32, 45) * 0.39);
    spread(&field, &[(0.0, 0.0), (0.01, 0.6), (0.04, 0.85), (0.1, 0.95), (1.0, 1.0)])
}

/// A dry, streaky wash (Dry Acrylic Wash): hairlines and dashes lying along the stroke, with blotches over them, pressed into a spread where a good part of the sheet is
/// low (the paint passes) and the rest climbs, the way Procreate's picture of it breaks up at the ends of a stroke and stays solid between.
fn dry_acrylic_bytes() -> Vec<u8> {
    let field = draw(|x, y| {
        let wy = y + (cell_noise(x, y, 8, 8, 81) - 0.5) * 3.0;
        cell_noise(x, wy, 10, 128, 82) * 0.35 + cell_noise(x, wy, 24, 48, 83) * 0.25 + cell_noise(x, y, 16, 16, 84) * 0.2 + hash(x as i32, y as i32, 85) * 0.2
    });
    spread(&field, &[(0.0, 0.0), (0.15, 0.12), (0.5, 0.45), (0.85, 0.85), (1.0, 1.0)])
}

/// A dry, torn clay (Artery Clay): lumps and ragged chunks drawn out along the stroke, with almost no fine tooth, spread so that most of the sheet lets paint through and a
/// tail does not. A stroke's edge tears in chunks and its ends come apart in dashes, where the fine charcoal paper only speckled it.
fn clay_bytes() -> Vec<u8> {
    let field = draw(|x, y| {
        let wx = x + (cell_noise(x, y, 6, 6, 91) - 0.5) * 8.0;
        cell_noise(wx, y, 6, 48, 92) * 0.3 + cell_noise(wx, y, 12, 64, 93) * 0.3 + cell_noise(wx, y, 24, 96, 94) * 0.2 + cell_noise(x, y, 8, 8, 95) * 0.2 + hash(x as i32, y as i32, 96) * 0.05
    });
    spread(&field, &[(0.0, 0.0), (0.3, 0.15), (0.7, 0.5), (0.93, 0.85), (1.0, 1.0)])
}

fn splatter_bytes() -> Vec<u8> {
    let field = draw(|x, y| {
        // Pin pricks: each cell of a coarse grid may hold one, of a size that varies, sitting where its hash says.
        let mut speck = 0f64;
        for gy in -1i64..=1 {
            for gx in -1i64..=1 {
                let cx = (x / 6.0).floor() as i64 + gx;
                let cy = (y / 6.0).floor() as i64 + gy;
                let wx = (((cx % 43) + 43) % 43) as i32;
                let wy = (((cy % 43) + 43) % 43) as i32;
                if hash(wx, wy, 51) > 0.24 {
                    continue;
                }
                let px = cx as f64 * 6.0 + hash(wx, wy, 52) * 6.0;
                let py = cy as f64 * 6.0 + hash(wx, wy, 53) * 6.0;
                let r = 0.45 + hash(wx, wy, 54) * hash(wx, wy, 55) * 1.6;
                let d = fl_dab::hypot(x - px, y - py) / r;
                if d < 1.0 {
                    speck = speck.max(1.0 - d * d);
                }
            }
        }
        let tooth = cell_noise(x, y, 128, 128, 56) * 0.5 + cell_noise(x, y, 43, 43, 57) * 0.3 + hash(x as i32, y as i32, 58) * 0.2;
        tooth * 0.25 - speck * 1.5
    });
    spread(&field, &[(0.0, 0.0), (1.0, 1.0)])
}

fn canvas_bytes() -> Vec<u8> {
    let p = 8.0; // pixels from one thread to the next, so 32 threads across a tile
    let field = draw(|x, y| {
        // Each thread wanders a little off straight, and each has its own thickness and its own height.
        let wy = y + (cell_noise(x, y, 4, 4, 61) - 0.5) * 3.2 + (cell_noise(x, y, 32, 16, 62) - 0.5) * 1.2;
        let wx = x + (cell_noise(x, y, 4, 4, 63) - 0.5) * 3.2 + (cell_noise(x, y, 16, 32, 64) - 0.5) * 1.2;
        let row = (wy / p).floor();
        let col = (wx / p).floor();
        let r = (((row as i64 % 32) + 32) % 32) as i32;
        let c = (((col as i64 % 32) + 32) % 32) as i32;
        let fy = (wy / p - row) * 2.0 - 1.0;
        let fx = (wx / p - col) * 2.0 - 1.0;
        // Where a thread runs over, its round back; under, the dip beside it. Which goes over alternates, in a twill.
        let over = (r + c) % 2 == 0;
        let across = if over { 1.0 - fy * fy } else { 1.0 - fx * fx };
        let pi = std::f64::consts::PI;
        let along = if over { 0.55 + 0.45 * libm::cos(fx * pi * 0.5) } else { 0.35 + 0.4 * libm::cos(fy * pi * 0.5) };
        let thread = 0.75 + (hash(r, c, 65) - 0.5) * 0.3;
        let fuzz = cell_noise(x, y, 128, 128, 66) * 0.2;
        (across * along * thread + fuzz) * (if over { 1.0 } else { 0.8 })
    });
    spread(&field, &[(0.0, 0.1), (0.5, 0.62), (1.0, 1.0)])
}

fn picture(bytes: &[u8]) -> Value {
    json!({ "side": PSIDE, "data": packed_data(bytes) })
}

macro_rules! cached {
    ($name:ident, $bytes:ident) => {
        pub fn $name() -> Value {
            static CELL: OnceLock<Value> = OnceLock::new();
            CELL.get_or_init(|| picture(&$bytes())).clone()
        }
    };
}
cached!(fibre_paper, fibre_bytes);
cached!(pastel_paper, pastel_bytes);
cached!(charcoal_paper, charcoal_bytes);
cached!(splatter_paper, splatter_bytes);
cached!(dry_acrylic_paper, dry_acrylic_bytes);
cached!(clay_paper, clay_bytes);
cached!(canvas_paper, canvas_bytes);

/// The raw bytes of each stand in paper, for the tests.
pub fn paper_bytes(which: &str) -> Vec<u8> {
    match which {
        "fibre" => fibre_bytes(),
        "pastel" => pastel_bytes(),
        "charcoal" => charcoal_bytes(),
        "splatter" => splatter_bytes(),
        "dry_acrylic" => dry_acrylic_bytes(),
        "clay" => clay_bytes(),
        _ => canvas_bytes(),
    }
}
