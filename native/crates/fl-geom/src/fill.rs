//! The paint bucket's core: pure, no DOM (`src/geometry/fill.ts`).
//!
//! 1. Rasterise every wall (stroke outlines, path edges, the edges of fills not under the click) into a binary mask, at a
//!    scale that keeps it to about 4 million pixels.
//! 2. Close gaps: dilate the walls by half the gap, flood fill from the click on that fatter mask, grow the filled area
//!    back by the same amount (plus a hair), and let it tuck a pixel under the lines so there are no slivers. A channel
//!    narrower than the gap is shut on the fat mask, so it is filled on down its length separately.
//! 3. If the area touches the stage edge it leaked. If the click landed on a wall, say so.
//! 4. Trace the area's outer edge and holes (marching squares), simplify (RDP) and fit cubic beziers (Schneider), so the
//!    result is a smooth, lossless outline in document coordinates.
//!
//! The brush outline that makes a stroke a wall comes in as a function (see [`crate::barrier::OutlineFn`]).

use crate::barrier::{BarrierOptions, OutlineFn, shapes_to_barrier};
use crate::bezier::{DEFAULT_LOOP, LoopOptions, V, fit_closed_loop, vec2};
use crate::flood::{FloodResult, flood_spans};
use crate::hit::flatten_sub_path;
use crate::js::{max, min};
use crate::morph::{dilate, disc_table, stamp_spans};
use crate::raster::{FillRule, fill_rings, ring_area2};
use crate::trace::{MaskBox, trace_mask};
use fl_format::types::{PathPoint, Points, Rest, Shape, SubPath};
use std::borrow::Cow;
use std::collections::HashSet;
use std::time::Instant;

/// A box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Across.
    pub width: f64,
    /// Down.
    pub height: f64,
}

/// What to change in the outline fit's settings (the ones left `None` keep the bucket's own).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LoopOverride {
    /// RDP tolerance.
    pub simplify: Option<f64>,
    /// Largest stray from the traced loop.
    pub tolerance: Option<f64>,
    /// Corner angle in degrees.
    pub corner_angle: Option<f64>,
    /// Fit to every traced point.
    pub dense: Option<bool>,
    /// How often a long edge is checked.
    pub span: Option<f64>,
}

/// What [`fill_region`] is asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillRegionOptions {
    /// Width of the biggest gap to close, in document pixels (0 or `None` = close none).
    pub gap: Option<f64>,
    /// The area that counts as "the edge": the stage. A fill that reaches it has leaked.
    pub bounds: Rect,
    /// Mask size budget (default 4 million pixels).
    pub max_pixels: Option<f64>,
    /// Treat every existing fill's edge as a wall.
    pub include_fills: bool,
    /// Outline fitting settings, in mask pixels.
    pub fit: LoopOverride,
}

/// How the work went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillStats {
    /// Mask pixels per document pixel.
    pub scale: f64,
    /// Mask width.
    pub width: usize,
    /// Mask height.
    pub height: usize,
    /// The gap radius actually used in mask pixels (it shrinks if the click is boxed into a tiny pocket).
    pub radius: f64,
    /// The gap radius the setting asked for, in mask pixels.
    pub wanted: f64,
    /// Milliseconds it took.
    pub ms: f64,
}

/// What the bucket found.
#[derive(Debug, Clone, PartialEq)]
pub enum FillResult {
    /// An area: `paths` are ready for a fill shape (even-odd, outer edges and holes).
    Ok {
        /// Outer edges and holes.
        paths: Vec<SubPath>,
        /// Its size in document pixels squared.
        area: f64,
        /// Its bounding box.
        bbox: Rect,
        /// How it went.
        stats: FillStats,
    },
    /// It reached the edge of the stage.
    Leak {
        /// How it went.
        stats: FillStats,
    },
    /// Leaked, but only after the gap closing was cut down because the click had no room for all of it.
    Cramped {
        /// How it went.
        stats: FillStats,
    },
    /// The click landed on a wall.
    OnLine {
        /// How it went.
        stats: FillStats,
    },
    /// The click was off the stage.
    Outside {
        /// How it went.
        stats: FillStats,
    },
}

impl FillResult {
    /// How it went.
    pub fn stats(&self) -> &FillStats {
        match self {
            FillResult::Ok { stats, .. } | FillResult::Leak { stats } | FillResult::Cramped { stats } | FillResult::OnLine { stats } | FillResult::Outside { stats } => stats,
        }
    }
    /// The name `fillRegion` gives the kind.
    pub fn kind(&self) -> &'static str {
        match self {
            FillResult::Ok { .. } => "ok",
            FillResult::Leak { .. } => "leak",
            FillResult::Cramped { .. } => "cramped",
            FillResult::OnLine { .. } => "on-line",
            FillResult::Outside { .. } => "outside",
        }
    }
}

/// How far past the closed gap the area is grown, and how far it tucks under a wall, in mask pixels.
const GROW_EXTRA: f64 = 1.0;
const TUCK: i64 = 1;
/// The outline fit is checked at least this often along a long edge, in mask pixels.
const FIT_SPAN: f64 = 8.0;

/// The mask scale for a stage size under a pixel budget.
pub fn mask_scale(width: f64, height: f64, max_pixels: f64) -> f64 {
    min(1.0, (max_pixels / max(1.0, width * height)).sqrt())
}

/// The default mask size budget.
pub const DEFAULT_MAX_PIXELS: f64 = 4_000_000.0;

/// A walls mask and its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Walls {
    /// 1 where there is a wall.
    pub mask: Vec<u8>,
    /// Width.
    pub w: usize,
    /// Height.
    pub h: usize,
}

/// Rasterises walls into a fresh mask.
pub fn rasterise_barrier(shapes: &[Shape], bounds: Rect, scale: f64, include_fills: bool, click: Option<(f64, f64)>, outline: OutlineFn) -> Walls {
    let w = max(1.0, (bounds.width * scale).ceil()) as usize;
    let h = max(1.0, (bounds.height * scale).ceil()) as usize;
    let mut mask = vec![0u8; w * h];
    // A wall under a pixel and a half wide can drop out of a mask, so thin edges are given that much.
    // Below full size, brush lines too thin for the mask are given that much as well (see `floor_strokes`).
    let opts = BarrierOptions { thin_width: 1.5 / scale, include_fills, fills_around: click, floor_strokes: scale < 1.0 };
    for part in shapes_to_barrier(shapes, &opts, outline) {
        let rings: Vec<Vec<f64>> = part
            .rings
            .iter()
            .map(|ring| {
                let mut out = vec![0.0; ring.len()];
                for i in (0..ring.len()).step_by(2) {
                    out[i] = (ring[i] - bounds.x) * scale;
                    out[i + 1] = (ring[i + 1] - bounds.y) * scale;
                }
                out
            })
            .collect();
        fill_rings(&mut mask, w, h, &rings, part.rule, 1);
    }
    Walls { mask, w, h }
}

/// From a click inside the fattened walls, the nearest open pixel reachable without crossing a wall.
fn find_seed(walls: &[u8], fat: &[u8], w: usize, h: usize, cx: i64, cy: i64, r: f64) -> Option<usize> {
    let rr = r.ceil() as i64 + 3;
    let s = 2 * rr + 1;
    let mut seen = vec![0u8; (s * s) as usize];
    let idx = |x: i64, y: i64| ((y - cy + rr) * s + (x - cx + rr)) as usize;
    let mut q: Vec<(i64, i64)> = Vec::with_capacity(64);
    q.push((cx, cy));
    seen[idx(cx, cy)] = 1;
    let mut head = 0;
    while head < q.len() {
        let (x, y) = q[head];
        head += 1;
        if fat[y as usize * w + x as usize] == 0 {
            return Some(y as usize * w + x as usize);
        }
        for d in 0..4 {
            let nx = x + if d == 0 { 1 } else if d == 1 { -1 } else { 0 };
            let ny = y + if d == 2 { 1 } else if d == 3 { -1 } else { 0 };
            if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                continue;
            }
            if (nx - cx).abs() > rr || (ny - cy).abs() > rr {
                continue;
            }
            if walls[ny as usize * w + nx as usize] != 0 {
                continue;
            }
            let k = idx(nx, ny);
            if seen[k] != 0 {
                continue;
            }
            seen[k] = 1;
            q.push((nx, ny));
        }
    }
    None
}

/// The flood result with more pixels added, merged into runs. The pixels must be open and touch the filled area.
fn with_pixels(mut region: FloodResult, extra: &[usize], w: usize) -> FloodResult {
    let mut sorted: Vec<usize> = extra.to_vec();
    sorted.sort_unstable();
    let mut runs: Vec<i32> = Vec::new();
    let mut k = 0;
    while k < sorted.len() {
        let i = sorted[k];
        let y = i / w;
        let mut j = k;
        while j + 1 < sorted.len() && sorted[j + 1] == sorted[j] + 1 && sorted[j + 1] / w == y {
            j += 1;
        }
        runs.push(y as i32);
        runs.push((i - y * w) as i32);
        runs.push((sorted[j] - y * w) as i32);
        k = j + 1;
    }
    region.spans.truncate(region.span_count * 3);
    region.spans.extend_from_slice(&runs);
    for &i in &sorted {
        region.mark[i] = 1;
    }
    region.span_count += runs.len() / 3;
    region.count += sorted.len();
    region
}

/// Pixels the grow-back could not reach: the rest of a channel that is narrower than the gap closing.
///
/// The fattened walls close such a channel completely, so the first flood stops at its mouth and the grow only reaches
/// `gr` into it. A channel pixel is one that is open (not a real wall), not filled yet, and has no open pixel of the
/// fattened mask within `gr`: it is deeper in than any wide ground could be, so it is a dead-end channel or the middle of
/// a long slit, never the edge of a room. Walks out from the filled area through those pixels only. The shapes a gap
/// leaks through (a short break in a line) are shorter than 2 * gr, so they have none, and the ground outside a closed
/// shape is never entered. Returns the pixel indexes to add.
fn channel_pixels(region: &FloodResult, walls: &[u8], fat: &[u8], w: usize, h: usize, gr: f64) -> Vec<usize> {
    let hw = disc_table(gr);
    let m = hw.len() as i64 - 1;
    let (wi, hi) = (w as i64, h as i64);
    let mut added: HashSet<usize> = HashSet::new();
    let mut queue: Vec<usize> = Vec::new();
    let e_at = |k: i64| hw[k.unsigned_abs() as usize] as i64;
    // Open ground within gr of (x, y), counting what is off the stage as open.
    let near = |x: i64, y: i64| -> bool {
        if x < m || y < m || x + m >= wi || y + m >= hi {
            return true;
        }
        for dy in -m..=m {
            let e = e_at(dy);
            let row = (y + dy) * wi + x;
            if fat[(row - e) as usize..(row + e + 1) as usize].contains(&0) {
                return true;
            }
        }
        false
    };
    // Stepping one pixel from a pixel that has no open ground within gr, only the new edge of the disc needs a look.
    let edge_open = |x: i64, y: i64, dx: i64, dy: i64| -> bool {
        for k in -m..=m {
            let e = e_at(k);
            let at = if dx != 0 { (y + k) * wi + x + dx * e } else { (y + dy * e) * wi + x + k };
            if fat[at as usize] == 0 {
                return true;
            }
        }
        false
    };
    // `dx, dy` is the step from a pixel already known to be a channel pixel, or 0, 0 for a first look.
    let try_add = |x: i64, y: i64, dx: i64, dy: i64, added: &mut HashSet<usize>, queue: &mut Vec<usize>| {
        if x < 0 || y < 0 || x >= wi || y >= hi {
            return;
        }
        let i = (y * wi + x) as usize;
        if walls[i] != 0 || region.mark[i] != 0 || added.contains(&i) {
            return;
        }
        if dx == 0 && dy == 0 {
            if near(x, y) {
                return;
            }
        } else if x < m || y < m || x + m >= wi || y + m >= hi || edge_open(x, y, dx, dy) {
            return;
        }
        added.insert(i);
        queue.push(i);
    };
    // Every unfilled open pixel next to the filled area sits beside the end of a run.
    for k in 0..region.span_count {
        let y = region.spans[3 * k] as i64;
        try_add(region.spans[3 * k + 1] as i64 - 1, y, 0, 0, &mut added, &mut queue);
        try_add(region.spans[3 * k + 2] as i64 + 1, y, 0, 0, &mut added, &mut queue);
    }
    let mut head = 0;
    while head < queue.len() {
        let i = queue[head];
        head += 1;
        let x = (i % w) as i64;
        let y = (i / w) as i64;
        try_add(x + 1, y, 1, 0, &mut added, &mut queue);
        try_add(x - 1, y, -1, 0, &mut added, &mut queue);
        try_add(x, y + 1, 0, 1, &mut added, &mut queue);
        try_add(x, y - 1, 0, -1, &mut added, &mut queue);
    }
    queue
}

/// Finds the area enclosed around `click` and returns it as smooth vector paths. `Ok` carries `paths` ready to drop
/// into a fill shape (even-odd, outer edges and holes). `outline` gives a stroke's brush outline.
pub fn fill_region(shapes: &[Shape], click: V, opts: &FillRegionOptions, outline: OutlineFn) -> FillResult {
    let t0 = Instant::now();
    let bounds = opts.bounds;
    let scale = mask_scale(bounds.width, bounds.height, opts.max_pixels.unwrap_or(DEFAULT_MAX_PIXELS));
    let w = max(1.0, (bounds.width * scale).ceil()) as usize;
    let h = max(1.0, (bounds.height * scale).ceil()) as usize;
    let mut stats = FillStats { scale, width: w, height: h, radius: 0.0, wanted: 0.0, ms: 0.0 };
    macro_rules! done {
        ($variant:ident) => {{
            stats.ms = t0.elapsed().as_secs_f64() * 1000.0;
            return FillResult::$variant { stats };
        }};
    }
    let fcx = ((click.x - bounds.x) * scale).floor();
    let fcy = ((click.y - bounds.y) * scale).floor();
    if !(fcx >= 0.0 && fcy >= 0.0 && fcx < w as f64 && fcy < h as f64) {
        done!(Outside);
    }
    let (cx, cy) = (fcx as usize, fcy as usize);

    let walls = rasterise_barrier(shapes, bounds, scale, opts.include_fills, Some((click.x, click.y)), outline).mask;
    if walls[cy * w + cx] != 0 {
        done!(OnLine);
    }

    // Gap closing. The walls are fattened by the gap radius and flooded from the click. If the click is inside the
    // fattened lines and there is no open ground near it (a narrow handle, a tight pocket), the radius has to come
    // down. It comes down as little as it can, not by halves, so the gaps stay closed as far as the room allows.
    let wanted = max(0.0, opts.gap.unwrap_or(0.0) * 0.5 * scale);
    stats.wanted = if wanted >= 1.0 { wanted } else { 0.0 };
    let seed_at = |rad: f64| -> (Cow<[u8]>, Option<usize>) {
        let f: Cow<[u8]> = if rad >= 1.0 { Cow::Owned(dilate(&walls, w, h, rad)) } else { Cow::Borrowed(&walls) };
        if f[cy * w + cx] == 0 {
            let s = cy * w + cx;
            return (f, Some(s));
        }
        let s = find_seed(&walls, &f, w, h, cx as i64, cy as i64, rad);
        (f, s)
    };
    let mut r = wanted;
    let mut found = seed_at(r);
    if found.1.is_none() {
        // Biggest whole radius under the wanted one that leaves room to start. A radius of 0 always does.
        let mut lo: i64 = 0;
        let mut hi: i64 = wanted.ceil() as i64 - 1;
        let mut best: Option<(Cow<[u8]>, Option<usize>)> = None;
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let t = seed_at(mid as f64);
            if t.1.is_some() {
                lo = mid;
                best = Some(t);
            } else {
                hi = mid - 1;
            }
        }
        r = lo as f64;
        found = match best {
            Some(b) if lo >= 1 => b,
            _ => seed_at(r),
        };
    }
    let (fat, seed) = found;
    let seed = seed.expect("a radius of 0 always has a seed");
    stats.radius = if r >= 1.0 { r } else { 0.0 };
    let sx = (seed % w) as i64;
    let sy = (seed / w) as i64;

    let first = flood_spans(&fat, w, h, sx, sy);
    if first.touches_edge {
        if r < wanted - 0.5 {
            done!(Cramped);
        }
        done!(Leak);
    }

    let mut region = first.clone();
    if r >= 1.0 {
        // Grow back out to the walls, but only through open pixels reachable from the seed.
        let mut grown = first.mark.clone();
        let gr = r + GROW_EXTRA;
        stamp_spans(&mut grown, w, h, &first.spans, first.span_count, gr);
        let mut ymin = h as i64;
        let mut ymax = 0i64;
        for i in 0..first.span_count {
            let y = first.spans[3 * i] as i64;
            if y < ymin {
                ymin = y;
            }
            if y > ymax {
                ymax = y;
            }
        }
        let lo = max(0.0, (ymin as f64 - gr).floor() - 1.0) as usize;
        let hi = min(h as f64 - 1.0, (ymax as f64 + gr).ceil() + 1.0) as usize;
        let mut blocked = vec![1u8; w * h];
        for i in lo * w..(hi + 1) * w {
            blocked[i] = if grown[i] != 0 && walls[i] == 0 { 0 } else { 1 };
        }
        region = flood_spans(&blocked, w, h, sx, sy);
        // A channel narrower than the gap is shut on the fat mask, so the colour only gets as far as the grow reaches.
        // Carry it on down the channel, through pixels that are far from any open ground (see `channel_pixels`).
        let extra = channel_pixels(&region, &walls, &fat, w, h, gr);
        if !extra.is_empty() {
            region = with_pixels(region, &extra, w);
        }
    }

    // Tuck a pixel under the walls, so no hairline of background shows between the paint and the line.
    let mut x0 = w as i64;
    let mut x1 = -1i64;
    let mut y0 = h as i64;
    let mut y1 = -1i64;
    let hw = disc_table(TUCK as f64);
    for i in 0..region.span_count {
        let y = region.spans[3 * i] as i64;
        let a = region.spans[3 * i + 1] as i64;
        let b = region.spans[3 * i + 2] as i64;
        if a < x0 {
            x0 = a;
        }
        if b > x1 {
            x1 = b;
        }
        if y < y0 {
            y0 = y;
        }
        if y > y1 {
            y1 = y;
        }
        for dy in -TUCK..=TUCK {
            let yy = y + dy;
            if yy < 0 || yy >= h as i64 {
                continue;
            }
            let e = hw[dy.unsigned_abs() as usize] as i64;
            let xa = max(0.0, (a - e) as f64) as i64;
            let xb = min(w as f64 - 1.0, (b + e) as f64) as i64;
            for k in (yy as usize * w + xa as usize)..=(yy as usize * w + xb as usize) {
                if walls[k] != 0 {
                    region.mark[k] = 1;
                }
            }
        }
    }
    x0 = max(0.0, (x0 - TUCK - 1) as f64) as i64;
    x1 = min(w as f64 - 1.0, (x1 + TUCK + 1) as f64) as i64;
    y0 = max(0.0, (y0 - TUCK - 1) as f64) as i64;
    y1 = min(h as f64 - 1.0, (y1 + TUCK + 1) as f64) as i64;

    let loops = trace_mask(&region.mark, w, h, MaskBox { x0, y0, x1, y1 }, None);
    let fit = LoopOptions {
        simplify: opts.fit.simplify.unwrap_or(DEFAULT_LOOP.simplify),
        tolerance: opts.fit.tolerance.unwrap_or(DEFAULT_LOOP.tolerance),
        corner_angle: opts.fit.corner_angle.unwrap_or(DEFAULT_LOOP.corner_angle),
        dense: opts.fit.dense.unwrap_or(DEFAULT_LOOP.dense),
        span: Some(opts.fit.span.unwrap_or(FIT_SPAN)),
    };
    let mut paths: Vec<SubPath> = Vec::new();
    for lp in &loops {
        let a2 = ring_area2(lp);
        // Specks are noise, not shapes (a hole of a couple of pixels, or a stray corner).
        if a2.abs() < 6.0 {
            continue;
        }
        let pts: Vec<V> = lp.chunks_exact(2).map(|c| V { x: c[0], y: c[1] }).collect();
        let Some(sp) = fit_closed_loop(&pts, &fit) else { continue };
        paths.push(to_doc(&sp, bounds, scale));
    }
    if paths.is_empty() {
        done!(Leak);
    }
    let bbox = Rect { x: bounds.x + x0 as f64 / scale, y: bounds.y + y0 as f64 / scale, width: (x1 - x0 + 1) as f64 / scale, height: (y1 - y0 + 1) as f64 / scale };
    stats.ms = t0.elapsed().as_secs_f64() * 1000.0;
    FillResult::Ok { paths, area: region.count as f64 / (scale * scale), bbox, stats }
}

fn to_doc(sp: &SubPath, bounds: Rect, scale: f64) -> SubPath {
    let f = |x: f64, y: f64| vec2(bounds.x + x / scale, bounds.y + y / scale);
    let pts: &[PathPoint] = match &sp.points {
        Points::Objects(p) => p,
        Points::Packed(_) => &[],
    };
    let points = pts
        .iter()
        .map(|p| {
            let q = f(p.x, p.y);
            let mut out = PathPoint { x: q.x, y: q.y, c1: None, c2: None, rest: Rest::new() };
            if let (Some(c1), Some(c2)) = (&p.c1, &p.c2) {
                out.c1 = Some(f(c1.x, c1.y));
                out.c2 = Some(f(c2.x, c2.y));
            }
            out
        })
        .collect();
    SubPath { points: Points::Objects(points), closed: sp.closed, rest: Rest::new() }
}

/// How much two sets of subpaths (even-odd) cover the same ground: intersection over union, 0 to 1. The tool uses it to
/// tell "this fill is the area I just clicked" (recolour it) from "a line has since split it" (paint a new one).
pub fn paths_overlap(a: &[SubPath], b: &[SubPath], bounds: Rect, max_pixels: Option<f64>) -> f64 {
    let ra: Vec<Vec<f64>> = a.iter().map(flatten_sub_path).filter(|r| r.len() >= 6).collect();
    let rb: Vec<Vec<f64>> = b.iter().map(flatten_sub_path).filter(|r| r.len() >= 6).collect();
    if ra.is_empty() || rb.is_empty() {
        return 0.0;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for r in ra.iter().chain(rb.iter()) {
        for c in r.chunks_exact(2) {
            x0 = min(x0, c[0]);
            x1 = max(x1, c[0]);
            y0 = min(y0, c[1]);
            y1 = max(y1, c[1]);
        }
    }
    x0 = max(x0, bounds.x);
    y0 = max(y0, bounds.y);
    x1 = min(x1, bounds.x + bounds.width);
    y1 = min(y1, bounds.y + bounds.height);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let scale = mask_scale(x1 - x0, y1 - y0, max_pixels.unwrap_or(1_000_000.0));
    let w = max(1.0, ((x1 - x0) * scale).ceil()) as usize;
    let h = max(1.0, ((y1 - y0) * scale).ceil()) as usize;
    let draw = |rings: &[Vec<f64>]| -> Vec<u8> {
        let mut m = vec![0u8; w * h];
        let t: Vec<Vec<f64>> = rings
            .iter()
            .map(|r| {
                let mut o = vec![0.0; r.len()];
                for i in (0..r.len()).step_by(2) {
                    o[i] = (r[i] - x0) * scale;
                    o[i + 1] = (r[i + 1] - y0) * scale;
                }
                o
            })
            .collect();
        fill_rings(&mut m, w, h, &t, FillRule::EvenOdd, 1);
        m
    };
    let ma = draw(&ra);
    let mb = draw(&rb);
    let mut both = 0usize;
    let mut either = 0usize;
    for i in 0..ma.len() {
        if ma[i] != 0 && mb[i] != 0 {
            both += 1;
        }
        if ma[i] != 0 || mb[i] != 0 {
            either += 1;
        }
    }
    if either != 0 { both as f64 / either as f64 } else { 0.0 }
}
