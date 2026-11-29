//! Merge drawing: shapes on a layer that cut and join each other, like paint (`src/geometry/merge.ts`). Every shape is
//! turned into flat polygons, run through the polygon-clipping port in [`crate::clip`], and written back as plain fills,
//! one per separate piece.
//!
//! The TypeScript caches what a shape paints against the shape object itself, and a few functions plant a cache on a
//! shape they have just made (the exact polygon, not the simplified outline the shape holds). So the list of shapes here
//! is a list of [`Item`]s: a shape with that cache. Cloning an `Item` is the same object; `Item::new` is a new one.

use crate::bezier::{rdp, V};
use crate::clip::{self, ClipError, MultiPolygon, Pair, Polygon};
use crate::js;
use crate::shape_util::*;
use fl_format::types::{Color, FillShape, Gradient, Id, LineCap, LineJoin, Points, Shape, SubPath};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// An area: polygons with holes.
pub type Geom = MultiPolygon;

/// A box (`Box` in the TypeScript).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

/// Curves are cut into pieces about this long (document pixels).
const CURVE_STEP: f64 = 1.5;
/// Points are snapped to this grid before clipping, which keeps the maths steady.
const GRID: f64 = 100.0;
/// Output outlines are simplified this much (document pixels).
const SIMPLIFY: f64 = 0.12;
/// Pieces smaller than this (square document pixels) are slivers from touching edges, and are dropped.
pub const MIN_AREA: f64 = 0.75;

fn q(v: f64) -> f64 {
    js::round(v * GRID) / GRID
}

fn points_of(sp: &SubPath) -> &[fl_format::types::PathPoint] {
    crate::bezier::sp_points(sp)
}

// ---------------------------------------------------------------- shapes to polygons

/// A subpath as a ring of points, curves flattened. Open subpaths are closed.
pub fn flatten_ring(sp: &SubPath) -> Vec<Pair> {
    flatten_ring_as(sp, sp.closed)
}

/// [`flatten_ring`] with `closed` said by the caller (`{ ...sp, closed: true }` in the TypeScript).
pub fn flatten_ring_as(sp: &SubPath, closed: bool) -> Vec<Pair> {
    let pts = points_of(sp);
    let n = pts.len();
    let mut out: Vec<Pair> = Vec::new();
    if n == 0 {
        return out;
    }
    fn push(out: &mut Vec<Pair>, x: f64, y: f64) {
        let p = [q(x), q(y)];
        if out.last().is_none_or(|l| l[0] != p[0] || l[1] != p[1]) {
            out.push(p);
        }
    }
    push(&mut out, pts[0].x, pts[0].y);
    let seg = |out: &mut Vec<Pair>, a: usize, b: usize| {
        let p = &pts[a];
        let c = &pts[b];
        if let (Some(c1), Some(c2)) = (&c.c1, &c.c2) {
            let l = js::hypot(c1.x - p.x, c1.y - p.y) + js::hypot(c2.x - c1.x, c2.y - c1.y) + js::hypot(c.x - c2.x, c.y - c2.y);
            let k = js::max(2.0, js::min(96.0, (l / CURVE_STEP).ceil())) as usize;
            for j in 1..=k {
                let t = j as f64 / k as f64;
                let mt = 1.0 - t;
                let w0 = mt * mt * mt;
                let w1 = 3.0 * mt * mt * t;
                let w2 = 3.0 * mt * t * t;
                let w3 = t * t * t;
                push(out, w0 * p.x + w1 * c1.x + w2 * c2.x + w3 * c.x, w0 * p.y + w1 * c1.y + w2 * c2.y + w3 * c.y);
            }
        } else {
            push(out, c.x, c.y);
        }
    };
    for i in 1..n {
        seg(&mut out, i - 1, i);
    }
    if closed && pts[0].c1.is_some() && pts[0].c2.is_some() {
        seg(&mut out, n - 1, 0);
    }
    let f = out[0];
    let l = out[out.len() - 1];
    if out.len() > 1 && f[0] == l[0] && f[1] == l[1] {
        out.pop();
    }
    out
}

type ClipOp = fn(&Geom, &[Geom]) -> Result<Geom, ClipError>;

/// Runs a polygon-clipping operation, retrying on a coarser grid if it trips over itself. None when it can't.
fn safe(op: ClipOp, a: &Geom, b: &[Geom]) -> Option<Geom> {
    if let Ok(g) = op(a, b) {
        return Some(g);
    }
    let coarse = |g: &Geom| -> Geom { g.iter().map(|poly| poly.iter().map(|ring| ring.iter().map(|&[x, y]| [js::round(x * 8.0) / 8.0, js::round(y * 8.0) / 8.0]).collect()).collect()).collect() };
    let cb: Vec<Geom> = b.iter().map(coarse).collect();
    op(&coarse(a), &cb).ok()
}

/// Union of `a` and everything in `b`.
pub fn union(a: &Geom, b: &[Geom]) -> Option<Geom> {
    safe(clip::union, a, b)
}
/// `a` minus everything in `b`.
pub fn difference(a: &Geom, b: &[Geom]) -> Option<Geom> {
    safe(clip::difference, a, b)
}
/// What `a` and everything in `b` have in common.
pub fn intersection(a: &Geom, b: &[Geom]) -> Option<Geom> {
    safe(clip::intersection, a, b)
}
/// Where an odd number of them cover.
pub fn xor(a: &Geom, b: &[Geom]) -> Option<Geom> {
    safe(clip::xor, a, b)
}

/// The area inside subpaths, even-odd like the renderer fills them. `closed_all` is `{ ...sp, closed: true }` on each.
pub fn area_of_paths(paths: &[SubPath], closed_all: bool) -> Geom {
    let rings: Vec<Vec<Pair>> = paths.iter().map(|sp| if closed_all { flatten_ring_as(sp, true) } else { flatten_ring(sp) }).filter(|r| r.len() >= 3).collect();
    if rings.is_empty() {
        return Vec::new();
    }
    let polys: Geom = rings.into_iter().map(|r| vec![r]).collect();
    let out = if polys.len() == 1 {
        union(&polys, &[])
    } else {
        let rest: Vec<Geom> = polys[1..].iter().map(|p| vec![p.clone()]).collect();
        xor(&vec![polys[0].clone()], &rest)
    };
    out.unwrap_or_default()
}

/// A disc as a polygon.
pub fn circle(x: f64, y: f64, r: f64) -> Polygon {
    let n = js::max(8.0, js::min(40.0, (r * 1.5).ceil())) as usize;
    let mut ring: Vec<Pair> = Vec::new();
    for i in 0..n {
        let a = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
        ring.push([q(x + a.cos() * r), q(y + a.sin() * r)]);
    }
    vec![ring]
}

/// The area a line of `width` covers along a ring of points: a box per segment, plus joins and caps.
pub fn line_area(ring: &[Pair], closed: bool, width: f64, join: &LineJoin, cap: &LineCap) -> Geom {
    let n = ring.len();
    let r = width / 2.0;
    if n == 0 || r <= 0.0 || r.is_nan() {
        return Vec::new();
    }
    if n == 1 {
        return if *cap == LineCap::Round { vec![circle(ring[0][0], ring[0][1], r)] } else { Vec::new() };
    }
    let mut parts: Vec<Polygon> = Vec::new();
    let segs = if closed { n } else { n - 1 };
    let mut dirs: Vec<[f64; 2]> = Vec::new();
    for i in 0..segs {
        let [mut x0, mut y0] = ring[i];
        let [mut x1, mut y1] = ring[(i + 1) % n];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let l = js::hypot(dx, dy);
        if l < 1e-9 {
            let d = dirs.last().copied().unwrap_or([1.0, 0.0]);
            dirs.push(d);
            continue;
        }
        let ux = dx / l;
        let uy = dy / l;
        dirs.push([ux, uy]);
        if !closed && *cap == LineCap::Square {
            if i == 0 {
                x0 -= ux * r;
                y0 -= uy * r;
            }
            if i == segs - 1 {
                x1 += ux * r;
                y1 += uy * r;
            }
        }
        let nx = -uy * r;
        let ny = ux * r;
        parts.push(vec![vec![[q(x0 + nx), q(y0 + ny)], [q(x1 + nx), q(y1 + ny)], [q(x1 - nx), q(y1 - ny)], [q(x0 - nx), q(y0 - ny)]]]);
    }
    // Joins between segment i - 1 and segment i, at point i.
    let from = if closed { 0 } else { 1 };
    let to = if closed { n } else { n - 1 };
    for i in from..to {
        let a = dirs[(i + segs - 1) % segs];
        let b = dirs[i % segs];
        let cross = a[0] * b[1] - a[1] * b[0];
        let dot = a[0] * b[0] + a[1] * b[1];
        let turn = cross.abs().atan2(dot);
        if turn < 0.02 {
            continue;
        }
        let [px, py] = ring[i];
        if *join == LineJoin::Round && turn > 0.25 {
            parts.push(circle(px, py, r));
            continue;
        }
        // The outer side of the turn.
        let s = if cross > 0.0 { -1.0 } else { 1.0 };
        let ax = px - a[1] * r * s;
        let ay = py + a[0] * r * s;
        let bx = px - b[1] * r * s;
        let by = py + b[0] * r * s;
        let miter = 1.0 / js::max(1e-6, (turn / 2.0).cos());
        if *join == LineJoin::Miter && miter <= 4.0 {
            let mx = (ax + bx) / 2.0 - px;
            let my = (ay + by) / 2.0 - py;
            let h = js::hypot(mx, my);
            let ml = if h == 0.0 || h.is_nan() { 1.0 } else { h };
            let tx = px + (mx / ml) * r * miter;
            let ty = py + (my / ml) * r * miter;
            parts.push(vec![vec![[q(px), q(py)], [q(ax), q(ay)], [q(tx), q(ty)], [q(bx), q(by)]]]);
        } else {
            parts.push(vec![vec![[q(px), q(py)], [q(ax), q(ay)], [q(bx), q(by)]]]);
        }
    }
    if !closed && *cap == LineCap::Round {
        parts.push(circle(ring[0][0], ring[0][1], r));
        parts.push(circle(ring[n - 1][0], ring[n - 1][1], r));
    }
    if parts.is_empty() {
        return Vec::new();
    }
    union(&parts, &[]).unwrap_or_default()
}

/// One coloured area of a shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Its colour.
    pub color: Color,
    /// 0 to 1.
    pub opacity: f64,
    /// The area.
    pub geom: Geom,
    /// A gradient it is painted with.
    pub gradient: Option<Gradient>,
}

/// A shape and what is remembered about it: what it paints, and the boxes round that. The same `Item` is the same
/// shape object; make a new one with [`Item::new`].
pub struct ItemInner {
    /// The shape.
    pub shape: Shape,
    parts: OnceCell<Rc<Vec<Part>>>,
    bbox: OnceCell<Option<BBox>>,
    loose: OnceCell<Option<BBox>>,
}

/// A shape with its cache (see the module notes).
pub type Item = Rc<ItemInner>;

/// A new shape object with nothing cached.
pub fn item(shape: Shape) -> Item {
    Rc::new(ItemInner { shape, parts: OnceCell::new(), bbox: OnceCell::new(), loose: OnceCell::new() })
}

/// A new shape object whose painted parts are already known.
pub fn item_with_parts(shape: Shape, parts: Vec<Part>) -> Item {
    let it = item(shape);
    let _ = it.parts.set(Rc::new(parts));
    it
}

/// The coloured areas a shape paints, back to front: a path's fill, then its outline.
pub fn shape_parts(it: &Item, env: &mut Env) -> Rc<Vec<Part>> {
    if let Some(p) = it.parts.get() {
        return p.clone();
    }
    let mut parts: Vec<Part> = Vec::new();
    match &it.shape {
        Shape::Fill(s) => parts.push(Part { color: s.color.clone(), opacity: s.opacity, geom: area_of_paths(&s.paths, false), gradient: s.gradient.clone() }),
        Shape::Stroke(s) => {
            let o = (env.outline)(s);
            let ring: Vec<Pair> = o.iter().map(|p| [q(p[0]), q(p[1])]).collect();
            let geom = if ring.len() >= 3 { union(&vec![vec![ring]], &[]).unwrap_or_default() } else { Vec::new() };
            parts.push(Part { color: s.color.clone(), opacity: s.opacity, geom, gradient: None });
        }
        Shape::Path(p) => {
            if truthy_str(p.fill.as_deref()) {
                parts.push(Part { color: p.fill.clone().unwrap(), opacity: p.opacity, geom: area_of_paths(&p.paths, true), gradient: p.fill_gradient.clone() });
            }
            if let Some(st) = p.stroke.as_ref().filter(|st| st.width > 0.0) {
                let lines: Vec<Geom> = p.paths.iter().map(|sp| line_area(&flatten_ring(sp), sp.closed, st.width, &st.join, &st.cap)).filter(|g| !g.is_empty()).collect();
                let g = if lines.len() > 1 { union(&lines[0], &lines[1..]) } else { lines.first().cloned() };
                if let Some(g) = g.filter(|g| !g.is_empty()) {
                    parts.push(Part { color: st.color.clone(), opacity: p.opacity, geom: g, gradient: p.stroke_gradient.clone() });
                }
            }
        }
        _ => {}
    }
    parts.retain(|x| !x.geom.is_empty() && x.opacity > 0.0);
    let rc = Rc::new(parts);
    let _ = it.parts.set(rc.clone());
    rc
}

// ---------------------------------------------------------------- measuring

/// The box round the outer rings of an area, or None for nothing.
pub fn geom_box(g: &Geom) -> Option<BBox> {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for poly in g {
        if let Some(ring) = poly.first() {
            for &[x, y] in ring {
                if x < x0 {
                    x0 = x;
                }
                if x > x1 {
                    x1 = x;
                }
                if y < y0 {
                    y0 = y;
                }
                if y > y1 {
                    y1 = y;
                }
            }
        }
    }
    if x0 == f64::INFINITY { None } else { Some(BBox { x0, y0, x1, y1 }) }
}

/// Signed area of a ring.
pub fn ring_area(r: &[Pair]) -> f64 {
    let mut a = 0.0;
    if r.is_empty() {
        return a / 2.0;
    }
    let mut j = r.len() - 1;
    for i in 0..r.len() {
        a += r[j][0] * r[i][1] - r[i][0] * r[j][1];
        j = i;
    }
    a / 2.0
}

/// Area covered (holes taken out), in square document pixels.
pub fn geom_area(g: &Geom) -> f64 {
    let mut a = 0.0;
    for poly in g {
        for (i, ring) in poly.iter().enumerate() {
            a += ring_area(ring).abs() * if i == 0 { 1.0 } else { -1.0 };
        }
    }
    a
}

/// The box a shape paints in, or None when it paints nothing.
pub fn shape_box(it: &Item, env: &mut Env) -> Option<BBox> {
    if let Some(b) = it.bbox.get() {
        return *b;
    }
    let mut b: Option<BBox> = None;
    for p in shape_parts(it, env).iter() {
        if let Some(pb) = geom_box(&p.geom) {
            b = Some(match b {
                Some(b) => BBox { x0: b.x0.min(pb.x0), y0: b.y0.min(pb.y0), x1: b.x1.max(pb.x1), y1: b.y1.max(pb.y1) },
                None => pb,
            });
        }
    }
    let _ = it.bbox.set(b);
    b
}

/// Do two boxes touch or overlap? Nothing overlaps nothing.
pub fn overlaps(a: Option<BBox>, b: Option<BBox>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1,
        _ => false,
    }
}

// ---------------------------------------------------------------- polygons back to shapes

fn simplify_ring(r: &[Pair]) -> Vec<Pair> {
    // polygon-clipping repeats the first point at the end, which suits the open-polyline simplifier.
    let mut closed: Vec<Pair> = r.to_vec();
    if !(r[0][0] == r[r.len() - 1][0] && r[0][1] == r[r.len() - 1][1]) {
        closed.push(r[0]);
    }
    let pts: Vec<V> = closed.iter().map(|&[x, y]| V { x, y }).collect();
    let mut s = rdp(&pts, SIMPLIFY);
    s.pop();
    s.iter().map(|p| [p.x, p.y]).collect()
}

fn plain_path(pts: &[Pair]) -> SubPath {
    crate::bezier::sub_path(pts.iter().map(|&[x, y]| crate::bezier::path_point(x, y)).collect(), true)
}

/// A fill made from a name, paths, colour and opacity, with nothing else set.
pub fn new_fill(id: Id, paths: Vec<SubPath>, color: Color, opacity: f64) -> FillShape {
    FillShape { id, origin: None, group: None, ext: None, repeat: None, effects: None, paths, color, opacity, gradient: None, rest: Default::default() }
}

/// One fill per separate piece. The first piece can keep an existing id, so selections hold on to it.
pub fn geom_to_fills(g: &Geom, color: &str, opacity: f64, keep_id: Option<&str>, gradient: Option<&Gradient>, env: &mut Env) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for poly in g {
        if poly.is_empty() || ring_area(&poly[0]).abs() < MIN_AREA {
            continue;
        }
        let mut paths: Vec<SubPath> = Vec::new();
        for ring in poly {
            if ring.len() < 4 || ring_area(ring).abs() < MIN_AREA {
                continue;
            }
            let s = simplify_ring(ring);
            if s.len() >= 3 {
                paths.push(plain_path(&s));
            }
        }
        if paths.is_empty() {
            continue;
        }
        let id = match keep_id.filter(|k| !k.is_empty()) {
            Some(k) if out.is_empty() => k.to_string(),
            _ => env.uid("f"),
        };
        let mut shape = new_fill(id, paths, color.to_string(), opacity);
        if let Some(gr) = gradient {
            shape.gradient = Some(gr.clone());
        }
        // The exact polygon is already known, so measuring the new shape later costs nothing.
        let part = Part { color: color.to_string(), opacity, geom: vec![poly.clone()], gradient: gradient.cloned() };
        out.push(item_with_parts(Shape::Fill(shape), vec![part]));
    }
    out
}

// ---------------------------------------------------------------- merging

/// Shapes that take part in merging: anything not in a group, and not holding an effect.
pub fn mergeable(s: &Shape) -> bool {
    shape_group(s).is_none_or(|g| g.is_empty()) && !has_effects(s) && !matches!(s, Shape::Instance(_) | Shape::Text(_) | Shape::Particles(_))
}

// A gradient is its own paint: it only joins the very same gradient.
fn key_of(color: &str, opacity: f64, gradient: Option<&Gradient>) -> String {
    format!("{}@{}{}", color.to_lowercase(), js::num_to_string(opacity), if gradient.is_some() { format!("/{}", gradient_key(gradient)) } else { String::new() })
}

fn fill_key(s: &FillShape) -> String {
    key_of(&s.color, s.opacity, s.gradient.as_ref())
}

fn as_fill(it: &Item) -> Option<&FillShape> {
    match &it.shape {
        Shape::Fill(f) => Some(f),
        _ => None,
    }
}

/// A shape as non-overlapping fills (a path's outline cuts its own fill when they differ in colour).
pub fn explode(it: &Item, env: &mut Env) -> Vec<Item> {
    if as_fill(it).is_some() && shape_group(&it.shape).is_none_or(|g| g.is_empty()) {
        return vec![it.clone()];
    }
    let mut plain = it.shape.clone();
    clear_group(&mut plain);
    // Same parts as the original, so the cached outline carries over.
    let parts = shape_parts(it, env);
    let plain = item_with_parts(plain, (*parts).clone());
    let r = merge_shapes(&[], &[plain], &MergeOptions::default(), env);
    let mut fills = r.shapes;
    if !fills.is_empty() {
        let mut s = fills[0].shape.clone();
        set_shape_id(&mut s, shape_id(&it.shape).to_string());
        fills[0] = item(s);
    }
    fills
}

/// Turns ungrouped strokes and paths that reach into `bx` into fills, in place.
fn explode_near(list: Vec<Item>, bx: Option<BBox>, env: &mut Env) -> Vec<Item> {
    let mut any = false;
    for s in &list {
        if !matches!(s.shape, Shape::Fill(_)) && mergeable(&s.shape) && overlaps(shape_box(s, env), bx) {
            any = true;
            break;
        }
    }
    if !any {
        return list;
    }
    let mut out: Vec<Item> = Vec::new();
    for s in list {
        if !matches!(s.shape, Shape::Fill(_)) && mergeable(&s.shape) && overlaps(shape_box(&s, env), bx) {
            out.extend(explode(&s, env));
        } else {
            out.push(s);
        }
    }
    out
}

/// What merging is asked to do.
#[derive(Debug, Clone, Default)]
pub struct MergeOptions {
    /// Paint goes underneath: it only covers empty ground and joins its own colour (the paint bucket).
    pub under: bool,
    /// Where joined paint goes in the list when nothing of its colour is there (default: on top, or 0 when under).
    pub at: Option<f64>,
}

/// What merging gives back.
pub struct MergeResult {
    /// The new list.
    pub shapes: Vec<Item>,
    /// Ids of the shapes holding the new paint.
    pub added: Vec<Id>,
}

/// An insertion-ordered set of ids.
#[derive(Default)]
struct IdSet {
    order: Vec<Id>,
    seen: HashSet<Id>,
}
impl IdSet {
    fn add(&mut self, id: &str) {
        if self.seen.insert(id.to_string()) {
            self.order.push(id.to_string());
        }
    }
}

fn first_geom(it: &Item, env: &mut Env) -> Geom {
    shape_parts(it, env).first().map(|p| p.geom.clone()).unwrap_or_default()
}

fn merge_part(list: Vec<Item>, part: &Part, opts: &MergeOptions, added: &mut IdSet, env: &mut Env) -> Vec<Item> {
    let Some(bx) = geom_box(&part.geom) else { return list };
    let list = explode_near(list, Some(bx), env);
    let key = key_of(&part.color, part.opacity, part.gradient.as_ref());
    let mut g: Geom = part.geom.clone();

    if opts.under {
        let mut others: Vec<Geom> = Vec::new();
        for s in &list {
            if mergeable(&s.shape) && as_fill(s).is_some_and(|f| fill_key(f) != key) && overlaps(shape_box(s, env), Some(bx)) {
                others.push(first_geom(s, env));
            }
        }
        if !others.is_empty() {
            g = difference(&g, &others).unwrap_or(g);
        }
        if g.is_empty() {
            return list;
        }
    }

    let mut out: Vec<Item> = Vec::new();
    let mut acc = g.clone();
    let mut slot: i64 = -1;
    let mut keep: Option<Id> = None;
    for s in list {
        let fill = as_fill(&s);
        if !mergeable(&s.shape) || fill.is_none() || !overlaps(shape_box(&s, env), Some(bx)) {
            out.push(s);
            continue;
        }
        let f = fill.unwrap();
        let sg = first_geom(&s, env);
        if fill_key(f) == key {
            // Joins only if it touches: the union then has fewer pieces than the two had apart.
            let u = union(&acc, &[sg.clone()]);
            if let Some(u) = u.filter(|u| u.len() < acc.len() + sg.len()) {
                acc = u;
                if slot < 0 {
                    slot = out.len() as i64;
                }
                if keep.is_none() {
                    keep = Some(f.id.clone());
                }
                continue;
            }
            out.push(s);
            continue;
        }
        if opts.under {
            out.push(s);
            continue;
        }
        // A different colour: cut out what the new paint covers, if it covers anything.
        let hit = intersection(&sg, &[g.clone()]);
        if hit.as_ref().is_none_or(|h| geom_area(h) < MIN_AREA / 4.0) {
            out.push(s);
            continue;
        }
        let Some(left) = difference(&sg, &[g.clone()]) else {
            out.push(s);
            continue;
        };
        let (color, opacity, id, gradient) = (f.color.clone(), f.opacity, f.id.clone(), f.gradient.clone());
        out.extend(geom_to_fills(&left, &color, opacity, Some(&id), gradient.as_ref(), env));
    }
    let fills = geom_to_fills(&acc, &part.color, part.opacity, keep.as_deref(), part.gradient.as_ref(), env);
    for f in &fills {
        added.add(shape_id(&f.shape));
    }
    let at: f64 = if slot >= 0 {
        slot as f64
    } else if let Some(a) = opts.at {
        js::min(js::max(0.0, a), out.len() as f64)
    } else if opts.under {
        0.0
    } else {
        out.len() as f64
    };
    // `at` was an index into the list before cut pieces came and went; clamp keeps it in range.
    let at = (js::min(at, out.len() as f64)) as usize;
    out.splice(at..at, fills);
    out
}

/// Adds shapes to a drawing's shapes the merge way. Grouped shapes go on top untouched. Everything else becomes fills
/// that join the same colour and cut other colours (or, `under`, only fill empty ground).
pub fn merge_shapes(shapes: &[Item], incoming: &[Item], opts: &MergeOptions, env: &mut Env) -> MergeResult {
    let mut list: Vec<Item> = shapes.to_vec();
    let mut added = IdSet::default();
    for s in incoming {
        if !mergeable(&s.shape) {
            list.push(s.clone());
            added.add(shape_id(&s.shape));
            continue;
        }
        let parts = shape_parts(s, env);
        for p in parts.iter() {
            // A path's outline lands on its own fill; the fill was "new" a moment ago, but the outline must still cut it.
            list = merge_part(list, p, opts, &mut added, env);
        }
    }
    let ids: HashSet<&str> = list.iter().map(|s| shape_id(&s.shape)).collect();
    let added: Vec<Id> = added.order.iter().filter(|id| ids.contains(id.as_str())).cloned().collect();
    MergeResult { shapes: list, added }
}

fn same_items(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Rc::ptr_eq(x, y))
}

/// Takes an area out of every ungrouped shape it covers (the eraser in merge drawing).
pub fn erase_area(shapes: &[Item], area: &Geom, env: &mut Env) -> (Vec<Item>, bool) {
    let Some(bx) = geom_box(area) else { return (shapes.to_vec(), false) };
    let list = explode_near(shapes.to_vec(), Some(bx), env);
    let mut changed = !same_items(&list, shapes);
    let mut out: Vec<Item> = Vec::new();
    for s in list {
        let Some(f) = as_fill(&s) else {
            out.push(s);
            continue;
        };
        if !mergeable(&s.shape) || !overlaps(shape_box(&s, env), Some(bx)) {
            out.push(s);
            continue;
        }
        let sg = first_geom(&s, env);
        let hit = intersection(&sg, &[area.clone()]);
        if hit.as_ref().is_none_or(|h| h.is_empty()) {
            out.push(s);
            continue;
        }
        let Some(left) = difference(&sg, &[area.clone()]) else {
            out.push(s);
            continue;
        };
        changed = true;
        let (color, opacity, id, gradient) = (f.color.clone(), f.opacity, f.id.clone(), f.gradient.clone());
        out.extend(geom_to_fills(&left, &color, opacity, Some(&id), gradient.as_ref(), env));
    }
    (out, changed)
}

/// Shapes that can be rubbed out in part: lines, fills and outlined shapes (grouped ones too).
pub fn rubbable(s: &Shape) -> bool {
    matches!(s, Shape::Stroke(_) | Shape::Fill(_) | Shape::Path(_))
}

/// A box that surely holds everything the shape paints, worked out from its raw points alone. Generous on purpose.
fn loose_box(it: &Item) -> Option<BBox> {
    if let Some(b) = it.loose.get() {
        return *b;
    }
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    let mut add = |x: f64, y: f64| {
        if x < x0 {
            x0 = x;
        }
        if x > x1 {
            x1 = x;
        }
        if y < y0 {
            y0 = y;
        }
        if y > y1 {
            y1 = y;
        }
    };
    let mut pad = 0.0;
    let paths_of = |paths: &[SubPath], add: &mut dyn FnMut(f64, f64)| {
        for sp in paths {
            for p in points_of(sp) {
                add(p.x, p.y);
                if let Some(c) = &p.c1 {
                    add(c.x, c.y);
                }
                if let Some(c) = &p.c2 {
                    add(c.x, c.y);
                }
            }
        }
    };
    match &it.shape {
        Shape::Stroke(s) => {
            if let Points::Objects(pts) = &s.points {
                for p in pts {
                    add(p.x, p.y);
                }
            }
            pad = s.brush.size * 2.0 + 4.0;
        }
        Shape::Fill(s) => paths_of(&s.paths, &mut add),
        Shape::Path(s) => {
            paths_of(&s.paths, &mut add);
            // A miter join can reach well past the line's width.
            if let Some(st) = &s.stroke {
                pad = st.width * 6.0 + 4.0;
            }
        }
        _ => {}
    }
    let b = if x0 == f64::INFINITY { None } else { Some(BBox { x0: x0 - pad, y0: y0 - pad, x1: x1 + pad, y1: y1 + pad }) };
    let _ = it.loose.set(b);
    b
}

fn push_pieces(out: &mut Vec<Item>, g: &Geom, p: &Part, from: &Shape, lineage: &str, first: bool, env: &mut Env) -> usize {
    let mut fills = geom_to_fills(g, &p.color, p.opacity, if first { Some(shape_id(from)) } else { None }, p.gradient.as_ref(), env);
    let n = fills.len();
    for (i, f) in fills.iter_mut().enumerate() {
        // The piece that keeps the id also keeps what the shape had: its lineage, group and where it sat.
        let inner = Rc::get_mut(f).expect("a fresh fill is not shared");
        let Shape::Fill(fs) = &mut inner.shape else { continue };
        if truthy_str(shape_origin(from).map(|s| s.as_str())) || !(first && i == 0) {
            fs.origin = Some(lineage.to_string());
        }
        if let Some(g) = shape_group(from).filter(|g| !g.is_empty()) {
            fs.group = Some(g.clone());
        }
        // A rubbed shape keeps its effects: every piece wears them.
        if has_effects(from) {
            fs.effects = clone_effects(shape_effects(from));
        }
    }
    out.extend(fills);
    n
}

/// The eraser in object drawing: takes `area` out of the lines and shapes it touches and leaves every other shape
/// exactly as it was (the same object). A shape the area cuts becomes plain fills, one per separate piece.
pub fn erase_bits(shapes: &[Item], area: &Geom, env: &mut Env) -> (Vec<Item>, bool) {
    let Some(bx) = geom_box(area) else { return (shapes.to_vec(), false) };
    let mut changed = false;
    let mut out: Vec<Item> = Vec::new();
    for s in shapes {
        if !rubbable(&s.shape) || !overlaps(loose_box(s), Some(bx)) || !overlaps(shape_box(s, env), Some(bx)) {
            out.push(s.clone());
            continue;
        }
        let parts = shape_parts(s, env);
        let cut: Vec<Option<Geom>> = parts.iter().map(|p| if overlaps(geom_box(&p.geom), Some(bx)) { intersection(&p.geom, &[area.clone()]) } else { Some(Vec::new()) }).collect();
        // A failed clip (None) counts as a miss, so the shape stays as it is.
        if !cut.iter().any(|c| c.as_ref().is_some_and(|c| !c.is_empty())) {
            out.push(s.clone());
            continue;
        }
        let lineage: String = shape_origin(&s.shape).cloned().unwrap_or_else(|| shape_id(&s.shape).to_string());
        let mut first = true;
        let mut pieces = 0usize;
        for (i, p) in parts.iter().enumerate() {
            let hit = cut[i].as_ref().is_some_and(|c| !c.is_empty());
            let left = if hit { difference(&p.geom, &[area.clone()]) } else { Some(p.geom.clone()) };
            match left {
                // Could not cut this part: keep it whole rather than losing it.
                None => pieces += push_pieces(&mut out, &p.geom, p, &s.shape, &lineage, first, env),
                Some(l) => pieces += push_pieces(&mut out, &l, p, &s.shape, &lineage, first, env),
            }
            if pieces > 0 {
                first = false;
            }
        }
        changed = true;
    }
    (out, changed)
}

/// Cuts the selected ungrouped shapes along an area, so the part inside can be lifted out. Returns the shapes with
/// each cut one replaced by its outside piece(s) followed by its inside piece(s), and the ids now selected.
pub fn cut_out(shapes: &[Item], selected: &HashSet<Id>, area: &Geom, env: &mut Env) -> (Vec<Item>, Vec<Id>) {
    let mut lifted: Vec<Id> = Vec::new();
    let Some(bx) = geom_box(area) else { return (shapes.to_vec(), lifted) };
    let mut out: Vec<Item> = Vec::new();
    for s in shapes {
        if !selected.contains(shape_id(&s.shape)) || !overlaps(shape_box(s, env), Some(bx)) {
            out.push(s.clone());
            continue;
        }
        if !mergeable(&s.shape) {
            out.push(s.clone());
            lifted.push(shape_id(&s.shape).to_string());
            continue;
        }
        for f in explode(s, env) {
            let sg = first_geom(&f, env);
            let inside = intersection(&sg, &[area.clone()]);
            if inside.as_ref().is_none_or(|i| geom_area(i) < MIN_AREA) {
                out.push(f);
                continue;
            }
            let inside = inside.unwrap();
            let outside = difference(&sg, &[area.clone()]).unwrap_or_default();
            if geom_area(&outside) < MIN_AREA {
                lifted.push(shape_id(&f.shape).to_string());
                out.push(f);
                continue;
            }
            let fs = as_fill(&f).expect("explode gives fills").clone();
            out.extend(geom_to_fills(&outside, &fs.color, fs.opacity, Some(&fs.id), fs.gradient.as_ref(), env));
            let pieces = geom_to_fills(&inside, &fs.color, fs.opacity, None, fs.gradient.as_ref(), env);
            lifted.extend(pieces.iter().map(|p| shape_id(&p.shape).to_string()));
            out.extend(pieces);
        }
    }
    (out, lifted)
}

/// A polygon from points (a lasso or a box), as a geometry.
pub fn polygon_geom(pts: &[(f64, f64)]) -> Geom {
    let ring: Vec<Pair> = pts.iter().map(|p| [q(p.0), q(p.1)]).collect();
    if ring.len() < 3 {
        return Vec::new();
    }
    union(&vec![vec![ring]], &[]).unwrap_or_default()
}

/// The area an eraser of `radius` sweeps between two points.
pub fn sweep_geom(a: (f64, f64), b: (f64, f64), radius: f64) -> Geom {
    if js::hypot(b.0 - a.0, b.1 - a.1) < 1e-6 {
        return vec![circle(a.0, a.1, radius)];
    }
    line_area(&[[q(a.0), q(a.1)], [q(b.0), q(b.1)]], false, radius * 2.0, &LineJoin::Round, &LineCap::Round)
}

/// Puts moved shapes back the merge way: the old copies come out of the list, and the moved ones are merged in on top.
/// Grouped shapes are swapped in place instead.
pub fn place_moved(shapes: &[Item], moved: &[Item], env: &mut Env) -> MergeResult {
    let mut by_id: HashMap<&str, &Item> = HashMap::new();
    for m in moved {
        by_id.insert(shape_id(&m.shape), m);
    }
    let mut rest: Vec<Item> = Vec::new();
    let mut loose: Vec<Item> = Vec::new();
    let mut kept: Vec<Id> = Vec::new();
    for s in shapes {
        match by_id.get(shape_id(&s.shape)) {
            None => rest.push(s.clone()),
            Some(m) if !mergeable(&m.shape) => {
                rest.push((*m).clone());
                kept.push(shape_id(&m.shape).to_string());
            }
            Some(m) => loose.push((*m).clone()),
        }
    }
    let r = merge_shapes(&rest, &loose, &MergeOptions::default(), env);
    kept.extend(r.added);
    MergeResult { shapes: r.shapes, added: kept }
}

// ---------------------------------------------------------------- lasso tests

/// True when the shape paints anywhere inside the area (a lasso): any overlap counts.
pub fn shape_touches_area(s: &Item, area: &Geom, env: &mut Env) -> bool {
    let ab = geom_box(area);
    if ab.is_none() || !overlaps(shape_box(s, env), ab) {
        return false;
    }
    for p in shape_parts(s, env).iter() {
        if let Some(g) = intersection(&p.geom, &[area.clone()]) {
            if geom_area(&g) >= MIN_AREA / 4.0 {
                return true;
            }
        }
    }
    false
}

/// True when everything the shape paints is inside the area (nothing pokes out).
pub fn shape_inside_area(s: &Item, area: &Geom, env: &mut Env) -> bool {
    for p in shape_parts(s, env).iter() {
        if let Some(g) = difference(&p.geom, &[area.clone()]) {
            if geom_area(&g) >= MIN_AREA {
                return false;
            }
        }
    }
    true
}
