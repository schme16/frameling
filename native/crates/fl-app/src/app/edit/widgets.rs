//! The small controls the placing sections share (`src/symbols/Num.tsx`, `symbols.css`): a number box with its label above, a chip
//! button and a note. Drawn from the palette so they match today's in both themes and both looks.

use crate::app::controls::Skin;
use crate::app::shell::theme::font;
use egui::{pos2, vec2, Color32, CornerRadius, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui};

fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// The number as the box shows it: two places at most, no trailing zeros (`String(Math.round(v * 100) / 100)`).
pub fn shown(v: f64) -> String {
    fl_doc::edit_ops::plain_number((v * 100.0 + 0.5).floor() / 100.0)
}

/// What the person asked a box to do this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumOut {
    /// A number was typed and finished (Enter, or leaving the box).
    Set(f64),
    /// The arrow keys stepped it.
    Step(f64),
}

/// A number box with its name above (`.sy-num`): finishes on Enter or when you leave it; Up and Down step it; Escape gives the typing up.
/// `text` is what to show when nothing is being typed. `focus` puts the keyboard in it.
pub fn num_box(ui: &mut Ui, s: Skin, id: Id, label: &str, text: &str, suffix: &str, r: Rect, step: f64, focus: bool) -> Option<NumOut> {
    let g = ui.painter().layout_no_wrap(label.to_string(), font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
    let label_h = g.size().y + 3.0;
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    num_field(ui, s, id, text, suffix, Rect::from_min_size(pos2(r.left(), r.top() + label_h), vec2(r.width(), 28.0)), step, focus)
}

/// Whether there are typed digits in the box that aren't finished yet.
pub fn has_draft(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<String>(id.with("draft")).is_some())
}

/// The box of a `num_box` on its own, where `boxr` is. Clicking into it picks the whole number, so typing replaces it.
#[allow(clippy::too_many_arguments)]
pub fn num_field(ui: &mut Ui, s: Skin, id: Id, text: &str, suffix: &str, boxr: Rect, step: f64, focus: bool) -> Option<NumOut> {
    let m = s.look.metrics();
    ui.painter().rect_filled(boxr, cr(m.radius_small), s.pal.bg);
    let draft_id = id.with("draft");
    let mut draft: Option<String> = ui.ctx().data(|d| d.get_temp(draft_id));
    let mut now = draft.clone().unwrap_or_else(|| text.to_string());
    let suffix_w = if suffix.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(suffix.to_string(), font(s.look, 400, m.fs_small), s.pal.faint).size().x + 10.0 };
    let edit_r = Rect::from_min_max(pos2(boxr.left() + 8.0, boxr.top()), pos2(boxr.right() - suffix_w - 4.0, boxr.bottom()));
    let te = egui::TextEdit::singleline(&mut now).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(s.look, 400, m.fs)).text_color(s.pal.text).align(egui::Align2::LEFT_CENTER).desired_width(edit_r.width());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
    let resp = child.add(te);
    if !suffix.is_empty() {
        let g = ui.painter().layout_no_wrap(suffix.to_string(), font(s.look, 400, m.fs_small), s.pal.faint);
        ui.painter().galley(pos2(boxr.right() - 8.0 - g.size().x, boxr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
    ui.painter().rect_stroke(boxr, cr(m.radius_small), Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
    if resp.has_focus() {
        ui.painter().rect_stroke(boxr, cr(m.radius_small), Stroke::new(2.0, s.pal.focus), StrokeKind::Outside);
    }
    if focus {
        resp.request_focus();
    }
    let fresh = id.with("fresh");
    if resp.gained_focus() {
        ui.ctx().data_mut(|d| d.insert_temp(fresh, true));
    }
    // Once the press that came in is over, unless it was a drag over some of the digits.
    if resp.has_focus() && !ui.input(|i| i.pointer.any_down()) && ui.ctx().data_mut(|d| d.remove_temp::<bool>(fresh)).is_some() {
        if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), id) {
            if st.cursor.char_range().is_none_or(|c| c.is_empty()) {
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(now.chars().count()))));
                st.store(ui.ctx(), id);
                ui.ctx().request_repaint();
            }
        }
    }
    let mut out = None;
    if resp.changed() {
        draft = Some(now.clone());
    }
    if resp.has_focus() {
        let (up, down, esc) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Escape)));
        let base = draft.as_deref().unwrap_or(text).trim().parse::<f64>().ok().or_else(|| text.parse().ok());
        if let (true, Some(b)) = ((up || down) && step != 0.0, base) {
            out = Some(NumOut::Step(b + if up { step } else { -step }));
            draft = None;
            // Left picked, so typing replaces it.
            ui.ctx().data_mut(|d| d.insert_temp(fresh, true));
        } else if esc {
            draft = None;
        }
    }
    // Enter and Tab finish the box themselves, so they are no click away.
    let finished = ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Tab));
    if resp.lost_focus() {
        // Enter finishes the box and goes no further: the page behind would take it for Play.
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    }
    if resp.lost_focus() && out.is_none() && !finished && draft.is_some() && !crate::app::controls::away_keeps() {
        draft = None;
    }
    if resp.lost_focus() && out.is_none() {
        if let Some(t) = draft.take() {
            let t = t.trim();
            if let Ok(v) = t.parse::<f64>() {
                if v.is_finite() {
                    out = Some(NumOut::Set(v));
                }
            }
        }
    }
    ui.ctx().data_mut(|d| {
        match &draft {
            Some(t) => {
                d.insert_temp(draft_id, t.clone());
            }
            None => {
                d.remove_temp::<String>(draft_id);
            }
        }
    });
    out
}

/// The height of a number box's cell: its name above, then the box.
pub fn cell_height(ui: &Ui, s: Skin) -> f32 {
    ui.painter().layout_no_wrap("X".into(), font(s.look, 700, s.look.metrics().fs_small), s.pal.muted).size().y + 3.0 + 28.0
}

/// A row of two cells with a gap of 8 between them (`.sy-grid`), each as wide as the other.
pub fn two_cells(ui: &mut Ui, s: Skin) -> (Rect, Rect) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, cell_height(ui, s)), Sense::hover());
    let col = ((w - 8.0) / 2.0).floor();
    (Rect::from_min_size(r.min, vec2(col, r.height())), Rect::from_min_size(pos2(r.left() + col + 8.0, r.top()), vec2(col, r.height())))
}

/// Number boxes laid out in rows as the room allows: two to a row in a side dock, three at 440 wide, all six in a row along the bottom.
/// Ask for each box's room with `next`; a row is made when its first box is asked for.
pub struct Cells {
    per_row: usize,
    col: usize,
    row: Rect,
    cell_w: f32,
}

impl Cells {
    pub fn new(ui: &Ui, max: usize) -> Cells {
        let w = ui.available_width();
        let per_row = crate::app::dock::flow::cells_per_row(w, 120.0, 8.0, max);
        Cells { per_row, col: 0, row: Rect::NOTHING, cell_w: ((w - 8.0 * (per_row - 1) as f32) / per_row as f32).floor().min(170.0) }
    }

    pub fn next(&mut self, ui: &mut Ui, s: Skin) -> Rect {
        if self.col == 0 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), cell_height(ui, s)), Sense::hover());
            self.row = r;
        }
        let r = Rect::from_min_size(pos2(self.row.left() + self.col as f32 * (self.cell_w + 8.0), self.row.top()), vec2(self.cell_w, self.row.height()));
        self.col = (self.col + 1) % self.per_row;
        r
    }
}

/// A small note in the faint colour (`.cv-tip`).
pub fn note(ui: &mut Ui, s: Skin, text: &str) {
    crate::app::controls::tip(ui, s, text);
}

/// A chip: a rounded button with words in it (`.al-pick`, `.cv-action`). `on` fills it with the chosen colour.
pub fn chip(ui: &mut Ui, s: Skin, id: Id, text: &str, on: bool, enabled: bool) -> egui::Response {
    let m = s.look.metrics();
    let g = ui.painter().layout_no_wrap(text.to_string(), font(s.look, 600, m.fs_small), if on { s.pal.chosen_fg } else { s.pal.text });
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 24.0), Sense::hover());
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    let p = ui.painter();
    let rad = if s.look == crate::app::shell::theme::Look::Cosy { 12.0 } else { m.radius_small };
    if on {
        p.rect_filled(r, cr(rad), s.pal.chosen_bg);
    } else if resp.hovered() && enabled {
        p.rect_filled(r, cr(rad), s.pal.hover_bg);
    }
    p.rect_stroke(r, cr(rad), Stroke::new(1.0, if on { s.pal.chosen_bg } else { s.pal.line }), StrokeKind::Inside);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp
}
