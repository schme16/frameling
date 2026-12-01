//! Preferences > Themes (`ThemesPage.tsx`): the mode, and the two themes you use, picked from a grid of every theme drawn as a
//! small picture of itself. Making and importing themes arrive with the theme editor; until then those rows are greyed.

use egui::{Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::shell::prefs::{ModePref, Prefs};
use crate::app::shell::theme::{Mode, Palette, Theme, Themes, font};
use crate::app::shell::widgets::{layout, with_alpha};

use super::fields::ThemePicking;
use super::page::PageCx;
use super::widgets::{Change, Control, Opt, cr};

const CARD_W: f32 = 148.0;
const CARD_H: f32 = 84.0;
const GAP: f32 = 12.0;

/// The themes a slot may pick from: its own mode's, or all of them when theme picking is Advanced.
pub fn choices_for<'a>(themes: &'a Themes, mode: Mode, picking: ThemePicking) -> Vec<&'a Theme> {
    themes.list.iter().filter(|t| picking == ThemePicking::Advanced || t.mode == mode).collect()
}

/// What picking a theme for a slot does to the preferences.
pub fn pick(p: &mut Prefs, mode: Mode, id: &str) {
    match mode {
        Mode::Dark => p.dark_theme = id.to_string(),
        Mode::Light => p.light_theme = id.to_string(),
    }
}

/// One theme as a small picture of itself: its page colour, a panel with a line of text and a gold chip.
fn card(pc: &mut PageCx, rect: Rect, t: &Theme, chosen: bool, id: egui::Id) -> bool {
    let pal = t_palette(t);
    let ui_pal = pc.cx.pal;
    let m = pc.cx.look.metrics();
    let r = pc.ui.interact(rect, id, Sense::click());
    let p = pc.ui.painter().clone();
    let pic = Rect::from_min_size(rect.min, vec2(rect.width(), 56.0));
    p.rect_filled(pic, cr(m.radius_small), pal.bg);
    p.rect_stroke(pic, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    let panel = Rect::from_min_max(pic.min + vec2(8.0, 8.0), pic.right_bottom() - vec2(8.0, 0.0) - vec2(0.0, 0.0)).intersect(Rect::from_min_size(pic.min + vec2(8.0, 8.0), vec2(pic.width() - 16.0, 48.0)));
    p.rect_filled(panel, cr(m.radius_small - 2.0), pal.panel);
    p.rect_stroke(panel, cr(m.radius_small - 2.0), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    p.rect_filled(Rect::from_min_size(panel.min + vec2(8.0, 9.0), vec2(48.0, 5.0)), cr(2.0), pal.text);
    p.rect_filled(Rect::from_min_size(panel.min + vec2(8.0, 19.0), vec2(32.0, 4.0)), cr(2.0), pal.muted);
    p.rect_filled(Rect::from_min_size(panel.min + vec2(8.0, 29.0), vec2(30.0, 14.0)), cr(7.0), pal.chosen_bg);
    p.rect_filled(Rect::from_min_size(panel.min + vec2(44.0, 29.0), vec2(14.0, 14.0)), cr(7.0), pal.raised);
    if chosen {
        p.rect_stroke(pic.expand(2.0), cr(m.radius_small + 2.0), Stroke::new(2.0, ui_pal.focus), StrokeKind::Outside);
    } else if r.hovered() {
        p.rect_stroke(pic, cr(m.radius_small), Stroke::new(1.0, ui_pal.faint), StrokeKind::Outside);
    }
    let g = layout(&p, &t.name, font(pc.cx.look, if chosen { 700 } else { 600 }, m.fs_small), if chosen { ui_pal.text } else { ui_pal.muted });
    p.galley(pos2(rect.left() + 2.0, pic.bottom() + 5.0), g, egui::Color32::PLACEHOLDER);
    if r.hovered() {
        pc.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r.clicked()
}

fn t_palette(t: &Theme) -> Palette {
    Palette::from_theme(t)
}

/// A grid of themes for one slot. True when one was picked.
fn grid(pc: &mut PageCx, themes: &Themes, mode: Mode, p: &mut Prefs) -> bool {
    let list = choices_for(themes, mode, p.theme_picking);
    let width = pc.ui.available_width();
    let per_row = (((width + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
    let rows = list.len().div_ceil(per_row);
    let (area, _) = pc.ui.allocate_exact_size(vec2(width, rows as f32 * (CARD_H + GAP)), Sense::hover());
    let current = if mode == Mode::Dark { p.dark_theme.clone() } else { p.light_theme.clone() };
    let mut picked = None;
    for (i, t) in list.iter().enumerate() {
        let (c, r) = (i % per_row, i / per_row);
        let rect = Rect::from_min_size(area.min + vec2(c as f32 * (CARD_W + GAP), r as f32 * (CARD_H + GAP)), vec2(CARD_W, CARD_H));
        if !pc.ui.is_rect_visible(rect) {
            continue;
        }
        let id = pc.salt.with(("theme-card", mode.name(), &t.id));
        if card(pc, rect, t, t.id == current, id) {
            picked = Some(t.id.clone());
        }
    }
    match picked {
        Some(id) => {
            pick(p, mode, &id);
            true
        }
        None => false,
    }
}

pub fn show(pc: &mut PageCx, themes: &Themes, p: &mut Prefs) -> super::general::PageOut {
    let mut out = super::general::PageOut::default();
    pc.title("Themes");
    let mode = Control::Seg { options: vec![Opt::new("system", "System").icon("settings"), Opt::new("dark", "Dark").icon("moon"), Opt::new("light", "Light").icon("sun")], value: match p.theme { ModePref::System => "system", ModePref::Dark => "dark", ModePref::Light => "light" }.into() };
    if let Some(Change::Seg(v)) = pc.row("mode", "Mode", Some("System follows your computer; or choose dark or light."), Some(mode), None) {
        p.theme = match v.as_str() { "dark" => ModePref::Dark, "light" => ModePref::Light, _ => ModePref::System };
        out.changed = true;
    }
    let picking = Control::Seg { options: vec![Opt::new("basic", "Basic"), Opt::new("advanced", "Advanced")], value: p.theme_picking.id().into() };
    if let Some(Change::Seg(v)) = pc.row("picking", "Theme picking", Some("Basic keeps each mode to its own themes. Advanced lets any theme be used in either, so a light theme can be your dark one."), Some(picking), None) {
        p.theme_picking = ThemePicking::from_id(&v).unwrap_or(ThemePicking::Basic);
        out.changed = true;
    }
    pc.group("Your two themes");
    let name = |id: &str| themes.get(id).map(|t| t.name.clone()).or_else(|| p.custom_themes.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_else(|| id.to_string());
    pc.intro(&format!("In dark mode you use {}. In light mode you use {}. System uses whichever matches your computer.", name(&p.dark_theme), name(&p.light_theme)));
    pc.group("Every theme");
    pc.intro("Press one to use it. Dark themes are for dark mode and light ones for light mode, unless theme picking is Advanced.");
    pc.group("Dark mode");
    out.changed |= grid(pc, themes, Mode::Dark, p);
    pc.group("Light mode");
    out.changed |= grid(pc, themes, Mode::Light, p);
    pc.group("Make your own");
    pc.row("make", "Make my own theme", Some("Change the colours and keep the result."), Some(Control::Buttons(vec![super::widgets::Btn::new("Make a theme").icon("palette")])), Some("The theme editor arrives later."));
    pc.row("import", "Import a theme file", Some("Add a theme someone sent you."), Some(Control::Buttons(vec![super::widgets::Btn::new("Import...")])), Some("Arrives with the theme editor."));
    if !p.custom_themes.is_empty() {
        let n = p.custom_themes.len();
        pc.intro(&format!("{} of your own {} kept safe in your settings. They show here once the theme editor arrives.", n, if n == 1 { "theme is" } else { "themes are" }));
    }
    let _ = with_alpha;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::data;

    fn themes() -> Themes {
        Themes::from_json(&serde_json::from_str(data::THEMES).unwrap())
    }

    #[test]
    fn basic_keeps_each_mode_to_its_own_themes_and_advanced_lets_any_in() {
        let t = themes();
        let basic = choices_for(&t, Mode::Dark, ThemePicking::Basic);
        assert!(!basic.is_empty() && basic.iter().all(|x| x.mode == Mode::Dark));
        assert_eq!(choices_for(&t, Mode::Dark, ThemePicking::Advanced).len(), t.list.len());
    }

    #[test]
    fn picking_a_theme_sets_that_slot_only() {
        let mut p = Prefs::default();
        let light = Prefs::default().light_theme;
        pick(&mut p, Mode::Dark, "midnight-sketchbook");
        assert_eq!((p.dark_theme.as_str(), p.light_theme.as_str()), ("midnight-sketchbook", light.as_str()));
    }
}
