//! Snapping, ported from today's TypeScript (`src/canvas/snapModel.ts`, `snap.ts`, `snapPoints.ts`, `snapShapes.ts`,
//! `snapSpacing.ts` and the helpers in `guides.ts`): shapes, selections and new shapes pull onto guide lines, the page's
//! edges and middle, the square grid, the ends of other lines and the edges of other shapes when they come within a few
//! screen pixels, and equal gaps between shapes show and pull too. Pure: the functions take the plain document, the frame,
//! the selection, the open layer and the settings, and give back the snapped point or move and what to draw (`SnapShow`).
//!
//! Left out for now, and said here so nobody looks for them: the perspective guides and vanishing points (a line end does not
//! follow them), the lines plugins offer as snap sources (the Plugin guides tick has nothing to pull onto), and the isometric
//! grid (only off and the square grid exist here). The pieces that draw the lines (`showSnap`, the overlay) belong to the
//! canvas, which gets them as the `SnapShow` of each call.
//!
//! Held to goldens written by `test/native/snap.gen.test.ts` (`native/goldens/snap`).

// The drawing tools call it and `commands` and `options` drive the settings; a few pieces are only for the tests so far.
#![allow(dead_code, unused_imports)]

pub mod commands;
mod lines;
mod model;
pub mod options;
mod points;
mod shapes;
mod spacing;
#[cfg(test)]
mod tests;

pub use lines::{add_lines, guide_drop, no_targets, snap_box, snap_point, with_guide, Axis, SnapLine, SnapTargets};
pub use model::{picks_from_json, picks_to_json, 
    active_targets, clamp_distance, clamp_draw_distance, describe_snap, draw_targets, nothing_ticked, snap_note_parts, Grid, Picks, SnapContext, SnapPicks, SnapScene, SnapTarget, TargetSet, DRAW_DISTANCE, DRAW_TARGETS, SNAP_DISTANCE, SNAP_TARGETS,
};
pub use points::{far_enough_to_close, nearest_of, point_index_for, pull_to_lines, DrawLines, PointIndex, MAX_SNAP_POINTS};
pub use shapes::{each_visible_shape, other_shapes, OtherShapes, ShapeLines, MAX_SNAP_SHAPES};
pub use spacing::{spacing_axis, spacing_for, Gap, SpacingHit, SpacingResult};

use fl_doc::doc::{find_layer, layers};
use fl_doc::jv::s;
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use serde_json::Value;

/// A point, `(x, y)`, in the document's pixels.
pub type Pt = (f64, f64);

/// A box: where it starts and how big it is.
pub type Rect = ShapeBox;

/// The view choices snapping reads (`viewSettings.ts`), with today's defaults. The app wires it to its preferences.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapSettings {
    /// The master switch for snapping.
    pub snap: bool,
    /// The pen, pencil and brush pull their start and end onto line ends, guides, the grid and the page (needs `snap` too).
    pub snap_draw: bool,
    /// How close (screen pixels) something has to come to snap.
    pub snap_distance: f64,
    /// How close (screen pixels) a stroke's start or end has to be to be pulled.
    pub snap_draw_distance: f64,
    /// Other shapes (and equal gaps) look at every visible vector layer, not just the open one.
    pub snap_all_layers: bool,
    /// Show the document's guide lines (they only snap while they show).
    pub guides: bool,
    /// The document's perspective guides show (they only snap, and shapes only follow them, while they do).
    pub perspective: bool,
    /// A grid over the page: none, or squares.
    pub grid: Grid,
    /// Grid spacing in document pixels.
    pub grid_size: f64,
    /// The ticks, for vector layers, pixel layers and artboards.
    pub picks: SnapPicks,
}

impl Default for SnapSettings {
    fn default() -> SnapSettings {
        SnapSettings {
            snap: true,
            snap_draw: true,
            snap_distance: SNAP_DISTANCE.2,
            snap_draw_distance: DRAW_DISTANCE.2,
            snap_all_layers: true,
            guides: true,
            // The canvas's View setting says (the window copies it in each frame).
            perspective: false,
            grid: Grid::Off,
            grid_size: 32.0,
            picks: SnapPicks::default(),
        }
    }
}

/// What a snap just landed on, for the canvas to draw: lines, equal gaps, a ring round a line end, and the kinds that have
/// no line to draw (`snap.ts`'s shown state).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapShow {
    pub lines: Vec<SnapLine>,
    pub gaps: Vec<Gap>,
    /// The end or path point something landed on (a ring is drawn round it).
    pub mark: Option<Pt>,
    /// What else snapped without a line to draw (an angle step).
    pub notes: Vec<SnapTarget>,
}

impl SnapShow {
    /// What the snap landed on, in order, without repeats (empty when nothing snapped) (`snappedKinds`).
    pub fn kinds(&self) -> Vec<SnapTarget> {
        let mut all: Vec<SnapTarget> = self.lines.iter().filter_map(|l| l.kind).collect();
        if self.mark.is_some() {
            all.push(SnapTarget::Points);
        }
        if !self.gaps.is_empty() {
            all.push(SnapTarget::Spacing);
        }
        all.extend(self.notes.iter().copied());
        let mut out: Vec<SnapTarget> = Vec::new();
        for k in all {
            if !out.contains(&k) {
                out.push(k);
            }
        }
        out
    }

    /// "Snapped to guide and page edge", or empty for nothing.
    pub fn describe(&self) -> String {
        describe_snap(&self.kinds())
    }
}

/// Everything a snap looks at besides the point: the document, which frame, what is selected, the open layer and the settings.
#[derive(Clone, Copy)]
pub struct SnapCx<'a> {
    pub doc: &'a Value,
    pub frame: f64,
    /// The selected shapes' ids (they are what is dragged, so they are never targets while `moving`).
    pub selection: &'a [String],
    /// The open layer's id.
    pub active_layer: Option<&'a str>,
    pub settings: &'a SnapSettings,
    /// How shapes of the extra kinds (text, particles) give their boxes; None means only the drawing basics have boxes.
    pub kinds: Option<&'a ShapeKinds>,
}

impl<'a> SnapCx<'a> {
    pub fn new(doc: &'a Value, frame: f64, selection: &'a [String], active_layer: Option<&'a str>, settings: &'a SnapSettings) -> SnapCx<'a> {
        SnapCx { doc, frame, selection, active_layer, settings, kinds: None }
    }

    /// The same, with the registry of shape kinds (so text and particles give their boxes).
    pub fn with_kinds(mut self, kinds: &'a ShapeKinds) -> SnapCx<'a> {
        self.kinds = Some(kinds);
        self
    }

    /// The kind of work the open layer is: pixel layers have their own ticks (`currentSnapContext`).
    pub fn context(&self) -> SnapContext {
        let l = find_layer(self.doc, self.active_layer).or_else(|| layers(self.doc).last());
        if l.is_some_and(|l| s(l, "kind") == Some("pixel")) { SnapContext::Pixel } else { SnapContext::Vector }
    }

    /// The layer other shapes are taken from: the open one only, unless "All layers" is on.
    fn only_layer(&self) -> Option<&'a str> {
        if self.settings.snap_all_layers { None } else { self.active_layer }
    }

    fn width(&self) -> f64 {
        fl_doc::doc::num(self.doc, "width")
    }
    fn height(&self) -> f64 {
        fl_doc::doc::num(self.doc, "height")
    }
}

/// The snap targets in force for the gesture in hand: none when snapping is off or Ctrl (Cmd) is held (`active`).
fn active(cx: &SnapCx, bypass: bool, ctx: Option<SnapContext>) -> TargetSet {
    let v = cx.settings;
    let scene = SnapScene { guides: v.guides, grid: v.grid, perspective: v.perspective };
    active_targets(v.snap, &v.picks, ctx.unwrap_or_else(|| cx.context()), bypass, scene)
}

/// The vanishing points shapes and lines can follow: only while the perspective guides show and that target is on (`vanishingPoints`).
pub fn vanishing_points(cx: &SnapCx, bypass: bool) -> Vec<(f64, f64)> {
    if !active(cx, bypass, None).has(SnapTarget::Perspective) {
        return Vec::new();
    }
    cx.doc.get("perspective").and_then(|p| p.get("points")).and_then(Value::as_array).map(|a| a.iter().filter_map(|p| Some((p.get("x")?.as_f64()?, p.get("y")?.as_f64()?))).collect()).unwrap_or_default()
}

/// Are Shift angle steps on (for lines, rotations and the pixel line)? Not stopped by Ctrl or the master switch.
pub fn angle_steps(cx: &SnapCx) -> bool {
    active(cx, false, None).has(SnapTarget::Angles)
}

/// Square grid lines across a page, every `size` pixels from the top-left corner (edges included) (`squareLines`).
pub fn square_lines(size: f64, w: f64, h: f64) -> (Vec<f64>, Vec<f64>) {
    let (mut x, mut y) = (Vec::new(), Vec::new());
    if !(size > 0.0) {
        return (x, y);
    }
    let mut v = 0.0;
    while v <= w + 1e-6 {
        x.push(v);
        v += size;
    }
    let mut v = 0.0;
    while v <= h + 1e-6 {
        y.push(v);
        v += size;
    }
    (x, y)
}

/// What to pull onto: lines, and the boxes of the other shapes for equal gaps.
struct Pulls {
    t: Option<SnapTargets>,
    rects: Vec<Rect>,
}

/// The lines to pull onto: the page's edges and middle, guides, a showing square grid and other shapes, each if its tick
/// says so, and the other shapes' boxes for equal gaps. `moving` leaves the selected shapes out (they are what's being
/// dragged). With "All layers" off, other shapes are the ones on the open layer only.
fn pulls(cx: &SnapCx, set: &TargetSet, moving: bool) -> Pulls {
    let mut t = no_targets();
    let doc = cx.doc;
    let (w, h) = (cx.width(), cx.height());
    if set.has(SnapTarget::Page) {
        add_lines(&mut t, SnapTarget::Page, &[0.0, w], &[0.0, h]);
    }
    if set.has(SnapTarget::Centre) {
        add_lines(&mut t, SnapTarget::Centre, &[w / 2.0], &[h / 2.0]);
    }
    if set.has(SnapTarget::Guides) {
        let gs = fl_doc::jv::list(doc, "guides");
        let at = |axis: &str| gs.iter().filter(|g| s(g, "axis") == Some(axis)).map(|g| fl_doc::jv::f(g, "at")).collect::<Vec<f64>>();
        add_lines(&mut t, SnapTarget::Guides, &at("x"), &at("y"));
    }
    if set.has(SnapTarget::Grid) && cx.settings.grid == Grid::Square {
        let (x, y) = square_lines(cx.settings.grid_size, w, h);
        add_lines(&mut t, SnapTarget::Grid, &x, &y);
    }
    // The Plugin guides tick has no lines to add yet.
    let mut rects: Vec<Rect> = Vec::new();
    if set.has(SnapTarget::Shapes) || set.has(SnapTarget::Spacing) {
        let empty = ShapeKinds::new();
        let kinds = cx.kinds.unwrap_or(&empty);
        let skip: &[String] = if moving { cx.selection } else { &[] };
        let o = other_shapes(doc, kinds, cx.frame, skip, cx.only_layer());
        if set.has(SnapTarget::Shapes) {
            add_lines(&mut t, SnapTarget::Shapes, &o.lines.x, &o.lines.y);
        }
        if set.has(SnapTarget::Spacing) {
            rects = o.boxes;
        }
    }
    Pulls { t: if t.is_empty() { None } else { Some(t) }, rects }
}

/// The nearest end of another line, or point of another path, within `tol` (`endNear`). `moving`: leave the selection out.
fn end_near(cx: &SnapCx, p: Pt, tol: f64, moving: bool) -> Option<Pt> {
    let skip: &[String] = if moving { cx.selection } else { &[] };
    point_index_for(cx.doc, cx.frame, skip, cx.only_layer()).nearest(p.0, p.1, tol)
}

fn line_on(lines: &[SnapLine], axis: Axis) -> bool {
    lines.iter().any(|l| l.axis == axis)
}

/// Equal gaps against what line snapping found: a gap wins an axis when no line took it, or when it needs a smaller move.
/// `nudge` is how far the lines already moved the box on that axis. Returns the final moves, the lines left, and the gaps
/// (`withSpacing`).
fn with_spacing(lines: Vec<SnapLine>, nudge: (f64, f64), sp: &SpacingResult) -> ((f64, f64), Vec<SnapLine>, Vec<Gap>) {
    let mut out = lines;
    let mut gaps: Vec<Gap> = Vec::new();
    let mut res = [nudge.0, nudge.1];
    for (k, axis) in [(0usize, Axis::X), (1, Axis::Y)] {
        let Some(hit) = (if k == 0 { &sp.x } else { &sp.y }) else { continue };
        if line_on(&out, axis) && hit.d.abs() >= nudge_of(nudge, k).abs() {
            continue;
        }
        res[k] = hit.d;
        out.retain(|l| l.axis != axis);
        gaps.extend(hit.gaps.iter().copied());
    }
    ((res[0], res[1]), out, gaps)
}

fn nudge_of(n: (f64, f64), k: usize) -> f64 {
    if k == 0 { n.0 } else { n.1 }
}

/// Equal gaps for a dragged corner `p` of a shape drawn from `from`: along each axis the shape's span on the other axis
/// decides which neighbours count (a point would only see the ones level with the pointer) (`cornerSpacing`).
pub fn corner_spacing(from: Pt, p: Pt, rects: &[Rect], tol: f64) -> SpacingResult {
    if rects.is_empty() {
        return SpacingResult::default();
    }
    let w = (p.0 - from.0).abs();
    let h = (p.1 - from.1).abs();
    SpacingResult {
        x: spacing_axis(&Rect { x: p.0, y: from.1.min(p.1), w: 0.0, h }, Axis::X, rects, tol),
        y: spacing_axis(&Rect { x: from.0.min(p.0), y: p.1, w, h: 0.0 }, Axis::Y, rects, tol),
    }
}

/// A point pulled onto the lines that are on (shape corners, line ends) (`snapPt`). `moving`: the selection is what is
/// dragged. `from`: the point is the far corner of a shape drawn from there, so equal gaps look at the whole span.
pub fn snap_pt(cx: &SnapCx, p: Pt, zoom: f64, bypass: bool, moving: bool, from: Option<Pt>) -> (Pt, SnapShow) {
    snap_pt_with(&pt_pulls(cx, bypass, moving), cx.settings.snap_distance, p, zoom, from)
}

/// What a point pulls onto, worked out once so a drag that resizes thousands of shapes does not look at the drawing on every pointer move.
pub struct PtPulls {
    ends: Option<PointIndex>,
    pulls: Pulls,
}

pub fn pt_pulls(cx: &SnapCx, bypass: bool, moving: bool) -> PtPulls {
    let set = active(cx, bypass, None);
    let skip: &[String] = if moving { cx.selection } else { &[] };
    let ends = set.has(SnapTarget::Points).then(|| point_index_for(cx.doc, cx.frame, skip, cx.only_layer()));
    PtPulls { ends, pulls: pulls(cx, &set, moving) }
}

/// `snap_pt` with the pulls already worked out.
pub fn snap_pt_with(pp: &PtPulls, snap_distance: f64, p: Pt, zoom: f64, from: Option<Pt>) -> (Pt, SnapShow) {
    let tol = snap_distance / zoom;
    // The end of another line or a path's point wins over any line: it fixes both ways at once.
    if let Some(q) = pp.ends.as_ref().and_then(|e| e.nearest(p.0, p.1, tol)) {
        return (q, SnapShow { mark: Some(q), ..SnapShow::default() });
    }
    let Pulls { t, rects } = &pp.pulls;
    if t.is_none() && rects.is_empty() {
        return (p, SnapShow::default());
    }
    let (sp0, lines) = match t {
        Some(t) => snap_point(p, t, tol),
        None => (p, Vec::new()),
    };
    let sp = match from {
        Some(f) => corner_spacing(f, p, rects, tol),
        None => spacing_for(&Rect { x: p.0, y: p.1, w: 0.0, h: 0.0 }, rects, tol),
    };
    if sp.x.is_none() && sp.y.is_none() {
        return (sp0, SnapShow { lines, ..SnapShow::default() });
    }
    let (m, lines, gaps) = with_spacing(lines, (sp0.0 - p.0, sp0.1 - p.1), &sp);
    ((p.0 + m.0, p.1 + m.1), SnapShow { lines, gaps, ..SnapShow::default() })
}

/// The end of a line drawn from `a` (Line tool, pen segments) (`snapLineEnd`). With Shift and Angle steps on, the caller
/// takes the 45 degree steps itself (this says `constrained` false and notes "angle step"); otherwise the end is snapped
/// like any point, and `constrained` says Shift was dealt with here (so the caller shouldn't snap to 45 degrees again):
/// that includes Shift doing nothing because Angle steps is off. The perspective directions are not ported.
pub fn snap_line_end(cx: &SnapCx, a: Pt, b: Pt, zoom: f64, bypass: bool, shift: bool) -> (Pt, bool, SnapShow) {
    let set = active(cx, bypass, None);
    let steps = shift && set.has(SnapTarget::Angles);
    if steps {
        return (b, false, SnapShow { notes: vec![SnapTarget::Angles], ..SnapShow::default() });
    }
    let (pt, show) = snap_pt(cx, b, zoom, bypass, false, Some(a));
    (pt, shift, show)
}

/// A box being dragged by (dx, dy) pulled onto the nearest lines and equal gaps (the selection itself is never a target)
/// (`snapMove`).
pub fn snap_move(cx: &SnapCx, box_: Option<Rect>, dx: f64, dy: f64, zoom: f64, bypass: bool) -> ((f64, f64), SnapShow) {
    if box_.is_none() {
        return ((dx, dy), SnapShow::default());
    }
    snap_move_with(&move_pulls(cx, bypass), cx.settings.snap_distance, box_, dx, dy, zoom)
}

/// What a move pulls onto, worked out once so a drag does not look at the whole drawing on every pointer move: the selection is
/// what moves, so what it pulls onto stays as it is for the whole gesture.
pub struct MovePulls(Pulls);

pub fn move_pulls(cx: &SnapCx, bypass: bool) -> MovePulls {
    MovePulls(pulls(cx, &active(cx, bypass, None), true))
}

/// `snap_move` with the pulls already worked out (`snap_distance` is `SnapSettings::snap_distance`).
pub fn snap_move_with(p: &MovePulls, snap_distance: f64, box_: Option<Rect>, dx: f64, dy: f64, zoom: f64) -> ((f64, f64), SnapShow) {
    let Some(b) = box_ else { return ((dx, dy), SnapShow::default()) };
    let Pulls { t, rects } = &p.0;
    if t.is_none() && rects.is_empty() {
        return ((dx, dy), SnapShow::default());
    }
    let tol = snap_distance / zoom;
    let (sx, sy, lines) = match t {
        Some(t) => snap_box(&b, dx, dy, t, tol),
        None => (dx, dy, Vec::new()),
    };
    let sp = spacing_for(&Rect { x: b.x + dx, y: b.y + dy, w: b.w, h: b.h }, rects, tol);
    if sp.x.is_none() && sp.y.is_none() {
        return ((sx, sy), SnapShow { lines, ..SnapShow::default() });
    }
    let (m, lines, gaps) = with_spacing(lines, (sx - dx, sy - dy), &sp);
    ((dx + m.0, dy + m.1), SnapShow { lines, gaps, ..SnapShow::default() })
}

// ---------------------------------------------------------------- the start and end of a freehand stroke

/// Is a stroke's start and end pulled onto things right now (the switch, the tick for the drawing tools, and a vector
/// layer)? Costs nothing when not (`drawSnapOn`).
pub fn draw_snap_on(cx: &SnapCx) -> bool {
    cx.settings.snap && cx.settings.snap_draw && cx.context() == SnapContext::Vector
}

/// Where a stroke's start or end lands.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawSnap {
    pub pt: Pt,
    pub lines: Vec<SnapLine>,
    /// The end or point it landed on (a ring is drawn round it), or None when it landed on lines only.
    pub mark: Option<Pt>,
    /// Kinds with no line to draw (the isometric grid, not ported).
    pub notes: Vec<SnapTarget>,
}

impl DrawSnap {
    /// What to draw for it.
    pub fn show(&self) -> SnapShow {
        SnapShow { lines: self.lines.clone(), gaps: Vec::new(), mark: self.mark, notes: self.notes.clone() }
    }
}

/// Where the pen, pencil or brush's start or end would be pulled to from `p`, or None for nowhere (`findDrawSnap`). Lines
/// and points only (see `DRAW_TARGETS`): a line end or path point wins over lines because it settles both ways at once.
/// `own` is the stroke's own start, once it has gone far enough to be closing a loop. Changes nothing.
pub fn find_draw_snap(cx: &SnapCx, p: Pt, zoom: f64, bypass: bool, own: Option<Pt>) -> Option<DrawSnap> {
    let v = cx.settings;
    if bypass || !v.snap || !v.snap_draw {
        return None;
    }
    let set = draw_targets(&active(cx, false, Some(SnapContext::Vector)));
    if set.is_empty() {
        return None;
    }
    let tol = v.snap_draw_distance / zoom;
    if set.has(SnapTarget::Points) {
        let idx = point_index_for(cx.doc, cx.frame, &[], cx.only_layer());
        if let Some(q) = nearest_of(p, tol, &[idx.nearest(p.0, p.1, tol), own]) {
            return Some(DrawSnap { pt: q, lines: Vec::new(), mark: Some(q), notes: Vec::new() });
        }
    } else if let Some(q) = own.and_then(|o| nearest_of(p, tol, &[Some(o)])) {
        return Some(DrawSnap { pt: q, lines: Vec::new(), mark: Some(q), notes: Vec::new() });
    }
    let guides = if set.has(SnapTarget::Guides) { cx.doc.get("guides").and_then(Value::as_array).map(Vec::as_slice) } else { None };
    let (pt, lines) = pull_to_lines(
        p,
        tol,
        &DrawLines {
            width: cx.width(),
            height: cx.height(),
            page: set.has(SnapTarget::Page),
            centre: set.has(SnapTarget::Centre),
            guides,
            grid: if set.has(SnapTarget::Grid) && v.grid == Grid::Square { Some(v.grid_size) } else { None },
            plugins: None,
        },
    );
    if lines.is_empty() { None } else { Some(DrawSnap { pt, lines, mark: None, notes: Vec::new() }) }
}

/// The stroke has travelled this far (document pixels): is that far enough to close a loop on its own start? (`closesLoop`)
pub fn closes_loop(travelled: f64, zoom: f64, settings: &SnapSettings) -> bool {
    far_enough_to_close(travelled * zoom, settings.snap_draw_distance)
}
