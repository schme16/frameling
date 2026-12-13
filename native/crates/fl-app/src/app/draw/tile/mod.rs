//! The tile tools, for tilemap layers: Tile brush [B], Tile rectangle [R], Tile fill [G], Tile eraser [E] and Pick tile [I] (`src/tiles/tools.ts`), and the
//! Collision tool (`shapeTool.ts`, in `shape.rs`). They share keys with the drawing tools, which only work on other kinds of layer, so B is always "paint".
//!
//! A gesture works on a copy of the map shown live on the canvas and lands as one undo step when the pen lifts, like the pixel tools. Held to
//! `native/goldens/tiles/scenes.json.gz` (`test/native/tiles.gen.test.ts`).

pub mod marks;
pub mod select;
pub mod session;
pub mod shape;

#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod tests;

use super::edit::{active_layer, EditOpts};
use super::pending::Then;
use super::{Cx, Draw};
use fl_doc::choices::{AskOpts, Gently};
use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{f_or, list, s};
use fl_doc::tiles::cells::*;
use fl_doc::tiles::model::{cells_of, find_tile, tile_size};
use fl_doc::tiles::ops::Tiles;
use fl_doc::tiles::terrain::has_terrain_tiles;
use fl_pen::stream::ToolPointer;
use serde_json::Value;
use session::MapSession;
use std::cell::RefCell;
use std::rc::Rc;

/// The choice that says whether painting with a terrain tile picks the edges that fit.
pub const AUTO_EDGES: &str = "tiles.autoEdges";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileTool {
    Brush,
    Rect,
    Fill,
    Eraser,
    Picker,
    Shape,
    /// Pick cells, carry them, send them to another layer (`select.rs`).
    Select,
}

impl TileTool {
    pub fn of(id: &str) -> Option<TileTool> {
        Some(match id {
            "tile-brush" => TileTool::Brush,
            "tile-rect" => TileTool::Rect,
            "tile-fill" => TileTool::Fill,
            "tile-eraser" => TileTool::Eraser,
            "tile-picker" => TileTool::Picker,
            "tile-shape" => TileTool::Shape,
            select::TOOL => TileTool::Select,
            _ => return None,
        })
    }
}

/// A rectangle being dragged out.
pub(super) struct RectDrag {
    s: MapSession,
    pub from: (i64, i64),
    pub value: u32,
}

/// The grid handle being dragged: where the grid would start.
#[derive(Clone, Copy)]
pub(super) struct GridDrag {
    pub gx: f64,
    pub gy: f64,
}

/// What the tile tools hold between pen events.
pub struct TileDraw {
    /// The tile workspace's state, shared with the commands and the panel.
    pub tiles: Rc<RefCell<Tiles>>,
    pub(super) s: Option<MapSession>,
    last: Option<(i64, i64)>,
    value: u32,
    picking: bool,
    /// The eraser has the pen.
    erase: bool,
    /// Where the last stroke ended, for Shift+click straight lines: the layer and the slot.
    last_end: Option<(String, i64, i64)>,
    pub(super) rect: Option<RectDrag>,
    pub(super) grid_drag: Option<GridDrag>,
    /// Alt is held over the canvas (the grid handle shows).
    pub alt_held: bool,
    pub shape: shape::ShapeState,
    /// The Select tool's pick, drag, copied tiles and open question.
    pub sel: select::TileSel,
    /// The tile pictures the ghost and the options draw.
    pub thumbs: crate::app::tiles::thumbs::Thumbs,
    /// Something shown over the canvas changed.
    pub marks_changed: bool,
}

impl Default for TileDraw {
    fn default() -> Self {
        TileDraw { tiles: Rc::new(RefCell::new(Tiles::new())), s: None, last: None, value: 0, picking: false, erase: false, last_end: None, rect: None, grid_drag: None, alt_held: false, shape: Default::default(), sel: Default::default(), thumbs: Default::default(), marks_changed: false }
    }
}

impl TileDraw {
    pub fn busy(&self) -> bool {
        self.s.is_some() || self.rect.is_some() || self.grid_drag.is_some() || self.picking || self.shape.busy() || self.sel.busy()
    }
}

const NOT_A_MAP: &str = "Tile tools work on tilemap layers. Add one with the Tiles button at the top of the Layers panel.";

impl Draw {
    /// The tilemap layer being drawn on, or a hint about why not.
    fn tile_layer(&mut self, cx: &Cx) -> Option<Value> {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            self.say(p);
            return None;
        }
        let layer = list(cx.store.doc(), "layers")[li.expect("a layer when there is no problem")].clone();
        if s(&layer, "kind") != Some("tilemap") {
            self.hints.push(NOT_A_MAP.into());
            return None;
        }
        Some(layer)
    }

    /// The cell value the brush paints, or 0 with a hint when there's nothing to paint with yet.
    fn tile_value(&mut self, cx: &Cx) -> u32 {
        let doc = cx.store.doc();
        let tiles = fl_doc::tiles::model::tiles_of(doc);
        if tiles.is_empty() {
            self.hints.push("There are no tiles yet. Make one in the Tileset panel (New tile).".into());
            return 0;
        }
        let mut t = self.tile.tiles.borrow_mut();
        let mut brush = t.ui.brush;
        if find_tile(doc, brush).is_none() {
            brush = f_or(&tiles[0], "key", 0.0) as u32;
            t.ui.brush = brush;
        }
        let (tw, th) = tile_size(doc);
        let mut flags = t.ui.flags;
        if flags != 0 && tw != th {
            flags = cell_flags(flags) & !FLIP_D;
        }
        make_cell(brush, flags)
    }

    /// Do edges pick themselves right now?
    fn auto_edges_on(&self, cx: &Cx) -> bool {
        has_terrain_tiles(cx.store.doc().get("tileset")) && cx.choices.current_choice(AUTO_EDGES).as_deref() == Some("on")
    }

    /// The first time you paint with a terrain tile, say edges are being picked (with a Change button), and remember the answer.
    fn tell_about_edges(&self, cx: &Cx, brush: u32) {
        if find_tile(cx.store.doc(), brush).is_some_and(|t| t.get("terrain").is_some()) {
            let _ = cx.choices.with_choice(AUTO_EDGES, |_| {}, &AskOpts { matters: None, gently: Some(Gently::Yes) });
        }
    }

    fn tile_session(&self, cx: &Cx, layer: &Value) -> MapSession {
        MapSession::new(cx.store.doc(), layer, cx.store.ui().frame, self.auto_edges_on(cx))
    }

    /// What's under a document position on the active tilemap layer.
    fn tile_cell_under(&self, cx: &Cx, x: f64, y: f64) -> u32 {
        let doc = cx.store.doc();
        let Some(layer) = find_layer(doc, cx.store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("tilemap")) else { return 0 };
        let Some(d) = cel_at(layer, cx.store.ui().frame).and_then(|i| s(&list(layer, "cels")[i], "drawingId")).and_then(|id| doc.get("drawings").and_then(|ds| ds.get(id))).filter(|d| s(d, "kind") == Some("tilemap")) else { return 0 };
        let (cx_, cy_) = fl_doc::tiles::model::doc_to_cell(doc, layer, x, y);
        get_cell(&cells_of(d), f_or(d, "columns", 0.0) as i64, f_or(d, "rows", 0.0) as i64, cx_, cy_)
    }

    /// Picks up the tile (and how it is turned) under the pointer.
    fn tile_pick_at(&mut self, e: &ToolPointer, cx: &Cx, speak: bool) -> bool {
        let v = self.tile_cell_under(cx, e.x, e.y);
        if v == 0 {
            if speak {
                self.hints.push("There's no tile there to pick up.".into());
            }
            return false;
        }
        let mut t = self.tile.tiles.borrow_mut();
        t.ui.brush = cell_key(v);
        t.ui.flags = cell_flags(v);
        false || true
    }

    /// The active tilemap layer with a tileset, for the grid handle (exactly the picked layer, not the top one).
    fn tile_handle_layer(&self, cx: &Cx) -> Option<Value> {
        let doc = cx.store.doc();
        find_layer(doc, cx.store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("tilemap") && doc.get("tileset").is_some_and(Value::is_object)).cloned()
    }

    /// Where the first tile edge sits on the layer, in document pixels (the handle's place).
    pub fn tile_handle_at(&self, store: &fl_doc::store::Store, layer: &Value) -> (f64, f64) {
        let ts = store.doc().get("tileset");
        let ps = f_or(layer, "pixelSize", 1.0);
        (ts.map_or(0.0, |t| f_or(t, "gridX", 0.0)) * ps, ts.map_or(0.0, |t| f_or(t, "gridY", 0.0)) * ps)
    }

    /// The grid start (art pixels, kept inside the first tile) for a pointer position.
    fn tile_grid_from(&self, cx: &Cx, layer: &Value, e: &ToolPointer) -> GridDrag {
        let (tw, th) = tile_size(cx.store.doc());
        let ps = f_or(layer, "pixelSize", 1.0);
        GridDrag { gx: clamp_grid(e.x / ps, tw), gy: clamp_grid(e.y / ps, th) }
    }

    /// The grid handle is shown and grabs with Alt held or while the form is open.
    pub fn tile_handle_on(&self, alt: bool) -> bool {
        fl_doc::tiles::ui::grid_handle_on(alt, self.tile.tiles.borrow().ui.size_form)
    }

    pub(super) fn tile_down(&mut self, t: TileTool, e: &ToolPointer, cx: &mut Cx) {
        if t == TileTool::Shape {
            return self.coll_down(e, cx);
        }
        if t == TileTool::Select {
            return self.tsel_down(e, cx);
        }
        // The grid handle comes first, wherever the tool is.
        if let Some(layer) = self.tile_handle_layer(cx) {
            if self.tile_handle_on(e.alt) {
                let p = self.tile_handle_at(cx.store, &layer);
                if (e.x - p.0).hypot(e.y - p.1) * cx.zoom <= 9.0 {
                    self.tile.grid_drag = Some(self.tile_grid_from(cx, &layer, e));
                    self.tile.marks_changed = true;
                    return;
                }
            }
        }
        match t {
            TileTool::Brush | TileTool::Eraser => {
                self.tile.erase = t == TileTool::Eraser;
                self.tile_paint_down(t == TileTool::Eraser, e, cx)
            }
            TileTool::Rect => self.tile_rect_down(e, cx),
            TileTool::Fill => self.tile_fill_down(e, cx),
            TileTool::Picker => {
                self.tile_pick_at(e, cx, true);
                self.tile.picking = true;
            }
            TileTool::Shape | TileTool::Select => {}
        }
    }

    pub(super) fn tile_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.tile.shape.drag_open() {
            return self.coll_move(e, cx);
        }
        if self.tile.sel.busy() {
            return self.tsel_move(e);
        }
        if self.tile.grid_drag.is_some() {
            if let Some(layer) = self.tile_handle_layer(cx) {
                self.tile.grid_drag = Some(self.tile_grid_from(cx, &layer, e));
                self.tile.marks_changed = true;
                return;
            }
        }
        if self.tile.picking {
            self.tile_pick_at(e, cx, false);
        } else if self.tile.s.is_some() {
            let to = self.tile.s.as_ref().expect("checked").cell(e.x, e.y);
            self.tile_stamp_line(to, cx);
        }
    }

    pub(super) fn tile_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.tile.shape.drag_open() {
            return self.coll_up(e, cx);
        }
        if self.tile.sel.busy() {
            return self.tsel_up(e, cx);
        }
        if let Some(g) = self.tile.grid_drag.take() {
            let ts = cx.store.doc().get("tileset");
            let (was_x, was_y) = (ts.map_or(0.0, |t| f_or(t, "gridX", 0.0)), ts.map_or(0.0, |t| f_or(t, "gridY", 0.0)));
            if g.gx != was_x || g.gy != was_y {
                self.tile.tiles.borrow_mut().set_tile_grid(cx.store, g.gx, g.gy);
                self.hints.push(if g.gx != 0.0 || g.gy != 0.0 { format!("The tile grid now starts {} across and {} down. Undo puts it back.", g.gx, g.gy) } else { "The tile grid starts at the corner again.".into() });
            }
            self.tile.marks_changed = true;
            return;
        }
        let erase = self.tile.erase;
        if self.tile.rect.is_some() {
            return self.tile_rect_up(e, cx);
        }
        self.tile.picking = false;
        let Some(s) = self.tile.s.take() else { return };
        if let Some(l) = self.tile.last {
            self.tile.last_end = Some((s.layer_id.clone(), l.0, l.1));
        }
        s.commit_with(self, cx, if erase { "Erase tiles" } else { "Paint tiles" });
        self.tile.last = None;
    }

    pub(super) fn tile_cancel(&mut self) {
        self.tile.s = None;
        self.tile.rect = None;
        self.tile.grid_drag = None;
        self.tsel_cancel();
        self.tile.last = None;
        self.tile.picking = false;
        self.coll_cancel();
        self.live_changed = true;
        self.tile.marks_changed = true;
    }

    // ---------------------------------------------------------------- brush and eraser

    fn tile_stamp_line(&mut self, to: (i64, i64), cx: &Cx) {
        let value = self.tile.value;
        let last = self.tile.last;
        if let Some(s) = self.tile.s.as_mut() {
            match last {
                Some(l) => {
                    for (x, y) in cell_line(l.0, l.1, to.0, to.1) {
                        s.set(x, y, value);
                    }
                }
                None => s.set(to.0, to.1, value),
            }
            self.tile.last = Some(to);
            s.flush(cx.store.doc());
            self.live_changed = true;
        }
    }

    fn tile_paint_down(&mut self, erase: bool, e: &ToolPointer, cx: &mut Cx) {
        // Alt+click picks up a tile, like the eyedropper.
        if !erase && e.alt {
            self.tile.picking = true;
            self.tile_pick_at(e, cx, true);
            return;
        }
        let Some(layer) = self.tile_layer(cx) else { return };
        let value = if erase { 0 } else { self.tile_value(cx) };
        if !erase && value == 0 {
            return;
        }
        if !erase {
            self.tell_about_edges(cx, cell_key(value));
        }
        let s = self.tile_session(cx, &layer);
        let here = s.cell(e.x, e.y);
        // Shift+click: a straight line from where the last stroke ended.
        let lid = s.layer_id.clone();
        self.tile.last = self.tile.last_end.as_ref().filter(|l| e.shift && l.0 == lid).map(|l| (l.1, l.2));
        self.tile.value = value;
        self.tile.s = Some(s);
        self.tile_stamp_line(here, cx);
    }

    // ---------------------------------------------------------------- rectangle

    fn tile_rect_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(layer) = self.tile_layer(cx) else { return };
        // Alt+drag clears a rectangle instead.
        let value = if e.alt { 0 } else { self.tile_value(cx) };
        if !e.alt && value == 0 {
            return;
        }
        if value != 0 {
            self.tell_about_edges(cx, cell_key(value));
        }
        let s = self.tile_session(cx, &layer);
        let from = s.cell(e.x, e.y);
        self.tile.rect = Some(RectDrag { s, from, value });
        self.tile.marks_changed = true;
    }

    fn tile_rect_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(RectDrag { mut s, from, value }) = self.tile.rect.take() else { return };
        let to = s.cell(e.x, e.y);
        let (c, r) = (s.columns, s.rows);
        if fill_cell_rect(&mut s.cells, c, r, from.0, from.1, to.0, to.1, value) > 0 {
            s.changed = true;
        }
        s.commit_with(self, cx, if value != 0 { "Fill a rectangle with tiles" } else { "Clear a rectangle of tiles" });
        self.tile.marks_changed = true;
    }

    // ---------------------------------------------------------------- fill

    fn tile_fill_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(layer) = self.tile_layer(cx) else { return };
        let value = self.tile_value(cx);
        if value == 0 {
            return;
        }
        self.tell_about_edges(cx, cell_key(value));
        let mut s = self.tile_session(cx, &layer);
        let c = s.cell(e.x, e.y);
        if c.0 < 0 || c.1 < 0 || c.0 >= s.columns || c.1 >= s.rows {
            self.hints.push("Click inside the map to fill.".into());
            return;
        }
        let (cols, rows) = (s.columns, s.rows);
        if flood_cells(&mut s.cells, cols, rows, c.0, c.1, value) > 0 {
            s.changed = true;
        } else {
            self.hints.push("That area already has this tile.".into());
        }
        s.commit_with(self, cx, "Fill with tiles");
    }

    /// What the tile tools are showing live: the map as the gesture has it so far.
    pub(super) fn tile_live(&self, store: &fl_doc::store::Store) -> Option<super::Live> {
        if let Some(l) = self.tile.sel.live() {
            return Some(l);
        }
        let s = self.tile.s.as_ref()?;
        let _ = store;
        Some(s.live())
    }

    /// The cell values of the drawing under the active layer, for the ghost and the collision view.
    pub fn tile_map_cells(&self, store: &fl_doc::store::Store, layer: &Value) -> Option<(i64, i64, Vec<u32>)> {
        let doc = store.doc();
        let d = cel_at(layer, store.ui().frame).and_then(|i| s(&list(layer, "cels")[i], "drawingId")).and_then(|id| doc.get("drawings").and_then(|ds| ds.get(id))).filter(|d| s(d, "kind") == Some("tilemap"))?;
        Some((f_or(d, "columns", 0.0) as i64, f_or(d, "rows", 0.0) as i64, cells_of(d)))
    }

    /// "Show me how" for stamping: a row of the tile along the bottom of the map, as the tile brush would paint it.
    pub fn tile_stamp_demo(&mut self, key: u32, cx: &mut Cx) -> bool {
        let value = make_cell(key, 0);
        self.edit(cx, "Paint tiles", EditOpts { tilemap: true, ..Default::default() }, Then::Nothing, move |d, t| {
            let (columns, rows) = {
                let dr = &d.doc()["drawings"][&t.drawing_id];
                (f_or(dr, "columns", 0.0) as i64, f_or(dr, "rows", 0.0) as i64)
            };
            let mut cells = cells_of(&d.doc()["drawings"][&t.drawing_id]);
            let y = (rows - 1).max(0);
            for x in 0..columns {
                if let Some(c) = cells.get_mut((y * columns + x) as usize) {
                    *c = value;
                }
            }
            if let Some(Value::Object(o)) = d.at(&fl_doc::path!["drawings", &t.drawing_id]) {
                o.insert("cells".into(), fl_doc::tiles::model::cells_value(&cells));
            }
        });
        true
    }

    /// Commits the cells of a session as one undo step.
    pub(super) fn tile_commit(&mut self, cx: &mut Cx, label: &str, columns: i64, rows: i64, cells: Vec<u32>) {
        let cells_v = fl_doc::tiles::model::cells_value(&cells);
        self.edit(cx, label, EditOpts { tilemap: true, ..Default::default() }, Then::Nothing, move |d, t| {
            if let Some(Value::Object(o)) = d.at(&fl_doc::path!["drawings", &t.drawing_id]) {
                o.insert("columns".into(), serde_json::json!(columns));
                o.insert("rows".into(), serde_json::json!(rows));
                o.insert("cells".into(), cells_v);
            }
        });
    }
}

