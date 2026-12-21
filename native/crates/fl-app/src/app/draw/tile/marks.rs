//! What the tile tools draw over the page: the brush tile as a ghost over the slot under the pen, the grid handle, the collision shapes over a
//! level, and the Collision tool's outlines and corner handles (`overlay` in `src/tiles/tools.ts`, `shapeTool.ts`, `collisionView.ts`).

use super::super::Draw;
use crate::app::tiles::thumbs::paint_turned;
use egui::{pos2, vec2, Color32, Pos2, Rect, Stroke};
use fl_doc::doc::find_layer;
use fl_doc::jv::{f_or, list, s};
use fl_doc::store::Store;
use fl_doc::tiles::model::{find_tile, slot_rect, tile_size};
use fl_doc::tiles::shapes::*;
use serde_json::Value;

const SHAPE_LINE: Color32 = Color32::from_rgb(0xff, 0x4d, 0x7a);
const SHAPE_FILL: Color32 = Color32::from_rgba_premultiplied(0x47, 0x15, 0x22, 0x47);
const GHOST: Color32 = Color32::from_rgb(0x5a, 0xb8, 0xff);
const GHOST_ERASE: Color32 = Color32::from_rgb(0xff, 0x6f, 0x91);

type ToWin<'a> = &'a dyn Fn((f64, f64)) -> Pos2;

fn poly(p: &egui::Painter, pts: &[Pos2], fill: bool, stroke: Stroke, dashed: bool) {
    if pts.len() < 2 {
        return;
    }
    if fill {
        p.add(egui::Shape::convex_polygon(pts.to_vec(), SHAPE_FILL, Stroke::NONE));
    }
    let mut closed = pts.to_vec();
    closed.push(pts[0]);
    if dashed {
        p.extend(egui::Shape::dashed_line(&closed, stroke, 5.0, 4.0));
    } else {
        p.add(egui::Shape::line(closed, stroke));
    }
}

/// Fills and outlines one set of shapes (document pixels).
fn outline(p: &egui::Painter, to_win: ToWin, shapes: &[Vec<(f64, f64)>], one_way: bool, weight: f32) {
    for pts in shapes {
        let w: Vec<Pos2> = pts.iter().map(|q| to_win(*q)).collect();
        poly(p, &w, true, Stroke::new(weight, SHAPE_LINE), one_way);
    }
}

impl Draw {
    /// The tile tools' marks over the page.
    pub fn tile_marks(&mut self, painter: &egui::Painter, to_win: ToWin, zoom: f64, store: &Store, tool: &str) {
        if tool == "tile-shape" {
            return self.coll_marks(painter, to_win, zoom, store);
        }
        if tool == super::select::TOOL {
            return self.tsel_marks(painter, to_win, store);
        }
        if !matches!(tool, "tile-brush" | "tile-rect" | "tile-fill" | "tile-eraser" | "tile-picker") {
            return;
        }
        let doc = store.doc();
        let Some(layer) = find_layer(doc, store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("tilemap")).cloned() else { return };
        let ui = self.tile.tiles.borrow().ui.clone();
        // The collision shapes of every map, when asked for.
        if ui.show_shapes && doc.get("tileset").is_some_and(Value::is_object) {
            for l in list(doc, "layers").iter().filter(|l| s(l, "kind") == Some("tilemap") && l.get("visible") != Some(&Value::Bool(false))) {
                self.tile_collision_marks(painter, to_win, store, l);
            }
        }
        // The ghost under the pen.
        if matches!(tool, "tile-brush" | "tile-rect" | "tile-fill" | "tile-eraser") && self.tile.s.is_none() && doc.get("tileset").is_some_and(Value::is_object) {
            if let Some(h) = self.hover {
                let (cx_, cy_) = fl_doc::tiles::model::doc_to_cell(doc, &layer, h.0, h.1);
                let (from, erase) = match &self.tile.rect {
                    Some(r) => (r.from, r.value == 0),
                    None => ((cx_, cy_), tool == "tile-eraser"),
                };
                self.tile_ghost(painter, to_win, store, &layer, from, (cx_, cy_), erase, &ui);
            }
        }
        // The grid handle: with Alt held, or while the grid form is open.
        let alt = self.tile.alt_held;
        if doc.get("tileset").is_some_and(Value::is_object) && (self.tile.grid_drag.is_some() || self.tile_handle_on(alt)) {
            let ps = f_or(&layer, "pixelSize", 1.0);
            let (tw, th) = tile_size(doc);
            let at = self.tile.grid_drag.map(|g| (g.gx * ps, g.gy * ps)).unwrap_or_else(|| self.tile_handle_at(store, &layer));
            let hot = self.tile.grid_drag.is_some() || self.hover.is_some_and(|h| (h.0 - at.0).hypot(h.1 - at.1) * zoom <= 9.0);
            if self.tile.grid_drag.is_some() {
                // While dragging, the grid lines show where the tiles will fall.
                let (w, h) = (f_or(doc, "width", 0.0), f_or(doc, "height", 0.0));
                let (sw, sh) = (tw * ps, th * ps);
                let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 184, 255, 204));
                let mut x = at.0 - (at.0 / sw).ceil() * sw;
                while x <= w {
                    painter.line_segment([to_win((x, 0.0)), to_win((x, h))], stroke);
                    x += sw;
                }
                let mut y = at.1 - (at.1 / sh).ceil() * sh;
                while y <= h {
                    painter.line_segment([to_win((0.0, y)), to_win((w, y))], stroke);
                    y += sh;
                }
            }
            let c = to_win(at);
            painter.circle_filled(c, if hot { 7.0 } else { 5.0 }, if hot { GHOST } else { Color32::from_white_alpha(235) });
            painter.circle_stroke(c, if hot { 7.0 } else { 5.0 }, Stroke::new(2.0, Color32::from_rgb(0x1d, 0x1b, 0x26)));
        }
    }

    /// The brush tile, see-through, over the slot under the pointer (or over a rectangle of slots).
    #[allow(clippy::too_many_arguments)]
    fn tile_ghost(&mut self, painter: &egui::Painter, to_win: ToWin, store: &Store, layer: &Value, from: (i64, i64), to: (i64, i64), erase: bool, ui: &fl_doc::tiles::ui::TileUi) {
        let doc = store.doc();
        let (x0, y0, x1, y1) = (from.0.min(to.0), from.1.min(to.1), from.0.max(to.0), from.1.max(to.1));
        let r0 = slot_rect(doc, layer, x0, y0);
        if !erase {
            if let Some(tile) = find_tile(doc, ui.brush) {
                if let Some(tex) = self.tile.thumbs.texture(painter.ctx(), doc, &store.blobs, tile, store.ui().frame) {
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            let a = to_win((r0.0 + (x - x0) as f64 * r0.2, r0.1 + (y - y0) as f64 * r0.3));
                            let b = to_win((r0.0 + (x - x0 + 1) as f64 * r0.2, r0.1 + (y - y0 + 1) as f64 * r0.3));
                            paint_turned(painter, tex, Rect::from_two_pos(a, b), ui.flags, Color32::from_white_alpha(153));
                        }
                    }
                }
            }
        }
        let a = to_win((r0.0, r0.1));
        let b = to_win((r0.0 + (x1 - x0 + 1) as f64 * r0.2, r0.1 + (y1 - y0 + 1) as f64 * r0.3));
        painter.rect_stroke(Rect::from_two_pos(a, b), 0.0, Stroke::new(2.0, if erase { GHOST_ERASE } else { GHOST }), egui::StrokeKind::Middle);
    }

    /// The shapes of every tile on a map that can be seen, over the map.
    fn tile_collision_marks(&self, painter: &egui::Painter, to_win: ToWin, store: &Store, layer: &Value) {
        let doc = store.doc();
        let Some((cols, rows, cells)) = self.tile_map_cells(store, layer) else { return };
        let ts = doc.get("tileset");
        let Some(ts) = ts else { return };
        let solid: std::collections::HashMap<u32, (Vec<Shape>, bool)> = list(ts, "tiles")
            .iter()
            .filter_map(|t| {
                let c = t.get("collision")?;
                let sh = shapes_of(Some(c));
                (!sh.is_empty()).then(|| (f_or(t, "key", 0.0) as u32, (sh, c.get("oneWay") == Some(&Value::Bool(true)))))
            })
            .collect();
        if solid.is_empty() {
            return;
        }
        let k = f_or(layer, "pixelSize", 1.0);
        let o = fl_doc::doc::tile_origin(doc, k);
        let (tw, th) = tile_size(doc);
        let (sw, sh_) = (tw * k, th * k);
        let clip = painter.clip_rect().expand(sw as f32 * 4.0);
        for y in 0..rows {
            for x in 0..cols {
                let v = cells[(y * cols + x) as usize];
                if v == 0 {
                    continue;
                }
                let Some((shapes, one_way)) = solid.get(&fl_doc::tiles::cells::cell_key(v)) else { continue };
                let c = to_win((o.0 + x as f64 * sw + sw / 2.0, o.1 + y as f64 * sh_ + sh_ / 2.0));
                if !clip.contains(c) {
                    continue;
                }
                let pts = slot_points(shapes, fl_doc::tiles::cells::cell_flags(v), tw, th, o.0 + x as f64 * sw, o.1 + y as f64 * sh_, k);
                outline(painter, to_win, &pts, *one_way, 1.25);
            }
        }
    }

    /// The Collision tool: the tile's edge, its shapes (the picked one thicker), the shape being built, and the corner handles.
    fn coll_marks(&mut self, painter: &egui::Painter, to_win: ToWin, zoom: f64, store: &Store) {
        let key = self.tile.tiles.borrow().editing_key(store);
        if key == 0 {
            return;
        }
        let (tw, th) = self.tile.tiles.borrow().with_root(store, tile_size);
        // The tile's edge, so it is clear where the shape can go.
        let edge = [to_win((0.0, 0.0)), to_win((tw, 0.0)), to_win((tw, th)), to_win((0.0, th))];
        poly(painter, &edge, false, Stroke::new(1.0, Color32::from_white_alpha(140)), true);
        let props = self.tile.tiles.borrow().tile_props(store, key);
        let one_way = props.get("collision").and_then(|c| c.get("oneWay")) == Some(&Value::Bool(true));
        let mut shapes = shapes_of(props.get("collision"));
        // A drag in progress is applied.
        match &self.tile.shape.drag {
            Some(super::shape::Drag::Corner { index, corner, at }) => {
                if let Some(sh) = shapes.get_mut(*index) {
                    *sh = match sh.clone() {
                        Shape::Polygon(p) => Shape::Polygon(p.iter().enumerate().map(|(i, q)| if i == *corner { *at } else { *q }).collect()),
                        b @ Shape::Box { .. } => {
                            let opp = shape_points(&b)[(corner + 2) % 4];
                            box_from_corners(opp.0, opp.1, at.0, at.1, tw, th)
                        }
                    };
                }
            }
            Some(super::shape::Drag::Move { index, shape, .. }) => {
                if let Some(sh) = shapes.get_mut(*index) {
                    *sh = shape.clone();
                }
            }
            _ => {}
        }
        let selected = self.tile.shape.selected;
        for (i, sh) in shapes.iter().enumerate() {
            outline(painter, to_win, &[shape_points(sh)], one_way, if selected == Some(i) { 2.5 } else { 1.5 });
        }
        // The box being dragged out.
        if let Some(super::shape::Drag::Box { from, to }) = &self.tile.shape.drag {
            outline(painter, to_win, &[shape_points(&box_from_corners(from.0, from.1, to.0, to.1, tw, th))], false, 2.0);
        }
        // The many-sided shape being built, with a line to where the next corner would go.
        let draft = self.tile.shape.draft.clone();
        if !draft.is_empty() {
            let mut pts: Vec<Pos2> = draft.iter().map(|p| to_win(*p)).collect();
            if let Some(h) = self.hover {
                let p = (fl_doc::tiles::cells::js_round(h.0).clamp(0.0, tw), fl_doc::tiles::cells::js_round(h.1).clamp(0.0, th));
                pts.push(to_win(p));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(2.0, SHAPE_LINE)));
        }
        // Corner handles.
        let r = 4.0f32;
        let mut sets: Vec<Vec<(f64, f64)>> = Vec::new();
        if !draft.is_empty() {
            sets.push(draft);
        }
        sets.extend(shapes.iter().map(shape_points));
        for pts in sets {
            for p in pts {
                let c = to_win(p);
                let rr = Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r));
                painter.rect_filled(rr, 0.0, Color32::WHITE);
                painter.rect_stroke(rr, 0.0, Stroke::new(1.5, SHAPE_LINE), egui::StrokeKind::Middle);
            }
        }
        let _ = (zoom, pos2(0.0, 0.0));
    }
}
