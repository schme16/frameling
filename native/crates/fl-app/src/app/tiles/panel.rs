//! The Tileset panel (`src/tiles/TilesetPanel.tsx`, `TileProps.tsx`, `tiles.css`): every tile in the document. Click one to paint with it, double-click
//! to draw it on the canvas, drag to reorder, double-click its name to rename it. Under the tiles go what the picked tile blocks, its custom values and
//! its terrain, with the edges that touch it. Every change goes through `fl_doc::tiles::ops`, so it is one undo step with its plain-words label.

use super::thumbs::Thumbs;
use super::TileHub;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout_fit, themed_scroll, with_alpha};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::jv::{f, f_or, list, s};
use fl_doc::tiles::data::{data_default, DATA_TYPES};
use fl_doc::tiles::model::{find_tile, tiles_of};
use fl_doc::tiles::terrain::{mode_of, mode_uses, Mode, MODES, PEERING, TERRAIN_COLOURS};
use serde_json::{json, Value};
use std::collections::HashMap;

const PAD: f32 = 12.0;
const THUMB: f32 = 48.0;
const CELL_W: f32 = 62.0;
const CELL_H: f32 = 78.0;

/// What a click or a typed word asked for, done once the panel has finished reading the document.
enum Act {
    Pick(u32),
    Edit(u32),
    Rename(u32, String),
    Move(u32, i64),
    Run(&'static str),
    Settings(f64, f64, f64, f64),
    CloseSizeForm,
    OneWay(u32, bool),
    SetValue(u32, String, Value),
    RenameValue(String, String),
    RetypeValue(String, String),
    RemoveValue(String),
    AddValue(String, String),
    CloseValueForm,
    Recolour(u32, String),
    RenameTerrain(u32, String),
    DeleteTerrain(u32),
    MakeEdges(u32),
    PickTerrain(u32),
    Mode(Mode),
    TerrainOf(u32, Option<u32>),
    Edge(u32, &'static str, Option<u32>),
}

pub struct TilesetPanel {
    hub: TileHub,
    thumbs: Thumbs,
    renaming: u32,
    rename_text: String,
    drag: Option<(u32, usize)>,
    size_text: Option<[String; 4]>,
    value_editing: Option<String>,
    value_text: HashMap<String, String>,
    new_value: String,
    new_value_type: usize,
    terrain_names: HashMap<u32, String>,
    height: f32,
}

impl TilesetPanel {
    pub fn new(hub: TileHub) -> TilesetPanel {
        TilesetPanel { hub, thumbs: Thumbs::default(), renaming: 0, rename_text: String::new(), drag: None, size_text: None, value_editing: None, value_text: HashMap::new(), new_value: String::new(), new_value_type: 1, terrain_names: HashMap::new(), height: 260.0 }
    }

    fn thumb(&mut self, ui: &Ui, doc: &Value, blobs: &fl_format::load::Blobs, tile: &Value, frame: f64) -> Option<(egui::TextureId, ())> {
        self.thumbs.texture(ui.ctx(), doc, blobs, tile, frame).map(|t| (t, ()))
    }
}

fn hex_colour(hex: &str) -> Color32 {
    let p = |i: usize| hex.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(128);
    Color32::from_rgb(p(1), p(3), p(5))
}

fn cr(pal: &crate::app::shell::theme::Palette, look: crate::app::shell::theme::Look) -> CornerRadius {
    let _ = pal;
    CornerRadius::same(look.metrics().radius_small.round() as u8)
}

fn heading(ui: &mut Ui, sk: Skin, title: &str, hint: &str) {
    ui.add_space(6.0);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    let p = ui.painter();
    let g = layout_fit(p, title, font(sk.look, 700, sk.look.metrics().fs), sk.pal.text, w * 0.6, false);
    let h = layout_fit(p, hint, font(sk.look, 400, sk.look.metrics().fs_small), sk.pal.muted, w * 0.4, false);
    p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    p.galley(pos2(r.right() - h.size().x, r.center().y - h.size().y / 2.0), h, Color32::PLACEHOLDER);
    p.line_segment([pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())], Stroke::new(1.0, sk.pal.line_soft));
    ui.add_space(6.0);
}

const BIT_WORDS: [(&str, &str); 8] = [
    ("top-left", "top left corner"),
    ("top", "top side"),
    ("top-right", "top right corner"),
    ("left", "left side"),
    ("right", "right side"),
    ("bottom-left", "bottom left corner"),
    ("bottom", "bottom side"),
    ("bottom-right", "bottom right corner"),
];

fn bit_word(bit: &str) -> &'static str {
    BIT_WORDS.iter().find(|b| b.0 == bit).map(|b| b.1).unwrap_or("")
}

/// A small button with a tooltip, on or off (greyed).
fn small_button(ui: &mut Ui, sk: Skin, id: &str, text: &str, tip: &str, enabled: bool) -> bool {
    let r = controls::button(ui, sk, id, text, false, enabled);
    // A button that runs a command is the place a quest points at for it.
    let command = match id {
        "tz-new" => Some("tiles.new"),
        "tz-done" => Some("tiles.done"),
        "tz-dup" => Some("tiles.duplicate"),
        "tz-draw" => Some("tiles.edit"),
        "tz-del" => Some("tiles.delete"),
        _ => None,
    };
    match (command, tip.is_empty()) {
        (Some(c), false) => void(r.clone().tip_cmd(c, tip)),
        (None, false) => void(r.clone().tip(tip)),
        _ => {}
    }
    enabled && r.clicked()
}

impl Panel for TilesetPanel {
    fn id(&self) -> &str {
        "tileset"
    }
    fn title(&self) -> &str {
        "Tileset"
    }
    fn icon(&self) -> &str {
        "tiles"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let look = cx.look;
        let sk = Skin::new(&pal, look);
        let tiles_rc = self.hub.tiles.clone();
        let mut acts: Vec<Act> = Vec::new();
        {
            let store = cx.store.borrow();
            let t = tiles_rc.borrow();
            // While a tile is open the panel shows the whole document with that tile as it is right now.
            let root: std::rc::Rc<Value> = t.with_root(&store, |r| std::rc::Rc::new(if store.nested_tag().is_some() { r.clone() } else { Value::Null }));
            let doc: &Value = if store.nested_tag().is_some() { &root } else { store.doc() };
            let frame = store.ui().frame;
            let editing = t.editing_key(&store);
            let ts = doc.get("tileset").filter(|x| x.is_object());
            let tiles = tiles_of(doc);
            let chosen = if find_tile(doc, t.ui.brush).is_some() { t.ui.brush } else { 0 };
            let (before, mut used) = (self.height, 0.0);
            let blobs = &store.blobs;
            let has_map = list(doc, "layers").iter().any(|l| s(l, "kind") == Some("tilemap"));
            let ui_state = t.ui.clone();
            drop(t);
            themed_scroll(ui, &pal, "tileset-scroll", |ui| {
                let top = ui.cursor().top();
                egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                    if editing != 0 {
                        let name = find_tile(doc, editing).and_then(|x| s(x, "name")).unwrap_or("").to_string();
                        ui.horizontal(|ui| {
                            controls::tip(ui, sk, &format!("Drawing {name}"));
                            if small_button(ui, sk, "tz-done", "Done", "Put the tile back in your document (Ctrl+Enter)", true) {
                                acts.push(Act::Run("tiles.done"));
                            }
                        });
                        ui.add_space(4.0);
                    }
                    // The bar: new, copy, draw, delete, then tile mode and the size.
                    ui.horizontal_wrapped(|ui| {
                        if small_button(ui, sk, "tz-new", "New tile", "Add an empty tile to the tileset", true) {
                            acts.push(Act::Run("tiles.new"));
                        }
                        if small_button(ui, sk, "tz-dup", "Copy", "Duplicate the picked tile", chosen != 0) {
                            acts.push(Act::Run("tiles.duplicate"));
                        }
                        if small_button(ui, sk, "tz-draw", "Draw", "Draw this tile on the canvas", chosen != 0) {
                            acts.push(Act::Run("tiles.edit"));
                        }
                        if small_button(ui, sk, "tz-del", "Delete", "Delete the picked tile", chosen != 0) {
                            acts.push(Act::Run("tiles.delete"));
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let label = if ui_state.tile_mode { "Tile mode: on" } else { "Tile mode: off" };
                        if small_button(ui, sk, "tz-mode", label, "Show the drawing repeated around itself, and wrap drawing across the edges (Shift+T)", true) {
                            acts.push(Act::Run("tiles.tileMode"));
                        }
                        let (w, h) = ts.map_or((16.0, 16.0), |x| (f_or(x, "tileWidth", 16.0), f_or(x, "tileHeight", 16.0)));
                        if small_button(ui, sk, "tz-size", &format!("{w} \u{d7} {h}"), "Change the tile size, and where the tile grid starts", true) {
                            acts.push(Act::Run("tiles.gridStart"));
                        }
                    });
                    if ui_state.size_form {
                        let init = || {
                            let g = |k: &str| ts.map_or(0.0, |x| f_or(x, k, 0.0));
                            let (w, h) = ts.map_or((16.0, 16.0), |x| (f_or(x, "tileWidth", 16.0), f_or(x, "tileHeight", 16.0)));
                            [format!("{w}"), format!("{h}"), format!("{}", g("gridX")), format!("{}", g("gridY"))]
                        };
                        let texts = self.size_text.get_or_insert_with(init);
                        ui.add_space(6.0);
                        let labels = ["Width", "Height", "Grid starts at x", "y"];
                        let mut set = false;
                        for (i, l) in labels.iter().enumerate() {
                            ui.horizontal(|ui| {
                                controls::tip(ui, sk, l);
                                let r = controls::text_box(ui, sk, Id::unique(("tile-size", i)), &mut texts[i], 70.0, false, false, true);
                                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    set = true;
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            if small_button(ui, sk, "tz-set", "Set", "", true) || set {
                                let n = |s: &str| s.trim().parse::<f64>().unwrap_or(f64::NAN);
                                acts.push(Act::Settings(n(&texts[0]), n(&texts[1]), n(&texts[2]), n(&texts[3])));
                                acts.push(Act::CloseSizeForm);
                            }
                            if small_button(ui, sk, "tz-cancel", "Cancel", "", true) {
                                acts.push(Act::CloseSizeForm);
                            }
                        });
                        controls::tip(ui, sk, "Tiles that already exist are cropped or padded from their top-left corner.");
                    } else {
                        self.size_text = None;
                    }
                    ui.add_space(8.0);

                    if tiles.is_empty() {
                        controls::tip(ui, sk, "Tiles are small pictures you paint levels with: grass, walls, water. Make one, draw it, then paint it onto a tilemap layer.");
                        ui.add_space(6.0);
                        if controls::button(ui, sk, "tz-first", "Make my first tile", false, true).clicked() {
                            acts.push(Act::Run("tiles.newAndDraw"));
                        }
                    } else {
                        self.grid(ui, sk, doc, blobs, tiles, frame, chosen, editing, &mut acts);
                    }
                    if !tiles.is_empty() && !has_map {
                        ui.add_space(8.0);
                        controls::tip(ui, sk, "To paint a level with these tiles, add a tilemap layer.");
                        ui.add_space(4.0);
                        if controls::button(ui, sk, "tz-layer", "Add a tilemap layer", false, true).clicked() {
                            acts.push(Act::Run("tiles.addLayer"));
                        }
                    }
                    if !tiles.is_empty() {
                        ui.add_space(8.0);
                        let tile = find_tile(doc, if editing != 0 { editing } else { chosen });
                        self.props(ui, sk, doc, blobs, ts, tile, &ui_state, &mut acts);
                        ui.add_space(6.0);
                        controls::tip(ui, sk, "Click a tile to paint with it. Double-click to draw it. Drag to reorder. Double-click a name to rename it.");
                    }
                });
                used = ui.min_rect().bottom() - top;
            });
            if used > 0.0 && (used - before).abs() > 0.5 {
                self.height = used;
                ui.ctx().request_repaint();
            }
        }
        self.apply(acts, cx);
    }
}

impl TilesetPanel {
    #[allow(clippy::too_many_arguments)]
    fn grid(&mut self, ui: &mut Ui, sk: Skin, doc: &Value, blobs: &fl_format::load::Blobs, tiles: &[Value], frame: f64, chosen: u32, editing: u32, acts: &mut Vec<Act>) {
        let w = ui.available_width();
        let cols = ((w / CELL_W).floor() as usize).max(1);
        let rows = tiles.len().div_ceil(cols);
        let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * CELL_H), Sense::hover());
        let rad = cr(sk.pal, sk.look);
        let mut over: Option<usize> = None;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        for (i, tile) in tiles.iter().enumerate() {
            let key = f(tile, "key") as u32;
            let r = Rect::from_min_size(pos2(area.left() + (i % cols) as f32 * CELL_W, area.top() + (i / cols) as f32 * CELL_H), vec2(CELL_W - 4.0, CELL_H - 4.0));
            let resp = ui.interact(r, Id::unique(("tile-cell", key)), Sense::click_and_drag());
            crate::app::shell::pointer::hand(&resp);
            let name = s(tile, "name").unwrap_or("").to_string();
            let frames = list(tile, "frames").len();
            let mut hover_tip = format!("{name}{}", if frames > 1 { format!(" ({frames} frames)") } else { String::new() });
            if tile.get("collision").is_some() {
                hover_tip.push_str(", blocks things");
            }
            if tile.get("terrain").is_some() {
                hover_tip.push_str(", part of a terrain");
            }
            hover_tip.push_str(". Click to paint with it, double-click to draw it.");
            resp.clone().tip(hover_tip);
            if resp.clicked() {
                acts.push(Act::Pick(key));
            }
            if resp.double_clicked() && !pointer.is_some_and(|p| p.y > r.top() + THUMB + 8.0) {
                acts.push(Act::Edit(key));
            }
            if resp.drag_started() {
                self.drag = Some((key, i));
            }
            if pointer.is_some_and(|p| r.contains(p)) {
                over = Some(i);
            }
            let p = ui.painter();
            let is_chosen = key == chosen;
            let fill = if is_chosen { with_alpha(sk.pal.chosen_bg, 0.18) } else if resp.hovered() { sk.pal.hover_bg } else { sk.pal.raised };
            p.rect_filled(r, rad, fill);
            p.rect_stroke(r, rad, Stroke::new(if is_chosen || key == editing { 2.0 } else { 1.0 }, if is_chosen { sk.pal.chosen_bg } else if key == editing { sk.pal.focus } else { sk.pal.line }), StrokeKind::Inside);
            let pic = Rect::from_min_size(pos2(r.center().x - THUMB / 2.0, r.top() + 4.0), vec2(THUMB, THUMB));
            controls::paint_checker(p, pic, CornerRadius::same(2), sk.pal);
            if let Some((tex, _)) = self.thumb(ui, doc, blobs, tile, frame) {
                ui.painter().image(tex, pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let p = ui.painter();
            // The marks: it blocks things, it is part of a terrain.
            let mut mx = pic.left() + 3.0;
            if tile.get("collision").is_some() {
                p.circle_filled(pos2(mx + 3.0, pic.bottom() - 6.0), 3.5, Color32::from_rgb(0xff, 0x4d, 0x7a));
                mx += 9.0;
            }
            if let Some(t) = tile.get("terrain") {
                let colour = doc.get("tileset").and_then(|ts| list(ts, "terrains").iter().find(|x| f(x, "id") == f(t, "id"))).and_then(|x| s(x, "color")).map(hex_colour).unwrap_or(sk.pal.muted);
                p.circle_filled(pos2(mx + 3.0, pic.bottom() - 6.0), 3.5, colour);
            }
            if frames > 1 {
                let g = p.layout_no_wrap(format!("{frames}"), font(sk.look, 700, sk.look.metrics().fs_small), sk.pal.chosen_fg);
                let b = Rect::from_min_size(pos2(pic.right() - g.size().x - 8.0, pic.top() + 2.0), vec2(g.size().x + 6.0, g.size().y + 2.0));
                p.rect_filled(b, CornerRadius::same(6), sk.pal.chosen_bg);
                p.galley(pos2(b.left() + 3.0, b.top() + 1.0), g, Color32::PLACEHOLDER);
            }
            // The name, or the box it is being changed in.
            let name_r = Rect::from_min_max(pos2(r.left() + 2.0, pic.bottom() + 4.0), pos2(r.right() - 2.0, r.bottom() - 2.0));
            if self.renaming == key {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(name_r));
                let id = Id::unique(("tile-rename", key));
                let te = egui::TextEdit::singleline(&mut self.rename_text).id(id).font(font(sk.look, 400, sk.look.metrics().fs_small)).desired_width(name_r.width());
                let rr = child.add(te);
                rr.request_focus();
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                if esc {
                    self.renaming = 0;
                } else if enter || rr.lost_focus() {
                    acts.push(Act::Rename(key, self.rename_text.clone()));
                    self.renaming = 0;
                }
            } else {
                let p = ui.painter();
                let g = layout_fit(p, &name, font(sk.look, 400, sk.look.metrics().fs_small), sk.pal.text, name_r.width(), false);
                p.galley(pos2(name_r.center().x - g.size().x / 2.0, name_r.top()), g, Color32::PLACEHOLDER);
                let nr = ui.interact(name_r, Id::unique(("tile-name", key)), Sense::click());
                if nr.double_clicked() {
                    self.renaming = key;
                    self.rename_text = name.clone();
                }
            }
        }
        // A tile let go of over another one goes there.
        if let Some((key, _)) = self.drag {
            if let Some(o) = over {
                self.drag = Some((key, o));
                let r = Rect::from_min_size(pos2(area.left() + (o % cols) as f32 * CELL_W, area.top() + (o / cols) as f32 * CELL_H), vec2(CELL_W - 4.0, CELL_H - 4.0));
                ui.painter().rect_stroke(r, rad, Stroke::new(2.0, sk.pal.accent), StrokeKind::Outside);
            }
            if !ui.input(|i| i.pointer.any_down()) {
                if let Some((k, at)) = self.drag.take() {
                    if tiles.get(at).is_some_and(|t| f(t, "key") as u32 != k) {
                        acts.push(Act::Move(k, at as i64));
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn props(&mut self, ui: &mut Ui, sk: Skin, doc: &Value, blobs: &fl_format::load::Blobs, ts: Option<&Value>, tile: Option<&Value>, ui_state: &fl_doc::tiles::ui::TileUi, acts: &mut Vec<Act>) {
        let Some(ts) = ts else { return };
        let Some(tile) = tile else {
            controls::tip(ui, sk, "Pick a tile to say what it blocks and give it custom values.");
            self.terrain(ui, sk, doc, blobs, ts, None, ui_state, acts);
            return;
        };
        let key = f(tile, "key") as u32;
        ui.add_space(2.0);
        controls::tip(ui, sk, &format!("The tile: {}", s(tile, "name").unwrap_or("")));
        // ---- collision
        let n = tile.get("collision").map(|c| list(c, "shapes").len()).unwrap_or(0);
        heading(ui, sk, "Collision", &if n == 0 { "blocks nothing".into() } else if n == 1 { "1 shape".into() } else { format!("{n} shapes") });
        ui.horizontal_wrapped(|ui| {
            if small_button(ui, sk, "tz-solid", "Whole tile", "One box over the whole tile", true) {
                acts.push(Act::Run("tiles.solid"));
            }
            if small_button(ui, sk, "tz-box", "Box", "Open the tile and drag out a box", true) {
                acts.push(Act::Run("tiles.drawBox"));
            }
            if small_button(ui, sk, "tz-shape", "Shape", "Open the tile and click out the corners of a shape", true) {
                acts.push(Act::Run("tiles.drawShape"));
            }
            if small_button(ui, sk, "tz-clear", "Clear", "Take away what the tile blocks", n > 0) {
                acts.push(Act::Run("tiles.clearShapes"));
            }
        });
        ui.add_space(4.0);
        let one_way = tile.get("collision").and_then(|c| c.get("oneWay")) == Some(&Value::Bool(true));
        if controls::toggle(ui, sk, "tz-oneway", "One-way platform (land on it, jump up through it)", one_way, n > 0) {
            acts.push(Act::OneWay(key, !one_way));
        }
        // ---- custom values
        let layers = list(ts, "dataLayers");
        heading(ui, sk, "Custom values", &if layers.is_empty() { "none yet".into() } else { format!("{}", layers.len()) });
        for l in layers {
            let name = s(l, "name").unwrap_or("").to_string();
            let ty = s(l, "type").unwrap_or("int").to_string();
            let own = tile.get("data").and_then(|d| d.get(&name)).cloned();
            let editing = self.value_editing.as_deref() == Some(name.as_str());
            ui.add_space(4.0);
            let r = controls::button(ui, sk, ("tz-vname", &name), &name, true, true);
            r.clone().tip("Rename this value, change what it holds, or remove it");
            if r.clicked() {
                self.value_editing = if editing { None } else { Some(name.clone()) };
            }
            let shown = own.clone().unwrap_or_else(|| data_default(&ty));
            if ty == "bool" {
                if controls::toggle(ui, sk, ("tz-vbool", &name), "On", shown == Value::Bool(true), true) {
                    acts.push(Act::SetValue(key, name.clone(), json!(shown != Value::Bool(true))));
                }
            } else {
                let init = own.as_ref().map(value_text).unwrap_or_default();
                let e = self.value_text.entry(format!("{key}:{name}:{init}")).or_insert_with(|| init.clone());
                let w = ui.available_width();
                let r = controls::text_box(ui, sk, Id::unique(("tz-vin", key, &name)), e, w, false, false, true);
                if r.lost_focus() && *e != init {
                    acts.push(Act::SetValue(key, name.clone(), json!(e.clone())));
                }
            }
            if editing {
                let mut nm = self.value_text.entry(format!("rename:{name}")).or_insert_with(|| name.clone()).clone();
                let w = ui.available_width();
                let r = controls::text_box(ui, sk, Id::unique(("tz-vrename", &name)), &mut nm, w, false, false, true);
                self.value_text.insert(format!("rename:{name}"), nm.clone());
                if r.lost_focus() && nm != name {
                    acts.push(Act::RenameValue(name.clone(), nm));
                }
                let labels: Vec<&str> = DATA_TYPES.iter().map(|d| d.1).collect();
                let cur = DATA_TYPES.iter().position(|d| d.0 == ty).unwrap_or(1);
                if let Some(i) = controls::choice_rows(ui, sk, ("tz-vtype", &name), "What it holds", &labels, cur, true, 2) {
                    acts.push(Act::RetypeValue(name.clone(), DATA_TYPES[i].0.into()));
                }
                if small_button(ui, sk, "tz-vdel", "Remove this value", "Remove this value from every tile", true) {
                    acts.push(Act::RemoveValue(name.clone()));
                }
            }
        }
        if ui_state.value_form || layers.is_empty() {
            ui.add_space(4.0);
            let w = ui.available_width();
            controls::text_box(ui, sk, Id::unique("tz-new-value"), &mut self.new_value, w, false, false, true);
            controls::tip(ui, sk, "A name, like damage, solid or sound.");
            let labels: Vec<&str> = DATA_TYPES.iter().map(|d| d.1).collect();
            if let Some(i) = controls::choice_rows(ui, sk, "tz-new-type", "What it holds", &labels, self.new_value_type, true, 2) {
                self.new_value_type = i;
            }
            ui.add_space(4.0);
            if small_button(ui, sk, "tz-vadd", "Add", "", true) {
                acts.push(Act::AddValue(if self.new_value.trim().is_empty() { "value".into() } else { self.new_value.clone() }, DATA_TYPES[self.new_value_type].0.into()));
                self.new_value.clear();
                acts.push(Act::CloseValueForm);
            }
            if layers.is_empty() {
                controls::tip(ui, sk, "Values travel with the tile into Godot: damage, solid, sound, anything you name.");
            }
        } else if small_button(ui, sk, "tz-vopen", "Add a value", "", true) {
            acts.push(Act::Run("tiles.addValue"));
        }
        self.terrain(ui, sk, doc, blobs, ts, Some(tile), ui_state, acts);
    }

    #[allow(clippy::too_many_arguments)]
    fn terrain(&mut self, ui: &mut Ui, sk: Skin, doc: &Value, blobs: &fl_format::load::Blobs, ts: &Value, tile: Option<&Value>, ui_state: &fl_doc::tiles::ui::TileUi, acts: &mut Vec<Act>) {
        let terrains = list(ts, "terrains");
        heading(ui, sk, "Terrain", &if terrains.is_empty() { "none yet".into() } else { format!("{}", terrains.len()) });
        if terrains.is_empty() {
            controls::tip(ui, sk, "A terrain is a kind of ground (grass, water, wall). Tiles of one terrain swap to the right edge or corner as you paint.");
        } else {
            let own_id = tile.and_then(|t| t.get("terrain")).map(|x| f(x, "id") as u32);
            let paint = if terrains.iter().any(|t| f(t, "id") as u32 == ui_state.terrain) { ui_state.terrain } else { own_id.or_else(|| terrains.first().map(|t| f(t, "id") as u32)).unwrap_or(0) };
            for t in terrains {
                let id = f(t, "id") as u32;
                let colour = s(t, "color").unwrap_or("#5fbf5f").to_string();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                    ui.painter().rect_filled(r, CornerRadius::same(5), hex_colour(&colour));
                    ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(if id == paint { 2.0 } else { 1.0 }, if id == paint { sk.pal.chosen_bg } else { sk.pal.line }), StrokeKind::Inside);
                    resp.clone().tip("Click to change the colour. It only marks the terrain in the editor; it never reaches your drawing.");
                    crate::app::shell::pointer::hand(&resp);
                    if resp.clicked() {
                        let at = TERRAIN_COLOURS.iter().position(|c| c.eq_ignore_ascii_case(&colour)).map_or(0, |i| i + 1) % TERRAIN_COLOURS.len();
                        acts.push(Act::Recolour(id, TERRAIN_COLOURS[at].into()));
                    }
                    let nm = self.terrain_names.entry(id).or_insert_with(|| s(t, "name").unwrap_or("").to_string());
                    let w = (ui.available_width() - 4.0).max(60.0);
                    let r = controls::text_box(ui, sk, Id::unique(("tz-tname", id)), nm, w, false, false, true);
                    if r.gained_focus() {
                        acts.push(Act::PickTerrain(id));
                    }
                    if r.lost_focus() {
                        if *nm != s(t, "name").unwrap_or("") {
                            acts.push(Act::RenameTerrain(id, nm.clone()));
                        }
                        self.terrain_names.remove(&id);
                    }
                });
                ui.horizontal(|ui| {
                    if small_button(ui, sk, &format!("tz-tedge{id}"), "Edge tiles", &format!("Make edge tiles for {}", s(t, "name").unwrap_or("")), true) {
                        acts.push(Act::MakeEdges(id));
                    }
                    if small_button(ui, sk, &format!("tz-tdel{id}"), "Delete", &format!("Delete {}", s(t, "name").unwrap_or("")), true) {
                        acts.push(Act::DeleteTerrain(id));
                    }
                });
            }
            ui.add_space(4.0);
            let cur = MODES.iter().position(|m| *m == mode_of(Some(ts))).unwrap_or(0);
            let labels: Vec<&str> = MODES.iter().map(|m| m.words().0).collect();
            if let Some(i) = controls::choice_rows(ui, sk, "tz-mode-choice", "Match on", &labels, cur, true, 1) {
                acts.push(Act::Mode(MODES[i]));
            }
            if let Some(tile) = tile {
                let key = f(tile, "key") as u32;
                let mut names: Vec<&str> = vec!["no terrain"];
                names.extend(terrains.iter().filter_map(|t| s(t, "name")));
                let cur = own_id.and_then(|o| terrains.iter().position(|t| f(t, "id") as u32 == o)).map_or(0, |i| i + 1);
                if let Some(i) = controls::choice_rows(ui, sk, "tz-tile-is", "This tile is", &names, cur, true, 2) {
                    acts.push(Act::TerrainOf(key, if i == 0 { None } else { Some(f(&terrains[i - 1], "id") as u32) }));
                }
                if own_id.is_some() {
                    ui.add_space(4.0);
                    self.edges(ui, sk, doc, blobs, ts, tile, paint, acts);
                    if small_button(ui, sk, "tz-guess", "Guess from the picture", "Fill in the edges by looking at where the tile is painted (for tiles drawn on a see-through background)", true) {
                        acts.push(Act::Run("tiles.guessEdges"));
                    }
                    let pname = terrains.iter().find(|t| f(t, "id") as u32 == paint).and_then(|t| s(t, "name")).unwrap_or("the terrain");
                    controls::tip(ui, sk, &format!("Click the squares around the tile that touch {pname}."));
                }
            } else {
                controls::tip(ui, sk, "Pick a tile above to say which terrain it is, and which edges touch it.");
            }
        }
        ui.add_space(4.0);
        if small_button(ui, sk, "tz-tadd", "Add a terrain", "", true) {
            acts.push(Act::Run("tiles.addTerrain"));
        }
    }

    /// The tile in the middle of its eight neighbours: click one to say it touches the terrain.
    #[allow(clippy::too_many_arguments)]
    fn edges(&mut self, ui: &mut Ui, sk: Skin, doc: &Value, blobs: &fl_format::load::Blobs, ts: &Value, tile: &Value, paint: u32, acts: &mut Vec<Act>) {
        let mode = mode_of(Some(ts));
        let key = f(tile, "key") as u32;
        let side = 30.0;
        let (area, _) = ui.allocate_exact_size(vec2(side * 3.0 + 8.0, side * 3.0 + 8.0), Sense::hover());
        let cells = [["top-left", "top", "top-right"], ["left", "", "right"], ["bottom-left", "bottom", "bottom-right"]];
        let colour_of = |id: u32| list(ts, "terrains").iter().find(|t| f(t, "id") as u32 == id).and_then(|t| s(t, "color")).map(hex_colour);
        let bits = tile.get("terrain").and_then(|t| t.get("bits"));
        for (row, line) in cells.iter().enumerate() {
            for (col, bit) in line.iter().enumerate() {
                let r = Rect::from_min_size(pos2(area.left() + col as f32 * (side + 4.0), area.top() + row as f32 * (side + 4.0)), vec2(side, side));
                if bit.is_empty() {
                    let own = tile.get("terrain").map(|t| f(t, "id") as u32).and_then(colour_of);
                    controls::paint_checker(ui.painter(), r, CornerRadius::same(3), sk.pal);
                    if let Some((tex, _)) = self.thumb(ui, doc, blobs, tile, 0.0) {
                        ui.painter().image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.painter().rect_stroke(r, CornerRadius::same(3), Stroke::new(2.0, own.unwrap_or(sk.pal.line)), StrokeKind::Inside);
                    continue;
                }
                let uses = mode_uses(mode, bit);
                let on = bits.and_then(|b| b.get(*bit)).and_then(Value::as_f64).map(|x| x as u32);
                let resp = ui.interact(r, Id::unique(("tz-edge", key, *bit)), if uses { Sense::click() } else { Sense::hover() });
                resp.clone().tip(if uses { format!("Does the {} touch the terrain? Click to switch.", bit_word(bit)) } else { "This way of matching ignores it.".to_string() });
                if uses {
                    crate::app::shell::pointer::hand(&resp);
                }
                let corner = PEERING.iter().find(|p| p.0 == *bit).is_some_and(|p| p.3);
                let p = ui.painter();
                let fill = on.and_then(colour_of).unwrap_or(if resp.hovered() && uses { sk.pal.hover_bg } else { sk.pal.raised });
                p.rect_filled(r, CornerRadius::same(if corner { 8 } else { 3 }), with_alpha(fill, if uses { 1.0 } else { 0.35 }));
                p.rect_stroke(r, CornerRadius::same(if corner { 8 } else { 3 }), Stroke::new(1.0, sk.pal.line), StrokeKind::Inside);
                if resp.clicked() {
                    let b: &'static str = PEERING.iter().find(|p| p.0 == *bit).map(|p| p.0).unwrap_or("top");
                    acts.push(Act::Edge(key, b, if on == Some(paint) { None } else { Some(paint) }));
                }
            }
        }
    }

    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>) {
        if acts.is_empty() {
            return;
        }
        let tiles = self.hub.tiles.clone();
        for a in acts {
            if let Act::Run(id) = &a {
                cx.shell.request(id);
                continue;
            }
            let (Ok(mut st), Ok(mut t)) = (cx.store.try_borrow_mut(), tiles.try_borrow_mut()) else { continue };
            match a {
                Act::Run(_) => {}
                Act::Pick(k) => t.pick_tile(&mut st, k),
                Act::Edit(k) => void(t.edit_tile(&mut st, k)),
                Act::Rename(k, name) => void(t.rename_tile(&mut st, k, &name)),
                Act::Move(k, to) => void(t.move_tile(&mut st, k, to)),
                Act::Settings(w, h, x, y) => void(t.set_tile_settings(&mut st, w, h, x, y)),
                Act::CloseSizeForm => t.ui.size_form = false,
                Act::OneWay(k, on) => void(t.set_one_way(&mut st, k, on)),
                Act::SetValue(k, name, v) => void(t.set_tile_value(&mut st, k, &name, &v)),
                Act::RenameValue(a, b) => void(t.rename_value(&mut st, &a, &b)),
                Act::RetypeValue(a, ty) => t.retype_value(&mut st, &a, &ty),
                Act::RemoveValue(a) => t.remove_value(&mut st, &a),
                Act::AddValue(a, ty) => void(t.add_value(&mut st, &a, &ty)),
                Act::CloseValueForm => t.ui.value_form = false,
                Act::Recolour(id, c) => void(t.recolour_terrain(&mut st, id, &c)),
                Act::RenameTerrain(id, n) => void(t.rename_terrain(&mut st, id, &n)),
                Act::DeleteTerrain(id) => t.delete_terrain(&mut st, id),
                Act::MakeEdges(id) => {
                    t.ui.terrain = id;
                    drop((st, t));
                    cx.shell.request("tiles.makeEdgeTiles");
                }
                Act::PickTerrain(id) => t.ui.terrain = id,
                Act::Mode(m) => t.set_terrain_mode(&mut st, m),
                Act::TerrainOf(k, id) => void(t.set_terrain_of(&mut st, k, id)),
                Act::Edge(k, bit, id) => void(t.set_edge(&mut st, k, bit, id)),
            }
        }
    }
}

fn void<T>(_: T) {}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.as_f64().map(|f| if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f}") }).unwrap_or_default(),
        other => other.to_string(),
    }
}
