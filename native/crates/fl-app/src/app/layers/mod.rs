//! The Layers panel (`src/timeline/LayersPanel.tsx`, `Layers.tsx`, `PieceRow.tsx`, `src/effects/TimelineBits.tsx`): the layers and their folders as
//! a list, top of the picture first. Pick a layer, rename it (double-click), show or hide it, lock it, leave it out of the onion skin,
//! drag it to reorder (or into a folder), add a vector or pixel layer, duplicate, delete, and set how see-through it is and how it blends.
//! Every change is one undo step with today's label (`fl_doc::layer_ops::Layers`, held to today's in `native/goldens/panels/layers.json`).
//!
//! Left to the timeline's own edits (and the effects work): pairs of vector and pixel layers as one row, new folders and masks (a mask shows
//! as a mark on its row), and the property rows under a layer. Both lists read the one document, so a change in one shows in the other.

mod rows;
#[cfg(test)]
mod tests;

use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, layout_fit, select, select_height, themed_scroll, with_alpha, Select};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::choices::Choices;
use fl_doc::layer_ops::{self as ops, Drop, Layers, Node, SoloMemory, Target, BLEND_MODES};
use fl_doc::store::Store;
use rows::{drop_at, rows as make_rows, LayerRow, Row};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

pub const ROW_H: f32 = 36.0;
const TOOLS_H: f32 = 44.0;
const FOOT_H: f32 = 124.0;
/// The tallest a section of Properties makes the list, so the sections after it stay in reach.
const SECTION_MAX: f32 = 460.0;

enum Act {
    Pick(String),
    Rename(Node, String),
    Visible(String, bool),
    Locked(String, bool),
    Onion(String, bool),
    FolderVisible(String, bool),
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
}

struct Edit {
    node: Node,
    text: String,
}

struct Menu {
    id: String,
    at: egui::Pos2,
}

pub struct LayersPanel {
    closed: HashSet<String>,
    editing: Option<Edit>,
    drag: Option<Node>,
    menu: Option<Menu>,
    solo: Option<SoloMemory>,
    choices: Choices,
    height: f32,
}

impl LayersPanel {
    pub fn new(choices: Choices) -> LayersPanel {
        LayersPanel { closed: HashSet::new(), editing: None, drag: None, menu: None, solo: None, choices, height: 300.0 }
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
        let pal = cx.pal.clone();
        let s = Skin::new(&pal, cx.look);
        let (doc_rows, active, count) = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let rows = make_rows(doc, &self.closed);
            let n = doc.get("layers").and_then(Value::as_array).map_or(0, Vec::len);
            let active = fl_doc::doc::find_layer(doc, st.ui().active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(Value::as_array).and_then(|l| l.last())).and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string);
            (rows, active, n)
        };
        let natural = TOOLS_H + doc_rows.len() as f32 * ROW_H + FOOT_H + 12.0;
        let want = natural.min(SECTION_MAX);
        if (want - self.height).abs() > 0.5 {
            self.height = want;
            ui.ctx().request_repaint();
        }
        let mut acts: Vec<Act> = Vec::new();
        let full = ui.max_rect();
        // The buttons at the top, the list that scrolls, and the settings of the picked layer at the bottom.
        let tools = Rect::from_min_size(full.min, vec2(full.width(), TOOLS_H));
        let foot_h = if active.is_some() { FOOT_H } else { 0.0 };
        let foot = Rect::from_min_max(pos2(full.left(), (full.bottom() - foot_h - 8.0).max(tools.bottom())), pos2(full.right(), (full.bottom() - 8.0).max(tools.bottom())));
        let list = Rect::from_min_max(pos2(full.left(), tools.bottom()), pos2(full.right(), foot.top()));
        self.tools(ui, cx, s, tools, count, &mut acts);
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(egui::Layout::top_down(egui::Align::Min)));
        list_ui.set_clip_rect(list.intersect(ui.clip_rect()));
        let mut list_ui = list_ui;
        themed_scroll(&mut list_ui, &pal, "layers-scroll", |ui| {
            self.list(ui, cx, s, &doc_rows, active.as_deref(), &mut acts);
        });
        if let Some(id) = &active {
            let mut foot_ui = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::top_down(egui::Align::Min)));
            self.foot(&mut foot_ui, cx, s, foot, id, &mut acts);
        }
        self.menu_ui(ui, cx, s, &mut acts);
        ui.allocate_rect(full, Sense::hover());
        self.apply(acts, cx);
    }
}

impl LayersPanel {
    /// The buttons above the list: a new vector or pixel layer, then duplicate, mask and delete.
    fn tools(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, count: usize, acts: &mut Vec<Act>) {
        let p = ui.painter().clone();
        let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
        let mut x = r.left() + 8.0;
        let y = r.center().y - 14.0;
        for (id, icon, word, tip, vector) in [("add-vector", "vector", "Vector", "New vector layer: smooth drawing you can resize and edit", true), ("add-pixel", "pixel", "Pixel", "New pixel layer: pixel art, one square at a time", false)] {
            let g = layout(&p, word, font(s.look, 600, s.look.metrics().fs), s.pal.text);
            let w = 8.0 + 15.0 + 6.0 + g.size().x + 10.0;
            let b = Rect::from_min_size(pos2(x, y), vec2(w, 28.0));
            let resp = ui.interact(b, Id::unique(("layers-tool", id)), Sense::click());
            p.rect_filled(b, rad, if resp.hovered() { s.pal.hover_bg } else { s.pal.raised });
            p.rect_stroke(b, rad, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            cx.shell.icons_mut().paint_at(ui, icon, pos2(b.left() + 8.0 + 7.5, b.center().y), 15.0, s.pal.text);
            p.galley(pos2(b.left() + 8.0 + 15.0 + 6.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            let resp = resp.on_hover_text(tip);
            if resp.clicked() {
                acts.push(if vector { Act::AddVector(None) } else { Act::AddPixel(None) });
            }
            x += w + 6.0;
        }
        // On the right: duplicate, mask, delete.
        let mut rx = r.right() - 8.0;
        for (id, icon, tip, off) in [("delete", "trash", "Delete this layer", count < 2), ("mask", "mask", "Add a mask: a layer above this one that decides where it shows. Paint on it with any tool.", false), ("duplicate", "duplicate", "Duplicate this layer with all its drawings", false)] {
            let b = Rect::from_min_size(pos2(rx - 28.0, y), vec2(28.0, 28.0));
            rx -= 28.0 + 4.0;
            let resp = ui.interact(b, Id::unique(("layers-tool", id)), if off { Sense::hover() } else { Sense::click() });
            let fade = if off { 0.4 } else { 1.0 };
            p.rect_filled(b, rad, if resp.hovered() && !off { s.pal.hover_bg } else { s.pal.raised });
            p.rect_stroke(b, rad, Stroke::new(1.0, with_alpha(s.pal.line, fade)), StrokeKind::Inside);
            cx.shell.icons_mut().paint_at(ui, icon, b.center(), 15.0, with_alpha(s.pal.text, fade));
            let tip = if off { "You need at least one layer".to_string() } else { tip.to_string() };
            let resp = resp.on_hover_text(tip);
            if resp.clicked() {
                acts.push(match id {
                    "delete" => Act::Delete(String::new()),
                    "mask" => Act::Command("layers.addMask"),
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
        // While a row is being dragged: where it would land, if it can.
        if let (Some(dragged), Some(pt)) = (self.drag.clone(), pointer) {
            if area.contains(pt) || (pt.x >= area.left() && pt.x <= area.right() && pt.y >= area.top() - ROW_H && pt.y <= area.bottom() + ROW_H) {
                let y = (pt.y - area.top()).clamp(0.0, doc_rows.len() as f32 * ROW_H - 0.01);
                let i = (y / ROW_H) as usize;
                let frac = (y - i as f32 * ROW_H) / ROW_H;
                let (target, at) = drop_at(&doc_rows[i], frac);
                let mut probe = cx.store.borrow().doc().clone();
                if ops::move_node(&mut probe, &dragged, &target, at) {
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
        for (i, row) in doc_rows.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2(0.0, i as f32 * ROW_H), vec2(w, ROW_H));
            if !ui.is_rect_visible(r) {
                continue;
            }
            match row {
                Row::Layer(l) => self.layer_row(ui, cx, s, r, l, active == Some(l.id.as_str()), acts),
                Row::Folder { .. } => self.folder_row(ui, cx, s, r, row, acts),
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
            p.rect_filled(Rect::from_min_size(pos2(r.left() + 8.0 + k as f32 * 14.0, r.top()), vec2(2.0, r.height())), 0.0, with_alpha(s.pal.accent, 0.55));
        }
        r.left() + 2.0 + depth as f32 * 14.0
    }

    #[allow(clippy::too_many_arguments)]
    fn layer_row(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, l: &LayerRow, active: bool, acts: &mut Vec<Act>) {
        let p = ui.painter().clone();
        let id = Id::unique(("layer-row", l.id.as_str()));
        let resp = ui.interact(r, id, Sense::click_and_drag());
        let fill = if active || resp.hovered() { s.pal.hover_bg } else { s.pal.panel };
        let mut x = self.paint_ground(&p, s, r, fill, l.depth);
        if active {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, s.pal.chosen_bg);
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
            let r2 = ui.interact(more, Id::unique(("layer-more", l.id.as_str())), Sense::click());
            if r2.hovered() {
                p.rect_filled(more, 4.0, s.pal.hover_bg);
            }
            for dx in [-5.0, 0.0, 5.0] {
                p.circle_filled(pos2(more.center().x + dx, cy), 1.5, s.pal.muted);
            }
            let r2 = r2.on_hover_text("More about this layer: rename, duplicate, move, solo...");
            if r2.clicked() {
                menu_open = true;
            }
            hit_button |= r2.hovered();
        }
        bx -= pitch;
        let mut button = |ui: &mut Ui, cx: &mut PanelCx<'_>, bx: f32, icon: &str, on: bool, tip: &str, key: &str| -> bool {
            let b = Rect::from_center_size(pos2(bx, cy), vec2(24.0, 24.0));
            let rs = ui.interact(b, Id::unique((key, l.id.as_str())), Sense::click());
            if rs.hovered() {
                ui.painter().rect_filled(b, 4.0, s.pal.hover_bg);
            }
            cx.shell.icons_mut().paint_at(ui, icon, b.center(), 15.0, if on { s.pal.text } else { s.pal.faint });
            hit_button |= rs.hovered();
            rs.on_hover_text(tip).clicked()
        };
        if button(ui, cx, bx, "onion", l.onion, if l.onion { "Leave this layer out of the onion skin" } else { "Show this layer in the onion skin" }, "layer-onion") {
            acts.push(Act::Onion(l.id.clone(), !l.onion));
        }
        bx -= pitch;
        if button(ui, cx, bx, if l.locked { "lock" } else { "unlock" }, l.locked, if l.locked { "Unlock layer" } else { "Lock layer (protect it from changes)" }, "layer-lock") {
            acts.push(Act::Locked(l.id.clone(), !l.locked));
        }
        bx -= pitch;
        if button(ui, cx, bx, if l.visible { "eye" } else { "eye-off" }, l.visible, if l.visible { "Hide layer" } else { "Show layer" }, "layer-eye") {
            acts.push(Act::Visible(l.id.clone(), !l.visible));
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
            if !tag.is_empty() {
                let at = pos2(name_r.left() + g.size().x.min(name_r.width()) + 6.0 + 7.0, cy);
                cx.shell.icons_mut().paint_at(ui, "mask", at, 13.0, s.pal.muted);
                let tr = Rect::from_center_size(at, vec2(16.0, 16.0));
                ui.interact(tr, Id::unique(("layer-tag", l.id.as_str())), Sense::hover()).on_hover_text(tag);
            }
            let _ = layout_fit;
        }
        // Clicking the row picks the layer; double-clicking the name renames it; dragging moves it.
        if !hit_button && !renaming {
            if resp.double_clicked() {
                self.editing = Some(Edit { node: Node::Layer(l.id.clone()), text: l.name.clone() });
                acts.push(Act::Pick(l.id.clone()));
            } else if resp.clicked() {
                acts.push(Act::Pick(l.id.clone()));
            }
            if resp.drag_started() {
                self.drag = Some(Node::Layer(l.id.clone()));
                acts.push(Act::Pick(l.id.clone()));
            }
            if resp.secondary_clicked() {
                menu_open = true;
            }
        }
        if menu_open {
            self.menu = Some(Menu { id: l.id.clone(), at: ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.right_bottom()) });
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
        let rt = ui.interact(tw, Id::unique(("folder-twisty", id.as_str())), Sense::click());
        if rt.hovered() {
            p.rect_filled(tw, 4.0, s.pal.hover_bg);
        }
        cx.shell.icons_mut().paint_at(ui, if *open { "chevron-down" } else { "chevron-right" }, tw.center(), 13.0, s.pal.muted);
        let mut hit_button = rt.hovered();
        if rt.on_hover_text(if *open { "Close this folder" } else { "Open this folder" }).clicked() {
            if !self.closed.remove(id) {
                self.closed.insert(id.clone());
            }
        }
        x += 26.0;
        cx.shell.icons_mut().paint_at(ui, "folder", pos2(x + 8.0, cy), 15.0, with_alpha(s.pal.text, dim));
        x += 16.0 + 6.0;
        let eye = Rect::from_center_size(pos2(r.right() - 18.0 - 28.0, cy), vec2(24.0, 24.0));
        let re = ui.interact(eye, Id::unique(("folder-eye", id.as_str())), Sense::click());
        if re.hovered() {
            p.rect_filled(eye, 4.0, s.pal.hover_bg);
        }
        cx.shell.icons_mut().paint_at(ui, if *visible { "eye" } else { "eye-off" }, eye.center(), 15.0, if *visible { s.pal.text } else { s.pal.faint });
        hit_button |= re.hovered();
        if re.on_hover_text(if *visible { "Hide folder" } else { "Show folder" }).clicked() {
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
                self.editing = Some(Edit { node: Node::Folder(id.clone()), text: name.clone() });
            } else if resp.clicked() {
                if !self.closed.remove(id) {
                    self.closed.insert(id.clone());
                }
            }
            if resp.drag_started() {
                self.drag = Some(Node::Folder(id.clone()));
            }
        }
    }

    /// The name box a rename happens in: Enter keeps it, Escape (or clicking away empty) leaves the name as it was.
    fn rename_box(&mut self, ui: &mut Ui, s: Skin, r: Rect, acts: &mut Vec<Act>) {
        let Some(e) = self.editing.as_mut() else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let resp = controls::text_box(&mut child, s, Id::unique("layers-rename"), &mut e.text, r.width(), false, false, true);
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
        }
        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if esc {
            self.editing = None;
        } else if enter || resp.lost_focus() {
            let (node, text) = (e.node.clone(), e.text.clone());
            acts.push(Act::Rename(node, text));
            self.editing = None;
        }
    }

    /// How see-through the picked layer is and how it blends with what is under it.
    fn foot(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, r: Rect, id: &str, acts: &mut Vec<Act>) {
        let (opacity, blend) = {
            let st = cx.store.borrow();
            let l = fl_doc::doc::find_layer(st.doc(), Some(id));
            (l.and_then(|l| l.get("opacity")).and_then(Value::as_f64).unwrap_or(1.0), l.and_then(|l| l.get("blend")).and_then(Value::as_str).unwrap_or("normal").to_string())
        };
        ui.painter().line_segment([pos2(r.left(), r.top() + 0.5), pos2(r.right(), r.top() + 0.5)], Stroke::new(1.0, s.pal.line_soft));
        let inner = r.shrink2(vec2(12.0, 0.0));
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
    }

    /// The menu a right-click or the dots open.
    fn menu_ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>) {
        let Some(m) = &self.menu else { return };
        let (id, at) = (m.id.clone(), m.at);
        let (name, visible, locked, onion, solo, total, index) = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let ls = doc.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
            let Some(i) = ls.iter().position(|l| l.get("id").and_then(Value::as_str) == Some(id.as_str())) else {
                self.menu = None;
                return;
            };
            let l = &ls[i];
            (l.get("name").and_then(Value::as_str).unwrap_or("").to_string(), l.get("visible").and_then(Value::as_bool).unwrap_or(false), l.get("locked").and_then(Value::as_bool).unwrap_or(false), l.get("onion").and_then(Value::as_bool) != Some(false), ops::is_solo(doc, &id), ls.len(), i)
        };
        let items: Vec<(&str, String, bool, bool)> = vec![
            ("rename", "Rename".into(), true, false),
            ("duplicate", "Duplicate".into(), true, false),
            ("delete", "Delete".into(), total >= 2, true),
            ("-", String::new(), true, false),
            ("up", "Bring forward (move up)".into(), index + 1 < total, false),
            ("down", "Send backward (move down)".into(), index > 0, false),
            ("-", String::new(), true, false),
            ("visible", if visible { "Hide layer".into() } else { "Show layer".into() }, true, false),
            ("locked", if locked { "Unlock layer".into() } else { "Lock layer (protect it from changes)".into() }, true, false),
            ("onion", if onion { "Leave out of the onion skin".into() } else { "Show in the onion skin".into() }, true, false),
            ("solo", if solo { "Show the other layers again".into() } else { "Show only this layer (solo)".into() }, true, false),
            ("-", String::new(), true, false),
            ("addv", "Add a vector layer above".into(), true, false),
            ("addp", "Add a pixel layer above".into(), true, false),
        ];
        let w = 250.0;
        let h = 30.0 + items.iter().map(|i| if i.0 == "-" { 9.0 } else { 28.0 }).sum::<f32>() + 8.0;
        let mut choose: Option<&str> = None;
        let area = egui::Area::new(Id::unique("layers-menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
            ui.painter().rect_filled(r.translate(vec2(0.0, 3.0)), rad, Color32::from_black_alpha(50));
            ui.painter().rect_filled(r, rad, s.pal.raised);
            ui.painter().rect_stroke(r, rad, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            let g = layout_fit(ui.painter(), &name, font(s.look, 800, s.look.metrics().fs), s.pal.text, w - 24.0, false);
            ui.painter().galley(pos2(r.left() + 12.0, r.top() + 10.0), g, Color32::PLACEHOLDER);
            let mut y = r.top() + 30.0;
            for (key, label, enabled, danger) in &items {
                if *key == "-" {
                    ui.painter().line_segment([pos2(r.left() + 8.0, y + 4.5), pos2(r.right() - 8.0, y + 4.5)], Stroke::new(1.0, s.pal.line_soft));
                    y += 9.0;
                    continue;
                }
                let row = Rect::from_min_size(pos2(r.left() + 4.0, y), vec2(w - 8.0, 28.0));
                let resp = ui.interact(row, Id::unique(("layers-menu-item", *key)), if *enabled { Sense::click() } else { Sense::hover() });
                if resp.hovered() && *enabled {
                    ui.painter().rect_filled(row, 4.0, s.pal.hover_bg);
                }
                let ink = if *danger { s.pal.danger } else { s.pal.text };
                let g = layout(ui.painter(), label, font(s.look, 400, s.look.metrics().fs), with_alpha(ink, if *enabled { 1.0 } else { 0.4 }));
                ui.painter().galley(pos2(row.left() + 8.0, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if *enabled && resp.clicked() {
                    choose = Some(key);
                }
                y += 28.0;
            }
        });
        if let Some(k) = choose {
            match k {
                "rename" => self.editing = Some(Edit { node: Node::Layer(id.clone()), text: name.clone() }),
                "duplicate" => acts.push(Act::Duplicate(id.clone())),
                "delete" => acts.push(Act::Delete(id.clone())),
                "up" => acts.push(Act::Step(id.clone(), true)),
                "down" => acts.push(Act::Step(id.clone(), false)),
                "visible" => acts.push(Act::Visible(id.clone(), !visible)),
                "locked" => acts.push(Act::Locked(id.clone(), !locked)),
                "onion" => acts.push(Act::Onion(id.clone(), !onion)),
                "solo" => acts.push(Act::Solo(id.clone())),
                "addv" => acts.push(Act::AddVector(Some(id.clone()))),
                "addp" => acts.push(Act::AddPixel(Some(id.clone()))),
                _ => {}
            }
            self.menu = None;
        } else {
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let away = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
            if esc || away {
                self.menu = None;
            }
        }
    }

    /// Does what the controls asked, now the drawing of them is over. A refusal says why, in plain words.
    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>) {
        for a in acts {
            if let Act::Command(c) = a {
                cx.shell.request(c);
                continue;
            }
            let merge = self.choices.current_choice("draw.newLayerMode").as_deref() == Some("merge");
            let store = cx.store.clone();
            let mut st = store.borrow_mut();
            let mut l = Layers::new(&mut st);
            l.new_layers_merge = merge;
            let out = match a {
                Act::Pick(id) => {
                    l.store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
                    Ok(None)
                }
                Act::Rename(Node::Layer(id), name) => l.rename_layer(&id, &name),
                Act::Rename(Node::Folder(id), name) => l.rename_folder(&id, &name),
                Act::Visible(id, on) => l.set_layer_visible(&id, on),
                Act::Locked(id, on) => l.set_layer_locked(&id, on),
                Act::Onion(id, on) => l.set_layer_onion(&id, on),
                Act::FolderVisible(id, on) => l.set_folder_visible(&id, on),
                Act::AddVector(above) => l.add_vector_layer(above.as_deref().map(Some)),
                Act::AddPixel(above) => l.add_pixel_layer(above.as_deref().map(Some), None),
                Act::Duplicate(id) => {
                    let id = if id.is_empty() { l.current_layer_id() } else { Some(id) };
                    l.duplicate_layer(id.as_deref())
                }
                Act::Delete(id) => {
                    let id = if id.is_empty() { l.current_layer_id() } else { Some(id) };
                    l.delete_layer(id.as_deref())
                }
                Act::Move(d, t, at) => l.move_node(&d, &t, at),
                Act::Step(id, up) => l.step_layer(up, Some(&id)),
                Act::Solo(id) => {
                    l.toggle_solo(&id, &mut self.solo);
                    Ok(None)
                }
                Act::Opacity(id, v) => l.set_layer_opacity(&id, v),
                Act::Blend(id, mode) => {
                    let label = ops::blend_label(&mode);
                    l.set_blend(Target::Layer(&id), &mode, label)
                }
                Act::Command(_) => Ok(None),
            };
            drop(st);
            if let Err(why) = out {
                if matches!(why, ops::Why::LastLayer | ops::Why::NoLayer) {
                    cx.shell.say(why.words().to_string());
                }
            }
        }
    }
}

fn mix(a: Color32, b: Color32, pa: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 * pa + y as f32 * (1.0 - pa)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The layer commands the palette, the menus and the keys run (`src/timeline/commands.ts`): New vector layer, New pixel layer, Delete,
/// Duplicate, Show or hide, Lock or unlock, Move up and down.
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, choices: &Choices) {
    type Run = Rc<dyn Fn(&mut Layers)>;
    let mut on = |id: &str, f: Run| {
        let (st, ch) = (store.clone(), choices.clone());
        table.register(id, Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                let mut l = Layers::new(&mut s);
                l.new_layers_merge = ch.current_choice("draw.newLayerMode").as_deref() == Some("merge");
                f(&mut l);
            }
        }));
    };
    on("layers.addVector", Rc::new(|l| drop_out(l.add_vector_layer(None))));
    on("layers.addPixel", Rc::new(|l| drop_out(l.add_pixel_layer(None, None))));
    on("layers.delete", Rc::new(|l| drop_out(l.delete_layer(None))));
    on("layers.duplicate", Rc::new(|l| drop_out(l.duplicate_layer(None))));
    on(
        "layers.toggleVisible",
        Rc::new(|l| {
            if let Some(id) = l.current_layer_id() {
                let now = fl_doc::doc::find_layer(l.store.doc(), Some(&id)).and_then(|x| x.get("visible")).and_then(Value::as_bool).unwrap_or(true);
                drop_out(l.set_layer_visible(&id, !now));
            }
        }),
    );
    on(
        "layers.toggleLocked",
        Rc::new(|l| {
            if let Some(id) = l.current_layer_id() {
                let now = fl_doc::doc::find_layer(l.store.doc(), Some(&id)).and_then(|x| x.get("locked")).and_then(Value::as_bool).unwrap_or(false);
                drop_out(l.set_layer_locked(&id, !now));
            }
        }),
    );
    on("layers.up", Rc::new(|l| drop_out(l.step_layer(true, None))));
    on("layers.down", Rc::new(|l| drop_out(l.step_layer(false, None))));
}

fn drop_out(_: ops::Outcome) {}
