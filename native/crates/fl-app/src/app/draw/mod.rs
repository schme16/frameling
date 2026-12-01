//! The first drawing tools: the vector brush, the pencil and the vector eraser, end to end. What the pen sends (`PenInput::frame().outs`,
//! already through the stabiliser and the pen's settings) becomes a stroke in the document through the store, one undo step per stroke,
//! on the same steps today's tools make (`src/tools/brush.ts`, `pencil.ts`, `eraser.ts`, `vectorStroke.ts`, `edit.ts`). The logic here
//! is held to `native/goldens/draw` (`test/native/draw.gen.test.ts`): the document after every stroke, and what Undo and Redo hold.
//!
//! One file per part: `edit.rs` is the one way the tools change a drawing, `stroke.rs` a line in progress, `erase.rs` a rub-out,
//! `hit.rs` and `shapes.rs` what the eraser leans on, `live.rs` the picture of what is being drawn, `commands.rs` the tools' commands.
//!
//! Left for later waves: pixel layers (the brush and pencil there are the pixel pencil and the dab engine), mirror drawing, Hold to
//! tidy, pulling the ends onto other lines, the pencil's clean line, and the tips and effects that need the dry media.

pub mod commands;
pub mod edit;
pub mod erase;
pub mod hit;
pub mod live;
pub mod shapes;
pub mod stroke;

#[cfg(test)]
mod tests;

use edit::{active_drawing, active_layer, edit_active_drawing, EditCx, EditOpts, EditResult, Tracing};
use erase::{Done, EraserWay, Gesture};
use fl_doc::choices::Choices;
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::store::Store;
use fl_geom::tip::brush_for_line;
use fl_pen::dynamics::{size_factor, VectorDynamics, VectorTool};
use fl_pen::settings::PenSettings;
use fl_pen::stream::{Out, ToolPointer};
use serde_json::Value;
use shapes::{with_env, ItemCache, Shapes};
use std::collections::HashSet;
use stroke::VectorStroke;

/// The drawing tools' own settings (`ToolSettings`: the ones that belong to a tool, not the document).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawSettings {
    /// Pencil: line width in document pixels.
    pub pencil_size: f64,
    /// Eraser: size in document pixels on vector layers.
    pub eraser_size: f64,
}

impl Default for DrawSettings {
    fn default() -> Self {
        DrawSettings { pencil_size: 2.0, eraser_size: 16.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Pencil,
    Eraser,
}

impl Tool {
    pub fn of(id: &str) -> Option<Tool> {
        match id {
            "brush" => Some(Tool::Brush),
            "pencil" => Some(Tool::Pencil),
            "eraser" => Some(Tool::Eraser),
            _ => None,
        }
    }
    fn what(self) -> &'static str {
        match self {
            Tool::Brush => "The brush",
            Tool::Pencil => "The pencil",
            Tool::Eraser => "The eraser",
        }
    }
}

/// What a tool needs from the app while it is told what the pen did.
pub struct Cx<'a> {
    pub store: &'a mut Store,
    pub choices: &'a Choices,
    pub pen: &'a PenSettings,
    /// Screen pixels per document pixel.
    pub zoom: f64,
}

/// Where the last stroke or rub-out ended, for Shift+click straight lines: one layer of one document.
#[derive(Clone, Debug, PartialEq)]
struct End {
    doc: String,
    layer: String,
    x: f64,
    y: f64,
}

/// What is being made right now, for the canvas to show on top of the picture.
pub enum Live {
    /// The line so far, as the stroke it would be committed as.
    Stroke(Value),
    /// The drawing the eraser is working on, with its shapes as they will be after the rub-out.
    Erased { drawing_id: String, shapes: Vec<Value> },
}

#[derive(Default)]
pub struct Draw {
    stroke: Option<(Tool, VectorStroke)>,
    erase: Option<Gesture>,
    last_end: Option<End>,
    last_erase: Option<End>,
    pub settings: DrawSettings,
    /// Layers a new drawing was started on over the last one (the canvas keeps the ghost for them), and the frame that is for.
    pub tracing: Option<Tracing>,
    /// The friendly reasons a stroke did not happen, for the canvas to say.
    pub hints: Vec<String>,
    /// Something changed that the picture of the stroke needs drawing again for.
    pub live_changed: bool,
    /// What the merge and the eraser made, so the next rub-out starts from the exact shapes.
    items: ItemCache,
    seed: u64,
}

fn key(store: &Store) -> (String, String) {
    (store.doc().get("id").and_then(Value::as_str).unwrap_or("").to_string(), store.ui().active_layer_id.clone().unwrap_or_default())
}

impl Draw {
    pub fn new() -> Draw {
        Draw::default()
    }

    /// True while a stroke or a rub-out is open.
    pub fn busy(&self) -> bool {
        self.stroke.is_some() || self.erase.is_some()
    }

    /// Tells the tools what the frame's pen events came to, in order.
    pub fn apply(&mut self, outs: &[Out], cx: &mut Cx) {
        for o in outs {
            match o {
                Out::Down { ptr, tool, .. } => {
                    if let Some(t) = Tool::of(tool) {
                        self.down(t, ptr, cx);
                    }
                }
                Out::Move { ptr, .. } => self.move_to(ptr, cx),
                Out::Up { ptr, .. } => self.up(ptr, cx),
                Out::Cancel { .. } => self.cancel(),
                _ => {}
            }
        }
    }

    fn say(&mut self, r: EditResult) {
        if let Some(h) = r.hint() {
            self.hints.push(h.to_string());
        }
    }

    /// `canEdit`: the layer can take this kind of edit, or the reason why not is said.
    fn can_edit(&mut self, store: &Store, t: Tool) -> bool {
        let (li, problem) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            self.say(p);
            return false;
        }
        let kind = li.and_then(|i| s(&list(store.doc(), "layers")[i], "kind"));
        if kind != Some("vector") {
            self.hints.push(format!("{} draws on vector layers for now. Pick a vector layer in the timeline first.", t.what()));
            return false;
        }
        true
    }

    pub fn down(&mut self, t: Tool, e: &ToolPointer, cx: &mut Cx) {
        if !self.can_edit(cx.store, t) {
            return;
        }
        self.live_changed = true;
        if t == Tool::Eraser {
            return self.erase_down(e, cx);
        }
        let ui = cx.store.ui();
        let (tool_id, vt, size) = match t {
            Tool::Brush => ("brush", VectorTool::Brush, ui.brush.size),
            _ => ("pencil", VectorTool::Pencil, self.settings.pencil_size),
        };
        let mut brush = match t {
            Tool::Brush => ui.brush.clone(),
            _ => pencil_brush(size),
        };
        brush.size = size;
        let tp = cx.pen.tool(tool_id).copied().unwrap_or_else(fl_pen::settings::ToolPen::plain);
        let dynamics = VectorDynamics::new(vt, &tp, cx.pen.pen.tilt_amount, brush.thinning, Some(&e.reading()));
        brush.thinning = dynamics.thinning;
        // A stamp line gets a seed of its own, so its jitter is the same every time it is drawn.
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15) ^ (e.time.to_bits());
        let brush = if t == Tool::Brush { brush_for_line(&brush, 1.0 + (self.seed % (1 << 30)) as f64) } else { brush };
        let mut stroke = VectorStroke::new(brush, &ui.color, dynamics);
        let from = self.last_end.as_ref().filter(|l| (l.doc.as_str(), l.layer.as_str()) == (key(cx.store).0.as_str(), key(cx.store).1.as_str())).map(|l| (l.x, l.y));
        stroke.start_from_last(e, from, cx.zoom);
        self.stroke = Some((t, stroke));
    }

    pub fn move_to(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if let Some((_, st)) = &mut self.stroke {
            st.add(e, cx.zoom);
            self.live_changed = true;
        } else if self.erase.is_some() {
            self.erase_sweep(e, cx);
        }
    }

    pub fn up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.live_changed = true;
        if let Some((_, mut st)) = self.stroke.take() {
            st.finish(e, cx.zoom);
            self.commit_stroke(st, cx);
        } else if self.erase.is_some() {
            self.erase_up(e, cx);
        }
    }

    pub fn cancel(&mut self) {
        if self.busy() {
            self.live_changed = true;
        }
        self.stroke = None;
        self.erase = None;
    }

    // ---------------------------------------------------------------- strokes

    fn commit_stroke(&mut self, st: VectorStroke, cx: &mut Cx) {
        let Some(shape) = st.commit_shape() else { return };
        let r = self.add_drawn(cx, "Draw stroke", shape);
        if r == EditResult::Ok {
            if let Some((x, y)) = st.end() {
                let (doc, layer) = key(cx.store);
                self.last_end = Some(End { doc, layer, x, y });
            }
        } else {
            self.say(r);
        }
    }

    /// Adds what was drawn: pushed on top on a normal layer, merged in on a merge layer (`addShapes`).
    fn add_drawn(&mut self, cx: &mut Cx, label: &str, shape: Value) -> EditResult {
        let mut ec = EditCx { choices: cx.choices, tracing: &mut self.tracing };
        if !is_merge(cx.store) {
            return edit_active_drawing(cx.store, &mut ec, label, EditOpts { adds: true, ..Default::default() }, |d, t| {
                if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                    shapes.push(shape);
                }
            });
        }
        let before = active_shapes(cx.store);
        let next = match (Shapes::read(&before, &self.items), Shapes::read(&[shape], &self.items)) {
            (Some(have), Some(incoming)) => {
                let r = with_env(|env| fl_geom::merge::merge_shapes(&have.items, &incoming.items, &fl_geom::merge::MergeOptions::default(), env));
                // The merge made new items; the ones that came through untouched keep their values.
                merge_values(&have, &incoming, &r.shapes, &mut self.items)
            }
            _ => return EditResult::WrongKind,
        };
        self.set_shapes(cx, label, next)
    }

    /// `editActiveDrawing(label, 'vector', d => d.shapes = next)`.
    fn set_shapes(&mut self, cx: &mut Cx, label: &str, next: Vec<Value>) -> EditResult {
        let mut ec = EditCx { choices: cx.choices, tracing: &mut self.tracing };
        edit_active_drawing(cx.store, &mut ec, label, EditOpts::default(), |d, t| {
            if let Some(slot) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                *slot = Value::Array(next);
            }
        })
    }

    // ---------------------------------------------------------------- the eraser

    fn eraser_pen(&self, e: &ToolPointer, cx: &Cx) -> f64 {
        let tp = cx.pen.tool("eraser").copied().unwrap_or_else(fl_pen::settings::ToolPen::plain);
        size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading())
    }

    /// Half the eraser size (more or less with a pen's pressure or tilt), but never so small it's hard to hit a thin line.
    fn reach(&self, zoom: f64, pen: f64) -> f64 {
        (self.settings.eraser_size * pen / 2.0).max(3.0 / zoom)
    }

    fn erase_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let ui = cx.store.ui();
        let layer_id = ui.active_layer_id.clone().unwrap_or_default();
        let (li, _) = active_layer(cx.store.doc(), ui.active_layer_id.as_deref());
        let lid = li.and_then(|i| s(&list(cx.store.doc(), "layers")[i], "id")).unwrap_or("").to_string();
        let drawing = active_drawing(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"));
        let shapes: Option<Vec<Value>> = drawing.map(|d| list(d, "shapes").to_vec()).filter(|s| !s.is_empty());
        let Some(shapes) = shapes else {
            // Nothing on this frame to erase. A gesture with no drawing just does nothing.
            self.erase = Some(Gesture::start(&lid, None, false, EraserWay::Bit, Vec::new(), &self.items));
            return;
        };
        let way = if cx.choices.current_choice("eraser.vectorWay").as_deref() == Some("whole") { EraserWay::Whole } else { EraserWay::Bit };
        let (doc, _) = key(cx.store);
        // Shift+click rubs out in a straight line from where the last rub ended: the sweep walks the whole way there.
        let lasts = match (&self.last_erase, e.shift) {
            (Some(l), true) if l.doc == doc && l.layer == lid => vec![Some((l.x, l.y))],
            _ => Vec::new(),
        };
        let mut g = Gesture::start(&lid, Some(&shapes), is_merge(cx.store), way, lasts, &self.items);
        let reach = self.reach(cx.zoom, self.eraser_pen(e, cx));
        g.sweep(e.x, e.y, reach);
        self.last_erase = Some(End { doc, layer: lid, x: e.x, y: e.y });
        let _ = layer_id;
        self.erase = Some(g);
    }

    fn erase_sweep(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let reach = self.reach(cx.zoom, self.eraser_pen(e, cx));
        let Some(g) = &mut self.erase else { return };
        if g.sweep(e.x, e.y, reach) {
            self.live_changed = true;
        }
        let (doc, _) = key(cx.store);
        self.last_erase = Some(End { doc, layer: g.layer_id.clone(), x: e.x, y: e.y });
    }

    fn erase_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.erase_sweep(e, cx);
        let Some(g) = self.erase.take() else { return };
        match g.done(&mut self.items) {
            Done::Shapes(shapes, label) => {
                let r = self.set_shapes(cx, label, shapes);
                if r != EditResult::Ok {
                    self.say(r);
                }
            }
            Done::Lines(gone) => {
                let (active, frame) = (cx.store.ui().active_layer_id.clone(), cx.store.ui().frame);
                let now: Vec<Value> = active_drawing(cx.store.doc(), active.as_deref(), frame).map(|d| list(d, "shapes").to_vec()).unwrap_or_default();
                let keep: Vec<Value> = now.into_iter().filter(|v| !gone.contains(s(v, "id").unwrap_or(""))).collect();
                let r = self.set_shapes(cx, "Erase lines", keep);
                self.say(r);
            }
            Done::Nothing => {}
        }
    }

    // ---------------------------------------------------------------- what is showing

    /// What is being made, for the canvas to draw over (or, for the eraser, in place of) the picture.
    pub fn live(&self, store: &Store) -> Option<Live> {
        if let Some((_, st)) = &self.stroke {
            return st.shape("live".to_string()).map(Live::Stroke);
        }
        let g = self.erase.as_ref()?;
        let shapes = g.live_shapes()?;
        let ui = store.ui();
        let d = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame)?;
        Some(Live::Erased { drawing_id: s(d, "id")?.to_string(), shapes })
    }

    /// The layers drawn over the ghost on this frame (forgotten once you go to another frame).
    pub fn tracing_at(&mut self, frame: f64) -> HashSet<String> {
        if self.tracing.as_ref().is_some_and(|t| t.frame != frame) {
            self.tracing = None;
        }
        self.tracing.as_ref().map(|t| t.layers.clone()).unwrap_or_default()
    }
}

/// `pencilBrush`: thin, even and close to the hand.
pub fn pencil_brush(size: f64) -> fl_format::types::BrushSettings {
    serde_json::from_value(serde_json::json!({"size": size, "thinning": 0.1, "smoothing": 0.4, "streamline": 0.4, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true})).expect("the pencil's brush reads")
}

fn is_merge(store: &Store) -> bool {
    let (li, _) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
    li.is_some_and(|i| {
        let l = &list(store.doc(), "layers")[i];
        s(l, "kind") == Some("vector") && s(l, "drawMode") == Some("merge")
    })
}

fn active_shapes(store: &Store) -> Vec<Value> {
    let ui = store.ui();
    active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").to_vec()).unwrap_or_default()
}

/// The merged list as values: shapes that came through as they were keep their values, new ones are written out.
fn merge_values(have: &Shapes, incoming: &Shapes, merged: &[fl_geom::merge::Item], cache: &mut ItemCache) -> Vec<Value> {
    // `settle` writes anything it does not know out afresh; the incoming stroke is known to `incoming`.
    let first = have.settle(merged, cache);
    merged.iter().zip(first).map(|(it, v)| if incoming.items.iter().any(|x| std::rc::Rc::ptr_eq(x, it)) { incoming.values(std::slice::from_ref(it)).remove(0) } else { v }).collect()
}
