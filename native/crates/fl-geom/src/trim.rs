//! Trim: showing only part of a line, so a line can draw itself. Pure geometry. A port of `src/geometry/trim.ts`.
//!
//! A `Trim` is a window along the line's length in percents (start, end, offset). [`trim_sub_paths`] cuts a shape's
//! outlines down to the window exactly (curves are split where they are, not flattened), and [`trim_stroke_points`]
//! does the same for the points of a brush line. Both give back the paths unchanged (borrowed) when the window shows
//! everything.
//!
//! A closed outline (a circle, a rectangle) wraps round: a window that runs past the end carries on from the start, so
//! Offset spins a progress ring. An open line slides and stops at its ends.

use crate::bezier::{Cubic, V, eval_cubic, path_point, sp_points, sub_path, vec2};
use crate::js::{max, min, num_to_string, round};
use fl_format::types::{PathPoint, Rest, StrokePoint, SubPath, Trim, TrimOrder};
use serde_json::Value;
use std::borrow::Cow;

/// The trim that shows the whole line.
pub fn full_trim() -> Trim {
    Trim { start: 0.0, end: 100.0, offset: 0.0, order: None, rest: Rest::new() }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    min(hi, max(lo, v))
}
const EPS: f64 = 1e-9;

/// The window's ends as fractions, smaller first.
struct Span {
    lo: f64,
    hi: f64,
    off: f64,
}
fn span(t: &Trim) -> Span {
    let s = clamp(t.start, 0.0, 100.0) / 100.0;
    let e = clamp(t.end, 0.0, 100.0) / 100.0;
    Span { lo: min(s, e), hi: max(s, e), off: t.offset / 100.0 }
}

/// Does this trim hide anything or move the window? (False for missing, and for 0, 100, 0.)
pub fn trim_active(t: Option<&Trim>) -> bool {
    let Some(t) = t else { return false };
    if !t.start.is_finite() || !t.end.is_finite() {
        return false;
    }
    let Span { lo, hi, .. } = span(t);
    hi - lo < 1.0 - EPS || (t.offset.is_finite() && t.offset.abs() > EPS)
}

fn clean_parts(start: Option<f64>, end: Option<f64>, offset: Option<f64>, in_order: bool) -> Option<Trim> {
    let fin = |v: Option<f64>| v.filter(|x| x.is_finite());
    let out = Trim {
        start: fin(start).map_or(0.0, |v| clamp(v, 0.0, 100.0)),
        end: fin(end).map_or(100.0, |v| clamp(v, 0.0, 100.0)),
        offset: fin(offset).map_or(0.0, |v| clamp(v, -1000.0, 1000.0)),
        order: if in_order { Some(TrimOrder::InOrder) } else { None },
        rest: Rest::new(),
    };
    if trim_active(Some(&out)) { Some(out) } else { None }
}

/// A trim with sane numbers, or `None` when it is the plain whole line (so a saved file stays small).
pub fn clean_trim(raw: &Value) -> Option<Trim> {
    let Value::Object(r) = raw else { return None };
    clean_parts(r.get("start").and_then(Value::as_f64), r.get("end").and_then(Value::as_f64), r.get("offset").and_then(Value::as_f64), r.get("order").and_then(Value::as_str) == Some("inOrder"))
}

/// A trim by its three numbers (and how several lines are taken), left out when it is the whole line.
pub fn make_trim(start: f64, end: f64, offset: f64, order: Option<&TrimOrder>) -> Option<Trim> {
    clean_parts(Some(start), Some(end), Some(offset), order == Some(&TrimOrder::InOrder))
}

/// Are two trims the same, give or take a millionth?
pub fn same_trim(a: Option<&Trim>, b: Option<&Trim>) -> bool {
    let full = full_trim();
    let x = a.unwrap_or(&full);
    let y = b.unwrap_or(&full);
    let together = TrimOrder::Together;
    (x.start - y.start).abs() < 1e-6 && (x.end - y.end).abs() < 1e-6 && (x.offset - y.offset).abs() < 1e-6 && x.order.as_ref().unwrap_or(&together) == y.order.as_ref().unwrap_or(&together)
}

/// The trim a fraction of the way from one to another (a missing one counts as the whole line).
pub fn lerp_trim(a: Option<&Trim>, b: Option<&Trim>, t: f64) -> Option<Trim> {
    if a.is_none() && b.is_none() {
        return None;
    }
    let full = full_trim();
    let x = a.unwrap_or(&full);
    let y = b.unwrap_or(&full);
    let m = |p: f64, q: f64| p + (q - p) * t;
    make_trim(m(x.start, y.start), m(x.end, y.end), m(x.offset, y.offset), a.or(b).unwrap().order.as_ref())
}

/// The stretches of the line that show, as `(from, to)` fractions of its length. A closed line can give two, one ending
/// at the end and one starting at the start, when the window runs past the end (they join up round the loop).
pub fn trim_windows(t: &Trim, closed: bool) -> Vec<(f64, f64)> {
    let Span { lo, hi, off } = span(t);
    if hi - lo >= 1.0 - EPS {
        return if closed { vec![(0.0, 1.0)] } else { slide(0.0, 1.0, off) };
    }
    if hi - lo <= EPS {
        return Vec::new();
    }
    if !closed {
        return slide(lo, hi, off);
    }
    let mut a = lo + off;
    let mut b = hi + off;
    let k = (a + EPS).floor();
    a -= k;
    b -= k;
    if b <= 1.0 + EPS {
        return vec![(a, min(1.0, b))];
    }
    vec![(a, 1.0), (0.0, b - 1.0)]
}

fn slide(lo: f64, hi: f64, off: f64) -> Vec<(f64, f64)> {
    let a = clamp(lo + off, 0.0, 1.0);
    let b = clamp(hi + off, 0.0, 1.0);
    if b - a > EPS { vec![(a, b)] } else { Vec::new() }
}

// ---------------------------------------------------------------- outlines

#[derive(Clone)]
struct Seg {
    a: V,
    b: V,
    ctl: Option<(V, V)>,
    len: f64,
    /// Length so far at each of TABLE equal steps of t (curves only).
    tab: Option<Vec<f64>>,
}

const TABLE: usize = 24;
fn dist(a: V, b: V) -> f64 {
    crate::js::hypot(a.x - b.x, a.y - b.y)
}
fn lerp_v(a: V, b: V, t: f64) -> V {
    V { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }
}

fn mk_seg(a: V, b: V, ctl: Option<(V, V)>) -> Seg {
    let Some((c1, c2)) = ctl else { return Seg { a, b, ctl: None, len: dist(a, b), tab: None } };
    let mut tab = vec![0.0];
    let mut prev = a;
    for i in 1..=TABLE {
        let p = eval_cubic(&[a, c1, c2, b], i as f64 / TABLE as f64);
        let last = tab[i - 1];
        tab.push(last + dist(prev, p));
        prev = p;
    }
    Seg { a, b, ctl, len: tab[TABLE], tab: Some(tab) }
}

fn pv(p: &PathPoint) -> V {
    V { x: p.x, y: p.y }
}

/// The segments of a subpath, with the one that closes it.
fn segs_of(sp: &SubPath) -> Vec<Seg> {
    let p = sp_points(sp);
    let mut out = Vec::new();
    let add = |out: &mut Vec<Seg>, a: &PathPoint, b: &PathPoint| {
        let ctl = match (&b.c1, &b.c2) {
            (Some(c1), Some(c2)) => Some((V { x: c1.x, y: c1.y }, V { x: c2.x, y: c2.y })),
            _ => None,
        };
        out.push(mk_seg(pv(a), pv(b), ctl));
    };
    for i in 1..p.len() {
        add(&mut out, &p[i - 1], &p[i]);
    }
    if sp.closed && p.len() > 1 {
        add(&mut out, &p[p.len() - 1], &p[0]);
    }
    out
}

/// The curve parameter at `d` along a segment.
fn t_at(s: &Seg, d: f64) -> f64 {
    let Some(tab) = &s.tab else { return if s.len < EPS { 0.0 } else { clamp(d / s.len, 0.0, 1.0) } };
    if d <= 0.0 {
        return 0.0;
    }
    if d >= s.len {
        return 1.0;
    }
    let mut i = 1;
    while i < TABLE && tab[i] < d {
        i += 1;
    }
    let w = tab[i] - tab[i - 1];
    ((i - 1) as f64 + if w < EPS { 0.0 } else { (d - tab[i - 1]) / w }) / TABLE as f64
}

fn split(q: &Cubic, t: f64) -> (Cubic, Cubic) {
    let ab = lerp_v(q[0], q[1], t);
    let bc = lerp_v(q[1], q[2], t);
    let cd = lerp_v(q[2], q[3], t);
    let abc = lerp_v(ab, bc, t);
    let bcd = lerp_v(bc, cd, t);
    let m = lerp_v(abc, bcd, t);
    ([q[0], ab, abc, m], [m, bcd, cd, q[3]])
}

/// The part of a curve from parameter t0 to t1 (de Casteljau, twice).
fn cut_cubic(c: &Cubic, t0: f64, t1: f64) -> Cubic {
    let right = if t0 > 0.0 { split(c, t0).1 } else { *c };
    if t1 >= 1.0 { right } else { split(&right, if t0 >= 1.0 { 1.0 } else { (t1 - t0) / (1.0 - t0) }).0 }
}

/// The segments of `segs` between two distances along them, cut exactly.
fn range(segs: &[Seg], from: f64, to: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    let mut at = 0.0;
    for s in segs {
        let s0 = at;
        let s1 = at + s.len;
        at = s1;
        if s1 <= from + EPS {
            continue;
        }
        if s0 >= to - EPS {
            break;
        }
        let d0 = max(0.0, from - s0);
        let d1 = min(s.len, to - s0);
        if d1 - d0 < EPS {
            continue;
        }
        if d0 <= EPS && d1 >= s.len - EPS {
            out.push(s.clone());
            continue;
        }
        let Some((c1, c2)) = s.ctl else {
            out.push(mk_seg(lerp_v(s.a, s.b, d0 / s.len), lerp_v(s.a, s.b, d1 / s.len), None));
            continue;
        };
        let c = cut_cubic(&[s.a, c1, c2, s.b], t_at(s, d0), t_at(s, d1));
        out.push(mk_seg(c[0], c[3], Some((c[1], c[2]))));
    }
    out
}

fn to_sub_path(segs: &[Seg]) -> Option<SubPath> {
    if segs.is_empty() {
        return None;
    }
    let mut pts = vec![path_point(segs[0].a.x, segs[0].a.y)];
    for s in segs {
        let mut p = path_point(s.b.x, s.b.y);
        if let Some((c1, c2)) = s.ctl {
            p.c1 = Some(vec2(c1.x, c1.y));
            p.c2 = Some(vec2(c2.x, c2.y));
        }
        pts.push(p);
    }
    Some(sub_path(pts, false))
}

fn total(segs: &[Seg]) -> f64 {
    segs.iter().fold(0.0, |n, s| n + s.len)
}

/// The outlines cut down to the trim's window, as open lines. Several outlines are each cut the same way (`together`),
/// or taken as one long line, one after the other (`inOrder`). Gives back `paths` itself when nothing is hidden.
pub fn trim_sub_paths<'a>(paths: &'a [SubPath], trim: Option<&Trim>) -> Cow<'a, [SubPath]> {
    let Some(trim) = trim.filter(|t| trim_active(Some(t))) else { return Cow::Borrowed(paths) };
    struct Item<'b> {
        sp: &'b SubPath,
        closed: bool,
        segs: Vec<Seg>,
    }
    let items: Vec<Item> = paths.iter().map(|sp| Item { sp, closed: sp.closed && sp_points(sp).len() > 2, segs: segs_of(sp) }).collect();
    let mut out: Vec<SubPath> = Vec::new();
    let push = |out: &mut Vec<SubPath>, segs: &[Seg]| {
        let sp = if total(segs) > EPS { to_sub_path(segs) } else { None };
        if let Some(sp) = sp {
            out.push(sp);
        }
    };

    if trim.order == Some(TrimOrder::InOrder) && items.len() > 1 {
        let all = items.iter().fold(0.0, |n, it| n + total(&it.segs));
        if all < EPS {
            return Cow::Owned(Vec::new());
        }
        let mut base = 0.0;
        let wins = trim_windows(trim, false);
        for it in &items {
            let len = total(&it.segs);
            for &(a, b) in &wins {
                let from = max(a * all, base) - base;
                let to = min(b * all, base + len) - base;
                if to - from > EPS {
                    push(&mut out, &range(&it.segs, from, to));
                }
            }
            base += len;
        }
        return Cow::Owned(out);
    }

    for it in &items {
        let len = total(&it.segs);
        if len < EPS {
            continue;
        }
        let wins = trim_windows(trim, it.closed);
        if wins.len() == 1 && wins[0].0 <= EPS && wins[0].1 >= 1.0 - EPS {
            out.push(it.sp.clone());
            continue;
        }
        if wins.len() == 2 {
            // Past the end of a loop: the stretch to the end and the stretch from the start are one piece.
            let mut joined = range(&it.segs, wins[0].0 * len, len);
            joined.extend(range(&it.segs, 0.0, wins[1].1 * len));
            push(&mut out, &joined);
            continue;
        }
        for &(a, b) in &wins {
            push(&mut out, &range(&it.segs, a * len, b * len));
        }
    }
    Cow::Owned(out)
}

// ---------------------------------------------------------------- brush lines

/// A brush line cut down to the window.
#[derive(Debug, Clone, PartialEq)]
pub struct TrimmedPoints {
    /// The points that show.
    pub points: Vec<StrokePoint>,
    /// The window starts partway along (so the start is a cut, not the line's own start).
    pub cut_start: bool,
    /// The window ends partway along.
    pub cut_end: bool,
}

fn sdist(a: &StrokePoint, b: &StrokePoint) -> f64 {
    crate::js::hypot(a.x - b.x, a.y - b.y)
}

fn stroke_point(x: f64, y: f64, p: f64) -> StrokePoint {
    StrokePoint { x, y, p, rest: Rest::new() }
}

/// The points of a brush line cut down to the window (ends worked out between points, pressure too), or `None` when none show.
pub fn trim_stroke_points(points: &[StrokePoint], trim: Option<&Trim>) -> Option<TrimmedPoints> {
    let Some(trim) = trim.filter(|t| trim_active(Some(t))) else { return Some(TrimmedPoints { points: points.to_vec(), cut_start: false, cut_end: false }) };
    if points.is_empty() {
        return None;
    }
    let win = *trim_windows(trim, false).first()?;
    let mut at = vec![0.0];
    for i in 1..points.len() {
        let last = at[i - 1];
        at.push(last + sdist(&points[i], &points[i - 1]));
    }
    let all = at[at.len() - 1];
    // A dot has no length to cut: it shows whenever any of the line does.
    if all < EPS {
        return Some(TrimmedPoints { points: points.to_vec(), cut_start: false, cut_end: false });
    }
    let from = win.0 * all;
    let to = win.1 * all;
    let pick = |d: f64| -> StrokePoint {
        let mut i = 1;
        while i < points.len() - 1 && at[i] < d {
            i += 1;
        }
        let a = &points[i - 1];
        let b = &points[i];
        let f = if at[i] - at[i - 1] < EPS { 0.0 } else { clamp((d - at[i - 1]) / (at[i] - at[i - 1]), 0.0, 1.0) };
        stroke_point(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f, a.p + (b.p - a.p) * f)
    };
    let mut out = vec![pick(from)];
    for i in 0..points.len() {
        if at[i] > from + EPS && at[i] < to - EPS {
            out.push(points[i].clone());
        }
    }
    out.push(pick(to));
    Some(TrimmedPoints { points: out, cut_start: win.0 > EPS, cut_end: win.1 < 1.0 - EPS })
}

/// The line's own length, for working out how long a draw-on takes to be seen.
pub fn points_length(points: &[StrokePoint]) -> f64 {
    let mut n = 0.0;
    for i in 1..points.len() {
        n += sdist(&points[i], &points[i - 1]);
    }
    n
}

/// The length of a shape's outlines, curves measured.
pub fn outline_length(paths: &[SubPath]) -> f64 {
    paths.iter().fold(0.0, |n, sp| n + total(&segs_of(sp)))
}

/// A short plain description of a trim for tooltips: "0% to 60%".
pub fn trim_words(t: Option<&Trim>) -> String {
    let Some(t) = t.filter(|t| trim_active(Some(t))) else { return "the whole line".into() };
    let Span { lo, hi, .. } = span(t);
    let r = |v: f64| format!("{}%", num_to_string(round(v * 1000.0) / 10.0));
    let slide = if t.offset.abs() > EPS { format!(", slid {}%", num_to_string(round(t.offset * 10.0) / 10.0)) } else { String::new() };
    if hi - lo <= EPS { "nothing yet".into() } else { format!("{} to {}{}", r(lo), r(hi), slide) }
}
