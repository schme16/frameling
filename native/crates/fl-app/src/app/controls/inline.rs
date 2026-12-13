//! The same controls on one line, for the tool bar along the top of the canvas: the label sits beside the control instead of above it.
//! Each one draws through the panel's own (`slider`'s track and number, `toggle`, `choice_row`), so a slider drags, types and answers the
//! arrow keys the same in both, and the colours, targets and focus rings are the same.

use super::{is_typing, track, value_box, Skin, SliderOut, SliderSpec};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::layout;
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Ui};

/// How tall a control in the bar is: the row of choices, which is the tallest.
pub const ROW_H: f32 = 32.0;
/// Space between a label and its control.
const LABEL_GAP: f32 = 8.0;

fn label_galley(ui: &Ui, s: Skin, label: &str) -> std::sync::Arc<egui::Galley> {
    layout(ui.painter(), label, font(s.look, 700, s.look.metrics().fs_small), s.pal.muted)
}

/// A slider with its label on the left and its number on the right. `value_w` is the room kept for the number, so the bar does not shift as it changes.
#[allow(clippy::too_many_arguments)]
pub fn slider(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, value: f64, spec: &SliderSpec, shown: &str, track_w: f32, value_w: f32, tip: &str) -> SliderOut {
    let id = Id::unique(id);
    let g = label_galley(ui, s, label);
    let total = g.size().x + LABEL_GAP + track_w + LABEL_GAP + value_w;
    let (r, _) = ui.allocate_exact_size(vec2(total, ROW_H), Sense::hover());
    let mut out = SliderOut::default();
    let lr = Rect::from_min_size(pos2(r.left(), r.center().y - g.size().y / 2.0), g.size());
    ui.painter().galley(lr.min, g, Color32::PLACEHOLDER);
    let tr = Rect::from_min_size(pos2(lr.right() + LABEL_GAP, r.center().y - 10.0), vec2(track_w, 20.0));
    let vr_box = Rect::from_min_max(pos2(tr.right() + LABEL_GAP, r.top()), r.right_bottom());
    let v = layout(ui.painter(), shown, font(s.look, 400, s.look.metrics().fs_small), s.pal.text);
    let vr = Rect::from_min_size(pos2(vr_box.left(), r.center().y - v.size().y / 2.0), v.size());
    if is_typing(ui, id) {
        // The box takes the number's place and runs a little to the right, over the room left for it.
        value_box(ui, s, id, Rect::from_min_size(vr.left_top(), vec2(74.0, vr.height())), value, spec, &mut out);
    } else {
        ui.painter().galley(vr.min, v, Color32::PLACEHOLDER);
        value_box(ui, s, id, vr, value, spec, &mut out);
    }
    track(ui, s, id, tr, value, spec, true, &mut out);
    if !tip.is_empty() {
        ui.interact(lr.expand(2.0), id.with("label"), Sense::hover()).tip(tip);
    }
    out
}

/// A switch with its words beside it, as wide as they need. Says true when it was clicked.
pub fn toggle(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, on: bool, tip: &str) -> bool {
    let w = layout(ui.painter(), label, font(s.look, 600, s.look.metrics().fs), s.pal.text).size().x + 44.0 + 6.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let clicked = super::toggle(&mut child, s, id, label, on, true);
    if !tip.is_empty() {
        ui.interact(r, Id::unique(("bar-tip", label)), Sense::hover()).tip(tip);
    }
    clicked
}

/// A label and a row of choices, one picked. Says which was clicked.
pub fn choice(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, options: &[&str], selected: usize, tip: &str) -> Option<usize> {
    let g = label_galley(ui, s, label);
    let fs = s.look.metrics().fs;
    let words: f32 = options.iter().map(|o| layout(ui.painter(), o, font(s.look, 600, fs), s.pal.text).size().x + 22.0).sum();
    let total = g.size().x + LABEL_GAP + words + 4.0;
    let (r, _) = ui.allocate_exact_size(vec2(total, ROW_H), Sense::hover());
    let lr = Rect::from_min_size(pos2(r.left(), r.center().y - g.size().y / 2.0), g.size());
    ui.painter().galley(lr.min, g, Color32::PLACEHOLDER);
    let cr = Rect::from_min_max(pos2(lr.right() + LABEL_GAP, r.top()), r.right_bottom());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
    let picked = super::choice_row(&mut child, s, id, options, selected, true);
    if !tip.is_empty() {
        ui.interact(lr.expand(2.0), Id::unique(("bar-tip", label)), Sense::hover()).tip(tip);
    }
    picked
}

/// A button on the bar's line: its words, as wide as they need. Says true when it was clicked. Greyed and quiet when `enabled` is false.
pub fn button(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, enabled: bool, tip: &str) -> bool {
    let w = layout(ui.painter(), label, font(s.look, 600, s.look.metrics().fs), s.pal.text).size().x + 22.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let resp = super::button(&mut child, s, id, label, false, enabled);
    if !tip.is_empty() {
        resp.clone().tip(tip);
    }
    enabled && resp.clicked()
}

/// How wide the More button is: its word, a small chevron and a little room.
pub fn more_width(ui: &Ui, s: Skin) -> f32 {
    layout(ui.painter(), "More", font(s.look, 600, s.look.metrics().fs), s.pal.text).size().x + 22.0 + 16.0
}

/// The More button at the bar's end: its word and a chevron, lit while its dropdown is open. The caller anchors the dropdown to what it
/// returns.
pub fn more_button(ui: &mut Ui, s: Skin, open: bool) -> egui::Response {
    let w = more_width(ui, s);
    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let resp = ui.interact(r, Id::unique("bar-more"), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let rad = egui::CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let p = ui.painter();
    let bg = if open { s.pal.chosen_bg } else if resp.hovered() { s.pal.hover_bg } else { s.pal.raised };
    p.rect_filled(r, rad, bg);
    p.rect_stroke(r, rad, egui::Stroke::new(1.0, if open { s.pal.chosen_bg } else { s.pal.line }), egui::StrokeKind::Inside);
    let ink = if open { s.pal.chosen_fg } else { s.pal.text };
    let g = layout(p, "More", font(s.look, 600, s.look.metrics().fs), ink);
    let gx = r.left() + 11.0;
    p.galley(pos2(gx, r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    let c = pos2(gx + g.size().x + 10.0, r.center().y);
    let stroke = egui::Stroke::new(1.6, ink);
    p.line_segment([pos2(c.x - 3.5, c.y - 2.0), pos2(c.x, c.y + 2.0)], stroke);
    p.line_segment([pos2(c.x, c.y + 2.0), pos2(c.x + 3.5, c.y - 2.0)], stroke);
    resp.tip("More options for this tool")
}
