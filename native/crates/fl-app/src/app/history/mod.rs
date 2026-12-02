//! The History panel (`src/history/HistoryPanel.tsx`): every step you have taken, newest at the top. Click a step to go back to it; the
//! steps after it turn grey and stay for Redo until you draw something new. The rows are `model.rs`.

pub mod model;

use std::time::{SystemTime, UNIX_EPOCH};

use egui::{pos2, vec2, CornerRadius, Id, Sense, Stroke, StrokeKind, Ui};

use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout_fit, themed_scroll, with_alpha};
use model::{build_rows, clock_words, jump_words, steps_from, when_words, RowState};

const ROW_H: f32 = 30.0;

pub struct HistoryPanel;

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

impl Panel for HistoryPanel {
    fn id(&self) -> &str {
        "history"
    }
    fn title(&self) -> &str {
        "History"
    }
    fn icon(&self) -> &str {
        "history"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let small = cx.look.metrics().fs_small;
        let radius = CornerRadius::same(cx.look.metrics().radius_small.round() as u8);
        let (done, undone, inside) = {
            let st = cx.store.borrow();
            let (d, u) = st.history_list();
            (d, u, st.nested_tag().is_some())
        };
        let rows = build_rows(&done, &undone);
        let now = now_ms();
        let full = ui.max_rect();
        ui.allocate_rect(full, Sense::hover());
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink(8.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        controls::tip(ui, sk, "The steps after the one you pick turn grey. Redo brings them back, until you draw something new.");
        if inside {
            ui.add_space(4.0);
            controls::tip(ui, sk, "These are the steps of what you are editing inside the drawing.");
        }
        // Room between the words and the first row, the same as the other lists have.
        ui.add_space(8.0);
        let mut jump: Option<Option<u64>> = None;
        let list_h = ui.available_height().max(40.0);
        themed_scroll(ui, &pal, "history-list", |ui| {
            ui.set_min_height(list_h.min(ROW_H));
            for r in &rows {
                let steps = steps_from(&rows, r.id);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let resp = ui.interact(rect, Id::unique(("hi-step", r.id)), Sense::click());
                let current = r.state == RowState::Current;
                let p = ui.painter();
                if current {
                    p.rect_filled(rect, radius, pal.chosen_bg);
                    p.rect_stroke(rect, radius, Stroke::new(1.0, pal.line), StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(rect, radius, pal.hover_bg);
                }
                // The dot: filled for done, the accent for the step you are at, a ring for undone.
                let dot = pos2(rect.left() + 14.0, rect.center().y);
                match r.state {
                    RowState::Current => {
                        p.circle_filled(dot, 4.0, pal.accent);
                    }
                    RowState::Done => {
                        p.circle_filled(dot, 4.0, pal.muted);
                    }
                    RowState::Undone => {
                        p.circle_stroke(dot, 3.0, Stroke::new(2.0, pal.muted));
                    }
                }
                let when = r.at.map(|a| when_words(a, now)).unwrap_or_default();
                let when_col = if current { with_alpha(pal.chosen_fg, 0.7) } else { pal.muted };
                let wg = p.layout_no_wrap(when, font(cx.look, 400, small), when_col);
                p.galley(pos2(rect.right() - wg.size().x - 8.0, rect.center().y - wg.size().y / 2.0), wg.clone(), egui::Color32::PLACEHOLDER);
                let (col, weight) = match r.state {
                    RowState::Current => (pal.chosen_fg, 700),
                    RowState::Done => (pal.text, 400),
                    RowState::Undone => (pal.muted, 400),
                };
                let lg = layout_fit(p, &r.label, font(cx.look, weight, cx.look.metrics().fs), col, (rect.width() - 32.0 - wg.size().x - 16.0).max(20.0), r.state == RowState::Undone);
                p.galley(pos2(rect.left() + 28.0, rect.center().y - lg.size().y / 2.0), lg, egui::Color32::PLACEHOLDER);
                let tip = format!("{}{}", jump_words(steps), r.at.map(|a| format!(" ({})", clock_words(a))).unwrap_or_default());
                let resp = crate::app::timeline::a11y::button(resp.on_hover_text(tip), format!("{}, {}", r.label, jump_words(steps)));
                if resp.clicked() {
                    jump = Some(r.id);
                }
            }
            // Under the one row, inside the list, so it is never pushed past the bottom of the panel.
            if rows.len() == 1 && done.is_empty() && undone.is_empty() {
                ui.add_space(8.0);
                controls::tip(ui, sk, "Nothing to show yet. Draw something and each step will appear here.");
            }
        });
        if let Some(id) = jump {
            cx.store.borrow_mut().jump_to_step(id);
        }
    }
}
