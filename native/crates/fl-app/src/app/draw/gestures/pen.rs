//! The Pen (`src/tools/pen.ts`): exact lines and curves, point by point. Click for a sharp corner, drag for a smooth curve. Click the first
//! point to close the shape; Enter, Escape or a double-click finishes an open line. Backspace or Undo takes back the last point. Shift keeps
//! a new point at 45 degree steps, Alt while dragging bends just the next side.

use super::ui::{self, ToWin, GRAB_PX};
use crate::app::draw::pending::Then;
use crate::app::draw::shape_tool::Colours;
use crate::app::draw::{colours_of, Cx, Draw, Live, INVISIBLE};
use crate::app::snap::{snap_line_end, snap_pt, SnapShow};
use eframe::egui::{self, Color32};
use fl_doc::store::Store;
use fl_format::types::{LineCap, LineJoin};
use fl_geom::bezier::V;
use fl_geom::line_style::stroke_with_style;
use fl_geom::pen::{drag_handles, from_anchors, Anchor};
use fl_pen::stream::ToolPointer;
use serde_json::{json, Value};

/// Below this drag (screen pixels) a press is a click: a corner.
const DRAG_PX: f64 = 3.0;
const DOUBLE_MS: f64 = 400.0;
/// A point at 45 degree steps from `from`.
pub fn constrain45(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let q = std::f64::consts::PI / 4.0;
    let a = (dy.atan2(dx) / q).round() * q;
    let len = dx.hypot(dy) * (dy.atan2(dx) - a).cos();
    (from.0 + a.cos() * len, from.1 + a.sin() * len)
}

/// A path being drawn with the pen.
#[derive(Default, Clone)]
pub struct PenPath {
    pub anchors: Vec<Anchor>,
    pub closing: bool,
}

impl PenPath {
    pub fn len(&self) -> usize {
        self.anchors.len()
    }

    pub fn add(&mut self, p: (f64, f64)) {
        self.anchors.push(fl_geom::pen::anchor(p.0, p.1));
    }

    /// Pulls handles out of the last point (or, while closing, the first), the out side following the pointer. Alt bends just that side.
    pub fn pull(&mut self, pointer: (f64, f64), only_out: bool) {
        let i = if self.closing { 0 } else { self.anchors.len().wrapping_sub(1) };
        let Some(a) = self.anchors.get_mut(i) else { return };
        let (hin, hout) = drag_handles(V { x: a.x, y: a.y }, V { x: pointer.0, y: pointer.1 });
        a.hout = Some(hout);
        if !only_out {
            a.hin = Some(hin);
        }
    }

    /// Takes the last point away. False when there's nothing left.
    pub fn back(&mut self) -> bool {
        self.anchors.pop();
        !self.anchors.is_empty()
    }

    /// The finished outline. A single point is nothing.
    pub fn sub_path(&self, closed: bool) -> Option<fl_format::types::SubPath> {
        (self.anchors.len() >= 2).then(|| from_anchors(&self.anchors, closed && self.anchors.len() >= 3))
    }
}

/// The shape a finished pen path makes: a closed one gets the fill and outline, an open one is a line.
pub fn pen_shape(sp: &fl_format::types::SubPath, c: &Colours, width: f64, line: &fl_geom::line_style::LineStyleChoice, id: Option<&str>) -> Option<Value> {
    let id = |c: &Colours| { let _ = c; id.map_or_else(crate::app::draw::shape_tool::new_id, String::from) };
    let sp_json = crate::app::draw::stroke::norm(serde_json::to_value(sp).ok()?);
    let outline = |color: &str| {
        let base = fl_format::types::PathStroke { color: color.to_string(), width, join: LineJoin::Round, cap: LineCap::Round, dash: None, dash_offset: None, arrow_start: None, arrow_end: None, arrow_size: None, widths: None, trim: None, rest: Default::default() };
        crate::app::draw::stroke::norm(serde_json::to_value(stroke_with_style(&base, line)).expect("an outline is JSON"))
    };
    if sp.closed {
        if c.fill.is_none() && c.stroke.is_none() {
            return None;
        }
        return Some(json!({"id": id(c), "type": "path", "paths": [sp_json], "fill": c.fill, "stroke": c.stroke.as_deref().map_or(Value::Null, outline), "opacity": 1}));
    }
    // An open line always shows: with the outline set to none it still uses the line colour, like the Line tool.
    Some(json!({"id": id(c), "type": "path", "paths": [sp_json], "fill": Value::Null, "stroke": outline(c.stroke.as_deref().unwrap_or(&c.line)), "opacity": 1}))
}

struct Press {
    at: (f64, f64),
    dragged: bool,
}

pub struct Pen {
    pub path: Option<PenPath>,
    press: Option<Press>,
    last_up: (f64, f64, f64),
    hover: Option<(f64, f64)>,
    /// When the last shape was closed, in the clock's milliseconds.
    pub closed_at: f64,
    /// The pen took an Enter that finished a shape and the key may still be held: its repeats are the pen's too.
    pub enter_held: bool,
}

/// Enter this soon after a shape was closed still belongs to the pen (it means "done"), not to Play (`CLOSE_ENTER_MS`).
pub const CLOSE_ENTER_MS: f64 = 2500.0;

/// `enterEndsClosing`: whether an Enter now is the tail of closing a shape (closed at `closed_at`, or never).
pub fn enter_ends_closing(closed_at: f64, now: f64) -> bool {
    now - closed_at >= 0.0 && now - closed_at < CLOSE_ENTER_MS
}

impl Default for Pen {
    fn default() -> Self {
        Pen { path: None, press: None, last_up: (f64::NEG_INFINITY, 0.0, 0.0), hover: None, closed_at: f64::NEG_INFINITY, enter_held: false }
    }
}

impl Pen {
    pub fn open(&self) -> bool {
        self.path.is_some()
    }

    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }
}

impl Draw {
    /// The line width the pen draws with: the outline thickness, as it comes out through the camera.
    fn pen_width(&self, store: &Store, camera: bool) -> f64 {
        self.shape.stroke * crate::app::draw::pixel::camera_size_factor(store.doc(), store.ui().frame, store.ui().active_layer_id.as_deref(), camera)
    }

    fn near_first(&self, p: (f64, f64), zoom: f64) -> bool {
        self.gest.pen.path.as_ref().is_some_and(|path| path.len() >= 3 && (p.0 - path.anchors[0].x).hypot(p.1 - path.anchors[0].y) * zoom <= GRAB_PX)
    }

    fn near_last(&self, p: (f64, f64), zoom: f64) -> bool {
        self.gest.pen.path.as_ref().is_some_and(|path| path.len() >= 2 && path.anchors.last().is_some_and(|l| (p.0 - l.x).hypot(p.1 - l.y) * zoom <= GRAB_PX))
    }

    /// Where a click would put the point: snapped, from the last point along perspective directions, Shift for 45 degree steps.
    fn pen_placed(&mut self, e: &ToolPointer, zoom: f64, store: &Store) -> ((f64, f64), SnapShow) {
        let sc = self.snap_cx(store);
        let Some(last) = self.gest.pen.path.as_ref().and_then(|p| p.anchors.last().map(|a| (a.x, a.y))) else {
            return snap_pt(&sc, (e.x, e.y), zoom, e.modifier, false, None);
        };
        let (pt, constrained, show) = snap_line_end(&sc, last, (e.x, e.y), zoom, e.modifier, e.shift);
        if e.shift && !constrained {
            return (constrain45(last, (e.x, e.y)), show);
        }
        (pt, show)
    }

    pub(super) fn pen_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.gest.pen.closed_at = f64::NEG_INFINITY;
        if self.gest.pen.path.is_none() && !self.gest_can_edit(cx.store, "The pen") {
            return;
        }
        let (lt, lx, ly) = self.gest.pen.last_up;
        let double = e.time - lt < DOUBLE_MS && (e.x - lx).hypot(e.y - ly) * cx.zoom <= GRAB_PX;
        if self.gest.pen.path.is_some() && self.near_first((e.x, e.y), cx.zoom) {
            if let Some(p) = self.gest.pen.path.as_mut() {
                p.closing = true;
            }
            self.gest.pen.press = Some(Press { at: (e.x, e.y), dragged: false });
            return;
        }
        // A click on the last point, or a double-click, finishes an open line.
        if self.gest.pen.path.is_some() && (self.near_last((e.x, e.y), cx.zoom) || double) {
            return self.pen_finish(cx, false);
        }
        let (p, _) = self.pen_placed(e, cx.zoom, cx.store);
        self.snap_show = SnapShow::default();
        self.gest.pen.path.get_or_insert_with(PenPath::default).add(p);
        self.gest.pen.press = Some(Press { at: p, dragged: false });
        self.live_changed = true;
    }

    pub(super) fn pen_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.gest.pen.hover = Some((e.x, e.y));
        let Some(press) = self.gest.pen.press.as_mut() else { return };
        if self.gest.pen.path.is_none() || (!press.dragged && (e.x - press.at.0).hypot(e.y - press.at.1) * cx.zoom < DRAG_PX) {
            return;
        }
        press.dragged = true;
        if let Some(p) = self.gest.pen.path.as_mut() {
            p.pull((e.x, e.y), e.alt);
        }
        self.live_changed = true;
    }

    pub(super) fn pen_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.gest.pen.last_up = (e.time, e.x, e.y);
        if self.gest.pen.press.take().is_none() {
            return;
        }
        let Some(p) = self.gest.pen.path.as_ref() else { return };
        if p.closing {
            return self.pen_finish(cx, true);
        }
        self.live_changed = true;
    }

    pub(super) fn pen_hover(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let open = self.gest.pen.path.as_ref().is_some_and(|p| p.len() > 0);
        if open && !self.near_first((e.x, e.y), cx.zoom) {
            let (p, show) = self.pen_placed(e, cx.zoom, cx.store);
            self.gest.pen.hover = Some(p);
            self.snap_show = show;
        } else {
            self.gest.pen.hover = Some((e.x, e.y));
        }
        if open {
            self.live_changed = true;
        }
    }

    /// Escape in the middle of a drag keeps the points so far and drops the drag.
    pub(super) fn pen_cancel(&mut self) {
        self.gest.pen.press = None;
        if let Some(p) = self.gest.pen.path.as_mut() {
            p.closing = false;
        }
        self.live_changed = true;
    }

    /// Puts the path into the drawing (one undo step) and starts afresh.
    pub fn pen_finish(&mut self, cx: &mut Cx, closed: bool) {
        let path = self.gest.pen.path.take();
        self.gest.pen.press = None;
        self.live_changed = true;
        let Some(path) = path else { return };
        let Some(sp) = path.sub_path(closed) else { return };
        if closed {
            self.gest.pen.closed_at = crate::app::draw::quick::now() * 1000.0;
        }
        let colours = colours_of(cx.store);
        let width = self.pen_width(cx.store, cx.camera);
        let Some(mut shape) = pen_shape(&sp, &colours, width, &self.shape.line, None) else {
            self.hints.push(INVISIBLE.into());
            return;
        };
        self.with_well_gradients(cx.store, &mut shape);
        let shapes = self.with_mirrors(cx.store, vec![shape]);
        let label = if closed { "Draw with the pen" } else { "Draw a pen line" };
        self.add_drawn_then(cx, label, shapes, Then::Nothing);
    }

    /// Takes the last point back (Backspace, and Undo). The only one left cancels the path.
    pub fn pen_back(&mut self) -> bool {
        let Some(p) = self.gest.pen.path.as_mut() else { return false };
        self.gest.pen.press = None;
        p.closing = false;
        if !p.back() {
            self.gest.pen.path = None;
        }
        self.live_changed = true;
        true
    }

    /// Enter right after closing a shape is the habit of finishing: the pen takes it, so it doesn't start Play and hide the shape. The
    /// repeats of a held Enter are taken too, so key repeat never starts Play either (`onKey`). True when the pen took this one.
    pub fn pen_enter_after_close(&mut self, tool: &str, enter_down: bool) -> bool {
        if !enter_down {
            self.gest.pen.enter_held = false;
        }
        if tool != "pen" || self.gest.pen.path.is_some() {
            return false;
        }
        if self.gest.pen.enter_held {
            return true;
        }
        if !enter_ends_closing(self.gest.pen.closed_at, crate::app::draw::quick::now() * 1000.0) {
            return false;
        }
        self.gest.pen.closed_at = f64::NEG_INFINITY;
        self.gest.pen.enter_held = true;
        true
    }

    /// Does the pen want the Enter that is coming (an open line, a shape just closed, a held Enter)?
    pub fn pen_wants_enter(&self, tool: &str) -> bool {
        tool == "pen" && (self.gest.pen.path.is_some() || self.gest.pen.enter_held || enter_ends_closing(self.gest.pen.closed_at, crate::app::draw::quick::now() * 1000.0))
    }

    /// Enter, Escape or leaving the tool ends an open line.
    pub fn pen_end_open(&mut self, cx: &mut Cx) -> bool {
        if self.gest.pen.path.is_none() {
            return false;
        }
        self.pen_finish(cx, false);
        true
    }

    /// The picture of the path so far, as the shape it would be (and its reflections), for the canvas.
    pub(super) fn pen_live(&self, store: &Store, camera: bool) -> Option<Live> {
        let sp = self.gest.pen.path.as_ref()?.sub_path(false)?;
        let shape = pen_shape(&sp, &colours_of(store), self.pen_width(store, camera), &self.shape.line, Some("live"))?;
        Some(Live::Stroke(self.live_with_mirrors(store, shape)))
    }

    pub(super) fn pen_paint(&self, painter: &egui::Painter, to: ToWin, zoom: f64, ink: Color32) {
        let pen = &self.gest.pen;
        let Some(path) = pen.path.as_ref() else { return };
        if let Some(sp) = path.sub_path(false) {
            ui::guide(painter, to, &fl_geom::hit::flatten_sub_path(&sp), false, ink);
        }
        let Some(last) = path.anchors.last() else { return };
        // The next piece, from the last point to the pointer (curved if the last point has a handle out).
        if let (Some(h), None) = (pen.hover, pen.press.as_ref()) {
            let to_pt = if self.near_first(h, zoom) { (path.anchors[0].x, path.anchors[0].y) } else { h };
            let pts: Vec<(f64, f64)> = match last.hout {
                Some(o) => (0..=24)
                    .map(|i| {
                        let t = i as f64 / 24.0;
                        let (a, b, c) = ((1.0 - t).powi(3), 3.0 * (1.0 - t).powi(2) * t, 3.0 * (1.0 - t) * t * t + t.powi(3));
                        (a * last.x + b * o.x + c * to_pt.0, a * last.y + b * o.y + c * to_pt.1)
                    })
                    .collect(),
                None => vec![(last.x, last.y), to_pt],
            };
            ui::dashed(painter, to, &pts, ink);
        }
        let n = path.len();
        for (i, a) in path.anchors.iter().enumerate() {
            let is_last = i == n - 1;
            let hot = i == 0 && pen.hover.is_some_and(|h| self.near_first(h, zoom));
            ui::anchor(painter, to, a, ink, is_last, is_last || (path.closing && i == 0), hot, i == 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_enter_soon_after_closing_a_shape_is_the_pens_and_a_late_one_is_not() {
        assert!(enter_ends_closing(1000.0, 1000.0));
        assert!(enter_ends_closing(1000.0, 3499.0));
        assert!(!enter_ends_closing(1000.0, 3500.0));
        assert!(!enter_ends_closing(f64::NEG_INFINITY, 5000.0), "nothing was closed");
        assert!(!enter_ends_closing(2000.0, 1000.0), "a clock that went back is not a close");
    }

    #[test]
    fn the_pen_takes_that_enter_once_and_its_repeats_while_the_key_is_held() {
        let mut d = crate::app::draw::Draw::new();
        d.gest.pen.closed_at = crate::app::draw::quick::now() * 1000.0;
        assert!(d.pen_wants_enter("pen"));
        assert!(!d.pen_wants_enter("brush"));
        assert!(d.pen_enter_after_close("pen", true), "the first Enter finishes");
        assert!(d.pen_enter_after_close("pen", true), "the repeats of the held key are the pen's too");
        assert!(!d.pen_enter_after_close("pen", false), "let go, and the next Enter is Play's");
        assert!(!d.pen_enter_after_close("pen", true));
    }
}
