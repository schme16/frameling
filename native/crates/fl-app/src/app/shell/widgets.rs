//! The small drawn pieces the palette and the menus share: text with a font and a colour, a text cut to fit with an ellipsis,
//! and key caps (`kbd` in `ui.css`). Drawn by hand so they match the Electron app's, not egui's.

use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, FontId, Galley, Painter, Rect, Shape, Stroke, Vec2, pos2, vec2};

use super::theme::{Look, Palette, font, mono};

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, a0] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a0 as f32 * a).round() as u8)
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
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, add)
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
                egui::Area::new(egui::Id::new("t")).order(egui::Order::Foreground).fixed_pos(pos2(100.0, 50.0)).show(&ctx, |ui| {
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
}
