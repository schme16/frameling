//! Preferences > Themes (`ThemesPage.tsx`): a big picture of the two themes you use, the mode, and every theme in one grid, each drawn as
//! a small picture of the app in its colours. Press one for a menu: use it by day, at night or for both, change it (yours) or make a
//! copy to change. At the foot, make your own, import a theme file, and how to. Changing one opens the editor (`theme_editor.rs`).

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::shell::contrast::chosen_mark;
use crate::app::shell::menu_ui::{self, Node};
use crate::app::shell::prefs::{ModePref, Prefs};
use crate::app::shell::theme::{Mode, Palette, Theme, Themes, font};
use crate::app::shell::widgets::{layout, layout_fit};

use super::page::PageCx;
use super::theme_art::{self, SPLOTCH};
use super::theme_editor::{self, Editor};
use super::widgets::{Btn, Change, Control, Opt, RowShape, btn_size, button, cr};

/// The grid fits as many columns as it can of at least this wide, with this gap (`repeat(auto-fill, minmax(140px, 1fr))`).
const COL_MIN: f32 = 140.0;
const GAP: f32 = 12.0;
/// A card's border and the padding inside it, and the gap between its picture and its name.
const CARD_BORDER: f32 = 2.0;
const CARD_PAD: f32 = 6.0;
const NAME_GAP: f32 = 6.0;
const LINE_H: f32 = 18.0;
const TICK: f32 = 18.0;

/// What the page remembers: the theme open in the editor, if one is.
#[derive(Default)]
pub struct State {
    ed: Option<Editor>,
    /// Hold to peek is down: the window steps out of the way so the whole app shows.
    pub peek: bool,
}

impl State {
    /// The theme being made, which the whole app shows while the window is open on it.
    pub fn editing(&self) -> Option<&str> {
        self.ed.as_ref().map(|e| e.id.as_str())
    }

    pub fn stop(&mut self) {
        self.ed = None;
        self.peek = false;
    }

    /// Opens a theme just made in the editor (the Make my own theme command).
    pub fn open_editor(&mut self, made: &crate::app::shell::theme_model::model::Made) {
        self.ed = Some(Editor::new(&made.id, made));
    }

    /// Opens a theme in the editor (for a command or a harness).
    pub fn edit(&mut self, themes: &Themes, p: &Prefs, id: &str) {
        if let Some((m, _)) = theme_editor::made_of(themes, p, id) {
            self.ed = Some(Editor::new(id, &m));
        }
    }
}

/// What picking a theme for a slot does to the preferences.
pub fn pick(p: &mut Prefs, mode: Mode, id: &str) {
    match mode {
        Mode::Dark => p.dark_theme = id.to_string(),
        Mode::Light => p.light_theme = id.to_string(),
    }
}

/// How many columns the grid has in `width`, and how wide each is.
pub fn columns(width: f32) -> (usize, f32) {
    let n = (((width + GAP) / (COL_MIN + GAP)).floor() as usize).max(1);
    (n, (width - (n as f32 - 1.0) * GAP) / n as f32)
}

fn theme_for<'a>(themes: &'a Themes, mode: Mode, id: &str) -> &'a Theme {
    themes.pick(mode, id)
}

/// The theme's name as the page says it: a built-in's, or one of your own.
fn name_of(themes: &Themes, p: &Prefs, id: &str) -> String {
    themes.get(id).map(|t| t.name.clone()).or_else(|| p.custom_themes.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_else(|| id.to_string())
}

/// The big card: your light theme top left, your dark one bottom right, and what they are called.
fn hero(pc: &mut PageCx, themes: &Themes, p: &Prefs) {
    let pal = pc.cx.pal;
    let look = pc.cx.look;
    let m = look.metrics();
    let (rect, _) = pc.ui.allocate_exact_size(vec2(pc.ui.available_width(), 142.75), Sense::hover());
    let pn = pc.ui.painter().clone();
    pn.rect_filled(rect, cr(m.radius), pal.panel_2);
    pn.rect_stroke(rect, cr(m.radius), Stroke::new(2.0, pal.chosen_bg), StrokeKind::Inside);
    let art = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(190.0, 118.75));
    let light = Palette::from_theme(theme_for(themes, Mode::Light, &p.light_theme));
    let dark = Palette::from_theme(theme_for(themes, Mode::Dark, &p.dark_theme));
    theme_art::hero(&pn, look, &light, &dark, art, pal.panel_2);
    // The words: a bold line and two soft ones, 18 high each with 4 between, in the middle of the picture's height.
    let x = art.right() + 14.0;
    let top = art.center().y - 31.0;
    let title = layout(&pn, "Your two themes", font(look, 700, m.fs), pal.text);
    pn.galley(pos2(x, top + 9.0 - title.size().y / 2.0), title.clone(), Color32::PLACEHOLDER);
    pc.mark("Your two themes", Rect::from_min_size(pos2(x, top), vec2(title.size().x, 18.0)));
    for (i, (icon, name, when)) in [("sun", name_of(themes, p, &p.light_theme), "by day"), ("moon", name_of(themes, p, &p.dark_theme), "at night")].into_iter().enumerate() {
        let y = top + 22.0 * (i as f32 + 1.0);
        pc.cx.icons.paint_at(pc.ui, icon, pos2(x + 6.5, y + 9.0), 13.0, pal.muted);
        let g = layout(&pn, &format!("{name} {when}"), font(look, 400, m.fs), pal.muted);
        pn.galley(pos2(x + 19.0, y + 9.0 - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
}

/// Which of your two themes a card is: the splotch corners and the chosen edge.
#[derive(Clone, Copy, Default)]
struct Use {
    day: bool,
    night: bool,
}

/// The name under a card's picture, wrapped to the room the tick leaves.
fn name_galley(p: &egui::Painter, look: crate::app::shell::theme::Look, pal: &Palette, name: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    let m = look.metrics();
    let mut job = egui::text::LayoutJob::simple(name.to_string(), font(look, 700, m.fs), pal.text, width);
    job.wrap.max_width = width;
    for s in &mut job.sections {
        s.format.line_height = Some(LINE_H);
    }
    p.layout_job(job)
}

/// How tall a card is, given its name's lines: border, padding, the picture, the gap, the name row.
fn card_height(inner_w: f32, lines: usize) -> f32 {
    2.0 * (CARD_BORDER + CARD_PAD) + theme_art::card_height(inner_w) + NAME_GAP + (lines as f32 * LINE_H).max(TICK)
}

/// One card. True when it was pressed.
fn card(pc: &mut PageCx, rect: Rect, row_h: f32, t: &Theme, used: Use, id: Id) -> bool {
    let ui_pal = pc.cx.pal.clone();
    let look = pc.cx.look;
    let m = look.metrics();
    let chosen = used.day || used.night;
    let resp = pc.ui.interact(rect, id, Sense::click());
    // It lifts two pixels under the pointer, over a fifth of a second.
    let lift = pc.ui.ctx().animate_bool_with_time(id.with("lift"), resp.hovered(), 0.2) * 2.0;
    let rect = rect.translate(vec2(0.0, -lift));
    let p = pc.ui.painter().clone();
    let (mark, on_mark) = chosen_mark(&ui_pal);
    p.rect_filled(rect, cr(m.radius), ui_pal.panel_2);
    let edge = if chosen { mark } else if resp.hovered() { ui_pal.line } else { ui_pal.line_soft };
    p.rect_stroke(rect, cr(m.radius), Stroke::new(CARD_BORDER, edge), StrokeKind::Inside);
    if chosen {
        p.rect_stroke(rect, cr(m.radius), Stroke::new(1.0, mark), StrokeKind::Outside);
    }
    let pick = rect.shrink(CARD_BORDER + CARD_PAD);
    let pic = Rect::from_min_size(pick.min, vec2(pick.width(), theme_art::card_height(pick.width())));
    let pal = Palette::from_theme(t);
    theme_art::draw(&p, look, &pal, pic, theme_art::CARD);
    for night in [false, true] {
        if (night && !used.night) || (!night && !used.day) {
            continue;
        }
        let at = if night { pos2(pick.right() - SPLOTCH, pick.top()) } else { pick.min };
        let c = theme_art::splotch(&p, Rect::from_min_size(at, vec2(SPLOTCH, SPLOTCH)), night, ui_pal.chosen_bg, m.radius_small, ui_pal.panel_2);
        pc.cx.icons.paint_at(pc.ui, if night { "moon" } else { "sun" }, c, 15.0, ui_pal.chosen_fg);
    }
    // The name, and the tick at its end when the card is one of yours.
    let name_top = pic.bottom() + NAME_GAP;
    let room = pick.width() - 4.0 - if chosen { TICK + 6.0 } else { 0.0 };
    let g = name_galley(&p, look, &ui_pal, &t.name, room);
    let lines = g.rows.len().max(1);
    let name_h = (lines as f32 * LINE_H).max(TICK);
    p.galley(pos2(pick.left() + 2.0, name_top + (name_h - lines as f32 * LINE_H) / 2.0), g, Color32::PLACEHOLDER);
    if chosen {
        let c = pos2(pick.right() - 2.0 - TICK / 2.0, name_top + name_h / 2.0);
        p.circle_filled(c, TICK / 2.0, mark);
        pc.cx.icons.paint_at(pc.ui, "check", c, 13.0, on_mark);
    }
    let _ = row_h;
    if resp.hovered() {
        pc.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// The menu that opens on a card: what it is for, then what can be done to it.
#[derive(Clone)]
struct OpenMenu {
    theme: String,
    anchor: Rect,
    focus: Option<usize>,
}

fn gallery(pc: &mut PageCx, themes: &Themes, p: &mut Prefs, st: &mut State, out: &mut super::general::PageOut) {
    let pal = pc.cx.pal.clone();
    let look = pc.cx.look;
    let m = look.metrics();
    let width = pc.ui.available_width();
    // The heading: the palette icon, "Every theme", and a gold pill saying what to do.
    let (h4, _) = pc.ui.allocate_exact_size(vec2(width, 18.0 + 19.0 + 8.0), Sense::hover());
    let hy = h4.top() + 18.0;
    let pn = pc.ui.painter().clone();
    pc.cx.icons.paint_at(pc.ui, "palette", pos2(h4.left() + 7.5, hy + 9.5), 15.0, pal.text);
    let t = layout(&pn, "Every theme", font(look, 700, 14.0), pal.text);
    pn.galley(pos2(h4.left() + 21.0, hy + 9.5 - t.size().y / 2.0), t.clone(), Color32::PLACEHOLDER);
    pc.mark("Every theme", Rect::from_min_size(pos2(h4.left(), hy), vec2(21.0 + t.size().x, 19.0)));
    let words = layout(&pn, "press one to use it or change it", font(look, 800, 11.0), pal.chosen_fg);
    let pill = Rect::from_min_size(pos2(h4.left() + 21.0 + t.size().x + 12.0, hy + 1.0), vec2(words.size().x + 16.0, 17.0));
    pn.rect_filled(pill, cr(pc.cx.pill(17.0)), pal.chosen_bg);
    pn.galley(pos2(pill.left() + 8.0, pill.center().y - words.size().y / 2.0), words, Color32::PLACEHOLDER);

    let (n, col_w) = columns(width);
    let inner_w = col_w - 2.0 * (CARD_BORDER + CARD_PAD);
    let list: Vec<&Theme> = themes.list.iter().chain(themes.custom.iter()).collect();
    // Each row of cards is as tall as its tallest, which is the one whose name wraps most.
    let lines_of = |t: &Theme, chosen: bool| {
        let room = inner_w - 4.0 - if chosen { TICK + 6.0 } else { 0.0 };
        name_galley(&pn, look, &pal, &t.name, room).rows.len().max(1)
    };
    let used = |t: &Theme| Use { day: t.id == p.light_theme, night: t.id == p.dark_theme };
    let rows = list.len().div_ceil(n);
    let heights: Vec<f32> = (0..rows).map(|r| list[r * n..((r + 1) * n).min(list.len())].iter().map(|t| card_height(inner_w, lines_of(t, used(t).day || used(t).night))).fold(0.0, f32::max)).collect();
    let total: f32 = heights.iter().sum::<f32>() + GAP * rows.saturating_sub(1) as f32;
    let (area, _) = pc.ui.allocate_exact_size(vec2(width, total), Sense::hover());
    let menu_id = pc.salt.with("theme-menu");
    let mut menu: Option<OpenMenu> = pc.ui.ctx().data(|d| d.get_temp(menu_id));
    let mut y = area.top();
    for (r, h) in heights.iter().enumerate() {
        for c in 0..n {
            let Some(t) = list.get(r * n + c).copied() else { break };
            // The browser snaps a box's edges to whole pixels when it paints it.
            let (x0, x1) = (area.left() + c as f32 * (col_w + GAP), area.left() + c as f32 * (col_w + GAP) + col_w);
            let rect = Rect::from_min_max(pos2(x0.round(), y.round()), pos2(x1.round(), (y + h).round()));
            if pc.ui.is_rect_visible(rect.expand(4.0)) && card(pc, rect, *h, t, used(t), pc.salt.with(("theme-card", &t.id))) {
                menu = Some(OpenMenu { theme: t.id.clone(), anchor: rect, focus: None });
            }
        }
        y += h + GAP;
    }
    let _ = m;
    if let Some(open) = menu.take() {
        let Some(t) = themes.get(&open.theme) else { return };
        let yours = !themes.is_built_in(&open.theme);
        let mut rows = vec![
            Node::Heading(t.name.clone()),
            Node::Command { id: "day".into(), label: "Use it by day".into(), caps: vec![], enabled: true, checked: false, why: None },
            Node::Command { id: "night".into(), label: "Use it at night".into(), caps: vec![], enabled: true, checked: false, why: None },
            Node::Command { id: "both".into(), label: "Use it for both".into(), caps: vec![], enabled: true, checked: false, why: None },
            Node::Separator,
        ];
        if yours {
            rows.push(Node::Command { id: "edit".into(), label: "Edit this theme".into(), caps: vec![], enabled: true, checked: false, why: None });
        }
        rows.push(Node::Command { id: "copy".into(), label: "Make a copy to change (duplicate)".into(), caps: vec![], enabled: true, checked: false, why: None });
        let mut ms = menu_ui::State { open: Some(0), focus: open.focus, ..Default::default() };
        let res = menu_ui::dropdown(pc.ui.ctx(), &mut ms, open.anchor, &rows, pc.cx.pal, look, pc.cx.icons, &[open.anchor]);
        match res.run.as_deref() {
            Some("day") => pick(p, Mode::Light, &open.theme),
            Some("night") => pick(p, Mode::Dark, &open.theme),
            Some("both") => {
                pick(p, Mode::Light, &open.theme);
                pick(p, Mode::Dark, &open.theme);
            }
            Some("edit") => st.edit(themes, p, &open.theme),
            Some("copy") => copy_and_edit(themes, p, st, &open.theme, out),
            _ => {}
        }
        out.changed |= res.run.is_some();
        if res.run.is_none() && ms.open.is_some() {
            menu = Some(OpenMenu { focus: ms.focus, ..open });
        }
    }
    pc.ui.ctx().data_mut(|d| match &menu {
        Some(m) => {
            d.insert_temp(menu_id, m.clone());
        }
        None => d.remove::<OpenMenu>(menu_id),
    });
}

/// Makes a copy of a theme, switches it on and opens it in the editor.
fn copy_and_edit(themes: &Themes, p: &mut Prefs, st: &mut State, source: &str, out: &mut super::general::PageOut) {
    match theme_editor::make_copy(themes, p, source) {
        Ok(copy) => {
            st.ed = Some(Editor::new(&copy.id, &copy));
            out.changed = true;
        }
        Err(e) => out.say = Some(e),
    }
}

/// The three buttons at the foot of the page: make your own, import a theme file, and how to.
fn footer(pc: &mut PageCx, themes: &Themes, p: &mut Prefs, st: &mut State, mode: Mode, out: &mut super::general::PageOut) {
    let pal = pc.cx.pal;
    let m = pc.cx.look.metrics();
    let width = pc.ui.available_width();
    let (area, _) = pc.ui.allocate_exact_size(vec2(width, 22.0 + 1.0 + 16.0 + m.control_h), Sense::hover());
    pc.ui.painter().line_segment([pos2(area.left(), area.top() + 22.5), pos2(area.right(), area.top() + 22.5)], Stroke::new(1.0, pal.line_soft));
    let mut b_make = Btn::new("Make my own theme").icon("palette");
    b_make.primary = true;
    let items = [(b_make, "Make my own theme"), (Btn::new("Import a theme file...").icon("open"), "Import a theme file"), (Btn::new("How do I make my own?").icon("help").quiet(), "How do I make my own?")];
    let mut x = area.left();
    let y = area.top() + 22.0 + 1.0 + 16.0;
    for (i, (b, said)) in items.iter().enumerate() {
        let sz = btn_size(pc.ui, pc.cx, b);
        let r = Rect::from_min_size(pos2(x, y), sz);
        if i < 2 {
            pc.mark(said, r);
        }
        if button(pc.ui, pc.cx, pc.salt.with(("theme-foot", i)), r, b, true) {
            match i {
                0 => {
                    // A copy of the theme you are using now.
                    let id = if mode == Mode::Dark { p.dark_theme.clone() } else { p.light_theme.clone() };
                    copy_and_edit(themes, p, st, &id, out);
                }
                1 => {
                    if let Some((say, ok)) = theme_editor::import_file(themes, p) {
                        out.say = Some(say);
                        out.changed |= ok;
                    }
                }
                _ => out.help = Some("make-your-own-theme".into()),
            }
        }
        x += sz.x + 8.0;
    }
}

pub fn show(pc: &mut PageCx, themes: &Themes, p: &mut Prefs, st: &mut State, mode: Mode) -> super::general::PageOut {
    let mut out = super::general::PageOut::default();
    // The editor, when a theme is open in it.
    if let Some(mut ed) = st.ed.take() {
        let e = ed.show(pc, themes, p);
        out.changed |= e.changed;
        out.say = e.say;
        st.peek = e.peek;
        if let Some(id) = e.open {
            if let Some((m, _)) = theme_editor::made_of(themes, p, &id) {
                st.ed = Some(Editor::new(&id, &m));
            }
        } else if !e.done {
            st.ed = Some(ed);
        }
        return out;
    }
    pc.title("Themes");
    hero(pc, themes, p);
    pc.ui.add_space(16.0);
    let mode_ctl = Control::Seg { options: vec![Opt::new("system", "System").icon("settings"), Opt::new("dark", "Dark").icon("moon"), Opt::new("light", "Light").icon("sun")], value: match p.theme { ModePref::System => "system", ModePref::Dark => "dark", ModePref::Light => "light" }.into() };
    let shape = RowShape { pad_top: 10.0, pad_bottom: 14.0, words_max: 340.0, name_h: 18.0, words_line: Some(16.2) };
    if let Some(Change::Seg(v)) = pc.row_shaped("mode", "Mode", Some("System uses your dark pick at night and your light pick by day, following your computer."), Some(mode_ctl), shape) {
        p.theme = match v.as_str() { "dark" => ModePref::Dark, "light" => ModePref::Light, _ => ModePref::System };
        out.changed = true;
    }
    gallery(pc, themes, p, st, &mut out);
    footer(pc, themes, p, st, mode, &mut out);
    let _ = layout_fit;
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
    fn picking_a_theme_sets_that_slot_only() {
        let mut p = Prefs::default();
        let light = Prefs::default().light_theme;
        pick(&mut p, Mode::Dark, "midnight-sketchbook");
        assert_eq!((p.dark_theme.as_str(), p.light_theme.as_str()), ("midnight-sketchbook", light.as_str()));
    }

    #[test]
    fn the_grid_has_as_many_columns_as_fit() {
        // The page's 648 wide: four columns of 153 with 12 between (`auto-fill, minmax(140px, 1fr)`).
        assert_eq!(columns(648.0), (4, 153.0));
        assert_eq!(columns(100.0).0, 1);
        assert_eq!(columns(304.0).0, 2);
        assert_eq!(columns(291.0).0, 1);
    }

    #[test]
    fn a_card_is_as_tall_as_its_picture_and_its_name() {
        // 137 inside: the picture is 89.375, one line of name 18, two lines 36 (the tick is 18 too).
        assert!((theme_art::card_height(137.0) - 89.375).abs() < 1e-4);
        assert!((card_height(137.0, 2) - 147.375).abs() < 1e-4);
        assert!((card_height(137.0, 1) - 129.375).abs() < 1e-4);
    }

    #[test]
    fn the_wave_only_moves_left_going_down() {
        let mut last = f32::MAX;
        for i in 0..=100 {
            let x = theme_art::wave_x(i as f32);
            assert!(x <= last + 1e-4);
            last = x;
        }
        assert!((theme_art::wave_x(0.0) - 100.0).abs() < 1e-4);
        assert!((theme_art::wave_x(50.0) - 50.0).abs() < 1e-4);
        assert!(theme_art::wave_x(100.0).abs() < 1e-4);
    }

    #[test]
    fn every_built_in_theme_draws_from_its_own_tokens() {
        for t in &themes().list {
            let pal = Palette::from_theme(t);
            // A missing token would come out magenta.
            assert_ne!(pal.bg, Color32::MAGENTA, "{}", t.id);
            assert_ne!(pal.canvas_bg, Color32::MAGENTA, "{}", t.id);
            assert_ne!(pal.cel_hold, Color32::MAGENTA, "{}", t.id);
        }
    }
}
