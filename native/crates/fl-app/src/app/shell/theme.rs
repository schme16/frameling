//! The themes and looks (`src/ui/themes`, `src/renderer/theme.css`, the `.ui-app` variables at the top of `ui.css`) as a table,
//! and the way they are laid onto egui's style so widgets look like today's and not egui's own.
//!
//! A theme is a full table of colour tokens (the derived ones already worked out, `themes.json`), the same names the CSS
//! uses (`--panel`, `--chosen-bg`...). The look is the other choice: cosy (soft, rounded, Nunito) or crisp (tighter, Inter).

use std::collections::HashMap;

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Vec2};
use serde_json::Value;

use super::prefs::CustomTheme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Dark,
    Light,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }
    pub fn other(self) -> Mode {
        match self {
            Mode::Dark => Mode::Light,
            Mode::Light => Mode::Dark,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Cosy,
    Crisp,
}

/// The shape and type of a look: the numbers `theme.css` and `.ui-app` hold.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub radius: f32,
    pub radius_small: f32,
    /// The gap between floating panels, and the padding round the page.
    pub gap: f32,
    pub pad: f32,
    pub bar_h: f32,
    pub tab_h: f32,
    pub control_h: f32,
    /// The space between neighbouring controls (a button and the next, a label and its box), the same in both looks. Controls drawn by
    /// hand and the plain egui ones both take it from here.
    pub space: f32,
    /// How far a selectable row's words sit in from its edge, so the wash of a hovered, picked or lit row has room round the words.
    pub row_pad_x: f32,
    /// Interface text and the smaller size, in points.
    pub fs: f32,
    pub fs_small: f32,
    pub font: &'static str,
}

impl Look {
    pub fn metrics(self) -> Metrics {
        match self {
            Look::Cosy => Metrics { radius: 12.0, radius_small: 8.0, gap: 8.0, pad: 8.0, bar_h: 46.0, tab_h: 36.0, control_h: 30.0, space: 8.0, row_pad_x: 10.0, fs: 13.0, fs_small: 12.0, font: "nunito" },
            Look::Crisp => Metrics { radius: 6.0, radius_small: 4.0, gap: 0.0, pad: 0.0, bar_h: 38.0, tab_h: 30.0, control_h: 26.0, space: 8.0, row_pad_x: 8.0, fs: 13.0, fs_small: 12.0, font: "inter" },
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Look::Cosy => "cosy",
            Look::Crisp => "crisp",
        }
    }
    pub fn other(self) -> Look {
        match self {
            Look::Cosy => Look::Crisp,
            Look::Crisp => Look::Cosy,
        }
    }
}

/// One theme: a name, which mode it is for, and every token.
#[derive(Clone, Debug)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub tokens: HashMap<String, String>,
}

/// A shadow token (`0 8px 28px rgb(0 0 0 / 35%)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub color: Color32,
}

impl Drop {
    pub fn egui(&self) -> Shadow {
        Shadow { offset: [self.x.round() as i8, self.y.round() as i8], blur: self.blur.round().clamp(0.0, 255.0) as u8, spread: 0, color: self.color }
    }
}

/// `#rrggbb` or `#rgb`.
pub fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.trim().strip_prefix('#')?;
    let v = |a: &str| u8::from_str_radix(a, 16).ok();
    match h.len() {
        6 => Some(Color32::from_rgb(v(&h[0..2])?, v(&h[2..4])?, v(&h[4..6])?)),
        3 => Some(Color32::from_rgb(v(&h[0..1])? * 17, v(&h[1..2])? * 17, v(&h[2..3])? * 17)),
        _ => None,
    }
}

/// The `0 8px 28px rgb(0 0 0 / 35%)` form the theme tokens write shadows in.
pub fn parse_shadow(s: &str) -> Option<Drop> {
    let (nums, rest) = s.split_once("rgb(")?;
    let mut n = nums.split_whitespace().map(|p| p.trim_end_matches("px").parse::<f32>().ok());
    let (x, y, blur) = (n.next()??, n.next()??, n.next()??);
    let inner = rest.trim_end_matches(')');
    let (rgb, a) = inner.split_once('/')?;
    let c: Vec<u8> = rgb.split_whitespace().filter_map(|p| p.parse().ok()).collect();
    let alpha = a.trim().trim_end_matches('%').parse::<f32>().ok()? / 100.0;
    if c.len() != 3 {
        return None;
    }
    Some(Drop { x, y, blur, color: Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (alpha * 255.0).round() as u8) })
}

/// What the interface is drawn in: a theme's tokens as colours, with the same names the CSS has.
#[derive(Clone, Debug)]
pub struct Palette {
    pub mode: Mode,
    pub bg: Color32,
    pub panel: Color32,
    pub panel_2: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub line_soft: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub canvas_bg: Color32,
    pub chosen_bg: Color32,
    pub chosen_fg: Color32,
    pub accent: Color32,
    pub focus: Color32,
    pub danger: Color32,
    pub ok: Color32,
    pub hover_bg: Color32,
    pub sunny: Color32,
    pub sunny_deep: Color32,
    pub cel: Color32,
    pub cel_key: Color32,
    pub cel_hold: Color32,
    pub playhead: Color32,
    pub peach: Color32,
    pub rose: Color32,
    pub grape: Color32,
    pub sky: Color32,
    pub mint: Color32,
    pub peach_soft: Color32,
    pub tip_bg: Color32,
    pub tip_fg: Color32,
    pub tip_soft: Color32,
    pub tip_line: Color32,
    pub tip_link: Color32,
    pub shadow: Drop,
    pub shadow_small: Drop,
    pub stage_shadow: Drop,
}

impl Palette {
    pub fn from_theme(t: &Theme) -> Palette {
        let c = |k: &str| t.tokens.get(k).and_then(|v| parse_hex(v)).unwrap_or(Color32::MAGENTA);
        let d = |k: &str| t.tokens.get(k).and_then(|v| parse_shadow(v)).unwrap_or(Drop { x: 0.0, y: 4.0, blur: 12.0, color: Color32::from_black_alpha(80) });
        Palette {
            mode: t.mode,
            bg: c("bg"),
            panel: c("panel"),
            panel_2: c("panel-2"),
            raised: c("raised"),
            line: c("line"),
            line_soft: c("line-soft"),
            text: c("text"),
            muted: c("muted"),
            faint: c("faint"),
            canvas_bg: c("canvas-bg"),
            chosen_bg: c("chosen-bg"),
            chosen_fg: c("chosen-fg"),
            accent: c("accent"),
            focus: c("focus"),
            danger: c("danger"),
            ok: c("ok"),
            hover_bg: c("hover-bg"),
            sunny: c("sunny"),
            sunny_deep: c("sunny-deep"),
            cel: c("cel"),
            cel_key: c("cel-key"),
            cel_hold: c("cel-hold"),
            playhead: c("playhead"),
            peach: c("peach"),
            rose: c("rose"),
            grape: c("grape"),
            sky: c("sky"),
            mint: c("mint"),
            peach_soft: c("peach-soft"),
            tip_bg: c("tip-bg"),
            tip_fg: c("tip-fg"),
            tip_soft: c("tip-soft"),
            tip_line: c("tip-line"),
            tip_link: c("tip-link"),
            shadow: d("shadow"),
            shadow_small: d("shadow-small"),
            stage_shadow: d("stage-shadow"),
        }
    }

    /// The dim wash behind a dialog (`.ui-backdrop`): the page colour, half of it, over black at 55%.
    pub fn backdrop(&self) -> Color32 {
        // color-mix(in srgb, var(--bg) 55%, rgb(0 0 0 / 55%)): the bg share keeps its alpha of 1, the black its 0.55.
        let a = 0.55 * 1.0 + 0.45 * 0.55;
        let ch = |v: u8| ((v as f32 * 0.55) / a).round() as u8;
        Color32::from_rgba_unmultiplied(ch(self.bg.r()), ch(self.bg.g()), ch(self.bg.b()), (a * 255.0).round() as u8)
    }
}

/// Every theme there is: the built-in ones, read from `themes.json`, and the ones the person made (`sync_custom` keeps those in step
/// with the preferences, with every colour worked out).
pub struct Themes {
    pub list: Vec<Theme>,
    pub default_dark: String,
    pub default_light: String,
    /// The person's own themes, in the order they made them.
    pub custom: Vec<Theme>,
    /// Counts up each time `custom` is rebuilt, so what is drawn from it knows to draw again.
    pub custom_gen: u64,
    custom_src: Vec<CustomTheme>,
}

impl Themes {
    pub fn from_json(v: &Value) -> Themes {
        let list = v["themes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|t| Theme {
                        id: t["id"].as_str().unwrap_or("").into(),
                        name: t["name"].as_str().unwrap_or("").into(),
                        mode: if t["mode"] == "light" { Mode::Light } else { Mode::Dark },
                        tokens: t["tokens"].as_object().map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Themes { list, default_dark: v["defaultDark"].as_str().unwrap_or("").into(), default_light: v["defaultLight"].as_str().unwrap_or("").into(), custom: Vec::new(), custom_gen: 0, custom_src: Vec::new() }
    }

    pub fn is_built_in(&self, id: &str) -> bool {
        self.list.iter().any(|t| t.id == id)
    }

    /// The colours a theme falls back on for the ones it leaves out: the default theme of its mode.
    pub fn base_tokens(&self, mode: Mode) -> &HashMap<String, String> {
        let id = if mode == Mode::Dark { &self.default_dark } else { &self.default_light };
        &self.list.iter().find(|t| &t.id == id).unwrap_or(&self.list[0]).tokens
    }

    /// A custom theme as the app draws with it: every colour worked out.
    pub fn resolve_custom(&self, c: &CustomTheme) -> Theme {
        let made = super::theme_model::model::made_from(c, self.base_tokens(c.mode));
        Theme { id: made.id, name: made.name, mode: made.mode, tokens: made.tokens }
    }

    /// Makes `custom` match what the preferences hold. True when it changed.
    pub fn sync_custom(&mut self, src: &[CustomTheme]) -> bool {
        if self.custom_src == src {
            return false;
        }
        self.custom = src.iter().map(|c| self.resolve_custom(c)).collect();
        self.custom_src = src.to_vec();
        self.custom_gen += 1;
        true
    }

    pub fn get(&self, id: &str) -> Option<&Theme> {
        self.list.iter().find(|t| t.id == id).or_else(|| self.custom.iter().find(|t| t.id == id))
    }

    /// The theme for a slot: the one picked, whatever mode it says it is for, so a light theme put in the dark slot shows
    /// (`themeForMode`). Only a pick that has gone falls back to the slot's default.
    pub fn pick(&self, mode: Mode, wanted: &str) -> &Theme {
        let default = if mode == Mode::Dark { &self.default_dark } else { &self.default_light };
        self.get(wanted).or_else(|| self.get(default)).unwrap_or(&self.list[0])
    }

    /// The next theme for a mode after `current`, round the list (the Next theme command): the built-in ones, then yours.
    pub fn next(&self, mode: Mode, current: &str) -> Option<&Theme> {
        let list: Vec<&Theme> = self.list.iter().chain(self.custom.iter()).filter(|t| t.mode == mode).collect();
        if list.is_empty() {
            return None;
        }
        let at = list.iter().position(|t| t.id == current).map(|i| i as isize).unwrap_or(-1);
        Some(list[((at + 1) as usize) % list.len()])
    }
}

/// A font of a weight at a size, in the look's family: `nunito-700` or `inter-600`.
pub fn font(look: Look, weight: u16, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family_name(look, weight).into()))
}

/// The weights bundled; asking for another takes the nearest one below.
pub const WEIGHTS: [u16; 4] = [400, 600, 700, 800];

pub fn family_name(look: Look, weight: u16) -> String {
    let w = WEIGHTS.iter().rev().find(|w| **w <= weight).copied().unwrap_or(400);
    format!("{}-{}", look.metrics().font, w)
}

/// The key caps' font: `--font-mono` is whatever the machine calls monospace, so here egui's own.
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// Lays a palette and a look onto egui's style, so buttons, text boxes and windows are Frameling's.
/// How glyph coverage turns into ink. egui thickens light-on-dark text on purpose and the app never set it per mode, so
/// text came out heavier than Chromium's. FRAMELING_TEXT_GAMMA=dark,light tries other values.
fn text_transfer(mode: Mode) -> egui::epaint::FontColorTransferFunction {
    use egui::epaint::FontColorTransferFunction as F;
    if let Some(v) = std::env::var("FRAMELING_TEXT_GAMMA").ok() {
        let parts: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
        if parts.len() == 2 {
            return F::Gamma(if mode == Mode::Dark { parts[0] } else { parts[1] });
        }
    }
    // Matched by eye against Chromium's text in today's app, enlarged side by side, in both modes.
    if mode == Mode::Dark { F::Gamma(0.85) } else { F::Gamma(1.2) }
}

thread_local! {
    /// The look the interface is drawn in now, for the places that draw a corner and have no skin to ask (set by `apply`).
    static CURRENT_LOOK: std::cell::Cell<Look> = const { std::cell::Cell::new(Look::Cosy) };
}

/// The corners of a card, a panel or a sheet in the look in use: one answer, so every card is as round as the next.
pub fn card_radius() -> CornerRadius {
    cr(CURRENT_LOOK.with(|l| l.get()).metrics().radius)
}

/// The corners of a control, a row's wash, a field or a small box in the look in use.
pub fn control_radius() -> CornerRadius {
    cr(CURRENT_LOOK.with(|l| l.get()).metrics().radius_small)
}

pub fn apply(ctx: &egui::Context, p: &Palette, look: Look) {
    CURRENT_LOOK.with(|l| l.set(look));
    let m = look.metrics();
    let mut style = (*ctx.global_style()).clone();
    let v = &mut style.visuals;
    v.dark_mode = p.mode == Mode::Dark;
    v.text_options.color_transfer_function = text_transfer(p.mode);
    v.override_text_color = None;
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = cr(m.radius + if look == Look::Cosy { 4.0 } else { 0.0 });
    v.menu_corner_radius = cr(m.radius);
    v.window_shadow = p.shadow.egui();
    v.popup_shadow = p.shadow.egui();
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.panel_2;
    v.code_bg_color = p.panel_2;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.peach;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 90);
    v.selection.stroke = Stroke::new(1.0, p.focus);
    v.text_cursor.stroke = Stroke::new(2.0, p.focus);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.line_soft);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = cr(m.radius_small);
    w.inactive.bg_fill = p.raised;
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_stroke = Stroke::new(1.0, p.line);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = cr(m.radius_small);
    w.hovered.bg_fill = p.hover_bg;
    w.hovered.weak_bg_fill = p.hover_bg;
    w.hovered.bg_stroke = Stroke::new(1.0, p.faint);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = cr(m.radius_small);
    w.active.bg_fill = p.hover_bg;
    w.active.weak_bg_fill = p.hover_bg;
    w.active.bg_stroke = Stroke::new(1.0, p.focus);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.corner_radius = cr(m.radius_small);
    w.open.bg_fill = p.hover_bg;
    w.open.weak_bg_fill = p.hover_bg;
    w.open.bg_stroke = Stroke::new(1.0, p.line);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = cr(m.radius_small);

    // The same room between controls in both looks (`m.gap` is for the floating panels, and is nothing in the crisp look).
    style.spacing.item_spacing = Vec2::new(m.space, m.space);
    style.spacing.button_padding = Vec2::new(14.0, 5.0);
    style.spacing.interact_size = Vec2::new(30.0, m.control_h);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.window_margin = Margin::same(12);
    // `scrollbar-width: thin`: a slim bar that is always there when the list runs long, no track. Lists that should
    // match today's colour go through `widgets::themed_scroll`, since egui paints the handle in the button fill.
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: 6.0,
        floating_width: 6.0,
        floating_allocated_width: 6.0,
        bar_inner_margin: 2.0,
        bar_outer_margin: 2.0,
        handle_min_length: 24.0,
        foreground_color: false,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.0,
        dormant_handle_opacity: 1.0,
        active_handle_opacity: 1.0,
        interact_handle_opacity: 1.0,
        ..egui::style::ScrollStyle::floating()
    };
    style.text_styles.insert(TextStyle::Body, font(look, 400, m.fs));
    style.text_styles.insert(TextStyle::Button, font(look, 600, m.fs));
    style.text_styles.insert(TextStyle::Small, font(look, 400, m.fs_small));
    style.text_styles.insert(TextStyle::Heading, font(look, 800, 15.0));
    style.text_styles.insert(TextStyle::Monospace, mono(11.0));
    ctx.set_global_style(style);
}

#[cfg(test)]
mod spacing_tests {
    use super::*;

    #[test]
    fn both_looks_give_controls_the_same_room_and_rows_some_side_padding() {
        let (a, b) = (Look::Cosy.metrics(), Look::Crisp.metrics());
        assert_eq!(a.space, b.space);
        assert!(a.space >= 8.0 && a.row_pad_x >= 8.0 && b.row_pad_x >= 8.0);
    }

    #[test]
    fn corners_come_from_two_tiers_and_a_card_is_rounder_than_a_control() {
        for look in [Look::Cosy, Look::Crisp] {
            let m = look.metrics();
            assert!(m.radius > m.radius_small && m.radius_small > 0.0);
        }
    }
}
