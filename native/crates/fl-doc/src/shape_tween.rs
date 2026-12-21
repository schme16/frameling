//! Shape tweens: morphing one key's drawing into the next one's (`src/core/shape-tween.ts`). Pure functions on the plain
//! document.
//!
//! Shapes pair up by their order in the drawing. Each pair is turned into matching outlines once (a "plan"), which the
//! in-betweens then just blend:
//! - Outlines become rings of cubic segments. The one with fewer segments has its longest ones split until both have the
//!   same number, then the start point and direction are picked so the points travel the shortest way.
//! - Shape hints pin points: the point nearest `from` on the start drawing goes to the point nearest `to` on the end one.
//!   Each stretch between two hints is matched on its own, so hints untwist a morph.
//! - Different numbers of holes or pieces: a spare piece shrinks away to its middle (or grows from it).
//! - Brush strokes morph with strokes (point by point). A stroke meeting a filled shape morphs as its outline.
//! - Colours, see-through, line widths and symbol copies blend too.
//! - Text pairs with text and particle emitters with emitters (in order): position, turn, size, colour and see-through
//!   blend. A spare one fades out (or in). Things that can't blend (the words, how many particles) are listed by
//!   `morph_notes`.
//!
//! The TypeScript keeps each pair of drawings' plans in a cache; here they are made each time (the caller can keep them).

use serde_json::Value;

use fl_geom::js::{hypot, max, min, round};

use crate::gradient::blend_gradient;
use crate::jv::{self, f, f_or, lerp, list, num, obj, s, with, without};
use crate::symbols::Tf;

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

/// One cubic segment: a to d, with controls b and c.
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub a: P,
    pub b: P,
    pub c: P,
    pub d: P,
    /// Set on the segment that starts at a hint's point.
    pub hint: Option<String>,
}

impl Seg {
    /// A segment read from a value (`{ a, b, c, d, hint? }`).
    pub fn of(v: &Value) -> Seg {
        Seg { a: pt(&v["a"]), b: pt(&v["b"]), c: pt(&v["c"]), d: pt(&v["d"]), hint: s(v, "hint").map(str::to_string) }
    }

    /// As a value.
    pub fn to_value(&self) -> Value {
        let mut o = obj(vec![("a", xy_value(self.a)), ("b", xy_value(self.b)), ("c", xy_value(self.c)), ("d", xy_value(self.d))]);
        if let Some(h) = &self.hint {
            o = with(&o, "hint", Value::String(h.clone()));
        }
        o
    }
}

impl RingPair {
    /// As a value (`{ from, to, closed }`).
    pub fn to_value(&self) -> Value {
        obj(vec![("from", Value::Array(self.from.iter().map(Seg::to_value).collect())), ("to", Value::Array(self.to.iter().map(Seg::to_value).collect())), ("closed", Value::Bool(self.closed))])
    }
}

fn seg(a: P, b: P, c: P, d: P) -> Seg {
    Seg { a, b, c, d, hint: None }
}

/// A matched pair of rings with the same number of segments.
#[derive(Debug, Clone, PartialEq)]
pub struct RingPair {
    pub from: Vec<Seg>,
    pub to: Vec<Seg>,
    pub closed: bool,
}

/// A shape hint: a point on the start drawing pinned to a point on the end one.
#[derive(Debug, Clone, PartialEq)]
pub struct Hint {
    pub id: String,
    pub from: P,
    pub to: P,
}

impl Hint {
    /// Hints read from a tween's `hints` list.
    pub fn list_of(v: Option<&Value>) -> Vec<Hint> {
        v.and_then(Value::as_array)
            .map(|a| a.iter().map(|h| Hint { id: s(h, "id").unwrap_or("").to_string(), from: pt(&h["from"]), to: pt(&h["to"]) }).collect())
            .unwrap_or_default()
    }
}

fn pt(v: &Value) -> P {
    P { x: f(v, "x"), y: f(v, "y") }
}

fn lp(p: P, q: P, t: f64) -> P {
    P { x: lerp(p.x, q.x, t), y: lerp(p.y, q.y, t) }
}

fn d2(p: P, q: P) -> f64 {
    let (dx, dy) = (p.x - q.x, p.y - q.y);
    dx * dx + dy * dy
}

fn clamp01(v: f64) -> f64 {
    max(0.0, min(1.0, v))
}

// ---------------------------------------------------------------- colours

fn parse_hex(c: Option<&str>) -> Option<[f64; 4]> {
    let c = c.filter(|c| !c.is_empty())?;
    let h = c.replacen('#', "", 1);
    let v: String = if h.chars().count() == 3 || h.chars().count() == 4 { h.chars().flat_map(|x| [x, x]).collect() } else { h };
    let ok = (v.len() == 6 || v.len() == 8) && v.bytes().all(|b| b.is_ascii_hexdigit());
    if !ok {
        return None;
    }
    let n = |i: usize| i64::from_str_radix(&v[i..i + 2], 16).unwrap_or(0) as f64;
    Some([n(0), n(2), n(4), if v.len() == 8 { n(6) } else { 255.0 }])
}

fn hex2(n: f64) -> String {
    crate::gradient::h2(n)
}

/// `mixColors`: blends two colours, alpha included. A missing colour (no fill) counts as the other one fully see-through,
/// so a fill fades in or out instead of flashing black. None when the blend is nothing.
pub fn mix_colors(a: Option<&str>, b: Option<&str>, t: f64) -> Option<String> {
    let x = parse_hex(a);
    let y = parse_hex(b);
    if x.is_none() && y.is_none() {
        return None;
    }
    let p = x.unwrap_or_else(|| { let y = y.unwrap(); [y[0], y[1], y[2], 0.0] });
    let q = y.unwrap_or_else(|| { let x = x.unwrap(); [x[0], x[1], x[2], 0.0] });
    let u = clamp01(t);
    let m: Vec<f64> = (0..4).map(|i| lerp(p[i], q[i], u)).collect();
    if m[3] <= 0.5 {
        return None;
    }
    Some(format!("#{}{}{}{}", hex2(m[0]), hex2(m[1]), hex2(m[2]), if round(m[3]) >= 255.0 { String::new() } else { hex2(m[3]) }))
}

fn color_str(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// A colour field as a value: the string, or null.
fn color_value(c: Option<String>) -> Value {
    c.map_or(Value::Null, Value::String)
}

// ---------------------------------------------------------------- outlines as rings of cubics

fn line_seg(a: P, d: P) -> Seg {
    seg(a, lp(a, d, 1.0 / 3.0), lp(a, d, 2.0 / 3.0), d)
}

fn path_point(p: &Value) -> P {
    pt(p)
}

fn ctrl(p: &Value, k: &str) -> Option<P> {
    p.get(k).filter(|c| jv::truthy(Some(c))).map(pt)
}

/// `toSegs`: a subpath as cubic segments. Closed ones get their closing segment.
pub fn to_segs(sp: &Value) -> Vec<Seg> {
    let pts = list(sp, "points");
    let mk = |from: &Value, to: &Value| -> Seg {
        match (ctrl(to, "c1"), ctrl(to, "c2")) {
            (Some(c1), Some(c2)) => seg(path_point(from), c1, c2, path_point(to)),
            _ => line_seg(path_point(from), path_point(to)),
        }
    };
    let mut out = Vec::new();
    for i in 1..pts.len() {
        out.push(mk(&pts[i - 1], &pts[i]));
    }
    if jv::has(sp, "closed") && pts.len() > 1 {
        out.push(mk(&pts[pts.len() - 1], &pts[0]));
    }
    out
}

fn xy_value(p: P) -> Value {
    jv::xy(p.x, p.y)
}

fn seg_point(sg: &Seg) -> Value {
    obj(vec![("x", num(sg.d.x)), ("y", num(sg.d.y)), ("c1", xy_value(sg.b)), ("c2", xy_value(sg.c))])
}

/// `fromSegs`: rings back to a subpath.
pub fn from_segs(segs: &[Seg], closed: bool) -> Value {
    let closed_v = Value::Bool(closed);
    if segs.is_empty() {
        return obj(vec![("points", Value::Array(Vec::new())), ("closed", closed_v)]);
    }
    if closed {
        let last = &segs[segs.len() - 1];
        let mut pts = vec![seg_point(last)];
        pts.extend(segs[..segs.len() - 1].iter().map(seg_point));
        return obj(vec![("points", Value::Array(pts)), ("closed", closed_v)]);
    }
    let mut pts = vec![jv::xy(segs[0].a.x, segs[0].a.y)];
    pts.extend(segs.iter().map(seg_point));
    obj(vec![("points", Value::Array(pts)), ("closed", closed_v)])
}

fn split_seg(sg: &Seg, t: f64) -> (Seg, Seg) {
    let ab = lp(sg.a, sg.b, t);
    let bc = lp(sg.b, sg.c, t);
    let cd = lp(sg.c, sg.d, t);
    let abc = lp(ab, bc, t);
    let bcd = lp(bc, cd, t);
    let m = lp(abc, bcd, t);
    (Seg { a: sg.a, b: ab, c: abc, d: m, hint: sg.hint.clone() }, seg(m, bcd, cd, sg.d))
}

fn seg_len(sg: &Seg) -> f64 {
    d2(sg.a, sg.b).sqrt() + d2(sg.b, sg.c).sqrt() + d2(sg.c, sg.d).sqrt()
}

/// Splits the longest segments until there are `n` (never fewer than now).
fn grow_to(segs: &[Seg], n: usize) -> Vec<Seg> {
    if segs.is_empty() {
        return Vec::new();
    }
    let mut out = segs.to_vec();
    while out.len() < n {
        let mut k = 0;
        let mut best = -1.0;
        for (i, sg) in out.iter().enumerate() {
            let l = seg_len(sg);
            if l > best {
                best = l;
                k = i;
            }
        }
        let (x, y) = split_seg(&out[k], 0.5);
        out.splice(k..k + 1, [x, y]);
    }
    out
}

fn point_at(sg: &Seg, t: f64) -> P {
    let u = 1.0 - t;
    P {
        x: u * u * u * sg.a.x + 3.0 * u * u * t * sg.b.x + 3.0 * u * t * t * sg.c.x + t * t * t * sg.d.x,
        y: u * u * u * sg.a.y + 3.0 * u * u * t * sg.b.y + 3.0 * u * t * t * sg.c.y + t * t * t * sg.d.y,
    }
}

struct Nearest {
    i: usize,
    t: f64,
    dist: f64,
}

/// The segment and position along it nearest to `p`.
fn nearest_on(segs: &[Seg], p: P) -> Nearest {
    let mut best = Nearest { i: 0, t: 0.0, dist: f64::INFINITY };
    for (i, sg) in segs.iter().enumerate() {
        for k in 0..=24 {
            let t = k as f64 / 24.0;
            let q = point_at(sg, t);
            let dd = d2(p, q);
            if dd < best.dist {
                best = Nearest { i, t, dist: dd };
            }
        }
    }
    // Refine around the best sample.
    let (i, mut t) = (best.i, best.t);
    let mut step = 1.0 / 48.0;
    for _ in 0..12 {
        for cand in [t - step, t + step] {
            if cand < 0.0 || cand > 1.0 {
                continue;
            }
            let dd = d2(p, point_at(&segs[i], cand));
            if dd < best.dist {
                t = cand;
                best = Nearest { i, t: cand, dist: dd };
            }
        }
        step /= 2.0;
    }
    best
}

/// Puts a hint mark on the ring at the point nearest `p` (splitting a segment if needed).
fn mark_hint(segs: &mut Vec<Seg>, p: P, id: &str) {
    let n = nearest_on(segs, p);
    if n.t < 1e-3 {
        segs[n.i].hint = Some(id.to_string());
    } else if n.t > 1.0 - 1e-3 {
        let j = (n.i + 1) % segs.len();
        segs[j].hint = Some(id.to_string());
    } else {
        let (x, mut y) = split_seg(&segs[n.i], n.t);
        y.hint = Some(id.to_string());
        segs.splice(n.i..n.i + 1, [x, y]);
    }
}

fn reverse_ring(segs: &[Seg]) -> Vec<Seg> {
    // Each segment flips, and a hint stays on the segment that now starts at its point.
    let mut out: Vec<Seg> = segs.iter().map(|s| seg(s.d, s.c, s.b, s.a)).rev().collect();
    let n = segs.len();
    for (i, sg) in segs.iter().enumerate() {
        let Some(h) = &sg.hint else { continue };
        // The point segs[i].a is now the end of reversed segment (n-1-i), so the start of the one after it.
        let k = (n - i) % n;
        out[k].hint = Some(h.clone());
    }
    out
}

fn rotate(arr: &[Seg], k: usize) -> Vec<Seg> {
    let k = k.min(arr.len());
    arr[k..].iter().chain(arr[..k].iter()).cloned().collect()
}

fn centroid(segs: &[Seg]) -> P {
    if segs.is_empty() {
        return P { x: 0.0, y: 0.0 };
    }
    let (mut x, mut y) = (0.0, 0.0);
    for sg in segs {
        x += sg.a.x;
        y += sg.a.y;
    }
    P { x: x / segs.len() as f64, y: y / segs.len() as f64 }
}

/// Sum of squared distances between matching points (both rings moved to their middles first).
fn cost(a: &[Seg], b: &[Seg], k: usize) -> f64 {
    let ca = centroid(a);
    let cb = centroid(b);
    let n = a.len();
    let mut s = 0.0;
    for i in 0..n {
        let p = a[i].a;
        let q = b[(i + k) % n].a;
        let (dx, dy) = (p.x - ca.x - (q.x - cb.x), p.y - ca.y - (q.y - cb.y));
        s += dx * dx + dy * dy;
    }
    s
}

/// Matches two closed rings with no hints: same count, best start point and direction.
fn match_free(a: &[Seg], b: &[Seg]) -> (Vec<Seg>, Vec<Seg>) {
    let n = a.len().max(b.len());
    let a2 = grow_to(a, n);
    let b0 = grow_to(b, n);
    let mut best_cost = f64::INFINITY;
    let mut best_ring = b0.clone();
    for bb in [b0.clone(), reverse_ring(&b0)] {
        for k in 0..n {
            let c = cost(&a2, &bb, k);
            if c < best_cost {
                best_cost = c;
                best_ring = rotate(&bb, k);
            }
        }
    }
    (a2, best_ring)
}

/// Matches two open lines: same count, either way round.
fn match_open(a: &[Seg], b: &[Seg]) -> (Vec<Seg>, Vec<Seg>) {
    let n = a.len().max(b.len());
    let a2 = grow_to(a, n);
    let b2 = grow_to(b, n);
    let r = reverse_ring(&b2);
    let c = |x: &[Seg]| x.iter().enumerate().fold(0.0, |s, (i, sg)| s + d2(sg.a, a2[i].a) + d2(sg.d, a2[i].d));
    if c(&r) < c(&b2) { (a2, r) } else { (a2, b2) }
}

fn idx_of(r: &[Seg], id: &str) -> Option<usize> {
    r.iter().position(|s| s.hint.as_deref() == Some(id))
}

/// Matches two closed rings that carry the same hints: stretch by stretch between them.
fn match_hinted(a: &[Seg], b: &[Seg], order: &[String]) -> (Vec<Seg>, Vec<Seg>) {
    // The ring b, turned so its hints come in the same order as a's (flipping it if that's what it takes).
    let in_order = |r: &[Seg]| {
        let pos: Vec<f64> = order.iter().map(|id| idx_of(r, id).map_or(-1.0, |i| i as f64)).collect();
        let start = pos[0];
        let len = r.len() as f64;
        let rel: Vec<f64> = pos.iter().map(|p| (p - start + len) % len).collect();
        rel.iter().enumerate().all(|(i, v)| i == 0 || *v > rel[i - 1])
    };
    let mut bb = b.to_vec();
    if order.len() > 1 && !in_order(&bb) && in_order(&reverse_ring(&bb)) {
        bb = reverse_ring(&bb);
    }
    let aa = rotate(a, idx_of(a, &order[0]).unwrap_or(0));
    let bb = rotate(&bb, idx_of(&bb, &order[0]).unwrap_or(0));
    let cuts_a: Vec<usize> = order.iter().map(|id| idx_of(&aa, id).unwrap_or(0)).collect();
    let cuts_b: Vec<usize> = order.iter().map(|id| idx_of(&bb, id).unwrap_or(0)).collect();
    let (mut out_a, mut out_b) = (Vec::new(), Vec::new());
    let slice = |r: &[Seg], from: usize, to: usize| -> Vec<Seg> { if from < to && from <= r.len() { r[from..to.min(r.len())].to_vec() } else { Vec::new() } };
    for h in 0..order.len() {
        let sa = slice(&aa, cuts_a[h], if h + 1 < order.len() { cuts_a[h + 1] } else { aa.len() });
        let sb = slice(&bb, cuts_b[h], if h + 1 < order.len() { cuts_b[h + 1] } else { bb.len() });
        let n = sa.len().max(sb.len()).max(1);
        out_a.extend(grow_to(&sa, n));
        out_b.extend(grow_to(&sb, n));
    }
    (out_a, out_b)
}

/// A ring of `n` segments all sitting on one point (a piece that shrinks away or grows from nothing).
fn point_ring(p: P, n: usize) -> Vec<Seg> {
    (0..n.max(1)).map(|_| seg(p, p, p, p)).collect()
}

struct RingOf {
    segs: Vec<Seg>,
    closed: bool,
}

fn rings_of(paths: &[Value]) -> Vec<RingOf> {
    paths.iter().map(|sp| RingOf { segs: to_segs(sp), closed: jv::has(sp, "closed") }).filter(|r| !r.segs.is_empty()).collect()
}

fn bounds_centre(rings: &[RingOf]) -> P {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for r in rings {
        for sg in &r.segs {
            for p in [sg.a, sg.d] {
                x0 = min(x0, p.x);
                y0 = min(y0, p.y);
                x1 = max(x1, p.x);
                y1 = max(y1, p.y);
            }
        }
    }
    if x0.is_finite() { P { x: (x0 + x1) / 2.0, y: (y0 + y1) / 2.0 } } else { P { x: 0.0, y: 0.0 } }
}

/// `matchOutlines`: pairs and matches the pieces (subpaths) of two outlines. Hints go to the pieces nearest them; pieces
/// pair up with the nearest one on the other side (relative to each outline's middle), and spare pieces shrink to nothing.
pub fn match_outlines(from_paths: &[Value], to_paths: &[Value], hints: &[Hint]) -> Vec<RingPair> {
    let a_rings = rings_of(from_paths);
    let b_rings = rings_of(to_paths);
    let ca = bounds_centre(&a_rings);
    let cb = bounds_centre(&b_rings);
    // Pair pieces greedily, nearest middles first.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut used_a = vec![false; a_rings.len()];
    let mut used_b = vec![false; b_rings.len()];
    let mut cand: Vec<(usize, usize, f64)> = Vec::new();
    for (i, ra) in a_rings.iter().enumerate() {
        for (j, rb) in b_rings.iter().enumerate() {
            let pa = centroid(&ra.segs);
            let pb = centroid(&rb.segs);
            let (dx, dy) = (pa.x - ca.x - (pb.x - cb.x), pa.y - ca.y - (pb.y - cb.y));
            cand.push((i, j, dx * dx + dy * dy + if ra.closed != rb.closed { 1e12 } else { 0.0 }));
        }
    }
    cand.sort_by(|x, y| (x.2 - y.2).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    for (i, j, _) in &cand {
        if used_a[*i] || used_b[*j] {
            continue;
        }
        used_a[*i] = true;
        used_b[*j] = true;
        pairs.push((*i, *j));
    }
    pairs.sort_by_key(|p| p.0);

    // Each hint belongs to the pair whose start piece is nearest its `from` point.
    let mut hints_for: Vec<Vec<&Hint>> = vec![Vec::new(); pairs.len()];
    for h in hints {
        let mut best: Option<usize> = None;
        let mut bd = f64::INFINITY;
        for (k, (i, _)) in pairs.iter().enumerate() {
            let dd = nearest_on(&a_rings[*i].segs, h.from).dist;
            if dd < bd {
                bd = dd;
                best = Some(k);
            }
        }
        if let Some(b) = best {
            hints_for[b].push(h);
        }
    }

    let mut out: Vec<RingPair> = Vec::new();
    for (k, (i, j)) in pairs.iter().enumerate() {
        let closed = a_rings[*i].closed || b_rings[*j].closed;
        let mut a = a_rings[*i].segs.clone();
        let mut b = b_rings[*j].segs.clone();
        let hs: &[&Hint] = if closed { &hints_for[k] } else { &[] };
        if !hs.is_empty() {
            for h in hs {
                mark_hint(&mut a, h.from, &h.id);
                mark_hint(&mut b, h.to, &h.id);
            }
            // Hints in the order they come round the start piece; ones that cross the others are left out.
            let mut order: Vec<String> = hs.iter().map(|h| h.id.clone()).filter(|id| idx_of(&a, id).is_some() && idx_of(&b, id).is_some()).collect();
            order.sort_by_key(|id| idx_of(&a, id).map_or(-1, |i| i as i64));
            let kept = keep_uncrossed(&order, &b);
            if !kept.is_empty() {
                let (ma, mb) = match_hinted(&a, &b, &kept);
                out.push(RingPair { from: ma, to: mb, closed });
                continue;
            }
        }
        let (ma, mb) = if closed { match_free(&a, &b) } else { match_open(&a, &b) };
        out.push(RingPair { from: ma, to: mb, closed });
    }
    // Spare pieces shrink to (or grow from) their own middle, moved along with the rest of the shape.
    for (i, r) in a_rings.iter().enumerate() {
        if used_a[i] {
            continue;
        }
        let c = centroid(&r.segs);
        out.push(RingPair { from: r.segs.clone(), to: point_ring(P { x: c.x + cb.x - ca.x, y: c.y + cb.y - ca.y }, r.segs.len()), closed: r.closed });
    }
    for (j, r) in b_rings.iter().enumerate() {
        if used_b[j] {
            continue;
        }
        let c = centroid(&r.segs);
        out.push(RingPair { from: point_ring(P { x: c.x + ca.x - cb.x, y: c.y + ca.y - cb.y }, r.segs.len()), to: r.segs.clone(), closed: r.closed });
    }
    out
}

/// Indices of a longest strictly increasing run in `seq`.
fn longest_increasing(seq: &[f64]) -> Vec<usize> {
    let mut len = vec![1usize; seq.len()];
    let mut prev: Vec<i64> = vec![-1; seq.len()];
    for i in 0..seq.len() {
        for j in 0..i {
            if seq[j] < seq[i] && len[j] + 1 > len[i] {
                len[i] = len[j] + 1;
                prev[i] = j as i64;
            }
        }
    }
    let top = len.iter().copied().max().unwrap_or(0).max(0);
    let mut k = len.iter().position(|&l| l == top).map_or(-1, |p| p as i64);
    let mut out = Vec::new();
    while k >= 0 {
        out.insert(0, k as usize);
        k = prev[k as usize];
    }
    out
}

/// `keepUncrossed`: the most hints that come round both rings in the same order (either way round on the end one).
pub fn keep_uncrossed(order: &[String], b: &[Seg]) -> Vec<String> {
    if order.len() < 3 {
        return order.to_vec();
    }
    let mut best: Vec<String> = Vec::new();
    for ring in [b.to_vec(), reverse_ring(b)] {
        let pos: Vec<f64> = order.iter().map(|id| idx_of(&ring, id).map_or(-1.0, |i| i as f64)).collect();
        let rl = ring.len() as f64;
        for st in 0..order.len() {
            let ids: Vec<&String> = order[st..].iter().chain(order[..st].iter()).collect();
            let seq: Vec<f64> = (0..ids.len()).map(|k| (pos[(st + k) % order.len()] - pos[st] + rl) % rl).collect();
            let run: Vec<String> = longest_increasing(&seq).into_iter().map(|k| ids[k].clone()).collect();
            if run.len() > best.len() {
                best = run;
            }
        }
    }
    order.iter().filter(|id| best.contains(id)).cloned().collect()
}

fn blend_ring(p: &RingPair, t: f64) -> Value {
    let segs: Vec<Seg> = p.from.iter().enumerate().map(|(i, sg)| {
        let q = &p.to[i];
        seg(lp(sg.a, q.a, t), lp(sg.b, q.b, t), lp(sg.c, q.c, t), lp(sg.d, q.d, t))
    }).collect();
    from_segs(&segs, p.closed)
}

// ---------------------------------------------------------------- strokes

/// A stroke point: where, and how hard the pen pressed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SPoint {
    pub x: f64,
    pub y: f64,
    pub p: f64,
}

fn spoints(sh: &Value) -> Vec<SPoint> {
    list(sh, "points").iter().map(|q| SPoint { x: f(q, "x"), y: f(q, "y"), p: f(q, "p") }).collect()
}

/// `resampleStroke`: points along a stroke at even spacing, `n` of them.
pub fn resample_stroke(points: &[SPoint], n: usize) -> Vec<SPoint> {
    if points.is_empty() {
        return Vec::new();
    }
    if points.len() == 1 || n <= 1 {
        return (0..n.max(1)).map(|_| points[0]).collect();
    }
    let mut acc = vec![0.0];
    for i in 1..points.len() {
        acc.push(acc[i - 1] + hypot(points[i].x - points[i - 1].x, points[i].y - points[i - 1].y));
    }
    let total = *acc.last().unwrap();
    let mut out = Vec::new();
    let mut j = 1;
    for k in 0..n {
        let sv = if total != 0.0 && !total.is_nan() { (k as f64 / (n - 1) as f64) * total } else { 0.0 };
        while j < points.len() - 1 && acc[j] < sv {
            j += 1;
        }
        let sg = { let d = acc[j] - acc[j - 1]; if d == 0.0 || d.is_nan() { 1.0 } else { d } };
        let u = clamp01((sv - acc[j - 1]) / sg);
        let (p, q) = (points[j - 1], points[j]);
        out.push(SPoint { x: lerp(p.x, q.x, u), y: lerp(p.y, q.y, u), p: lerp(p.p, q.p, u) });
    }
    out
}

fn trim_field(trim: Option<fl_format::types::Trim>) -> Option<Value> {
    trim.map(|t| serde_json::to_value(t).unwrap_or(Value::Null))
}

fn trim_of_value(v: Option<&Value>) -> Option<fl_format::types::Trim> {
    v.filter(|v| jv::truthy(Some(v))).and_then(|v| serde_json::from_value(v.clone()).ok())
}

fn lerp_trims(a: Option<&Value>, b: Option<&Value>, t: f64) -> Option<Value> {
    trim_field(fl_geom::trim::lerp_trim(trim_of_value(a).as_ref(), trim_of_value(b).as_ref(), t))
}

fn stroke_as_fill(sh: &Value) -> Value {
    let o: Vec<Value> = crate::shape_geom::typed_stroke(sh).map(|t| fl_geom::outline::stroke_outline(&t)).unwrap_or_default().iter().map(|p| jv::xy(p[0], p[1])).collect();
    let mut out = obj(vec![
        ("id", sh.get("id").cloned().unwrap_or(Value::Null)),
        ("type", "fill".into()),
        ("paths", Value::Array(vec![obj(vec![("points", Value::Array(o)), ("closed", Value::Bool(true))])])),
    ]);
    if let Some(c) = sh.get("color") {
        out = with(&out, "color", c.clone());
    }
    if let Some(c) = sh.get("opacity") {
        out = with(&out, "opacity", c.clone());
    }
    if let Some(g) = sh.get("group").filter(|g| jv::truthy(Some(g))) {
        out = with(&out, "group", g.clone());
    }
    out
}

/// What a fill or path looks like apart from its outline.
#[derive(Debug, Clone)]
struct Style {
    fill: Option<Value>,
    stroke: Option<Value>,
    opacity: f64,
    is_fill: bool,
    group: Option<Value>,
    repeat: Option<Value>,
    fill_gradient: Option<Value>,
    stroke_gradient: Option<Value>,
}

fn cloned(sh: &Value, k: &str) -> Option<Value> {
    sh.get(k).cloned()
}

fn style_of(sh: &Value) -> Style {
    if s(sh, "type") == Some("fill") {
        return Style { fill: cloned(sh, "color"), stroke: Some(Value::Null), opacity: f(sh, "opacity"), is_fill: true, group: cloned(sh, "group"), repeat: cloned(sh, "repeat"), fill_gradient: cloned(sh, "gradient"), stroke_gradient: None };
    }
    Style { fill: cloned(sh, "fill"), stroke: cloned(sh, "stroke"), opacity: f(sh, "opacity"), is_fill: false, group: cloned(sh, "group"), repeat: cloned(sh, "repeat"), fill_gradient: cloned(sh, "fillGradient"), stroke_gradient: cloned(sh, "strokeGradient") }
}

// ---------------------------------------------------------------- plans

enum Plan {
    Area { id: Value, rings: Vec<RingPair>, a: Style, b: Style },
    Stroke { id: Value, from: Value, to: Value, pa: Vec<SPoint>, pb: Vec<SPoint> },
    Instance { a: Value, b: Option<Value> },
    // Text and emitters: a on the start key, b on the end key. A missing one is a spare that fades in or out.
    Text { a: Option<Value>, b: Option<Value> },
    Particles { a: Option<Value>, b: Option<Value> },
}

/// Shapes made of outlines, the ones a shape tween can morph.
fn morphable(sh: &Value) -> bool {
    !matches!(s(sh, "type"), Some("instance") | Some("text") | Some("particles"))
}

/// A shape with nothing left: shrunk to its middle and fully see-through (for spare shapes).
fn vanished(sh: &Value) -> Value {
    match s(sh, "type") {
        Some("instance") => {
            let t = with(&with(&sh["transform"], "scaleX", num(0.001)), "scaleY", num(0.001));
            with(&with(sh, "opacity", num(0.0)), "transform", t)
        }
        Some("text") | Some("particles") => with(sh, "opacity", num(0.0)),
        Some("stroke") => {
            let pts = list(sh, "points");
            let len = pts.len() as f64;
            let (mut cx, mut cy) = (0.0, 0.0);
            for p in pts {
                cx += f(p, "x") / len;
                cy += f(p, "y") / len;
            }
            let moved: Vec<Value> = pts.iter().map(|p| { let mut o = jv::xy(cx, cy); if let Some(pp) = p.get("p") { o = with(&o, "p", pp.clone()); } o }).collect();
            with(&with(sh, "opacity", num(0.0)), "points", Value::Array(moved))
        }
        _ => {
            let c = bounds_centre(&rings_of(list(sh, "paths")));
            let paths: Vec<Value> = list(sh, "paths")
                .iter()
                .map(|sp| {
                    let mut m = serde_json::Map::new();
                    if let Some(cl) = sp.get("closed") {
                        m.insert("closed".into(), cl.clone());
                    }
                    m.insert("points".into(), Value::Array(list(sp, "points").iter().map(|_| jv::xy(c.x, c.y)).collect()));
                    Value::Object(m)
                })
                .collect();
            with(&with(sh, "opacity", num(0.0)), "paths", Value::Array(paths))
        }
    }
}

fn plan_pair(a: &Value, b: &Value, hints: &[Hint]) -> Plan {
    if s(a, "type") == Some("instance") || s(b, "type") == Some("instance") {
        // A symbol copy only blends with another symbol copy. Anything else swaps halfway (handled as two spares).
        let a_inst = s(a, "type") == Some("instance");
        return Plan::Instance { a: if a_inst { a.clone() } else { b.clone() }, b: if a_inst && s(b, "type") == Some("instance") { Some(b.clone()) } else { None } };
    }
    if s(a, "type") == Some("stroke") && s(b, "type") == Some("stroke") {
        let (pa0, pb0) = (spoints(a), spoints(b));
        let n = pa0.len().max(pb0.len()).max(2);
        return Plan::Stroke { id: a["id"].clone(), from: a.clone(), to: b.clone(), pa: resample_stroke(&pa0, n), pb: resample_stroke(&pb0, n) };
    }
    // Only outline shapes get here (text, emitters and symbol copies are planned on their own).
    let fa = if s(a, "type") == Some("stroke") { stroke_as_fill(a) } else { a.clone() };
    let fb = if s(b, "type") == Some("stroke") { stroke_as_fill(b) } else { b.clone() };
    Plan::Area { id: a["id"].clone(), rings: match_outlines(list(&fa, "paths"), list(&fb, "paths"), hints), a: style_of(&fa), b: style_of(&fb) }
}

/// Plans for a drawing pair. Hints go to the pair whose start shape is nearest.
fn plan_drawings(from: &Value, to: &Value, hints: &[Hint]) -> Vec<Plan> {
    let (aa, bb) = (list(from, "shapes"), list(to, "shapes"));
    let mut plans: Vec<Plan> = Vec::new();
    // Symbol copies pair with symbol copies, other shapes with other shapes, each in order.
    let ai: Vec<&Value> = aa.iter().filter(|x| s(x, "type") == Some("instance")).collect();
    let bi: Vec<&Value> = bb.iter().filter(|x| s(x, "type") == Some("instance")).collect();
    let ao: Vec<&Value> = aa.iter().filter(|x| morphable(x)).collect();
    let bo: Vec<&Value> = bb.iter().filter(|x| morphable(x)).collect();
    let bt: Vec<&Value> = bb.iter().filter(|x| s(x, "type") == Some("text")).collect();
    let bp: Vec<&Value> = bb.iter().filter(|x| s(x, "type") == Some("particles")).collect();
    let (mut ti, mut pj) = (0usize, 0usize);
    let mut hint_owner: Vec<(String, usize)> = Vec::new();
    for h in hints {
        let mut best: Option<usize> = None;
        let mut bd = f64::INFINITY;
        for (k, sh) in ao.iter().enumerate() {
            let paths: Vec<Value> = if s(sh, "type") == Some("stroke") { list(&stroke_as_fill(sh), "paths").to_vec() } else { list(sh, "paths").to_vec() };
            for r in rings_of(&paths) {
                let dd = nearest_on(&r.segs, h.from).dist;
                if dd < bd {
                    bd = dd;
                    best = Some(k);
                }
            }
        }
        if let Some(b) = best {
            hint_owner.retain(|(id, _)| id != &h.id);
            hint_owner.push((h.id.clone(), b));
        }
    }
    let n = ao.len().max(bo.len());
    for k in 0..n {
        let a = ao.get(k).map(|x| (*x).clone()).unwrap_or_else(|| vanished(bo[k]));
        let b = bo.get(k).map(|x| (*x).clone()).unwrap_or_else(|| vanished(ao[k]));
        let mine: Vec<Hint> = hints.iter().filter(|h| hint_owner.iter().any(|(id, o)| id == &h.id && *o == k)).cloned().collect();
        plans.push(plan_pair(&a, &b, &mine));
    }
    // Instances keep their place in the stacking order: put them back where they were in the start drawing.
    let mut ordered: Vec<Plan> = Vec::new();
    let mut plans_iter = plans.into_iter();
    let mut ii = 0;
    for sh in aa {
        match s(sh, "type") {
            Some("instance") => {
                ordered.push(Plan::Instance { a: ai[ii].clone(), b: bi.get(ii).map(|x| (*x).clone()) });
                ii += 1;
            }
            Some("text") => {
                ordered.push(Plan::Text { a: Some(sh.clone()), b: bt.get(ti).map(|x| (*x).clone()) });
                ti += 1;
            }
            Some("particles") => {
                ordered.push(Plan::Particles { a: Some(sh.clone()), b: bp.get(pj).map(|x| (*x).clone()) });
                pj += 1;
            }
            _ => {
                if let Some(p) = plans_iter.next() {
                    ordered.push(p);
                }
            }
        }
    }
    ordered.extend(plans_iter);
    for i in ai.len()..bi.len() {
        ordered.push(Plan::Instance { a: vanished(bi[i]), b: Some(bi[i].clone()) });
    }
    // Text and emitters only on the end key fade in.
    while ti < bt.len() {
        ordered.push(Plan::Text { a: None, b: Some(bt[ti].clone()) });
        ti += 1;
    }
    while pj < bp.len() {
        ordered.push(Plan::Particles { a: None, b: Some(bp[pj].clone()) });
        pj += 1;
    }
    ordered
}

/// How a symbol copy blends; supplied by the caller (classic tween maths lives with symbols).
pub type InstanceBlend<'a> = &'a dyn Fn(&Value, Option<&Value>, f64) -> Value;

/// How a position and turn blend (the same maths as symbol copies, with extra spins and motion paths).
pub type TransformBlend<'a> = &'a dyn Fn(&Tf, &Tf, f64) -> Tf;

/// The blend a morph uses when the caller gives none: a plain straight blend.
pub fn plain_blend(a: &Tf, b: &Tf, t: f64) -> Tf {
    Tf { x: lerp(a.x, b.x, t), y: lerp(a.y, b.y, t), scale_x: lerp(a.scale_x, b.scale_x, t), scale_y: lerp(a.scale_y, b.scale_y, t), rotation: lerp(a.rotation, b.rotation, t), skew: lerp(a.skew, b.skew, t) }
}

/// The words and look of a text shape that can't be blended: when these differ the two crossfade instead.
fn same_words(a: &Value, b: &Value) -> bool {
    a.get("text") == b.get("text") && a.get("font") == b.get("font")
}

/// Sets a key to a value, or takes it off when there is none (what `key: undefined` does once written out).
fn put(v: &Value, key: &str, value: Option<&Value>) -> Value {
    match value {
        Some(x) => with(v, key, x.clone()),
        None => without(v, key),
    }
}

fn blend_text(a: &Value, b: &Value, t: f64, tf: TransformBlend) -> Value {
    let late = t >= 0.5;
    let pick = |k: &str| if late { b.get(k) } else { a.get(k) };
    let mut out = with(a, "size", num(max(1.0, lerp(f(a, "size"), f(b, "size"), t))));
    out = with(&out, "weight", num(round(lerp(f(a, "weight"), f(b, "weight"), t) / 100.0) * 100.0));
    out = put(&out, "italic", pick("italic"));
    out = put(&out, "stretch", pick("stretch"));
    out = put(&out, "align", pick("align"));
    out = with(&out, "lineHeight", num(lerp(f_or(a, "lineHeight", 1.2), f_or(b, "lineHeight", 1.2), t)));
    out = with(&out, "letterSpacing", num(lerp(f_or(a, "letterSpacing", 0.0), f_or(b, "letterSpacing", 0.0), t)));
    let mixed = mix_colors(color_str(a.get("color")), color_str(b.get("color")), t);
    out = match mixed {
        Some(c) => with(&out, "color", Value::String(c)),
        None => put(&out, "color", pick("color")),
    };
    out = with(&out, "opacity", num(clamp01(lerp(f(a, "opacity"), f(b, "opacity"), t))));
    out = with(&out, "transform", tf(&Tf::of(&a["transform"]), &Tf::of(&b["transform"]), t).to_value());
    if late {
        out = match b.get("animators").filter(|x| jv::truthy(Some(x))) {
            Some(an) => with(&out, "animators", an.clone()),
            None => without(&out, "animators"),
        };
    }
    if !jv::has(a, "lineHeight") && !jv::has(b, "lineHeight") {
        out = without(&out, "lineHeight");
    }
    if !jv::has(a, "letterSpacing") && !jv::has(b, "letterSpacing") {
        out = without(&out, "letterSpacing");
    }
    out
}

/// Emitter settings that blend smoothly. The rest (how many, how long they live, the seed, the sprite) stay as the start key's.
const EMITTER_NUMBERS: [&str; 13] = ["width", "height", "speed", "direction", "spread", "gravity", "wind", "drag", "sizeStart", "sizeEnd", "opacityStart", "opacityEnd", "spin"];
const EMITTER_HELD: [&str; 13] = ["emitter", "rate", "burst", "emitFor", "prewarm", "life", "variance", "sprite", "symbolId", "seed", "max", "colorBy", "stretchFlight"];

fn blend_particles(a: &Value, b: &Value, t: f64, tf: TransformBlend) -> Value {
    let mut out = with(a, "opacity", num(clamp01(lerp(f(a, "opacity"), f(b, "opacity"), t))));
    out = with(&out, "transform", tf(&Tf::of(&a["transform"]), &Tf::of(&b["transform"]), t).to_value());
    for k in EMITTER_NUMBERS {
        out = with(&out, k, num(lerp(f(a, k), f(b, k), t)));
    }
    if a.get("wobble").is_some() || b.get("wobble").is_some() {
        out = with(&out, "wobble", num(lerp(f_or(a, "wobble", 0.0), f_or(b, "wobble", 0.0), t)));
    }
    let cs = mix_colors(color_str(a.get("colorStart")), color_str(b.get("colorStart")), t);
    out = match cs {
        Some(c) => with(&out, "colorStart", Value::String(c)),
        None => put(&out, "colorStart", a.get("colorStart")),
    };
    let ce = mix_colors(color_str(a.get("colorEnd")), color_str(b.get("colorEnd")), t);
    out = match ce {
        Some(c) => with(&out, "colorEnd", Value::String(c)),
        None => put(&out, "colorEnd", a.get("colorEnd")),
    };
    out
}

/// `morphNotes`: plain-words notes on what a morph between two drawings can't do with text and particles (empty when
/// nothing is lost).
pub fn morph_notes(from: &Value, to: &Value) -> Vec<String> {
    let by = |d: &Value, ty: &str| -> Vec<Value> { list(d, "shapes").iter().filter(|x| s(x, "type") == Some(ty)).cloned().collect() };
    let (ta, tb, pa, pb) = (by(from, "text"), by(to, "text"), by(from, "particles"), by(to, "particles"));
    let mut notes = Vec::new();
    let n = ta.len().min(tb.len());
    if ta.len() != tb.len() {
        notes.push("Text with no partner on the other key fades out or in.".to_string());
    }
    if ta.iter().take(n).enumerate().any(|(i, x)| !same_words(x, &tb[i])) {
        notes.push("Text with different words or a different font crossfades instead of morphing its letters.".to_string());
    }
    let anim = |x: &Value| serde_json::to_string(x.get("animators").unwrap_or(&Value::Array(Vec::new()))).unwrap_or_default();
    if ta.iter().take(n).enumerate().any(|(i, x)| anim(x) != anim(&tb[i])) {
        notes.push("Text animators switch to the last key's halfway through.".to_string());
    }
    let m = pa.len().min(pb.len());
    if pa.len() != pb.len() {
        notes.push("A particle emitter with no partner on the other key fades out or in.".to_string());
    }
    if pa.iter().take(m).enumerate().any(|(i, x)| EMITTER_HELD.iter().any(|k| x.get(*k) != pb[i].get(*k))) {
        notes.push("Particles keep the first key's count, lifetime, seed and sprite. Position, direction, speed, size and colour still blend.".to_string());
    }
    notes
}

fn opt<'a>(v: &'a Option<Value>) -> Option<&'a Value> {
    v.as_ref()
}

/// `morphShapes`: the drawing `t` of the way from `from` to `to` (t is already eased; overshoot easings can take it past
/// 0..1). Instances are blended by `blend`, text and particle positions by `tf`.
pub fn morph_shapes(from: &Value, to: &Value, t: f64, hints: &[Hint], blend: InstanceBlend, tf: TransformBlend) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for p in plan_drawings(from, to, hints) {
        match p {
            Plan::Text { a, b } => match (opt(&a), opt(&b)) {
                (Some(a), None) => out.push(with(a, "opacity", num(clamp01(lerp(f(a, "opacity"), 0.0, t))))),
                (None, Some(b)) => out.push(with(b, "opacity", num(clamp01(lerp(0.0, f(b, "opacity"), t))))),
                (Some(ca), Some(cb)) => {
                    if same_words(ca, cb) {
                        out.push(blend_text(ca, cb, t, tf));
                    } else {
                        // Different words: both ride the blended move, one fading out as the other fades in.
                        let moved = tf(&Tf::of(&ca["transform"]), &Tf::of(&cb["transform"]), t).to_value();
                        let mut at = blend_text(ca, ca, t, tf);
                        let mut bt = blend_text(cb, cb, t, tf);
                        at = with(&at, "transform", moved.clone());
                        bt = with(&bt, "transform", moved);
                        at = with(&at, "opacity", num(clamp01(lerp(f(ca, "opacity"), 0.0, t))));
                        bt = with(&bt, "opacity", num(clamp01(lerp(0.0, f(cb, "opacity"), t))));
                        out.push(at);
                        out.push(with(&bt, "id", Value::String(format!("{}~in", s(cb, "id").unwrap_or("undefined")))));
                    }
                }
                (None, None) => {}
            },
            Plan::Particles { a, b } => match (opt(&a), opt(&b)) {
                (Some(a), None) => out.push(with(a, "opacity", num(clamp01(lerp(f(a, "opacity"), 0.0, t))))),
                (None, Some(b)) => out.push(with(b, "opacity", num(clamp01(lerp(0.0, f(b, "opacity"), t))))),
                (Some(a), Some(b)) => out.push(blend_particles(a, b, t, tf)),
                (None, None) => {}
            },
            Plan::Instance { a, b } => out.push(blend(&a, b.as_ref(), t)),
            Plan::Stroke { id, from: a, to: b, pa, pb } => {
                let mut br = a["brush"].clone();
                for k in ["size", "thinning", "smoothing", "streamline", "taperStart", "taperEnd"] {
                    br = with(&br, k, num(lerp(f(&a["brush"], k), f(&b["brush"], k), t)));
                }
                if t >= 0.5 {
                    br = put(&br, "capStart", b["brush"].get("capStart"));
                    br = put(&br, "capEnd", b["brush"].get("capEnd"));
                }
                br = with(&br, "size", num(max(0.1, f(&br, "size"))));
                let mut o = obj(vec![("id", id), ("type", "stroke".into())]);
                if let Some(g) = a.get("group").filter(|g| jv::truthy(Some(g))) {
                    o = with(&o, "group", g.clone());
                }
                // Paper tooth and other effects on the line stay on it through the in-betweens.
                if let Some(e) = a.get("effects").filter(|e| jv::truthy(Some(e))) {
                    o = with(&o, "effects", e.clone());
                }
                // A repeat carries on from the first key through the in-betweens.
                if let Some(r) = a.get("repeat").filter(|r| jv::truthy(Some(r))) {
                    o = with(&o, "repeat", r.clone());
                }
                let points: Vec<Value> = pa.iter().enumerate().map(|(i, q)| obj(vec![("x", num(lerp(q.x, pb[i].x, t))), ("y", num(lerp(q.y, pb[i].y, t))), ("p", num(max(0.0, min(1.0, lerp(q.p, pb[i].p, t)))))])).collect();
                o = with(&o, "points", Value::Array(points));
                o = with(&o, "brush", br);
                let col = mix_colors(color_str(a.get("color")), color_str(b.get("color")), t);
                o = match col {
                    Some(c) => with(&o, "color", Value::String(c)),
                    None => put(&o, "color", a.get("color")),
                };
                o = with(&o, "opacity", num(max(0.0, min(1.0, lerp(f(&a, "opacity"), f(&b, "opacity"), t)))));
                if let Some(tr) = lerp_trims(a.get("trim"), b.get("trim"), t) {
                    o = with(&o, "trim", tr);
                }
                out.push(o);
            }
            Plan::Area { id, rings, a, b } => {
                let paths: Vec<Value> = rings.iter().map(|r| blend_ring(r, t)).collect();
                let opacity = max(0.0, min(1.0, lerp(a.opacity, b.opacity, t)));
                let mut head = obj(vec![("id", id), ("type", Value::Null)]);
                let mut group_keys: Vec<(&str, Value)> = Vec::new();
                if let Some(g) = a.group.as_ref().filter(|g| jv::truthy(Some(g))) {
                    group_keys.push(("group", g.clone()));
                }
                if let Some(r) = a.repeat.as_ref().filter(|r| jv::truthy(Some(r))) {
                    group_keys.push(("repeat", r.clone()));
                }
                let fa = a.fill.as_ref().and_then(Value::as_str);
                let fb = b.fill.as_ref().and_then(Value::as_str);
                if a.is_fill && b.is_fill {
                    let gradient = blend_gradient(opt_ref(&a.fill_gradient), opt_ref(&b.fill_gradient), t);
                    head = with(&head, "type", "fill".into());
                    for (k, v) in group_keys {
                        head = with(&head, k, v);
                    }
                    head = with(&head, "paths", Value::Array(paths));
                    let color = mix_colors(fa, fb, t).or_else(|| fa.map(str::to_string)).unwrap_or_else(|| "#000000".to_string());
                    head = with(&head, "color", Value::String(color));
                    head = with(&head, "opacity", num(opacity));
                    if let Some(g) = gradient {
                        head = with(&head, "gradient", g);
                    }
                    out.push(head);
                    continue;
                }
                let sa = a.stroke.as_ref().filter(|x| jv::truthy(Some(x)));
                let sb = b.stroke.as_ref().filter(|x| jv::truthy(Some(x)));
                let mut stroke = Value::Null;
                if sa.is_some() || sb.is_some() {
                    let base = if t < 0.5 { sa.or(sb) } else { sb.or(sa) }.unwrap();
                    let color = mix_colors(sa.and_then(|x| color_str(x.get("color"))), sb.and_then(|x| color_str(x.get("color"))), t);
                    let width = lerp(sa.map_or(0.0, |x| f_or(x, "width", 0.0)), sb.map_or(0.0, |x| f_or(x, "width", 0.0)), t);
                    if let Some(color) = color {
                        if width > 0.01 {
                            let mut st = without(base, "trim");
                            st = with(&st, "color", Value::String(color));
                            st = with(&st, "width", num(width));
                            if let Some(tr) = lerp_trims(sa.and_then(|x| x.get("trim")), sb.and_then(|x| x.get("trim")), t) {
                                st = with(&st, "trim", tr);
                            }
                            stroke = st;
                        }
                    }
                }
                let fill_gradient = blend_gradient(opt_ref(&a.fill_gradient), opt_ref(&b.fill_gradient), t);
                let stroke_gradient = blend_gradient(opt_ref(&a.stroke_gradient), opt_ref(&b.stroke_gradient), t);
                head = with(&head, "type", "path".into());
                for (k, v) in group_keys {
                    head = with(&head, k, v);
                }
                head = with(&head, "paths", Value::Array(paths));
                head = with(&head, "fill", color_value(mix_colors(fa, fb, t)));
                head = with(&head, "stroke", stroke);
                head = with(&head, "opacity", num(opacity));
                if let Some(g) = fill_gradient {
                    head = with(&head, "fillGradient", g);
                }
                if let Some(g) = stroke_gradient {
                    head = with(&head, "strokeGradient", g);
                }
                out.push(head);
            }
        }
    }
    out
}

fn opt_ref(v: &Option<Value>) -> Option<&Value> {
    v.as_ref()
}

/// `snapHint`: where hints sit on screen for each key: snapped to the outlines, for drawing the markers.
pub fn snap_hint(d: &Value, p: P) -> P {
    let mut best = p;
    let mut bd = f64::INFINITY;
    for sh in list(d, "shapes") {
        if !morphable(sh) {
            continue;
        }
        let paths: Vec<Value> = if s(sh, "type") == Some("stroke") { list(&stroke_as_fill(sh), "paths").to_vec() } else { list(sh, "paths").to_vec() };
        for r in rings_of(&paths) {
            let n = nearest_on(&r.segs, p);
            if n.dist < bd {
                bd = n.dist;
                best = point_at(&r.segs[n.i], n.t);
            }
        }
    }
    best
}

/// `hintLetter`: the letter a hint shows: a, b, c...
pub fn hint_letter(i: usize) -> char {
    (b'a' + (i % 26) as u8) as char
}
