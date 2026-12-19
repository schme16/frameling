//! The Layers panel (`src/timeline/LayersPanel.tsx`, `Layers.tsx`, `PieceRow.tsx`, `src/effects/TimelineBits.tsx`): the layers and their folders as
//! a list, top of the picture first. Pick a layer, rename it (double-click), show or hide it, lock it, leave it out of the onion skin,
//! drag it to reorder (or into a folder), add a vector or pixel layer, duplicate, delete, and set how see-through it is and how it blends.
//! Every change is one undo step with today's label (`fl_doc::tl::ops::Ops`, the same edits the timeline makes, held to today's in `native/goldens/panels/layers.json` and `timeline-edit`).
//!
//! Left to the timeline's own edits (and the effects work): pairs of vector and pixel layers as one row, new folders and masks (a mask shows
//! as a mark on its row), and the property rows under a layer. Both lists read the one document, so a change in one shows in the other.

pub mod folder_menu;
pub mod merge;
mod rows;
pub mod swipe;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod undo_tests;

use crate::app::shell::tip::TipExt;
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::shell::pointer::PointerExt;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::timeline::edit::Hub;
use crate::app::timeline::layer_parts::indent;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, layout_fit, select, select_height, themed_scroll, with_alpha, Select};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::tl::blend::{Target, BLEND_MODES};
use fl_doc::tl::effects_edit::{self as fx, Drop, Node};
use fl_doc::tl::ops::is_solo;
use rows::{double_click_goes, drop_at, pair_name, rows as make_rows, DoubleClick, LayerRow, Row};
use serde_json::Value;
use std::collections::HashSet;
use std::rc::Rc;
use swipe::{Col, Swipe};

pub const ROW_H: f32 = 36.0;
const TOOLS_H: f32 = 44.0;
const FOOT_H: f32 = 124.0;
/// In a wide dock: the list's width, and the settings beside it.
const LIST_W: f32 = 520.0;
const FOOT_W: f32 = 340.0;
/// The tallest a section of Properties makes the list, so the sections after it stay in reach.
const SECTION_MAX: f32 = 460.0;

enum Act {
    Pick(String),
    /// A click with Ctrl or Shift on a row (the ids it stands for): adds it to the layers picked together, or picks a run.
    Click(Vec<String>, bool, bool),
    Rename(Node, String),
    /// Both halves of a pair: a new name, shown or hidden, locked or not, split apart, which is on top.
    RenamePair(String, String),
    PairVisible(String, bool),
    PairLocked(String, bool),
    SwapHalves(String),
    Split(String),
    DeletePair(String),
    Visible(String, bool),
    Locked(String, bool),
    Onion(String, bool),
    FolderVisible(String, bool),
    /// What was picked in a folder's menu.
    Folder(String, folder_menu::Pick),
    AddVector(Option<String>),
    AddPixel(Option<String>),
    Duplicate(String),
    Delete(String),
    Move(Node, Node, Drop),
    Step(String, bool),
    Solo(String),
    Opacity(String, f64),
    Blend(String, String),
    Command(&'static str),
    /// Turn one effect on or off for a layer (a row of the menu's Effects list).
    FxToggle(String, &'static str),
    /// Open the Layer window for a layer.
    LayerWindow(String),
    /// A swipe down a button column starts: what follows, until it ends, is one Undo.
    SwipeBegin,
    SwipeEnd,
}

struct Edit {
    node: Node,
    text: String,
    /// Renaming a pair row: the new name goes to both halves.
    pair: bool,
}

struct Menu {
    id: String,
    at: egui::Pos2,
    /// The pass it opened in: a press that opened it can't also be the press that clicks away from it (a quick click brings the press and
    /// the let go in one pass).
    born: u64,
}

pub struct LayersPanel {
    closed: HashSet<String>,
    editing: Option<Edit>,
    drag: Option<Node>,
    menu: Option<Menu>,
    folder_menu: Option<folder_menu::Open>,
    /// The menu open is a pair row's.
    menu_pair: bool,
    /// The Effects list in the menu is unfolded.
    menu_fx: bool,
    hub: Rc<Hub>,
    height: f32,
    /// How tall the picked layer's settings came out last frame, so they always fit, whatever the look and the words.
    foot_need: f32,
    /// Pressing an eye, lock or onion skin button and dragging: every row passed takes the first one's new state.
    swipe: Option<Swipe>,
    swipe_mark: Option<fl_doc::store::GroupMark>,
    /// A button drag that began this frame: its column, the state it sets, the row.
    swipe_start: Option<(Col, bool, String)>,
    /// The layer you draw on as the list last showed it: when it changes (a click on the canvas picked another layer), the list scrolls to it.
    shown_active: Option<String>,
    /// The layers picked together this frame (two or more, else empty), and every layer id as the list shows them, top first.
    picked: Vec<String>,
    order: Vec<String>,
}

impl LayersPanel {
    /// Is this layer one of several picked together?
    fn is_picked(&self, id: &str) -> bool {
        self.picked.iter().any(|p| p == id)
    }

    /// Does an action on this row (or on no row in particular, the empty id of the buttons at the top) act on every layer picked together?
    fn acts_on_picked(&self, id: &str) -> bool {
        !self.picked.is_empty() && (id.is_empty() || self.is_picked(id))
    }

    pub fn new(hub: Rc<Hub>) -> LayersPanel {
        LayersPanel { closed: HashSet::new(), editing: None, drag: None, menu: None, folder_menu: None, menu_pair: false, menu_fx: false, hub, height: 300.0, foot_need: FOOT_H, swipe: None, swipe_mark: None, swipe_start: None, shown_active: None, picked: Vec::new(), order: Vec::new() }
    }
}

impl Panel for LayersPanel {
    fn id(&self) -> &str {
        "layers"
    }
    fn title(&self) -> &str {
        "Layers"
    }
    fn icon(&self) -> &str {
        "layers"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        crate::app::host::structure_panel(ui);
        let pal = cx.pal.clone();
        let s = Skin::new(&pal, cx.look);
        let (doc_rows, active, count) = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let rows = make_rows(doc, &self.closed);
            let n = doc.get("layers").and_then(Value::as_array).map_or(0, Vec::len);
            let picked = fl_doc::layer_picks::picked(doc, st.ui());
            self.picked = if picked.len() > 1 { picked } else { Vec::new() };
            self.order = rows.iter().flat_map(row_ids).collect();
            let active = fl_doc::doc::find_layer(doc, st.ui().active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(Value::as_array).and_then(|l| l.last())).and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string);
            (rows, active, n)
        };
        let natural = TOOLS_H + doc_rows.len() as f32 * ROW_H + self.foot_need + 12.0;
        let want = natural.min(SECTION_MAX);
        if (want - self.height).abs() > 0.5 {
            self.height = want;
            ui.ctx().request_repaint();
        }
        let mut acts: Vec<Act> = Vec::new();
        let full = ui.max_rect();
        // In a wide, short dock the picked layer's settings sit beside the list instead of under it.
        let wide = crate::app::dock::flow::is_wide(full);
        let (main, side) = if wide {
            let lw = LIST_W.min(full.width() * 0.6);
            let fw = FOOT_W.min(full.width() - lw - crate::app::dock::flow::GAP).max(200.0);
            (Rect::from_min_size(full.min, vec2(lw, full.height())), Some(Rect::from_min_size(pos2(full.left() + lw + crate::app::dock::flow::GAP, full.top()), vec2(fw, full.height()))))
        } else {
            (full, None)
        };
        // The buttons at the top, the list that scrolls, and the settings of the picked layer at the bottom (or at the side).
        let tools = Rect::from_min_size(main.min, vec2(main.width(), TOOLS_H));
        let foot_h = if active.is_some() { self.foot_need } else { 0.0 };
        let foot = match side {
            Some(r) => Rect::from_min_size(r.min, vec2(r.width(), foot_h)),
            None => Rect::from_min_max(pos2(main.left(), (main.bottom() - foot_h - 8.0).max(tools.bottom())), pos2(main.right(), (main.bottom() - 8.0).max(tools.bottom()))),
        };
        let list = Rect::from_min_max(pos2(main.left(), tools.bottom()), if side.is_some() { main.max } else { pos2(main.right(), foot.top()) });
        self.tools(ui, cx, s, tools, count, &mut acts);
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(egui::Layout::top_down(egui::Align::Min)));
        list_ui.set_clip_rect(list.intersect(ui.clip_rect()));
        let mut list_ui = list_ui;
        themed_scroll(&mut list_ui, &pal, "layers-scroll", |ui| {
            self.list(ui, cx, s, &doc_rows, active.as_deref(), &mut acts);
        });
        if let Some(id) = &active {
            let mut foot_ui = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::top_down(egui::Align::Min)));
            let need = self.foot(&mut foot_ui, cx, s, foot, id, side.is_some(), &mut acts).max(FOOT_H);
            if (need - self.foot_need).abs() > 0.5 {
                self.foot_need = need;
                ui.ctx().request_repaint();
            }
        }
        self.menu_ui(ui, cx, s, &mut acts);
        self.folder_menu_ui(ui, cx, s, &mut acts);
        ui.allocate_rect(full, Sense::hover());
        self.apply(acts, cx);
    }
}

impl LayersPanel {
    /// The buttons above the list: a new vector, pixel or tile layer, then duplicate, mask and delete.
    fn tools(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, count: usize, acts: &mut Vec<Act>) {
        let p = ui.painter().clone();
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
        let mut x = r.left() + 8.0;
        let y = r.center().y - 14.0;
        let adds = [
            ("add-vector", "vector", "Vector", "New vector layer: smooth drawing you can resize and edit", "layers.addVector"),
            ("add-pixel", "pixel", "Pixel", "New pixel layer: pixel art, one square at a time", "layers.addPixel"),
            ("add-tiles", "tilemap", "Tiles", "New tile layer: paint a game level with tiles from the Tileset panel", "tiles.addLayer"),
        ];
        let words: Vec<_> = adds.iter().map(|a| layout(&p, a.2, font(s.look, 600, s.look.metrics().fs), s.pal.text)).collect();
        // Words while they fit beside the four buttons on the right, icons alone when the panel is narrow.
        let room = r.width() - 16.0 - 4.0 * 32.0 - 8.0;
        let worded = add_buttons_fit(&words.iter().map(|g| g.size().x).collect::<Vec<_>>(), room);
        for ((id, icon, _, tip, cmd), g) in adds.into_iter().zip(words) {
            let w = if worded { 8.0 + 15.0 + 6.0 + g.size().x + 10.0 } else { 28.0 };
            let b = Rect::from_min_size(pos2(x, y), vec2(w, 28.0));
            let resp = ui.interact(b, Id::unique(("layers-tool", id)), Sense::click()).hand();
            p.rect_filled(b, rad, if resp.hovered() { s.pal.hover_bg } else { s.pal.raised });
            p.rect_stroke(b, rad, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            if worded {
                cx.shell.icons_mut().paint_at(ui, icon, pos2(b.left() + 8.0 + 7.5, b.center().y), 15.0, s.pal.text);
                p.galley(pos2(b.left() + 8.0 + 15.0 + 6.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            } else {
                cx.shell.icons_mut().paint_at(ui, icon, b.center(), 15.0, s.pal.text);
            }
            let resp = crate::app::timeline::a11y::button(resp.tip_cmd(cmd, tip), tip);
            if resp.clicked() {
                acts.push(match id {
                    "add-vector" => Act::AddVector(None),
                    "add-pixel" => Act::AddPixel(None),
                    _ => Act::Command("tiles.addLayer"),
                });
            }
            x += w + 6.0;
        }
        // On the right: duplicate, folder, mask, delete.
        let mut rx = r.right() - 8.0;
        for (id, icon, tip, off) in [("delete", "trash", "Delete this layer", count < 2), ("mask", "mask", "Add a mask: a layer above this one that decides where it shows. Paint on it with any tool.", false), ("folder", "folder", crate::app::timeline::layers::FOLDER_TIP, false), ("duplicate", "duplicate", "Duplicate this layer with all its drawings", false)] {
            let b = Rect::from_min_size(pos2(rx - 28.0, y), vec2(28.0, 28.0));
            rx -= 28.0 + 4.0;
            let resp = ui.interact(b, Id::unique(("layers-tool", id)), if off { Sense::hover() } else { Sense::click() });
            let fade = if off { 0.4 } else { 1.0 };
            p.rect_filled(b, rad, if resp.hovered() && !off { s.pal.hover_bg } else { s.pal.raised });
            p.rect_stroke(b, rad, Stroke::new(1.0, with_alpha(s.pal.line, fade)), StrokeKind::Inside);
            cx.shell.icons_mut().paint_at(ui, icon, b.center(), 15.0, with_alpha(s.pal.text, fade));
            let tip = if off { "You need at least one layer".to_string() } else { tip.to_string() };
            let resp = if off { resp.tip(tip.as_str()) } else { resp.tip_cmd(match id { "delete" => "layers.delete", "mask" => "layers.addMask", "folder" => "layers.newFolder", _ => "layers.duplicate" }, tip.as_str()).hand() };
            let resp = crate::app::timeline::a11y::button(resp, tip);
            if resp.clicked() {
                acts.push(match id {
                    "delete" => Act::Delete(String::new()),
                    "mask" => Act::Command("layers.addMask"),
                    "folder" => Act::Command("layers.newFolder"),
                    _ => Act::Duplicate(String::new()),
                });
            }
        }
    }

    fn list(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, doc_rows: &[Row], active: Option<&str>, acts: &mut Vec<Act>) {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, doc_rows.len() as f32 * ROW_H), Sense::hover());
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let released = ui.input(|i| i.pointer.any_released());
        let mut drop_mark: Option<(usize, Drop)> = None;
        // A layer dragged onto another drawing's tab goes into that drawing (the picked ones, when it is one of them).
        let over_tab = match &self.drag {
            Some(Node::Layer(_) | Node::Folder(_)) => crate::app::files::ctl::send_impl::over_tab(ui.ctx(), pointer),
            _ => None,
        };
        if let (Some(tab), Some(node), true) = (over_tab, &self.drag, released) {
            use crate::app::files::ctl::send_impl::{drop_on_tab, Pick};
            match node {
                Node::Layer(id) => {
                    let ids = if self.acts_on_picked(id) { self.picked.clone() } else { vec![id.clone()] };
                    drop_on_tab(ui.ctx(), tab, Pick::Layers(ids));
                }
                Node::Folder(id) => drop_on_tab(ui.ctx(), tab, Pick::Folder(id.clone())),
                _ => {}
            }
        }
        // While a row is being dragged: where it would land, if it can.
        if let (Some(dragged), Some(pt), None) = (self.drag.clone(), pointer, over_tab) {
            if area.contains(pt) || (pt.x >= area.left() && pt.x <= area.right() && pt.y >= area.top() - ROW_H && pt.y <= area.bottom() + ROW_H) {
                let y = (pt.y - area.top()).clamp(0.0, doc_rows.len() as f32 * ROW_H - 0.01);
                let i = (y / ROW_H) as usize;
                let frac = (y - i as f32 * ROW_H) / ROW_H;
                let (target, at) = drop_at(&doc_rows[i], frac);
                let mut probe = cx.store.borrow().doc().clone();
                if fx::move_node(&mut probe, &dragged, &target, at) {
                    drop_mark = Some((i, at));
                    if released {
                        acts.push(Act::Move(dragged, target, at));
                    }
                }
            }
        }
        if released {
            self.drag = None;
        }
        // A swipe under way: set every row the pointer has passed since last frame, or end it when the button is let go.
        if let Some(sw) = self.swipe.as_mut() {
            if ui.input(|i| i.pointer.primary_down()) {
                if let Some(pt) = ui.input(|i| i.pointer.latest_pos()) {
                    let at = swipe::row_at(pt.y - area.top(), ROW_H, doc_rows.len());
                    for i in sw.pass(at, &swipe::slots(doc_rows, sw.col)) {
                        acts.push(set_act(&doc_rows[i], sw.col, sw.on));
                    }
                }
                ui.ctx().request_repaint();
            } else {
                acts.push(Act::SwipeEnd);
            }
        }
        for (i, row) in doc_rows.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2(0.0, i as f32 * ROW_H), vec2(w, ROW_H));
            if !ui.is_rect_visible(r) {
                continue;
            }
            match row {
                Row::Layer(l) if l.half.is_some() => self.pair_row(ui, cx, s, r, l, active, acts),
                Row::Layer(l) => self.layer_row(ui, cx, s, r, l, active == Some(l.id.as_str()), acts),
                Row::Folder { .. } => self.folder_row(ui, cx, s, r, row, acts),
            }
        }
        // The layer you draw on changed from somewhere else: bring its row into view (no scroll when it already shows).
        if active.map(str::to_string) != self.shown_active {
            self.shown_active = active.map(str::to_string);
            if let Some(i) = active.and_then(|a| row_of(doc_rows, a)) {
                ui.scroll_to_rect(Rect::from_min_size(area.min + vec2(0.0, i as f32 * ROW_H), vec2(w, ROW_H)), None);
            }
        }
        if let Some((col, on, id)) = self.swipe_start.take() {
            if let Some(i) = doc_rows.iter().position(|r| swipe::row_id(r) == id) {
                acts.push(Act::SwipeBegin);
                acts.push(set_act(&doc_rows[i], col, on));
                self.swipe = Some(Swipe::new(col, on, i, &id));
            }
        }
        // The mark where a drop would land.
        if let Some((i, at)) = drop_mark {
            let r = Rect::from_min_size(area.min + vec2(0.0, i as f32 * ROW_H), vec2(w, ROW_H));
            let p = ui.painter();
            match at {
                Drop::Above => {
                    p.rect_filled(Rect::from_min_size(pos2(r.left(), r.top() - 1.0), vec2(w, 3.0)), 0.0, s.pal.chosen_bg);
                }
                Drop::Below => {
                    p.rect_filled(Rect::from_min_size(pos2(r.left(), r.bottom() - 2.0), vec2(w, 3.0)), 0.0, s.pal.chosen_bg);
                }
                Drop::Into | Drop::IntoBottom => {
                    p.rect_stroke(r.shrink(1.0), 4.0, Stroke::new(2.0, s.pal.chosen_bg), StrokeKind::Inside);
                }
            }
        }
        if self.drag.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// The row's left edge work: the lines for the folders it is inside, the grip. Returns where the badge starts.
    fn paint_ground(&self, p: &egui::Painter, s: Skin, r: Rect, fill: Color32, depth: usize) -> f32 {
        p.rect_filled(r, 0.0, fill);
        p.line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, s.pal.line_soft));
        for k in 0..depth {
            p.rect_filled(Rect::from_min_size(pos2(r.left() + 8.0 + indent(k), r.top()), vec2(2.0, r.height())), 0.0, with_alpha(s.pal.accent, 0.55));
        }
        r.left() + 2.0 + indent(depth)
    }

    #[allow(clippy::too_many_arguments)]
    fn layer_row(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, l: &LayerRow, active: bool, acts: &mut Vec<Act>) {
        let p = ui.painter().clone();
        let id = Id::unique(("layer-row", l.id.as_str()));
        let resp = ui.interact(r, id, Sense::click_and_drag());
        let with = self.is_picked(&l.id);
        let fill = if active || with || resp.hovered() { s.pal.hover_bg } else { s.pal.panel };
        let mut x = self.paint_ground(&p, s, r, fill, l.depth);
        if active {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, s.pal.chosen_bg);
        } else if with {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, s.pal.chosen_bg.gamma_multiply(0.45));
        }
        let cy = r.center().y;
        let dim = if l.visible { 1.0 } else { 0.5 };
        // The grip to drag by, the picture and the name.
        cx.shell.icons_mut().paint_at(ui, "grip", pos2(x + 6.0 + 4.0, cy), 12.0, s.pal.faint);
        x += 12.0 + 4.0 + 4.0;
        let badge = if l.kind == "pixel" { s.pal.mint } else { s.pal.sky };
        p.circle_filled(pos2(x + 10.0, cy), 10.0, with_alpha(badge, 0.30 * dim));
        let icon = match (l.kind.as_str(), l.rig) {
            ("pixel", _) => "pixel",
            ("tilemap", _) => "tilemap",
            ("camera", _) => "camera",
            (_, true) => "bone",
            _ => "vector",
        };
        cx.shell.icons_mut().paint_at(ui, icon, pos2(x + 10.0, cy), 13.0, with_alpha(s.pal.text, dim));
        x += 20.0 + 6.0;
        // The buttons at the right: the menu, the onion skin, the lock and the eye.
        let pitch = 28.0;
        let mut bx = r.right() - 10.0 - 8.0;
        let mut names_right = bx - pitch * 3.0 - 6.0;
        let more = Rect::from_center_size(pos2(bx, cy), vec2(24.0, 24.0));
        let (mut menu_open, mut hit_button) = (false, false);
        if active || resp.hovered() || self.menu.as_ref().is_some_and(|m| m.id == l.id) {
            let r2 = ui.interact(more, Id::unique(("layer-more", l.id.as_str())), Sense::click()).hand();
            if r2.hovered() {
                p.rect_filled(more, 4.0, s.pal.hover_bg);
            }
            for dx in [-5.0, 0.0, 5.0] {
                p.circle_filled(pos2(more.center().x + dx, cy), 1.5, s.pal.muted);
            }
            let r2 = crate::app::timeline::a11y::button(r2.tip("More about this layer: rename, duplicate, move, solo..."), "More about this layer: rename, duplicate, move, solo...");
            if r2.clicked() {
                menu_open = true;
            }
            hit_button |= r2.hovered();
        }
        bx -= pitch;
        let mut button = |ui: &mut Ui, cx: &mut PanelCx<'_>, bx: f32, icon: &str, on: bool, tip: &str, key: &str| -> egui::Response {
            let b = Rect::from_center_size(pos2(bx, cy), vec2(24.0, 24.0));
            let rs = ui.interact(b, Id::unique((key, l.id.as_str())), Sense::click_and_drag()).hand();
            if rs.hovered() {
                ui.painter().rect_filled(b, 4.0, s.pal.hover_bg);
            }
            cx.shell.icons_mut().paint_at(ui, icon, b.center(), 15.0, if on { s.pal.text } else { s.pal.faint });
            hit_button |= rs.hovered();
            crate::app::timeline::a11y::button(rs.tip(tip), tip)
        };
        // Click to flip one; press and drag up or down to set every row passed the same way.
        let rs = button(ui, cx, bx, "onion", l.onion, if l.onion { "Leave this layer out of the onion skin (drag across rows for more)" } else { "Show this layer in the onion skin (drag across rows for more)" }, "layer-onion");
        if rs.clicked() {
            acts.push(Act::Onion(l.id.clone(), !l.onion));
        }
        if rs.drag_started() {
            self.swipe_start = Some((Col::Onion, !l.onion, l.id.clone()));
        }
        bx -= pitch;
        let rs = button(ui, cx, bx, if l.locked { "lock" } else { "unlock" }, l.locked, if l.locked { "Unlock layer (drag across rows for more)" } else { "Lock layer (protect it from changes; drag across rows for more)" }, "layer-lock");
        if rs.clicked() {
            acts.push(Act::Locked(l.id.clone(), !l.locked));
        }
        if rs.drag_started() {
            self.swipe_start = Some((Col::Lock, !l.locked, l.id.clone()));
        }
        bx -= pitch;
        let rs = button(ui, cx, bx, if l.visible { "eye" } else { "eye-off" }, l.visible, if l.visible { "Hide layer (drag across rows for more)" } else { "Show layer (drag across rows for more)" }, "layer-eye");
        if rs.clicked() {
            acts.push(Act::Visible(l.id.clone(), !l.visible));
        }
        if rs.drag_started() {
            self.swipe_start = Some((Col::Eye, !l.visible, l.id.clone()));
        }
        let _ = &mut names_right;
        // What it is for others: a mask, or clipped to the layer below.
        let mut tag = String::new();
        if let Some(mode) = &l.mask {
            tag = if mode == "hide" { "Mask: hides where it is painted".into() } else { "Mask: shows only where it is painted".into() };
        } else if l.clip {
            tag = "Clipped to the layer below".into();
        }
        let mark_w = if tag.is_empty() { 0.0 } else { 20.0 };
        // The name, or the box it is being renamed in.
        let name_r = Rect::from_min_max(pos2(x, r.top() + 4.0), pos2(names_right - mark_w, r.bottom() - 4.0));
        let renaming = self.editing.as_ref().is_some_and(|e| matches!(&e.node, Node::Layer(i) if *i == l.id));
        let mut name_hit: Option<Rect> = None;
        if renaming {
            self.rename_box(ui, s, name_r, acts);
        } else {
            let ink = with_alpha(s.pal.text, dim);
            let mut job = egui::text::LayoutJob::simple_singleline(l.name.clone(), font(s.look, 600, s.look.metrics().fs), ink);
            if l.reference {
                job.sections[0].format.italics = true;
            }
            job.wrap = egui::text::TextWrapping { max_width: name_r.width().max(10.0), max_rows: 1, break_anywhere: false, overflow_character: Some('…') };
            let g = p.layout_job(job);
            p.galley(pos2(name_r.left(), cy - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
            name_hit = Some(Rect::from_min_size(pos2(name_r.left(), cy - g.size().y / 2.0), g.size()).expand2(vec2(4.0, 3.0)));
            if !tag.is_empty() {
                let at = pos2(name_r.left() + g.size().x.min(name_r.width()) + 6.0 + 7.0, cy);
                cx.shell.icons_mut().paint_at(ui, "mask", at, 13.0, s.pal.muted);
                let tr = Rect::from_center_size(at, vec2(16.0, 16.0));
                ui.interact(tr, Id::unique(("layer-tag", l.id.as_str())), Sense::hover()).tip(tag);
            }
            let _ = layout_fit;
        }
        // Clicking the row picks the layer; double-clicking the name renames it and double-clicking the rest of the row opens the Layer window;
        // dragging moves it.
        if !hit_button && !renaming {
            if resp.double_clicked() {
                match double_click_goes(name_hit, ui.input(|i| i.pointer.interact_pos())) {
                    DoubleClick::Rename => self.editing = Some(Edit { node: Node::Layer(l.id.clone()), text: l.name.clone(), pair: false }),
                    DoubleClick::Window => acts.push(Act::LayerWindow(l.id.clone())),
                }
                acts.push(Act::Pick(l.id.clone()));
            } else if resp.clicked() {
                acts.push(click_act(ui, vec![l.id.clone()]));
            }
            if resp.drag_started() {
                self.drag = Some(Node::Layer(l.id.clone()));
                // Dragging one of the layers picked together carries them all, so they stay picked.
                if !self.is_picked(&l.id) {
                    acts.push(Act::Pick(l.id.clone()));
                }
            }
            if resp.secondary_clicked() {
                menu_open = true;
            }
        }
        if menu_open {
            self.menu_pair = false;
            self.menu = Some(Menu { id: l.id.clone(), at: ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.right_bottom()), born: ui.ctx().cumulative_pass_nr() });
            // The menu is drawn next frame: ask for it now, so it shows without waiting for the pointer to move.
            ui.ctx().request_repaint();
        }
    }

    /// A pair as one row (`PairRow`): its name, a chip for each half (pixels, then vectors, lit when it is the layer you draw on), and the eye and
    /// padlock for both. Click the row to stay on the half you are on, else go to the top one; right-click a chip for that half's own menu.
    #[allow(clippy::too_many_arguments)]
    fn pair_row(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, l: &LayerRow, active_id: Option<&str>, acts: &mut Vec<Act>) {
        let Some(other) = l.half.as_deref() else { return };
        let p = ui.painter().clone();
        let drawing_on = active_id == Some(l.id.as_str()) || active_id == Some(other.id.as_str());
        let active = drawing_on || self.is_picked(&l.id) || self.is_picked(&other.id);
        let resp = ui.interact(r, Id::unique(("pair-row", l.id.as_str())), Sense::click_and_drag());
        let fill = if active || resp.hovered() { s.pal.hover_bg } else { s.pal.panel };
        let mut x = self.paint_ground(&p, s, r, fill, l.depth);
        if active {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, s.pal.chosen_bg);
        }
        let cy = r.center().y;
        let both = [l, other];
        let hidden_n = both.iter().filter(|h| !h.visible).count();
        let locked_n = both.iter().filter(|h| h.locked).count();
        let dim = if hidden_n == 2 { 0.5 } else { 1.0 };
        cx.shell.icons_mut().paint_at(ui, "grip", pos2(x + 6.0 + 4.0, cy), 12.0, s.pal.faint);
        x += 12.0 + 4.0 + 4.0;
        // The badge for a pair: both kinds in one round mark.
        p.circle_filled(pos2(x + 10.0, cy), 10.0, with_alpha(mix(s.pal.mint, s.pal.sky, 0.5), 0.34 * dim));
        cx.shell.icons_mut().paint_at(ui, "pixel", pos2(x + 6.5, cy + 2.5), 9.0, with_alpha(s.pal.text, dim));
        cx.shell.icons_mut().paint_at(ui, "vector", pos2(x + 13.5, cy - 2.5), 9.0, with_alpha(s.pal.text, dim));
        ui.interact(Rect::from_center_size(pos2(x + 10.0, cy), vec2(20.0, 20.0)), Id::unique(("pair-mark", l.id.as_str())), Sense::hover()).tip("A pair: a vector layer and a pixel layer that share their frames");
        x += 20.0 + 6.0;
        // The buttons at the right: the menu, the padlock and the eye, each for both.
        let pitch = 28.0;
        let mut bx = r.right() - 10.0 - 8.0;
        let more = Rect::from_center_size(pos2(bx, cy), vec2(24.0, 24.0));
        let (mut menu_open, mut hit_button) = (false, false);
        if active || resp.hovered() || self.menu.as_ref().is_some_and(|m| m.id == l.id) {
            let r2 = ui.interact(more, Id::unique(("pair-more", l.id.as_str())), Sense::click()).hand();
            if r2.hovered() {
                p.rect_filled(more, 4.0, s.pal.hover_bg);
            }
            for dx in [-5.0, 0.0, 5.0] {
                p.circle_filled(pos2(more.center().x + dx, cy), 1.5, s.pal.muted);
            }
            let words = "More: either half, split the pair, move up or down, duplicate, delete";
            let r2 = crate::app::timeline::a11y::button(r2.tip(words), words);
            if r2.clicked() {
                menu_open = true;
            }
            hit_button |= r2.hovered();
        }
        bx -= pitch;
        let mut button = |ui: &mut Ui, cx: &mut PanelCx<'_>, bx: f32, icon: &str, on: bool, tip: &str, key: &str| -> egui::Response {
            let b = Rect::from_center_size(pos2(bx, cy), vec2(24.0, 24.0));
            let rs = ui.interact(b, Id::unique((key, l.id.as_str())), Sense::click_and_drag()).hand();
            if rs.hovered() {
                ui.painter().rect_filled(b, 4.0, s.pal.hover_bg);
            }
            cx.shell.icons_mut().paint_at(ui, icon, b.center(), 15.0, if on { s.pal.text } else { s.pal.faint });
            hit_button |= rs.hovered();
            crate::app::timeline::a11y::button(rs.tip(tip), tip)
        };
        let lock_word = match locked_n {
            2 => "Unlock both layers",
            1 => "Lock both layers",
            _ => "Lock both layers so they can not be changed by accident",
        };
        let rs = button(ui, cx, bx, if locked_n > 0 { "lock" } else { "unlock" }, locked_n > 0, lock_word, "pair-lock");
        if rs.clicked() {
            acts.push(Act::PairLocked(l.id.clone(), locked_n < 2));
        }
        if rs.drag_started() {
            self.swipe_start = Some((Col::Lock, locked_n < 2, l.id.clone()));
        }
        bx -= pitch;
        let eye_word = match hidden_n {
            2 => "Show both layers",
            1 => "Show the hidden half",
            _ => "Hide both layers",
        };
        let rs = button(ui, cx, bx, if hidden_n == 2 { "eye-off" } else { "eye" }, hidden_n < 2, eye_word, "pair-eye");
        if rs.clicked() {
            acts.push(Act::PairVisible(l.id.clone(), hidden_n > 0));
        }
        if rs.drag_started() {
            self.swipe_start = Some((Col::Eye, hidden_n > 0, l.id.clone()));
        }
        let names_right = bx - pitch * 0.0 - 16.0;
        // The two chips, Pixels then Vectors.
        let halves = if l.kind == "pixel" { [l, other] } else { [other, l] };
        let chip_w = 26.0;
        let chips_w = chip_w * 2.0 + 4.0;
        let chips_left = (names_right - chips_w).max(x + 40.0);
        for (i, h) in halves.iter().enumerate() {
            let c = Rect::from_min_size(pos2(chips_left + i as f32 * (chip_w + 4.0), cy - 11.0), vec2(chip_w, 22.0));
            let on = active_id == Some(h.id.as_str());
            let rs = ui.interact(c, Id::unique(("pair-chip", h.id.as_str())), Sense::click()).hand();
            let ink = if h.kind == "pixel" { s.pal.mint } else { s.pal.sky };
            let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
            p.rect_filled(c, rad, if on { with_alpha(ink, 0.34) } else if rs.hovered() { s.pal.hover_bg } else { s.pal.raised });
            p.rect_stroke(c, rad, Stroke::new(if on { 2.0 } else { 1.0 }, if on { ink } else { s.pal.line }), StrokeKind::Inside);
            cx.shell.icons_mut().paint_at(ui, &h.kind, pos2(c.center().x, c.center().y), 13.0, with_alpha(s.pal.text, if h.visible { 1.0 } else { 0.4 }));
            if h.locked {
                cx.shell.icons_mut().paint_at(ui, "lock", pos2(c.right() - 5.0, c.bottom() - 5.0), 9.0, s.pal.text);
            }
            if !h.visible {
                p.line_segment([pos2(c.left() + 4.0, c.bottom() - 4.0), pos2(c.right() - 4.0, c.top() + 4.0)], Stroke::new(1.5, s.pal.muted));
            }
            let state = format!("{}{}", if h.visible { "" } else { ", hidden" }, if h.locked { ", locked" } else { "" });
            let word = if h.kind == "pixel" { "Pixels" } else { "Vectors" };
            let tip = format!("{word} half: \"{}\"{state}. {} Right-click for hide, lock and more.", h.name, if on { "You are drawing on it." } else { "Click to draw on it." });
            let rs = crate::app::timeline::a11y::button(rs.tip(tip.as_str()), tip.as_str());
            hit_button |= rs.hovered();
            if rs.clicked() {
                acts.push(Act::Pick(h.id.clone()));
            }
            if rs.secondary_clicked() {
                self.menu_pair = false;
                self.menu = Some(Menu { id: h.id.clone(), at: ui.input(|i| i.pointer.interact_pos()).unwrap_or(c.right_bottom()), born: ui.ctx().cumulative_pass_nr() });
                ui.ctx().request_repaint();
            }
        }
        // The name, or the box it is being renamed in.
        let pair = pair_name(&l.name);
        let name_r = Rect::from_min_max(pos2(x, r.top() + 4.0), pos2((chips_left - 6.0).max(x + 20.0), r.bottom() - 4.0));
        let renaming = self.editing.as_ref().is_some_and(|e| matches!(&e.node, Node::Layer(i) if *i == l.id));
        let mut name_hit: Option<Rect> = None;
        if renaming {
            self.rename_box(ui, s, name_r, acts);
        } else {
            let mut job = egui::text::LayoutJob::simple_singleline(pair.clone(), font(s.look, 800, s.look.metrics().fs), with_alpha(s.pal.text, dim));
            job.wrap = egui::text::TextWrapping { max_width: name_r.width().max(10.0), max_rows: 1, break_anywhere: false, overflow_character: Some('\u{2026}') };
            let g = p.layout_job(job);
            name_hit = Some(Rect::from_min_size(pos2(name_r.left(), cy - g.size().y / 2.0), g.size()).expand2(vec2(4.0, 3.0)));
            p.galley(pos2(name_r.left(), cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        if !hit_button && !renaming {
            if resp.double_clicked() {
                match double_click_goes(name_hit, ui.input(|i| i.pointer.interact_pos())) {
                    DoubleClick::Rename => self.editing = Some(Edit { node: Node::Layer(l.id.clone()), text: pair, pair: true }),
                    DoubleClick::Window => acts.push(Act::LayerWindow(l.id.clone())),
                }
                acts.push(Act::Pick(l.id.clone()));
            } else if resp.clicked() {
                let mut both = vec![l.id.clone()];
                both.extend(l.half.as_deref().map(|h| h.id.clone()));
                if modifiers_held(ui) {
                    acts.push(click_act(ui, both));
                } else if !drawing_on || !self.picked.is_empty() {
                    // Stay on the half you are on, else go to the top one.
                    acts.push(Act::Pick(if drawing_on { active_id.unwrap_or(&l.id).to_string() } else { l.id.clone() }));
                }
            }
            if resp.drag_started() {
                self.drag = Some(Node::Layer(l.id.clone()));
                if !self.is_picked(&l.id) {
                    acts.push(Act::Pick(l.id.clone()));
                }
            }
            if resp.secondary_clicked() {
                menu_open = true;
            }
        }
        if menu_open {
            self.menu_pair = true;
            self.menu = Some(Menu { id: l.id.clone(), at: ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.right_bottom()), born: ui.ctx().cumulative_pass_nr() });
            ui.ctx().request_repaint();
        }
    }

    fn folder_row(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, row: &Row, acts: &mut Vec<Act>) {
        let Row::Folder { id, name, depth, open, visible } = row else { return };
        let p = ui.painter().clone();
        let rid = Id::unique(("folder-row", id.as_str()));
        let resp = ui.interact(r, rid, Sense::click_and_drag());
        let tint = mix(s.pal.accent, s.pal.panel, 0.12);
        let fill = if resp.hovered() { mix(s.pal.accent, s.pal.panel, 0.18) } else { tint };
        let mut x = self.paint_ground(&p, s, r, fill, *depth);
        let cy = r.center().y;
        let dim = if *visible { 1.0 } else { 0.5 };
        // The twisty, the folder and its name.
        let tw = Rect::from_center_size(pos2(x + 12.0, cy), vec2(22.0, 22.0));
        let rt = ui.interact(tw, Id::unique(("folder-twisty", id.as_str())), Sense::click()).hand();
        if rt.hovered() {
            p.rect_filled(tw, 4.0, s.pal.hover_bg);
        }
        cx.shell.icons_mut().paint_at(ui, if *open { "chevron-down" } else { "chevron-right" }, tw.center(), 13.0, s.pal.muted);
        let mut hit_button = rt.hovered();
        if rt.tip(if *open { "Close this folder" } else { "Open this folder" }).clicked() {
            if !self.closed.remove(id) {
                self.closed.insert(id.clone());
            }
        }
        x += 26.0;
        cx.shell.icons_mut().paint_at(ui, "folder", pos2(x + 8.0, cy), 15.0, with_alpha(s.pal.text, dim));
        x += 16.0 + 6.0;
        let eye = Rect::from_center_size(pos2(r.right() - 18.0 - 28.0, cy), vec2(24.0, 24.0));
        let re = ui.interact(eye, Id::unique(("folder-eye", id.as_str())), Sense::click_and_drag()).hand();
        if re.hovered() {
            p.rect_filled(eye, 4.0, s.pal.hover_bg);
        }
        cx.shell.icons_mut().paint_at(ui, if *visible { "eye" } else { "eye-off" }, eye.center(), 15.0, if *visible { s.pal.text } else { s.pal.faint });
        hit_button |= re.hovered();
        if re.drag_started() {
            self.swipe_start = Some((Col::Eye, !*visible, id.clone()));
        }
        if re.tip(if *visible { "Hide folder" } else { "Show folder" }).clicked() {
            acts.push(Act::FolderVisible(id.clone(), !*visible));
        }
        let name_r = Rect::from_min_max(pos2(x, r.top() + 4.0), pos2(eye.left() - 6.0, r.bottom() - 4.0));
        let renaming = self.editing.as_ref().is_some_and(|e| matches!(&e.node, Node::Folder(i) if i == id));
        if renaming {
            self.rename_box(ui, s, name_r, acts);
        } else {
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font(s.look, 800, s.look.metrics().fs), with_alpha(s.pal.text, dim));
            job.wrap = egui::text::TextWrapping { max_width: name_r.width().max(10.0), max_rows: 1, break_anywhere: false, overflow_character: Some('…') };
            let g = p.layout_job(job);
            p.galley(pos2(name_r.left(), cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        if !hit_button && !renaming {
            if resp.double_clicked() {
                self.editing = Some(Edit { node: Node::Folder(id.clone()), text: name.clone(), pair: false });
            } else if resp.clicked() {
                if !self.closed.remove(id) {
                    self.closed.insert(id.clone());
                }
            }
            if resp.drag_started() {
                self.drag = Some(Node::Folder(id.clone()));
            }
            if resp.secondary_clicked() {
                self.menu = None;
                self.folder_menu = Some(folder_menu::Open::here(ui, id, r));
            }
        }
    }

    /// The name box a rename happens in: Enter keeps it, Escape (or clicking away empty) leaves the name as it was.
    fn rename_box(&mut self, ui: &mut Ui, s: Skin, r: Rect, acts: &mut Vec<Act>) {
        let Some(e) = self.editing.as_mut() else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let resp = controls::text_box(&mut child, s, Id::unique("layers-rename"), &mut e.text, r.width(), false, false, true);
        crate::app::controls::focus_when_opened(&child, &resp);
        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if esc || (!enter && resp.lost_focus() && !crate::app::controls::away_keeps()) {
            self.editing = None;
        } else if enter || resp.lost_focus() {
            let (node, text) = (e.node.clone(), e.text.clone());
            match (&node, e.pair) {
                (Node::Layer(id), true) => acts.push(Act::RenamePair(id.clone(), text)),
                _ => acts.push(Act::Rename(node, text)),
            }
            self.editing = None;
        }
    }

    /// How see-through the picked layer is and how it blends with what is under it.
    fn foot(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, id: &str, beside: bool, acts: &mut Vec<Act>) -> f32 {
        let (opacity, blend) = {
            let st = cx.store.borrow();
            let l = fl_doc::doc::find_layer(st.doc(), Some(id));
            (l.and_then(|l| l.get("opacity")).and_then(Value::as_f64).unwrap_or(1.0), l.and_then(|l| l.get("blend")).and_then(Value::as_str).unwrap_or("normal").to_string())
        };
        if !beside {
            ui.painter().line_segment([pos2(r.left(), r.top() + 0.5), pos2(r.right(), r.top() + 0.5)], Stroke::new(1.0, s.pal.line_soft));
        }
        let inner = if beside { r } else { r.shrink2(vec2(12.0, 0.0)) };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.add_space(8.0);
        let pct = (opacity * 100.0 + 0.5).floor();
        let o = slider(&mut child, s, "layer-opacity", "See-through", pct, &SliderSpec::new(0.0, 100.0), &format!("{}%", pct as i64), true);
        if let Some(v) = o.value {
            acts.push(Act::Opacity(id.to_string(), v / 100.0));
        }
        child.add_space(6.0);
        controls::head(&mut child, s, "Blend", None);
        child.add_space(3.0);
        let h = select_height(s.look);
        let (br, _) = child.allocate_exact_size(vec2(child.available_width(), h), Sense::hover());
        let labels: Vec<&str> = BLEND_MODES.iter().map(|b| b.1).collect();
        let at = BLEND_MODES.iter().position(|b| b.0 == blend).unwrap_or(0);
        if let Some(i) = select(&mut child, s.look, s.pal, &Select { id: Id::unique("layer-blend"), labels: &labels, selected: at, enabled: true }, br) {
            acts.push(Act::Blend(id.to_string(), BLEND_MODES[i].0.to_string()));
        }
        // What it all came to, with room under the last box.
        child.min_rect().bottom() - r.top() + 10.0
    }

    /// The menu a right-click on a folder opens.
    fn folder_menu_ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>) {
        use folder_menu::{Facts, Pick};
        let Some(m) = &self.folder_menu else { return };
        let facts = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let Some(folder) = doc.get("folders").and_then(|f| f.get(&m.id)) else {
                self.folder_menu = None;
                return;
            };
            let node = Node::Folder(m.id.clone());
            let can = |f: &dyn Fn(&mut Value) -> bool| f(&mut doc.clone());
            let n = fl_doc::folders::layers_under(doc, &m.id).len();
            Facts {
                name: folder.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                holds: format!("{n} layer{}", if n == 1 { "" } else { "s" }),
                things: "layers",
                open: !self.closed.contains(&m.id),
                can_nest: can(&|d| fx::nest_node(d, &node)),
                can_out: folder.get("parent").and_then(Value::as_str).is_some_and(|p| !p.is_empty()),
                can_up: can(&|d| fx::step_node(d, &node, true)),
                can_down: can(&|d| fx::step_node(d, &node, false)),
                export: true,
            }
        };
        let (picked, done) = folder_menu::show(ui, s, m, &facts);
        let id = m.id.clone();
        match picked {
            Some(Pick::Rename) => self.editing = Some(Edit { node: Node::Folder(id), text: facts.name, pair: false }),
            Some(Pick::Fold) => {
                if !self.closed.remove(&id) {
                    self.closed.insert(id);
                }
            }
            Some(p) => acts.push(Act::Folder(id, p)),
            None => {}
        }
        if done {
            self.folder_menu = None;
        }
    }

    /// The menu a right-click or the dots open.
    fn menu_ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>) {
        let Some(m) = &self.menu else { return };
        let (id, at, born) = (m.id.clone(), m.at, m.born);
        crate::app::shell::mark_row_menu(ui.ctx());
        let pair_menu = self.menu_pair;
        // A pair row's menu acts on both halves; its numbers come from the two layers.
        let (pair_hidden, pair_locked, pair_low) = {
            let st = cx.store.borrow();
            let ls = st.doc().get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
            let me = ls.iter().position(|l| l.get("id").and_then(Value::as_str) == Some(id.as_str()));
            let other = me.and_then(|i| fl_doc::settle::pairs::pair_of(&ls, &ls[i]).and_then(|o| ls.iter().position(|l| l.get("id") == o.get("id"))));
            match (me, other) {
                (Some(a), Some(b)) => {
                    let (la, lb) = (&ls[a], &ls[b]);
                    let vis = |l: &Value| l.get("visible").and_then(Value::as_bool).unwrap_or(false);
                    let lck = |l: &Value| l.get("locked").and_then(Value::as_bool).unwrap_or(false);
                    (!vis(la) && !vis(lb), lck(la) && lck(lb), a.min(b))
                }
                _ => (false, false, 0),
            }
        };
        let (name, visible, locked, onion, solo, total, index, fx_layer) = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let ls = doc.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
            let Some(i) = ls.iter().position(|l| l.get("id").and_then(Value::as_str) == Some(id.as_str())) else {
                self.menu = None;
                return;
            };
            let l = &ls[i];
            (l.get("name").and_then(Value::as_str).unwrap_or("").to_string(), l.get("visible").and_then(Value::as_bool).unwrap_or(false), l.get("locked").and_then(Value::as_bool).unwrap_or(false), l.get("onion").and_then(Value::as_bool) != Some(false), is_solo(doc, &id), ls.len(), i, l.clone())
        };
        let fx_rows = crate::app::effects::menu::rows(&fx_layer);
        let fx_head = crate::app::effects::menu::heading(&fx_layer);
        let in_folder = fx_layer.get("folder").and_then(Value::as_str).is_some_and(|f| !f.is_empty());
        let folder_word = if in_folder { "Put in a new folder inside this one" } else { "Put in a new folder" };
        let can_nest = fx::nest_node(&mut cx.store.borrow().doc().clone(), &Node::Layer(id.clone()));
        // A right-click on one of several picked layers: the menu acts on them all.
        let several = self.picked.len() > 1 && self.is_picked(&id);
        let n = self.picked.len();
        // Its heading says what it acts on.
        let name = if several { format!("{n} layers picked") } else { name };
        let mut items: Vec<(&str, String, bool, bool)> = if several {
            let (any_shown, all_locked) = {
                let st = cx.store.borrow();
                let doc = st.doc();
                let on = |k: &str| self.picked.iter().filter_map(|p| fl_doc::doc::find_layer(doc, Some(p))).map(|l| l.get(k).and_then(Value::as_bool).unwrap_or(false)).collect::<Vec<_>>();
                (on("visible").iter().any(|v| *v), on("locked").iter().all(|v| *v))
            };
            vec![
                ("merge", format!("Merge {n} layers"), true, false),
                ("duplicate", format!("Duplicate {n} layers"), true, false),
                ("send", format!("Copy {n} layers to another drawing..."), true, false),
                ("export", format!("Export {n} layers..."), true, false),
                ("delete", format!("Delete {n} layers"), total > n, true),
                ("-", String::new(), true, false),
                ("up", format!("Bring {n} layers forward (move up)"), true, false),
                ("down", format!("Send {n} layers backward (move down)"), true, false),
                ("folder", format!("Put {n} layers in a new folder"), true, false),
                ("-", String::new(), true, false),
                ("visible", if any_shown { format!("Hide {n} layers") } else { format!("Show {n} layers") }, true, false),
                ("locked", if all_locked { format!("Unlock {n} layers") } else { format!("Lock {n} layers") }, true, false),
                ("onion", if onion { format!("Leave {n} layers out of the onion skin") } else { format!("Show {n} layers in the onion skin") }, true, false),
            ]
        } else if pair_menu {
            vec![
                ("rename", "Rename the pair".into(), true, false),
                ("duplicate", "Duplicate the pair".into(), true, false),
                ("delete-pair", "Delete both halves".into(), total >= 3, true),
                ("-", String::new(), true, false),
                ("up", "Bring forward (move up)".into(), index + 1 < total, false),
                ("down", "Send backward (move down)".into(), pair_low > 0, false),
                ("folder", folder_word.into(), true, false),
                ("swap", "Swap which half is on top".into(), true, false),
                ("-", String::new(), true, false),
                ("pair-visible", if pair_hidden { "Show both halves".into() } else { "Hide both halves".into() }, true, false),
                ("pair-locked", if pair_locked { "Unlock both halves".into() } else { "Lock both halves".into() }, true, false),
                ("split", "Split the pair into two layers".into(), true, false),
            ]
        } else {
            vec![
            ("rename", "Rename".into(), true, false),
            ("duplicate", "Duplicate".into(), true, false),
            ("delete", "Delete".into(), total >= 2, true),
            ("merge-down", "Merge down".into(), index > 0, false),
            ("send", "Copy to another drawing...".into(), true, false),
            ("export", "Export this layer...".into(), true, false),
            ("-", String::new(), true, false),
            ("up", "Bring forward (move up)".into(), index + 1 < total, false),
            ("down", "Send backward (move down)".into(), index > 0, false),
            ("-", String::new(), true, false),
            ("folder", folder_word.into(), true, false),
            ("into-folder", "Put in the folder next to it".into(), can_nest, false),
            ("out-folder", "Take out of its folder".into(), in_folder, false),
            ("-", String::new(), true, false),
            ("visible", if visible { "Hide layer".into() } else { "Show layer".into() }, true, false),
            ("locked", if locked { "Unlock layer".into() } else { "Lock layer (protect it from changes)".into() }, true, false),
            ("onion", if onion { "Leave out of the onion skin".into() } else { "Show in the onion skin".into() }, true, false),
            ("solo", if solo { "Show the other layers again".into() } else { "Show only this layer (solo)".into() }, true, false),
            ("-", String::new(), true, false),
            ("fx-head", fx_head.clone(), true, false),
            ("fx-edit", "Edit effects...".into(), true, false),
            ("-", String::new(), true, false),
            ("addv", "Add a vector layer above".into(), true, false),
            ("addp", "Add a pixel layer above".into(), true, false),
            ("addt", "Add a tile layer above".into(), true, false),
            ]
        };
        // The Effects list, unfolded under its heading: one row for each effect, ticked when it is on.
        if self.menu_fx && !pair_menu {
            if let Some(at) = items.iter().position(|i| i.0 == "fx-head") {
                let rows = fx_rows.iter().map(|(info, st)| (info.kind, if *st == crate::app::effects::menu::State::Paused { format!("{} (off for now)", info.label) } else { info.label.to_string() }, true, false));
                let tail = items.split_off(at + 1);
                items.extend(rows);
                items.extend(tail);
            }
        }
        let fx_open = self.menu_fx;
        let w = 250.0;
        let h = 30.0 + items.iter().map(|i| if i.0 == "-" { 9.0 } else { 28.0 }).sum::<f32>() + 8.0;
        let mut choose: Option<&str> = None;
        // Pinned inside the window; taller than the window, its rows scroll under the layer's name.
        let spot = crate::app::shell::place::place_at(at, vec2(w, h), ui.ctx().content_rect(), crate::app::shell::place::EDGE).rect;
        let area = egui::Area::new(Id::unique("layers-menu")).order(egui::Order::Foreground).fixed_pos(spot.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(spot.size(), Sense::hover());
            let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
            ui.painter().rect_filled(r.translate(vec2(0.0, 3.0)), rad, Color32::from_black_alpha(50));
            ui.painter().rect_filled(r, rad, s.pal.raised);
            ui.painter().rect_stroke(r, rad, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            let title = if pair_menu { format!("{} (a pair: pixels and vectors)", pair_name(&name)) } else { name.clone() };
            let g = layout_fit(ui.painter(), &title, font(s.look, 800, s.look.metrics().fs), s.pal.text, w - 24.0, false);
            ui.painter().galley(pos2(r.left() + 12.0, r.top() + 10.0), g, Color32::PLACEHOLDER);
            let inner = Rect::from_min_max(pos2(r.left(), r.top() + 30.0), pos2(r.right(), r.bottom() - 4.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(inner.intersect(ui.clip_rect()));
            crate::app::shell::widgets::themed_scroll(&mut child, &s.pal, "layers-menu-scroll", |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for (key, label, enabled, danger) in &items {
                if *key == "-" {
                    let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                    ui.painter().line_segment([pos2(sep.left() + 8.0, sep.center().y), pos2(sep.right() - 8.0, sep.center().y)], Stroke::new(1.0, s.pal.line_soft));
                    continue;
                }
                let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
                let row = Rect::from_min_size(pos2(slot.left() + 4.0, slot.top()), vec2(slot.width() - 8.0, 28.0));
                let resp = ui.interact(row, Id::unique(("layers-menu-item", *key)), if *enabled { Sense::click() } else { Sense::hover() });
                if *enabled {
                    crate::app::shell::pointer::hand(&resp);
                }
                if resp.hovered() && *enabled {
                    ui.painter().rect_filled(row, 4.0, s.pal.hover_bg);
                }
                let ink = if *danger { s.pal.danger } else { s.pal.text };
                // An effect's row is set in a little and ticked when it is on; the Effects heading has a chevron for folding.
                let fx_state = fx_rows.iter().find(|r| r.0.kind == *key).map(|r| r.1);
                let indent = if fx_state.is_some() { 26.0 } else { 8.0 };
                let g = layout(ui.painter(), label, font(s.look, 400, s.look.metrics().fs), with_alpha(ink, if *enabled { 1.0 } else { 0.4 }));
                ui.painter().galley(pos2(row.left() + indent, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if fx_state == Some(crate::app::effects::menu::State::On) {
                    cx.shell.icons_mut().paint_at(ui, "check", pos2(row.left() + 14.0, row.center().y), 13.0, s.pal.text);
                }
                if *key == "fx-head" {
                    cx.shell.icons_mut().paint_at(ui, if fx_open { "chevron-down" } else { "chevron-right" }, pos2(row.right() - 14.0, row.center().y), 13.0, s.pal.muted);
                }
                if *enabled && resp.clicked() {
                    choose = Some(key);
                }
            }
            });
        });
        // Turning an effect on or off leaves the menu open, so several can be set in a row.
        if let Some(k) = choose.filter(|k| fl_doc::effects::is_effect_kind(k)) {
            if let Some(info) = fl_doc::effects::info(k) {
                acts.push(Act::FxToggle(id.clone(), info.kind));
            }
        } else if choose == Some("fx-head") {
            self.menu_fx = !self.menu_fx;
        } else if let Some(k) = choose {
            match k {
                "fx-edit" => acts.push(Act::LayerWindow(id.clone())),
                "rename" => self.editing = Some(Edit { node: Node::Layer(id.clone()), text: name.clone(), pair: self.menu_pair }),
                "duplicate" => acts.push(Act::Duplicate(id.clone())),
                "delete" => acts.push(Act::Delete(id.clone())),
                "up" => acts.push(Act::Step(id.clone(), true)),
                "down" => acts.push(Act::Step(id.clone(), false)),
                "visible" if several => acts.push(Act::Visible(id.clone(), items_label_says_show(&items, "visible"))),
                "locked" if several => acts.push(Act::Locked(id.clone(), !items_label_says_unlock(&items))),
                "visible" => acts.push(Act::Visible(id.clone(), !visible)),
                "locked" => acts.push(Act::Locked(id.clone(), !locked)),
                "merge" => acts.push(Act::Command("layers.merge")),
                "send" => {
                    if !several {
                        acts.push(Act::Pick(id.clone()));
                    }
                    acts.push(Act::Command("layers.copyToDrawing"));
                }
                "export" => {
                    if !several {
                        acts.push(Act::Pick(id.clone()));
                    }
                    acts.push(Act::Command("layers.exportPicked"));
                }
                "folder" | "into-folder" | "out-folder" => {
                    if !several {
                        acts.push(Act::Pick(id.clone()));
                    }
                    acts.push(Act::Command(match k {
                        "folder" => "layers.newFolder",
                        "into-folder" => "layers.intoFolder",
                        _ => "layers.outOfFolder",
                    }));
                }
                "merge-down" => {
                    acts.push(Act::Pick(id.clone()));
                    acts.push(Act::Command("layers.mergeDown"));
                }
                "onion" => acts.push(Act::Onion(id.clone(), !onion)),
                "solo" => acts.push(Act::Solo(id.clone())),
                "delete-pair" => acts.push(Act::DeletePair(id.clone())),
                "swap" => acts.push(Act::SwapHalves(id.clone())),
                "pair-visible" => acts.push(Act::PairVisible(id.clone(), pair_hidden)),
                "pair-locked" => acts.push(Act::PairLocked(id.clone(), !pair_locked)),
                "split" => acts.push(Act::Split(id.clone())),
                "addv" => acts.push(Act::AddVector(Some(id.clone()))),
                "addp" => acts.push(Act::AddPixel(Some(id.clone()))),
                "addt" => {
                    acts.push(Act::Pick(id.clone()));
                    acts.push(Act::Command("tiles.addLayer"));
                }
                _ => {}
            }
            self.menu = None;
        } else {
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let away = ui.ctx().cumulative_pass_nr() != born && ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
            if esc || away {
                self.menu = None;
            }
        }
    }

    /// Does what the controls asked, now the drawing of them is over. These are the timeline's own edits (`Hub::run_say`), so a refusal
    /// says why in plain words, and whatever an edit leaves to settle (empty frames on the end, a mask out of its folder) is settled.
    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>) {
        for a in acts {
            if let Act::Command(c) = a {
                cx.shell.request(c);
                continue;
            }
            let hub = self.hub.clone();
            let store = cx.store.clone();
            let mut st = store.borrow_mut();
            let named = |id: String| if id.is_empty() { None } else { Some(id) };
            let picked = self.picked.clone();
            match a {
                Act::Pick(id) => st.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(id)), layer_picks: Some(Vec::new()), ..Default::default() }),
                Act::Click(row, ctrl, shift) => {
                    let now = fl_doc::layer_picks::picked(st.doc(), st.ui());
                    let active = st.ui().active_layer_id.clone();
                    let (picks, draw_on) = fl_doc::layer_picks::click(&self.order, &row, if now.len() > 1 { &now } else { &[] }, active.as_deref(), ctrl, shift);
                    st.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(draw_on), layer_picks: Some(picks), ..Default::default() });
                }
                Act::Rename(Node::Layer(id), name) => drop(hub.run_say(&mut st, |o| o.rename_layer(&id, &name))),
                Act::Rename(Node::Folder(id), name) => drop(hub.run(&mut st, |o| o.rename_folder(&id, &name))),
                Act::RenamePair(id, name) => drop(hub.run_say(&mut st, |o| o.rename_pair(&id, &name))),
                Act::PairVisible(id, on) => drop(hub.run_say(&mut st, |o| o.set_pair_visible(&id, on))),
                Act::PairLocked(id, on) => drop(hub.run_say(&mut st, |o| o.set_pair_locked(&id, on))),
                Act::SwapHalves(id) => drop(hub.run_say(&mut st, |o| o.swap_pair_order(&id))),
                Act::Split(id) => drop(hub.run_say(&mut st, |o| o.unpair_layers(Some(&id)))),
                Act::DeletePair(id) => drop(hub.run_say(&mut st, |o| o.delete_pair(Some(&id)))),
                Act::Visible(id, on) if self.acts_on_picked(&id) => drop(hub.run_say(&mut st, |o| o.set_layers_visible(&picked, on))),
                Act::Locked(id, on) if self.acts_on_picked(&id) => drop(hub.run_say(&mut st, |o| o.set_layers_locked(&picked, on))),
                Act::Onion(id, on) if self.acts_on_picked(&id) => drop(hub.run_say(&mut st, |o| o.set_layers_onion(&picked, on))),
                Act::Duplicate(id) if self.acts_on_picked(&id) => drop(hub.run_say(&mut st, |o| o.duplicate_layers(&picked))),
                Act::Delete(id) if self.acts_on_picked(&id) => drop(hub.run_say(&mut st, |o| o.delete_layers(&picked))),
                Act::Step(id, up) if self.acts_on_picked(&id) => drop(hub.run_say(&mut st, |o| o.step_layers(&picked, up))),
                Act::Move(Node::Layer(id), t, at) if self.acts_on_picked(&id) => drop(hub.run(&mut st, |o| o.move_layers(&picked, &t, at))),
                Act::Visible(id, on) => drop(hub.run_say(&mut st, |o| o.set_layer_visible(&id, on))),
                Act::Locked(id, on) => drop(hub.run_say(&mut st, |o| o.set_layer_locked(&id, on))),
                Act::Onion(id, on) => drop(hub.run_say(&mut st, |o| o.set_layer_onion(&id, on))),
                Act::FolderVisible(id, on) => drop(hub.run(&mut st, |o| o.set_folder_visible(&id, on))),
                Act::Folder(id, folder_menu::Pick::Export) => {
                    pick_folder(&mut st, &id);
                    cx.shell.request("layers.exportPicked");
                }
                Act::Folder(id, pick) => {
                    use folder_menu::Pick;
                    let n = Node::Folder(id.clone());
                    hub.run(&mut st, |o| match pick {
                        Pick::Wrap => o.wrap_folder(&id),
                        Pick::Nest => o.nest_node(&n),
                        Pick::Out => o.outdent_node(&n),
                        Pick::Up => o.step_node(&n, true),
                        Pick::Down => o.step_node(&n, false),
                        Pick::Ungroup => o.ungroup_folder(&id),
                        Pick::Rename | Pick::Fold | Pick::Export => false,
                    });
                }
                Act::AddVector(above) => drop(hub.run_say(&mut st, |o| o.add_vector_layer(above.as_deref().map(Some)))),
                Act::AddPixel(above) => drop(hub.run_say(&mut st, |o| o.add_raster_layer(above.as_deref().map(Some), crate::app::draw::anywhere::new_pixel_size()))),
                Act::Duplicate(id) => drop(hub.run_say(&mut st, |o| o.duplicate_layer(named(id).as_deref()))),
                Act::Delete(id) => drop(hub.run_say(&mut st, |o| o.delete_layer(named(id).as_deref()))),
                Act::Move(d, t, at) => drop(hub.run(&mut st, |o| o.move_node(&d, &t, at))),
                Act::Step(id, up) => drop(hub.run_say(&mut st, |o| o.step_layer(up, Some(&id)))),
                Act::Solo(id) => hub.run(&mut st, |o| o.toggle_solo(&id, &mut hub.solo.borrow_mut())),
                Act::Opacity(id, v) => drop(hub.run_say(&mut st, |o| o.set_layer_opacity(&id, v))),
                Act::Blend(id, mode) => drop(hub.run(&mut st, |o| o.set_blend(Target::Layer(&id), &mode))),
                Act::FxToggle(id, kind) => crate::app::effects::menu::toggle(&mut st, &hub, &id, kind),
                Act::LayerWindow(id) => hub.open_layer_window(&id),
                Act::SwipeBegin => self.swipe_mark = Some(st.start_group()),
                Act::SwipeEnd => {
                    if let (Some(sw), Some(mark)) = (self.swipe.take(), self.swipe_mark.take()) {
                        st.end_group(&mark, swipe::label(sw.col, sw.on, sw.count()));
                    }
                }
                Act::Command(_) => {}
            }
        }
    }
}

/// Picks every layer in a folder, to draw on the top one unless you are on one of them already.
pub fn pick_folder(store: &mut fl_doc::store::Store, folder: &str) {
    let ids: Vec<String> = fl_doc::folders::layers_under(store.doc(), folder).into_iter().filter_map(|l| l.get("id").and_then(Value::as_str)).map(str::to_string).collect();
    let active = store.ui().active_layer_id.clone().filter(|a| ids.contains(a)).or_else(|| ids.last().cloned());
    if active.is_some() {
        store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(active), layer_picks: Some(if ids.len() > 1 { ids } else { Vec::new() }), ..Default::default() });
    }
}

/// The edit that sets one row in a swipe's column.
fn set_act(row: &Row, col: Col, on: bool) -> Act {
    match row {
        Row::Folder { id, .. } => Act::FolderVisible(id.clone(), on),
        Row::Layer(l) => match (col, l.half.is_some()) {
            (Col::Eye, true) => Act::PairVisible(l.id.clone(), on),
            (Col::Lock, true) => Act::PairLocked(l.id.clone(), on),
            (Col::Eye, false) => Act::Visible(l.id.clone(), on),
            (Col::Lock, false) => Act::Locked(l.id.clone(), on),
            (Col::Onion, _) => Act::Onion(l.id.clone(), on),
        },
    }
}

fn mix(a: Color32, b: Color32, pa: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 * pa + y as f32 * (1.0 - pa)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Do the add buttons fit with their words (each is the word's width plus 39 for the icon and padding, 6 apart) in `room`?
fn add_buttons_fit(word_widths: &[f32], room: f32) -> bool {
    word_widths.iter().map(|w| w + 39.0).sum::<f32>() + 6.0 * (word_widths.len().saturating_sub(1)) as f32 <= room
}

/// The row a layer is shown in (a pair's row stands for both halves).
fn row_of(rows: &[Row], id: &str) -> Option<usize> {
    rows.iter().position(|r| matches!(r, Row::Layer(l) if l.id == id || l.half.as_deref().is_some_and(|h| h.id == id)))
}

/// The layer ids a row stands for: one, both halves of a pair, none for a folder.
fn row_ids(r: &Row) -> Vec<String> {
    match r {
        Row::Layer(l) => std::iter::once(l.id.clone()).chain(l.half.as_deref().map(|h| h.id.clone())).collect(),
        Row::Folder { .. } => Vec::new(),
    }
}

/// Ctrl (Cmd on a Mac) or Shift held.
fn modifiers_held(ui: &Ui) -> bool {
    ui.input(|i| i.modifiers.command || i.modifiers.shift)
}

/// A click on a row: with Ctrl or Shift held it picks along with what is picked, else it picks just that row.
fn click_act(ui: &Ui, row: Vec<String>) -> Act {
    let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
    if ctrl || shift { Act::Click(row, ctrl, shift) } else { Act::Pick(row[0].clone()) }
}

/// Does the several-layers menu's show-or-hide row say Show (so choosing it shows them all)?
fn items_label_says_show(items: &[(&str, String, bool, bool)], key: &str) -> bool {
    items.iter().any(|i| i.0 == key && i.1.starts_with("Show"))
}

/// Does the several-layers menu's lock row say Unlock?
fn items_label_says_unlock(items: &[(&str, String, bool, bool)]) -> bool {
    items.iter().any(|i| i.0 == "locked" && i.1.starts_with("Unlock"))
}
