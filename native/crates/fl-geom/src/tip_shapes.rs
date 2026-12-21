//! What a brush tip draws, as plain shapes. A tipped line is still kept as its points (a stroke with `brush.tip`); this
//! turns it into ordinary fills and lines when it is drawn or exported. A port of `src/geometry/tipShapes.ts`:
//!
//! - chalk and charcoal: one fill with the grain cut out of it as tiny holes, and a rough edge
//! - watercolour: a soft halo, a see-through body and a darker line round the edge
//! - stamp: one small fill for each stamp along the line
//!
//! The grain sits on a grid fixed to the page, not to the line, so two lines over each other show the same paper. The
//! outline of the line itself comes in as a function, which keeps this file free of the outline's cache.

use crate::bezier::{path_point, sp_points, sub_path};
use crate::clip::{self, Pair};
use crate::js::{hypot, max, min, round, truthy};
use crate::jsmath::{atan2, cos, pow, sin, to_i32};
use crate::outline::{Pt, stroke_point_list};
use crate::tip::{ResolvedTip, plain_brush, resolve_tip};
use crate::tip_ribbon::{along_shapes, bristle_shapes, edged_shapes, nib_shapes};
use fl_format::types::{BrushSettings, FillShape, LineCap, LineJoin, PathShape, PathStroke, Rest, Shape, StrokePoint, StrokeShape, SubPath};
use std::collections::HashSet;

/// The outline polygon of a line drawn with this brush (the line's own, whatever tip it has).
pub type OutlineFn<'a> = &'a dyn Fn(&StrokeShape, &BrushSettings) -> Vec<Pt>;

/// A point.
pub type V = [f64; 2];

/// Most stamps on one line.
pub const MAX_STAMPS: f64 = 3000.0;
/// Most grain holes in one line. Bigger lines get fewer, bigger ones instead.
pub const MAX_HOLES: f64 = 4000.0;
const MAX_CELLS: f64 = 300000.0;

/// `Math.round(v * 100) / 100`.
pub fn r2(v: f64) -> f64 {
    round(v * 100.0) / 100.0
}

/// A closed outline from points, each rounded to hundredths.
pub fn closed_path(points: impl IntoIterator<Item = V>) -> SubPath {
    sub_path(points.into_iter().map(|p| path_point(r2(p[0]), r2(p[1]))).collect(), true)
}

/// A plain fill.
pub fn fill_shape(id: String, paths: Vec<SubPath>, color: &str, opacity: f64) -> FillShape {
    FillShape { id, origin: None, group: None, ext: None, repeat: None, effects: None, paths, color: color.to_owned(), opacity, gradient: None, rest: Rest::new() }
}

// ---------------------------------------------------------------- random numbers that stay put

/// A steady number from 0 up to 1 for three whole numbers.
pub fn hash3(a: f64, b: f64, c: f64) -> f64 {
    let mut h: u32 = (to_i32(a) as u32).wrapping_mul(0x27d4eb2d) ^ (to_i32(b) as u32).wrapping_mul(0x165667b1) ^ (to_i32(c) as u32).wrapping_mul(0x9e3779b1);
    h = (h ^ (h >> 15)).wrapping_mul(0x85ebca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    h ^= h >> 16;
    h as f64 / 4294967296.0
}

/// Smooth noise from 0 up to 1: steady numbers on a grid, blended between.
pub fn vnoise(x: f64, y: f64, seed: f64) -> f64 {
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash3(ix, iy, seed);
    let b = hash3(ix + 1.0, iy, seed);
    let c = hash3(ix, iy + 1.0, seed);
    let d = hash3(ix + 1.0, iy + 1.0, seed);
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

// ---------------------------------------------------------------- outlines

/// The line's outline as a ring of points, drawn the way the canvas draws it (quadratic curves through the midpoints).
pub fn ring_from(o: &[Pt], per: usize) -> Vec<V> {
    let n = o.len();
    if n < 3 {
        return Vec::new();
    }
    if n < 4 {
        return o.to_vec();
    }
    let mut out: Vec<V> = vec![[o[0][0], o[0][1]]];
    let mut cx = o[0][0];
    let mut cy = o[0][1];
    for i in 0..n {
        let a = o[i];
        let b = o[(i + 1) % n];
        let ex = (a[0] + b[0]) / 2.0;
        let ey = (a[1] + b[1]) / 2.0;
        for k in 1..=per {
            let t = k as f64 / per as f64;
            let mt = 1.0 - t;
            out.push([mt * mt * cx + 2.0 * mt * t * a[0] + t * t * ex, mt * mt * cy + 2.0 * mt * t * a[1] + t * t * ey]);
        }
        cx = ex;
        cy = ey;
    }
    out
}

/// A closed ring with its points `step` apart (the first point stays).
pub fn resample(ring: &[V], step: f64) -> Vec<V> {
    let n = ring.len();
    let mut out: Vec<V> = Vec::new();
    if n < 2 {
        return ring.to_vec();
    }
    let mut next = 0.0;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let len = hypot(b[0] - a[0], b[1] - a[1]);
        while next < len - 1e-9 && out.len() < 200000 {
            let t = if truthy(Some(len)) { next / len } else { 0.0 };
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            next += step;
        }
        next -= len;
    }
    out
}

/// Pushes a ring's points in and out along the edge, by noise tied to where they are on the page (so the edge is steady).
pub fn roughen(ring: &[V], amp: f64, scale: f64, seed: f64) -> Vec<V> {
    let n = ring.len();
    if n < 3 || amp <= 0.0 {
        return ring.to_vec();
    }
    ring.iter()
        .enumerate()
        .map(|(i, p)| {
            let a = ring[(i + n - 1) % n];
            let b = ring[(i + 1) % n];
            let mut nx = -(b[1] - a[1]);
            let mut ny = b[0] - a[0];
            let h = hypot(nx, ny);
            let l = if truthy(Some(h)) { h } else { 1.0 };
            nx /= l;
            ny /= l;
            let d = (vnoise(p[0] / scale, p[1] / scale, seed) - 0.5) * 2.0 * amp + (vnoise(p[0] / (scale * 0.35) + 11.0, p[1] / (scale * 0.35), seed + 1.0) - 0.5) * amp * 0.8;
            [p[0] + nx * d, p[1] + ny * d]
        })
        .collect()
}

// ---------------------------------------------------------------- which grid cells are inside

/// Which cells of a page-fixed grid are inside some rings.
#[derive(Debug, Clone)]
pub struct Cover {
    /// The cell size.
    pub g: f64,
    /// The grid's first cell, in whole cells from the page's corner.
    pub gx0: f64,
    /// Likewise down.
    pub gy0: f64,
    /// Cells across.
    pub nx: usize,
    /// Cells down.
    pub ny: usize,
    /// 1 where the middle of the cell is inside.
    pub inside: Vec<u8>,
    /// The most rings that lie over each other anywhere (2 or more means the line crosses itself).
    pub max_wind: f64,
}

/// Which cells of a page-fixed grid have their middle inside the rings. `even_odd` false counts overlaps as inside (as the canvas does).
pub fn cover(rings: &[&[V]], g0: f64, even_odd: bool) -> Option<Cover> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for r in rings {
        for p in r.iter() {
            if p[0] < x0 {
                x0 = p[0];
            }
            if p[0] > x1 {
                x1 = p[0];
            }
            if p[1] < y0 {
                y0 = p[1];
            }
            if p[1] > y1 {
                y1 = p[1];
            }
        }
    }
    if !(x1 > x0) || !(y1 > y0) {
        return None;
    }
    let mut g = g0;
    let cells = ((x1 - x0) / g + 2.0) * ((y1 - y0) / g + 2.0);
    if cells > MAX_CELLS {
        g *= (cells / MAX_CELLS).sqrt();
    }
    let gx0 = (x0 / g).floor();
    let gy0 = (y0 / g).floor();
    let nx = ((x1 / g).ceil() - gx0 + 1.0) as usize;
    let ny = ((y1 / g).ceil() - gy0 + 1.0) as usize;
    let mut rows: Vec<Vec<(f64, f64)>> = vec![Vec::new(); ny];
    for r in rings {
        let n = r.len();
        for i in 0..n {
            let a = r[i];
            let b = r[(i + 1) % n];
            if a[1] == b[1] {
                continue;
            }
            let dir = if b[1] > a[1] { 1.0 } else { -1.0 };
            let lo = min(a[1], b[1]);
            let hi = max(a[1], b[1]);
            let j0 = max(0.0, (lo / g - 0.5 - gy0).ceil());
            let j1 = min(ny as f64 - 1.0, (hi / g - 0.5 - gy0).ceil() - 1.0);
            let mut j = j0;
            while j <= j1 {
                let yc = (gy0 + j + 0.5) * g;
                let x = a[0] + ((yc - a[1]) / (b[1] - a[1])) * (b[0] - a[0]);
                rows[j as usize].push((x, dir));
                j += 1.0;
            }
        }
    }
    let mut inside = vec![0u8; nx * ny];
    let mut max_wind = 0.0;
    for (j, ev) in rows.iter_mut().enumerate() {
        if ev.is_empty() {
            continue;
        }
        ev.sort_by(|p, q| {
            let d = p.0 - q.0;
            if d < 0.0 { std::cmp::Ordering::Less } else if d > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
        });
        let mut w = 0.0;
        let mut e = 0;
        for i in 0..nx {
            let cx = (gx0 + i as f64 + 0.5) * g;
            while e < ev.len() && ev[e].0 <= cx {
                w += ev[e].1;
                e += 1;
            }
            let aw: f64 = f64::abs(w);
            if aw > max_wind {
                max_wind = aw;
            }
            let inn = if even_odd { aw % 2.0 == 1.0 } else { aw > 0.0 };
            inside[j * nx + i] = inn as u8;
        }
    }
    Some(Cover { g, gx0, gy0, nx, ny, inside, max_wind })
}

// ---------------------------------------------------------------- chalk and charcoal

fn to_path(ring: &[V]) -> SubPath {
    closed_path(ring.iter().copied())
}

/// The rings of an outline with its overlaps joined (a line that crosses itself would otherwise show holes where it does).
fn joined(ring: &[V]) -> Vec<Vec<V>> {
    let mut pairs: Vec<Pair> = ring.to_vec();
    pairs.push(pairs[0]);
    let Ok(geom) = clip::union(&vec![vec![pairs]], &[]) else { return vec![ring.to_vec()] };
    let mut out: Vec<Vec<V>> = Vec::new();
    for poly in &geom {
        for r in poly {
            if r.len() > 3 {
                out.push(r[..r.len() - 1].to_vec());
            }
        }
    }
    if out.is_empty() { vec![ring.to_vec()] } else { out }
}

struct Grain {
    /// Grid cell size and how hard the edge is pushed about, in document pixels.
    g: f64,
    edge: f64,
    /// How big the clumps in the grain are, in cells.
    clump: f64,
}

/// The most grain cells a line is worked out with. A big brush gets coarser grain rather than tens of thousands of holes.
const GRAIN_CELLS: f64 = 20000.0;

fn grain_for(chalk: bool, t: &ResolvedTip, size: f64, area: f64) -> Grain {
    let own = max(1.2, min(4.5 * t.grain, size * 0.32));
    let base = max(own, (area / GRAIN_CELLS).sqrt());
    if chalk { Grain { g: base, edge: 0.3 * base, clump: 5.0 } } else { Grain { g: base, edge: 0.7 * base, clump: 3.0 } }
}

fn grain_shape(s: &StrokeShape, outline: &[Pt], chalk: bool, t: &ResolvedTip) -> Option<Vec<Shape>> {
    let size = s.brush.size;
    let base = ring_from(outline, 2);
    if base.len() < 4 {
        return None;
    }
    // How much paper the line covers (the outline's area), which is what the work grows with.
    let mut twice = 0.0;
    for i in 0..base.len() {
        let p = base[i];
        let q = base[(i + 1) % base.len()];
        twice += p[0] * q[1] - q[0] * p[1];
    }
    let gr = grain_for(chalk, t, size, f64::abs(twice) / 2.0);
    // Join the outline's overlaps, when it has any.
    let first = cover(&[&base], gr.g, false)?;
    let clean: Vec<Vec<V>> = if first.max_wind >= 2.0 { joined(&base) } else { vec![base.clone()] };
    // A rough edge, with points close enough together to show it.
    let step = max(0.7, gr.g * 0.6);
    let rough: Vec<Vec<V>> = clean.iter().map(|r| roughen(&resample(r, step), gr.edge, gr.g * 2.5, if chalk { 3.0 } else { 5.0 })).collect();
    let mut paths: Vec<SubPath> = rough.iter().filter(|r| r.len() >= 3).map(|r| to_path(r)).collect();
    let holes = grain_holes(&rough, &gr, t.amount, chalk);
    paths.extend(holes);
    Some(vec![Shape::Fill(fill_shape(format!("{}~t", s.id), paths, &s.color, s.opacity))])
}

fn inside_at(fine: &Cover, x: f64, y: f64) -> bool {
    let i = (x / fine.g).floor() - fine.gx0;
    let j = (y / fine.g).floor() - fine.gy0;
    i >= 0.0 && j >= 0.0 && i < fine.nx as f64 && j < fine.ny as f64 && fine.inside[j as usize * fine.nx + i as usize] == 1
}

fn grain_holes(rings: &[Vec<V>], gr: &Grain, amount: f64, chalk: bool) -> Vec<SubPath> {
    // A finer grid than the grain's own says what is inside, so a hole can sit right up to the edge without crossing it.
    let refs: Vec<&[V]> = rings.iter().map(|r| r.as_slice()).collect();
    let Some(fine) = cover(&refs, gr.g / 3.0, true) else { return Vec::new() };
    let inside = |x: f64, y: f64| inside_at(&fine, x, y);
    let g = max(gr.g, fine.g * 3.0);
    let gx0 = ((fine.gx0 * fine.g) / g).floor() as i64;
    let gy0 = ((fine.gy0 * fine.g) / g).floor() as i64;
    let gx1 = (((fine.gx0 + fine.nx as f64) * fine.g) / g).ceil() as i64;
    let gy1 = (((fine.gy0 + fine.ny as f64) * fine.g) / g).ceil() as i64;
    let nx = gx1 - gx0;
    let seed = if chalk { 17.0 } else { 29.0 };
    // A bigger line has more cells than it can keep holes for: thin them evenly rather than stopping part way.
    let mut candidates = 0.0;
    for gy in gy0..gy1 {
        for gx in gx0..gx1 {
            if inside((gx as f64 + 0.5) * g, (gy as f64 + 0.5) * g) {
                candidates += 1.0;
            }
        }
    }
    let keep = min(1.0, MAX_HOLES / max(1.0, candidates * max(0.05, amount)));
    let mut out: Vec<SubPath> = Vec::new();
    let mut used: HashSet<i64> = HashSet::new();
    let make = |cx: f64, cy: f64, rad: f64, gx: f64, gy: f64, k0: f64| -> Option<SubPath> {
        let n = if hash3(gx, gy, seed + k0) < 0.5 { 5 } else { 6 };
        let rot = hash3(gx, gy, seed + k0 + 1.0) * std::f64::consts::PI * 2.0;
        let mut pts = Vec::new();
        for k in 0..n {
            let a = rot + (k as f64 / n as f64) * std::f64::consts::PI * 2.0 + (hash3(gx, gy, seed + k0 + 10.0 + k as f64) - 0.5) * 0.8;
            let r = rad * (0.75 + 0.5 * hash3(gx, gy, seed + k0 + 20.0 + k as f64));
            let x = cx + cos(a) * r;
            let y = cy + sin(a) * r;
            // Inside with room to spare on every side, so the hole never reaches the edge.
            let m = fine.g * 0.75;
            if !inside(x, y) || !inside(x + m, y) || !inside(x - m, y) || !inside(x, y + m) || !inside(x, y - m) {
                return None;
            }
            pts.push(path_point(r2(x), r2(y)));
        }
        Some(sub_path(pts, true))
    };
    for gy in gy0..gy1 {
        for gx in gx0..gx1 {
            let at = (gy - gy0) * nx + (gx - gx0);
            let (fx, fy) = (gx as f64, gy as f64);
            if used.contains(&at) || !inside((fx + 0.5) * g, (fy + 0.5) * g) {
                continue;
            }
            let clump = vnoise(fx / gr.clump, fy / gr.clump, seed);
            let p = min(0.95, amount * (if chalk { 2.1 } else { 2.2 }) * (0.25 + 1.1 * clump));
            if hash3(fx, fy, seed + 2.0) >= p {
                continue;
            }
            if keep < 1.0 && hash3(fx, fy, seed + 9.0) >= keep {
                continue;
            }
            // Now and then a bigger gap, over four cells, where the grain is thick.
            if clump > 0.45 && hash3(fx, fy, seed + 3.0) < 0.25 && !used.contains(&(at + 1)) && !used.contains(&(at + nx)) && !used.contains(&(at + nx + 1)) {
                let big = make(
                    (fx + 1.0 + (hash3(fx, fy, seed + 4.0) - 0.5) * 0.2) * g,
                    (fy + 1.0 + (hash3(fx, fy, seed + 5.0) - 0.5) * 0.2) * g,
                    g * (0.45 + 0.2 * hash3(fx, fy, seed + 6.0)),
                    fx,
                    fy,
                    30.0,
                );
                if let Some(big) = big {
                    used.insert(at);
                    used.insert(at + 1);
                    used.insert(at + nx);
                    used.insert(at + nx + 1);
                    out.push(big);
                    continue;
                }
            }
            let small = make(
                (fx + 0.5 + (hash3(fx, fy, seed + 4.0) - 0.5) * 0.4) * g,
                (fy + 0.5 + (hash3(fx, fy, seed + 5.0) - 0.5) * 0.4) * g,
                g * (0.26 + 0.18 * hash3(fx, fy, seed + 6.0)),
                fx,
                fy,
                60.0,
            );
            if let Some(small) = small {
                out.push(small);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- watercolour

fn watercolour_shapes(s: &StrokeShape, outline: &[Pt], t: &ResolvedTip) -> Option<Vec<Shape>> {
    let b = &s.brush;
    let plain = plain_brush(b);
    let ring0 = ring_from(outline, 2);
    if ring0.len() < 4 {
        return None;
    }
    // Where the line crosses itself the edge goes round the whole shape, not through the middle of it.
    let probe = cover(&[&ring0], max(1.5, b.size * 0.2), false);
    let rings: Vec<Vec<V>> = if probe.is_some_and(|p| p.max_wind >= 2.0) { joined(&ring0) } else { vec![ring0] };
    let k = 0.4 + t.amount;
    // A soft halo just past the edge, the body, and a darker line along the edge where the paint gathers.
    let mut halo = s.clone();
    halo.id = format!("{}~w0", s.id);
    halo.brush = BrushSettings { size: b.size * 1.28, ..plain.clone() };
    halo.opacity = s.opacity * 0.14 * k;
    let mut body = s.clone();
    body.id = format!("{}~w1", s.id);
    body.brush = plain;
    body.opacity = s.opacity * 0.5;
    let wob: Vec<Vec<V>> = rings.iter().map(|r| roughen(&resample(r, max(1.2, b.size * 0.12)), b.size * 0.035, b.size * 1.5, 41.0)).collect();
    let rim = PathShape {
        id: format!("{}~w2", s.id),
        origin: None,
        group: None,
        ext: None,
        repeat: None,
        effects: None,
        paths: wob.iter().map(|r| to_path(r)).collect(),
        fill: None,
        stroke: Some(round_stroke(&s.color, max(0.8, b.size * 0.09 * k))),
        opacity: min(1.0, s.opacity * 0.6 * k),
        fill_gradient: None,
        stroke_gradient: None,
        rest: Rest::new(),
    };
    Some(vec![Shape::Stroke(halo), Shape::Stroke(body), Shape::Path(rim)])
}

/// A plain round-ended, round-cornered stroke style.
pub fn round_stroke(color: &str, width: f64) -> PathStroke {
    PathStroke {
        color: color.to_owned(),
        width,
        join: LineJoin::Round,
        cap: LineCap::Round,
        dash: None,
        dash_offset: None,
        arrow_start: None,
        arrow_end: None,
        arrow_size: None,
        widths: None,
        trim: None,
        rest: Rest::new(),
    }
}

// ---------------------------------------------------------------- stamps

fn circle(n: usize) -> Vec<f64> {
    let mut o = Vec::new();
    for i in 0..n {
        o.push(cos((i as f64 / n as f64) * std::f64::consts::PI * 2.0) * 0.5);
        o.push(sin((i as f64 / n as f64) * std::f64::consts::PI * 2.0) * 0.5);
    }
    o
}

fn leaf() -> Vec<f64> {
    let mut o = Vec::new();
    let n = 14;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        o.push(-0.5 + t);
        o.push(-0.27 * pow(sin(std::f64::consts::PI * t), 0.85));
    }
    for i in (1..n).rev() {
        let t = i as f64 / n as f64;
        o.push(-0.5 + t);
        o.push(0.27 * pow(sin(std::f64::consts::PI * t), 0.85));
    }
    o
}

fn star() -> Vec<f64> {
    let mut o = Vec::new();
    for i in 0..10 {
        let a = (i as f64 / 10.0) * std::f64::consts::PI * 2.0;
        let r = if i % 2 == 1 { 0.2 } else { 0.5 };
        o.push(cos(a) * r);
        o.push(sin(a) * r);
    }
    o
}

fn heart() -> Vec<f64> {
    let mut o = Vec::new();
    let n = 30;
    for i in 0..n {
        let t = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
        let x = 16.0 * pow(sin(t), 3.0);
        let y = -(13.0 * cos(t) - 5.0 * cos(2.0 * t) - 2.0 * cos(3.0 * t) - cos(4.0 * t));
        o.push((x / 34.0) * 1.0);
        o.push((y / 34.0) * 1.0 + 0.03);
    }
    o
}

fn dash() -> Vec<f64> {
    let mut o = Vec::new();
    let r = 0.11;
    for i in 0..=6 {
        let a = -std::f64::consts::PI / 2.0 + (i as f64 / 6.0) * std::f64::consts::PI;
        o.push(0.5 - r + cos(a) * r);
        o.push(sin(a) * r);
    }
    for i in 0..=6 {
        let a = std::f64::consts::PI / 2.0 + (i as f64 / 6.0) * std::f64::consts::PI;
        o.push(-0.5 + r + cos(a) * r);
        o.push(sin(a) * r);
    }
    o
}

/// An ellipse as a closed outline, turned by `rot` radians. `top` below 1 squashes the upper half (a pad with a fuller bottom).
fn oval(cx: f64, cy: f64, rx: f64, ry: f64, rot: f64, n: usize, top: f64) -> Vec<f64> {
    let mut o = Vec::new();
    let c = cos(rot);
    let s = sin(rot);
    for i in 0..n {
        let a = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
        let x = rx * cos(a);
        let sy = sin(a);
        let y = ry * sy * (if sy < 0.0 { top } else { 1.0 });
        o.push(cx + x * c - y * s);
        o.push(cy + x * s + y * c);
    }
    o
}

/// A paw print: a main pad and four toes, toes at the top. Five outlines, so it comes back as a list.
fn paw_rings() -> Vec<Vec<f64>> {
    vec![
        oval(0.0, 0.2, 0.27, 0.23, 0.0, 24, 0.8),
        oval(-0.38, -0.03, 0.1, 0.15, -0.35, 14, 1.0),
        oval(-0.14, -0.3, 0.11, 0.155, -0.1, 14, 1.0),
        oval(0.14, -0.3, 0.11, 0.155, 0.1, 14, 1.0),
        oval(0.38, -0.03, 0.1, 0.15, 0.35, 14, 1.0),
    ]
}

/// The outlines of a stamp, 1 unit across and centred on 0, as flat lists of x, y.
pub fn stamp_rings(shape: &str, custom: &[Vec<f64>]) -> Vec<Vec<f64>> {
    if shape == "custom" && !custom.is_empty() {
        return custom.to_vec();
    }
    if shape == "paw" {
        return paw_rings();
    }
    vec![match shape {
        "dot" => circle(16),
        "star" => star(),
        "diamond" => vec![-0.5, 0.0, 0.0, -0.3, 0.5, 0.0, 0.0, 0.3],
        "dash" => dash(),
        "heart" => heart(),
        _ => leaf(),
    }]
}

/// The pressure at a point as a share of the full width (a pen's, or 1 when nothing varied).
fn width_at(p: f64, thinning: f64) -> f64 {
    max(0.15, 2.0 * (0.5 - thinning * (0.5 - p)))
}

/// A place along the line: where, the way the line runs, the pressure, how far along, and the line's whole length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// The way the line runs here, in radians.
    pub ang: f64,
    /// The pressure.
    pub p: f64,
    /// How far along the line.
    pub d: f64,
    /// The whole line's length.
    pub len: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Pp {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) p: f64,
}

/// Where along a line to put stamps: points `step` apart with the way the line runs and the pressure there.
pub fn stamp_sites(points: &[StrokePoint], step: f64, smooth: f64) -> Vec<Site> {
    match smoothed(points, smooth) {
        Err(sites) => sites,
        Ok(line) => line.sites(step),
    }
}

/// `stamp_sites` for a line that may have no more than `max_sites` of them: where `step` would give more, they are spread over the line instead.
pub fn capped_sites(points: &[StrokePoint], step: f64, smooth: f64, max_sites: f64) -> Vec<Site> {
    match smoothed(points, smooth) {
        Err(sites) => sites,
        Ok(line) => {
            if line.count(step) > max_sites {
                line.sites(line.total / (max_sites - 1.0))
            } else {
                line.sites(step)
            }
        }
    }
}

/// A line's points as far as stamps are concerned: smoothed, and how far along each is.
struct Smoothed {
    pts: Vec<Pp>,
    cum: Vec<f64>,
    total: f64,
}

/// The smoothed line, or (as Err) the sites a line too short to cut has: its one point, or none.
fn smoothed(points: &[StrokePoint], smooth: f64) -> Result<Smoothed, Vec<Site>> {
    let mut pts: Vec<Pp> = Vec::new();
    for q in points {
        match pts.last() {
            Some(l) if !(hypot(q.x - l.x, q.y - l.y) > 0.25) => {}
            _ => pts.push(Pp { x: q.x, y: q.y, p: q.p }),
        }
    }
    let lone = |p: &Pp| Site { x: p.x, y: p.y, ang: 0.0, p: p.p, d: 0.0, len: 0.0 };
    if pts.len() < 2 {
        return Err(pts.first().map(|p| vec![lone(p)]).unwrap_or_default());
    }
    let mut pass = 0.0;
    while pass < smooth {
        let mut nxt = pts.clone();
        for i in 1..pts.len() - 1 {
            nxt[i].x = (pts[i - 1].x + 2.0 * pts[i].x + pts[i + 1].x) / 4.0;
            nxt[i].y = (pts[i - 1].y + 2.0 * pts[i].y + pts[i + 1].y) / 4.0;
        }
        pts = nxt;
        pass += 1.0;
    }
    let mut cum: Vec<f64> = vec![0.0];
    for i in 1..pts.len() {
        let last = cum[i - 1];
        cum.push(last + hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y));
    }
    let total = cum[cum.len() - 1];
    if total <= 0.0 {
        return Err(vec![lone(&pts[0])]);
    }
    Ok(Smoothed { pts, cum, total })
}

impl Smoothed {
    /// The distance between stamps for a wanted `step`: never under half a pixel, and wider where it would be more than `MAX_STAMPS` of them.
    fn spacing(&self, step: f64) -> f64 {
        let st = max(0.5, step);
        if self.total / st + 1.0 > MAX_STAMPS { self.total / (MAX_STAMPS - 1.0) } else { st }
    }

    /// How many sites `sites(step)` has.
    fn count(&self, step: f64) -> f64 {
        (self.total / self.spacing(step)).floor() + 1.0
    }

    fn sites(&self, step: f64) -> Vec<Site> {
        let st = self.spacing(step);
        let mut out = Vec::new();
        let n = (self.total / st).floor() + 1.0;
        let look = min(st * 0.75, self.total / 2.0);
        let mut i = 0.0;
        while i < n {
            out.push(site_on(&self.pts, &self.cum, i * st, look, self.total));
            i += 1.0;
        }
        out
    }
}

/// Where the line is `d` along it: the segment it falls in (the first that ends at or past `d`, never the first or last point's own), and the point
/// on it.
fn point_at(pts: &[Pp], cum: &[f64], d: f64) -> Pp {
    let k = cum.partition_point(|c| *c < d).clamp(1, cum.len() - 1);
    let sg = cum[k] - cum[k - 1];
    let seg = if truthy(Some(sg)) { sg } else { 1.0 };
    let t = min(1.0, max(0.0, (d - cum[k - 1]) / seg));
    Pp { x: pts[k - 1].x + (pts[k].x - pts[k - 1].x) * t, y: pts[k - 1].y + (pts[k].y - pts[k - 1].y) * t, p: pts[k - 1].p + (pts[k].p - pts[k - 1].p) * t }
}

/// The site `d` along a smoothed line `pts` (`cum` the lengths up to each point, `total` the whole line's), the way it runs looked at `look` either side.
pub(crate) fn site_on(pts: &[Pp], cum: &[f64], d: f64, look: f64, total: f64) -> Site {
    let a = point_at(pts, cum, max(0.0, d - look));
    let b = point_at(pts, cum, min(total, d + look));
    let c = point_at(pts, cum, d);
    Site { x: c.x, y: c.y, ang: atan2(b.y - a.y, b.x - a.x), p: c.p, d, len: total }
}

/// The outlines of one stamp: each a ring of points.
pub type Rings = Vec<Vec<V>>;

/// What stamping one line needs besides where the stamps go.
pub(crate) struct StampSpec<'a> {
    pub s: &'a StrokeShape,
    pub t: &'a ResolvedTip,
    pub rings: Vec<Vec<f64>>,
    /// Nothing about the pressure varied, so every stamp is full size.
    pub flat: bool,
}

impl<'a> StampSpec<'a> {
    pub fn new(s: &'a StrokeShape, t: &'a ResolvedTip, flat: bool) -> Self {
        StampSpec { s, t, rings: stamp_rings(t.shape.as_str(), &t.custom), flat }
    }

    /// Stamp number `i` at `q`, or None when it comes out too small to draw.
    pub fn stamp(&self, i: usize, q: &Site) -> Option<FillShape> {
        let rings = self.rings_at(i, q)?;
        let paths = rings.into_iter().map(|r| sub_path(r.into_iter().map(|p| path_point(p[0], p[1])).collect(), true)).collect();
        Some(fill_shape(format!("{}~s{}", self.s.id, i), paths, &self.s.color, self.s.opacity))
    }

    /// The outlines of stamp number `i` at `q` (each a ring of points, rounded to hundredths), or None when it comes out too small to draw.
    pub fn rings_at(&self, i: usize, q: &Site) -> Option<Rings> {
        let (t, b) = (self.t, &self.s.brush);
        let fi = i as f64;
        let seed = t.seed;
        let angle = t.angle.as_str();
        let upright_shape = matches!(t.shape.as_str(), "heart" | "paw" | "custom");
        let mut k = if self.flat || t.fixed_size { 1.0 } else { width_at(q.p, b.thinning) };
        k *= 1.0 - t.jitter * 0.7 * hash3(seed, fi, 1.0);
        if b.taper_start > 0.0 {
            k *= 0.12 + 0.88 * min(1.0, (q.d + b.size * 0.25) / b.taper_start);
        }
        if b.taper_end > 0.0 {
            k *= 0.12 + 0.88 * min(1.0, (q.len - q.d + b.size * 0.25) / b.taper_end);
        }
        let dd = b.size * k;
        if dd < 0.3 {
            return None;
        }
        let mut ang = if angle == "follow" {
            q.ang + (hash3(seed, fi, 2.0) - 0.5) * t.jitter * 0.8
        } else if angle == "random" {
            hash3(seed, fi, 2.0) * std::f64::consts::PI * 2.0
        } else {
            (hash3(seed, fi, 2.0) - 0.5) * t.jitter * 0.5
        };
        // Shapes drawn upright (a heart, a paw, anything you made) have their top at the front when they follow the line.
        if upright_shape && angle == "follow" {
            ang += std::f64::consts::PI / 2.0;
        }
        if t.turn > 0.0 {
            ang += (hash3(seed, fi, 4.0) - 0.5) * 2.0 * std::f64::consts::PI * t.turn;
        }
        let off = (hash3(seed, fi, 3.0) - 0.5) * 2.0 * t.scatter * b.size;
        // The gap between stamps varies by sliding each one along the line.
        let slide = if t.gap_vary > 0.0 { (hash3(seed, fi, 5.0) - 0.5) * t.gap_vary * t.spacing * b.size * 0.9 } else { 0.0 };
        let ox = q.x - sin(q.ang) * off + cos(q.ang) * slide;
        let oy = q.y + cos(q.ang) * off + sin(q.ang) * slide;
        let co = cos(ang) * dd;
        let si = sin(ang) * dd;
        let rings: Rings = self
            .rings
            .iter()
            .map(|r| {
                let mut points = Vec::with_capacity(r.len() / 2);
                let mut m = 0;
                while m < r.len() {
                    points.push([r2(ox + r[m] * co - r[m + 1] * si), r2(oy + r[m] * si + r[m + 1] * co)]);
                    m += 2;
                }
                points
            })
            .collect();
        Some(rings)
    }
}

/// True when nothing about the pressure of these points varied (and no real pen made them), so the stamps are all one size.
pub(crate) fn flat_pressure(s: &StrokeShape, mut ps: impl Iterator<Item = f64>) -> bool {
    s.real_pressure != Some(true) && ps.all(|p| p == 0.5)
}

/// How many stamps a line needs before they are worked out on several cores (fewer cost less than handing them out).
pub const PARALLEL_AT: usize = 256;

/// Every stamp of a line, in order, before see-through ones are joined.
pub fn stamp_list(s: &StrokeShape, t: &ResolvedTip) -> Vec<FillShape> {
    let b = &s.brush;
    let pts = stroke_point_list(&s.points);
    if pts.is_empty() {
        return Vec::new();
    }
    let spec = StampSpec::new(s, t, flat_pressure(s, pts.iter().map(|p| p.p)));
    let sites = stamp_sites(&pts, t.spacing * b.size, round(b.streamline * 3.0));
    // Each stamp is worked out on its own, so a long line shares them out over the cores (the order is kept).
    if sites.len() >= PARALLEL_AT {
        use rayon::prelude::*;
        return sites.par_iter().enumerate().filter_map(|(i, q)| spec.stamp(i, q)).collect();
    }
    sites.iter().enumerate().filter_map(|(i, q)| spec.stamp(i, q)).collect()
}

fn stamp_shapes(s: &StrokeShape, t: &ResolvedTip) -> Option<Vec<Shape>> {
    let out = stamp_list(s, t);
    if out.is_empty() {
        return None;
    }
    let single = stamp_rings(t.shape.as_str(), &t.custom).len() == 1;
    // See-through stamps would show darker where they overlap, which no single brush mark does: join them.
    if s.opacity < 1.0 && single && out.len() > 1 {
        return Some(joined_stamps(s, out));
    }
    Some(out.into_iter().map(Shape::Fill).collect())
}

fn joined_stamps(s: &StrokeShape, stamps: Vec<FillShape>) -> Vec<Shape> {
    let polys: Vec<clip::MultiPolygon> = stamps
        .iter()
        .map(|f| {
            let pts = sp_points(&f.paths[0]);
            let mut ring: Vec<Pair> = pts.iter().map(|p| [p.x, p.y]).collect();
            ring.push([pts[0].x, pts[0].y]);
            clip::multi(vec![ring])
        })
        .collect();
    let keep = |stamps: Vec<FillShape>| stamps.into_iter().map(Shape::Fill).collect::<Vec<_>>();
    let Ok(geom) = clip::union(&polys[0], &polys[1..]) else { return keep(stamps) };
    let mut paths: Vec<SubPath> = Vec::new();
    for poly in &geom {
        for ring in poly {
            if ring.len() > 3 {
                paths.push(sub_path(ring[..ring.len() - 1].iter().map(|p| path_point(r2(p[0]), r2(p[1]))).collect(), true));
            }
        }
    }
    if paths.is_empty() { keep(stamps) } else { vec![Shape::Fill(fill_shape(format!("{}~s", s.id), paths, &s.color, s.opacity))] }
}

// ---------------------------------------------------------------- the front door

/// True when this line has a tip that turns it into other shapes.
pub fn has_tip(s: &StrokeShape) -> bool {
    s.brush.tip.is_some()
}

/// The plain shapes a tipped line is made of, or `None` when it has no tip (or too little to draw): draw it the usual
/// way then. `outline_of` gives the outline of the line for a brush.
pub fn tip_shapes(s: &StrokeShape, outline_of: OutlineFn) -> Option<Vec<Shape>> {
    let tip = s.brush.tip.as_ref()?;
    let t = resolve_tip(tip);
    match t.kind.as_str() {
        "stamp" => return stamp_shapes(s, &t),
        "nib" => return nib_shapes(s, &t),
        "along" => return along_shapes(s, &t),
        "edged" => return edged_shapes(s, &t),
        "bristle" => return bristle_shapes(s, &t),
        _ => {}
    }
    let o = outline_of(s, &s.brush);
    if o.len() < 3 {
        return None;
    }
    if t.kind.as_str() == "watercolour" { watercolour_shapes(s, &o, &t) } else { grain_shape(s, &o, t.kind.as_str() == "chalk", &t) }
}
