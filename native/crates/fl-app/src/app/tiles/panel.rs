//! The Tileset panel (`src/tiles/TilesetPanel.tsx`, `TileProps.tsx`, `tiles.css`): every tile in the document. Click one to paint with it, double-click
//! to draw it on the canvas, drag to reorder, double-click its name to rename it. Under the tiles go what the picked tile blocks, its custom values and
//! its terrain, with the edges that touch it. Every change goes through `fl_doc::tiles::ops`, so it is one undo step with its plain-words label.

use super::thumbs::Thumbs;
use super::TileHub;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::icons::Icons;
use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::widgets::{layout_fit, themed_scroll, with_alpha};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use fl_doc::jv::{f, f_or, list, s};
use fl_doc::tiles::data::{data_default, DATA_TYPES};
use fl_doc::tiles::model::{find_tile, tiles_of};
use fl_doc::tiles::selection::GROUP_ACTIONS;
use fl_doc::tiles::terrain::{mode_of, mode_uses, Mode, MODES, PEERING};
use serde_json::{json, Value};
use std::collections::HashMap;

const PAD: f32 = 12.0;
const THUMB: f32 = 48.0;
const GAP: f32 = 6.0;
const CELL_H: f32 = 86.0 + GAP;

/// What a click or a typed word asked for, done once the panel has finished reading the document.
enum Act {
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
    RecolourLive(u32, String),
    RenameTerrain(u32, String),
    DeleteTerrain(u32),
    MakeEdges(u32),
    PickTerrain(u32),
    Mode(Mode),
    TerrainOf(u32, Option<u32>),
    Edge(u32, &'static str, Option<u32>),
    Duplicate(u32),
    Flip(u32, bool),
    DuplicateFlipped(u32, bool),
    StartRename(u32, String),
    /// A click with the keys that were held: Ctrl (or Cmd) and Shift.
    Select(u32, bool, bool),
    /// Back to the one tile you paint with.
    ClearSel,
    /// Drop chosen tiles that are gone.
    Tidy,
    /// Something done to the chosen group, with the tiles it was chosen on: copies (flipped across when Some(true), up and down when Some(false)), flip, delete.
    DupMany(Vec<u32>, Option<bool>),
    FlipMany(Vec<u32>, bool),
    DeleteMany(Vec<u32>),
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
    /// The right-click menu of a tile: its key, its name, where it opened.
    menu: Option<(u32, String, Rect, menu_ui::State)>,
}

impl TilesetPanel {
    pub fn new(hub: TileHub) -> TilesetPanel {
        TilesetPanel { hub, thumbs: Thumbs::default(), renaming: 0, rename_text: String::new(), drag: None, size_text: None, value_editing: None, value_text: HashMap::new(), new_value: String::new(), new_value_type: 1, terrain_names: HashMap::new(), height: 260.0, menu: None }
    }

    fn thumb(&mut self, ui: &Ui, doc: &Value, blobs: &fl_format::load::Blobs, tile: &Value, frame: f64) -> Option<(egui::TextureId, ())> {
        self.thumbs.texture(ui.ctx(), doc, blobs, tile, frame).map(|t| (t, ()))
    }
}

fn hex_colour(hex: &str) -> Color32 {
    let p = |i: usize| hex.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(128);
    Color32::from_rgb(p(1), p(3), p(5))
}


fn cr(look: crate::app::shell::theme::Look) -> CornerRadius {
    CornerRadius::same(look.metrics().radius_small.round() as u8)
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

/// The command a button runs, which is the place a quest points at for it.
fn command_of(id: &str) -> Option<&'static str> {
    match id {
        "tz-new" => Some("tiles.new"),
        "tz-done" => Some("tiles.done"),
        "tz-dup" => Some("tiles.duplicate"),
        "tz-draw" => Some("tiles.edit"),
        "tz-del" => Some("tiles.delete"),
        "tz-mode" => Some("tiles.tileMode"),
        _ => None,
    }
}

fn with_tip(r: Response, id: &str, tip: &str) {
    match (command_of(id), tip.is_empty()) {
        (Some(c), false) => void(r.tip_cmd(c, tip)),
        (None, false) => void(r.tip(tip)),
        _ => {}
    }
}

/// How typing in a box ended this frame, by the one rule every text box follows: Enter and Tab keep what was typed, Esc puts it back, and
/// a click away does what the person chose for it. Some(true) keep, Some(false) put back, None still typing (or not in the box at all).
fn ended(ui: &Ui, r: &Response) -> Option<bool> {
    if !(r.has_focus() || r.lost_focus()) {
        return None;
    }
    let (enter, escape, tab) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Tab)));
    controls::leave_of(enter, escape, tab, r.lost_focus(), false).keep(controls::away_keeps)
}

/// A small label above a field in a form: only as wide as its words, so the fields beside it keep their room.
fn form_label(ui: &mut Ui, sk: Skin, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(sk.look, 400, sk.look.metrics().fs_small), sk.pal.faint);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

/// A small button with a tooltip, on or off (greyed).
fn small_button(ui: &mut Ui, sk: Skin, id: &str, text: &str, tip: &str, enabled: bool) -> bool {
    let r = controls::button(ui, sk, id, text, false, enabled);
    with_tip(r.clone(), id, tip);
    enabled && r.clicked()
}

/// A square button with a picture on it (`.tz-icon`): nothing round it until the pointer is over it, lit when it is on, faded when it can't be pressed.
fn icon_button(ui: &mut Ui, sk: Skin, icons: &mut Icons, id: &str, icon: &str, size: f32, tip: &str, enabled: bool, on: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let resp = ui.interact(r, Id::unique(("tz-icon", id)), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fade = if enabled { 1.0 } else { 0.4 };
    if on {
        p.rect_filled(r, cr(sk.look), sk.pal.chosen_bg);
    } else if resp.hovered() && enabled {
        p.rect_filled(r, cr(sk.look), sk.pal.hover_bg);
    }
    if resp.has_focus() {
        p.rect_stroke(r, cr(sk.look), Stroke::new(2.0, sk.pal.focus), StrokeKind::Inside);
    }
    let ink = if on { sk.pal.chosen_fg } else { sk.pal.text };
    icons.paint_at(ui, icon, r.center(), if size > 28.0 { 16.0 } else { 14.0 }, with_alpha(ink, fade));
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    with_tip(resp.clone(), id, tip);
    enabled && resp.clicked()
}

/// A folding part of the panel (`<details class="tz-sec">`): the title on the left, a few words on the right, a raised box. Open until you close it.
fn section(ui: &mut Ui, sk: Skin, id: &str, title: &str, hint: &str, body: impl FnOnce(&mut Ui)) {
    let open_id = Id::unique(("tz-section", id));
    let mut open: bool = ui.ctx().data(|d| d.get_temp(open_id)).unwrap_or(true);
    let w = ui.available_width();
    let m = sk.look.metrics();
    egui::Frame::NONE.fill(sk.pal.raised).corner_radius(cr(sk.look)).show(ui, |ui| {
        ui.set_width(w);
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        let resp = ui.interact(r, open_id.with("head"), Sense::click());
        crate::app::shell::pointer::hand(&resp);
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, cr(sk.look), with_alpha(sk.pal.hover_bg, 0.5));
        }
        // The turn-down arrow: points right when it is shut.
        let c = pos2(r.left() + 14.0, r.center().y);
        let ink = Stroke::new(1.6, sk.pal.muted);
        if open {
            p.line_segment([pos2(c.x - 3.5, c.y - 2.0), pos2(c.x, c.y + 2.0)], ink);
            p.line_segment([pos2(c.x, c.y + 2.0), pos2(c.x + 3.5, c.y - 2.0)], ink);
        } else {
            p.line_segment([pos2(c.x - 2.0, c.y - 3.5), pos2(c.x + 2.0, c.y)], ink);
            p.line_segment([pos2(c.x + 2.0, c.y), pos2(c.x - 2.0, c.y + 3.5)], ink);
        }
        let hint_g = layout_fit(p, hint, font(sk.look, 400, m.fs_small), sk.pal.muted, w * 0.45, false);
        let head_g = layout_fit(p, title, font(sk.look, 600, m.fs), sk.pal.text, (w - 30.0 - hint_g.size().x - 16.0).max(40.0), false);
        p.galley(pos2(r.left() + 26.0, r.center().y - head_g.size().y / 2.0), head_g, Color32::PLACEHOLDER);
        p.galley(pos2(r.right() - 8.0 - hint_g.size().x, r.center().y - hint_g.size().y / 2.0), hint_g, Color32::PLACEHOLDER);
        if resp.clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
        }
        if open {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 8, right: 8, top: 2, bottom: 8 }).show(ui, |ui| {
                ui.set_width(w - 16.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                body(ui);
            });
        }
    });
}

/// A word on the left and a drop-down on the right (`.tz-field`). Says which row was picked.
fn field_select(ui: &mut Ui, sk: Skin, id: &str, label: &str, options: &[&str], selected: usize) -> Option<usize> {
    let m = sk.look.metrics();
    let w = ui.available_width();
    let h = crate::app::shell::widgets::select_height(sk.look);
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let g = layout_fit(ui.painter(), label, font(sk.look, 400, m.fs_small), sk.pal.text, w * 0.4, false);
    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    let sw = (w * 0.6).max(60.0).min(w - g.size().x - 8.0).max(60.0);
    let sr = Rect::from_min_size(pos2(r.right() - sw, r.top()), vec2(sw, h));
    let sel = crate::app::shell::widgets::Select { id: Id::unique(("tz-select", id)), labels: options, selected, enabled: true };
    crate::app::shell::widgets::select(ui, sk.look, sk.pal, &sel, sr)
}

/// A dashed outline round a rectangle (a tile that is open on the canvas).
fn dashed(p: &egui::Painter, r: Rect, stroke: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.add(egui::Shape::dashed_line(&pts, stroke, 4.0, 3.0));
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
            // The tiles chosen together (two or more), in the order of the set.
            let order: Vec<u32> = tiles.iter().map(|x| f(x, "key") as u32).collect();
            let group = t.ui.sel.group(&order);
            if !t.ui.sel.keys.is_empty() && t.ui.sel.keys != group {
                acts.push(Act::Tidy);
            }
            // Esc goes back to one tile, when the pointer is over the panel and nothing else is using the key.
            if !group.is_empty() && self.menu.is_none() && self.renaming == 0 && ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                acts.push(Act::ClearSel);
            }
            let (before, mut used) = (self.height, 0.0);
            let blobs = &store.blobs;
            let has_map = list(doc, "layers").iter().any(|l| s(l, "kind") == Some("tilemap"));
            let ui_state = t.ui.clone();
            drop(t);
            let icons = cx.shell.icons_mut();
            themed_scroll(ui, &pal, "tileset-scroll", |ui| {
                let top = ui.cursor().top();
                egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                    if editing != 0 {
                        let name = find_tile(doc, editing).and_then(|x| s(x, "name")).unwrap_or("").to_string();
                        // The strip that says a tile is open: a picture, its name, and the way back.
                        let w = ui.available_width();
                        let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
                        ui.painter().rect_filled(r, cr(look), pal.raised);
                        ui.painter().rect_filled(r, cr(look), with_alpha(pal.accent, 0.18));
                        icons.paint_at(ui, "pixel", pos2(r.left() + 16.0, r.center().y), 16.0, pal.text);
                        let mut job = egui::text::LayoutJob::default();
                        job.append("Drawing ", 0.0, egui::TextFormat { font_id: font(look, 400, look.metrics().fs), color: pal.text, ..Default::default() });
                        job.append(&name, 0.0, egui::TextFormat { font_id: font(look, 700, look.metrics().fs), color: pal.text, ..Default::default() });
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                        let bw = 74.0;
                        let br = Rect::from_min_size(pos2(r.right() - bw - 6.0, r.center().y - 13.0), vec2(bw, 26.0));
                        let resp = ui.interact(br, Id::unique("tz-done"), Sense::click());
                        crate::app::shell::pointer::hand(&resp);
                        ui.painter().rect_filled(br, cr(look), if resp.hovered() { pal.hover_bg } else { pal.panel_2 });
                        ui.painter().rect_stroke(br, cr(look), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                        icons.paint_at(ui, "check", pos2(br.left() + 14.0, br.center().y), 14.0, pal.text);
                        let g = ui.painter().layout_no_wrap("Done".into(), font(look, 600, look.metrics().fs), pal.text);
                        ui.painter().galley(pos2(br.left() + 28.0, br.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                        with_tip(resp.clone(), "tz-done", "Put the tile back in your document (Ctrl+Enter)");
                        if resp.clicked() {
                            acts.push(Act::Run("tiles.done"));
                        }
                        ui.add_space(8.0);
                    }
                    // The tiles at the left and what the picked one does (its parts, terrain) at the right, when the room is wide; the
                    // tiles first and the parts under them when it is not.
                    let mut two = crate::app::dock::flow::Two::new(ui, 460.0, 300.0, 300.0, 520.0);
                    {
                    let ui = two.left(ui);
                    // The bar: new, copy, draw, delete on the left, then tile mode and the size (which drop to a second row in a narrow dock).
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(ui, sk, icons, "tz-new", "plus", 30.0, "New tile", true, false) {
                            acts.push(Act::Run("tiles.new"));
                        }
                        let many = |verb: &str, one: &str| if group.is_empty() { one.to_string() } else { format!("{verb} {} tiles", group.len()) };
                        if icon_button(ui, sk, icons, "tz-dup", "duplicate", 30.0, &many("Duplicate", "Duplicate tile"), chosen != 0, false) {
                            acts.push(Act::Run("tiles.duplicate"));
                        }
                        if icon_button(ui, sk, icons, "tz-draw", "pencil", 30.0, "Draw this tile on the canvas", chosen != 0 && group.is_empty(), false) {
                            acts.push(Act::Run("tiles.edit"));
                        }
                        if icon_button(ui, sk, icons, "tz-del", "trash", 30.0, &many("Delete", "Delete tile"), chosen != 0, false) {
                            acts.push(Act::Run("tiles.delete"));
                        }
                        let (w, h) = ts.map_or((16.0, 16.0), |x| (f_or(x, "tileWidth", 16.0), f_or(x, "tileHeight", 16.0)));
                        let label = format!("{w} \u{d7} {h}");
                        let pill = ui.painter().layout_no_wrap(label, font(look, 400, look.metrics().fs_small), pal.text);
                        let pw = pill.size().x + 20.0;
                        // The size pill sits at the far right, with tile mode just before it, when the row has room for all of it after the four
                        // buttons already in it. When it hasn't, the two wrap to a second row; a space that overshoots would make the whole panel
                        // wider than its dock and push the tiles under the right edge.
                        let room = ui.available_width() - 4.0 * 32.0 - pw - 30.0 - 6.0;
                        if room > 0.0 {
                            ui.add_space(room);
                        }
                        if icon_button(ui, sk, icons, "tz-mode", "tile-mode", 30.0, "Tile mode: show the drawing repeated around itself, and wrap drawing across the edges (Shift+T)", true, ui_state.tile_mode) {
                            acts.push(Act::Run("tiles.tileMode"));
                        }
                        ui.add_space(2.0);
                        let (pr, _) = ui.allocate_exact_size(vec2(pw, 24.0), Sense::hover());
                        let resp = ui.interact(pr, Id::unique("tz-size"), Sense::click());
                        crate::app::shell::pointer::hand(&resp);
                        let pr = Rect::from_center_size(pr.center(), pr.size());
                        ui.painter().rect_filled(pr, crate::app::shell::theme::card_radius(), if resp.hovered() { pal.hover_bg } else { pal.raised });
                        ui.painter().rect_stroke(pr, crate::app::shell::theme::card_radius(), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                        ui.painter().galley(pos2(pr.center().x - pill.size().x / 2.0, pr.center().y - pill.size().y / 2.0), pill, Color32::PLACEHOLDER);
                        resp.clone().tip("Change the tile size, and where the tile grid starts");
                        if resp.clicked() {
                            acts.push(if ui_state.size_form { Act::CloseSizeForm } else { Act::Run("tiles.gridStart") });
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
                        let wide = ui.available_width();
                        let mut set = false;
                        egui::Frame::NONE.fill(pal.raised).corner_radius(cr(look)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                            ui.set_width(wide - 16.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for (i, label) in ["Width", "Height"].iter().enumerate() {
                                    if i == 1 {
                                        form_label(ui, sk, "\u{d7}");
                                    }
                                    ui.vertical(|ui| {
                                        form_label(ui, sk, label);
                                        let r = controls::text_box(ui, sk, Id::unique(("tile-size", i)), &mut texts[i], 62.0, false, false, true);
                                        set |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    });
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for (i, label) in [(2usize, "Grid starts at x"), (3, "y")] {
                                    ui.vertical(|ui| {
                                        form_label(ui, sk, label);
                                        let r = controls::text_box(ui, sk, Id::unique(("tile-size", i)), &mut texts[i], 62.0, false, false, true);
                                        set |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    });
                                }
                            });
                            ui.add_space(6.0);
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
                            ui.add_space(4.0);
                            controls::tip(ui, sk, "Tiles that already exist are cropped or padded from their top-left corner.");
                        });
                    } else {
                        self.size_text = None;
                    }
                    ui.add_space(8.0);

                    if tiles.is_empty() {
                        controls::tip(ui, sk, "No tiles yet.");
                        ui.add_space(6.0);
                        if controls::button(ui, sk, "tz-first", "Make my first tile", false, true).clicked() {
                            acts.push(Act::Run("tiles.newAndDraw"));
                        }
                    } else {
                        self.grid(ui, sk, doc, blobs, tiles, frame, chosen, &group, editing, &mut acts);
                    }
                    if !tiles.is_empty() && !has_map {
                        ui.add_space(8.0);
                        controls::tip(ui, sk, "To paint a level with these tiles, add a tilemap layer.");
                        ui.add_space(4.0);
                        if controls::button(ui, sk, "tz-layer", "New tile layer", false, true).clicked() {
                            acts.push(Act::Run("tiles.addLayer"));
                        }
                    }
                    }
                    if !tiles.is_empty() {
                        let split = two.is_split();
                        let ui = two.right(ui);
                        if !split {
                            ui.add_space(8.0);
                            // The line above the picked tile's parts (`.tz-props`).
                            let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                            ui.painter().rect_filled(lr, 0.0, pal.line);
                            ui.add_space(8.0);
                        }
                        let tile = find_tile(doc, if editing != 0 { editing } else { chosen });
                        self.props(ui, sk, icons, doc, blobs, ts, tile, &ui_state, &mut acts);
                        ui.add_space(6.0);
                    }
                    two.finish(ui);
                });
                used = ui.min_rect().bottom() - top;
            });
            if used > 0.0 && (used - before).abs() > 0.5 {
                self.height = used;
                ui.ctx().request_repaint();
            }
        }
        self.tile_menu(ui, cx, &mut acts);
        self.apply(acts, cx);
    }
}

impl TilesetPanel {
    /// A tile's right-click menu: draw it, rename, duplicate (plain or flipped), flip the tile itself, delete. On one of several chosen
    /// tiles it is the menu for all of them, with only what makes sense for many.
    fn tile_menu(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, acts: &mut Vec<Act>) {
        let Some((key, name, anchor, mut st)) = self.menu.take() else { return };
        let cmd = |id: &str, label: &str| Node::Command { id: id.into(), label: label.into(), caps: vec![], enabled: true, checked: false, why: None };
        let group = {
            let (stb, t) = (cx.store.borrow(), self.hub.tiles.borrow());
            let order = t.order(&stb);
            t.ui.sel.group(&order)
        };
        if group.contains(&key) {
            let rows = group_rows(group.len());
            let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &rows, &cx.pal, cx.look, cx.shell.icons_mut(), &[anchor]);
            match res.run.as_deref() {
                Some("dup") => acts.push(Act::DupMany(group, None)),
                Some("dupX") => acts.push(Act::DupMany(group, Some(true))),
                Some("dupY") => acts.push(Act::DupMany(group, Some(false))),
                Some("flipX") => acts.push(Act::FlipMany(group, true)),
                Some("flipY") => acts.push(Act::FlipMany(group, false)),
                Some("delete") => acts.push(Act::DeleteMany(group)),
                _ => {
                    if st.open.is_some() {
                        self.menu = Some((key, name, anchor, st));
                    }
                }
            }
            return;
        }
        // Where it stands in the set, for Move earlier and Move later (the same move a drag makes).
        let (at, count) = {
            let st = cx.store.borrow();
            let tiles = list(&st.doc()["tileset"], "tiles");
            (tiles.iter().position(|t| f(t, "key") as u32 == key), tiles.len())
        };
        let step = |id: &str, label: &str, on: bool, why: &str| Node::Command { id: id.into(), label: label.into(), caps: vec![], enabled: on, checked: false, why: (!on).then(|| why.to_string()) };
        let rows = vec![
            Node::Heading(name.clone()),
            cmd("edit", "Draw this tile"),
            cmd("rename", "Rename"),
            Node::Separator,
            cmd("dup", "Duplicate"),
            cmd("dupX", "Duplicate flipped across"),
            cmd("dupY", "Duplicate flipped up and down"),
            Node::Separator,
            Node::Command { id: "flipX".into(), label: "Flip across".into(), caps: vec![], enabled: true, checked: false, why: Some("Flips the tile itself, so every place it's used flips too".into()) },
            Node::Command { id: "flipY".into(), label: "Flip up and down".into(), caps: vec![], enabled: true, checked: false, why: Some("Flips the tile itself, so every place it's used flips too".into()) },
            Node::Separator,
            step("earlier", "Move earlier in the set", at.is_some_and(|i| i > 0), "It is already first in the set."),
            step("later", "Move later in the set", at.is_some_and(|i| i + 1 < count), "It is already last in the set."),
            Node::Separator,
            cmd("delete", "Delete"),
        ];
        let res = menu_ui::dropdown(ui.ctx(), &mut st, anchor, &rows, &cx.pal, cx.look, cx.shell.icons_mut(), &[anchor]);
        match res.run.as_deref() {
            Some("edit") => acts.push(Act::Edit(key)),
            Some("rename") => acts.push(Act::StartRename(key, name)),
            Some("dup") => acts.push(Act::Duplicate(key)),
            Some("dupX") => acts.push(Act::DuplicateFlipped(key, true)),
            Some("dupY") => acts.push(Act::DuplicateFlipped(key, false)),
            Some("flipX") => acts.push(Act::Flip(key, true)),
            Some("flipY") => acts.push(Act::Flip(key, false)),
            Some("earlier") => acts.extend(at.map(|i| Act::Move(key, i as i64 - 1))),
            Some("later") => acts.extend(at.map(|i| Act::Move(key, i as i64 + 1))),
            Some("delete") => acts.push(Act::Run("tiles.delete")),
            _ => {
                if st.open.is_some() {
                    self.menu = Some((key, name, anchor, st));
                }
            }
        }
    }
}

/// The menu for a group of tiles: the actions that mean the same for many, and none that only mean one (draw, rename, move).
fn group_rows(n: usize) -> Vec<Node> {
    let row = |id: &str| {
        let label = GROUP_ACTIONS.iter().find(|a| a.0 == id).map_or("", |a| a.1);
        let why = id.starts_with("flip").then(|| "Flips each tile itself, so every place it's used flips too".to_string());
        Node::Command { id: id.into(), label: label.into(), caps: vec![], enabled: true, checked: false, why }
    };
    let mut rows = vec![Node::Heading(format!("{n} tiles"))];
    rows.extend(["dup", "dupX", "dupY"].map(row));
    rows.push(Node::Separator);
    rows.extend(["flipX", "flipY"].map(row));
    rows.push(Node::Separator);
    rows.push(row("delete"));
    rows
}

impl TilesetPanel {
    #[allow(clippy::too_many_arguments)]
    fn grid(&mut self, ui: &mut Ui, sk: Skin, doc: &Value, blobs: &fl_format::load::Blobs, tiles: &[Value], frame: f64, chosen: u32, group: &[u32], editing: u32, acts: &mut Vec<Act>) {
        let w = ui.available_width();
        // As many as fit at 64 across with 6 between, stretched to fill the row (`auto-fill, minmax(64px, 1fr)`).
        let cols = (((w + GAP) / (64.0 + GAP)).floor() as usize).max(1);
        let cell_w = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let rows = tiles.len().div_ceil(cols);
        let (area, _) = ui.allocate_exact_size(vec2(w, (rows as f32 * CELL_H - GAP).max(0.0)), Sense::hover());
        let rad = cr(sk.look);
        let mut over: Option<usize> = None;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let cell_rect = |i: usize| Rect::from_min_size(pos2(area.left() + (i % cols) as f32 * (cell_w + GAP), area.top() + (i / cols) as f32 * CELL_H), vec2(cell_w, CELL_H - GAP));
        for (i, tile) in tiles.iter().enumerate() {
            let key = f(tile, "key") as u32;
            let r = cell_rect(i);
            let resp = ui.interact(r, Id::unique(("tile-cell", key)), Sense::click_and_drag());
            crate::app::shell::pointer::hand(&resp);
            let name = s(tile, "name").unwrap_or("").to_string();
            let frames = list(tile, "frames").len();
            let mut hover_tip = format!("{name}{}", if frames > 1 { format!(" ({frames} frames)") } else { String::new() });
            if tile.get("collision").is_some_and(|c| !list(c, "shapes").is_empty()) {
                hover_tip.push_str(", blocks things");
            }
            if tile.get("terrain").is_some() {
                hover_tip.push_str(", part of a terrain");
            }
            hover_tip.push_str(". Click to paint with it, double-click to draw it, right-click for more. Ctrl+click or Shift+click to choose several.");
            resp.clone().tip(hover_tip);
            if resp.clicked() {
                let m = ui.input(|i| i.modifiers);
                acts.push(Act::Select(key, m.command, m.shift));
            }
            if resp.secondary_clicked() {
                // A right-click on one of the chosen tiles keeps them all; on any other tile it goes back to that one tile.
                if !group.contains(&key) {
                    acts.push(Act::Select(key, false, false));
                }
                let at = resp.interact_pointer_pos().unwrap_or(r.center());
                self.menu = Some((key, name.clone(), Rect::from_min_size(at, vec2(1.0, 1.0)), menu_ui::State { open: Some(0), ..Default::default() }));
            }
            if resp.double_clicked() && !pointer.is_some_and(|p| p.y > r.top() + THUMB + 12.0) {
                acts.push(Act::Edit(key));
            }
            if resp.drag_started() {
                self.drag = Some((key, i));
            }
            if pointer.is_some_and(|p| r.contains(p)) {
                over = Some(i);
            }
            let p = ui.painter();
            let is_chosen = key == chosen || group.contains(&key);
            // Chosen (or chosen with others): a ring of the chosen colour and a tint of it over the raised box. Open on the canvas: a dashed ring.
            let base = if resp.hovered() { sk.pal.hover_bg } else { sk.pal.raised };
            p.rect_filled(r, rad, base);
            if is_chosen {
                p.rect_filled(r, rad, with_alpha(sk.pal.chosen_bg, 0.22));
                p.rect_stroke(r, rad, Stroke::new(2.0, sk.pal.chosen_bg), StrokeKind::Inside);
            } else if key == editing {
                dashed(p, r.shrink(1.0), Stroke::new(2.0, sk.pal.accent));
            }
            if resp.has_focus() {
                p.rect_stroke(r.expand(2.0), rad, Stroke::new(2.0, sk.pal.focus), StrokeKind::Outside);
            }
            let pic = Rect::from_min_size(pos2(r.center().x - THUMB / 2.0, r.top() + 8.0), vec2(THUMB, THUMB));
            controls::paint_checker(p, pic, CornerRadius::same(3), sk.pal);
            if let Some((tex, _)) = self.thumb(ui, doc, blobs, tile, frame) {
                ui.painter().image(tex, pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let p = ui.painter();
            // The marks in the top left corner: it blocks things (a pink square), it is part of a terrain (a dot of its colour).
            let mut mx = r.left() + 3.0;
            if tile.get("collision").is_some_and(|c| !list(c, "shapes").is_empty()) {
                let m = Rect::from_min_size(pos2(mx, r.top() + 3.0), vec2(8.0, 8.0));
                p.rect_filled(m, CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 77, 122, 89));
                p.rect_stroke(m, CornerRadius::same(2), Stroke::new(1.5, Color32::from_rgb(0xff, 0x4d, 0x7a)), StrokeKind::Inside);
                mx += 10.0;
            }
            if let Some(t) = tile.get("terrain") {
                let colour = doc.get("tileset").and_then(|ts| list(ts, "terrains").iter().find(|x| f(x, "id") == f(t, "id"))).and_then(|x| s(x, "color")).map(hex_colour).unwrap_or(sk.pal.muted);
                p.circle_filled(pos2(mx + 4.0, r.top() + 7.0), 4.0, colour);
                p.circle_stroke(pos2(mx + 4.0, r.top() + 7.0), 3.5, Stroke::new(1.0, Color32::from_black_alpha(115)));
            }
            if frames > 1 {
                let g = p.layout_no_wrap(format!("{frames}"), font(sk.look, 700, 10.0), Color32::WHITE);
                let bw = (g.size().x + 8.0).max(16.0);
                let b = Rect::from_min_size(pos2(r.right() - 3.0 - bw, r.top() + 3.0), vec2(bw, 16.0));
                p.rect_filled(b, CornerRadius::same(8), sk.pal.accent);
                p.galley(pos2(b.center().x - g.size().x / 2.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            }
            // The name, or the box it is being changed in.
            let name_r = Rect::from_min_max(pos2(r.left() + 4.0, pic.bottom() + 3.0), pos2(r.right() - 4.0, r.bottom() - 3.0));
            if self.renaming == key {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(name_r));
                let id = Id::unique(("tile-rename", key));
                let te = egui::TextEdit::singleline(&mut self.rename_text).id(id).font(font(sk.look, 400, sk.look.metrics().fs_small)).desired_width(name_r.width());
                let rr = child.add(te);
                crate::app::controls::focus_when_opened(&child, &rr);
                match ended(ui, &rr) {
                    Some(true) => {
                        acts.push(Act::Rename(key, self.rename_text.clone()));
                        self.renaming = 0;
                    }
                    Some(false) => self.renaming = 0,
                    None => {}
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
        // A click on bare space round the tiles goes back to one tile.
        if !group.is_empty() && self.menu.is_none() && over.is_none() && ui.input(|i| i.pointer.primary_clicked()) {
            let bare = area.expand2(vec2(PAD, 0.0)).with_max_y(area.bottom() + 40.0);
            if pointer.is_some_and(|p| bare.contains(p)) {
                acts.push(Act::ClearSel);
            }
        }
        // A tile let go of over another one goes there; the place it will land has a bar at its left.
        if let Some((key, _)) = self.drag {
            if let Some(o) = over {
                self.drag = Some((key, o));
                let r = cell_rect(o);
                if tiles.get(o).is_some_and(|t| f(t, "key") as u32 != key) {
                    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() - 4.0, r.top() + 1.0), pos2(r.left() - 1.0, r.bottom() - 1.0)), CornerRadius::same(1), sk.pal.accent);
                }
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
    fn props(&mut self, ui: &mut Ui, sk: Skin, icons: &mut Icons, doc: &Value, blobs: &fl_format::load::Blobs, ts: Option<&Value>, tile: Option<&Value>, ui_state: &fl_doc::tiles::ui::TileUi, acts: &mut Vec<Act>) {
        let Some(ts) = ts else { return };
        let Some(tile) = tile else {
            controls::tip(ui, sk, "Pick a tile to say what it blocks and give it custom values.");
            ui.add_space(4.0);
            self.terrain(ui, sk, icons, doc, blobs, ts, None, ui_state, acts);
            return;
        };
        let key = f(tile, "key") as u32;
        let m = sk.look.metrics();
        let name = s(tile, "name").unwrap_or("").to_string();
        let g = ui.painter().layout(name, font(sk.look, 700, m.fs_small), sk.pal.text, ui.available_width());
        let (nr, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
        ui.painter().galley(nr.min, g, Color32::PLACEHOLDER);
        ui.add_space(4.0);
        // ---- collision
        let n = tile.get("collision").map(|c| list(c, "shapes").len()).unwrap_or(0);
        let hint = if n == 0 { "blocks nothing".to_string() } else if n == 1 { "1 shape".to_string() } else { format!("{n} shapes") };
        section(ui, sk, "collision", "Collision", &hint, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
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
            let one_way = tile.get("collision").and_then(|c| c.get("oneWay")) == Some(&Value::Bool(true));
            if controls::toggle(ui, sk, "tz-oneway", "One-way platform (land on it, jump up through it)", one_way, n > 0) {
                acts.push(Act::OneWay(key, !one_way));
            }
        });
        ui.add_space(4.0);
        // ---- custom values
        let layers = list(ts, "dataLayers");
        let hint = if layers.is_empty() { "none yet".to_string() } else { format!("{}", layers.len()) };
        section(ui, sk, "values", "Custom values", &hint, |ui| {
            for l in layers {
                let name = s(l, "name").unwrap_or("").to_string();
                let ty = s(l, "type").unwrap_or("int").to_string();
                let own = tile.get("data").and_then(|d| d.get(&name)).cloned();
                let editing = self.value_editing.as_deref() == Some(name.as_str());
                let shown = own.clone().unwrap_or_else(|| data_default(&ty));
                // The name as a link on the left, the value on the right (`.tz-value-main`).
                ui.horizontal(|ui| {
                    let total = ui.available_width();
                    let g = layout_fit(ui.painter(), &name, font(sk.look, 400, m.fs_small), sk.pal.accent, (total - 100.0).max(40.0), false);
                    let (lr, _) = ui.allocate_exact_size(vec2(g.size().x.max(20.0), 30.0), Sense::hover());
                    let lresp = ui.interact(lr, Id::unique(("tz-vname", &name)), Sense::click());
                    crate::app::shell::pointer::hand(&lresp);
                    ui.painter().galley(pos2(lr.left(), lr.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
                    ui.painter().line_segment([pos2(lr.left(), lr.center().y + g.size().y / 2.0), pos2(lr.left() + g.size().x, lr.center().y + g.size().y / 2.0)], Stroke::new(1.0, sk.pal.accent));
                    lresp.clone().tip("Rename this value, change what it holds, or remove it");
                    if lresp.clicked() {
                        self.value_editing = if editing { None } else { Some(name.clone()) };
                    }
                    ui.add_space((ui.available_width() - 96.0).max(0.0));
                    if ty == "bool" {
                        if controls::toggle(ui, sk, ("tz-vbool", &name), "", shown == Value::Bool(true), true) {
                            acts.push(Act::SetValue(key, name.clone(), json!(shown != Value::Bool(true))));
                        }
                    } else {
                        let init = own.as_ref().map(value_text).unwrap_or_default();
                        let e = self.value_text.entry(format!("{key}:{name}:{init}")).or_insert_with(|| init.clone());
                        let r = controls::text_box(ui, sk, Id::unique(("tz-vin", key, &name)), e, 96.0, false, false, true);
                        match ended(ui, &r) {
                            Some(true) if *e != init => acts.push(Act::SetValue(key, name.clone(), json!(e.clone()))),
                            Some(false) => *e = init.clone(),
                            _ => {}
                        }
                    }
                });
                if editing {
                    let mut nm = self.value_text.entry(format!("rename:{name}")).or_insert_with(|| name.clone()).clone();
                    let w = ui.available_width();
                    let r = controls::text_box(ui, sk, Id::unique(("tz-vrename", &name)), &mut nm, w, false, false, true);
                    self.value_text.insert(format!("rename:{name}"), nm.clone());
                    match ended(ui, &r) {
                        Some(true) if nm != name => acts.push(Act::RenameValue(name.clone(), nm)),
                        Some(false) => {
                            self.value_text.insert(format!("rename:{name}"), name.clone());
                        }
                        _ => {}
                    }
                    let labels: Vec<&str> = DATA_TYPES.iter().map(|d| d.1).collect();
                    let cur = DATA_TYPES.iter().position(|d| d.0 == ty).unwrap_or(1);
                    if let Some(i) = field_select(ui, sk, &format!("vtype-{name}"), "What it holds", &labels, cur) {
                        acts.push(Act::RetypeValue(name.clone(), DATA_TYPES[i].0.into()));
                    }
                    ui.horizontal(|ui| {
                        if icon_button(ui, sk, icons, &format!("tz-vdel-{name}"), "trash", 26.0, "Remove this value from every tile", true, false) {
                            acts.push(Act::RemoveValue(name.clone()));
                        }
                    });
                }
            }
            if ui_state.value_form || layers.is_empty() {
                let w = ui.available_width();
                controls::text_box(ui, sk, Id::unique("tz-new-value"), &mut self.new_value, w, false, false, true);
                controls::tip(ui, sk, "A name, like damage, solid or sound.");
                let labels: Vec<&str> = DATA_TYPES.iter().map(|d| d.1).collect();
                if let Some(i) = field_select(ui, sk, "new-type", "What it holds", &labels, self.new_value_type) {
                    self.new_value_type = i;
                }
                if small_button(ui, sk, "tz-vadd", "Add", "", true) {
                    acts.push(Act::AddValue(if self.new_value.trim().is_empty() { "value".into() } else { self.new_value.clone() }, DATA_TYPES[self.new_value_type].0.into()));
                    self.new_value.clear();
                    acts.push(Act::CloseValueForm);
                }
                if layers.is_empty() {
                    controls::tip(ui, sk, "Values travel with the tile into Godot: damage, solid, sound, anything you name.");
                }
            } else {
                ui.horizontal(|ui| {
                    if small_button(ui, sk, "tz-vopen", "Add a value", "", true) {
                        acts.push(Act::Run("tiles.addValue"));
                    }
                });
            }
        });
        ui.add_space(4.0);
        self.terrain(ui, sk, icons, doc, blobs, ts, Some(tile), ui_state, acts);
    }

    #[allow(clippy::too_many_arguments)]
    fn terrain(&mut self, ui: &mut Ui, sk: Skin, icons: &mut Icons, doc: &Value, blobs: &fl_format::load::Blobs, ts: &Value, tile: Option<&Value>, ui_state: &fl_doc::tiles::ui::TileUi, acts: &mut Vec<Act>) {
        let terrains = list(ts, "terrains");
        let hint = if terrains.is_empty() { "none yet".to_string() } else { format!("{}", terrains.len()) };
        section(ui, sk, "terrain", "Terrain", &hint, |ui| {
            if terrains.is_empty() {
                controls::tip(ui, sk, "No terrains yet.");
            } else {
                let own_id = tile.and_then(|t| t.get("terrain")).map(|x| f(x, "id") as u32);
                let paint = if terrains.iter().any(|t| f(t, "id") as u32 == ui_state.terrain) { ui_state.terrain } else { own_id.or_else(|| terrains.first().map(|t| f(t, "id") as u32)).unwrap_or(0) };
                for t in terrains {
                    let id = f(t, "id") as u32;
                    let colour = s(t, "color").unwrap_or("#5fbf5f").to_string();
                    let chosen = id == paint;
                    // One row for each terrain: its colour, its name, make edge tiles, delete. The one you are painting with has a ring.
                    let w = ui.available_width();
                    let (row, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
                    if chosen {
                        ui.painter().rect_stroke(row, cr(sk.look), Stroke::new(2.0, sk.pal.chosen_bg), StrokeKind::Inside);
                    }
                    let inner = row.shrink(4.0);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    child.spacing_mut().item_spacing.x = 4.0;
                    let field = controls::ColourField { id: Id::unique(("tz-tcol", id)), label: &format!("{} colour", s(t, "name").unwrap_or("")), value: &colour, alpha: false, why: "A terrain colour only marks the terrain in the editor, so it is always solid. It never reaches your drawing.", size: 24.0, ring: false, square: false, edge: 1.0, quick: true };
                    let out = controls::colour_field(&mut child, sk, &field);
                    // Every step of a drag shows at once (one Undo step for the drag); letting go settles on the last colour.
                    if let Some(c) = out.changed {
                        acts.push(Act::RecolourLive(id, c));
                    }
                    if let Some(c) = out.committed {
                        acts.push(Act::Recolour(id, c));
                    }
                    let nm = self.terrain_names.entry(id).or_insert_with(|| s(t, "name").unwrap_or("").to_string());
                    let name_w = (child.available_width() - 2.0 * 26.0 - 8.0).max(50.0);
                    let r = controls::text_box(&mut child, sk, Id::unique(("tz-tname", id)), nm, name_w, false, false, true);
                    if r.gained_focus() {
                        acts.push(Act::PickTerrain(id));
                    }
                    match ended(&child, &r) {
                        Some(keep) => {
                            if keep && *nm != s(t, "name").unwrap_or("") {
                                acts.push(Act::RenameTerrain(id, nm.clone()));
                            }
                            self.terrain_names.remove(&id);
                        }
                        None => {}
                    }
                    let tname = s(t, "name").unwrap_or("").to_string();
                    if icon_button(&mut child, sk, icons, &format!("tz-tedge{id}"), "tiles", 26.0, &format!("Make edge tiles for {tname}"), true, false) {
                        acts.push(Act::MakeEdges(id));
                    }
                    if icon_button(&mut child, sk, icons, &format!("tz-tdel{id}"), "trash", 26.0, &format!("Delete {tname}"), true, false) {
                        acts.push(Act::DeleteTerrain(id));
                    }
                    ui.add_space(3.0);
                }
                ui.add_space(2.0);
                let cur = MODES.iter().position(|m| *m == mode_of(Some(ts))).unwrap_or(0);
                let labels: Vec<&str> = MODES.iter().map(|m| m.words().0).collect();
                if let Some(i) = field_select(ui, sk, "mode", "Match on", &labels, cur) {
                    acts.push(Act::Mode(MODES[i]));
                }
                if let Some(tile) = tile {
                    let key = f(tile, "key") as u32;
                    let mut names: Vec<&str> = vec!["no terrain"];
                    names.extend(terrains.iter().filter_map(|t| s(t, "name")));
                    let cur = own_id.and_then(|o| terrains.iter().position(|t| f(t, "id") as u32 == o)).map_or(0, |i| i + 1);
                    if let Some(i) = field_select(ui, sk, "tile-is", "This tile is", &names, cur) {
                        acts.push(Act::TerrainOf(key, if i == 0 { None } else { Some(f(&terrains[i - 1], "id") as u32) }));
                    }
                    if own_id.is_some() {
                        ui.add_space(2.0);
                        self.edges(ui, sk, doc, blobs, ts, tile, paint, acts);
                        ui.horizontal(|ui| {
                            if small_button(ui, sk, "tz-guess", "Guess from the picture", "Fill in the edges by looking at where the tile is painted (for tiles drawn on a see-through background)", true) {
                                acts.push(Act::Run("tiles.guessEdges"));
                            }
                        });
                        let pname = terrains.iter().find(|t| f(t, "id") as u32 == paint).and_then(|t| s(t, "name")).unwrap_or("the terrain");
                        controls::tip(ui, sk, &format!("Click the squares around the tile that touch {pname}."));
                    }
                } else {
                    controls::tip(ui, sk, "Pick a tile above to say which terrain it is, and which edges touch it.");
                }
            }
            ui.horizontal(|ui| {
                if small_button(ui, sk, "tz-tadd", "Add a terrain", "", true) {
                    acts.push(Act::Run("tiles.addTerrain"));
                }
            });
        });
    }

    /// The tile in the middle of its eight neighbours: click one to say it touches the terrain.
    #[allow(clippy::too_many_arguments)]
    fn edges(&mut self, ui: &mut Ui, sk: Skin, doc: &Value, blobs: &fl_format::load::Blobs, ts: &Value, tile: &Value, paint: u32, acts: &mut Vec<Act>) {
        let mode = mode_of(Some(ts));
        let key = f(tile, "key") as u32;
        let side = 30.0;
        let gap = 3.0;
        let total = side * 3.0 + gap * 2.0 + 8.0;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), total), Sense::hover());
        let left = area.center().x - total / 2.0 + 4.0;
        let cells = [["top-left", "top", "top-right"], ["left", "", "right"], ["bottom-left", "bottom", "bottom-right"]];
        let colour_of = |id: u32| list(ts, "terrains").iter().find(|t| f(t, "id") as u32 == id).and_then(|t| s(t, "color")).map(hex_colour);
        let bits = tile.get("terrain").and_then(|t| t.get("bits"));
        for (row, line) in cells.iter().enumerate() {
            for (col, bit) in line.iter().enumerate() {
                let r = Rect::from_min_size(pos2(left + col as f32 * (side + gap), area.top() + 4.0 + row as f32 * (side + gap)), vec2(side, side));
                if bit.is_empty() {
                    let own = tile.get("terrain").map(|t| f(t, "id") as u32).and_then(colour_of);
                    controls::paint_checker(ui.painter(), r, CornerRadius::same(4), sk.pal);
                    if let Some((tex, _)) = self.thumb(ui, doc, blobs, tile, 0.0) {
                        ui.painter().image(tex, r.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(2.0, own.unwrap_or(sk.pal.line)), StrokeKind::Inside);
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
                let rad = CornerRadius::same(if corner { 15 } else { 4 });
                let fade = if uses { 1.0 } else { 0.25 };
                let p = ui.painter();
                if let Some(c) = on.and_then(colour_of) {
                    p.rect_filled(r, rad, with_alpha(c, fade));
                } else if resp.hovered() && uses {
                    p.rect_filled(r, rad, sk.pal.hover_bg);
                }
                // Off: a dashed line. On: a solid one in the text colour.
                if on.is_some() {
                    p.rect_stroke(r, rad, Stroke::new(1.0, with_alpha(sk.pal.text, fade)), StrokeKind::Inside);
                } else if corner {
                    p.circle_stroke(r.center(), side / 2.0 - 0.5, Stroke::new(1.0, with_alpha(sk.pal.line, fade)));
                } else {
                    dashed(p, r.shrink(0.5), Stroke::new(1.0, with_alpha(sk.pal.line, fade)));
                }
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
                Act::Select(k, ctrl, shift) => {
                    let order = t.order(&st);
                    let brush = t.ui.brush;
                    let next = t.ui.sel.click(&order, brush, k, ctrl, shift);
                    t.pick_tile(&mut st, next);
                }
                Act::ClearSel => t.ui.sel.clear(),
                Act::Tidy => {
                    let order = t.order(&st);
                    t.ui.sel.tidy(&order);
                }
                Act::DupMany(keys, flip) => void(t.duplicate_tiles(&mut st, &keys, flip)),
                Act::FlipMany(keys, across) => void(t.flip_tiles(&mut st, &keys, across)),
                Act::DeleteMany(keys) => void(t.delete_tiles(&mut st, &keys)),
                Act::Edit(k) => void(t.edit_tile(&mut st, k)),
                Act::Rename(k, name) => void(t.rename_tile(&mut st, k, &name)),
                Act::Duplicate(k) => void(t.duplicate_tile(&mut st, k)),
                Act::Flip(k, across) => void(t.flip_tile(&mut st, k, across)),
                Act::DuplicateFlipped(k, across) => void(t.duplicate_flipped(&mut st, k, across)),
                Act::StartRename(k, name) => {
                    self.renaming = k;
                    self.rename_text = name;
                }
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
                Act::Recolour(id, c) => void(t.recolour_terrain_live(&mut st, id, &c)),
                Act::RecolourLive(id, c) => void(t.recolour_terrain_live(&mut st, id, &c)),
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
