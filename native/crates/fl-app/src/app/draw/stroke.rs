//! A freehand vector stroke in progress (`src/tools/vectorStroke.ts`): collects the points the pen sent, shows the line they make
//! (the shape it would be committed as), and commits one stroke as a single undo step. The brush and the pencil both use it.
//!
//! The first point and the tip are pulled onto the end of another line, a guide, the grid or the page (`EndSnap`, `src/tools/endSnap.ts`).
//!
//! A chalk or charcoal tip on a dry medium carries a Paper tooth effect (`toothEffects`), which the renderer draws as pigment on paper
//! (`fl_render::tooth`). Hold to tidy (`quick.rs`) watches the line while it is drawn. Left out for now: the matte effects of gouache tips.

use fl_doc::doc::uid;
use fl_doc::jv::{num, obj};
use fl_format::types::BrushSettings;
use fl_pen::dynamics::VectorDynamics;
use fl_pen::stream::ToolPointer;
use crate::app::snap::{closes_loop, draw_snap_on, find_draw_snap, SnapCx, SnapShow};
use serde_json::{json, Value};

/// Points closer than this on screen add nothing the eye can see, and would only bloat the file.
pub const MIN_STEP_SCREEN: f64 = 0.35;

/// One point of a line: where, and the 0 to 1 pressure value that sets its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub p: f64,
}

/// A freehand stroke's start and end pulled onto things (the end of another line, a guide, the grid, the page). Only the first point
/// and the tip are ever moved: the middle of a stroke is the hand's own. Two kinds of pull: onto the end of another line (or the stroke's
/// own start), where the line you see ends there as you go (`tip`); onto a guide, the grid or the page, where the stroke stays where
/// the hand is until you let go (`landing`).
#[derive(Default)]
pub struct EndSnap {
    on: bool,
    pub tip: Option<(f64, f64)>,
    pub landing: Option<(f64, f64)>,
    first: Option<(f64, f64)>,
    prev: Option<(f64, f64)>,
    travelled: f64,
    /// What snapped last, for the canvas to show.
    pub show: SnapShow,
}

impl EndSnap {
    pub fn new(sc: &SnapCx) -> EndSnap {
        EndSnap { on: draw_snap_on(sc), ..Default::default() }
    }

    /// The stroke's first point: pulled if it starts near something.
    fn start(&mut self, e: &ToolPointer, zoom: f64, sc: &SnapCx) -> (f64, f64) {
        if !self.on {
            return (e.x, e.y);
        }
        let hit = find_draw_snap(sc, (e.x, e.y), zoom, e.modifier, None);
        self.show = hit.as_ref().map(|h| h.show()).unwrap_or_default();
        let p = hit.map_or((e.x, e.y), |h| h.pt);
        self.first = Some(p);
        self.prev = Some((e.x, e.y));
        p
    }

    /// The pointer moved: works out where the tip would be pulled to. A long stroke can close on its own start.
    fn aim(&mut self, e: &ToolPointer, zoom: f64, sc: &SnapCx) {
        if !self.on {
            return;
        }
        if let Some(p) = self.prev {
            self.travelled += (e.x - p.0).hypot(e.y - p.1);
        }
        self.prev = Some((e.x, e.y));
        let own = self.first.filter(|_| closes_loop(self.travelled, zoom, sc.settings));
        let hit = find_draw_snap(sc, (e.x, e.y), zoom, e.modifier, own);
        self.show = hit.as_ref().map(|h| h.show()).unwrap_or_default();
        self.landing = hit.as_ref().map(|h| h.pt);
        self.tip = hit.and_then(|h| h.mark.map(|_| h.pt));
    }
}

pub struct VectorStroke {
    pub points: Vec<Point>,
    /// The share of full strength at each point, when opacity follows pressure.
    strengths: Vec<f64>,
    /// A pen drew this, so its widths are the pen's own and never worked out from the speed.
    from_pen: bool,
    brush: BrushSettings,
    color: String,
    dynamics: VectorDynamics,
    pub snap: EndSnap,
    /// Which stick the paper tooth streaks come from, the same through the whole line so the preview does not flicker.
    tooth_seed: u32,
    /// The stamp tip's seed for this one line, picked once, so the preview doesn't shimmer and the line kept is the one you saw.
    pub line_seed: f64,
    /// The sheet's paper, for a dry tip that keeps none of its own.
    pub sheet_paper: fl_dab::paper::PaperKind,
    /// A line from a mouse keeps the widths it was drawn with (an even line as wide as its size), rather than having them made up from
    /// how fast it went. A pen's widths are always kept.
    pub even: bool,
    /// Hold to tidy: watches for the pen staying still at the end of the line.
    pub hold: Option<super::quick::QuickHold>,
    /// The pencil's Clean line: the line's width, when the hand's path is to become a few smooth curves of an even width (`clean_line.rs`).
    pub clean: Option<f64>,
    /// A clean line with a square tip: square ends and sharp corners instead of round ones.
    pub clean_square: bool,
    /// The line's outline as far as it is settled, so showing it as it grows does not start over each time (`live_line`).
    grown: std::cell::RefCell<fl_geom::outline::LiveOutline>,
    /// The line last made for the canvas, with what it was made from (how many points, the pulled tip, the mirror).
    last_line: std::cell::RefCell<Option<(LineKey, std::rc::Rc<super::live::LiveLine>)>>,
    /// The tidied shape last shown, with what it was made from (how many points, the pulled tip, the shape).
    held: std::cell::RefCell<Option<((usize, Option<(f64, f64)>, fl_geom::quickshape::QuickShape), Value)>>,
    /// The same for each reflection when mirror drawing is on, in the order the mirror lays them.
    copies: std::cell::RefCell<Vec<Kept>>,
    /// The straight pieces the canvas cut that outline's settled parts into (kept here so they last as long as the line does).
    flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveFlat>>,
    /// A stamp line's stamps as far as they are settled, and the pieces the canvas made of them (`live_lines`).
    stamps: std::cell::RefCell<fl_geom::stamp_live::LiveStamps>,
    stamp_flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveStampFlat>>,
    /// A bristle line's hairs as far as they are settled, and the outlines the canvas made of them (`live_lines`).
    bristles: std::cell::RefCell<fl_geom::bristle_live::LiveBristles>,
    bristle_flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveBristleFlat>>,
}

/// What a mirror reflection of a growing line keeps between frames, as the line itself does (`grown`, `flat`, `stamps`, `stamp_flat`).
#[derive(Default)]
struct Kept {
    grown: fl_geom::outline::LiveOutline,
    flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveFlat>>,
    stamps: fl_geom::stamp_live::LiveStamps,
    stamp_flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveStampFlat>>,
    bristles: fl_geom::bristle_live::LiveBristles,
    bristle_flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveBristleFlat>>,
}

/// A number the way the document keeps it: whole numbers as integers (what JSON written by JavaScript has).
pub fn norm(v: Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(x) if n.is_f64() => num(x),
            _ => Value::Number(n),
        },
        Value::Array(a) => Value::Array(a.into_iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, norm(v))).collect()),
        other => other,
    }
}

impl VectorStroke {
    /// `brush` is the brush with the dynamics' thinning already in it (what `vectorDynamics` hands back as `.brush`).
    pub fn new(brush: BrushSettings, color: &str, dynamics: VectorDynamics, sc: &SnapCx) -> VectorStroke {
        VectorStroke { points: Vec::new(), strengths: Vec::new(), from_pen: false, brush, color: color.to_string(), dynamics, snap: EndSnap::new(sc), tooth_seed: (rand_seed() % 1000) as u32, line_seed: 1.0 + (rand_seed() % (1 << 30)) as f64, sheet_paper: fl_dab::paper::PaperKind::Medium, even: false, hold: None, clean: None, clean_square: false, grown: Default::default(), copies: Default::default(), last_line: Default::default(), held: Default::default(), flat: Default::default(), stamps: Default::default(), stamp_flat: Default::default(), bristles: Default::default(), bristle_flat: Default::default() }
    }

    fn point(&mut self, e: &ToolPointer) -> Point {
        if e.pointer_type == fl_pen::buttons::PointerType::Pen {
            self.from_pen = true;
        }
        Point { x: e.x, y: e.y, p: self.dynamics.width(&e.reading()) }
    }

    /// The whole line's opacity: the average of the strength along it, or 1 when opacity doesn't follow pressure.
    fn opacity(&self) -> f64 {
        if self.strengths.is_empty() {
            return 1.0;
        }
        // The same left-to-right sum a JavaScript `reduce` does.
        self.strengths.iter().fold(0.0, |a, b| a + b) / self.strengths.len() as f64
    }

    pub fn add(&mut self, e: &ToolPointer, zoom: f64, sc: &SnapCx) {
        // Every move counts for the hold, including the ones too small to add a point.
        if let Some(h) = self.hold.as_mut() {
            h.moved(e.x, e.y, e.shift, super::quick::now());
        }
        // The first point may be pulled onto something; after it only the tip is aimed, the middle stays where the hand put it.
        let mut e = *e;
        if self.points.is_empty() {
            let q = self.snap.start(&e, zoom, sc);
            e.x = q.0;
            e.y = q.1;
        } else {
            self.snap.aim(&e, zoom, sc);
        }
        let e = &e;
        if let Some(last) = self.points.last() {
            if (e.x - last.x).hypot(e.y - last.y) * zoom < if self.clean.is_some() { 0.5 } else { MIN_STEP_SCREEN } {
                return;
            }
        }
        let p = self.point(e);
        self.points.push(p);
        if let Some(op) = self.dynamics.opacity(&e.reading()) {
            self.strengths.push(op);
        }
    }

    /// Shift+click: the stroke starts at the end of the last one, so a click lays a straight line from there.
    pub fn start_from_last(&mut self, e: &ToolPointer, from: Option<(f64, f64)>, zoom: f64, sc: &SnapCx) {
        if e.shift {
            if let Some((x, y)) = from {
                self.add(&ToolPointer { x, y, ..*e }, zoom, sc);
            }
        }
        self.add(e, zoom, sc);
    }

    /// The line as it ends now: the pen lifting at `e` counts as a last point of its own.
    pub fn finish(&mut self, e: &ToolPointer, zoom: f64, sc: &SnapCx) {
        self.add(e, zoom, sc);
        if self.clean.is_some() {
            // Where the line is to end (the end of another line, a guide, the grid or the page) becomes its last point.
            self.snap.tip = self.snap.landing;
            return;
        }
        // The very last point always counts, so the stroke ends where the pen lifted (or where it was pulled to).
        let end = self.snap.landing;
        if let (Some(end), Some(last)) = (end, self.points.last().copied()) {
            if self.points.len() > 1 {
                *self.points.last_mut().expect("a last point") = Point { x: end.0, y: end.1, ..last };
                self.snap.tip = None;
                return;
            }
        }
        if let Some(last) = self.points.last() {
            if last.x != e.x || last.y != e.y {
                let at = ToolPointer { x: end.map_or(e.x, |p| p.0), y: end.map_or(e.y, |p| p.1), ..*e };
                let p = self.point(&at);
                self.points.push(p);
            }
        }
        self.snap.tip = None;
    }

    pub fn end(&self) -> Option<(f64, f64)> {
        self.points.last().map(|p| (p.x, p.y))
    }

    /// The points the line is made from: the hand's, the pulled tip as the last one while it shows, and a second one on a lone click.
    fn line_points(&self) -> Vec<Point> {
        let mut pts = self.points.clone();
        // Pulled onto something: the line shows ending there.
        if let Some(t) = self.snap.tip {
            pts.push(Point { x: t.0, y: t.1, p: self.points[self.points.len() - 1].p });
        }
        // A lone click becomes a dot: two identical points make the outline draw a round dab.
        if pts.len() == 1 {
            pts.push(pts[0]);
        }
        pts
    }

    /// The stroke as it would be committed now (`buildStroke`), with `id` for it. None before the first point.
    pub fn shape(&self, id: String) -> Option<Value> {
        if self.points.is_empty() {
            return None;
        }
        let points: Vec<Value> = self.line_points().iter().map(|p| json!({"x": num(p.x), "y": num(p.y), "p": num(p.p)})).collect();
        Some(self.shape_with(id, points))
    }

    /// The stroke's shape round `points` (already as the document keeps them).
    fn shape_with(&self, id: String, points: Vec<Value>) -> Value {
        let mut brush = norm(serde_json::to_value(&self.brush).expect("a brush is JSON"));
        // A stamp line gets a seed of its own, so its jitter is the same every time it is drawn.
        if let Some(tip) = self.brush.tip.as_ref() {
            if fl_geom::tip::uses_seed(&tip.kind) && tip.seed.is_none() {
                brush = norm(serde_json::to_value(fl_geom::tip::brush_for_line(&self.brush, self.line_seed)).expect("a brush is JSON"));
            }
        }
        let mut o = vec![("id", Value::String(id)), ("type", "stroke".into()), ("points", Value::Array(points)), ("brush", brush)];
        if self.from_pen || self.even {
            o.push(("realPressure", json!(true)));
        }
        if let Some(t) = self.brush.tip.as_ref().filter(|_| fl_geom::tip::is_dry(&self.brush)) {
            let medium = fl_media::dry::medium_of(t.dry.as_ref().map(|d| d.as_str()).unwrap_or("")).unwrap_or(fl_media::dry::MEDIA[0]);
            let values = fl_media::tooth::tooth_values(&medium, (t.grain.unwrap_or(1.0) * fl_geom::tip::grain_follow(self.brush.size, t.grain_at)).clamp(0.25, 8.0), self.tooth_seed as f64, t.streak, t.paper.as_ref().and_then(|p| fl_dab::paper::PaperKind::parse(Some(&json!(p.as_str())))).unwrap_or(self.sheet_paper));
            o.push(("effects", json!([{"id": format!("fx_t{}", self.tooth_seed), "kind": "tooth", "values": norm(values)}])));
        }
        o.push(("color", Value::String(self.color.clone())));
        o.push(("opacity", num(self.opacity())));
        obj(o)
    }

    /// Has the pen held still long enough to tidy the line? True when the clean shape just came up.
    pub fn poll_hold(&mut self, now: f64) -> bool {
        // Most frames the pen is still moving: the points are only looked at when the wait is over.
        if !self.hold.as_ref().is_some_and(|h| h.due(now)) {
            return false;
        }
        let pts: Vec<fl_geom::quickshape::QPt> = self.points.iter().map(|p| fl_geom::quickshape::QPt { x: p.x, y: p.y }).collect();
        self.hold.as_mut().is_some_and(|h| h.poll(&pts, now))
    }

    /// The pen is up and `shapes` are what the line (and, with mirror drawing, its reflections after it) become in the document: hands
    /// the outlines the live picture kept to the renderer, so drawing the page again with the line in it does not work them out from the
    /// points again. Nothing for the lines that are not drawn from their outline (`live_line`).
    pub fn seed_renderer(&self, shapes: &[Value], mirror: Mirror) {
        // Most often the line is the one the last live picture was made of, so there is nothing to work out again.
        if let Some(line) = self.live_lines(mirror) {
            for (l, shape) in line.all().zip(shapes) {
                // Stamp and bristle lines are not drawn from an outline.
                if l.stamps.is_none() && l.bristles.is_none() {
                    fl_render::seed_plain_stroke(shape, &l.outline, l.layout.as_ref(), &mut l.flat.borrow_mut());
                }
            }
        }
    }

    /// The line as the canvas can draw it straight from its outline, when it is a plain brush line (no tip, tooth, tidied shape or
    /// clean line): the outline is kept and only its last stretch is worked out again as the line grows. None for the rest, which go
    /// through `live_shape`. It has the very outline the shape would have (`fl_geom::outline::compute_outline_with`).
    #[cfg(test)]
    pub fn live_line(&self) -> Option<std::rc::Rc<super::live::LiveLine>> {
        self.live_lines(None)
    }

    /// `live_line`, and with mirror drawing on (the mirror, the document and the kinds of shape) each reflection as a line of its own,
    /// laid as `fl_doc::shape_geom::transform_shape` would lay it.
    pub fn live_lines(&self, mirror: Mirror) -> Option<std::rc::Rc<super::live::LiveLine>> {
        // A stamp tip and a bristle tip are laid a bit at a time too; the other tips, and a stamp line that would be spread over its stamps' cap,
        // go the whole way.
        let stamped = self.brush.tip.as_ref().is_some_and(|t| t.kind.as_str() == "stamp");
        let bristled = self.brush.tip.as_ref().is_some_and(|t| t.kind.as_str() == "bristle");
        if self.points.is_empty() || self.clean.is_some() || (self.brush.tip.is_some() && !stamped && !bristled) || self.hold.as_ref().is_some_and(|h| h.shape.is_some()) {
            return None;
        }
        // The same line again (asked for twice in a frame, or at the lift): what was made for the last picture.
        let key = (self.points.len(), self.snap.tip, mirror.map(|m| *m.0));
        if let Some((k, line)) = self.last_line.borrow().as_ref() {
            if *k == key {
                return Some(line.clone());
            }
        }
        let input: Vec<[f64; 3]> = self.line_points().iter().map(|p| [p.x, p.y, p.p]).collect();
        let meta = self.shape_with("live".to_string(), Vec::new());
        let mut line = if stamped {
            stamp_line_of(&mut self.stamps.borrow_mut(), self.stamp_flat.clone(), input, meta)?
        } else if bristled {
            bristle_line_of(&mut self.bristles.borrow_mut(), self.bristle_flat.clone(), input, meta)?
        } else {
            line_of(&mut self.grown.borrow_mut(), self.flat.clone(), input, meta)?
        };
        if let Some((m, doc, kinds)) = mirror {
            let mats = m.matrices();
            let mut state = self.copies.borrow_mut();
            state.resize_with(mats.len(), Default::default);
            for (mat, kept) in mats.iter().zip(state.iter_mut()) {
                let input: Vec<[f64; 3]> = line.input.iter().map(|p| {
                    let q = fl_geom::matrix::apply(mat, p[0], p[1]);
                    [q.0, q.1, p[2]]
                }).collect();
                // The shape the document makes of the reflection, without its points: the brush as the reflection has it.
                let mut meta = fl_doc::shape_geom::transform_shape(doc, kinds, &line.meta, mat);
                if let Some(o) = meta.as_object_mut() {
                    for k in ["origin", "group", "repeat"] {
                        o.remove(k);
                    }
                }
                let copy = if stamped { stamp_line_of(&mut kept.stamps, kept.stamp_flat.clone(), input, meta)? } else if bristled { bristle_line_of(&mut kept.bristles, kept.bristle_flat.clone(), input, meta)? } else { line_of(&mut kept.grown, kept.flat.clone(), input, meta)? };
                line.bounds = (line.bounds.0.min(copy.bounds.0), line.bounds.1.min(copy.bounds.1), line.bounds.2.max(copy.bounds.2), line.bounds.3.max(copy.bounds.3));
                line.copies.push(copy);
            }
        }
        let line = std::rc::Rc::new(line);
        *self.last_line.borrow_mut() = Some((key, line.clone()));
        Some(line)
    }

    /// The line as the preview shows it: the clean shape once the pen has held, else the line as drawn.
    pub fn live_shape(&self) -> Option<Value> {
        if let Some(w) = self.clean {
            return super::clean_line::preview_shape(&self.clean_points(), &self.color, w, self.clean_square);
        }
        if let Some(q) = self.hold.as_ref().and_then(|h| h.shape.as_ref()) {
            // The tidied shape only changes when the shape does or the line has grown: the line's points are not made into a shape
            // again for every frame the pen is held.
            let key = (self.points.len(), self.snap.tip, q.clone());
            if let Some((k, v)) = self.held.borrow().as_ref() {
                if *k == key {
                    return Some(v.clone());
                }
            }
            let tidy = super::quick::stroke_to_shape(&self.shape("live".to_string())?, q);
            *self.held.borrow_mut() = Some((key, tidy.clone()));
            return Some(tidy);
        }
        self.shape("live".to_string())
    }

    /// The finished stroke, with its id (made now: the preview never takes one).
    pub fn commit_shape(&self) -> Option<Value> {
        if let Some(w) = self.clean {
            return super::clean_line::clean_line_shape(&self.clean_points(), &self.color, w, self.clean_square);
        }
        self.shape_with_new_id()
    }

    /// The hand's points, and the pulled tip as the line's last point while it shows (`shown`).
    fn clean_points(&self) -> Vec<fl_geom::bezier::V> {
        let mut pts: Vec<fl_geom::bezier::V> = self.points.iter().map(|p| fl_geom::bezier::V { x: p.x, y: p.y }).collect();
        if let (Some(t), Some(last)) = (self.snap.tip, pts.last().copied()) {
            if (t.0 - last.x).hypot(t.1 - last.y) > 1e-6 {
                pts.push(fl_geom::bezier::V { x: t.0, y: t.1 });
            }
        }
        pts
    }

    fn shape_with_new_id(&self) -> Option<Value> {
        if self.points.is_empty() {
            return None;
        }
        self.shape(uid("sh"))
    }
}

/// Something that only has to look random (a stamp line's seed).
fn rand_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 7)).unwrap_or(1)
}

/// What a made line was made from: how many points, the pulled tip and the mirror.
type LineKey = (usize, Option<(f64, f64)>, Option<super::mirror::VectorMirror>);

/// The mirror, the document and the kinds of shape a line's reflections are made with (`VectorStroke::live_lines`).
pub type Mirror<'a> = Option<(&'a super::mirror::VectorMirror, &'a Value, &'a fl_doc::shape_kinds::ShapeKinds)>;

/// One plain line as the canvas draws it: its outline (kept in `grown` between calls), its box and its reach. `meta` is the shape
/// without its points, `input` the points as the outline is made from them.
fn line_of(grown: &mut fl_geom::outline::LiveOutline, flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveFlat>>, input: Vec<[f64; 3]>, meta: Value) -> Option<super::live::LiveLine> {
    let shape: fl_format::types::StrokeShape = serde_json::from_value(meta.clone()).ok()?;
    // Every point at the middle means nothing varied, so widths come from the speed instead. A pen's own widths stand.
    let simulate = shape.real_pressure != Some(true) && input.iter().all(|p| p[2] == 0.5);
    let opts = fl_geom::outline::StrokeOptions::from_brush(&shape.brush, simulate);
    let outline = grown.outline(&input, &opts);
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &input {
        b = (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]));
    }
    let reach = meta["brush"]["size"].as_f64().unwrap_or(8.0) * 2.0 + meta["brush"]["tip"]["size"].as_f64().unwrap_or(0.0);
    let layout = grown.layout();
    Some(super::live::LiveLine { meta, input, outline, bounds: b, reach, layout, flat, stamps: None, bristles: None, copies: Vec::new() })
}

/// One stamp line as the canvas draws it: its stamps, the settled ones kept in `stamps` between calls (and the pieces of them in `flat`). None
/// when the line cannot be laid a bit at a time (`fl_geom::stamp_live::LiveStamps::update`): the caller shows it the whole way.
fn stamp_line_of(stamps: &mut fl_geom::stamp_live::LiveStamps, flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveStampFlat>>, input: Vec<[f64; 3]>, meta: Value) -> Option<super::live::LiveLine> {
    let shape: fl_format::types::StrokeShape = serde_json::from_value(meta.clone()).ok()?;
    flat.borrow_mut().take(&stamps.update(&shape, &input)?);
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &input {
        b = (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]));
    }
    let reach = meta["brush"]["size"].as_f64().unwrap_or(8.0) * 2.0 + meta["brush"]["tip"]["size"].as_f64().unwrap_or(0.0);
    Some(super::live::LiveLine { meta, input, outline: Vec::new(), bounds: b, reach, layout: None, flat: Default::default(), stamps: Some(flat), bristles: None, copies: Vec::new() })
}

/// One bristle line as the canvas draws it: its hairs, the settled ones kept in `bristles` between calls (and the outlines of them in `flat`). None
/// when the line has no hairs to lay a bit at a time (`fl_geom::bristle_live::LiveBristles::update`): the caller shows it the whole way.
fn bristle_line_of(bristles: &mut fl_geom::bristle_live::LiveBristles, flat: std::rc::Rc<std::cell::RefCell<fl_render::LiveBristleFlat>>, input: Vec<[f64; 3]>, meta: Value) -> Option<super::live::LiveLine> {
    let shape: fl_format::types::StrokeShape = serde_json::from_value(meta.clone()).ok()?;
    flat.borrow_mut().take(bristles.update(&shape, &input)?);
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &input {
        b = (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]));
    }
    let reach = meta["brush"]["size"].as_f64().unwrap_or(8.0) * 2.0 + meta["brush"]["tip"]["size"].as_f64().unwrap_or(0.0);
    Some(super::live::LiveLine { meta, input, outline: Vec::new(), bounds: b, reach, layout: None, flat: Default::default(), stamps: None, bristles: Some(flat), copies: Vec::new() })
}
