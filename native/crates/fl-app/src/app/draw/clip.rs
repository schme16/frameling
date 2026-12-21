//! What you can do with the selected shapes (`src/tools/edit-commands.ts`, `clipboard.ts`, `src/canvas/arrange.ts`): select all, delete,
//! duplicate, copy, cut and paste, flip, arrange, nudge. The commands are handed to the shell's table (`commands.rs`), which only puts
//! a `ToolCmd` in the queue; the drawing tools run it on the next frame, the same way they run a pen stroke. The copy lives in memory,
//! so it works from one frame (or layer) to another. The computer's clipboard gets a picture of it (`copy_out.rs`).

use super::edit::{active_drawing, active_layer};
use super::handles::flip_matrix;
use super::pending::Then;
use super::pick::{picked_bounds, remove_points, transform_picked, PartMap};
use super::select::MatrixFor;
use super::{Cx, Draw};
use fl_doc::doc::uid;
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::shape_geom::{carry_repeat, transform_shape};
use fl_doc::store::{Store, UiPatch};
use fl_geom::matrix::{translate, IDENTITY};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// How far a paste or duplicate that lands on top of the original is nudged, in document pixels.
pub const PASTE_STEP: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    Forward,
    Backward,
    Front,
    Back,
}

/// What the pixel layer's turn and outline commands ask for (`src/pixel/commands.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PixelOp {
    /// Quarter turns clockwise: 1 is right, 3 is left, 2 is round.
    Quarter(i64),
    /// Any angle in degrees, clockwise, crisply.
    Angle(f64),
    Outline { inside: bool },
    /// Levels and Curves: the tone the card left in `select::set_pending_tone`.
    Tone,
    /// Stretch the tones to use the whole range.
    AutoLevels,
}

/// A command for the tools to run on their next frame.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolCmd {
    SelectAll,
    SelectNone,
    Delete,
    Duplicate,
    Copy,
    Cut,
    Paste,
    /// The picture from another app that Paste is holding, shrunk to fit when it is too big, or cut at the edges with `crop`.
    PastePicture { crop: bool },
    /// Takes that picture back, so the other answer to the big picture question can be tried.
    UndoPastePicture,
    Flip { horizontal: bool },
    /// Turn the pixel drawing (or its selected pixels), or give it an outline.
    PixelOp(PixelOp),
    Arrange(Arrange),
    Nudge { dx: f64, dy: f64 },
    /// Invert the selection (pixels only).
    Invert,
    /// A dash, arrow head or width chosen in the shape options, for the picked shapes.
    Style(super::restyle::StyleReq),
    /// Align, Space out, the Position and size boxes, the Repeat set and Grow, shrink and feather (`edit_cmds.rs`).
    Edit(crate::app::edit::cmds::EditCmd),
    /// Type into this text on the canvas (the Text panel's "Type on the canvas"): the Text tool takes over with the caret at the end.
    TypeInto(String),
    /// The clone stamp's source spot: choose the one under the pointer, or forget it.
    Clone(super::dab::retouch::CloneCmd),
    /// Turn the picked brush lines into plain shapes (`brush.flatten`).
    Flatten,
    /// What the options of the Edit points and Width tools asked for (`gestures/`).
    Gest(super::gestures::GAct),
    /// The Transform tool's commands: apply, put back, pivot to the middle (`transform/cmds.rs`).
    Xform(super::transform::XCmd),
    /// What the Record a move bar and commands asked of the last recording.
    Record(super::gestures::record_tool::RecAct),
    /// Undo pressed in the middle of a press: call the press off.
    CancelPress,
    /// Undo while pasted or moved pixels float: they go back, and the drawing is left as it was.
    PutBackPixels,
    /// Turn the pixel text kept as words on this layer's drawing into pixels (`text.pixelBake`).
    BakePixelText,
    /// What the Select tool on a tilemap layer has besides the shared commands (`tile/select.rs`).
    Tiles(super::tile::select::TileCmd),
}

#[derive(Default)]
pub struct Clipboard {
    pub(super) shapes: Vec<Value>,
    /// The drawing they were copied from.
    from: Option<String>,
    /// How many times they've been pasted into each drawing since the copy (so repeated pastes step across instead of stacking).
    pastes: HashMap<String, u32>,
}

impl Clipboard {
    pub fn has_shapes(&self) -> bool {
        !self.shapes.is_empty()
    }
}

/// Moves each selected item one step towards the front, keeping their order and not hopping over each other.
pub fn bring_forward(items: &mut [Value], ids: &HashSet<String>) {
    for i in (0..items.len().saturating_sub(1)).rev() {
        if has(items, i, ids) && !has(items, i + 1, ids) {
            items.swap(i, i + 1);
        }
    }
}

/// Moves each selected item one step towards the back.
pub fn send_backward(items: &mut [Value], ids: &HashSet<String>) {
    for i in 1..items.len() {
        if has(items, i, ids) && !has(items, i - 1, ids) {
            items.swap(i, i - 1);
        }
    }
}

fn has(items: &[Value], i: usize, ids: &HashSet<String>) -> bool {
    ids.contains(s(&items[i], "id").unwrap_or(""))
}

fn partition(items: &[Value], ids: &HashSet<String>) -> (Vec<Value>, Vec<Value>) {
    items.iter().cloned().partition(|v| ids.contains(s(v, "id").unwrap_or("")))
}

/// `selectedShapes`: the selected shapes of the active drawing, back to front.
pub fn selected_shapes(store: &Store) -> Vec<Value> {
    let ui = store.ui();
    let Some(d) = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector")) else { return Vec::new() };
    let d = &*d;
    list(d, "shapes").iter().filter(|v| ui.selection.iter().any(|id| Some(id.as_str()) == s(v, "id"))).cloned().collect()
}

fn drawing_id(store: &Store) -> Option<String> {
    let ui = store.ui();
    active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).as_deref().filter(|d| s(d, "kind") == Some("vector")).and_then(|d| s(d, "id")).map(String::from)
}

/// `cloneShape`: a deep copy under a new id. A copy under a new id is a shape of its own, so it does not keep the `origin`.
fn clone_shape(doc: &Value, kinds: &fl_doc::shape_kinds::ShapeKinds, sh: &Value, id: &str) -> Value {
    let mut out = transform_shape(doc, kinds, sh, &IDENTITY);
    out["id"] = json!(id);
    if Some(id) != s(sh, "id") {
        out.as_object_mut().map(|o| o.remove("origin"));
    }
    out
}

/// Moved copies of shapes under new ids, with groups and words-on-a-curve pointing at the copies and not the originals.
fn fresh_copies(doc: &Value, kinds: &fl_doc::shape_kinds::ShapeKinds, shapes: &[Value], by: f64) -> Vec<Value> {
    let m = translate(by, by);
    let mut renamed: HashMap<String, String> = HashMap::new();
    let copies: Vec<Value> = shapes
        .iter()
        .map(|sh| {
            let id = uid("sh");
            let c = clone_shape(doc, kinds, sh, &id);
            renamed.insert(s(sh, "id").unwrap_or("").to_string(), id);
            carry_repeat(&transform_shape(doc, kinds, &c, &m), &m)
        })
        .collect();
    // Words on a curve follow the copy of their line when the line was copied with them. With no line in the batch they keep the curve
    // they have and follow nothing.
    let copies: Vec<Value> = copies
        .into_iter()
        .map(|mut c| {
            if s(&c, "type") == Some("text") {
                if let Some(src) = c.get("onPath").and_then(|p| p.get("source")).and_then(Value::as_str).map(String::from) {
                    match renamed.get(&src) {
                        Some(next) => c["onPath"]["source"] = json!(next),
                        None => {
                            c["onPath"].as_object_mut().map(|o| o.remove("source"));
                        }
                    }
                }
            }
            c
        })
        .collect();
    // Copies get groups of their own, so a pasted group doesn't join the one it was copied from.
    let mut fresh: HashMap<String, String> = HashMap::new();
    copies
        .into_iter()
        .map(|mut c| {
            if let Some(g) = s(&c, "group").filter(|g| !g.is_empty()).map(String::from) {
                let n = fresh.entry(g).or_insert_with(|| uid("g")).clone();
                c["group"] = json!(n);
            }
            c
        })
        .collect()
}

impl Draw {
    /// Runs the commands the shell put in the queue.
    pub(super) fn run_cmds(&mut self, cx: &mut Cx) {
        let cmds: Vec<ToolCmd> = self.cmds.borrow_mut().drain(..).collect();
        for c in cmds {
            self.run_cmd(c, cx);
        }
    }

    pub(super) fn set_selection(&mut self, cx: &mut Cx, ids: Vec<String>) {
        cx.store.set_ui(UiPatch { selection: Some(ids), ..Default::default() });
    }

    pub fn run_cmd(&mut self, c: ToolCmd, cx: &mut Cx) {
        // Undo, or Escape, while a press is still in hand calls the press off and does nothing else.
        if matches!(c, ToolCmd::CancelPress | ToolCmd::SelectNone) && self.cancel_press(cx) {
            return;
        }
        if c == ToolCmd::CancelPress {
            return;
        }
        // The Collision tool takes Backspace and Delete first: a corner back, or the picked shape.
        if matches!(c, ToolCmd::Delete) && cx.store.ui().tool == "tile-shape" && self.tile_key("Backspace", cx) {
            return;
        }
        // Delete removes the picked slice while the Slice tool is in hand.
        if c == ToolCmd::Delete && cx.store.ui().tool == "slice" {
            if let Some(id) = self.slice.picked_id() {
                if super::pixel::slices::delete_slice(cx.store, &id) {
                    self.slice.pick(None);
                    self.live_changed = true;
                    return;
                }
            }
        }
        // A picture from another app goes in before anything copied in Frameling: it was copied last.
        match c {
            ToolCmd::Paste if self.paste_outside_first(cx) => return,
            ToolCmd::PastePicture { crop } => return self.paste_picture_now(crop, cx),
            ToolCmd::UndoPastePicture => return self.undo_paste_picture(cx),
            _ => {}
        }
        // On a tilemap layer the Select tool's pick has the shared commands.
        if self.tile_cmd(&c, cx) {
            return;
        }
        // Several layers picked and nothing selected on them: the arrow keys move the lot.
        if let ToolCmd::Nudge { dx, dy } = c {
            if self.many_nudge(dx, dy, cx) {
                return;
            }
        }
        // The Transform tool takes Escape and the arrow keys while it is in hand.
        if self.xf_intercept(&c, cx) {
            return;
        }
        // On a pixel layer the selection is of pixels.
        if self.pixel_cmd(&c, cx) {
            return;
        }
        match c {
            ToolCmd::PastePicture { .. } | ToolCmd::UndoPastePicture => {}
            ToolCmd::SelectAll => {
                let ui = cx.store.ui();
                let ids = active_drawing(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).as_deref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").iter().filter_map(|v| s(v, "id").map(String::from)).collect()).unwrap_or_default();
                self.set_selection(cx, ids);
            }
            // Escape lets go of a lasso left open first, then of the selection.
            ToolCmd::SelectNone => {
                if !self.cancel_open_lasso() && !self.pen_end_open(cx) && !self.points_key_escape(cx) && !self.width_key_escape(cx) {
                    self.set_selection(cx, Vec::new());
                }
            }
            // Backspace takes the last corner back from a polygon or lasso left open.
            ToolCmd::Delete => {
                if !self.back_open_lasso(cx.zoom) && !self.pen_back() && !self.points_key_delete(cx) && !self.width_key_delete(cx) {
                    self.delete_selected(cx, "Delete")
                }
            }
            ToolCmd::Cut => {
                self.copy_selected(cx.store);
                self.delete_selected(cx, "Cut");
            }
            ToolCmd::Copy => self.copy_selected(cx.store),
            ToolCmd::Duplicate => {
                let sel = selected_shapes(cx.store);
                let copies = fresh_copies(cx.store.doc(), &self.kinds, &sel, PASTE_STEP);
                self.add_shapes(cx, "Duplicate", copies, false);
            }
            ToolCmd::Paste => self.paste(cx),
            ToolCmd::Style(req) => self.style_selected(cx, &req),
            ToolCmd::Edit(c) => self.run_edit(c, cx),
            ToolCmd::TypeInto(id) => self.type_into(cx, &id),
            ToolCmd::BakePixelText => self.pixel_text_bake(cx),
            ToolCmd::Clone(c) => self.clone_cmd(c, cx),
            ToolCmd::Flatten => self.flatten_brush(cx),
            ToolCmd::Gest(a) => self.gest_act(a, cx),
            ToolCmd::Xform(x) => self.xf_cmd(x, cx),
            ToolCmd::Record(a) => self.record_act(a, cx),
            ToolCmd::CancelPress => {}
            ToolCmd::Flip { horizontal } => {
                let sel = self.selected_now(cx.store);
                let parts = self.current_parts_now(cx.store);
                let Some(b) = picked_bounds(cx.store.doc(), &self.kinds, &sel, &parts) else { return };
                let label = if horizontal { "Flip horizontal" } else { "Flip vertical" };
                self.transform_selected(cx, label, MatrixFor::All(flip_matrix(&b, horizontal)), None);
            }
            ToolCmd::Arrange(a) => {
                let ids: HashSet<String> = self.selected_now(cx.store).iter().filter_map(|v| s(v, "id").map(String::from)).collect();
                if ids.is_empty() {
                    return;
                }
                let label = match a {
                    Arrange::Forward => "Bring forward",
                    Arrange::Backward => "Send back",
                    Arrange::Front => "Bring to front",
                    Arrange::Back => "Send to back",
                };
                self.change(cx, label, move |shapes| match a {
                    Arrange::Forward => bring_forward(shapes, &ids),
                    Arrange::Backward => send_backward(shapes, &ids),
                    Arrange::Front => {
                        let (picked, rest) = partition(shapes, &ids);
                        *shapes = [rest, picked].concat();
                    }
                    Arrange::Back => {
                        let (picked, rest) = partition(shapes, &ids);
                        *shapes = [picked, rest].concat();
                    }
                });
            }
            ToolCmd::Invert | ToolCmd::PixelOp(_) => {}
            ToolCmd::Nudge { dx, dy } => self.transform_selected(cx, "Nudge", MatrixFor::All(translate(dx, dy)), Some("nudge")),
            // Off a pixel layer there is nothing floating to put back, unless the layer changed under it.
            ToolCmd::PutBackPixels => self.cancel_floating(),
            // Off a tilemap layer there is nothing picked to send.
            ToolCmd::Tiles(_) => {}
        }
    }

    pub(super) fn current_parts_now(&mut self, store: &Store) -> PartMap {
        if self.pending_cut(store).is_some() {
            return PartMap::new();
        }
        match drawing_id(store) {
            Some(d) => self.sel.current_parts(&d, &store.ui().selection),
            None => PartMap::new(),
        }
    }

    pub(super) fn set_clip_flag(&self, bit: u8, on: bool) {
        let now = self.clip_has.get();
        self.clip_has.set(if on { now | bit } else { now & !bit });
    }

    /// Tells the commands whether a pixel copy and a pixel selection are there, so Copy, Cut, Duplicate and Paste grey out right.
    pub(super) fn sync_clip_flags(&self) {
        self.set_clip_flag(super::commands::HAS_PIXELS, self.px.clip.is_some());
        self.set_clip_flag(super::commands::HAS_PIXEL_SELECTION, self.px.sel.is_some() || self.px.float.is_some());
        self.set_clip_flag(super::commands::XFORM_DIRTY, self.xf_dirty());
        let (picked, copied) = self.tile.sel_flags();
        self.set_clip_flag(super::commands::HAS_TILE_SELECTION, picked);
        self.set_clip_flag(super::commands::HAS_TILES, copied);
    }

    fn copy_selected(&mut self, store: &Store) {
        let sel = self.selected_now(store);
        self.copied = super::copy_out::shapes_picture(store.doc(), &store.blobs, &self.kinds, &sel);
        let shapes = sel.iter().map(|sh| clone_shape(store.doc(), &self.kinds, sh, s(sh, "id").unwrap_or(""))).collect();
        self.clip = Clipboard { shapes, from: drawing_id(store), pastes: HashMap::new() };
        if self.clip.has_shapes() {
            self.last_copied = Some(super::paste_in::Copied::Shapes);
        }
        self.set_clip_flag(super::commands::HAS_SHAPES, self.clip.has_shapes());
    }

    /// Changes the active vector drawing's shapes as one undo step, and says why when it couldn't.
    fn change(&mut self, cx: &mut Cx, label: &str, f: impl FnOnce(&mut Vec<Value>) + 'static) {
        self.change_with(cx, label, None, Then::Nothing, f)
    }

    pub(super) fn change_with(&mut self, cx: &mut Cx, label: &str, coalesce: Option<&str>, then: Then, f: impl FnOnce(&mut Vec<Value>) + 'static) {
        self.edit_with(cx, label, coalesce.map(String::from), then, move |d, t| {
            if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                f(shapes);
            }
        });
    }

    /// `transformSelected`: the selected shapes (or just their picked points) through a matrix. On a merge layer they land the merge way.
    fn transform_selected(&mut self, cx: &mut Cx, label: &str, m: MatrixFor, coalesce: Option<&str>) {
        let sel = self.selected_now(cx.store);
        if sel.is_empty() {
            return;
        }
        let parts = self.current_parts_now(cx.store);
        self.land_matrix(cx, label, &sel, m, &parts, coalesce, false);
    }

    pub(super) fn delete_selected(&mut self, cx: &mut Cx, label: &str) {
        // Shapes picked on several layers all go, as one step.
        if self.many_delete(cx, label) {
            return;
        }
        // Part of a merged shape picked with a box: only the part goes.
        if self.delete_cut(cx, label) {
            return;
        }
        let sel = selected_shapes(cx.store);
        if sel.is_empty() {
            return;
        }
        let ids: HashSet<String> = sel.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let parts = self.current_parts_now(cx.store);
        if !parts.is_empty() {
            // Just the bit you picked goes: those points, and any shape picked whole. A shape left with too little to draw goes too.
            let after: HashMap<String, Option<Value>> = sel.iter().map(|v| (s(v, "id").unwrap_or("").to_string(), parts.get(s(v, "id").unwrap_or("")).and_then(|k| remove_points(v, k)))).collect();
            let keep: Vec<String> = sel.iter().filter(|v| after.get(s(v, "id").unwrap_or("")).is_some_and(Option::is_some)).filter_map(|v| s(v, "id").map(String::from)).collect();
            self.change_with(cx, label, None, Then::Select(keep), move |shapes| {
                let out: Vec<Value> = shapes.iter().flat_map(|x| match after.get(s(x, "id").unwrap_or("")) { Some(Some(n)) => vec![n.clone()], Some(None) => vec![], None => vec![x.clone()] }).collect();
                *shapes = out;
            });
            self.sel.clear_parts();
            return;
        }
        self.change_with(cx, label, None, Then::Select(Vec::new()), move |shapes| {
            let out: Vec<Value> = shapes.iter().filter(|x| !ids.contains(s(x, "id").unwrap_or(""))).cloned().collect();
            *shapes = out;
        });
    }

    fn paste(&mut self, cx: &mut Cx) {
        let (li, _) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if li.is_some_and(|i| s(&list(cx.store.doc(), "layers")[i], "kind") != Some("vector")) {
            return self.says.push("Pasting shapes needs a vector layer. Pick one in the timeline first.".into());
        }
        // Onto a frame that's only carrying the last drawing along, the paste starts a new drawing, so it lands in place.
        let adds_new = li.is_some_and(|i| super::edit::auto_held_at_frame(&list(cx.store.doc(), "layers")[i], cx.store.ui().frame));
        let target = if adds_new { None } else { drawing_id(cx.store) };
        // Pixels copied after the shapes paste as a picture.
        if super::paste_in::decide(self.last_copied, self.clip.has_shapes(), self.px.clip.is_some()) == super::paste_in::PasteUse::Pixels {
            self.paste_pixels_as_picture(cx);
            return;
        }
        if self.clip.shapes.is_empty() {
            return;
        }
        let n = target.as_ref().map_or(0, |t| self.clip.pastes.get(t).copied().unwrap_or(0)) + u32::from(self.clip.from.is_some() && self.clip.from == target);
        let copies = fresh_copies(cx.store.doc(), &self.kinds, &self.clip.shapes.clone(), f64::from(n) * PASTE_STEP);
        self.add_shapes(cx, "Paste", copies, true);
    }

    /// `addShapes`: put shapes on the active drawing (merged in on a merge layer), and select them.
    fn add_shapes(&mut self, cx: &mut Cx, label: &str, shapes: Vec<Value>, pasted: bool) {
        if shapes.is_empty() {
            return;
        }
        let ids: Vec<String> = shapes.iter().filter_map(|v| s(v, "id").map(String::from)).collect();
        let then = if pasted { Then::Pasted(ids) } else { Then::Select(ids) };
        self.add_drawn_then(cx, label, shapes, then);
    }

    /// What paste remembers: the next one into this drawing steps along.
    pub(super) fn note_pasted(&mut self, store: &Store) {
        if let Some(d) = drawing_id(store) {
            *self.clip.pastes.entry(d).or_insert(0) += 1;
        }
    }
}

#[allow(dead_code)]
fn unused(_: &PartMap, _: &Value) {
    let _ = transform_picked;
}
