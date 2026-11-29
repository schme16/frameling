//! What a shape's outline can do beyond one plain width: dashes and dots, arrow heads on open lines, and a width that
//! changes along the line (`src/geometry/lineStyle.ts`). `expand_stroke` turns a path shape into the plain shapes every
//! writer already knows how to draw.

use crate::bezier::{eval_cubic, path_point, sub_path, Cubic, V};
use crate::boolean::{geom_to_sub_paths, SubPathOptions};
use crate::clip::{Pair, Polygon};
use crate::js;
use crate::merge::{union, Geom};
use crate::shape_util::truthy_str;
use crate::trim::{clean_trim, trim_active, trim_sub_paths};
use fl_format::types::{ArrowHead, LineCap, LineJoin, PathPoint, PathShape, PathStroke, Shape, SubPath, Vec2, WidthStop};
use std::collections::HashSet;

// ---------------------------------------------------------------- the choices people make

/// The dash patterns on offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashKind {
    /// A plain line.
    Solid,
    /// Dashes.
    Dashed,
    /// Dots.
    Dotted,
    /// Dash, dot, dash, dot.
    DashDot,
}

/// The width shapes on offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidthKind {
    /// The same all the way.
    Even,
    /// Fat in the middle.
    Swell,
    /// Thin in the middle.
    Pinch,
    /// Tapers to a point.
    Taper,
    /// Starts at a point.
    TaperStart,
    /// Pointed at both ends.
    Brush,
}

/// Every dash kind, in the order the panel lists them.
pub const DASH_KINDS: [DashKind; 4] = [DashKind::Solid, DashKind::Dashed, DashKind::Dotted, DashKind::DashDot];
/// Every width kind, in the order the panel lists them.
pub const WIDTH_KINDS: [WidthKind; 6] = [WidthKind::Even, WidthKind::Swell, WidthKind::Pinch, WidthKind::Taper, WidthKind::TaperStart, WidthKind::Brush];

impl DashKind {
    /// The word the document and the tools use.
    pub fn key(self) -> &'static str {
        match self {
            DashKind::Solid => "solid",
            DashKind::Dashed => "dashed",
            DashKind::Dotted => "dotted",
            DashKind::DashDot => "dashdot",
        }
    }
    /// From the word.
    pub fn from_key(k: &str) -> Option<DashKind> {
        DASH_KINDS.iter().copied().find(|d| d.key() == k)
    }
    /// What it is called.
    pub fn label(self) -> &'static str {
        match self {
            DashKind::Solid => "Solid",
            DashKind::Dashed => "Dashed",
            DashKind::Dotted => "Dotted",
            DashKind::DashDot => "Dash and dot",
        }
    }
    /// The pattern, in line widths (none for solid).
    pub fn dash(self) -> Option<Vec<f64>> {
        match self {
            DashKind::Solid => None,
            DashKind::Dashed => Some(vec![3.0, 2.0]),
            DashKind::Dotted => Some(vec![DOT, 2.0]),
            DashKind::DashDot => Some(vec![4.0, 2.0, DOT, 2.0]),
        }
    }
    /// The cap it wants, if any.
    pub fn cap(self) -> Option<LineCap> {
        match self {
            DashKind::Solid => None,
            DashKind::Dashed => Some(LineCap::Butt),
            DashKind::Dotted | DashKind::DashDot => Some(LineCap::Round),
        }
    }
}

impl WidthKind {
    /// The word the document and the tools use.
    pub fn key(self) -> &'static str {
        match self {
            WidthKind::Even => "even",
            WidthKind::Swell => "swell",
            WidthKind::Pinch => "pinch",
            WidthKind::Taper => "taper",
            WidthKind::TaperStart => "taperStart",
            WidthKind::Brush => "brush",
        }
    }
    /// From the word.
    pub fn from_key(k: &str) -> Option<WidthKind> {
        WIDTH_KINDS.iter().copied().find(|d| d.key() == k)
    }
    /// What it is called.
    pub fn label(self) -> &'static str {
        match self {
            WidthKind::Even => "Even",
            WidthKind::Swell => "Fat in the middle",
            WidthKind::Pinch => "Thin in the middle",
            WidthKind::Taper => "Tapers to a point",
            WidthKind::TaperStart => "Starts at a point",
            WidthKind::Brush => "Pointed at both ends",
        }
    }
    /// The stops (none for an even line).
    pub fn widths(self) -> Option<Vec<WidthStop>> {
        let s = |at: f64, w: f64| WidthStop { at, w, rest: Default::default() };
        match self {
            WidthKind::Even => None,
            WidthKind::Swell => Some(vec![s(0.0, 0.2), s(0.5, 1.6), s(1.0, 0.2)]),
            WidthKind::Pinch => Some(vec![s(0.0, 1.4), s(0.5, 0.3), s(1.0, 1.4)]),
            WidthKind::Taper => Some(vec![s(0.0, 1.0), s(1.0, 0.05)]),
            WidthKind::TaperStart => Some(vec![s(0.0, 0.05), s(1.0, 1.0)]),
            WidthKind::Brush => Some(vec![s(0.0, 0.05), s(0.3, 1.0), s(0.7, 1.0), s(1.0, 0.05)]),
        }
    }
}

/// A dot is a dash this long (in line widths) with round ends.
pub const DOT: f64 = 0.01;

/// What an arrow head is called.
pub fn arrow_head_label(h: &ArrowHead) -> Option<&'static str> {
    match h {
        ArrowHead::Triangle => Some("Triangle"),
        ArrowHead::Open => Some("Open"),
        ArrowHead::Dot => Some("Dot"),
        ArrowHead::Bar => Some("Bar"),
        ArrowHead::Other(_) => None,
    }
}

/// Which preset a dash pattern is, or None for one of its own.
pub fn dash_kind_of(dash: Option<&[f64]>) -> Option<DashKind> {
    let Some(dash) = dash.filter(|d| !d.is_empty()) else { return Some(DashKind::Solid) };
    for k in DASH_KINDS {
        if let Some(d) = k.dash() {
            if d.len() == dash.len() && d.iter().zip(dash).all(|(v, w)| (v - w).abs() < 1e-6) {
                return Some(k);
            }
        }
    }
    None
}

/// Which preset a set of width stops is, or None for one of its own.
pub fn width_kind_of(widths: Option<&[WidthStop]>) -> Option<WidthKind> {
    let Some(widths) = widths.filter(|d| !d.is_empty()) else { return Some(WidthKind::Even) };
    for k in WIDTH_KINDS {
        if let Some(w) = k.widths() {
            if w.len() == widths.len() && w.iter().zip(widths).all(|(v, x)| (v.at - x.at).abs() < 1e-6 && (v.w - x.w).abs() < 1e-6) {
                return Some(k);
            }
        }
    }
    None
}

/// What the line options (and the tool's remembered ones) say. Anything unknown counts as "plain".
#[derive(Debug, Clone, Default)]
pub struct LineStyleChoice {
    /// Dash kind word.
    pub line_dash: Option<String>,
    /// Width kind word.
    pub line_width: Option<String>,
    /// Start head word.
    pub arrow_start: Option<String>,
    /// End head word.
    pub arrow_end: Option<String>,
}

fn known_head(v: &Option<String>) -> Option<ArrowHead> {
    match v.as_deref() {
        Some("triangle") => Some(ArrowHead::Triangle),
        Some("open") => Some(ArrowHead::Open),
        Some("dot") => Some(ArrowHead::Dot),
        Some("bar") => Some(ArrowHead::Bar),
        _ => None,
    }
}

/// What to do with one field of an outline: leave it, take it away, or set it (`undefined` and a value in the TypeScript).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Edit<T> {
    /// The key is not in the patch.
    #[default]
    Keep,
    /// The key is set to undefined, which takes that part away.
    Remove,
    /// The key is set.
    Set(T),
}

/// A change to an outline's style.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StylePatch {
    /// The dash pattern.
    pub dash: Edit<Vec<f64>>,
    /// Where the pattern starts.
    pub dash_offset: Edit<f64>,
    /// The head on the start.
    pub arrow_start: Edit<ArrowHead>,
    /// The head on the end.
    pub arrow_end: Edit<ArrowHead>,
    /// How big the heads are.
    pub arrow_size: Edit<f64>,
    /// The width stops.
    pub widths: Edit<Vec<WidthStop>>,
    /// The cap.
    pub cap: Edit<LineCap>,
    /// The trim.
    pub trim: Edit<fl_format::types::Trim>,
}

/// The change a quick dash choice makes (Dotted also rounds the ends, or the dots would vanish).
pub fn dash_patch(kind: DashKind) -> StylePatch {
    StylePatch { dash: kind.dash().map_or(Edit::Remove, Edit::Set), dash_offset: Edit::Remove, cap: kind.cap().map_or(Edit::Keep, Edit::Set), ..Default::default() }
}

/// The change a width choice makes.
pub fn width_patch(kind: WidthKind) -> StylePatch {
    StylePatch { widths: kind.widths().map_or(Edit::Remove, Edit::Set), ..Default::default() }
}

/// A new shape's outline, wearing the dash, arrow and width choices the tool has remembered.
pub fn stroke_with_style(base: &PathStroke, c: &LineStyleChoice) -> PathStroke {
    let mut out = base.clone();
    if let Some(d) = c.line_dash.as_deref().and_then(DashKind::from_key).filter(|d| *d != DashKind::Solid) {
        out = apply_patch(&out, &dash_patch(d));
    }
    if let Some(w) = c.line_width.as_deref().and_then(WidthKind::from_key).filter(|w| *w != WidthKind::Even) {
        out = apply_patch(&out, &width_patch(w));
    }
    if let Some(h) = known_head(&c.arrow_start) {
        out.arrow_start = Some(h);
    }
    if let Some(h) = known_head(&c.arrow_end) {
        out.arrow_end = Some(h);
    }
    out
}

fn put<T: Clone>(slot: &mut Option<T>, e: &Edit<T>) {
    match e {
        Edit::Keep => {}
        Edit::Remove => *slot = None,
        Edit::Set(v) => *slot = Some(v.clone()),
    }
}

fn head_on(h: &Option<ArrowHead>) -> bool {
    match h {
        None => false,
        Some(ArrowHead::Other(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// The outline with a patch put on it. Keys set to undefined are removed, so the saved shape stays small.
pub fn apply_patch(st: &PathStroke, patch: &StylePatch) -> PathStroke {
    let mut out = st.clone();
    put(&mut out.dash, &patch.dash);
    put(&mut out.dash_offset, &patch.dash_offset);
    put(&mut out.arrow_start, &patch.arrow_start);
    put(&mut out.arrow_end, &patch.arrow_end);
    put(&mut out.arrow_size, &patch.arrow_size);
    put(&mut out.widths, &patch.widths);
    if let Edit::Set(c) = &patch.cap {
        out.cap = c.clone();
    }
    put(&mut out.trim, &patch.trim);
    if !head_on(&out.arrow_start) && !head_on(&out.arrow_end) {
        out.arrow_size = None;
    }
    if out.dash.is_none() {
        out.dash_offset = None;
    }
    out
}

// ---------------------------------------------------------------- reading the fields safely

/// A dash pattern as dashes and gaps in document pixels: an even number of lengths. None means a solid line.
pub fn dash_px_of(dash: Option<&[f64]>, width: f64) -> Option<Vec<f64>> {
    let dash = dash.filter(|d| !d.is_empty())?;
    if !(width > 0.0) {
        return None;
    }
    let mut d: Vec<f64> = dash.iter().filter(|v| v.is_finite() && **v >= 0.0).map(|v| v * width).collect();
    if d.is_empty() {
        return None;
    }
    if d.len() % 2 == 1 {
        let again = d.clone();
        d.extend(again);
    }
    if d.iter().fold(0.0, |a, b| a + b) < 0.05 {
        return None;
    }
    Some(d)
}

/// [`dash_px_of`] for an outline.
pub fn dash_px(st: Option<&PathStroke>) -> Option<Vec<f64>> {
    let st = st?;
    dash_px_of(st.dash.as_deref(), st.width)
}

/// The pattern's start in document pixels.
pub fn dash_offset_px(st: &PathStroke) -> f64 {
    match st.dash_offset {
        Some(o) if o.is_finite() => o * st.width,
        _ => 0.0,
    }
}

/// Width stops that can be used: sorted, in range, at least one. None means an even line.
pub fn clean_widths(w: Option<&[WidthStop]>) -> Option<Vec<WidthStop>> {
    let w = w.filter(|w| !w.is_empty())?;
    let mut ok: Vec<WidthStop> = w.iter().filter(|s| s.at.is_finite() && s.w.is_finite()).map(|s| WidthStop { at: js::min(1.0, js::max(0.0, s.at)), w: js::min(8.0, js::max(0.0, s.w)), rest: Default::default() }).collect();
    if ok.is_empty() {
        return None;
    }
    ok.sort_by(|a, b| (a.at - b.at).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    if ok.len() > 64 {
        ok.truncate(64);
    }
    Some(ok)
}

/// A stroke with only sane style fields: bad ones are dropped, so a damaged or hand-edited file can never hang drawing.
pub fn clean_stroke_style(st: &PathStroke) -> PathStroke {
    let mut out = st.clone();
    if st.dash.is_none() || dash_px_of(st.dash.as_deref(), 1.0).is_none() {
        out.dash = None;
    } else {
        out.dash = Some(st.dash.as_ref().unwrap().iter().copied().filter(|v| v.is_finite() && *v >= 0.0).take(12).collect());
    }
    if !st.dash_offset.is_some_and(|o| o.is_finite()) || out.dash.is_none() {
        out.dash_offset = None;
    }
    if matches!(st.arrow_start, Some(ArrowHead::Other(_)) | None) {
        out.arrow_start = None;
    }
    if matches!(st.arrow_end, Some(ArrowHead::Other(_)) | None) {
        out.arrow_end = None;
    }
    match st.arrow_size {
        Some(s) if s.is_finite() && s > 0.0 && (out.arrow_start.is_some() || out.arrow_end.is_some()) => out.arrow_size = Some(js::min(30.0, s)),
        _ => out.arrow_size = None,
    }
    out.widths = if st.widths.is_some() { clean_widths(st.widths.as_deref()) } else { None };
    let trim = st.trim.as_ref().and_then(|t| clean_trim(&serde_json::to_value(t).unwrap()));
    out.trim = trim;
    out
}

/// Does this outline use anything past a plain width?
pub fn has_line_style(st: Option<&PathStroke>) -> bool {
    let Some(st) = st else { return false };
    if !(st.width > 0.0) {
        return false;
    }
    dash_px(Some(st)).is_some() || head_on(&st.arrow_start) || head_on(&st.arrow_end) || clean_widths(st.widths.as_deref()).is_some() || trim_active(st.trim.as_ref())
}

/// How far past the line's own width the outline can reach (in document pixels from the path), for working out where ink lands.
pub fn style_reach(st: &PathStroke) -> f64 {
    let mut r = 0.0;
    if let Some(widths) = clean_widths(st.widths.as_deref()) {
        let mx = widths.iter().fold(1.0, |m, s| js::max(m, s.w));
        r = (st.width / 2.0) * mx * 1.6;
    }
    if head_on(&st.arrow_start) || head_on(&st.arrow_end) {
        r = js::max(r, head_length(st) * 1.1);
    }
    r
}

// ---------------------------------------------------------------- flattening

fn sub(a: V, b: V) -> V {
    V { x: a.x - b.x, y: a.y - b.y }
}
fn len(a: V) -> f64 {
    js::hypot(a.x, a.y)
}
fn unit(a: V) -> V {
    let l = len(a);
    if l < 1e-12 { V { x: 1.0, y: 0.0 } } else { V { x: a.x / l, y: a.y / l } }
}
fn q(v: f64) -> f64 {
    js::round(v * 100.0) / 100.0
}

/// The longest piece a straight run is cut into, so a width that changes along it follows smoothly.
const PIECE: f64 = 2.5;

/// A subpath as points about a pixel apart.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The points.
    pub pts: Vec<V>,
    /// Distance along the line at each point.
    pub at: Vec<f64>,
    /// Whether it loops.
    pub closed: bool,
    /// How long it is.
    pub total: f64,
}

fn pv(p: &PathPoint) -> V {
    V { x: p.x, y: p.y }
}

/// A subpath as points about a pixel apart, corners kept as points of their own.
pub fn flatten(sp: &SubPath) -> Run {
    let p = crate::bezier::sp_points(sp);
    let mut pts: Vec<V> = Vec::new();
    fn add(pts: &mut Vec<V>, v: V) {
        if pts.last().is_none_or(|l| (l.x - v.x).abs() > 1e-6 || (l.y - v.y).abs() > 1e-6) {
            pts.push(v);
        }
    }
    if !p.is_empty() {
        add(&mut pts, pv(&p[0]));
    }
    let seg = |pts: &mut Vec<V>, a: &PathPoint, b: &PathPoint| {
        if let (Some(c1), Some(c2)) = (&b.c1, &b.c2) {
            let (c1, c2) = (V { x: c1.x, y: c1.y }, V { x: c2.x, y: c2.y });
            let cub: Cubic = [pv(a), c1, c2, pv(b)];
            let rough = len(sub(c1, pv(a))) + len(sub(c2, c1)) + len(sub(pv(b), c2));
            let n = js::max(4.0, js::min(160.0, (rough / 1.2).ceil())) as usize;
            for j in 1..=n {
                add(pts, eval_cubic(&cub, j as f64 / n as f64));
            }
        } else {
            let d = len(sub(pv(b), pv(a)));
            let n = js::max(1.0, (d / PIECE).ceil()) as usize;
            for j in 1..=n {
                add(pts, V { x: a.x + ((b.x - a.x) * j as f64) / n as f64, y: a.y + ((b.y - a.y) * j as f64) / n as f64 });
            }
        }
    };
    for i in 1..p.len() {
        seg(&mut pts, &p[i - 1], &p[i]);
    }
    if sp.closed && p.len() > 1 {
        seg(&mut pts, &p[p.len() - 1], &p[0]);
    }
    let mut closed = sp.closed;
    if closed && pts.len() > 1 && len(sub(pts[0], pts[pts.len() - 1])) < 1e-6 {
        pts.pop();
    }
    if pts.len() < 3 {
        closed = false;
    }
    let mut at = vec![0.0];
    for i in 1..pts.len() {
        let prev = at[i - 1];
        at.push(prev + len(sub(pts[i], pts[i - 1])));
    }
    let mut total = *at.last().unwrap_or(&0.0);
    if closed && pts.len() > 1 {
        total += len(sub(pts[0], pts[pts.len() - 1]));
    }
    Run { pts, at, closed, total }
}

// ---------------------------------------------------------------- dashes

/// The stretches of a line of length `total` that are inked, as [from, to] distances. A dash of no length is [a, a] (a dot).
pub fn dash_windows(total: f64, pattern: &[f64], offset: f64) -> Vec<(f64, f64)> {
    let cycle = pattern.iter().fold(0.0, |a, b| a + b);
    if !(cycle > 0.01) || !(total > 0.0) {
        return vec![(0.0, total)];
    }
    // Too many to be worth it: a line that fine reads as solid.
    if (total / cycle) * (pattern.len() as f64 / 2.0) > 6000.0 {
        return vec![(0.0, total)];
    }
    let mut phase = ((offset % cycle) + cycle) % cycle;
    let mut i = 0usize;
    while phase > pattern[i] || (phase >= pattern[i] && pattern[i] > 0.0) {
        phase -= pattern[i];
        i = (i + 1) % pattern.len();
    }
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut pos = 0.0;
    let mut left = pattern[i] - phase;
    let mut on = i % 2 == 0;
    let mut guard = 0;
    while pos < total - 1e-9 {
        guard += 1;
        if guard > 50000 {
            break;
        }
        let end = js::min(total, pos + left);
        if on {
            out.push((pos, end));
        }
        pos = end;
        i = (i + 1) % pattern.len();
        on = i % 2 == 0;
        left = pattern[i];
    }
    out
}

// ---------------------------------------------------------------- strips of variable width

fn smooth(f: f64) -> f64 {
    f * f * (3.0 - 2.0 * f)
}

/// The width multiplier at `t` (0 to 1) along the line.
pub fn width_at(stops: Option<&[WidthStop]>, t: f64) -> f64 {
    let Some(stops) = stops.filter(|s| !s.is_empty()) else { return 1.0 };
    if t <= stops[0].at {
        return stops[0].w;
    }
    let last = &stops[stops.len() - 1];
    if t >= last.at {
        return last.w;
    }
    for i in 1..stops.len() {
        if t <= stops[i].at {
            let a = &stops[i - 1];
            let b = &stops[i];
            let f = if b.at - a.at < 1e-9 { 1.0 } else { (t - a.at) / (b.at - a.at) };
            return a.w + (b.w - a.w) * smooth(f);
        }
    }
    last.w
}

fn circle_poly(x: f64, y: f64, r: f64) -> Polygon {
    let n = js::max(8.0, js::min(48.0, (r * 2.0).ceil())) as usize;
    let mut ring: Vec<Pair> = Vec::new();
    for i in 0..n {
        let a = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
        ring.push([q(x + a.cos() * r), q(y + a.sin() * r)]);
    }
    vec![ring]
}

/// A turn at least this sharp (degrees) is a corner: the line is cut there and the join made by hand.
const CORNER: f64 = 32.0;

struct Piece {
    pts: Vec<V>,
    w: Vec<f64>,
}

#[derive(Clone)]
struct Spec {
    width: f64,
    join: LineJoin,
    cap: LineCap,
}

/// Points and the width at each, for the part of a run between two distances (ends interpolated).
fn slice(run: &Run, from: f64, to: f64, width_of: &dyn Fn(f64) -> f64) -> Piece {
    let mut pts: Vec<V> = Vec::new();
    let mut w: Vec<f64> = Vec::new();
    let at = |d: f64| -> V {
        let n = run.pts.len();
        if d <= 0.0 {
            return run.pts[0];
        }
        let mut i = 1;
        while i < n && run.at[i] < d {
            i += 1;
        }
        if i >= n {
            if run.closed && d <= run.total {
                let a = run.pts[n - 1];
                let b = run.pts[0];
                let f = (d - run.at[n - 1]) / js::max(1e-9, run.total - run.at[n - 1]);
                return V { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f };
            }
            return run.pts[n - 1];
        }
        let a = run.pts[i - 1];
        let b = run.pts[i];
        let f = (d - run.at[i - 1]) / js::max(1e-9, run.at[i] - run.at[i - 1]);
        V { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f }
    };
    let push = |p: V, d: f64, pts: &mut Vec<V>, w: &mut Vec<f64>| {
        if let Some(l) = pts.last() {
            if len(sub(*l, p)) < 1e-6 {
                return;
            }
        }
        pts.push(p);
        w.push(width_of(d));
    };
    push(at(from), from, &mut pts, &mut w);
    for i in 0..run.pts.len() {
        if run.at[i] > from + 1e-6 && run.at[i] < to - 1e-6 {
            push(run.pts[i], run.at[i], &mut pts, &mut w);
        }
    }
    push(at(to), to, &mut pts, &mut w);
    Piece { pts, w }
}

/// The outline, as polygons, of a line of changing width along an open run of points.
fn piece_area(piece: &Piece, spec: &Spec, out: &mut Vec<Polygon>) {
    let (pts, w) = (&piece.pts, &piece.w);
    let n = pts.len();
    if n < 2 {
        return;
    }
    // Cut into runs at corners; each run is a strip, the corners get a join of their own.
    let mut dirs: Vec<V> = Vec::new();
    for i in 0..n - 1 {
        dirs.push(unit(sub(pts[i + 1], pts[i])));
    }
    let mut cuts: Vec<usize> = vec![0];
    for i in 1..n - 1 {
        let c = js::max(-1.0, js::min(1.0, dirs[i - 1].x * dirs[i].x + dirs[i - 1].y * dirs[i].y));
        if c.acos() * (180.0 / std::f64::consts::PI) >= CORNER {
            cuts.push(i);
        }
    }
    cuts.push(n - 1);
    for k in 0..cuts.len() - 1 {
        let mut p: Vec<V> = pts[cuts[k]..cuts[k + 1] + 1].to_vec();
        let mut ww: Vec<f64> = w[cuts[k]..cuts[k + 1] + 1].to_vec();
        if p.len() < 2 {
            continue;
        }
        // A square end reaches half a width past the point.
        if spec.cap == LineCap::Square {
            if k == 0 {
                let d = dirs[0];
                let first = V { x: p[0].x - d.x * ww[0] * spec.width * 0.5, y: p[0].y - d.y * ww[0] * spec.width * 0.5 };
                p.insert(0, first);
                ww.insert(0, ww[0]);
            }
            if k == cuts.len() - 2 {
                let d = dirs[dirs.len() - 1];
                let e = p[p.len() - 1];
                let we = ww[ww.len() - 1];
                p.push(V { x: e.x + d.x * we * spec.width * 0.5, y: e.y + d.y * we * spec.width * 0.5 });
                ww.push(we);
            }
        }
        let m = p.len();
        let mut left: Vec<Pair> = Vec::new();
        let mut right: Vec<Pair> = Vec::new();
        for i in 0..m {
            let d_prev = if i > 0 { unit(sub(p[i], p[i - 1])) } else { unit(sub(p[1], p[0])) };
            let d_next = if i < m - 1 { unit(sub(p[i + 1], p[i])) } else { d_prev };
            let mut nx = -(d_prev.y + d_next.y);
            let mut ny = d_prev.x + d_next.x;
            let h = js::hypot(nx, ny);
            let nl = if h == 0.0 || h.is_nan() { 1.0 } else { h };
            nx /= nl;
            ny /= nl;
            // On a gentle bend the offset is a little longer, so the line keeps its width.
            let cos_half = js::max(0.5, nx * -d_prev.y + ny * d_prev.x);
            let r = (ww[i] * spec.width) / 2.0 / cos_half;
            left.push([q(p[i].x + nx * r), q(p[i].y + ny * r)]);
            right.push([q(p[i].x - nx * r), q(p[i].y - ny * r)]);
        }
        right.reverse();
        left.extend(right);
        out.push(vec![left]);
    }
    // Round ends, and a join at every corner.
    let r0 = (w[0] * spec.width) / 2.0;
    let r1 = (w[n - 1] * spec.width) / 2.0;
    if spec.cap == LineCap::Round {
        if r0 > 0.05 {
            out.push(circle_poly(pts[0].x, pts[0].y, r0));
        }
        if r1 > 0.05 {
            out.push(circle_poly(pts[n - 1].x, pts[n - 1].y, r1));
        }
    }
    for c in 1..cuts.len() - 1 {
        let i = cuts[c];
        let r = (w[i] * spec.width) / 2.0;
        if r <= 0.05 {
            continue;
        }
        join_at(pts[i], dirs[i - 1], dirs[i], r, &spec.join, out);
    }
}

/// What fills the outside of a corner: a round cap, a bevel, or a miter point.
fn join_at(p: V, a: V, b: V, r: f64, join: &LineJoin, out: &mut Vec<Polygon>) {
    if *join == LineJoin::Round {
        out.push(circle_poly(p.x, p.y, r));
        return;
    }
    let cross = a.x * b.y - a.y * b.x;
    let dot = a.x * b.x + a.y * b.y;
    let turn = cross.abs().atan2(dot);
    let s = if cross > 0.0 { -1.0 } else { 1.0 };
    let ax = p.x - a.y * r * s;
    let ay = p.y + a.x * r * s;
    let bx = p.x - b.y * r * s;
    let by = p.y + b.x * r * s;
    let miter = 1.0 / js::max(1e-6, (turn / 2.0).cos());
    if *join == LineJoin::Miter && miter <= 4.0 {
        let mx = (ax + bx) / 2.0 - p.x;
        let my = (ay + by) / 2.0 - p.y;
        let h = js::hypot(mx, my);
        let ml = if h == 0.0 || h.is_nan() { 1.0 } else { h };
        out.push(vec![vec![[q(p.x), q(p.y)], [q(ax), q(ay)], [q(p.x + (mx / ml) * r * miter), q(p.y + (my / ml) * r * miter)], [q(bx), q(by)]]]);
    } else {
        out.push(vec![vec![[q(p.x), q(p.y)], [q(ax), q(ay)], [q(bx), q(by)]]]);
    }
}

/// A closed run of changing width, as a ring with a hole (or, with corners, strips).
fn ring_strip(run: &Run, spec: &Spec, width_of: &dyn Fn(f64) -> f64, out: &mut Vec<Polygon>) {
    let pts = &run.pts;
    let n = pts.len();
    let mut dirs: Vec<V> = Vec::new();
    for i in 0..n {
        dirs.push(unit(sub(pts[(i + 1) % n], pts[i])));
    }
    let mut sharp: Vec<usize> = Vec::new();
    for i in 0..n {
        let d0 = dirs[(i + n - 1) % n];
        let d1 = dirs[i];
        if js::max(-1.0, js::min(1.0, d0.x * d1.x + d0.y * d1.y)).acos() * (180.0 / std::f64::consts::PI) >= CORNER {
            sharp.push(i);
        }
    }
    if sharp.is_empty() {
        let mut left: Vec<Pair> = Vec::new();
        let mut right: Vec<Pair> = Vec::new();
        for i in 0..n {
            let d_prev = dirs[(i + n - 1) % n];
            let d_next = dirs[i];
            let mut nx = -(d_prev.y + d_next.y);
            let mut ny = d_prev.x + d_next.x;
            let h = js::hypot(nx, ny);
            let nl = if h == 0.0 || h.is_nan() { 1.0 } else { h };
            nx /= nl;
            ny /= nl;
            let cos_half = js::max(0.5, nx * -d_prev.y + ny * d_prev.x);
            let r = (width_of(run.at[i]) * spec.width) / 2.0 / cos_half;
            left.push([q(pts[i].x + nx * r), q(pts[i].y + ny * r)]);
            right.push([q(pts[i].x - nx * r), q(pts[i].y - ny * r)]);
        }
        out.push(vec![left, right]);
        return;
    }
    // Start at a corner and walk round: an open run that ends where it began, then the joins.
    let start = sharp[0];
    let mut rot: Vec<V> = Vec::new();
    let mut rot_at: Vec<f64> = Vec::new();
    for j in 0..=n {
        let i = (start + j) % n;
        rot.push(pts[i]);
        rot_at.push(if j == n { run.total } else { run.at[i] });
    }
    let piece = Piece { pts: rot, w: rot_at.iter().map(|&d| width_of(d)).collect() };
    let butt = Spec { cap: LineCap::Butt, ..spec.clone() };
    piece_area(&piece, &butt, out);
    let i = start;
    let r = (width_of(run.at[i]) * spec.width) / 2.0;
    if r > 0.05 {
        join_at(pts[i], dirs[(i + n - 1) % n], dirs[i], r, &spec.join, out);
    }
}

fn dot_area(run: &Run, d: f64, spec: &Spec, r: f64, out: &mut Vec<Polygon>) {
    let p = slice(run, js::max(0.0, d - 0.5), js::min(run.total, d + 0.5), &|_| 1.0);
    let at = p.pts.get(p.pts.len() / 2).copied().unwrap_or(run.pts[0]);
    if spec.cap == LineCap::Round {
        out.push(circle_poly(at.x, at.y, r));
    } else if spec.cap == LineCap::Square {
        let dir = if p.pts.len() > 1 { unit(sub(p.pts[p.pts.len() - 1], p.pts[0])) } else { V { x: 1.0, y: 0.0 } };
        let nx = -dir.y * r;
        let ny = dir.x * r;
        let tx = dir.x * r;
        let ty = dir.y * r;
        out.push(vec![vec![[q(at.x - tx + nx), q(at.y - ty + ny)], [q(at.x + tx + nx), q(at.y + ty + ny)], [q(at.x + tx - nx), q(at.y + ty - ny)], [q(at.x - tx - nx), q(at.y - ty - ny)]]]);
    }
}

/// The area a line covers when it changes width along its length and/or is dashed, as curves. None when it can't be
/// worked out (the caller then draws the plain line).
pub fn line_area_styled(paths: &[SubPath], st: &PathStroke, bake_dashes: bool) -> Option<Vec<SubPath>> {
    let widths = clean_widths(st.widths.as_deref());
    let dash = if bake_dashes || widths.is_some() { dash_px(Some(st)) } else { None };
    let mut polys: Vec<Polygon> = Vec::new();
    let spec = Spec { width: st.width, join: st.join.clone(), cap: st.cap.clone() };
    for sp in paths {
        let run = flatten(sp);
        if run.pts.len() < 2 || !(run.total > 0.0) {
            continue;
        }
        let width_of = |d: f64| width_at(widths.as_deref(), if run.total > 0.0 { js::min(1.0, js::max(0.0, d / run.total)) } else { 0.0 });
        let Some(dash) = &dash else {
            if run.closed {
                ring_strip(&run, &spec, &width_of, &mut polys);
            } else {
                piece_area(&slice(&run, 0.0, run.total, &width_of), &spec, &mut polys);
            }
            continue;
        };
        for (a, b) in dash_windows(run.total, dash, dash_offset_px(st)) {
            if b - a < 1e-6 {
                dot_area(&run, a, &spec, (width_of(a) * st.width) / 2.0, &mut polys);
                continue;
            }
            piece_area(&slice(&run, a, b, &width_of), &spec, &mut polys);
        }
    }
    if polys.is_empty() {
        return None;
    }
    let g: Option<Geom> = if polys.len() == 1 {
        Some(vec![polys[0].clone()])
    } else {
        let rest: Vec<Geom> = polys[1..].iter().map(|p| vec![p.clone()]).collect();
        union(&vec![polys[0].clone()], &rest)
    };
    let g = g.filter(|g| !g.is_empty())?;
    let fit = js::min(0.12, js::max(0.01, st.width * 0.04));
    Some(geom_to_sub_paths(&g, &SubPathOptions { min_area: Some(0.01), fit: Some(fit), flat: Some(js::min(0.02, fit / 3.0)) }))
}

// ---------------------------------------------------------------- arrow heads

/// How long a head is, in document pixels.
pub fn head_length(st: &PathStroke) -> f64 {
    let size = match st.arrow_size {
        Some(s) if s > 0.0 => s,
        _ => 4.0,
    };
    js::max(6.0, size * st.width)
}

/// How far a head's tip sits past where the line itself should stop (as a share of the head's length).
fn head_trim(h: &ArrowHead) -> f64 {
    match h {
        ArrowHead::Triangle => 0.7,
        ArrowHead::Open | ArrowHead::Dot | ArrowHead::Bar => 0.0,
        // The table has no such word, so the TypeScript multiplies by undefined and gets NaN, which trims nothing.
        ArrowHead::Other(_) => f64::NAN,
    }
}

#[derive(Clone)]
struct Seg {
    a: V,
    b: V,
    c1: Option<V>,
    c2: Option<V>,
}

fn segs_of(sp: &SubPath) -> Vec<Seg> {
    let p = crate::bezier::sp_points(sp);
    let mut out: Vec<Seg> = Vec::new();
    for i in 1..p.len() {
        let (c1, c2) = match (&p[i].c1, &p[i].c2) {
            (Some(c1), Some(c2)) => (Some(V { x: c1.x, y: c1.y }), Some(V { x: c2.x, y: c2.y })),
            _ => (None, None),
        };
        out.push(Seg { a: pv(&p[i - 1]), b: pv(&p[i]), c1, c2 });
    }
    out
}

fn vec2(v: V) -> Vec2 {
    Vec2 { x: v.x, y: v.y, rest: Default::default() }
}

fn from_segs(segs: &[Seg]) -> Option<SubPath> {
    if segs.is_empty() {
        return None;
    }
    let mut pts: Vec<PathPoint> = vec![path_point(segs[0].a.x, segs[0].a.y)];
    for s in segs {
        let mut p = path_point(s.b.x, s.b.y);
        if let (Some(c1), Some(c2)) = (s.c1, s.c2) {
            p.c1 = Some(vec2(c1));
            p.c2 = Some(vec2(c2));
        }
        pts.push(p);
    }
    Some(sub_path(pts, false))
}

fn lerp_v(a: V, b: V, t: f64) -> V {
    V { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }
}

fn seg_length(s: &Seg) -> f64 {
    let (Some(c1), Some(c2)) = (s.c1, s.c2) else { return len(sub(s.b, s.a)) };
    let mut l = 0.0;
    let mut prev = s.a;
    for i in 1..=16 {
        let p = eval_cubic(&[s.a, c1, c2, s.b], i as f64 / 16.0);
        l += len(sub(p, prev));
        prev = p;
    }
    l
}

/// The path with `d` document pixels taken off its end (curves cut exactly where they are). None when nothing is left.
pub fn trim_end(sp: &SubPath, d: f64) -> Option<SubPath> {
    let mut segs = segs_of(sp);
    let mut left = d;
    while let Some(s) = segs.last().cloned() {
        let l = seg_length(&s);
        if l <= left + 1e-6 {
            left -= l;
            segs.pop();
            continue;
        }
        if left <= 1e-9 {
            break;
        }
        // Find where along this segment `left` remains, by sampling its length.
        let keep = l - left;
        let mut t = keep / l;
        let n = segs.len();
        if let (Some(c1), Some(c2)) = (s.c1, s.c2) {
            let mut acc = 0.0;
            let mut prev = s.a;
            t = 1.0;
            for i in 1..=32 {
                let p = eval_cubic(&[s.a, c1, c2, s.b], i as f64 / 32.0);
                let dl = len(sub(p, prev));
                if acc + dl >= keep {
                    t = ((i - 1) as f64 + (keep - acc) / js::max(1e-9, dl)) / 32.0;
                    break;
                }
                acc += dl;
                prev = p;
            }
            // de Casteljau: the first part of the curve, up to t.
            let ab = lerp_v(s.a, c1, t);
            let bc = lerp_v(c1, c2, t);
            let cd = lerp_v(c2, s.b, t);
            let abc = lerp_v(ab, bc, t);
            let bcd = lerp_v(bc, cd, t);
            let m = lerp_v(abc, bcd, t);
            segs[n - 1] = Seg { a: s.a, c1: Some(ab), c2: Some(abc), b: m };
        } else {
            segs[n - 1] = Seg { a: s.a, b: lerp_v(s.a, s.b, t), c1: None, c2: None };
        }
        break;
    }
    from_segs(&segs)
}

/// The path the other way round, curves and all.
pub fn reverse_path(sp: &SubPath) -> SubPath {
    let p = crate::bezier::sp_points(sp);
    let n = p.len();
    let mut out: Vec<PathPoint> = Vec::new();
    for k in 0..n {
        let src = &p[n - 1 - k];
        let mut pt = path_point(src.x, src.y);
        if k >= 1 {
            let after = &p[n - k];
            if let (Some(c1), Some(c2)) = (&after.c1, &after.c2) {
                pt.c1 = Some(c2.clone());
                pt.c2 = Some(c1.clone());
            }
        }
        out.push(pt);
    }
    sub_path(out, sp.closed)
}

/// Where the line is `dist` back from its end.
fn point_back(sp: &SubPath, dist: f64) -> V {
    let mut open = sp.clone();
    open.closed = false;
    let run = flatten(&open);
    let target = js::max(0.0, run.total - dist);
    for i in 1..run.pts.len() {
        if run.at[i] >= target {
            let f = (target - run.at[i - 1]) / js::max(1e-9, run.at[i] - run.at[i - 1]);
            return lerp_v(run.pts[i - 1], run.pts[i], f);
        }
    }
    run.pts[0]
}

/// Whether a head is painted as an area or drawn as a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadKind {
    /// Painted with the line's colour as an area.
    Fill,
    /// Drawn as a line of the line's width.
    Line,
}

/// One arrow head.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// Area or line.
    pub kind: HeadKind,
    /// Its outline.
    pub paths: Vec<SubPath>,
    /// The cap, for a line.
    pub cap: Option<LineCap>,
}

fn closed_poly(pts: &[V]) -> SubPath {
    sub_path(pts.iter().map(|p| path_point(p.x, p.y)).collect(), true)
}

const KAPPA: f64 = 0.5522847498307936;

/// The head for the end of `sp` (its last point is the tip). None when the line has no direction.
pub fn head_for(sp: &SubPath, kind: &ArrowHead, st: &PathStroke) -> Option<Head> {
    let pts = crate::bezier::sp_points(sp);
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let tip = pv(&pts[n - 1]);
    let l = head_length(st);
    let back = point_back(sp, js::max(0.5, js::min(l * 0.6, 40.0)));
    let d = unit(sub(tip, back));
    if len(sub(tip, back)) < 1e-6 {
        return None;
    }
    let nrm = V { x: -d.y, y: d.x };
    let at = |along: f64, side: f64| V { x: tip.x + d.x * along + nrm.x * side, y: tip.y + d.y * along + nrm.y * side };
    match kind {
        ArrowHead::Triangle => return Some(Head { kind: HeadKind::Fill, paths: vec![closed_poly(&[at(0.0, 0.0), at(-l, l * 0.42), at(-l, -l * 0.42)])], cap: None }),
        ArrowHead::Open => {
            let p = [at(-l * 0.87, l * 0.5), at(0.0, 0.0), at(-l * 0.87, -l * 0.5)];
            return Some(Head { kind: HeadKind::Line, paths: vec![sub_path(p.iter().map(|v| path_point(v.x, v.y)).collect(), false)], cap: Some(LineCap::Round) });
        }
        ArrowHead::Bar => {
            let p = [at(0.0, l * 0.5), at(0.0, -l * 0.5)];
            return Some(Head { kind: HeadKind::Line, paths: vec![sub_path(p.iter().map(|v| path_point(v.x, v.y)).collect(), false)], cap: Some(LineCap::Butt) });
        }
        _ => {}
    }
    let r = js::max(l * 0.38, st.width * 0.9);
    let k = r * KAPPA;
    let c = tip;
    let with = |x: f64, y: f64, c1: (f64, f64), c2: (f64, f64)| {
        let mut p = path_point(x, y);
        p.c1 = Some(vec2(V { x: c1.0, y: c1.1 }));
        p.c2 = Some(vec2(V { x: c2.0, y: c2.1 }));
        p
    };
    Some(Head {
        kind: HeadKind::Fill,
        paths: vec![sub_path(
            vec![
                with(c.x + r, c.y, (c.x + r, c.y - k), (c.x + k, c.y - r)),
                with(c.x, c.y + r, (c.x + r, c.y + k), (c.x + k, c.y + r)),
                with(c.x - r, c.y, (c.x - k, c.y + r), (c.x - r, c.y + k)),
                with(c.x, c.y - r, (c.x - r, c.y - k), (c.x - k, c.y - r)),
            ],
            true,
        )],
        cap: None,
    })
}

// ---------------------------------------------------------------- the whole outline

/// One plain shape the outline turns into, and what it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokePart {
    /// What it is for (so a writer can match the same part from frame to frame).
    pub role: String,
    /// The shape.
    pub shape: PathShape,
}

/// What [`expand_stroke`] may be told.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExpandOptions {
    /// Put dashes into the geometry (for a writer that can't dash a gradient line).
    pub bake_dashes: bool,
    /// Always give the fill and the line as parts of their own, so frames with and without the style pair up.
    pub split: bool,
}

/// A path shape as the plain shapes that paint it. With no dashes, heads or width changes it is just the shape itself.
pub fn expand_stroke(s: &PathShape, opts: ExpandOptions) -> Vec<StrokePart> {
    let st = s.stroke.as_ref();
    if st.is_none() || !has_line_style(st) {
        if !opts.split {
            return vec![StrokePart { role: "main".into(), shape: s.clone() }];
        }
        let mut parts: Vec<StrokePart> = Vec::new();
        if truthy_str(s.fill.as_deref()) {
            parts.push(StrokePart { role: "fill".into(), shape: PathShape { stroke: None, ..s.clone() } });
        }
        if st.is_some() {
            parts.push(StrokePart { role: "line".into(), shape: PathShape { id: format!("{}~line", s.id), fill: None, fill_gradient: None, ..s.clone() } });
        }
        return parts;
    }
    let st = st.unwrap();
    if trim_active(st.trim.as_ref()) {
        return trimmed_parts(s, st, opts);
    }
    build(s, st, opts)
}

/// A shape whose outline is trimmed: the fill as it is (a trim only hides the line), and the line cut down to its window,
/// which then has its dashes, heads and widths put on like any other line.
fn trimmed_parts(s: &PathShape, st: &PathStroke, opts: ExpandOptions) -> Vec<StrokePart> {
    let plain = PathStroke { trim: None, ..st.clone() };
    let cut = PathShape { id: format!("{}~trim", s.id), paths: trim_sub_paths(&s.paths, st.trim.as_ref()).into_owned(), fill: None, fill_gradient: None, stroke: Some(plain), ..s.clone() };
    let mut parts: Vec<StrokePart> = Vec::new();
    if truthy_str(s.fill.as_deref()) {
        parts.push(StrokePart { role: "fill".into(), shape: PathShape { stroke: None, stroke_gradient: None, ..s.clone() } });
    }
    for p in expand_stroke(&cut, ExpandOptions { split: false, ..opts }) {
        parts.push(StrokePart { role: if p.role == "main" { "line".into() } else { p.role }, shape: p.shape });
    }
    parts
}

fn build(s: &PathShape, st: &PathStroke, opts: ExpandOptions) -> Vec<StrokePart> {
    let mut parts: Vec<StrokePart> = Vec::new();
    let widths = clean_widths(st.widths.as_deref());
    let l = head_length(st);
    let mut heads: Vec<(String, Head)> = Vec::new();
    // The line stops short of a solid head, so its end doesn't poke out round the tip.
    let mut lined: Vec<SubPath> = Vec::new();
    let mut trimmed = false;
    for (i, sp) in s.paths.iter().enumerate() {
        if sp.closed || crate::bezier::sp_points(sp).len() < 2 {
            lined.push(sp.clone());
            continue;
        }
        let mut line: Option<SubPath> = Some(sp.clone());
        if head_on(&st.arrow_end) {
            let kind = st.arrow_end.as_ref().unwrap();
            if let Some(h) = head_for(sp, kind, st) {
                heads.push((format!("e{i}"), h));
            }
            let cut = head_trim(kind) * l;
            if cut > 0.0 && line.is_some() {
                line = trim_end(line.as_ref().unwrap(), cut);
                trimmed = true;
            }
        }
        if head_on(&st.arrow_start) && line.is_some() {
            let kind = st.arrow_start.as_ref().unwrap();
            let rev = reverse_path(sp);
            if let Some(h) = head_for(&rev, kind, st) {
                heads.push((format!("s{i}"), h));
            }
            let cut = head_trim(kind) * l;
            if cut > 0.0 {
                let back = trim_end(&reverse_path(line.as_ref().unwrap()), cut).unwrap_or_else(|| sub_path(Vec::new(), false));
                let again = reverse_path(&back);
                line = if crate::bezier::sp_points(&again).is_empty() { None } else { Some(again) };
                trimmed = true;
            }
        }
        if let Some(line) = line {
            lined.push(line);
        }
    }

    let baked = widths.is_some() || (opts.bake_dashes && dash_px(Some(st)).is_some());
    let copy_keys = |mut to: PathShape| -> PathShape {
        if truthy_str(s.origin.as_deref()) {
            to.origin = s.origin.clone();
        }
        if truthy_str(s.group.as_deref()) {
            to.group = s.group.clone();
        }
        to
    };
    let line_shape: Option<PathShape> = if baked {
        let area = line_area_styled(&lined, st, opts.bake_dashes).filter(|a| !a.is_empty());
        if let Some(area) = area {
            let mut ls = new_path(format!("{}~line", s.id), area, Some(st.color.clone()), None, s.opacity);
            if s.stroke_gradient.is_some() {
                ls.fill_gradient = s.stroke_gradient.clone();
            }
            Some(ls)
        } else {
            // Could not be worked out: the plain line, so nothing goes missing.
            Some(PathShape { id: format!("{}~line", s.id), paths: lined.clone(), fill: None, fill_gradient: None, stroke: Some(PathStroke { widths: None, ..st.clone() }), ..s.clone() })
        }
    } else if !trimmed && !opts.split {
        // Dashes only: the shape as it is, the writer dashes it.
        None
    } else {
        Some(PathShape { id: format!("{}~line", s.id), paths: lined.clone(), fill: None, fill_gradient: None, ..s.clone() })
    };

    match line_shape {
        None => parts.push(StrokePart { role: "main".into(), shape: s.clone() }),
        Some(ls) => {
            if truthy_str(s.fill.as_deref()) {
                parts.push(StrokePart { role: "fill".into(), shape: PathShape { stroke: None, stroke_gradient: None, ..s.clone() } });
            }
            parts.push(StrokePart { role: "line".into(), shape: copy_keys(ls) });
        }
    }
    for (role, head) in heads {
        let mut base = new_path(format!("{}~{}", s.id, role), head.paths.clone(), None, None, s.opacity);
        if head.kind == HeadKind::Fill {
            base.fill = Some(st.color.clone());
            if s.stroke_gradient.is_some() {
                base.fill_gradient = s.stroke_gradient.clone();
            }
        } else {
            base.stroke = Some(PathStroke { color: st.color.clone(), width: st.width, join: LineJoin::Round, cap: head.cap.clone().unwrap_or(LineCap::Round), dash: None, dash_offset: None, arrow_start: None, arrow_end: None, arrow_size: None, widths: None, trim: None, rest: Default::default() });
            if s.stroke_gradient.is_some() {
                base.stroke_gradient = s.stroke_gradient.clone();
            }
        }
        parts.push(StrokePart { role: format!("head-{role}"), shape: copy_keys(base) });
    }
    parts
}

/// A path shape with nothing set but what is given.
pub fn new_path(id: String, paths: Vec<SubPath>, fill: Option<String>, stroke: Option<PathStroke>, opacity: f64) -> PathShape {
    PathShape { id, origin: None, group: None, ext: None, repeat: None, effects: None, paths, fill, stroke, opacity, fill_gradient: None, stroke_gradient: None, rest: Default::default() }
}

// ---------------------------------------------------------------- changing shapes that already exist

/// The shapes with a style change put on the outline of every selected shape that has one. A shape with no outline, a
/// brush line and anything that isn't a path are left as they were (`skipped` counts the selected ones with no outline to
/// change).
pub fn restyle_shapes(shapes: &[Shape], ids: &HashSet<String>, patch: &dyn Fn(&PathStroke) -> StylePatch) -> (Vec<Shape>, usize, usize) {
    let mut changed = 0;
    let mut skipped = 0;
    let out = shapes
        .iter()
        .map(|s| {
            if !ids.contains(crate::shape_util::shape_id(s)) {
                return s.clone();
            }
            let Shape::Path(ps) = s else {
                skipped += 1;
                return s.clone();
            };
            let Some(st) = &ps.stroke else {
                skipped += 1;
                return s.clone();
            };
            let next = apply_patch(st, &patch(st));
            if next == *st {
                return s.clone();
            }
            changed += 1;
            Shape::Path(PathShape { stroke: Some(next), ..ps.clone() })
        })
        .collect();
    (out, changed, skipped)
}
