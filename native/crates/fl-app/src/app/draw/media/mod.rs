//! The soft paint tools and the chalk and charcoal tool on a pixel layer (`src/soft/tools.ts`, `src/dry/tools.ts`), drawn by `fl-media`:
//! the Soft brush, Airbrush, Highlighter, Soft eraser and Smudge, and one tool for the nine dry media (charcoal, chalk, pastel, crayon,
//! pencil) that catch on the paper's high points.
//!
//! Like the pixel brush, the stroke is kept apart from the layer: the session (`dab/session.rs`) holds the tiles it has reached and
//! its own picture of them, the canvas shows only that over the page, and when the pen lifts the layer's block is written once, as one
//! undo step. The eraser shows what it rubbed out as the page's background over the page while the pen is down (the layer itself is
//! written when it lifts), and the highlighter shows its colour laid over.
//!
//! Left for later: the mirror lines and tile mode (the strokes handle both, the tools do not pass them yet), the brush ring, and
//! the camera's size factor (`viewSizeFactor`).

pub mod commands;
#[cfg(test)]
mod tests;

use super::dab::session::Session;
use super::dab::{block_of, pixel_grid};
use super::edit::{active_drawing_plain, active_layer, auto_held_at_frame, EditOpts};
use super::pending::Then;
use super::{Cx, Draw};
use fl_dab::stroke::Surface;
use fl_doc::jv::{f_or, list, s};
use fl_doc::path;
use fl_media::dry::{medium_info, DryId, DryParams, DryStroke};
use fl_media::settings::{DrySettings, SoftSettings};
use fl_media::soft::{edge_for, palette_picker, Pt, Setup, SmudgeStroke, SoftKind, SoftParams, SoftStroke, Snap};
use fl_pen::dynamics::{flow_factor, size_factor};
use fl_pen::settings::ToolPen;
use fl_pen::stream::ToolPointer;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

/// The tool id of the chalk and charcoal tool.
pub const DRY_TOOL: &str = "charcoal";

/// How often a held airbrush adds paint, in milliseconds.
const HOLD_EVERY_MS: u128 = 60;

/// Which of the six tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaTool {
    Soft(SoftKind),
    Dry,
}

impl MediaTool {
    pub fn of(id: &str) -> Option<MediaTool> {
        if id == DRY_TOOL { Some(MediaTool::Dry) } else { SoftKind::of(id).map(MediaTool::Soft) }
    }

    pub fn id(self) -> &'static str {
        match self {
            MediaTool::Soft(k) => k.id(),
            MediaTool::Dry => DRY_TOOL,
        }
    }

    /// What the hint says when the layer cannot take it.
    pub fn what(self) -> &'static str {
        match self {
            MediaTool::Soft(SoftKind::SoftBrush) => "The soft brush",
            MediaTool::Soft(SoftKind::Airbrush) => "The airbrush",
            MediaTool::Soft(SoftKind::Highlighter) => "The highlighter",
            MediaTool::Soft(SoftKind::SoftEraser) => "The soft eraser",
            MediaTool::Soft(SoftKind::Smudge) => "Smudge",
            MediaTool::Dry => "Chalk and charcoal",
        }
    }

    /// Lays paint down in the paint colour (the eraser and smudge do not need one).
    fn paints(self) -> bool {
        !matches!(self, MediaTool::Soft(SoftKind::SoftEraser | SoftKind::Smudge))
    }

    fn undo(self, dry: DryId) -> String {
        match self {
            MediaTool::Soft(SoftKind::SoftBrush) => "Paint softly".into(),
            MediaTool::Soft(SoftKind::Airbrush) => "Airbrush".into(),
            MediaTool::Soft(SoftKind::Highlighter) => "Highlight".into(),
            MediaTool::Soft(SoftKind::SoftEraser) => "Rub out softly".into(),
            MediaTool::Soft(SoftKind::Smudge) => "Smudge".into(),
            MediaTool::Dry => format!("Draw with {}", medium_info(dry).label.to_lowercase()),
        }
    }
}

/// The pixel session as the surface a media stroke paints on. What went over the old picture says so, and the eraser's rubbed out
/// share is shown as the page's background over it, so the live picture is the stroke alone (see the module's words).
pub struct MediaSurface {
    session: Rc<RefCell<Session>>,
    /// The eraser: the colour to show rubbed out pixels as.
    erase_as: Option<[f64; 4]>,
}

impl Surface for MediaSurface {
    fn width(&self) -> usize {
        self.session.borrow().width
    }
    fn height(&self) -> usize {
        self.session.borrow().height
    }
    fn read(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        *out = self.session.borrow().base_at(x, y);
    }
    fn now(&self, x: usize, y: usize, out: &mut [u8; 4]) {
        *out = self.session.borrow().now_at(x, y);
    }
    fn write(&mut self, x: usize, y: usize, px: [u8; 4]) {
        let paint = self.erase_as.as_ref().map(|bg| {
            let was = self.session.borrow().base_at(x, y);
            let share = if was[3] == 0 { 0.0 } else { 1.0 - px[3] as f64 / was[3] as f64 };
            (bg, share)
        });
        self.session.borrow_mut().put(x, y, px, paint);
    }
    fn write_paint(&mut self, x: usize, y: usize, px: [u8; 4], paint: Option<(&[f64; 4], f64)>) {
        self.session.borrow_mut().put(x, y, px, paint);
    }
}

enum Stroke {
    Soft(SoftStroke<MediaSurface>),
    Smudge(SmudgeStroke<MediaSurface>),
    Dry(DryStroke<MediaSurface>),
}

/// A stroke in progress.
pub struct Gesture {
    stroke: Stroke,
    pub session: Rc<RefCell<Session>>,
    tool: MediaTool,
    pixel_size: f64,
    label: String,
    /// The last width and strength, for the airbrush to keep building with while the pen is held.
    held: (f64, f64),
    last_hold: Instant,
    hold_builds: bool,
    /// Which medium, for the dry tool's colour of the stroke and its own label.
    dry: DryId,
    /// The blob the stroke started from, so the new block can say which rectangles changed (`Blobs::insert_derived`).
    from: Option<String>,
}

/// The soft tools' and the chalk tool's options in hand, and the stroke while the pen is down.
#[derive(Default)]
pub struct Media {
    pub soft: SoftSettings,
    pub dry: DrySettings,
    /// Pixel perfect is on (the edge is then made of whole pixels when the remembered answer says so).
    pub pixel_perfect: bool,
    pub(in crate::app::draw) gesture: Option<Gesture>,
}

impl Draw {
    /// A scripted stroke's options for the soft and chalk tools (`medium`, `paper`, `size`, `hardness`, `flow`), for pictures and clips.
    pub fn media_demo(&mut self, m: &Value) {
        let num = |k: &str| m.get(k).and_then(Value::as_f64);
        if let Some(id) = m.get("medium").and_then(Value::as_str).and_then(fl_media::dry::medium_of) {
            self.media.dry.medium = id.id;
        }
        if let Some(p) = fl_dab::paper::PaperKind::parse(m.get("paper")) {
            self.media.dry.paper = p;
        }
        let tool = self.media.dry.medium;
        self.media.dry.set_tool(tool, |o| {
            if let Some(v) = num("size") {
                o.size = v;
            }
            if let Some(v) = num("hardness") {
                o.hardness = v;
            }
            if let Some(v) = num("flow") {
                o.press = v;
            }
        });
        if let Some(k) = m.get("soft").and_then(Value::as_str).and_then(SoftKind::of) {
            self.media.soft.set_tool(k, |o| {
                if let Some(v) = num("size") {
                    o.size = v;
                }
                if let Some(v) = num("hardness") {
                    o.hardness = v;
                }
                if let Some(v) = num("flow") {
                    o.flow = v;
                }
            });
        }
    }
}

impl Media {
    /// True while an airbrush is held down, so the window keeps drawing frames for it.
    pub fn holding(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.tool == MediaTool::Soft(SoftKind::Airbrush) && g.hold_builds)
    }
}


/// The palette's colours as r, g, b, a, for a layer that keeps to it (`docPalette`: the document's own, when it has one).
fn palette_of(doc: &Value) -> Vec<[u8; 4]> {
    list(doc.get("palette").unwrap_or(&Value::Null), "colors").iter().filter_map(|c| c.as_str().and_then(fl_doc::colour::parse_hex)).collect()
}

fn snap_of(doc: &Value, layer: &Value) -> Option<Snap> {
    fl_doc::jv::has(layer, "paletteLock").then(|| palette_picker(&palette_of(doc))).flatten()
}

impl Draw {
    pub(super) fn media_down(&mut self, t: MediaTool, e: &ToolPointer, cx: &mut Cx) {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let layer = list(cx.store.doc(), "layers")[li.expect("a layer when there is no problem")].clone();
        if s(&layer, "kind") != Some("pixel") {
            let what = t.what();
            self.hints.push(match t {
                MediaTool::Dry => format!("{what} catch on paper, which only pixel layers can hold. Pick a pixel layer in the timeline first."),
                _ => format!("{what} paints soft edges, which only pixel layers can hold. Pick a pixel layer in the timeline first."),
            });
            return;
        }
        let ui = cx.store.ui();
        let colour = fl_doc::colour::parse_hex(&ui.color);
        if t.paints() && colour.is_none() {
            self.hints.push("That colour isn't something I can paint with. Pick one from the Colours panel.".into());
            return;
        }
        let colour = colour.unwrap_or([0, 0, 0, 255]);
        let (w, h) = pixel_grid(cx.store.doc(), &layer);
        let fresh = auto_held_at_frame(&layer, ui.frame);
        let (block, from) = block_of(active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame), &cx.store.blobs, fresh);
        let ps = f_or(&layer, "pixelSize", 1.0).max(1.0);
        let session = Rc::new(RefCell::new(Session::new(w, h, ps, block)));
        let background = fl_doc::colour::parse_hex(s(cx.store.doc(), "background").unwrap_or("")).filter(|c| c[3] > 0).unwrap_or([255, 255, 255, 255]);
        let erase_as = (t == MediaTool::Soft(SoftKind::SoftEraser)).then(|| [background[0] as f64, background[1] as f64, background[2] as f64, 255.0]);
        let surface = MediaSurface { session: session.clone(), erase_as };
        let locked = fl_doc::jv::has(&layer, "paletteLock");
        let snap = snap_of(cx.store.doc(), &layer);
        let crisp_answer = cx.choices.current_choice("soft.edge").as_deref().unwrap_or("crisp") == "crisp";
        let (edge, _) = edge_for(locked, self.media.pixel_perfect, crisp_answer);
        let setup = Setup { mirror: None, wrap: false, snap };
        let dry = self.media.dry.medium;
        let (stroke, hold_builds) = match t {
            MediaTool::Soft(SoftKind::Smudge) => {
                let o = self.media.soft.tool(SoftKind::Smudge);
                (Stroke::Smudge(SmudgeStroke::new(surface, SoftParams { kind: SoftKind::Smudge, color: colour, hardness: o.hardness, edge }, o.size * 2.0)), false)
            }
            MediaTool::Soft(k) => {
                let o = self.media.soft.tool(k);
                (Stroke::Soft(SoftStroke::new(surface, SoftParams { kind: k, color: colour, hardness: o.hardness, edge }, setup)), k == SoftKind::Airbrush && self.media.soft.hold_builds)
            }
            MediaTool::Dry => {
                let o = self.media.dry.tool(dry);
                let info = medium_info(dry);
                // The paper's grain grows and shrinks with the stick's width, from the width it was set at (the medium's own, unless a brush said).
                let p = DryParams { medium: info, paper: self.media.dry.paper, color: colour, hardness: o.hardness, edge, seed: None, grain: fl_media::dry::grain_scale(o.size, o.grain_follow.then(|| o.grain_at.unwrap_or(info.size))) };
                (Stroke::Dry(DryStroke::new(surface, p, setup)), false)
            }
        };
        let mut g = Gesture { stroke, session, tool: t, pixel_size: ps, label: t.undo(dry), held: (1.0, 0.0), last_hold: Instant::now(), hold_builds, dry, from };
        g.add(e, &self.media, cx);
        self.media.gesture = Some(g);
        self.live_changed = true;
    }

    pub(super) fn media_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(mut g) = self.media.gesture.take() else { return };
        g.add(e, &self.media, cx);
        self.media.gesture = Some(g);
        self.live_changed = true;
    }

    pub(super) fn media_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(mut g) = self.media.gesture.take() else { return };
        self.live_changed = true;
        g.add(e, &self.media, cx);
        let changed = g.session.borrow().changed;
        if !changed {
            return;
        }
        let placed = g.session.borrow_mut().finish();
        // The finished block goes in as a new blob, so Undo has the old one to go back to; the same block with some rectangles
        // changed says which, so the card sends only those (as the pixel brush does).
        let key = format!("stroke:{}", fl_doc::doc::uid("s"));
        let (x, y, w, h) = (placed.x, placed.y, placed.width, placed.height);
        let bytes = std::sync::Arc::new(placed.pixels);
        match (placed.changed, g.from.as_deref()) {
            (Some(rects), Some(from)) => cx.store.blobs.insert_derived(key.clone(), bytes, from, w as u32, h as u32, rects),
            _ => {
                cx.store.blobs.insert(key.clone(), bytes);
            }
        }
        let adds = g.tool.paints();
        self.edit(cx, &g.label, EditOpts { adds, pixel: true, ..Default::default() }, Then::Nothing, move |d, t| {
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
            }
        });
    }

    /// What the stroke in progress looks like, for the canvas to draw over the page.
    pub(super) fn media_live(&self) -> Option<Rc<RefCell<Session>>> {
        self.media.gesture.as_ref().map(|g| g.session.clone())
    }

    /// Once a frame: a held airbrush adds a little more paint.
    pub(super) fn media_tick(&mut self) {
        let Some(g) = &mut self.media.gesture else { return };
        if g.hold_builds && g.last_hold.elapsed().as_millis() >= HOLD_EVERY_MS {
            g.last_hold = Instant::now();
            if let Stroke::Soft(s) = &mut g.stroke {
                s.hold(g.held.0, g.held.1);
                self.live_changed = true;
            }
        }
    }
}

impl Gesture {
    fn add(&mut self, e: &ToolPointer, m: &Media, cx: &Cx) {
        let tp = cx.pen.tool(self.tool.id()).copied().unwrap_or_else(ToolPen::plain);
        let at = Pt { x: e.x / self.pixel_size, y: e.y / self.pixel_size };
        let (base, press) = match self.tool {
            MediaTool::Soft(k) => (m.soft.tool(k).size, m.soft.tool(k).flow),
            MediaTool::Dry => (m.dry.tool(self.dry).size, m.dry.tool(self.dry).press),
        };
        let size = f64::max(1.0, base * size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading()));
        let strength = f64::min(1.0, press * flow_factor(&tp, &e.reading()));
        self.held = (size, strength);
        match &mut self.stroke {
            Stroke::Soft(s) => s.move_to(at, size, strength),
            Stroke::Smudge(s) => s.move_to(at, size, strength),
            Stroke::Dry(s) => s.move_to(at, size, strength),
        }
    }
}
