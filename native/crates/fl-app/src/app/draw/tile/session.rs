//! A map edit in progress: a private copy of the cells, shown live, committed as one step (`MapSession` in `src/tiles/tools.ts`).

use super::super::{Cx, Draw, Live};
use fl_doc::doc::cel_at;
use fl_doc::jv::{f_or, list, s};
use fl_doc::tiles::cells::*;
use fl_doc::tiles::model::{cells_of, tile_size};
use fl_doc::tiles::terrain::heal_cells;
use serde_json::Value;
use std::rc::Rc;

pub struct MapSession {
    pub layer_id: String,
    pub frame: f64,
    pub columns: i64,
    pub rows: i64,
    pub cells: Vec<u32>,
    base_id: Option<String>,
    pub changed: bool,
    /// Edges pick themselves (the tileset has terrains and the choice is on).
    pub auto: bool,
    original: Vec<u32>,
    /// The slots set since the edges were last picked.
    pending: Option<(i64, i64, i64, i64)>,
    /// The tileset, for picking edges.
    tileset: Value,
    /// Where slot (0, 0) starts and how big a slot is, in document pixels.
    origin: (f64, f64),
    slot: (f64, f64),
}

impl MapSession {
    pub fn new(doc: &Value, layer: &Value, frame: f64, auto: bool) -> MapSession {
        let drawing = cel_at(layer, frame).and_then(|i| s(&list(layer, "cels")[i], "drawingId")).and_then(|id| doc.get("drawings").and_then(|ds| ds.get(id))).filter(|d| s(d, "kind") == Some("tilemap"));
        let (columns, rows, cells, base_id) = match drawing {
            Some(d) => (f_or(d, "columns", 0.0) as i64, f_or(d, "rows", 0.0) as i64, cells_of(d), s(d, "id").map(String::from)),
            None => {
                let (c, r) = fl_doc::doc::tilemap_grid(doc, layer);
                (c as i64, r as i64, vec![0; (c * r) as usize], None)
            }
        };
        let ps = f_or(layer, "pixelSize", 1.0);
        let (tw, th) = tile_size(doc);
        MapSession {
            layer_id: s(layer, "id").unwrap_or("").to_string(),
            frame,
            columns,
            rows,
            original: cells.clone(),
            cells,
            base_id,
            changed: false,
            auto,
            pending: None,
            tileset: doc.get("tileset").cloned().unwrap_or(Value::Null),
            origin: fl_doc::doc::tile_origin(doc, ps),
            slot: (tw * ps, th * ps),
        }
    }

    /// The slot under a document position (may be outside the map).
    pub fn cell(&self, x: f64, y: f64) -> (i64, i64) {
        (((x - self.origin.0) / self.slot.0).floor() as i64, ((y - self.origin.1) / self.slot.1).floor() as i64)
    }

    pub fn set(&mut self, x: i64, y: i64, v: u32) {
        if !set_cell(&mut self.cells, self.columns, self.rows, x, y, v) {
            return;
        }
        self.changed = true;
        self.pending = Some(match self.pending {
            Some(p) => (p.0.min(x), p.1.min(y), p.2.max(x), p.3.max(y)),
            None => (x, y, x, y),
        });
    }

    /// Picks the edge and corner tiles around what was just painted.
    fn heal(&mut self, b: Option<(i64, i64, i64, i64)>) {
        if !self.auto {
            return;
        }
        if let Some(b) = b {
            heal_cells(&mut self.cells, self.columns, self.rows, &self.tileset, b.0 - 1, b.1 - 1, b.2 + 1, b.3 + 1);
        }
    }

    /// Shows the cells as they are now.
    pub fn flush(&mut self, _doc: &Value) {
        let p = self.pending.take();
        self.heal(p);
    }

    pub fn live(&self) -> Live {
        Live::Cells { layer_id: self.layer_id.clone(), drawing_id: self.base_id.clone(), frame: self.frame, columns: self.columns, rows: self.rows, cells: Rc::new(self.cells.clone()) }
    }

    /// Lands the edit as one undo step, or does nothing when nothing changed.
    pub fn commit_with(mut self, draw: &mut Draw, cx: &mut Cx, label: &str) {
        draw.live_changed = true;
        if !self.changed {
            return;
        }
        // Rectangles and fills change slots without `set`: find what changed and pick the edges around it.
        if self.auto {
            let b = changed_box(&self.original, &self.cells, self.columns);
            self.heal(b);
        }
        draw.tile_commit(cx, label, self.columns, self.rows, self.cells);
    }
}
