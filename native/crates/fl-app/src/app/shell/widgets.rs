//! The small drawn pieces the palette and the menus share: text with a font and a colour, a text cut to fit with an ellipsis,
//! and key caps (`kbd` in `ui.css`). Drawn by hand so they match the Electron app's, not egui's.

use std::sync::Arc;
use crate::app::shell::pointer::PointerExt;

use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, CornerRadius, FontId, Galley, Id, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::theme::{Look, Palette, font, mono};

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, a0] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a0 as f32 * a).round() as u8)
}

/// The thin lines between the segments of a segmented control, so a row of words reads as one control with parts and not loose words.
/// `cells` are the segments left to right; a line is left out beside the chosen one, whose own fill is the edge. Every segmented
/// control draws these through here, so they all look alike.
pub fn segment_dividers(p: &Painter, pal: &Palette, cells: &[Rect], chosen: Option<usize>, fade: f32) {
    for (x, y0, y1) in divider_lines(cells, chosen) {
        p.line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(1.0, with_alpha(pal.line, fade)));
    }
}

/// Where the lines go: an x, and the top and bottom of each. None beside the chosen segment, and none at the ends.
pub fn divider_lines(cells: &[Rect], chosen: Option<usize>) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::new();
    for i in 0..cells.len().saturating_sub(1) {
        if chosen == Some(i) || chosen == Some(i + 1) {
            continue;
        }
        let (a, b) = (cells[i], cells[i + 1]);
        let x = ((a.right() + b.left()) / 2.0).round() - 0.5;
        let half = a.height().min(b.height()) * 0.3;
        out.push((x, a.center().y - half, a.center().y + half));
    }
    out
}

pub fn layout(p: &Painter, text: &str, f: FontId, color: Color32) -> Arc<Galley> {
    p.layout_no_wrap(text.to_string(), f, color)
}

/// Text cut at `width` with an ellipsis, on one line (`text-overflow: ellipsis`).
pub fn layout_fit(p: &Painter, text: &str, f: FontId, color: Color32, width: f32, italics: bool) -> Arc<Galley> {
    let mut job = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f, color, italics, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    p.layout_job(job)
}

/// Text with letters spaced out, for the small capital headings.
pub fn layout_spaced(p: &Painter, text: &str, f: FontId, color: Color32, spacing: f32) -> Arc<Galley> {
    let job = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f, color, extra_letter_spacing: spacing, ..Default::default() });
    p.layout_job(job)
}

/// Paints a galley with its left edge at `x`, centred on `y`. Returns the width.
pub fn text_left_mid(p: &Painter, x: f32, y: f32, g: &Arc<Galley>) -> f32 {
    p.galley(pos2(x, y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    g.size().x
}

/// How the key caps of a shortcut are coloured: on a plain row, or on a picked one (the transparent look with a border in the text colour).
#[derive(Clone, Copy)]
pub struct CapLook {
    pub fill: Color32,
    pub border: Color32,
    pub text: Color32,
}

impl CapLook {
    pub fn plain(p: &Palette) -> CapLook {
        CapLook { fill: p.raised, border: p.line, text: p.muted }
    }
    /// On a row that is picked: transparent, bordered in the row's own text colour.
    pub fn picked(text: Color32, alpha: f32) -> CapLook {
        CapLook { fill: Color32::TRANSPARENT, border: with_alpha(text, alpha), text: with_alpha(text, alpha) }
    }
}

const CAP_GAP: f32 = 3.0;

/// The width a row of key caps takes.
pub fn caps_width(p: &Painter, parts: &[String]) -> f32 {
    if parts.is_empty() {
        return 0.0;
    }
    parts.iter().map(|s| cap_size(p, s).x).sum::<f32>() + CAP_GAP * (parts.len() as f32 - 1.0)
}

fn cap_size(p: &Painter, s: &str) -> Vec2 {
    let g = layout(p, s, mono(11.0), Color32::WHITE);
    // min-width 18, padding 1px 5px, a 1px border and a 2px one underneath, line height 1.4.
    vec2((g.size().x + 10.0 + 2.0).max(18.0), (11.0f32 * 1.4).round() + 2.0 + 3.0)
}

/// Draws key caps ending at `right`, centred on `y`. Returns the left edge.
pub fn paint_caps(p: &Painter, parts: &[String], right: f32, y: f32, look: Look, cl: CapLook) -> f32 {
    let radius = (look.metrics().radius_small - 2.0).max(0.0);
    let mut x = right - caps_width(p, parts);
    let left = x;
    for s in parts {
        let g = layout(p, s, mono(11.0), cl.text);
        let sz = cap_size(p, s);
        let r = Rect::from_min_size(pos2(x, y - sz.y / 2.0), sz);
        p.rect_filled(r, radius, cl.fill);
        p.rect_stroke(r, radius, Stroke::new(1.0, cl.border), egui::StrokeKind::Inside);
        // The thicker bottom edge.
        p.line_segment([pos2(r.left() + radius, r.bottom() - 1.5), pos2(r.right() - radius, r.bottom() - 1.5)], Stroke::new(1.0, cl.border));
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 1.0 + (sz.y - 3.0 - 1.0 - g.size().y) / 2.0), g, Color32::PLACEHOLDER);
        x += sz.x + CAP_GAP;
    }
    left
}

/// A line of the small spaced capitals that head a group (`ui-palette-head`).
pub fn small_caps_font(look: Look) -> FontId {
    font(look, 800, 11.0)
}

/// The soft shadow under a floating box (`box-shadow: var(--shadow)`).
pub fn shadow_shape(rect: Rect, rounding: f32, d: &super::theme::Drop) -> Shape {
    Shape::from(d.egui().as_shape(rect, egui::CornerRadius::same(rounding.round().clamp(0.0, 255.0) as u8)))
}

/// A vertical scroll area with Frameling's scroll bar (`scrollbar-width: thin; scrollbar-color: var(--line) transparent`): a slim
/// thumb in the line colour on no track, a little brighter under the pointer. egui reads the bar's colours from the widget
/// colours, so they are set for this area only.
pub fn themed_scroll<R>(ui: &mut egui::Ui, pal: &Palette, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    themed_scroll_in(ui, pal, id, Fit::Fill, add)
}

/// A panel body whose section is exactly as tall as the body (it measures itself and the dock gives it that much): a clip with no bar.
/// A bar here would take its width from the rows, the rows would wrap differently without it, and the measured height would flip back
/// and forth every frame, so the panel shuddered. The Properties column scrolls, not this.
pub fn self_sized_scroll<R>(ui: &mut egui::Ui, pal: &Palette, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    themed_scroll_in(ui, pal, id, Fit::Whole, add)
}

/// The same, as tall as its rows and no taller than `max_height`: a pop-up menu that scrolls only when the window hasn't room for it.
pub fn themed_scroll_fit<R>(ui: &mut egui::Ui, pal: &Palette, id: impl std::hash::Hash + std::fmt::Debug, max_height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    themed_scroll_in(ui, pal, id, Fit::UpTo(max_height), add)
}

enum Fit {
    Fill,
    UpTo(f32),
    /// As tall as its rows already, so it never scrolls and has no bar.
    Whole,
}

fn themed_scroll_in<R>(ui: &mut egui::Ui, pal: &Palette, id: impl std::hash::Hash + std::fmt::Debug, fit: Fit, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    ui.scope(|ui| {
        let s = ui.style_mut();
        s.spacing.scroll = egui::style::ScrollStyle { bar_width: 8.0, bar_inner_margin: 2.0, bar_outer_margin: 0.0, handle_min_length: 28.0, ..egui::style::ScrollStyle::solid() };
        s.visuals.extreme_bg_color = Color32::TRANSPARENT;
        s.visuals.widgets.inactive.bg_fill = pal.line;
        s.visuals.widgets.hovered.bg_fill = pal.faint;
        s.visuals.widgets.active.bg_fill = pal.faint;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
            w.corner_radius = egui::CornerRadius::same(4);
        }
        match fit {
            Fit::UpTo(h) => egui::ScrollArea::vertical().id_salt(id).max_height(h).auto_shrink([true, true]).show(ui, add),
            Fit::Fill => egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, add),
            Fit::Whole => egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, add),
        }
    })
    .inner
}

#[cfg(test)]
mod scroll_tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    fn bar_drawn(menu_like: bool) -> bool {
        let ctx = egui::Context::default();
        let pal = Palette::from_theme(&super::super::theme::Themes::from_json(&serde_json::from_str(super::super::data::THEMES).unwrap()).list[0]);
        let mut found = false;
        for i in 0..6 {
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0))), time: Some(i as f64 * 0.5), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let ctx = ui.ctx().clone();
                egui::Area::new(egui::Id::unique("t")).order(egui::Order::Foreground).fixed_pos(pos2(100.0, 50.0)).show(&ctx, |ui| {
                    let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(300.0, 200.0));
                    ui.allocate_exact_size(rect.size(), egui::Sense::hover());
                    let inner = rect.shrink(7.0);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
                    child.set_clip_rect(inner.intersect(ui.clip_rect()));
                    themed_scroll(&mut child, &pal, "s", |ui| {
                        for _ in 0..30 {
                            let w = if menu_like { inner.width() } else { ui.available_width() };
                            ui.allocate_exact_size(vec2(w, 20.0), egui::Sense::hover());
                        }
                    });
                });
            });
            out.textures_delta.clear();
            found = out.shapes.iter().any(|s| format!("{:?}", s.shape).contains(&format!("{:?}", pal.line)));
        }
        found
    }

    #[test]
    fn the_scroll_bar_is_drawn_in_the_line_colour() {
        assert!(bar_drawn(false));
        // A row as wide as the whole box hides the bar in egui; the menu's rows take the room the bar leaves instead.
        assert!(!bar_drawn(true));
    }

    /// The width a body is given inside a 200 tall box when its rows add up to `rows` tall, after a few frames.
    fn body_width(self_sized: bool, rows: f32) -> f32 {
        let ctx = egui::Context::default();
        let pal = Palette::from_theme(&super::super::theme::Themes::from_json(&serde_json::from_str(super::super::data::THEMES).unwrap()).list[0]);
        let mut width = 0.0;
        for i in 0..6 {
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0))), time: Some(i as f64 * 0.5), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let inner = Rect::from_min_size(pos2(100.0, 50.0), vec2(300.0, 200.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
                let body = |ui: &mut egui::Ui| {
                    width = ui.available_width();
                    ui.allocate_exact_size(vec2(10.0, rows), egui::Sense::hover());
                };
                if self_sized {
                    self_sized_scroll(&mut child, &pal, "s", body);
                } else {
                    themed_scroll(&mut child, &pal, "s", body);
                }
            });
            out.textures_delta.clear();
        }
        width
    }

    #[test]
    fn a_self_sized_body_keeps_its_width_whether_or_not_it_overflows() {
        // The ordinary bar takes width from a body that is too tall, so rows that wrap on width change height as the bar comes and
        // goes; a self-sized panel measuring its own height would then never settle.
        assert!(body_width(false, 400.0) < body_width(false, 100.0), "the ordinary bar takes room");
        assert_eq!(body_width(true, 400.0), body_width(true, 100.0));
    }
}

// ---------------------------------------------------------------- the themed select

/// The look of today's drop-downs (`select` in the Preferences pages): a rounded box in the raised colour with a line round it, the
/// words at the left and a chevron at the right; the list that opens under it is the page's own panel colour with a thin grey edge
/// and square corners, as Chromium draws it. Everything here is worked out from the palette so the dock and timeline can use it too.
pub struct Select<'a> {
    pub id: Id,
    pub labels: &'a [&'a str],
    pub selected: usize,
    pub enabled: bool,
}

/// Chromium's own sizes for a drop-down: 34 tall in Nunito, 32 in Inter (the line is taller), the list rows 26.
pub fn select_height(look: Look) -> f32 {
    if look == Look::Cosy { 34.0 } else { 32.0 }
}

pub const SELECT_ROW_H: f32 = 26.0;

/// How wide a drop-down is: its longest word, 13 of padding at the left and 25 at the right for the chevron, never wider than `max`.
pub fn select_width(p: &Painter, look: Look, labels: &[&str], max: f32) -> f32 {
    let f = font(look, 400, look.metrics().fs);
    let w = labels.iter().map(|l| layout(p, l, f.clone(), Color32::WHITE).size().x).fold(0.0, f32::max);
    (w + 38.0).ceil().min(max).max(60.0)
}

/// The dark words used on a pale accent (`--chosen-fg`'s ink); white is used on a deep one.
const ON_ACCENT_INK: Color32 = Color32::from_rgb(0x1d, 0x1b, 0x26);

/// The row under the pointer or the key: the theme's accent colour, with whichever of white or dark ink reads better on it.
pub fn select_hot(pal: &Palette) -> (Color32, Color32) {
    let fg = if super::contrast::contrast(Color32::WHITE, pal.accent) >= super::contrast::contrast(ON_ACCENT_INK, pal.accent) { Color32::WHITE } else { ON_ACCENT_INK };
    (pal.accent, fg)
}

/// Draws a drop-down in `rect` (the box itself) and its list when open. Says which row was picked this frame.
pub fn select(ui: &mut egui::Ui, look: Look, pal: &Palette, s: &Select, rect: Rect) -> Option<usize> {
    let m = look.metrics();
    let fade = if s.enabled { 1.0 } else { 0.5 };
    let open_id = s.id.with("open");
    let at_id = s.id.with("at");
    let mut open: bool = ui.ctx().data(|d| d.get_temp(open_id)).unwrap_or(false);
    let resp = ui.interact(rect, s.id, if s.enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter().clone();
    let radius = CornerRadius::same(m.radius_small.round() as u8);
    p.rect_filled(rect, radius, with_alpha(pal.panel_2, fade));
    p.rect_stroke(rect, radius, Stroke::new(1.0, with_alpha(pal.line, fade)), StrokeKind::Inside);
    if s.enabled && (open || resp.has_focus()) {
        // `:focus-visible`: two pixels of the focus colour, two out from the box.
        p.rect_stroke(rect.expand(4.0), CornerRadius::same((m.radius_small + 4.0).round() as u8), Stroke::new(2.0, pal.focus), StrokeKind::Inside);
    }
    let shown = s.labels.get(s.selected).copied().unwrap_or("");
    // Cut with an ellipsis before the chevron, never run into it.
    let g = layout_fit(&p, shown, font(look, 400, m.fs), with_alpha(pal.text, fade), (rect.width() - 14.0 - 30.0).max(10.0), false);
    p.galley(pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    // The chevron: two strokes meeting in a point, about seven across, its centre fourteen from the right edge (the words' gap on the left).
    let c = pos2(rect.right() - 14.0, rect.center().y + 0.5);
    let ink = Stroke::new(2.0, with_alpha(pal.text, fade));
    p.line_segment([pos2(c.x - 3.6, c.y - 2.2), pos2(c.x, c.y + 2.2)], ink);
    p.line_segment([pos2(c.x, c.y + 2.2), pos2(c.x + 3.6, c.y - 2.2)], ink);
    p.circle_filled(pos2(c.x - 3.6, c.y - 2.2), 1.0, ink.color);
    p.circle_filled(pos2(c.x + 3.6, c.y - 2.2), 1.0, ink.color);
    p.circle_filled(c + vec2(0.0, 2.2), 1.0, ink.color);

    let mut picked = None;
    if s.enabled {
        if resp.clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_temp(at_id, s.selected));
        }
        if resp.has_focus() && !open && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::ArrowDown)) {
            open = true;
            ui.ctx().data_mut(|d| d.insert_temp(at_id, s.selected));
        }
    } else {
        open = false;
    }
    if open {
        let n = s.labels.len();
        // Hangs below the box, flips above when there is no room, and scrolls when the window is shorter than the list.
        let list = super::place::place_from(rect, 0.0, vec2(rect.width(), n as f32 * SELECT_ROW_H + 2.0), ui.ctx().content_rect(), super::place::EDGE, false).rect;
        let mut at: usize = ui.ctx().data(|d| d.get_temp(at_id)).unwrap_or(s.selected);
        let (down, up, enter, esc) = ui.ctx().input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
        if down && at + 1 < n {
            at += 1;
        }
        if up && at > 0 {
            at -= 1;
        }
        let mut close = esc;
        if enter {
            picked = Some(at);
            close = true;
        }
        let edge = if pal.mode == super::theme::Mode::Dark { Color32::from_rgb(133, 133, 133) } else { Color32::from_rgb(118, 118, 118) };
        let (hot_bg, hot_fg) = select_hot(pal);
        let moved = down || up;
        egui::Area::new(s.id.with("list")).order(egui::Order::Foreground).fixed_pos(list.min).show(ui.ctx(), |ui| {
            let (lr, _) = ui.allocate_exact_size(list.size(), Sense::hover());
            ui.painter().rect_filled(lr, 0.0, pal.panel_2);
            let inner = lr.shrink(1.0);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(inner.intersect(ui.clip_rect()));
            themed_scroll(&mut child, pal, s.id.with("scroll"), |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for i in 0..n {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), SELECT_ROW_H), Sense::hover());
                    let lp = ui.painter().clone();
                    let r = ui.interact(row, s.id.with(("row", i)), Sense::click()).hand();
                    if r.hovered() && ui.input(|i| i.pointer.delta().length_sq() > 0.0) {
                        at = i;
                    }
                    let hot = at == i;
                    if hot {
                        lp.rect_filled(row, 0.0, hot_bg);
                        if moved {
                            ui.scroll_to_rect(row, None);
                        }
                    }
                    let g = layout(&lp, s.labels[i], font(look, 400, m.fs), if hot { hot_fg } else { pal.text });
                    lp.galley(pos2(row.left() + 11.0, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                    if r.clicked() {
                        picked = Some(i);
                        close = true;
                    }
                }
            });
            ui.painter().rect_stroke(lr, 0.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        });
        ui.ctx().data_mut(|d| d.insert_temp(at_id, at));
        let outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !rect.contains(pos) && !list.contains(pos));
        if close || outside {
            open = false;
        }
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
    picked.filter(|i| *i != s.selected)
}

#[cfg(test)]
mod select_tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput, Rect, pos2, vec2};

    fn pal() -> Palette {
        Palette::from_theme(&super::super::theme::Themes::from_json(&serde_json::from_str(super::super::data::THEMES).unwrap()).list[0])
    }

    #[test]
    fn the_lit_row_is_the_themes_accent_with_words_that_read_on_it_in_every_theme() {
        let themes = super::super::theme::Themes::from_json(&serde_json::from_str(super::super::data::THEMES).unwrap());
        for t in &themes.list {
            let p = Palette::from_theme(t);
            let (bg, fg) = select_hot(&p);
            assert_eq!(bg, p.accent, "{}", t.id);
            assert!(super::super::contrast::contrast(fg, bg) >= 4.5, "{}: {:?} on {:?}", t.id, fg, bg);
        }
    }

    #[test]
    fn a_drop_down_is_34_tall_in_the_cosy_look_and_32_in_the_crisp_one() {
        assert_eq!((select_height(Look::Cosy), select_height(Look::Crisp)), (34.0, 32.0));
    }

    #[test]
    fn a_drop_down_is_as_wide_as_its_longest_word_plus_room_for_the_chevron_and_never_wider_than_its_cap() {
        let ctx = egui::Context::default();
        super::super::fonts::install(&ctx);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let p = ui.painter();
            let short = select_width(p, Look::Cosy, &["A", "Bb"], 300.0);
            let long = select_width(p, Look::Cosy, &["A", "A very long answer indeed, longer than the cap"], 220.0);
            assert!((60.0..80.0).contains(&short), "{short}");
            assert_eq!(long, 220.0);
        });
        out.textures_delta.clear();
    }

    /// Presses and lets go at `at`, one frame apiece, then draws once more.
    fn click(ctx: &egui::Context, at: egui::Pos2, draw: &mut dyn FnMut(&mut egui::Ui)) {
        let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 400.0));
        let frame = |events: Vec<Event>, draw: &mut dyn FnMut(&mut egui::Ui)| {
            let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| draw(ui));
            out.textures_delta.clear();
        };
        frame(vec![Event::PointerMoved(at)], draw);
        frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() }], draw);
        frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() }], draw);
        frame(vec![], draw);
    }

    #[test]
    fn pressing_it_opens_the_list_and_pressing_a_row_picks_it() {
        let ctx = egui::Context::default();
        super::super::fonts::install(&ctx);
        let pal = pal();
        let id = Id::unique("sel");
        let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 34.0));
        let labels = ["One", "Two", "Three"];
        let mut picked: Option<usize> = None;
        let mut draw = |ui: &mut egui::Ui| {
            if let Some(i) = select(ui, Look::Cosy, &pal, &Select { id, labels: &labels, selected: 0, enabled: true }, rect) {
                picked = Some(i);
            }
        };
        click(&ctx, rect.center(), &mut draw);
        assert!(ctx.data(|d| d.get_temp::<bool>(id.with("open"))).unwrap_or(false), "the list should be open");
        // The second row: under the box, one border in, then one row down and half of the next.
        click(&ctx, pos2(rect.center().x, rect.bottom() + 1.0 + SELECT_ROW_H * 1.5), &mut draw);
        assert_eq!(picked, Some(1));
        assert!(!ctx.data(|d| d.get_temp::<bool>(id.with("open"))).unwrap_or(false), "picking closes it");
    }

    #[test]
    fn a_greyed_one_does_not_open() {
        let ctx = egui::Context::default();
        super::super::fonts::install(&ctx);
        let pal = pal();
        let id = Id::unique("sel-off");
        let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 34.0));
        let mut draw = |ui: &mut egui::Ui| {
            select(ui, Look::Cosy, &pal, &Select { id, labels: &["One", "Two"], selected: 0, enabled: false }, rect);
        };
        click(&ctx, rect.center(), &mut draw);
        assert!(!ctx.data(|d| d.get_temp::<bool>(id.with("open"))).unwrap_or(false));
    }
}

#[cfg(test)]
mod divider_tests {
    use super::*;

    fn cells(n: usize) -> Vec<Rect> {
        (0..n).map(|i| Rect::from_min_size(pos2(i as f32 * 52.0, 0.0), vec2(50.0, 26.0))).collect()
    }

    #[test]
    fn a_line_goes_between_neighbours_but_not_beside_the_chosen_one_or_at_the_ends() {
        // Four segments, the first chosen: lines after the second and the third only.
        let l = divider_lines(&cells(4), Some(0));
        assert_eq!(l.len(), 2);
        assert!(l[0].0 > 50.0 && l[0].0 < 110.0, "{l:?}");
        // The third chosen: only the line between the first two.
        assert_eq!(divider_lines(&cells(4), Some(2)).len(), 1);
        // Nothing chosen: every join.
        assert_eq!(divider_lines(&cells(4), None).len(), 3);
        // One segment has no joins.
        assert!(divider_lines(&cells(1), None).is_empty());
    }

    #[test]
    fn the_lines_are_inside_the_segments_height() {
        for (_, y0, y1) in divider_lines(&cells(3), None) {
            assert!(y0 > 0.0 && y1 < 26.0 && y1 > y0);
        }
    }
}

/// How far a field's text has to be lifted from where egui centres it for the letters to look centred in the box: egui centres the
/// line, whose ink (capitals and x-height) sits lower than the middle of it. About 2.5 px at the usual 14 px text.
pub fn text_lift(font_size: f32) -> f32 {
    (font_size * 0.18 * 2.0).round() / 2.0
}
