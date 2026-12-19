//! The Select tool on a tilemap layer: pick cells with boxes (Shift adds, Alt or Ctrl takes away), drag them by whole cells, nudge them with
//! the arrow keys, cut, copy, paste and delete them, and send them to another tile layer. The logic of what lands where is `fl_doc::tiles::pick`;
//! this is the hands: the pointer, the commands, the questions and the one undo step.
//!
//! The pick is not saved in the drawing. It belongs to the layer it was made on and to this tool: change layer or tool and it lets go.
//! Anything that would cover a different tile on the way is settled by the drawing's own answer, else the remembered one from
//! Preferences (`fl_doc::tiles::cover`), else it asks (Replace them, Keep what's there, Cancel).

use super::super::clip::ToolCmd;
use super::super::edit::{active_layer, edit_active_drawing, EditCx, EditOpts, EditResult};
use super::super::{Cx, Draw, Live};
use super::session::MapSession;
use super::TileDraw;
use fl_doc::choices::{Answer, ChoiceDef, ChoiceOption};
use fl_doc::doc::find_layer;
use fl_doc::jv::{list, s};
use fl_doc::store::UiPatch;
use fl_doc::tiles::cover::{self, Cover};
use fl_doc::tiles::model::slot_rect;
use fl_doc::tiles::pick::*;
use fl_pen::stream::ToolPointer;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// The tool's id.
pub const TOOL: &str = "tile-select";

/// What the tool's commands ask for besides the shared Cut, Copy, Paste, Delete and arrow keys.
#[derive(Clone, Debug, PartialEq)]
pub enum TileCmd {
    /// Send the picked tiles to another tile layer, taking them off this one (`moving`) or leaving them here.
    ToLayer { moving: bool },
}

/// How a box changes the pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxHow {
    Replace,
    Add,
    Take,
}

enum Drag {
    /// A box being dragged out. The session is only for where the cells are.
    Box { from: Cell, to: Cell, how: BoxHow, s: MapSession },
    /// The picked tiles being carried, shown live on the canvas.
    Move { from: Cell, shift: (i64, i64), copy: bool, grab: Grab, base: Vec<u32>, s: MapSession },
}

/// Tiles that were copied, with the layer they came from.
#[derive(Clone, Debug, PartialEq)]
pub struct TileClip {
    pub grab: Grab,
    pub layer_id: String,
}

/// Where the edit lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// On the layer in hand, on its own or with a paste.
    Here,
    /// On another layer, with the layer in hand losing the tiles when they are moved.
    Across,
}

/// A move, copy or paste that is worked out and waiting for the go-ahead.
#[derive(Clone)]
struct Op {
    label: String,
    route: Route,
    /// The layer the tiles come off (for Across) and the layer they go on.
    src: String,
    dest: String,
    frame: f64,
    grab: Grab,
    shift: (i64, i64),
    /// The cells the tiles leave on the same map (a move); empty for a copy or a paste.
    vacate: Picked,
    /// The tiles leave the layer in hand (Across, moving).
    moving: bool,
    /// What is picked afterwards.
    select: Picked,
    /// The destination's name, for the message.
    dest_name: String,
}

type Slot = Rc<RefCell<Option<Option<Answer>>>>;

/// A question on the screen and what to do with the answer.
enum Asked {
    /// Which tile layer to send the tiles to.
    Layer { moving: bool, src: String, frame: f64, slot: Slot },
    /// Tiles would cover tiles.
    Cover { op: Op, slot: Slot },
}

/// What the Select tool holds.
#[derive(Default)]
pub struct TileSel {
    /// The layer the pick was made on.
    pub layer_id: Option<String>,
    pub picked: Picked,
    drag: Option<Drag>,
    pub clip: Option<TileClip>,
    /// Pastes since the last copy, so pasting again on the layer it came from steps across.
    pastes: u32,
    asked: Option<Asked>,
}

impl TileSel {
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// Where the outline is shown: the pick, carried along while it is being dragged.
    pub fn shown(&self) -> Picked {
        match &self.drag {
            Some(Drag::Move { shift, .. }) => self.picked.shifted(shift.0, shift.1),
            _ => self.picked.clone(),
        }
    }

    /// The box being dragged out, with how it changes the pick.
    pub fn boxed(&self) -> Option<(Cell, Cell, BoxHow)> {
        match &self.drag {
            Some(Drag::Box { from, to, how, .. }) => Some((*from, *to, *how)),
            _ => None,
        }
    }

    pub fn live(&self) -> Option<Live> {
        match &self.drag {
            Some(Drag::Move { s, shift, .. }) if *shift != (0, 0) => Some(s.live()),
            _ => None,
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// The question put when tiles would cover tiles. Replace and Keep can be remembered (Preferences, Behaviour); Cancel is for this time only.
pub fn cover_question(covered: usize, verb: &str) -> ChoiceDef {
    let tiles = plural(covered, "tile", "tiles");
    let opt = |value: &str, label: &str, detail: &str, once: bool| ChoiceOption { detail: Some(detail.into()), once: once.then_some(true), ..ChoiceOption::new(value, label) };
    let mut def = ChoiceDef::new(
        cover::CHOICE,
        "Tiles in the way",
        &format!("{verb} would cover {tiles} that {} already there. What should happen?", if covered == 1 { "is" } else { "are" }),
        vec![
            opt("replace", "Replace them", "Your tiles take the place of the ones that are there. Undo puts them back.", false),
            opt("keep", "Keep what's there", "Your tiles only go into empty cells. Where a tile is already there, it stays and yours is not put down.", false),
            opt("cancel", "Cancel", "Nothing changes.", true),
        ],
        "cancel",
        "Drawing",
    );
    def.dismiss = Some("cancel".into());
    def.must_ask = Some(true);
    def.remember_off = Some(true);
    def
}

/// The question put to pick the other tile layer: (id, name, size) of each.
pub fn layer_question(moving: bool, count: usize, layers: &[(String, String, String)]) -> ChoiceDef {
    let options = layers.iter().map(|(id, n, size)| ChoiceOption { detail: Some(size.clone()), once: Some(true), ..ChoiceOption::new(id, n) }).collect();
    let tiles = plural(count, "tile", "tiles");
    let (title, question) = if moving { ("Move tiles to a layer", format!("Move {tiles} to which tile layer?")) } else { ("Copy tiles to a layer", format!("Copy {tiles} to which tile layer?")) };
    let first = layers.first().map(|l| l.0.clone()).unwrap_or_default();
    let mut def = ChoiceDef::new("tiles.toLayer", title, &question, options, &first, "Drawing");
    def.must_ask = Some(true);
    def
}

/// The active layer's id when it is a tilemap.
fn tile_layer_id(store: &fl_doc::store::Store) -> Option<String> {
    let (li, _) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
    let l = &list(store.doc(), "layers")[li?];
    (s(l, "kind") == Some("tilemap")).then(|| s(l, "id").unwrap_or("").to_string())
}

/// A layer's map at a frame: columns, rows and cells (an empty map when it has no drawing there yet).
fn map_of(doc: &Value, layer: &Value, frame: f64) -> (i64, i64, Vec<u32>) {
    let m = MapSession::new(doc, layer, frame, false);
    (m.columns, m.rows, m.cells)
}

impl Draw {
    /// Once a frame: lets go of the pick when the tool or the layer changed, and takes in the answer to a question when it came.
    pub(in crate::app::draw) fn tsel_watch(&mut self, cx: &mut Cx) {
        let here = tile_layer_id(cx.store);
        let sel = &mut self.tile.sel;
        if !sel.picked.is_empty() && (cx.store.ui().tool != TOOL || here.as_deref() != sel.layer_id.as_deref()) && sel.drag.is_none() {
            sel.picked = Picked::default();
            self.tile.marks_changed = true;
        }
        self.tsel_poll(cx);
    }

    fn tsel_poll(&mut self, cx: &mut Cx) {
        let ready = match &self.tile.sel.asked {
            Some(Asked::Layer { slot, .. }) | Some(Asked::Cover { slot, .. }) => slot.borrow().is_some(),
            None => false,
        };
        if !ready {
            return;
        }
        let Some(asked) = self.tile.sel.asked.take() else { return };
        match asked {
            Asked::Layer { moving, src, frame, slot } => {
                let answer = slot.borrow_mut().take().flatten();
                if let Some(a) = answer {
                    self.tsel_across(moving, &src, &a.value, frame, cx);
                }
            }
            Asked::Cover { op, slot } => {
                let answer = slot.borrow_mut().take().flatten();
                // "Remember my choice" keeps it for every drawing; a drawing's own answer (Select tool options) still comes first.
                if let Some(a) = answer.as_ref().filter(|a| a.remember && matches!(a.value.as_str(), "replace" | "keep")) {
                    cx.choices.set_choice(cover::CHOICE, Some(&a.value));
                }
                match answer.as_ref().map(|a| a.value.as_str()) {
                    Some("replace") => self.tsel_apply(op, Overwrite::Replace, cx),
                    Some("keep") => self.tsel_apply(op, Overwrite::Keep, cx),
                    _ => self.hints.push("Nothing was changed.".into()),
                }
            }
        }
    }

    // ---------------------------------------------------------------- the pointer

    pub(super) fn tsel_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        // On a locked or hidden layer, a press on something on another layer goes there instead.
        let shut = super::super::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).1.is_some();
        if shut && self.leave_shut_layer(e, cx) {
            return;
        }
        let Some(layer) = self.tile_layer(cx) else { return };
        let session = self.tile_session(cx, &layer);
        let lid = session.layer_id.clone();
        let sel = &mut self.tile.sel;
        if sel.layer_id.as_deref() != Some(lid.as_str()) {
            sel.picked = Picked::default();
            sel.layer_id = Some(lid);
        }
        let here = session.cell(e.x, e.y);
        let take = e.alt || e.modifier;
        sel.drag = Some(if sel.picked.contains(here) && !e.shift && !e.modifier {
            // Pressing on a picked cell carries the pick (Alt carries copies).
            let grab = Grab::of(&session.cells, session.columns, session.rows, &sel.picked);
            Drag::Move { from: here, shift: (0, 0), copy: e.alt, grab, base: session.cells.clone(), s: session }
        } else {
            let how = if take { BoxHow::Take } else if e.shift { BoxHow::Add } else { BoxHow::Replace };
            Drag::Box { from: here, to: here, how, s: session }
        });
        self.tile.marks_changed = true;
    }

    pub(super) fn tsel_move(&mut self, e: &ToolPointer) {
        let picked = self.tile.sel.picked.clone();
        match self.tile.sel.drag.as_mut() {
            Some(Drag::Box { to, s, .. }) => *to = s.cell(e.x, e.y),
            Some(Drag::Move { from, shift, copy, grab, base, s }) => {
                let at = s.cell(e.x, e.y);
                *shift = clamp_shift(&picked, s.columns, s.rows, at.0 - from.0, at.1 - from.1);
                let vacate = if *copy { Picked::default() } else { picked };
                s.cells = place(&base[..], s.columns, s.rows, grab, shift.0, shift.1, &vacate, Overwrite::Replace).cells;
                self.live_changed = true;
            }
            None => return,
        }
        self.tile.marks_changed = true;
    }

    pub(super) fn tsel_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.tsel_move(e);
        let Some(drag) = self.tile.sel.drag.take() else { return };
        self.live_changed = true;
        self.tile.marks_changed = true;
        match drag {
            Drag::Box { from, to, how, s } => {
                let sel = &mut self.tile.sel;
                let (c, r) = (s.columns, s.rows);
                match how {
                    BoxHow::Replace => {
                        sel.picked = Picked::default();
                        sel.picked.add_rect(from.0, from.1, to.0, to.1, c, r);
                    }
                    BoxHow::Add => sel.picked.add_rect(from.0, from.1, to.0, to.1, c, r),
                    BoxHow::Take => sel.picked.take_rect(from.0, from.1, to.0, to.1, c, r),
                }
            }
            Drag::Move { shift, copy, grab, s, .. } => {
                if shift == (0, 0) {
                    return;
                }
                let picked = self.tile.sel.picked.clone();
                let lid = s.layer_id.clone();
                let op = Op {
                    label: if copy { "Copy tiles".into() } else { "Move tiles".into() },
                    route: Route::Here,
                    src: lid.clone(),
                    dest: lid,
                    frame: s.frame,
                    grab,
                    shift,
                    vacate: if copy { Picked::default() } else { picked.clone() },
                    moving: false,
                    select: picked.shifted(shift.0, shift.1),
                    dest_name: String::new(),
                };
                self.tsel_run(op, cx);
            }
        }
    }

    pub(super) fn tsel_cancel(&mut self) {
        self.tile.sel.drag = None;
    }

    // ---------------------------------------------------------------- doing things

    /// Works out what the op would do and asks first if it would cover tiles, or just does it.
    fn tsel_run(&mut self, op: Op, cx: &mut Cx) {
        let doc = cx.store.doc();
        let Some(dest) = find_layer(doc, Some(op.dest.as_str())).cloned() else { return };
        let (cols, rows, cells) = map_of(doc, &dest, op.frame);
        let vacate = if op.route == Route::Here { op.vacate.clone() } else { Picked::default() };
        let plan = place(&cells, cols, rows, &op.grab, op.shift.0, op.shift.1, &vacate, Overwrite::Replace);
        if op.grab.tile_count() == 0 {
            self.hints.push("There are no tiles in the cells you picked, only empty ones.".into());
            return;
        }
        if plan.off_map > 0 {
            self.hints.push(format!("{} would fall off the edge of the map, so nothing was moved. Pick fewer cells, or make that layer's map bigger.", plural(plan.off_map, "tile", "tiles")));
            return;
        }
        if plan.covered == 0 {
            return self.tsel_apply(op, Overwrite::Replace, cx);
        }
        let said = cover::pick(cover::drawing_cover(&cx.store.root_doc()), cx.choices.remembered_choice(cover::CHOICE).as_deref());
        if let Some(mode) = said.mode() {
            let n = plan.covered;
            self.tsel_apply(op, mode, cx);
            self.hints.push(match said {
                Cover::Keep => format!("Kept the {} that {} there; yours {} not put down on {}. You can change this in the Select tool's options.", plural(n, "tile", "tiles"), if n == 1 { "was" } else { "were" }, if n == 1 { "was" } else { "were" }, if n == 1 { "it" } else { "them" }),
                _ => format!("Replaced {}. Undo puts {} back. You can change this in the Select tool's options.", plural(n, "tile", "tiles"), if n == 1 { "it" } else { "them" }),
            });
            return;
        }
        let verb = match op.label.as_str() {
            "Paste tiles" => "Pasting".to_string(),
            l if l.starts_with("Copy") => "Copying".to_string(),
            _ => "Moving".to_string(),
        };
        let def = cover_question(plan.covered, &verb);
        let slot: Slot = Rc::new(RefCell::new(None));
        let put = slot.clone();
        self.tile.sel.asked = Some(Asked::Cover { op, slot });
        cx.choices.ask_now(&def, move |a| *put.borrow_mut() = Some(a));
    }

    /// Does the op, with the answer to what to do about tiles in the way.
    fn tsel_apply(&mut self, op: Op, mode: Overwrite, cx: &mut Cx) {
        if cx.store.ui().frame != op.frame {
            self.hints.push("The playhead moved while you were choosing, so nothing was changed. Try again.".into());
            return;
        }
        let doc = cx.store.doc();
        let Some(dest) = find_layer(doc, Some(op.dest.as_str())).cloned() else { return };
        let (cols, rows, dest_cells) = map_of(doc, &dest, op.frame);
        match op.route {
            Route::Here => {
                if tile_layer_id(cx.store).as_deref() != Some(op.dest.as_str()) {
                    self.hints.push("You changed layer while you were choosing, so nothing was changed. Try again.".into());
                    return;
                }
                let placed = place(&dest_cells, cols, rows, &op.grab, op.shift.0, op.shift.1, &op.vacate, mode);
                if placed.cells == dest_cells {
                    self.hints.push("Nothing changed: those tiles are already there.".into());
                    return;
                }
                self.tile_commit(cx, &op.label, cols, rows, placed.cells);
                self.tile.sel.layer_id = Some(op.dest.clone());
                self.tile.sel.picked = op.select;
            }
            Route::Across => {
                let Some(src) = find_layer(doc, Some(op.src.as_str())).cloned() else { return };
                let placed = place(&dest_cells, cols, rows, &op.grab, 0, 0, &Picked::default(), mode);
                if placed.cells == dest_cells {
                    self.hints.push("Nothing changed: those tiles are already there.".into());
                    return;
                }
                let mut edits = vec![(op.dest.clone(), cols, rows, placed.cells.clone())];
                if op.moving {
                    let (scols, srows, mut scells) = map_of(doc, &src, op.frame);
                    for c in &placed.landed {
                        set_one(&mut scells, scols, srows, *c);
                    }
                    edits.push((op.src.clone(), scols, srows, scells));
                }
                if !self.tsel_edit_layers(cx, &op.label, &op.src, edits) {
                    return;
                }
                let n = placed.landed.len();
                let mut said = format!("{} {} to {}. Undo puts {} back.", if op.moving { "Moved" } else { "Copied" }, plural(n, "tile", "tiles"), op.dest_name, if n == 1 { "it" } else { "them" });
                if !placed.left.is_empty() {
                    said.push_str(&format!(" {} stayed behind because tiles were already there.", plural(placed.left.len(), "tile", "tiles")));
                }
                self.hints.push(said);
                if op.moving {
                    self.tile.sel.picked = Picked(placed.left.iter().copied().collect());
                }
            }
        }
        self.tile.marks_changed = true;
        self.live_changed = true;
    }

    /// Changes the maps of several layers as one undo step. The layer in hand is put back as the active one at the end.
    fn tsel_edit_layers(&mut self, cx: &mut Cx, label: &str, back_to: &str, edits: Vec<(String, i64, i64, Vec<u32>)>) -> bool {
        let mark = cx.store.start_group();
        let mut failed: Option<EditResult> = None;
        for (layer_id, columns, rows, cells) in edits {
            cx.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id)), ..Default::default() });
            let cells_v = fl_doc::tiles::model::cells_value(&cells);
            let mut ecx = EditCx { choices: cx.choices, tracing: &mut self.tracing, answers: None };
            let r = edit_active_drawing(cx.store, &mut ecx, label, EditOpts { tilemap: true, ..Default::default() }, move |d, t| {
                if let Some(Value::Object(o)) = d.at(&fl_doc::path!["drawings", &t.drawing_id]) {
                    o.insert("columns".into(), serde_json::json!(columns));
                    o.insert("rows".into(), serde_json::json!(rows));
                    o.insert("cells".into(), cells_v);
                }
            });
            if r != EditResult::Ok {
                failed = Some(r);
                break;
            }
        }
        cx.store.set_ui(UiPatch { active_layer_id: Some(Some(back_to.to_string())), ..Default::default() });
        match failed {
            None => {
                cx.store.end_group(&mark, label);
                true
            }
            Some(r) => {
                cx.store.abort_group(mark);
                self.hints.push(r.hint().unwrap_or("That layer can't take tiles right now.").to_string());
                false
            }
        }
    }

    /// The cells of the active tile layer's map now, with the layer and the frame.
    fn tsel_map(&self, cx: &Cx) -> Option<(Value, i64, i64, Vec<u32>)> {
        let layer = find_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("tilemap")).cloned()?;
        let (c, r, cells) = map_of(cx.store.doc(), &layer, cx.store.ui().frame);
        Some((layer, c, r, cells))
    }

    // ---------------------------------------------------------------- the commands

    /// What Cut, Copy, Paste, Delete, Select all, Deselect, the arrow keys and the move-to-layer commands do on a tilemap layer. False when
    /// they are not for this layer or this moment, and the other kinds of layer can have them.
    pub(in crate::app::draw) fn tile_cmd(&mut self, c: &ToolCmd, cx: &mut Cx) -> bool {
        if tile_layer_id(cx.store).is_none() {
            return false;
        }
        let in_hand = cx.store.ui().tool == TOOL;
        let any = !self.tile.sel.picked.is_empty() && in_hand;
        match c {
            ToolCmd::Paste if self.tile.sel.clip.is_some() => self.tsel_paste(cx),
            ToolCmd::SelectAll => self.tsel_select_all(cx),
            ToolCmd::SelectNone if any => {
                self.tile.sel.picked = Picked::default();
                self.tile.marks_changed = true;
            }
            ToolCmd::Copy if any => {
                self.tsel_copy(cx);
            }
            ToolCmd::Cut if any => {
                if self.tsel_copy(cx) {
                    self.tsel_clear(cx, "Cut tiles");
                }
            }
            ToolCmd::Delete if any => self.tsel_clear(cx, "Clear tiles"),
            ToolCmd::Flip { horizontal } if any => self.tsel_flip(*horizontal, cx),
            ToolCmd::Duplicate if any => {
                // A copy put down a step across and down, picked, so it can be dragged where it goes.
                if self.tsel_copy(cx) {
                    self.tsel_paste(cx);
                }
            }
            ToolCmd::Nudge { dx, dy } if any => self.tsel_nudge(dx.round() as i64, dy.round() as i64, cx),
            ToolCmd::Tiles(TileCmd::ToLayer { moving }) if any => self.tsel_to_layer(*moving, cx),
            _ => return false,
        }
        true
    }

    fn tsel_select_all(&mut self, cx: &mut Cx) {
        let Some((layer, cols, rows, _)) = self.tsel_map(cx) else { return };
        if cx.store.ui().tool != TOOL {
            cx.store.set_ui(UiPatch { tool: Some(TOOL.into()), ..Default::default() });
        }
        let sel = &mut self.tile.sel;
        sel.layer_id = s(&layer, "id").map(String::from);
        sel.picked = Picked::default();
        sel.picked.add_rect(0, 0, cols - 1, rows - 1, cols, rows);
        self.tile.marks_changed = true;
    }

    /// Keeps the picked tiles for Paste. False when there is nothing but empty cells.
    fn tsel_copy(&mut self, cx: &mut Cx) -> bool {
        let Some((layer, cols, rows, cells)) = self.tsel_map(cx) else { return false };
        let grab = Grab::of(&cells, cols, rows, &self.tile.sel.picked);
        if grab.tile_count() == 0 {
            self.hints.push("There are no tiles in the cells you picked, only empty ones.".into());
            return false;
        }
        self.tile.sel.clip = Some(TileClip { grab, layer_id: s(&layer, "id").unwrap_or("").to_string() });
        self.tile.sel.pastes = 0;
        true
    }

    fn tsel_clear(&mut self, cx: &mut Cx, label: &str) {
        let Some((_, cols, rows, mut cells)) = self.tsel_map(cx) else { return };
        if clear_picked(&mut cells, cols, rows, &self.tile.sel.picked) == 0 {
            self.hints.push("Those cells are already empty.".into());
            return;
        }
        self.tile_commit(cx, label, cols, rows, cells);
        self.live_changed = true;
    }

    /// Mirrors the picked block in its own box, each tile turned to match (the right-click menu's Flip).
    fn tsel_flip(&mut self, across: bool, cx: &mut Cx) {
        let Some((_, cols, rows, cells)) = self.tsel_map(cx) else { return };
        match flip_picked(&cells, cols, rows, &self.tile.sel.picked, across) {
            Flipped::Done { cells, picked } => {
                self.tile_commit(cx, if across { "Flip tiles across" } else { "Flip tiles up and down" }, cols, rows, cells);
                self.tile.sel.picked = picked;
                self.tile.marks_changed = true;
                self.live_changed = true;
            }
            Flipped::Covers(n) => self.hints.push(format!("Flipping that shape would cover {} you didn't pick, so nothing was changed. Pick a box, or a shape that is the same flipped.", plural(n, "tile", "tiles"))),
            Flipped::Nothing => self.hints.push("There are no tiles in the cells you picked, only empty ones.".into()),
        }
    }

    fn tsel_nudge(&mut self, dx: i64, dy: i64, cx: &mut Cx) {
        let Some((layer, cols, rows, cells)) = self.tsel_map(cx) else { return };
        let picked = self.tile.sel.picked.clone();
        let shift = clamp_shift(&picked, cols, rows, dx, dy);
        if shift == (0, 0) {
            self.hints.push("That's the edge of the map. The tiles can't go further that way.".into());
            return;
        }
        let lid = s(&layer, "id").unwrap_or("").to_string();
        let op = Op {
            label: "Move tiles".into(),
            route: Route::Here,
            src: lid.clone(),
            dest: lid,
            frame: cx.store.ui().frame,
            grab: Grab::of(&cells, cols, rows, &picked),
            shift,
            vacate: picked.clone(),
            moving: false,
            select: picked.shifted(shift.0, shift.1),
            dest_name: String::new(),
        };
        self.tsel_run(op, cx);
    }

    /// Puts the copied tiles on the layer in hand, at the cells they came from (a step across for each paste on the layer they came from, so
    /// a paste on top of its own copy is not a paste of nothing), and picks them.
    fn tsel_paste(&mut self, cx: &mut Cx) {
        let Some(clip) = self.tile.sel.clip.clone() else { return };
        let Some(layer) = self.tile_layer(cx) else { return };
        let (cols, rows, _) = map_of(cx.store.doc(), &layer, cx.store.ui().frame);
        let lid = s(&layer, "id").unwrap_or("").to_string();
        if cx.store.ui().tool != TOOL {
            cx.store.set_ui(UiPatch { tool: Some(TOOL.into()), ..Default::default() });
        }
        let want = paste_shift(clip.layer_id == lid, self.tile.sel.pastes);
        let from = clip.grab.picked();
        let shift = clamp_shift(&from, cols, rows, want.0, want.1);
        self.tile.sel.pastes += 1;
        let op = Op {
            label: "Paste tiles".into(),
            route: Route::Here,
            src: clip.layer_id.clone(),
            dest: lid.clone(),
            frame: cx.store.ui().frame,
            grab: clip.grab,
            shift,
            vacate: Picked::default(),
            moving: false,
            select: from.shifted(shift.0, shift.1).on_map(cols, rows),
            dest_name: String::new(),
        };
        self.tile.sel.layer_id = Some(lid);
        self.tsel_run(op, cx);
    }

    /// Move or copy the picked tiles to another tile layer: asks which when there are several.
    fn tsel_to_layer(&mut self, moving: bool, cx: &mut Cx) {
        let Some((layer, cols, rows, cells)) = self.tsel_map(cx) else { return };
        let src = s(&layer, "id").unwrap_or("").to_string();
        let frame = cx.store.ui().frame;
        let count = Grab::of(&cells, cols, rows, &self.tile.sel.picked).tile_count();
        if count == 0 {
            self.hints.push("There are no tiles in the cells you picked, only empty ones.".into());
            return;
        }
        let others: Vec<(String, String, String)> = list(cx.store.doc(), "layers")
            .iter()
            .filter(|l| s(l, "kind") == Some("tilemap") && s(l, "id") != Some(src.as_str()))
            .map(|l| {
                let (c, r, _) = map_of(cx.store.doc(), l, frame);
                (s(l, "id").unwrap_or("").to_string(), s(l, "name").unwrap_or("Tiles").to_string(), format!("{c} x {r} cells"))
            })
            .collect();
        match others.len() {
            0 => self.hints.push("There's no other tile layer to send them to. Add one with the Tiles button at the top of the Layers panel.".into()),
            1 => self.tsel_across(moving, &src, &others[0].0, frame, cx),
            _ => {
                let def = layer_question(moving, count, &others);
                let slot: Slot = Rc::new(RefCell::new(None));
                let put = slot.clone();
                self.tile.sel.asked = Some(Asked::Layer { moving, src, frame, slot });
                cx.choices.ask_now(&def, move |a| *put.borrow_mut() = Some(a));
            }
        }
    }

    fn tsel_across(&mut self, moving: bool, src: &str, dest: &str, frame: f64, cx: &mut Cx) {
        if cx.store.ui().frame != frame || tile_layer_id(cx.store).as_deref() != Some(src) {
            self.hints.push("The layer or the playhead moved while you were choosing, so nothing was changed. Try again.".into());
            return;
        }
        let doc = cx.store.doc();
        let (Some(from), Some(to)) = (find_layer(doc, Some(src)).cloned(), find_layer(doc, Some(dest)).cloned()) else { return };
        let (cols, rows, cells) = map_of(doc, &from, frame);
        let grab = Grab::of(&cells, cols, rows, &self.tile.sel.picked);
        let name = s(&to, "name").unwrap_or("that layer").to_string();
        let op = Op {
            label: format!("{} tiles to {name}", if moving { "Move" } else { "Copy" }),
            route: Route::Across,
            src: src.to_string(),
            dest: dest.to_string(),
            frame,
            grab,
            shift: (0, 0),
            vacate: Picked::default(),
            moving,
            select: self.tile.sel.picked.clone(),
            dest_name: name,
        };
        self.tsel_run(op, cx);
    }

    // ---------------------------------------------------------------- the marks

    /// The pick as an outline (with a light fill when it is small enough to be quick), and the box being dragged out.
    pub(super) fn tsel_marks(&self, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, store: &fl_doc::store::Store) {
        use egui::{Color32, Rect, Stroke};
        let doc = store.doc();
        let Some(layer) = find_layer(doc, store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("tilemap")) else { return };
        if !doc.get("tileset").is_some_and(Value::is_object) {
            return;
        }
        let line = Color32::from_rgb(0x1e, 0x7a, 0xe8);
        let clip = painter.clip_rect().expand(4.0);
        let corner = |c: Cell| {
            let r = slot_rect(doc, layer, c.0, c.1);
            to_win((r.0, r.1))
        };
        let shown = self.tile.sel.shown();
        if shown.len() <= 6000 {
            for &(x, y) in &shown.0 {
                let r = slot_rect(doc, layer, x, y);
                let rect = Rect::from_two_pos(to_win((r.0, r.1)), to_win((r.0 + r.2, r.1 + r.3)));
                if clip.intersects(rect) {
                    painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(40, 130, 230, 80));
                }
            }
        }
        let carrying = self.tile.sel.drag.is_some() && self.tile.sel.boxed().is_none();
        let (white, blue) = (Stroke::new(3.0, Color32::from_white_alpha(200)), Stroke::new(2.0, if carrying { Color32::from_rgb(0xff, 0xc9, 0x4a) } else { line }));
        let edges = shown.outline();
        for stroke in [white, blue] {
            for (a, b) in &edges {
                let (p, q) = (corner(*a), corner(*b));
                if clip.intersects(Rect::from_two_pos(p, q).expand(1.0)) {
                    painter.line_segment([p, q], stroke);
                }
            }
        }
        if let Some((from, to, how)) = self.tile.sel.boxed() {
            let (x0, y0, x1, y1) = (from.0.min(to.0), from.1.min(to.1), from.0.max(to.0), from.1.max(to.1));
            let r0 = slot_rect(doc, layer, x0, y0);
            let r1 = slot_rect(doc, layer, x1, y1);
            let rect = Rect::from_two_pos(to_win((r0.0, r0.1)), to_win((r1.0 + r1.2, r1.1 + r1.3)));
            let col = if how == BoxHow::Take { Color32::from_rgb(0xff, 0x6f, 0x91) } else { line };
            painter.rect_filled(rect, 0.0, col.gamma_multiply(0.14));
            painter.rect_stroke(rect, 0.0, Stroke::new(2.0, col), egui::StrokeKind::Middle);
        }
    }
}

/// Empties one cell of a map (used for the cells a move left behind).
fn set_one(cells: &mut [u32], columns: i64, rows: i64, c: Cell) {
    fl_doc::tiles::cells::set_cell(cells, columns, rows, c.0, c.1, 0);
}

impl TileDraw {
    /// Tells the commands whether the tile pick and the tile copy are there (see `Draw::sync_clip_flags`).
    pub fn sel_flags(&self) -> (bool, bool) {
        (!self.sel.picked.is_empty(), self.sel.clip.is_some())
    }
}
