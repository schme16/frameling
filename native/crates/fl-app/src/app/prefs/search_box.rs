//! The search box at the top of Preferences and the list it fills (`PrefsSearchBox.tsx`, `prefsSearchBox.css`). It feels like the
//! command palette: type, the matches fall into place under their page, up and down move, Enter goes there. What matches is `search.rs`.

use egui::{Color32, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use crate::app::shell::pointer::PointerExt;
use fl_doc::keys;

use crate::app::shell::theme::font;
use crate::app::shell::widgets::{CapLook, layout, layout_fit, paint_caps, with_alpha};

use super::index::{Kind, PrefRow};
use super::pages::Page;
use super::search::{Hit, found_said};
use super::widgets::{Btn, Cx, button, cr};

#[derive(Default)]
pub struct Outcome {
    pub changed: bool,
    pub go: Option<usize>,
    pub help_instead: bool,
    pub escape_cleared: bool,
}

/// How far the first line of the text sits above where egui would centre it, so its letters land where the browser puts them.
const TEXT_UP: f32 = 0.5;

/// Draws the box (inside the row `r`). The arrow keys and Enter are the list's, so they are taken before the box can use them.
pub fn draw_box(ui: &mut Ui, cx: &mut Cx, r: Rect, query: &mut String, focus: &mut bool, hits: usize, at: &mut usize, id: Id) -> Outcome {
    let m = cx.look.metrics();
    let pal = cx.pal;
    let mut out = Outcome::default();
    let searching = !query.trim().is_empty();
    if searching {
        let (down, up, enter, esc) = ui.ctx().input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)));
        if down && hits > 0 {
            *at = (*at + 1).min(hits - 1);
        }
        if up {
            *at = at.saturating_sub(1);
        }
        if enter {
            if hits > 0 { out.go = Some((*at).min(hits - 1)) } else { out.help_instead = true }
        }
        if esc {
            query.clear();
            out.escape_cleared = true;
            out.changed = true;
        }
    }
    let w = (r.width() - 30.0).min(460.0);
    // `height: var(--ui-control-h)` plus the border on the box, 32 tall in the cosy look.
    let box_h = m.control_h + 2.0;
    // 14 of padding inside the window's one-pixel border.
    let box_r = Rect::from_min_size(pos2(r.left() + 15.0, r.center().y - box_h / 2.0), vec2(w, box_h));
    let p = ui.painter().clone();
    p.rect_filled(box_r, cr(m.radius_small), pal.bg);
    let te = egui::TextEdit::singleline(query).id(id).frame(egui::Frame::NONE).margin(0.0).font(font(cx.look, 400, m.fs)).text_color(pal.text).hint_text(egui::RichText::new("Search settings: dark mode, smoothing, hotkeys...").color(pal.faint)).desired_width(w - 40.0).align(egui::Align2::LEFT_CENTER);
    // The text starts 33 in (border and `padding-left: 32px`) and sits in the middle of the box.
    let resp = ui.put(Rect::from_min_max(pos2(box_r.left() + 33.0, box_r.top() + TEXT_UP), pos2(box_r.right() - 9.0, box_r.top() + TEXT_UP + 26.0)), te);
    if *focus {
        // Asked for until it has it: the window's first frame is only for measuring.
        resp.request_focus();
        if resp.has_focus() {
            *focus = false;
        }
    }
    let focused = resp.has_focus();
    p.rect_stroke(box_r, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    if focused {
        // The gold ring sits just outside the box (`outline: 2px solid var(--focus)`).
        p.rect_stroke(box_r, cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    // `left: 10px` and 15 wide, in the faint colour (`.ui-help-search`).
    cx.icons.paint_at(ui, "search", pos2(box_r.left() + 17.5, box_r.center().y), 15.0, pal.faint);
    if resp.changed() {
        *at = 0;
        out.changed = true;
    }
    out
}

/// The list of matches over the page. `caps` is each hit's first shortcut, for the commands.
#[allow(clippy::too_many_arguments)]
pub fn draw_results(ui: &mut Ui, cx: &mut Cx, area: Rect, rows: &[PrefRow], hits: &[Hit], caps: &dyn Fn(&PrefRow) -> Vec<String>, at: &mut usize, query: &str, scroll_to: &mut bool) -> Outcome {
    let m = cx.look.metrics();
    let pal = cx.pal;
    let mut out = Outcome::default();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 0.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    crate::app::shell::widgets::themed_scroll(&mut child, pal, "prefs-results", |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(6.0);
        let w = ui.available_width() - 12.0;
        if hits.is_empty() {
            ui.add_space(28.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
            cx.icons.paint_at(ui, "search", pos2(r.center().x, r.top() + 11.0), 22.0, pal.muted);
            let g = layout(ui.painter(), &format!("Nothing in Preferences is called {}. It may be in the help instead.", query.trim()), font(cx.look, 400, m.fs), pal.muted);
            ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 30.0), g, Color32::PLACEHOLDER);
            let b = Rect::from_center_size(pos2(r.center().x, r.top() + 84.0), vec2(210.0, m.control_h));
            if button(ui, cx, Id::unique("prefs-help-instead"), b, &Btn::new("Search the help for it").icon("help"), true) {
                out.help_instead = true;
            }
            return;
        }
        let mut last: Option<Page> = None;
        let mut last_cmd = false;
        for (i, h) in hits.iter().enumerate() {
            let row = &rows[h.row];
            let is_cmd = row.kind == Kind::Command;
            let head = if is_cmd { last_cmd = true; None } else { Some(row.page) };
            let new_section = if is_cmd { !last_cmd_seen(&last, last_cmd, i, hits, rows) } else { last != Some(row.page) };
            if new_section {
                let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::hover());
                let name = if is_cmd { "Shortcuts for commands" } else { row.page.name() };
                let icon = row.page.info().icon;
                cx.icons.paint_at(ui, if is_cmd { "keyboard" } else { icon }, pos2(hr.left() + 10.0 + 7.0, hr.top() + 14.0), 14.0, pal.faint);
                let g = crate::app::shell::widgets::layout_spaced(ui.painter(), &name.to_uppercase(), font(cx.look, 800, 11.0), pal.faint, 0.88);
                ui.painter().galley(pos2(hr.left() + 10.0 + 14.0 + 6.0, hr.top() + 8.0), g, Color32::PLACEHOLDER);
            }
            if let Some(p) = head {
                last = Some(p);
            }
            let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let rr = Rect::from_min_size(rr.min, vec2(w, rr.height()));
            let resp = ui.interact(rr, Id::unique(("prefs-hit", i)), Sense::click()).hand();
            if resp.hovered() && ui.input(|i| i.pointer.delta().length_sq() > 0.0) && *at != i {
                *at = i;
            }
            if resp.clicked() {
                out.go = Some(i);
            }
            let active = *at == i;
            if active && *scroll_to {
                ui.scroll_to_rect(rr.expand2(vec2(0.0, 6.0)), None);
                *scroll_to = false;
            }
            let (fg, soft) = if active { (pal.chosen_fg, with_alpha(pal.chosen_fg, 0.7)) } else { (pal.text, with_alpha(pal.text, 0.7)) };
            if active {
                ui.painter().rect_filled(rr, cr(m.radius_small), pal.chosen_bg);
            }
            let cy = rr.center().y;
            let mut right = rr.right() - 10.0;
            let cap = caps(row);
            if !cap.is_empty() {
                let cl = if active { CapLook::picked(fg, 1.0) } else { CapLook::plain(pal) };
                right = paint_caps(ui.painter(), &cap, right, cy, cx.look, cl) - 12.0;
            }
            let mut x = rr.left() + m.row_pad_x;
            let g = layout(ui.painter(), &row.label, font(cx.look, 700, m.fs), fg);
            ui.painter().galley(pos2(x, cy - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
            x += g.size().x + 10.0;
            if let (Some(group), true) = (&row.group, row.kind != Kind::Setting) {
                let g = layout(ui.painter(), group, font(cx.look, 400, 11.0), with_alpha(fg, 0.65));
                ui.painter().galley(pos2(x, cy - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
                x += g.size().x + 10.0;
            }
            if let Some(hint) = &row.hint {
                if right - x > 20.0 {
                    let g = layout_fit(ui.painter(), hint, font(cx.look, 400, m.fs_small), soft, right - x, false);
                    ui.painter().galley(pos2(x, cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                }
            }
        }
        ui.add_space(12.0);
    });
    let _ = found_said;
    let _ = keys::combo_parts;
    out
}

/// Whether the shortcuts-for-commands heading was already drawn (the commands come last, all under one heading).
fn last_cmd_seen(_last: &Option<Page>, _flag: bool, i: usize, hits: &[Hit], rows: &[PrefRow]) -> bool {
    i > 0 && rows[hits[i - 1].row].kind == Kind::Command
}
