//! The row of tabs under the menus: one tab for each open drawing, a button to start another, and a list for when there are many.
//! It only draws and says what was pressed; `files/ctl_tabs.rs` does what is asked.

use egui::{pos2, vec2, CornerRadius, Rect, Sense, Ui};

use crate::app::shell::icons::Icons;
use crate::app::shell::switcher;
use crate::app::shell::theme::{font, Look, Palette};

/// How tall the row is.
pub const ROW_H: f32 = 34.0;
const MAX_W: f32 = 200.0;
const MIN_W: f32 = 84.0;
const GAP: f32 = 2.0;
const END_W: f32 = 70.0;

/// One tab to show.
#[derive(Clone, Debug, PartialEq)]
pub struct RowTab {
    pub id: u64,
    pub label: String,
    pub tip: String,
    pub dirty: bool,
}

/// What was pressed.
#[derive(Debug, Default, PartialEq)]
pub struct RowOut {
    /// A tab was clicked: bring it forward.
    pub switch: Option<u64>,
    /// A tab's cross, or a middle-click on it: close it.
    pub close: Option<u64>,
    /// The plus: start a new drawing.
    pub new_tab: bool,
    /// The list button, with where it is (so the list opens under it).
    pub list: Option<Rect>,
    /// A tab dragged along the row: move it to this place.
    pub reorder: Option<(u64, usize)>,
    /// A right-click on a tab: its menu, opening here.
    pub menu: Option<(u64, egui::Pos2)>,
}

/// The plus and the empty part of the row after it, up to the list button, when the tabs end at `x`.
pub fn free_space(area: Rect, x: f32) -> Rect {
    Rect::from_min_max(pos2(x, area.top() + 4.0), pos2((area.right() - 32.0).max(x + 32.0), area.bottom()))
}

/// Where a tab dragged along the row belongs: the place whose tab is under the pointer (`rects` are the shown tabs left to right, with
/// their place in the whole list). None while it is still over its own place, or off the row.
pub fn drag_target(rects: &[(usize, Rect)], from: usize, x: f32) -> Option<usize> {
    let first = rects.first()?;
    let last = rects.last()?;
    let to = if x < first.1.left() {
        first.0
    } else if x > last.1.right() {
        last.0
    } else {
        rects.iter().find(|(_, r)| x >= r.left() && x <= r.right() + GAP).map(|(i, _)| *i)?
    };
    (to != from).then_some(to)
}

/// How many tabs there is room for, and how wide each is.
pub fn fit(avail: f32, n: usize) -> (usize, f32) {
    if n == 0 {
        return (0, MAX_W);
    }
    let room = (avail - END_W).max(MIN_W);
    let room_for = ((room / (MIN_W + GAP)).floor() as usize).max(1);
    let shown = n.min(room_for);
    ((shown), ((room / shown as f32) - GAP).clamp(MIN_W, MAX_W))
}

/// The tabs that get a place in the row: the first ones that fit, but the one in front always has one (it takes the last place).
pub fn slots(tabs: &[RowTab], active: usize, shown: usize) -> Vec<usize> {
    let ids: Vec<String> = tabs.iter().map(|t| t.id.to_string()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let current = tabs.get(active).map(|t| t.id.to_string()).unwrap_or_default();
    switcher::slots(&ids, &current, shown.max(1)).0
}

/// Draws the row into the panel `ui` and says what was pressed.
pub fn show(ui: &mut Ui, tabs: &[RowTab], active: usize, pal: &Palette, look: Look, icons: &mut Icons) -> RowOut {
    let mut out = RowOut::default();
    let m = look.metrics();
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let (shown, w) = fit(area.width(), tabs.len());
    let places = slots(tabs, active, shown);
    let radius = m.radius_small.round() as u8 + 2;
    let top_round = CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 };
    let mut x = area.left();
    // A layer or an artboard dragged over a tab: that tab lights up, ready to take it.
    let drop_over = crate::app::files::ctl::send_impl::hovered_tab(ui.ctx());
    // A word under the place a drag is over, on top of whatever is below, so it's plain what letting go will do.
    let drop_word = |ui: &Ui, r: Rect, text: &str| {
        let words = ui.painter().layout_no_wrap(text.into(), font(look, 600, m.fs_small), pal.chosen_fg);
        let size = words.size() + vec2(16.0, 8.0);
        let x = (r.left() + 6.0).min(area.right() - size.x).max(area.left());
        let pill = Rect::from_min_size(pos2(x, r.bottom() + 6.0), size);
        let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("tab-drop-word")));
        fg.rect_filled(pill, CornerRadius::same(radius), pal.chosen_bg);
        fg.galley(pill.min + vec2(8.0, 4.0), words, egui::Color32::PLACEHOLDER);
    };
    let mut rects = Vec::new();
    let mut placed: Vec<(usize, Rect)> = Vec::new();
    let mut dragging: Option<(usize, u64, f32)> = None;
    for i in places {
        let t = &tabs[i];
        let on = i == active;
        let r = Rect::from_min_size(pos2(x, area.top() + 4.0), vec2(w, ROW_H - 4.0));
        let resp = ui.interact(r, egui::Id::unique(("tab-row-tab", t.id)), Sense::click_and_drag());
        placed.push((i, r));
        if resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                dragging = Some((i, t.id, p.x));
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if resp.secondary_clicked() {
            out.menu = Some((t.id, resp.interact_pointer_pos().unwrap_or(r.left_bottom())));
        }
        crate::app::shell::pointer::hand(&resp);
        let hot = resp.hovered();
        if !on {
            rects.push((t.id, r));
        }
        if on {
            ui.painter().rect_filled(r, top_round, pal.chosen_bg);
            if resp.dragged() {
                ui.painter().rect_stroke(r.shrink(1.0), top_round, egui::Stroke::new(2.0, pal.chosen_fg.gamma_multiply(0.5)), egui::StrokeKind::Inside);
            }
        } else if resp.dragged() {
            // Picked up: it stands out from the row while it moves.
            ui.painter().rect_filled(r, top_round, pal.hover_bg);
            ui.painter().rect_stroke(r.shrink(1.0), top_round, egui::Stroke::new(2.0, pal.chosen_bg), egui::StrokeKind::Inside);
        } else if drop_over == Some(t.id) {
            ui.painter().rect_filled(r, top_round, pal.chosen_bg.gamma_multiply(0.35));
            ui.painter().rect_stroke(r.shrink(1.0), top_round, egui::Stroke::new(2.0, pal.chosen_bg), egui::StrokeKind::Inside);
            drop_word(ui, r, "Let go to copy it here");
        } else if hot {
            ui.painter().rect_filled(r, top_round, pal.hover_bg);
        }
        let fg = if on { pal.chosen_fg } else { pal.muted };
        // The unsaved dot, then the name, cut short with dots when it does not fit, and the cross.
        let mut left = r.left() + 12.0;
        if t.dirty {
            ui.painter().circle_filled(pos2(left + 3.0, r.center().y), 3.5, pal.rose);
            left += 14.0;
        }
        let cross_w = 24.0;
        let g = crate::app::shell::widgets::layout_fit(ui.painter(), &t.label, font(look, 600, m.fs_small), fg, (r.right() - cross_w - left).max(10.0), false);
        ui.painter().galley(pos2(left, r.center().y - g.size().y / 2.0), g, egui::Color32::PLACEHOLDER);
        if on || hot {
            let c = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(18.0, 18.0));
            let cr = ui.interact(c, egui::Id::unique(("tab-row-close", t.id)), Sense::click());
            crate::app::shell::pointer::hand(&cr);
            if cr.hovered() {
                ui.painter().rect_filled(c, CornerRadius::same(9), if on { pal.hover_bg } else { pal.panel_2 });
            }
            icons.paint_at(ui, "close", c.center(), 11.0, fg);
            if cr.clicked() {
                out.close = Some(t.id);
            }
        }
        if resp.middle_clicked() {
            out.close = Some(t.id);
        } else if resp.clicked() && out.close.is_none() && !on {
            out.switch = Some(t.id);
        }
        if !resp.dragged() {
            resp.on_hover_text(&t.tip);
        }
        x += w + GAP;
    }
    // The plus and the empty row after it take a drop too: a new drawing. While a drag is over them a tab-to-be shows there.
    let free = free_space(area, x);
    rects.push((crate::app::files::ctl::send_impl::NEW_TAB, free));
    crate::app::files::ctl::send_impl::publish_tabs(ui.ctx(), rects);
    if drop_over == Some(crate::app::files::ctl::send_impl::NEW_TAB) {
        let r = Rect::from_min_size(free.min, vec2(free.width().min(w), free.height()));
        ui.painter().rect_filled(r, top_round, pal.chosen_bg.gamma_multiply(0.35));
        ui.painter().rect_stroke(r.shrink(1.0), top_round, egui::Stroke::new(2.0, pal.chosen_bg), egui::StrokeKind::Inside);
        drop_word(ui, r, "Let go to start a new drawing");
    }
    // A tab follows the pointer along the row, trading places as it goes, like a browser's.
    if let Some((from, id, x)) = dragging {
        if let Some(to) = drag_target(&placed, from, x) {
            out.reorder = Some((id, to));
            ui.ctx().request_repaint();
        }
    }
    // The plus, right after the last tab.
    let plus = Rect::from_center_size(pos2(x + 16.0, area.top() + ROW_H / 2.0 + 2.0), vec2(28.0, 26.0));
    let pr = ui.interact(plus, egui::Id::unique("tab-row-new"), Sense::click());
    crate::app::shell::pointer::hand(&pr);
    if pr.hovered() {
        ui.painter().rect_filled(plus, CornerRadius::same(radius), pal.hover_bg);
    }
    icons.paint_at(ui, "plus", plus.center(), 14.0, pal.text);
    if pr.clicked() {
        out.new_tab = true;
    }
    pr.on_hover_text("New drawing");
    // The list, at the right end.
    let list = Rect::from_center_size(pos2(area.right() - 16.0, area.top() + ROW_H / 2.0 + 2.0), vec2(28.0, 26.0));
    let lr = ui.interact(list, egui::Id::unique("tab-row-list"), Sense::click());
    crate::app::shell::pointer::hand(&lr);
    if lr.hovered() {
        ui.painter().rect_filled(list, CornerRadius::same(radius), pal.hover_bg);
    }
    icons.paint_at(ui, "chevron-down", list.center(), 13.0, pal.text);
    if lr.clicked() {
        out.list = Some(list);
    }
    lr.on_hover_text("All open drawings");
    out
}

/// What the list shows.
pub struct ListRow {
    pub text: String,
    pub front: bool,
}

/// The list of every open drawing, hanging under its button. Returns the one that was picked (by place), and whether to close the list.
pub fn list(ctx: &egui::Context, at: Rect, rows: &[ListRow], pal: &Palette, look: Look) -> (Option<usize>, bool) {
    let m = look.metrics();
    let mut pick = None;
    let w = 280.0;
    let pos = pos2((at.right() - w).max(8.0), at.bottom() + 4.0);
    let resp = egui::Area::new(egui::Id::unique("tab-row-list-popup")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        egui::Frame::new()
            .fill(pal.panel)
            .stroke(egui::Stroke::new(1.0, pal.line))
            .corner_radius(CornerRadius::same(m.radius.round() as u8))
            .shadow(pal.shadow.egui())
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(w - 12.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                for (i, r) in rows.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(w - 12.0, 28.0), Sense::click());
                    crate::app::shell::pointer::hand(&resp);
                    if r.front {
                        ui.painter().rect_filled(rect, CornerRadius::same(m.radius_small.round() as u8), pal.chosen_bg);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(m.radius_small.round() as u8), pal.hover_bg);
                    }
                    let g = crate::app::shell::widgets::layout_fit(ui.painter(), &r.text, font(look, 600, m.fs_small), if r.front { pal.chosen_fg } else { pal.text }, rect.width() - 20.0, false);
                    ui.painter().galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, egui::Color32::PLACEHOLDER);
                    if resp.clicked() {
                        pick = Some(i);
                    }
                }
            });
    });
    let outside = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().is_some_and(|p| !resp.response.rect.contains(p) && !at.contains(p));
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    (pick, pick.is_some() || outside || esc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64) -> RowTab {
        RowTab { id, label: format!("t{id}"), tip: String::new(), dirty: false }
    }

    #[test]
    fn a_few_tabs_get_the_widest_room_and_many_squeeze_to_the_least() {
        assert_eq!(fit(1400.0, 3).0, 3);
        assert_eq!(fit(1400.0, 3).1, MAX_W);
        let (shown, w) = fit(1000.0, 30);
        assert!(shown < 30, "the rest wait in the list");
        assert!(w >= MIN_W);
        assert_eq!(fit(1000.0, 0).0, 0);
    }

    #[test]
    fn a_dragged_tab_takes_the_place_of_the_tab_under_the_pointer() {
        let r = |x: f32| Rect::from_min_size(pos2(x, 0.0), vec2(100.0, 30.0));
        // Places 0, 1 and 4 are in the row (2 and 3 wait in the list).
        let rects = vec![(0, r(0.0)), (1, r(102.0)), (4, r(204.0))];
        assert_eq!(drag_target(&rects, 0, 50.0), None, "still over its own place");
        assert_eq!(drag_target(&rects, 0, 150.0), Some(1));
        assert_eq!(drag_target(&rects, 0, 250.0), Some(4));
        assert_eq!(drag_target(&rects, 4, -20.0), Some(0), "past the left end: the first place");
        assert_eq!(drag_target(&rects, 0, 900.0), Some(4), "past the right end: the last place");
        assert_eq!(drag_target(&[], 0, 10.0), None);
    }

    #[test]
    fn the_plus_and_the_row_after_it_take_a_drop_however_many_tabs_there_are() {
        for (width, n) in [(1400.0, 1), (1400.0, 3), (1000.0, 30)] {
            let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, ROW_H));
            let (shown, w) = fit(width, n);
            let x = shown as f32 * (w + GAP);
            let free = free_space(area, x);
            assert!(free.contains(pos2(x + 16.0, ROW_H / 2.0 + 2.0)), "the plus, with {n} tabs");
            assert!(free.left() >= x && free.right() <= area.right(), "{free:?}");
        }
    }

    #[test]
    fn a_tiny_window_still_shows_the_front_tab() {
        assert_eq!(fit(10.0, 5).0, 1);
    }

    #[test]
    fn the_front_tab_always_has_a_place_even_past_the_end() {
        let tabs: Vec<RowTab> = (1..=9).map(tab).collect();
        let places = slots(&tabs, 8, 4);
        assert_eq!(places.len(), 4);
        assert!(places.contains(&8), "{places:?}");
        assert_eq!(slots(&tabs, 1, 4), vec![0, 1, 2, 3]);
        assert_eq!(slots(&tabs[..3], 2, 4), vec![0, 1, 2]);
    }
}
