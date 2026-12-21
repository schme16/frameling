//! The command palette's looks (`CommandPalette.tsx`, the `.ui-palette` rules in `ui.css`): a search box over a list of rows,
//! each with its name, a plain-words line, the part of the app it is in and its shortcut. What it finds and in what order is
//! `palette.rs`; this only draws the rows it is given and says what the person did.

use egui::{Area, Color32, Context, CornerRadius, Id, Key, Modifiers, Order, Rect, Sense, TextEdit, UiBuilder, pos2, vec2};
use crate::app::shell::pointer::PointerExt;

use super::icons::Icons;
use super::theme::{Look, Palette, font, mono};
use super::widgets::{CapLook, caps_width, layout, layout_fit, layout_spaced, paint_caps, small_caps_font, with_alpha};

/// One row, ready to draw.
pub struct Row {
    pub label: String,
    pub description: String,
    pub category: String,
    /// The heading to list it under when nothing is typed.
    pub group: String,
    pub is_help: bool,
    /// A row of Preferences, found from the palette.
    pub is_setting: bool,
    pub enabled: bool,
    /// What would turn a greyed command on (or that the native app doesn't do it yet), shown where its description would be.
    pub why: Option<String>,
    /// The first shortcut, as key cap labels.
    pub caps: Vec<String>,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub query: String,
    pub at: usize,
    /// The list should scroll the picked row into view (set by the arrow keys).
    pub scroll_to: bool,
    /// Take the keyboard on the next frame (just opened).
    pub focus: bool,
}

#[derive(Default)]
pub struct Outcome {
    pub query_changed: bool,
    pub choose: Option<usize>,
    pub close: bool,
}

const SEARCH_H: f32 = 58.0;
const ROW_H: f32 = 32.0;
const HEAD_H: f32 = 27.0;

/// Draws the palette over everything, and reports what happened.
pub fn show(ctx: &Context, st: &mut State, rows: &[Row], pal: &Palette, look: Look, icons: &mut Icons) -> Outcome {
    let mut out = Outcome::default();
    let screen = ctx.content_rect();
    let m = look.metrics();

    // The arrow keys and Enter are the palette's, so they are taken before the text box can use them.
    let (down, up, enter, esc, home) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::COMMAND, Key::Home),
        )
    });
    if down && !rows.is_empty() {
        st.at = (st.at + 1).min(rows.len() - 1);
        st.scroll_to = true;
    }
    if up {
        st.at = st.at.saturating_sub(1);
        st.scroll_to = true;
    }
    if home {
        st.at = 0;
        st.scroll_to = true;
    }
    if enter && !rows.is_empty() {
        out.choose = Some(st.at.min(rows.len() - 1));
    }
    if esc {
        out.close = true;
    }

    // The dim wash behind: a click on it closes the palette.
    Area::new(Id::unique("palette-backdrop")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click());
        crate::app::shell::frost::paint(ctx, ui.painter(), screen);
        ui.painter().rect_filled(screen, 0.0, pal.backdrop());
        if r.clicked() {
            out.close = true;
        }
    });

    let width = (screen.width() - 48.0).min(620.0);
    let max_h = (screen.height() * 0.76).min(520.0);
    let radius = m.radius + if look == Look::Cosy { 4.0 } else { 0.0 };
    let list_h: f32 = {
        let mut h = 12.0;
        let mut last = "";
        for r in rows {
            let head = if st.query.trim().is_empty() && r.group != last { HEAD_H } else { 0.0 };
            last = &r.group;
            h += head + ROW_H;
        }
        if rows.is_empty() { h + 28.0 * 2.0 + 22.0 + 6.0 + 18.0 } else { h }
    };
    let height = (SEARCH_H + 1.0 + list_h).min(max_h);
    let top = screen.top() + (screen.height() * 0.12).round();
    let rect = Rect::from_min_size(pos2(screen.center().x - width / 2.0, top), vec2(width, height));

    Area::new(Id::unique("palette")).order(Order::Tooltip).fixed_pos(rect.min).show(ctx, |ui| {
        ui.set_clip_rect(rect.expand(40.0));
        let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        let p = ui.painter().clone();
        let p = &p;
        p.add(super::widgets::shadow_shape(rect, radius, &pal.shadow));
        p.rect_filled(rect, radius, pal.panel);
        p.rect_stroke(rect, radius, egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);

        // The search row: a magnifier, the box, and an Esc cap.
        let search = Rect::from_min_size(rect.min, vec2(width, SEARCH_H));
        p.line_segment([pos2(search.left() + 1.0, search.bottom()), pos2(search.right() - 1.0, search.bottom())], egui::Stroke::new(1.0, pal.line_soft));
        icons.paint_at(ui, "search", pos2(search.left() + 16.0 + 9.0, search.center().y), 18.0, pal.muted);
        let esc_g = layout(p, "Esc", mono(11.0), pal.muted);
        let esc_r = Rect::from_center_size(pos2(search.right() - 16.0 - (esc_g.size().x + 12.0) / 2.0, search.center().y), vec2(esc_g.size().x + 12.0, esc_g.size().y + 4.0 + 2.0));
        p.rect_stroke(esc_r, 6.0, egui::Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        p.galley(esc_r.center() - esc_g.size() / 2.0, esc_g, Color32::PLACEHOLDER);
        let input_r = Rect::from_min_max(pos2(search.left() + 16.0 + 18.0 + 10.0, search.top() + 12.0), pos2(esc_r.left() - 10.0, search.bottom() - 12.0));
        let te = TextEdit::singleline(&mut st.query)
            .id(Id::unique("palette-input"))
            .font(font(look, 400, 16.0))
            .text_color(pal.text)
            .hint_text(egui::RichText::new("What would you like to do?").color(pal.faint));
        // The whole row up to the Esc cap takes the press, not only where the words are.
        let row = Rect::from_min_max(search.min, pos2(esc_r.left() - 2.0, search.bottom()));
        let resp = crate::app::controls::edit_in(ui, row, input_r, te);
        if st.focus {
            resp.request_focus();
            st.focus = false;
        }
        if resp.changed() {
            out.query_changed = true;
            st.at = 0;
            st.scroll_to = true;
        }
        // The box is the only thing that takes the keyboard here, so its ring is a gold line under the whole row.
        if resp.has_focus() {
            ui.painter().line_segment([pos2(search.left() + 1.0, search.bottom() - 1.0), pos2(search.right() - 1.0, search.bottom() - 1.0)], egui::Stroke::new(2.0, pal.focus));
        }

        // The list.
        let list_rect = Rect::from_min_max(pos2(rect.left() + 1.0, search.bottom() + 1.0), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        draw_list(&mut child, st, rows, pal, look, icons, &mut out);
    });
    out
}

fn draw_list(ui: &mut egui::Ui, st: &mut State, rows: &[Row], pal: &Palette, look: Look, icons: &mut Icons, out: &mut Outcome) {
    let m = look.metrics();
    let typing = !st.query.trim().is_empty();
    super::widgets::themed_scroll(ui, pal, "palette-list", |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(6.0);
        let inner_w = ui.available_width() - 12.0;
        if rows.is_empty() {
            ui.add_space(28.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0 + 6.0 + 18.0), Sense::hover());
            icons.paint_at(ui, "search", pos2(r.center().x, r.top() + 11.0), 22.0, pal.muted);
            let g = layout(ui.painter(), "Nothing called that yet. Try fewer or different words.", font(look, 400, m.fs), pal.muted);
            ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 28.0), g, Color32::PLACEHOLDER);
            return;
        }
        let mut last = String::new();
        for (i, row) in rows.iter().enumerate() {
            if !typing && row.group != last {
                let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
                let g = layout_spaced(ui.painter(), &row.group.to_uppercase(), small_caps_font(look), pal.faint, 0.88);
                ui.painter().galley(pos2(hr.left() + 6.0 + 10.0, hr.top() + 8.0), g, Color32::PLACEHOLDER);
            }
            last = row.group.clone();
            let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            let rr = Rect::from_min_max(pos2(rr.left() + 6.0, rr.top()), pos2(rr.left() + 6.0 + inner_w, rr.bottom()));
            let resp = ui.interact(rr, Id::unique(("palette-row", i)), Sense::click()).hand();
            if resp.hovered() && ui.input(|i| i.pointer.delta().length_sq() > 0.0) && st.at != i {
                st.at = i;
            }
            if resp.clicked() {
                st.at = i;
                out.choose = Some(i);
            }
            let active = st.at == i;
            if active && st.scroll_to {
                ui.scroll_to_rect(rr.expand2(vec2(0.0, 6.0)), None);
                st.scroll_to = false;
            }
            draw_row(ui, rr, row, active, typing, pal, look, icons);
        }
        ui.add_space(6.0);
    });
}

fn draw_row(ui: &egui::Ui, rr: Rect, row: &Row, active: bool, typing: bool, pal: &Palette, look: Look, icons: &mut Icons) {
    let m = look.metrics();
    let p = ui.painter();
    // A picked row is gold with dark words; a greyed one is faint, and picked it takes the hover colour instead.
    let (bg, fg) = match (active, row.enabled) {
        (true, true) => (Some(pal.chosen_bg), pal.chosen_fg),
        (true, false) => (Some(pal.hover_bg), pal.faint),
        (false, true) => (None, pal.text),
        (false, false) => (None, pal.faint),
    };
    if let Some(bg) = bg {
        p.rect_filled(rr, CornerRadius::same(m.radius_small.round() as u8), bg);
    }
    let cy = rr.center().y;
    let mut right = rr.right() - 10.0;
    // The shortcut, at the far end.
    if !row.caps.is_empty() {
        // On a picked row the caps are see-through with a border in the row's own colour, greyed or not.
        let cl = if active { CapLook::picked(fg, 1.0) } else { CapLook::plain(pal) };
        right = paint_caps(p, &row.caps, right, cy, look, cl) - 12.0;
    }
    // The part of the app, when something is typed.
    if typing {
        let name = if row.is_help { "Help" } else { row.category.as_str() };
        let g = layout(p, name, font(look, 400, 11.0), with_alpha(fg, 0.65));
        p.galley(pos2(right - g.size().x, cy - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
        right -= g.size().x + 12.0;
    }
    let mut x = rr.left() + 10.0;
    if row.is_help || row.is_setting {
        icons.paint_at(ui, if row.is_help { "help" } else { "sliders" }, pos2(x + 7.5, cy), 15.0, fg);
        x += 15.0 + 10.0;
    }
    let label = layout(p, &row.label, font(look, 700, m.fs), fg);
    let lw = label.size().x;
    p.galley(pos2(x, cy - label.size().y / 2.0), label, Color32::PLACEHOLDER);
    x += lw + 10.0;
    // The plain words, or what a greyed one needs.
    let (words, alpha, italics) = match &row.why {
        Some(w) => (w.as_str(), 1.0, true),
        None => (row.description.as_str(), 0.7, false),
    };
    if !words.is_empty() && right - x > 20.0 {
        let g = layout_fit(p, words, font(look, 400, m.fs_small), with_alpha(fg, alpha), right - x, italics);
        p.galley(pos2(x, cy - g.size().y / 2.0 + 0.5), g, Color32::PLACEHOLDER);
    }
    let _ = caps_width; // the caps are measured inside paint_caps
}
