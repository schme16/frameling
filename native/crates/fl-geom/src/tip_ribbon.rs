//! The brush tips you build yourself, as plain shapes: a pen nib swept along the line, your own drawing stretched or
//! repeated along it (and the edged version with separate ends and corners), and a bunch of bristles. A port of
//! `src/geometry/tipRibbon.ts`. They come out as ordinary fills and lines, so every vector format carries them as they are.

use crate::bezier::{V as BV, path_point, rdp, sub_path};
use crate::clip::{self, Pair};
use crate::color::{mix, parse_hex};
use crate::js::{hypot, max, min, round};
use crate::jsmath::{atan2, cos, sign, sin};
use crate::outline::stroke_point_list;
use crate::tip::ResolvedTip;
use crate::tip_shapes::{Site, capped_sites, closed_path, fill_shape, hash3, r2, round_stroke, stamp_sites, vnoise};
use fl_format::types::{PathPoint, PathShape, Rest, Shape, StrokeShape, SubPath};

type V = [f64; 2];

fn rad(deg: f64) -> f64 {
    (deg * std::f64::consts::PI) / 180.0
}

/// Most nib positions along one line; a longer line has them further apart.
pub const MAX_NIB_SITES: usize = 260;
/// Most tiles of a repeated or edged brush on one line.
pub const MAX_TILES: f64 = 400.0;
const MAX_TILE_EDGE: f64 = 40.0;

/// The pressure at a point as a share of the full width.
fn width_at(p: f64, thinning: f64) -> f64 {
    max(0.15, 2.0 * (0.5 - thinning * (0.5 - p)))
}

/// Whether nothing about the pressure varied (and no real pen made the line), so every site is full width. Worked out once for a line, not
/// for each of its sites.
fn flat_line(s: &StrokeShape) -> bool {
    s.real_pressure != Some(true) && match &s.points {
        fl_format::types::Points::Objects(v) => v.iter().all(|p| p.p == 0.5),
        fl_format::types::Points::Packed(v) => v.chunks_exact(3).all(|c| c[2] == 0.5),
    }
}

/// How wide the brush is at a point: pressure (when the pen gave any) and the pointy ends. 1 = full size. `flat` is `flat_line` of the line (or
/// true to ignore the pressure).
pub(crate) fn width_factor(s: &StrokeShape, q: &Site, flat: bool) -> f64 {
    let b = &s.brush;
    let mut k = if flat { 1.0 } else { width_at(q.p, b.thinning) };
    if b.taper_start > 0.0 {
        k *= 0.12 + 0.88 * min(1.0, (q.d + b.size * 0.25) / b.taper_start);
    }
    if b.taper_end > 0.0 {
        k *= 0.12 + 0.88 * min(1.0, (q.len - q.d + b.size * 0.25) / b.taper_end);
    }
    k
}

/// The sites along the line, no more than `max` of them.
fn sites_for(s: &StrokeShape, step: f64, max_sites: f64) -> Vec<Site> {
    let smooth = round(s.brush.streamline * 3.0);
    let pts = stroke_point_list(&s.points);
    capped_sites(&pts, step, smooth, max_sites)
}

// ---------------------------------------------------------------- the pen nib

fn cmp_js(c: f64) -> std::cmp::Ordering {
    if c < 0.0 { std::cmp::Ordering::Less } else if c > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
}

fn hull(pts: &[V]) -> Vec<V> {
    let mut p = pts.to_vec();
    // `a[0] - b[0] || a[1] - b[1]`: a zero or NaN first difference falls through to the second.
    p.sort_by(|a, b| {
        let d = a[0] - b[0];
        cmp_js(if d != 0.0 && !d.is_nan() { d } else { a[1] - b[1] })
    });
    let cross = |o: V, a: V, b: V| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lo: Vec<V> = Vec::new();
    for &q in &p {
        while lo.len() >= 2 && cross(lo[lo.len() - 2], lo[lo.len() - 1], q) <= 0.0 {
            lo.pop();
        }
        lo.push(q);
    }
    let mut up: Vec<V> = Vec::new();
    for &q in p.iter().rev() {
        while up.len() >= 2 && cross(up[up.len() - 2], up[up.len() - 1], q) <= 0.0 {
            up.pop();
        }
        up.push(q);
    }
    lo.pop();
    up.pop();
    lo.extend(up);
    lo
}

/// An oval at a point: `a` across its long way, `b` its short way, turned by `ang`.
fn oval(x: f64, y: f64, a: f64, b: f64, ang: f64, n: usize) -> Vec<V> {
    let c = cos(ang);
    let s = sin(ang);
    (0..n)
        .map(|i| {
            let t = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
            let ex = cos(t) * a;
            let ey = sin(t) * b;
            [x + ex * c - ey * s, y + ex * s + ey * c]
        })
        .collect()
}

/// A rectangle at a point: `a` the half of its long way, `b` the half of its short way, turned by `ang`. The corners, clockwise.
pub fn flat_rect(x: f64, y: f64, a: f64, b: f64, ang: f64) -> Vec<V> {
    let c = cos(ang);
    let s = sin(ang);
    [[-a, -b], [a, -b], [a, b], [-a, b]].iter().map(|p| [x + p[0] * c - p[1] * s, y + p[0] * s + p[1] * c]).collect()
}

/// The nib's angle at a site: fixed on the page (counting up from flat, anticlockwise), or measured from the way the line runs.
pub fn nib_rotation(t: &ResolvedTip, line_angle: f64) -> f64 {
    if t.angle.as_str() == "upright" { -rad(t.nib_angle) } else { line_angle + rad(t.nib_angle) }
}

/// One fill: the path of an oval nib along the line, every step joined into one shape (no seams, no darker overlaps).
pub fn nib_shapes(s: &StrokeShape, t: &ResolvedTip) -> Option<Vec<Shape>> {
    let b = &s.brush;
    if stroke_point_list(&s.points).is_empty() {
        return None;
    }
    let sites = sites_for(s, max(0.8, b.size * 0.22), MAX_NIB_SITES as f64);
    if sites.is_empty() {
        return None;
    }
    let flat = flat_line(s);
    let mut ovals: Vec<Vec<V>> = Vec::new();
    for q in &sites {
        let dd = b.size * width_factor(s, q, flat);
        if dd < 0.3 {
            continue;
        }
        let (half, thin, turn) = (dd / 2.0, max(0.15, (dd / 2.0) * t.roundness), nib_rotation(t, q.ang));
        ovals.push(if t.flat { flat_rect(q.x, q.y, half, thin, turn) } else { oval(q.x, q.y, half, thin, turn, 14) });
    }
    if ovals.is_empty() {
        return None;
    }
    let ring = |r: &[V]| -> Vec<Pair> {
        let mut v: Vec<Pair> = r.to_vec();
        v.push(r[0]);
        v
    };
    let mut pieces: Vec<Vec<Pair>> = Vec::new();
    if ovals.len() == 1 {
        pieces.push(ring(&ovals[0]));
    }
    for i in 1..ovals.len() {
        let both: Vec<V> = ovals[i - 1].iter().chain(ovals[i].iter()).copied().collect();
        pieces.push(ring(&hull(&both)));
    }
    let joined: Result<clip::MultiPolygon, clip::ClipError> = if pieces.len() > 1 {
        let more: Vec<clip::MultiPolygon> = pieces[1..].iter().map(|p| clip::multi(vec![p.clone()])).collect();
        clip::union(&clip::multi(vec![pieces[0].clone()]), &more)
    } else {
        Ok(pieces.iter().map(|p| vec![p.clone()]).collect())
    };
    let paths: Vec<SubPath> = match joined {
        Ok(geom) => {
            let mut paths = Vec::new();
            for poly in &geom {
                for r in poly {
                    if r.len() > 3 {
                        paths.push(closed_path(r[..r.len() - 1].iter().copied()));
                    }
                }
            }
            paths
        }
        // The join failed: keep the pieces side by side, which only looks wrong on a see-through line.
        Err(_) => pieces.iter().map(|p| closed_path(p[..p.len() - 1].iter().copied())).collect(),
    };
    if paths.is_empty() {
        return None;
    }
    Some(vec![Shape::Fill(fill_shape(format!("{}~n", s.id), paths, &s.color, s.opacity))])
}

// ---------------------------------------------------------------- the line as something to measure along

/// Where the line is `d` along it, the way it runs there, how wide it is as a share of full size.
#[derive(Debug, Clone, Copy)]
pub struct At {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
    /// The way the line runs.
    pub ang: f64,
    /// The width share.
    pub k: f64,
}

/// The line as something to measure along.
pub struct Spine {
    /// The line's length.
    pub len: f64,
    /// The distance between sites.
    pub step: f64,
    /// The sites.
    pub sites: Vec<Site>,
    ks: Vec<f64>,
}

/// Which two sites `d` along a spine of `n` sites `step` apart lies between (the first of them), and how far past it (0 to 1).
pub(crate) fn locate(n: usize, step: f64, d: f64) -> (usize, f64) {
    let f = min((n - 1) as f64, max(0.0, d / step));
    let i = min((n - 2) as f64, f.floor()) as usize;
    (i, f - i as f64)
}

/// The point `u` of the way from site `a` (its width share `ka`) to site `c` (`kc`).
pub(crate) fn blend(a: &Site, ka: f64, c: &Site, kc: f64, u: f64) -> At {
    // Blend the direction as a vector, so a turn past a half circle doesn't swing the wrong way.
    let dx = cos(a.ang) * (1.0 - u) + cos(c.ang) * u;
    let dy = sin(a.ang) * (1.0 - u) + sin(c.ang) * u;
    At { x: a.x + (c.x - a.x) * u, y: a.y + (c.y - a.y) * u, ang: atan2(dy, dx), k: ka + (kc - ka) * u }
}

impl Spine {
    /// The point `d` along the line.
    pub fn at(&self, d: f64) -> At {
        let (i, u) = locate(self.sites.len(), self.step, d);
        blend(&self.sites[i], self.ks[i], &self.sites[i + 1], self.ks[i + 1], u)
    }
}

fn spine_for(s: &StrokeShape, width_k: impl Fn(&Site) -> f64) -> Option<Spine> {
    let sites = sites_for(s, max(1.0, s.brush.size * 0.12), 1200.0);
    if sites.len() < 2 {
        return None;
    }
    let step = sites[1].d - sites[0].d;
    if !(step > 0.0) {
        return None;
    }
    let len = sites[0].len;
    let ks = sites.iter().map(width_k).collect();
    Some(Spine { len, step, sites, ks })
}

// ---------------------------------------------------------------- a drawing as a tile

/// A drawing's measure: the box its outlines fill.
pub struct Tile<'a> {
    /// Its outlines, flat lists of x, y.
    pub rings: &'a [Vec<f64>],
    /// Left.
    pub x0: f64,
    /// Right.
    pub x1: f64,
    /// The middle of its height.
    pub yc: f64,
    /// How tall it is.
    pub h: f64,
}

/// A tile's measure: the box its outlines fill. `None` when it has no height or length to lay along a line.
pub fn tile_of(rings: Option<&[Vec<f64>]>) -> Option<Tile<'_>> {
    let rings = rings?;
    if rings.is_empty() {
        return None;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for r in rings {
        let mut i = 0;
        while i + 1 < r.len() {
            if r[i] < x0 {
                x0 = r[i];
            }
            if r[i] > x1 {
                x1 = r[i];
            }
            if r[i + 1] < y0 {
                y0 = r[i + 1];
            }
            if r[i + 1] > y1 {
                y1 = r[i + 1];
            }
            i += 2;
        }
    }
    if !(x1 - x0 > 1e-4) || !(y1 - y0 > 1e-4) {
        return None;
    }
    Some(Tile { rings, x0, x1, yc: (y0 + y1) / 2.0, h: y1 - y0 })
}

/// How long a tile is when its height is the brush size (its natural length, in document pixels).
pub fn natural_length(t: &Tile, size: f64) -> f64 {
    ((t.x1 - t.x0) * size) / t.h
}

/// A ring with extra points on its edges, so it bends smoothly when it is wrapped along a curve.
fn densify(r: &[f64], max_edge: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let n = r.len() / 2;
    for i in 0..n {
        let ax = r[i * 2];
        let ay = r[i * 2 + 1];
        let bx = r[((i + 1) % n) * 2];
        let by = r[((i + 1) % n) * 2 + 1];
        let parts = min(MAX_TILE_EDGE, max(1.0, (hypot(bx - ax, by - ay) / max_edge).ceil()));
        let mut k = 0.0;
        while k < parts {
            out.push(ax + ((bx - ax) * k) / parts);
            out.push(ay + ((by - ay) * k) / parts);
            k += 1.0;
        }
    }
    out
}

/// The tile bent along the line, from `d0` to `d1` along it, as outlines. The tile's top sits on the left of the way the line runs.
fn bend_tile(tile: &Tile, spine: &Spine, d0: f64, d1: f64, size: f64) -> Vec<SubPath> {
    let w = tile.x1 - tile.x0;
    // Points about every 3 pixels along the line, and no more than that across.
    let max_edge = max(w / MAX_TILE_EDGE, (w * 3.0) / max(3.0, d1 - d0));
    let mut out = Vec::new();
    let scale = size / tile.h;
    for ring in tile.rings {
        let dense = densify(ring, max_edge);
        let mut points: Vec<PathPoint> = Vec::new();
        let mut i = 0;
        while i < dense.len() {
            let u = (dense[i] - tile.x0) / w;
            let c = spine.at(d0 + u * (d1 - d0));
            let v = (dense[i + 1] - tile.yc) * scale * c.k;
            points.push(path_point(r2(c.x - sin(c.ang) * v), r2(c.y + cos(c.ang) * v)));
            i += 2;
        }
        if points.len() >= 3 {
            out.push(sub_path(points, true));
        }
    }
    out
}

/// The tile placed as it is, not bent, with its middle at (cx, cy) and turned by `ang`. For a corner.
fn place_tile(tile: &Tile, cx: f64, cy: f64, ang: f64, size: f64, k: f64) -> Vec<SubPath> {
    let scale = size / tile.h;
    let c = cos(ang);
    let sn = sin(ang);
    let mx = (tile.x0 + tile.x1) / 2.0;
    tile.rings
        .iter()
        .map(|ring| {
            let mut points = Vec::new();
            let mut i = 0;
            while i + 1 < ring.len() {
                let lx = (ring[i] - mx) * scale * k;
                let ly = (ring[i + 1] - tile.yc) * scale * k;
                points.push(path_point(r2(cx + lx * c - ly * sn), r2(cy + lx * sn + ly * c)));
                i += 2;
            }
            sub_path(points, true)
        })
        .collect()
}

/// One fill for each tile, so tiles that fold over each other on a tight bend show solid, not as holes.
fn fills_of(s: &StrokeShape, tiles: Vec<Vec<SubPath>>, suffix: &str) -> Option<Vec<Shape>> {
    let out: Vec<Shape> = tiles.into_iter().enumerate().filter(|(_, p)| !p.is_empty()).map(|(i, paths)| Shape::Fill(fill_shape(format!("{}~{}{}", s.id, suffix, i), paths, &s.color, s.opacity))).collect();
    if out.is_empty() { None } else { Some(out) }
}

// ---------------------------------------------------------------- along the line

/// Your drawing down the line: stretched over the whole length, or copies end to end that fit it exactly.
pub fn along_shapes(s: &StrokeShape, t: &ResolvedTip) -> Option<Vec<Shape>> {
    let tile = tile_of(Some(&t.custom))?;
    let flat = flat_line(s);
    let spine = spine_for(s, |q| width_factor(s, q, flat))?;
    let size = s.brush.size;
    let mut tiles: Vec<Vec<SubPath>> = Vec::new();
    if t.fit.as_str() == "repeat" {
        let count = min(MAX_TILES, max(1.0, round(spine.len / max(1.0, natural_length(&tile, size)))));
        let mut i = 0.0;
        while i < count {
            tiles.push(bend_tile(&tile, &spine, (spine.len * i) / count, (spine.len * (i + 1.0)) / count, size));
            i += 1.0;
        }
    } else {
        tiles.push(bend_tile(&tile, &spine, 0.0, spine.len, size));
    }
    fills_of(s, tiles, "a")
}

// ---------------------------------------------------------------- the edged brush

/// A corner of the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    /// How far along the line the corner is.
    pub d: f64,
    /// Where it is, across.
    pub x: f64,
    /// Where it is, down.
    pub y: f64,
    /// The way the line runs going in.
    pub ang: f64,
    /// True when the line turns clockwise on the screen (the drawing's top is then on the outside of the turn).
    pub right: bool,
}

/// The corners of the line: where it turns sharply (about 55 to 135 degrees) between long enough straight runs.
pub fn find_corners(sites: &[Site], step: f64, reach: f64) -> Vec<Corner> {
    let pts: Vec<BV> = sites.iter().map(|q| BV { x: q.x, y: q.y }).collect();
    if pts.len() < 4 {
        return Vec::new();
    }
    let simple = rdp(&pts, max(1.5, reach * 0.35));
    let mut out = Vec::new();
    let mut last = f64::NEG_INFINITY;
    let pi = std::f64::consts::PI;
    for i in 1..simple.len().saturating_sub(1) {
        let (a, b, c) = (simple[i - 1], simple[i], simple[i + 1]);
        let l1 = hypot(b.x - a.x, b.y - a.y);
        let l2 = hypot(c.x - b.x, c.y - b.y);
        if l1 < reach || l2 < reach {
            continue;
        }
        let a1 = atan2(b.y - a.y, b.x - a.x);
        let a2 = atan2(c.y - b.y, c.x - b.x);
        let mut turn = a2 - a1;
        while turn > pi {
            turn -= pi * 2.0;
        }
        while turn < -pi {
            turn += pi * 2.0;
        }
        if (turn.abs() * 180.0) / pi < 40.0 {
            continue;
        }
        // Which site is this corner at?
        let mut best = 0usize;
        let mut bd = f64::INFINITY;
        for (k, p) in pts.iter().enumerate() {
            let dd = hypot(p.x - b.x, p.y - b.y);
            if dd < bd {
                bd = dd;
                best = k;
            }
        }
        // A corner turns within a short way (a tight curve takes longer): measure the turn a little each side of it.
        let m = max(2.0, round((reach * 0.4) / max(0.5, step))) as usize;
        let p0 = pts[best.saturating_sub(m)];
        let p1 = pts[best];
        let p2 = pts[min((pts.len() - 1) as f64, (best + m) as f64) as usize];
        let mut local = atan2(p2.y - p1.y, p2.x - p1.x) - atan2(p1.y - p0.y, p1.x - p0.x);
        while local > pi {
            local -= pi * 2.0;
        }
        while local < -pi {
            local += pi * 2.0;
        }
        let deg = (local.abs() * 180.0) / pi;
        if deg < 55.0 || deg > 135.0 || sign(local) != sign(turn) {
            continue;
        }
        let d = sites[best].d;
        if d - last < reach * 2.0 {
            continue;
        }
        last = d;
        out.push(Corner { d, x: b.x, y: b.y, ang: a1, right: turn > 0.0 });
    }
    out
}

/// A run of line between two points along it: ends and sides are laid in it.
struct Run {
    d0: f64,
    d1: f64,
    first: bool,
    last: bool,
}

/// The edged brush: sides repeated to fit, an end drawing at each end and a corner drawing at each corner, where you made them.
pub fn edged_shapes(s: &StrokeShape, t: &ResolvedTip) -> Option<Vec<Shape>> {
    let side = tile_of(Some(&t.custom))?;
    let flat = flat_line(s);
    let spine = spine_for(s, |q| width_factor(s, q, flat))?;
    let size = s.brush.size;
    let start = tile_of(t.pieces.start.as_deref());
    let end = tile_of(t.pieces.end.as_deref());
    let inner = tile_of(t.pieces.inner.as_deref());
    let outer = tile_of(t.pieces.outer.as_deref());
    let mut tiles: Vec<Vec<SubPath>> = Vec::new();
    let mut runs = vec![Run { d0: 0.0, d1: spine.len, first: true, last: true }];
    if inner.is_some() || outer.is_some() {
        // Corners are looked for on the line as drawn: smoothing round off the very thing being looked for.
        let raw = stamp_sites(&stroke_point_list(&s.points), max(1.0, size * 0.12), 0.0);
        let raw_step = if raw.len() > 1 { raw[1].d - raw[0].d } else { 1.0 };
        let corners: Vec<Corner> = find_corners(&raw, raw_step, size)
            .into_iter()
            .map(|c| {
                let mut best_d = c.d;
                let mut bd = f64::INFINITY;
                for q in &spine.sites {
                    let dd = hypot(q.x - c.x, q.y - c.y);
                    if dd < bd {
                        bd = dd;
                        best_d = q.d;
                    }
                }
                Corner { d: best_d, ..c }
            })
            .collect();
        let mut placed: Vec<(Corner, &Tile)> = Vec::new();
        for c in corners {
            let tile = if c.right { outer.as_ref() } else { inner.as_ref() };
            if let Some(tile) = tile {
                placed.push((c, tile));
            }
        }
        runs.clear();
        let mut from = 0.0;
        for (i, (c, tile)) in placed.iter().enumerate() {
            let half = natural_length(tile, size) / 2.0;
            runs.push(Run { d0: from, d1: max(from, c.d - half), first: i == 0, last: false });
            from = min(spine.len, c.d + half);
            let k = spine.at(c.d).k;
            tiles.push(place_tile(tile, c.x, c.y, c.ang, size, k));
        }
        runs.push(Run { d0: from, d1: spine.len, first: placed.is_empty(), last: true });
    }
    let mut used = 0.0;
    for run in &runs {
        let mut a = run.d0;
        let mut b = run.d1;
        let len = b - a;
        if len < size * 0.05 {
            continue;
        }
        let ls = if run.first { start.as_ref().map_or(0.0, |t| natural_length(t, size)) } else { 0.0 };
        let le = if run.last { end.as_ref().map_or(0.0, |t| natural_length(t, size)) } else { 0.0 };
        // Too short for both ends: the sides' room matters more, so the ends are left out.
        let room = ls + le < len * 0.9;
        if room && ls != 0.0 {
            if let Some(start) = &start {
                tiles.push(bend_tile(start, &spine, a, a + ls, size));
                a += ls;
            }
        }
        if room && le != 0.0 {
            if let Some(end) = &end {
                tiles.push(bend_tile(end, &spine, b - le, b, size));
                b -= le;
            }
        }
        let mid = b - a;
        if mid < size * 0.05 {
            continue;
        }
        let count = min(MAX_TILES - used, max(1.0, round(mid / max(1.0, natural_length(&side, size)))));
        used += count;
        let mut i = 0.0;
        while i < count {
            tiles.push(bend_tile(&side, &spine, a + (mid * i) / count, a + (mid * (i + 1.0)) / count, size));
            i += 1.0;
        }
    }
    fills_of(s, tiles, "e")
}

// ---------------------------------------------------------------- bristles

/// How far a tone-streaked bristle goes lighter and darker than the colour at full `tone`.
const TONE_LIGHT: f64 = 0.34;
const TONE_DARK: f64 = 0.3;

/// The colours a bristle can run in: darker, the colour itself, lighter. One colour when `tone` is 0 or the colour is not a plain hex.
pub fn bristle_tones(color: &str, tone: f64) -> Vec<String> {
    if tone <= 0.0 || parse_hex(color).is_none() {
        return vec![color.to_owned()];
    }
    vec![mix(color, "#000000", 1.0 - TONE_DARK * tone), color.to_owned(), mix(color, "#ffffff", 1.0 - TONE_LIGHT * tone)]
}

fn open_path(points: Vec<PathPoint>) -> SubPath {
    sub_path(points, false)
}

/// The numbers every hair of a bristle line shares.
pub(crate) struct BristleCfg<'a> {
    pub s: &'a StrokeShape,
    pub t: &'a ResolvedTip,
    /// How many hairs.
    pub n: f64,
    /// How fat the hairs are (the coarse ones; the fine ones are thinner still).
    pub line_w: f64,
    pub seed: f64,
    pub floppy: f64,
    /// The distance between a hair's points.
    pub step: f64,
    /// The colours the hairs run in.
    pub tones: Vec<String>,
}

impl<'a> BristleCfg<'a> {
    pub fn new(s: &'a StrokeShape, t: &'a ResolvedTip) -> Self {
        let b = &s.brush;
        let n = max(3.0, min(60.0, t.count));
        // Hairs a little wider than their gap, so the row has body but still shows the lines. `body` fattens them past touching.
        let line_w = max(0.5, (b.size / n) * (1.2 + t.body * (if t.body > 0.0 { 1.8 } else { 0.8 })));
        BristleCfg { s, t, n, line_w, seed: t.seed, floppy: 1.0 - t.stiffness, step: max(1.0, min(6.0, b.size * 0.12)), tones: bristle_tones(&s.color, t.tone) }
    }

    /// The width of a hair's stroke: the coarse ones, then the fine ones.
    pub fn widths(&self) -> [f64; 2] {
        [r2(self.line_w * 1.15), r2(self.line_w * 0.7)]
    }

    /// The shade of hair k at distance d along the line: broad ridges (neighbouring hairs alike, slow along the line).
    fn shade_at(&self, k: f64, d: f64) -> usize {
        if self.tones.len() == 1 {
            return 0;
        }
        // About five ridges across the brush however many bristles it has, so they stay broad enough to see at small sizes.
        let across = (k / self.n) * 5.0;
        let v = vnoise(d / (self.s.brush.size * 2.2 + 8.0) + across * 0.7, across * 0.9, self.seed + 11.0);
        if v < 0.3 { 0 } else if v > 0.7 { 2 } else { 1 }
    }
}

/// What a hair has put down so far: where it is in the run it is drawing, so a hair can be walked a bit at a time (`Hair::step`).
#[derive(Clone)]
pub(crate) struct Hair {
    k: f64,
    home: f64,
    pub fine: bool,
    shade: usize,
    /// The points of the run being drawn that are not given out yet; when `anchored`, the first of them is the last point given out.
    run: Vec<V>,
    anchored: bool,
}

impl Hair {
    pub fn new(cfg: &BristleCfg, k: f64) -> Self {
        let slot = (k + 0.5) / cfg.n - 0.5;
        // Each bristle sits a little off its slot, so the row isn't a comb.
        let home = slot + (hash3(cfg.seed, k, 1.0) - 0.5) * (0.6 / cfg.n);
        Hair { k, home, fine: hash3(cfg.seed, k, 2.0) < 0.45, shade: 0, run: Vec::new(), anchored: false }
    }

    /// Gives out the run as it stands (`out(fine, shade, points)`) and starts over. A run of one point is a speck.
    fn flush(&mut self, out: &mut impl FnMut(bool, usize, &[V])) {
        if self.run.len() >= 2 {
            out(self.fine, self.shade, &self.run);
        } else if self.run.len() == 1 && !self.anchored {
            let p = self.run[0];
            out(self.fine, self.shade, &[p, [p[0] + 0.01, p[1]]]);
        }
        self.run.clear();
        self.anchored = false;
    }

    /// Takes in the hair's point at `dcur` along the line (`c` is where the spine is there); runs that end on the way are given out.
    pub fn step(&mut self, cfg: &BristleCfg, dcur: f64, c: &At, out: &mut impl FnMut(bool, usize, &[V])) {
        let (b, t, seed, k) = (&cfg.s.brush, cfg.t, cfg.seed, self.k);
        // Dry gaps: a slow noise along the bristle, more of it as `amount` goes up and where the pen is light.
        let dry = t.amount * (0.9 + 0.5 * (1.0 - min(1.0, c.k)));
        if vnoise(dcur / (b.size * 0.9 + 4.0), k * 9.3, seed + 7.0) < dry * 0.75 {
            self.flush(out);
            return;
        }
        let wander = cfg.floppy * b.size * 0.16 * (vnoise(dcur / (b.size * 1.6 + 6.0) + k * 5.1, k * 3.7, seed + 3.0) - 0.5) * 2.0;
        let v = (self.home * b.size + wander) * c.k;
        let here = [r2(c.x - sin(c.ang) * v), r2(c.y + cos(c.ang) * v)];
        let want = cfg.shade_at(k, dcur);
        if want != self.shade && !self.run.is_empty() {
            // A new shade starts where the last one stopped, so the line carries on without a gap.
            let last = self.run[self.run.len() - 1];
            self.run.push(here);
            self.flush(out);
            self.shade = want;
            self.run = vec![last, here];
            return;
        }
        self.shade = if self.run.is_empty() { want } else { self.shade };
        self.run.push(here);
    }

    /// The hair's last run is over.
    pub fn end(&mut self, out: &mut impl FnMut(bool, usize, &[V])) {
        self.flush(out);
    }

    /// Gives out the run so far when it has `at_least` new points, and goes on from its last point (so the pieces given out join up).
    pub fn give_out(&mut self, at_least: usize, out: &mut impl FnMut(bool, usize, &[V])) {
        let new = self.run.len() - self.anchored as usize;
        if self.run.len() < 2 || new < at_least {
            return;
        }
        out(self.fine, self.shade, &self.run);
        let last = self.run[self.run.len() - 1];
        self.run.clear();
        self.run.push(last);
        self.anchored = true;
    }
}

/// Many thin lines side by side: they thin to the pen's pressure, wander when floppy and drop out where the brush runs dry.
/// Two path shapes (finer and coarser hairs) for each colour. `body` fattens the hairs until they close into solid paint, and
/// `tone` runs them lighter and darker in broad streaks along the line.
pub fn bristle_shapes(s: &StrokeShape, t: &ResolvedTip) -> Option<Vec<Shape>> {
    let flat = flat_line(s);
    let spine = spine_for(s, |q| width_factor(s, q, flat))?;
    let cfg = BristleCfg::new(s, t);
    // One bucket per colour and width (coarse or fine), so each is one shape however many hairs it holds.
    let mut fine: Vec<Vec<SubPath>> = cfg.tones.iter().map(|_| Vec::new()).collect();
    let mut coarse: Vec<Vec<SubPath>> = cfg.tones.iter().map(|_| Vec::new()).collect();
    let mut put = |is_fine: bool, shade: usize, pts: &[V]| {
        let into = if is_fine { &mut fine[shade] } else { &mut coarse[shade] };
        into.push(open_path(pts.iter().map(|p| path_point(p[0], p[1])).collect()));
    };
    let mut k = 0.0;
    while k < cfg.n {
        let mut hair = Hair::new(&cfg, k);
        let mut d = 0.0;
        while d <= spine.len + 1e-6 {
            let dcur = d;
            d += cfg.step;
            let c = spine.at(min(dcur, spine.len));
            hair.step(&cfg, dcur, &c, &mut put);
        }
        hair.end(&mut put);
        k += 1.0;
    }
    let [w_coarse, w_fine] = cfg.widths();
    let s_id = &s.id;
    let mut out: Vec<Shape> = Vec::new();
    let mut make = |paths: &Vec<SubPath>, w: f64, id: String, color: &str| {
        if paths.is_empty() {
            return;
        }
        out.push(Shape::Path(PathShape {
            id: format!("{}~{}", s_id, id),
            origin: None,
            group: None,
            ext: None,
            repeat: None,
            effects: None,
            paths: paths.clone(),
            fill: None,
            stroke: Some(round_stroke(color, w)),
            opacity: s.opacity,
            fill_gradient: None,
            stroke_gradient: None,
            rest: Rest::new(),
        }));
    };
    for (i, color) in cfg.tones.iter().enumerate() {
        let tag = if i != 0 { i.to_string() } else { String::new() };
        make(&coarse[i], w_coarse, format!("b0{tag}"), color);
        make(&fine[i], w_fine, format!("b1{tag}"), color);
    }
    if out.is_empty() { None } else { Some(out) }
}
