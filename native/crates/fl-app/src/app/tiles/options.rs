//! The options of the tile tools (`src/tiles/TileToolOptions.tsx`, `ShapeToolOptions.tsx`): which tile you're painting with and how it's turned,
//! whether edges pick themselves, and what the Collision tool draws next.

use super::thumbs::{paint_turned, Thumbs};
use super::TileHub;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::tile::AUTO_EDGES;
use crate::app::shell::tip::TipExt;
use egui::{vec2, Color32, CornerRadius, Sense, Ui};
use fl_doc::jv::{f, list, s};
use fl_doc::tiles::cover::{self, Cover};
use fl_doc::tiles::model::{find_tile, tiles_of};
use fl_doc::tiles::terrain::has_terrain_tiles;
use fl_doc::tiles::ui::ShapeMode;

pub fn handles(tool: &str) -> bool {
    matches!(tool, "tile-brush" | "tile-rect" | "tile-fill" | "tile-eraser" | "tile-picker" | "tile-shape" | "tile-select")
}

pub struct TileOptions {
    pub hub: TileHub,
    thumbs: Thumbs,
}

impl TileOptions {
    pub fn new(hub: TileHub) -> TileOptions {
        TileOptions { hub, thumbs: Thumbs::default() }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, tool: &str) {
        if tool == "tile-shape" {
            return self.shape(ui, cx, sk);
        }
        if tool == "tile-select" {
            return self.select(ui, cx, sk);
        }
        let tiles_rc = self.hub.tiles.clone();
        let mut run: Vec<&'static str> = Vec::new();
        {
            let store = cx.store.borrow();
            let t = tiles_rc.borrow();
            let doc = store.doc();
            let list_ = tiles_of(doc);
            if list_.is_empty() {
                controls::tip(ui, sk, "No tiles yet. Make one in the Tileset panel.");
                ui.add_space(6.0);
                if controls::button(ui, sk, "tile-opt-new", "New tile", false, true).clicked() {
                    run.push("tiles.new");
                }
            } else {
                let tile = find_tile(doc, t.ui.brush).or_else(|| list_.first());
                controls::head(ui, sk, "Painting with", tile.and_then(|x| s(x, "name")));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    controls::paint_checker(ui.painter(), r, CornerRadius::same(3), sk.pal);
                    if let Some(tile) = tile {
                        let flags = if f(tile, "key") as u32 == t.ui.brush { t.ui.flags } else { 0 };
                        if let Some(tex) = self.thumbs.texture(ui.ctx(), doc, &store.blobs, tile, 0.0) {
                            paint_turned(ui.painter(), tex, r, flags, Color32::WHITE);
                        }
                    }
                    ui.vertical(|ui| {
                        let ts = doc.get("tileset");
                        let square = ts.is_some_and(|x| f(x, "tileWidth") == f(x, "tileHeight"));
                        if controls::button(ui, sk, "tile-opt-fx", "Flip left-right", false, true).tip("Mirror left to right (Shift+H)").clicked() {
                            run.push("tiles.flipX");
                        }
                        if controls::button(ui, sk, "tile-opt-fy", "Flip up-down", false, true).tip("Mirror top to bottom (Shift+V)").clicked() {
                            run.push("tiles.flipY");
                        }
                        if controls::button(ui, sk, "tile-opt-turn", "Turn", false, square).tip(if square { "A quarter turn clockwise (Shift+R)" } else { "Only square tiles can turn." }).clicked() && square {
                            run.push("tiles.rotate");
                        }
                    });
                });
                if has_terrain_tiles(doc.get("tileset")) {
                    ui.add_space(controls::FIELD_GAP);
                    let auto = cx.shell.prefs_win.choices.current_choice(AUTO_EDGES).as_deref() == Some("on");
                    controls::head(ui, sk, "Edges", Some(if auto { "picked for you" } else { "as you paint them" }));
                    if controls::toggle(ui, sk, "tile-opt-auto", if auto { "Auto edges: on" } else { "Auto edges: off" }, auto, true) {
                        run.push("tiles.autoEdges");
                    }
                }
            }
        }
        ui.add_space(controls::FIELD_GAP);
        controls::tip(
            ui,
            sk,
            match tool {
                "tile-rect" => "Drag to fill a rectangle with the tile. Alt+drag clears one.",
                "tile-fill" => "Click to fill a joined-up area of the same tile (or of empty slots).",
                "tile-eraser" => "Drag to clear tiles from the map.",
                "tile-picker" => "Click a tile on the map to paint with it, turned the same way.",
                _ => "Click or drag to place the tile. Shift+click draws a straight line. Alt+click picks up a tile from the map.",
            },
        );
        for id in run {
            cx.shell.request(id);
        }
    }

    /// The Select tool: what to do with the picked cells, and how picking works.
    fn select(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        let mut run: Vec<&'static str> = Vec::new();
        controls::head(ui, sk, "With the picked tiles", None);
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, sk, "tile-sel-move", "Move to layer...", false, true).tip("Take them off this layer and put them on another tile layer").clicked() {
                run.push("tiles.moveToLayer");
            }
            if controls::button(ui, sk, "tile-sel-copy", "Copy to layer...", false, true).tip("Put a copy on another tile layer").clicked() {
                run.push("tiles.copyToLayer");
            }
            if controls::button(ui, sk, "tile-sel-clear", "Clear", false, true).tip("Empty the picked cells (Delete)").clicked() {
                run.push("edit.delete");
            }
        });
        ui.add_space(controls::FIELD_GAP);
        let (mine, here) = {
            let remembered = cx.shell.prefs_win.choices.remembered_choice(cover::CHOICE);
            let mine = cover::pick(None, remembered.as_deref());
            (mine, cover::drawing_cover(&cx.store.borrow().root_doc()))
        };
        let words = ["Use my preference", "Replace them", "Keep what's there", "Ask me each time"];
        let on = match here {
            None => 0,
            Some(Cover::Replace) => 1,
            Some(Cover::Keep) => 2,
            Some(Cover::Ask) => 3,
        };
        if let Some(i) = controls::choice_rows(ui, sk, "tile-sel-cover", "When tiles are in the way", &words, on, true, 2) {
            run.push(["tiles.coverMine", "tiles.coverReplace", "tiles.coverKeep", "tiles.coverAsk"][i]);
        }
        controls::tip(
            ui,
            sk,
            &match here {
                None => format!("This drawing follows your preference, which is: {}. Change that in Preferences, Behaviour.", mine.label().to_lowercase()),
                Some(_) => "This drawing has its own answer, saved with the file.".to_string(),
            },
        );
        ui.add_space(controls::FIELD_GAP);
        controls::tip(ui, sk, "Drag a box to pick cells. Shift adds another box, Alt or Ctrl takes cells away. Drag the picked cells to move them, Alt+drag to copy them, or use the arrow keys. Cut, Copy and Paste work too.");
        for id in run {
            cx.shell.request(id);
        }
    }

    fn shape(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        let tiles_rc = self.hub.tiles.clone();
        let (key, mode, one_way, count) = {
            let store = cx.store.borrow();
            let t = tiles_rc.borrow();
            let key = t.editing_key(&store);
            let props = if key != 0 { t.tile_props(&store, key) } else { Default::default() };
            let c = props.get("collision");
            (key, t.ui.shape_mode, c.and_then(|c| c.get("oneWay")) == Some(&serde_json::Value::Bool(true)), c.map(|c| list(c, "shapes").len()).unwrap_or(0))
        };
        controls::head(ui, sk, "Draw a", Some(if mode == ShapeMode::Box { "box" } else { "shape" }));
        let mut run: Vec<&'static str> = Vec::new();
        let mut set: Option<ShapeMode> = None;
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, sk, "shape-box", "Box", false, true).clicked() {
                set = Some(ShapeMode::Box);
            }
            if controls::button(ui, sk, "shape-poly", "Shape", false, true).clicked() {
                set = Some(ShapeMode::Polygon);
            }
            if controls::button(ui, sk, "shape-whole", "Whole tile", false, true).tip("One box over the whole tile").clicked() {
                run.push("tiles.solid");
            }
            if controls::button(ui, sk, "shape-clear", "Clear", false, count > 0).clicked() && count > 0 {
                run.push("tiles.clearShapes");
            }
        });
        ui.add_space(controls::FIELD_GAP);
        controls::head(ui, sk, "One-way platform", Some(if one_way { "on" } else { "off" }));
        if controls::toggle(ui, sk, "shape-oneway", if one_way { "One-way: on" } else { "One-way: off" }, one_way, count > 0) {
            run.push("tiles.oneWay");
        }
        ui.add_space(controls::FIELD_GAP);
        controls::tip(
            ui,
            sk,
            if key == 0 {
                "Double-click a tile in the Tileset panel to open it, then draw its shape here."
            } else if mode == ShapeMode::Box {
                "Drag to draw a box. Drag a corner to resize it, or drag inside the picked box to move it. Delete removes it."
            } else {
                "Click to place corners. Click the first corner again, or press Enter, to close the shape. Backspace takes back a corner."
            },
        );
        if let Some(m) = set {
            tiles_rc.borrow_mut().ui.shape_mode = m;
        }
        for id in run {
            cx.shell.request(id);
        }
        let _ = Color32::WHITE;
    }
}
