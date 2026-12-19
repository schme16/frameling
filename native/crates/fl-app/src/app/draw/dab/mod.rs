//! The pixel brush: a stroke of stamped dabs on a pixel layer (`src/dab/painter.ts`, `tools.ts`), drawn by the dab engine in `fl-dab`.
//!
//! The plain Brush on a pixel layer and the Pixel brush (`pixel-brush`) draw the same way, with the brush in hand (`Draw::dab`). The
//! stroke is kept apart from the layer, as Umber's brush is: `session.rs` holds the tiles the stroke has reached and its own picture of
//! them, the canvas shows only that over the page (`canvas/dab_overlay.rs`, a texture per tile on the card, only the rows that changed
//! uploaded), and when the pen lifts the layer's block is written once, as one undo step.
//!
//! The stroke keeps to the pixel selection and lays its mirror images across the mirror lines (`dab_guards`).
//!
//! Left for later: a palette-locked layer (the stroke would need the palette), tile mode, the
//! brush ring, the pen modifier's size and the camera's (`viewSizeFactor`), and the picker and options that choose the brush (the
//! brush in hand is `Draw::dab.brush`, and `--dab-demo` sets it for pictures).

pub mod demo;
pub mod retouch;
pub mod session;
pub mod starters;

#[cfg(test)]
mod tests;

use super::edit::{active_drawing_plain, active_layer, auto_held_at_frame, EditOpts};
use super::pending::Then;
use super::{Cx, Draw};
use fl_dab::dynamics::{drives_from, DynSource, DynTarget};
use fl_dab::sense::{sense_of, PenFields, SpeedMeter};
use fl_dab::soft::EdgeMode;
use fl_dab::spec::{DabBrush, SIZE_RANGE};
use fl_dab::stroke::{DabParams, DabStroke};
use fl_doc::jv::{f_or, list, s};
use fl_doc::path;
use fl_pen::dynamics::{flow_factor, size_factor};
use fl_pen::settings::ToolPen;
use fl_pen::stream::ToolPointer;
use serde_json::{json, Value};
use session::{Block, Session, SessionSurface};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// The tool's id, for the pen's settings (pressure and tilt) and the toolbar.
pub const TOOL_ID: &str = "pixel-brush";

/// A stroke in progress.
pub struct Gesture {
    stroke: DabStroke<SessionSurface>,
    pub session: Rc<RefCell<Session>>,
    /// The blob the stroke started from, when it started from one.
    from: Option<String>,
    meter: SpeedMeter,
    pixel_size: f64,
    pub(in crate::app::draw) brush: DabBrush,
    /// What the undo step is called.
    label: String,
    /// The clone stamp's gap and last spot, when this stroke is one.
    pub(in crate::app::draw) run: Option<retouch::CloneRun>,
}

/// What is being drawn, for the canvas to show over the page.
pub type DabLive = Rc<RefCell<Session>>;

/// The width to paint with, in art pixels, for the pointer (pen pressure and tilt change it when the Pen page says so).
fn width_for(brush: &DabBrush, tp: &ToolPen, tilt: f64, e: &ToolPointer) -> f64 {
    // A brush that sends the pen to its size itself does not get the Pen page's pressure on top, so it never counts twice.
    let k = if drives_from(&brush.dynamics, DynTarget::Size, &[DynSource::Pressure, DynSource::Tilt]) { 1.0 } else { size_factor(tp, tilt, &e.reading()) };
    (brush.size * k).max(1.0).min(SIZE_RANGE.1)
}

fn flow_for(brush: &DabBrush, tp: &ToolPen, e: &ToolPointer) -> f64 {
    let k = if drives_from(&brush.dynamics, DynTarget::Flow, &[DynSource::Pressure, DynSource::Tilt]) { 1.0 } else { flow_factor(tp, &e.reading()) };
    (brush.flow * k).min(1.0)
}

fn fields(e: &ToolPointer) -> PenFields {
    PenFields { has_pressure: e.has_pressure, pressure: e.pressure, tilt_x: e.tilt_x, tilt_y: e.tilt_y, twist: e.twist }
}

/// How the edge is made on a layer: an aliased brush is always crisp, the rest smooth.
pub fn edge_for(aliased: bool) -> EdgeMode {
    if aliased { EdgeMode::Crisp } else { EdgeMode::Smooth }
}

/// The grid a pixel layer is drawn on, in art pixels (`pixelGrid`).
pub fn pixel_grid(doc: &Value, layer: &Value) -> (usize, usize) {
    let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
    ((f_or(doc, "width", 1.0) / ps).ceil().max(1.0) as usize, (f_or(doc, "height", 1.0) / ps).ceil().max(1.0) as usize)
}

/// The drawing a stroke starts from, as its block: none when the frame holds nothing yet or starts a new drawing over an automatic hold.
/// The bytes are the store's own (shared, not copied), and the blob's key comes back too, for the new blob to say what it grew from.
pub(in crate::app::draw) fn block_of(d: Option<&Value>, blobs: &fl_format::load::Blobs, fresh: bool) -> (Block, Option<String>) {
    let Some(d) = d.filter(|d| !fresh && s(d, "kind") == Some("pixel")) else { return (Block::default(), None) };
    let (w, h) = (f_or(d, "width", 0.0) as usize, f_or(d, "height", 0.0) as usize);
    let key = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str);
    match key.and_then(|k| blobs.get_shared(k)) {
        Some(b) if w > 0 && h > 0 && b.len() == w * h * 4 => (Block { x: f_or(d, "x", 0.0) as i64, y: f_or(d, "y", 0.0) as i64, width: w, height: h, pixels: Arc::clone(b) }, key.map(String::from)),
        _ => (Block::default(), None),
    }
}

impl Draw {
    /// The pen came down with the pixel brush (or the Brush on a pixel layer).
    pub(super) fn dab_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let layer = list(cx.store.doc(), "layers")[li.expect("a layer when there is no problem")].clone();
        if s(&layer, "kind") != Some("pixel") {
            self.hints.push("The pixel brush paints pixels, so it needs a pixel layer. Pick one in the timeline first.".into());
            return;
        }
        if fl_doc::jv::has(&layer, "paletteLock") {
            self.hints.push("This layer keeps to its palette, which the pixel brush doesn't follow yet. Unlock the palette on the layer to paint with it.".into());
            return;
        }
        if fl_doc::colour::parse_hex(&cx.store.ui().color).is_none() {
            self.hints.push("That colour isn't something I can paint with. Pick one from the Colours panel.".into());
            return;
        }
        let ui = cx.store.ui();
        let fresh = auto_held_at_frame(&layer, ui.frame);
        let grid = pixel_grid(cx.store.doc(), &layer);
        let drawing = active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame);
        let mut g = self.dab_gesture(&layer, drawing, grid, fresh, true, cx);
        g.add(e, cx);
        let size = g.brush.size;
        self.dab.gesture = Some(g);
        self.live_changed = true;
        self.across_begin(super::across::Kind::Dab, size, true, &layer, e, cx);
    }

    /// The stroke the pixel brush paints on a layer, not yet fed: on `drawing` (its block is the start), on a grid `(w, h)` of art pixels.
    /// `own` is the open board's stroke, which keeps to the pixel selection; the part of a stroke on another board does not.
    fn dab_gesture(&self, layer: &Value, drawing: Option<&Value>, (w, h): (usize, usize), fresh: bool, own: bool, cx: &Cx) -> Gesture {
        let ui = cx.store.ui();
        let colour = fl_doc::colour::parse_hex(&ui.color).expect("the colour was checked");
        let back = ui.fill_color.as_deref().and_then(fl_doc::colour::parse_hex).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64]);
        let (block, from) = block_of(drawing, &cx.store.blobs, fresh);
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let mut raw = Session::new(w, h, ps, block);
        // The size counts page pixels, as a vector brush's does; the session paints art pixels, each `ps` wide.
        let mut brush = self.dab.brush.clone();
        brush.size = (brush.size / ps).max(1.0);
        let mut p = DabParams::new(brush.clone(), colour, edge_for(brush.aliased));
        p.back = back;
        p.wrap = self.px.opts.tile_mode;
        self.dab_guards(&mut raw, &mut p, w, h, own);
        let session = Rc::new(RefCell::new(raw));
        let stroke = DabStroke::new(SessionSurface(session.clone()), p);
        Gesture { stroke, session, from, meter: SpeedMeter::new(), pixel_size: ps, brush, label: "Draw with the pixel brush".into(), run: None }
    }

    /// The part of a pixel brush stroke on another board: begun where the path began and brought up to the pointer (see `ink_part`).
    pub(super) fn dab_part(&mut self, target: &super::across::Target, trail: &[ToolPointer], offset: (f64, f64), cx: &mut Cx) -> Option<super::across::Body> {
        if fl_doc::jv::has(&target.layer, "paletteLock") {
            return None;
        }
        let drawing = fl_format::packed::drawing_plain(cx.store.doc(), &target.drawing_id);
        let mut g = self.dab_gesture(&target.layer, drawing, target.grid, target.blank, false, cx);
        for e in trail {
            g.add(&super::across::Across::shifted(e, offset), cx);
        }
        Some(super::across::Body::Dab(Box::new(g)))
    }

    /// Keeps the stroke inside the pixel selection and lays its mirror images across the mirror lines, as `PixelSession` does for every stroke.
    pub(super) fn dab_guards(&self, session: &mut Session, p: &mut DabParams, w: usize, h: usize, own: bool) {
        use fl_pixel::ink::{make_mirror, Symmetry};
        if let Some(m) = self.px.selection().filter(|_| own) {
            session.set_clip(m);
        }
        let o = &self.px.opts;
        let m = make_mirror(o.symmetry, w, h, o.axis_x, o.axis_y);
        let mode = match m.mode {
            Symmetry::Off => return,
            Symmetry::H => fl_dab::soft::Mirror::H,
            Symmetry::V => fl_dab::soft::Mirror::V,
            Symmetry::Both => fl_dab::soft::Mirror::Both,
        };
        p.mirror = Some(fl_dab::stroke::MirrorLines { mode, ax2: m.ax2 as f64, ay2: m.ay2 as f64 });
    }

    pub(super) fn dab_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if let Some(g) = &mut self.dab.gesture {
            g.add(e, cx);
            self.live_changed = true;
            if g.run.is_none() {
                self.across_follow(e, cx);
            }
        }
    }

    pub(super) fn dab_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(mut g) = self.dab.gesture.take() else { return };
        self.live_changed = true;
        g.add(e, cx);
        if g.run.is_none() {
            self.across_follow(e, cx);
        }
        let parts = self.across.finish();
        g.stroke.finish();
        let others = super::across::written(parts);
        let mut session = g.session.borrow_mut();
        let changed = session.changed;
        let placed = changed.then(|| session.finish());
        drop(session);
        if !others.is_empty() {
            // The parts on the other boards go in with the open board's: one undo step for the whole stroke.
            self.commit_with_parts(cx, &g.label.clone(), true, placed.map(|p| (p, g.from.clone())), others);
            return;
        }
        let Some(placed) = placed else { return };
        self.commit_block(cx, &g.label, placed, true, g.from.clone());
        if let Some(r) = &g.run {
            self.clone_done(r.offset, cx);
        }
    }

    /// Writes a finished block into the active drawing as one undo step (the pixel brush and the pixel tools). `adds`: the edit paints, so a
    /// later frame of an automatic hold starts a new drawing. `from` is the blob the edit started from: with it, and the rectangles the block
    /// says changed, the card sends a layer it keeps only those.
    pub(in crate::app::draw) fn commit_block(&mut self, cx: &mut Cx, label: &str, placed: session::Placed, adds: bool, from: Option<String>) {
        self.commit_block_and(cx, label, placed, adds, from, None);
    }

    /// `commit_block`, with the parts of the stroke on other boards written in the same edit (they wait with it for an answer, and take it).
    pub(in crate::app::draw) fn commit_block_and(&mut self, cx: &mut Cx, label: &str, placed: session::Placed, adds: bool, from: Option<String>, parts: Option<super::across::Staged>) {
        self.commit_block_inner(cx, label, placed, adds, from, parts, |_| {});
    }

    /// `commit_block`, changing more of the drawing in the same undo step (`also` is given the drawing once its pixels are in).
    pub(in crate::app::draw) fn commit_block_then(&mut self, cx: &mut Cx, label: &str, placed: session::Placed, adds: bool, from: Option<String>, also: impl FnOnce(&mut serde_json::Map<String, Value>) + 'static) {
        self.commit_block_inner(cx, label, placed, adds, from, None, also);
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_block_inner(&mut self, cx: &mut Cx, label: &str, placed: session::Placed, adds: bool, from: Option<String>, parts: Option<super::across::Staged>, also: impl FnOnce(&mut serde_json::Map<String, Value>) + 'static) {
        let (placed, from) = self.derived_from_drawing(cx, placed, adds, from);
        // The finished block goes in as a new blob, so Undo has the old one to go back to.
        let key = format!("stroke:{}", fl_doc::doc::uid("s"));
        let (x, y, w, h) = (placed.x, placed.y, placed.width, placed.height);
        let bytes = Arc::new(placed.pixels);
        match (placed.changed, from.as_deref()) {
            (Some(rects), Some(from)) => cx.store.blobs.insert_derived(key.clone(), bytes, from, w as u32, h as u32, rects),
            _ => {
                cx.store.blobs.insert(key.clone(), bytes);
            }
        }
        let join = self.px.join_as.take();
        self.edit(cx, label, EditOpts { adds, pixel: true, coalesce: join.as_deref(), ..Default::default() }, Then::Nothing, move |d, t| {
            if let Some(Value::Object(o)) = d.at(&path!["drawings", &t.drawing_id]) {
                o.insert("width".into(), json!(w));
                o.insert("height".into(), json!(h));
                o.insert("pixels".into(), json!({"$blob": key}));
                for (k, v) in [("x", x), ("y", y)] {
                    if v != 0 {
                        o.insert(k.into(), json!(v));
                    } else {
                        o.shift_remove(k);
                    }
                }
                also(o);
            }
            if let Some(parts) = &parts {
                parts.apply(d, Some((t.held_new_key, t.shared_own)));
            }
        });
    }

    /// A block built whole (the bucket, a move, a flip, a gradient) says what grew out of the drawing it replaces when it is the same size and
    /// place: the rectangles that differ, so the card sends only those. A block that came with its own rectangles is left as it is.
    fn derived_from_drawing(&self, cx: &Cx, mut placed: session::Placed, adds: bool, from: Option<String>) -> (session::Placed, Option<String>) {
        if placed.changed.is_some() || (adds && from.is_none()) {
            return (placed, from);
        }
        let ui = cx.store.ui();
        let drawing = super::edit::active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame);
        let (old, key) = block_of(drawing, &cx.store.blobs, false);
        match (key, session::diff_rects(&old, &placed)) {
            (Some(key), Some(rects)) => {
                placed.changed = Some(rects);
                (placed, Some(key))
            }
            _ => (placed, from),
        }
    }

    /// What the stroke in progress looks like, for the canvas to draw over the page.
    pub(super) fn dab_live(&self) -> Option<DabLive> {
        self.dab.gesture.as_ref().map(|g| g.session.clone())
    }
}

impl Gesture {
    /// The pen is up for the part of a stroke on another board: what it painted, as the block to write, and the blob it grew from (none when nothing changed).
    pub(in crate::app::draw) fn finish_part(mut self) -> Option<(session::Placed, Option<String>)> {
        self.stroke.finish();
        let mut session = self.session.borrow_mut();
        session.changed.then(|| (session.finish(), self.from.clone()))
    }

    pub(in crate::app::draw) fn add(&mut self, e: &ToolPointer, cx: &Cx) {
        let tp = cx.pen.tool(if self.run.is_some() { retouch::TOOL } else { TOOL_ID }).copied().unwrap_or_else(ToolPen::plain);
        let (x, y) = (e.x / self.pixel_size, e.y / self.pixel_size);
        if let Some(r) = &mut self.run {
            r.last = fl_dab::retouch::Pt { x, y };
        }
        let sense = sense_of(&fields(e), self.meter.push(x, y, e.time));
        self.stroke.move_to(fl_dab::path::Pt { x, y }, width_for(&self.brush, &tp, cx.pen.pen.tilt_amount, e), flow_for(&self.brush, &tp, e), &sense);
    }
}

/// The brush in hand and the stroke in progress.
#[derive(Default)]
pub struct Dab {
    pub brush: DabBrush,
    /// The clone stamp: its settings, the spot it copies from.
    pub clone: retouch::CloneState,
    /// The blur brush's and the sharpen brush's own brushes, and how strong each is.
    pub blur: fl_dab::retouch::AmountSettings,
    pub sharpen: fl_dab::retouch::AmountSettings,
    pub(super) gesture: Option<Gesture>,
    /// The scripted pen, when `FRAMELING_DAB_DEMO` asked for one.
    pub demo: Option<demo::Demo>,
}
