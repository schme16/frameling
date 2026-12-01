//! Paper tooth for vector lines (`src/dry/tooth.ts`): the dry media's paper and maths run on a drawn line instead of a pixel layer.
//! The line stays its points. When it is drawn, dabs go along it the way the pixel tool lays them, each as wide as the line is there
//! and as hard as the pen pressed, and every pixel takes pigment from that reach and the height of the paper under it. The paper tile
//! is held still against the page (in document pixels), so two lines over each other meet the same bumps. Pure: the same in a test,
//! the canvas and an export.

use crate::dry::{deposit, paper_info, pit_depth, streak_at, Soft, PAPERS};
use crate::{js_round, num_or};
use fl_dab::paper::{paper_tile, PaperKind, TILE};
use fl_format::types::StrokePoint;
use fl_geom::js::hypot;
use fl_geom::outline::{get_stroke_points, SPoint};
use serde_json::Value;

/// What a paper tooth effect keeps, in the units the Effects panel shows (`effects/model.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToothParams {
    /// How hard the stick is pressed, 0 to 1. A pen's pressure scales it along the line.
    pub press: f64,
    /// How firm the edge is, 0 (soft all the way in) to 1 (hard).
    pub hardness: f64,
    /// How much the paper's bumps decide where pigment lands, 0 to 1.
    pub tooth: f64,
    /// How gradually a pixel goes from bare to covered.
    pub soft: f64,
    /// The most of a pixel one pass can cover.
    pub ceiling: f64,
    /// How much the stick's own bumps streak the mark, 0 to 1.
    pub streak: f64,
    pub paper: PaperKind,
    /// How many document pixels one pixel of the paper tile covers (1 is the usual grain).
    pub grain: f64,
    /// Which stick: the streaks differ from one line to the next.
    pub seed: i32,
}

/// `Number(v)` for a saved setting: a number, or a string that reads as one; NaN otherwise.
fn number_of(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        Some(Value::Bool(b)) => *b as u8 as f64,
        Some(Value::Null) => 0.0,
        _ => f64::NAN,
    }
}

/// The effect's settings (percent and so on) as the numbers the maths wants.
pub fn tooth_params(v: &Value) -> ToothParams {
    let pct = |k: &str, d: f64| -> f64 { (num_or(number_of(v.get(k)), d) / 100.0).clamp(0.0, 1.0) };
    let idx = js_round(num_or(number_of(v.get("paper")), 2.0));
    let paper = PAPERS[(idx.max(0.0) as usize).min(PAPERS.len() - 1)].id;
    ToothParams {
        press: f64::max(0.02, pct("press", 80.0)),
        hardness: pct("edge", 30.0),
        tooth: pct("tooth", 100.0),
        soft: f64::max(0.03, pct("soft", 42.0)),
        ceiling: f64::max(0.05, pct("cover", 98.0)),
        streak: pct("streak", 35.0),
        paper,
        grain: f64::min(8.0, f64::max(0.25, num_or(number_of(v.get("grain")), 1.0))),
        seed: crate::to_i32(js_round(num_or(number_of(v.get("seed")), 0.0))),
    }
}

/// The affine map from document pixels to the canvas they are drawn on: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

pub const IDENTITY: View = View { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

fn scale_of(m: &View) -> f64 {
    let s = (m.a * m.d - m.b * m.c).abs().sqrt();
    if s == 0.0 || s.is_nan() { 1.0 } else { s }
}

/// The inverse of a view (a plain affine inverse), for turning a canvas pixel back into a page point.
pub fn invert(m: &View) -> View {
    let det = match m.a * m.d - m.b * m.c {
        d if d == 0.0 || d.is_nan() => 1.0,
        d => d,
    };
    let a = m.d / det;
    let b = -m.b / det;
    let c = -m.c / det;
    let d = m.a / det;
    View { a, b, c, d, e: -(a * m.e + c * m.f), f: -(b * m.e + d * m.f) }
}

/// One dab of the stick, in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub x: f64,
    pub y: f64,
    /// Radius in canvas pixels.
    pub r: f64,
    /// How far the stick reaches into the paper (the pressure), 0 to 1.
    pub s: f64,
    /// The way the stick is moving, a unit step, in canvas pixels.
    pub dx: f64,
    pub dy: f64,
}

/// How much a pen's pressure changes the stick's reach: the usual (0.5) is a share of 1, light is under it, hard is over.
pub fn pressure_reach(p: f64) -> f64 {
    0.25 + 1.5 * p.clamp(0.0, 1.0)
}

/// How a line's width comes about (the brush's own settings), so the dabs are as wide as the outline is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidthLaw {
    pub size: f64,
    pub thinning: f64,
    pub streamline: f64,
    /// Widths worked out from the speed (a mouse) rather than taken from the pen.
    pub simulate: bool,
    pub taper_start: f64,
    pub taper_end: f64,
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The pressure a mouse stroke is given from its speed, as perfect-freehand does it.
fn speed_pressure(prev: f64, dist: f64, size: f64) -> f64 {
    let r = f64::min(1.0, dist / size);
    f64::min(1.0, prev + (f64::min(1.0, 1.0 - r) - prev) * (r * 0.275))
}

/// The radius of the line at each of its smoothed points, in document pixels: the same law perfect-freehand draws the outline with.
pub fn radii_of(sp: &[SPoint], w: &WidthLaw) -> Vec<f64> {
    let total = sp[sp.len() - 1].running_length;
    let taper = |v: f64| if v > 0.0 { v } else { 0.0 };
    let (t0, t1) = (taper(w.taper_start), taper(w.taper_end));
    // Where the speed-made pressure starts from: the first ten points averaged.
    let mut prev = sp[0].pressure;
    for q in sp.iter().take(10) {
        prev = (prev + if w.simulate { speed_pressure(prev, q.distance, w.size) } else { q.pressure }) / 2.0;
    }
    let mut out = Vec::with_capacity(sp.len());
    for q in sp {
        let mut p = q.pressure;
        let mut r = w.size / 2.0;
        if w.thinning != 0.0 && !w.thinning.is_nan() {
            if w.simulate {
                p = speed_pressure(prev, q.distance, w.size);
            }
            r = w.size * (0.5 - w.thinning * (0.5 - p));
        }
        let s = if t0 > 0.0 && q.running_length < t0 { (q.running_length / t0) * (2.0 - q.running_length / t0) } else { 1.0 };
        let e = if t1 > 0.0 && total - q.running_length < t1 {
            let u = (total - q.running_length) / t1 - 1.0;
            u * u * u + 1.0
        } else {
            1.0
        };
        out.push(f64::max(0.01, r * f64::min(s, e)));
        prev = p;
    }
    out
}

/// How many points per document pixel the stick's bumps are worked out at.
const STREAK_RES: f64 = 8.0;

/// The most dabs a line gets, so a very long line spaces them a little further apart rather than taking a second to draw.
pub const MAX_DABS: f64 = 2500.0;

/// The dabs that make a line: along its middle at a spacing of a tenth of the width there, each as wide as the line is there and as
/// hard as the pressure at that point. `points` are the line's points (after any trim), `m` how the page lands on the canvas.
pub fn stroke_dabs(points: &[StrokePoint], w: &WidthLaw, press: f64, m: &View) -> Vec<Dab> {
    if points.is_empty() {
        return Vec::new();
    }
    let raw: Vec<[f64; 3]> = points.iter().map(|p| [p.x, p.y, p.p]).collect();
    let sp = get_stroke_points(&raw, w.streamline, w.size, true);
    if sp.is_empty() {
        return Vec::new();
    }
    let rad = radii_of(&sp, w);
    let k = scale_of(m);
    let px = |i: usize| sp[i].point[0] * m.a + sp[i].point[1] * m.c + m.e;
    let py = |i: usize| sp[i].point[0] * m.b + sp[i].point[1] * m.d + m.f;
    // The whole length, to cap the dab count.
    let mut total = 0.0;
    for i in 1..sp.len() {
        total += hypot(px(i) - px(i - 1), py(i) - py(i - 1));
    }
    let mut out: Vec<Dab> = Vec::new();
    let (mut hx, mut hy) = (1.0f64, 0.0f64);
    let mut owed = 0.0;
    let step_min = f64::max(0.0, total / MAX_DABS);
    let mut put = |x: f64, y: f64, p: f64, r: f64, dx: f64, dy: f64, out: &mut Vec<Dab>| -> f64 {
        let rc = f64::max(0.5, r * k);
        // Turn toward the new heading a little at a time, so a corner does not make the streaks jump.
        if dx != 0.0 || dy != 0.0 {
            hx += (dx - hx) * 0.35;
            hy += (dy - hy) * 0.35;
            let n = match hypot(hx, hy) {
                n if n == 0.0 || n.is_nan() => 1.0,
                n => n,
            };
            hx /= n;
            hy /= n;
        }
        out.push(Dab { x, y, r: rc, s: f64::min(1.0, press * pressure_reach(p)), dx: hx, dy: hy });
        f64::max(f64::max(step_min, rc * 0.3), 0.5)
    };
    let mut step = put(px(0), py(0), sp[0].pressure, rad[0], 0.0, 0.0, &mut out);
    for i in 1..sp.len() {
        let (x0, y0, x1, y1) = (px(i - 1), py(i - 1), px(i), py(i));
        let len = hypot(x1 - x0, y1 - y0);
        if len < 1e-6 {
            continue;
        }
        let (dx, dy) = ((x1 - x0) / len, (y1 - y0) / len);
        let mut at = step - owed;
        while at <= len {
            let t = at / len;
            step = put(mix(x0, x1, t), mix(y0, y1, t), mix(sp[i - 1].pressure, sp[i].pressure, t), mix(rad[i - 1], rad[i], t), dx, dy, &mut out);
            at += step;
        }
        owed = len - (at - step);
    }
    // The very end of the line always gets a dab, so a taper or a cap is not cut short.
    let last = sp.len() - 1;
    put(px(last), py(last), sp[last].pressure, rad[last], 0.0, 0.0, &mut out);
    out
}

/// A picture of pigment: straight RGBA bytes for the box at (x, y), w by h canvas pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ToothPicture {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// The paper's height at a point of the page (document pixels), 0 to 1, mixed from the four tile pixels round it.
pub fn paper_at_point(tile: &[u8], u: f64, v: f64) -> f64 {
    let (fx, fy) = (u - 0.5, v - 0.5);
    let (ix, iy) = (fx.floor(), fy.floor());
    let (wx, wy) = (fx - ix, fy - iy);
    let t = TILE as i64;
    let x0 = (ix as i64).rem_euclid(t) as usize;
    let y0 = (iy as i64).rem_euclid(t) as usize;
    let (x1, y1) = ((x0 + 1) % TILE, (y0 + 1) % TILE);
    let a = tile[y0 * TILE + x0] as f64;
    let b = tile[y0 * TILE + x1] as f64;
    let c = tile[y1 * TILE + x0] as f64;
    let d = tile[y1 * TILE + x1] as f64;
    (a + (b - a) * wx + (c - a) * wy + (a - b - c + d) * wx * wy) / 255.0
}

/// The one pixel's pigment: how much of it the paper lets the stick cover at this reach.
pub fn pigment(p: &ToothParams, height: f64, reach: f64) -> f64 {
    deposit(reach, pit_depth(height, paper_info(p.paper).tooth, p.tooth), 0.0, &Soft { soft: p.soft, ceiling: p.ceiling, lift: 0.0 })
}

/// The finished picture of a line: every pixel the dabs reach takes pigment from the deepest dab there and the paper's height at
/// that point of the page. `clip` keeps the box inside the canvas (so a huge zoom does not make a huge box). None when nothing is drawn.
pub fn tooth_stroke(dabs: &[Dab], p: &ToothParams, rgb: [u8; 3], opacity: f64, m: &View, clip: Option<(u32, u32)>) -> Option<ToothPicture> {
    if dabs.is_empty() {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for d in dabs {
        x0 = f64::min(x0, d.x - d.r - 1.0);
        y0 = f64::min(y0, d.y - d.r - 1.0);
        x1 = f64::max(x1, d.x + d.r + 1.0);
        y1 = f64::max(y1, d.y + d.r + 1.0);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (x0.floor() as i64, y0.floor() as i64, x1.ceil() as i64, y1.ceil() as i64);
    if let Some((cw, ch)) = clip {
        x0 = x0.max(0);
        y0 = y0.max(0);
        x1 = x1.min(cw as i64);
        y1 = y1.min(ch as i64);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if w < 1 || h < 1 {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    let k = scale_of(m);
    let mut reach = vec![0f32; wu * hu];
    // How the stick's bumps vary across the line, worked out once on a fine row of points (the dabs only ever ask for these).
    let mut widest = 0.0f64;
    for d in dabs {
        widest = f64::max(widest, d.r);
    }
    let half = ((widest + 2.0) / k).ceil();
    let n_bump = (2.0 * half * STREAK_RES + 2.0) as usize;
    let mut bump = vec![0f32; n_bump];
    if p.streak > 0.0 {
        for (i, b) in bump.iter_mut().enumerate() {
            *b = (1.0 - p.streak * streak_at(i as f64 / STREAK_RES - half, p.seed)) as f32;
        }
    } else {
        bump.fill(1.0);
    }
    for d in dabs {
        let r = d.r;
        // The same soft edge as the pixel tool's dab (`falloff`), written out so a dab costs little.
        let edge = f64::max((1.0 - p.hardness) * r, 0.75);
        let inner = f64::max(0.0, r - edge);
        let inner2 = inner * inner;
        let r2 = r * r;
        let ya = y0.max((d.y - r - 1.0).floor() as i64);
        let yb = (y1 - 1).min((d.y + r + 1.0).ceil() as i64);
        for y in ya..=yb {
            let oy = y as f64 + 0.5 - d.y;
            let rest = r2 - oy * oy;
            if rest <= 0.0 {
                continue;
            }
            let span = rest.sqrt();
            let xa = x0.max((d.x - span - 0.5).ceil() as i64);
            let xb = (x1 - 1).min((d.x + span - 0.5).floor() as i64);
            let row = (y - y0) * w - x0;
            for x in xa..=xb {
                let ox = x as f64 + 0.5 - d.x;
                let q = ox * ox + oy * oy;
                let mut cov = 1.0;
                if q > inner2 {
                    let t = (q.sqrt() - inner) / edge;
                    cov = if t >= 1.0 { 0.0 } else { 1.0 - t * t * (3.0 - 2.0 * t) };
                    if cov <= 0.0 {
                        continue;
                    }
                }
                // How far this pixel is to the side of the line's middle decides how much of the stick's bumps it feels.
                let across = (oy * d.dx - ox * d.dy) / k;
                let bi = js_round((across + half) * STREAK_RES);
                // A bump past either end is undefined in the TypeScript, which makes the strength NaN, which is never bigger.
                if !(bi >= 0.0 && (bi as usize) < bump.len()) {
                    continue;
                }
                let v = cov * d.s * bump[bi as usize] as f64;
                let at = (row + x) as usize;
                if v > reach[at] as f64 {
                    reach[at] = if v > 1.0 { 1.0 } else { v as f32 };
                }
            }
        }
    }
    let inv = invert(m);
    let tile = paper_tile(p.paper);
    let mut data = vec![0u8; wu * hu * 4];
    let mut any = false;
    // A page that is not turned reads the paper along a row and a column, so the tile positions are worked out once for each.
    let axis = inv.b == 0.0 && inv.c == 0.0;
    let mut col_at = vec![0usize; if axis { wu * 2 } else { 0 }];
    let mut col_w = vec![0f32; if axis { wu } else { 0 }];
    let t = TILE as i64;
    if axis {
        for x in 0..wu {
            let f = ((x0 as f64 + x as f64 + 0.5) * inv.a + inv.e) / p.grain - 0.5;
            let i = f.floor();
            col_w[x] = (f - i) as f32;
            col_at[x * 2] = (i as i64).rem_euclid(t) as usize;
            col_at[x * 2 + 1] = ((i as i64) + 1).rem_euclid(t) as usize;
        }
    }
    for y in 0..hu {
        let (mut row_a, mut row_b, mut wy) = (0usize, 0usize, 0.0f64);
        if axis {
            let f = ((y0 as f64 + y as f64 + 0.5) * inv.d + inv.f) / p.grain - 0.5;
            let j = f.floor();
            wy = f - j;
            row_a = (j as i64).rem_euclid(t) as usize * TILE;
            row_b = ((j as i64) + 1).rem_euclid(t) as usize * TILE;
        }
        for x in 0..wu {
            let at = y * wu + x;
            let rc = reach[at] as f64;
            if rc <= 0.0 {
                continue;
            }
            let height = if axis {
                let wx = col_w[x] as f64;
                let (xa, xb) = (col_at[x * 2], col_at[x * 2 + 1]);
                let ta = tile[row_a + xa] as f64;
                let tb = tile[row_a + xb] as f64;
                let tc = tile[row_b + xa] as f64;
                let td = tile[row_b + xb] as f64;
                (ta + (tb - ta) * wx + (tc - ta) * wy + (ta - tb - tc + td) * wx * wy) / 255.0
            } else {
                let cx = x0 as f64 + x as f64 + 0.5;
                let cy = y0 as f64 + y as f64 + 0.5;
                paper_at_point(&tile, (cx * inv.a + cy * inv.c + inv.e) / p.grain, (cx * inv.b + cy * inv.d + inv.f) / p.grain)
            };
            let a = pigment(p, height, rc) * opacity;
            if a <= 0.0 {
                continue;
            }
            let o = at * 4;
            data[o] = rgb[0];
            data[o + 1] = rgb[1];
            data[o + 2] = rgb[2];
            data[o + 3] = js_round(a * 255.0).clamp(0.0, 255.0) as u8;
            any = true;
        }
    }
    any.then_some(ToothPicture { x: x0 as i32, y: y0 as i32, w: w as u32, h: h as u32, data })
}

/// Paper tooth on any picture (a fill, a layer, a whole canvas): the drawing's own see-through says how far the stick reaches, so a
/// solid fill is pressed hard and its soft or half-see-through parts catch only the paper's peaks. `bytes` are straight RGBA and are
/// changed in place.
pub fn tooth_bytes(bytes: &mut [u8], w: usize, h: usize, p: &ToothParams, m: &View) {
    let inv = invert(m);
    let tile = paper_tile(p.paper);
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let a = bytes[o + 3];
            if a == 0 {
                continue;
            }
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            let u = (cx * inv.a + cy * inv.c + inv.e) / p.grain;
            let v = (cx * inv.b + cy * inv.d + inv.f) / p.grain;
            let reach = f64::min(1.0, (a as f64 / 255.0) * p.press);
            bytes[o + 3] = js_round(pigment(p, paper_at_point(&tile, u, v), reach) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

/// The settings a new Paper tooth effect starts with for a dry medium, in the units the Effects panel shows (`toothValues`).
pub fn tooth_values(medium: &crate::dry::Medium, grain: f64, seed: f64, streak: Option<f64>, paper: PaperKind) -> Value {
    let pct = |v: f64| js_round(v * 100.0);
    let idx = PAPERS.iter().position(|p| p.id == paper).unwrap_or(0) as f64;
    serde_json::json!({
        "press": pct(medium.press), "tooth": pct(medium.tooth), "edge": pct(medium.hardness), "soft": pct(medium.soft), "cover": pct(medium.ceiling),
        "streak": pct(streak.unwrap_or(medium.streak)), "paper": idx, "grain": grain, "seed": seed,
    })
}
