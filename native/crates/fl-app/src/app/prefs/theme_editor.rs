//! The theme editor (`ThemeEditor.tsx`): grouped colour controls with plain names, a picture of the app in the theme, a "start from one
//! colour" helper, contrast warnings in plain words, undo, rename, delete, reset, duplicate and export. Every change is saved as it
//! happens (it is a copy, so nothing is at risk), and the whole app shows the theme behind the window while it is being made.
//!
//! The sums are `shell/theme_model`; this is the drawing and the habits (what is coalesced into one undo step, what each button says).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::controls::{ColourField, Skin, colour_field};
use crate::app::shell::contrast::ensure_contrast;
use crate::app::shell::prefs::{CustomTheme, MAX_CUSTOM_THEMES, Prefs};
use crate::app::shell::theme::{Mode, Palette, Themes, font, mono};
use crate::app::shell::theme_model::check::{Check, CheckResult, Level, check_contrast, fix_pair, problems_for};
use crate::app::shell::theme_model::colour::{is_hex, norm_hex};
use crate::app::shell::theme_model::model::{self, Made, copy_theme, made_from, theme_file_name, theme_to_file};
use crate::app::shell::theme_model::starter::palette_from_colour;
use crate::app::shell::theme_model::tokens::{EDITOR_GROUPS, Tokens, controls_in, derive_tokens, switch_snap_mode};

use super::page::PageCx;
use super::theme_art;
use super::widgets::{Btn, Change, Control, Opt, btn_size, button, control, cr, with_alpha_pub};

const SIDE_W: f32 = 230.0;
const GAP: f32 = 18.0;
const BAR_H: f32 = 34.0;
const MAX_NAME: usize = 40;
/// Why a theme colour has no opacity slider.
const THEME_WHY: &str = "Theme colours are solid. Frameling mixes its own see-through shades from them where it needs them.";

/// One step of the undo list: the colours and the mode.
#[derive(Clone)]
pub struct Snap {
    pub tokens: Tokens,
    pub mode: Mode,
}

/// What the editor remembers while a theme is open in it.
pub struct Editor {
    pub id: String,
    past: Vec<Snap>,
    future: Vec<Snap>,
    /// The colour last changed and when, so a drag is one undo step (`coalesceKey`).
    last: Option<(String, Instant)>,
    /// How the theme was when it opened (what Reset goes back to when it has no house theme behind it).
    opened: Snap,
    confirm_delete: bool,
    seed: String,
    seed_mode: Mode,
    cache: Option<(CustomTheme, Made)>,
    /// How tall the side column was last frame, so it can stop at the foot of the page.
    side_h: f32,
}

/// What the editor asks the page to do.
#[derive(Default)]
pub struct EditOut {
    pub changed: bool,
    pub say: Option<String>,
    /// Back to the gallery.
    pub done: bool,
    /// Open another theme in the editor (a duplicate).
    pub open: Option<String>,
    /// The Hold to peek button is down.
    pub peek: bool,
}

// ---------------------------------------------------------------- the library (`library.ts`)

pub fn is_in_use(p: &Prefs, t: &Made) -> bool {
    (if t.mode == Mode::Dark { &p.dark_theme } else { &p.light_theme }) == &t.id
}

/// Use a theme for its own mode (`selectTheme`).
pub fn select_theme(p: &mut Prefs, id: &str, mode: Mode) {
    if mode == Mode::Dark { p.dark_theme = id.to_string() } else { p.light_theme = id.to_string() }
}

/// Adds a custom theme. False if there are too many already.
pub fn add_custom(p: &mut Prefs, t: &Made) -> bool {
    if p.custom_themes.len() >= MAX_CUSTOM_THEMES {
        return false;
    }
    p.custom_themes.push(t.to_custom());
    true
}

/// Replaces a custom theme with an edited version.
pub fn save_custom(p: &mut Prefs, t: &Made) {
    if let Some(c) = p.custom_themes.iter_mut().find(|c| c.id == t.id) {
        *c = t.to_custom();
    }
}

/// Deletes a custom theme. Wherever it was in use, that slot goes to the default theme of the deleted theme's own mode, so it still
/// looks the way it did.
pub fn delete_custom(p: &mut Prefs, themes: &Themes, id: &str) {
    let Some(gone) = p.custom_themes.iter().find(|c| c.id == id).map(|c| c.mode) else { return };
    let fallback = if gone == Mode::Dark { themes.default_dark.clone() } else { themes.default_light.clone() };
    p.custom_themes.retain(|c| c.id != id);
    if p.dark_theme == id {
        p.dark_theme = fallback.clone();
    }
    if p.light_theme == id {
        p.light_theme = fallback;
    }
}

/// Every theme's name and id, for making a copy that clashes with none.
pub fn names_and_ids(themes: &Themes, p: &Prefs) -> (Vec<String>, HashSet<String>) {
    let mut names: Vec<String> = themes.list.iter().map(|t| t.name.clone()).collect();
    let mut ids: HashSet<String> = themes.list.iter().map(|t| t.id.clone()).collect();
    for c in &p.custom_themes {
        names.push(c.name.clone());
        ids.insert(c.id.clone());
    }
    (names, ids)
}

/// A theme, built-in or yours, as a thing that can be copied.
pub fn made_of(themes: &Themes, p: &Prefs, id: &str) -> Option<(Made, bool)> {
    if let Some(t) = themes.list.iter().find(|t| t.id == id) {
        return Some((Made { id: t.id.clone(), name: t.name.clone(), mode: t.mode, based_on: None, tokens: t.tokens.clone() }, true));
    }
    p.custom_themes.iter().find(|c| c.id == id).map(|c| (made_from(c, themes.base_tokens(c.mode)), false))
}

/// "Make a copy to change": a copy of any theme, added, switched on, and ready to edit. Says what to tell the person when it could not.
pub fn make_copy(themes: &Themes, p: &mut Prefs, source_id: &str) -> Result<Made, String> {
    let (src, built_in) = made_of(themes, p, source_id).or_else(|| made_of(themes, p, &themes.list[0].id.clone())).ok_or_else(|| "That theme is gone.".to_string())?;
    let (names, ids) = names_and_ids(themes, p);
    let copy = copy_theme(&src, built_in, &names, &ids);
    if !add_custom(p, &copy) {
        return Err("You have a lot of themes already. Delete one to make room.".into());
    }
    // The copy is used straight away so the whole app shows it as it is changed.
    select_theme(p, &copy.id, copy.mode);
    Ok(copy)
}

// ---------------------------------------------------------------- files

/// Where a test answers a file picker or a save box: a folder named by `FRAMELING_AUTOMATION_DIR`.
fn automation() -> Option<std::path::PathBuf> {
    std::env::var_os("FRAMELING_AUTOMATION_DIR").map(std::path::PathBuf::from)
}

fn start_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_default();
    let d = home.join("Documents");
    if d.is_dir() { d } else { home }
}

/// "Import a theme file...": pick a file, read it, add it and switch to it. What to say, and whether it worked.
pub fn import_file(themes: &Themes, p: &mut Prefs) -> Option<(String, bool)> {
    let picked = match automation() {
        Some(d) => std::fs::read_to_string(d.join("import-theme.txt")).ok().map(|s| std::path::PathBuf::from(s.trim())),
        None => crate::app::files::picker::Picker::new().set_title("Import a theme file").set_directory(start_dir()).add_filter("Frameling themes", &["json"]).pick_file(),
    }?;
    if std::fs::metadata(&picked).map(|m| m.len() as usize > model::MAX_FILE_BYTES * 4).unwrap_or(false) {
        return Some(("That file is too big to be a theme.".into(), false));
    }
    let Ok(text) = std::fs::read_to_string(&picked) else { return Some(("That file could not be opened.".into(), false)) };
    let (names, ids) = names_and_ids(themes, p);
    let base = |m: Mode| themes.base_tokens(m).clone();
    match model::import_theme_text(&text, p.custom_themes.len(), &names, &ids, &base) {
        model::Imported::Err(e) => Some((e, false)),
        model::Imported::Ok(t) => {
            add_custom(p, &t);
            select_theme(p, &t.id, t.mode);
            Some((format!("Added \"{}\" and switched to it.", t.name), true))
        }
    }
}

/// "Export": save the theme as a small file.
fn export_file(t: &Made) -> Option<(String, bool)> {
    let name = theme_file_name(t);
    let target = match automation() {
        Some(d) => Some(d.join(&name)),
        None => crate::app::files::picker::Picker::new().set_title("Save this theme to share").set_directory(start_dir()).set_file_name(&name).add_filter("Frameling themes", &["json"]).save_file(),
    }?;
    Some(match std::fs::write(&target, theme_to_file(t)) {
        Ok(()) => (format!("Saved {}. Anyone can add it with Import a theme file.", target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name)), true),
        Err(e) => (format!("That didn't save: {e}"), false),
    })
}

// ---------------------------------------------------------------- the editor

/// The words in a theme being made are drawn from its own colours, which may be anything. They are moved only as far as they need to be to
/// read on what they sit on (`readableTokens`), so the window stays usable however the theme is going.
pub fn readable(pal: &Palette) -> Palette {
    let mut p = pal.clone();
    let surfaces = [pal.panel, pal.panel_2, pal.raised, pal.bg];
    // The words on every surface the window has. The theme's own colour is kept when it reads on all of them; else the nearest of its own
    // colour moved to read on the panel, or plain dark or light words, whichever reads best on the worst of them.
    let best = |own: Color32, want: f64| -> Color32 {
        let worst = |c: Color32| surfaces.iter().map(|s| crate::app::shell::contrast::contrast(c, *s)).fold(f64::MAX, f64::min);
        let tries = [own, ensure_contrast(own, pal.panel, want), Color32::from_rgb(0x1d, 0x1b, 0x26), Color32::WHITE];
        match tries.iter().copied().find(|c| worst(*c) >= want) {
            Some(c) => c,
            None => tries.iter().copied().max_by(|a, b| worst(*a).total_cmp(&worst(*b))).unwrap_or(own),
        }
    };
    p.text = best(pal.text, 4.5);
    p.muted = best(pal.muted, 4.5);
    p.faint = ensure_contrast(pal.faint, pal.panel, 3.0);
    p.chosen_fg = ensure_contrast(pal.chosen_fg, pal.chosen_bg, 4.5);
    p
}

impl Editor {
    pub fn new(id: &str, from: &Made) -> Editor {
        Editor {
            id: id.to_string(),
            past: Vec::new(),
            future: Vec::new(),
            last: None,
            opened: Snap { tokens: from.tokens.clone(), mode: from.mode },
            confirm_delete: false,
            seed: "#6c8cff".into(),
            seed_mode: from.mode,
            cache: None,
            side_h: 0.0,
        }
    }

    fn commit(&mut self, p: &mut Prefs, cur: &Made, next: Snap, key: Option<&str>, out: &mut EditOut) {
        let now = Instant::now();
        let same = key.is_some_and(|k| self.last.as_ref().is_some_and(|(lk, at)| lk == k && now.duration_since(*at) < Duration::from_millis(900)));
        self.last = key.map(|k| (k.to_string(), now));
        if !same {
            self.past.push(Snap { tokens: cur.tokens.clone(), mode: cur.mode });
            if self.past.len() > 50 {
                self.past.remove(0);
            }
        }
        self.future.clear();
        save_custom(p, &Made { tokens: next.tokens, mode: next.mode, ..cur.clone() });
        out.changed = true;
    }

    fn set_token(&mut self, p: &mut Prefs, cur: &Made, token: &str, value: &str, out: &mut EditOut) {
        if !is_hex(value) || cur.tokens.get(token).is_some_and(|v| v == value) {
            return;
        }
        let mut t = cur.tokens.clone();
        t.insert(token.to_string(), norm_hex(value));
        self.commit(p, cur, Snap { tokens: derive_tokens(&t, cur.mode, Some(&[token])), mode: cur.mode }, Some(token), out);
    }

    fn undo(&mut self, p: &mut Prefs, cur: &Made, out: &mut EditOut) {
        let Some(prev) = self.past.pop() else { return };
        self.last = None;
        self.future.push(Snap { tokens: cur.tokens.clone(), mode: cur.mode });
        save_custom(p, &Made { tokens: prev.tokens, mode: prev.mode, ..cur.clone() });
        out.changed = true;
    }

    fn redo(&mut self, p: &mut Prefs, cur: &Made, out: &mut EditOut) {
        let Some(next) = self.future.pop() else { return };
        self.last = None;
        self.past.push(Snap { tokens: cur.tokens.clone(), mode: cur.mode });
        save_custom(p, &Made { tokens: next.tokens, mode: next.mode, ..cur.clone() });
        out.changed = true;
    }

    fn fix_all(&mut self, p: &mut Prefs, cur: &Made, bad: &[&CheckResult], out: &mut EditOut) {
        let mut tokens = cur.tokens.clone();
        let mut changed: Vec<String> = Vec::new();
        for r in bad {
            // Words get nudged, never the background they sit on. The biggest problems first so they stick.
            let v = fix_pair(&tokens, &r.check);
            if tokens.get(&r.check.fg) != Some(&v) {
                tokens.insert(r.check.fg.clone(), v);
                if !changed.contains(&r.check.fg) {
                    changed.push(r.check.fg.clone());
                }
            }
        }
        if !changed.is_empty() {
            let refs: Vec<&str> = changed.iter().map(String::as_str).collect();
            self.commit(p, cur, Snap { tokens: derive_tokens(&tokens, cur.mode, Some(&refs)), mode: cur.mode }, None, out);
        }
    }

    fn reset(&mut self, p: &mut Prefs, themes: &Themes, cur: &Made, out: &mut EditOut) {
        let base = cur.based_on.as_deref().and_then(|b| themes.list.iter().find(|t| t.id == b));
        let src = match base {
            Some(b) if b.mode == cur.mode => b.tokens.clone(),
            _ => self.opened.tokens.clone(),
        };
        self.commit(p, cur, Snap { tokens: src, mode: cur.mode }, None, out);
        out.say = Some(match base {
            Some(b) => format!("Back to how {} started.", b.name),
            None => "Back to how it was when you opened it.".to_string(),
        });
    }

    fn duplicate(&mut self, themes: &Themes, p: &mut Prefs, cur: &Made, out: &mut EditOut) {
        let (names, ids) = names_and_ids(themes, p);
        let copy = copy_theme(cur, false, &names, &ids);
        if add_custom(p, &copy) {
            out.say = Some(format!("Made \"{}\".", copy.name));
            out.open = Some(copy.id);
            out.changed = true;
        } else {
            out.say = Some("You have a lot of themes already. Delete one to make room.".into());
        }
    }

    /// Draws the editor into the page. `mode` is the mode the app is in now.
    pub fn show(&mut self, pc: &mut PageCx, themes: &Themes, p: &mut Prefs) -> EditOut {
        let mut out = EditOut::default();
        let Some(custom) = p.custom_themes.iter().find(|c| c.id == self.id).cloned() else {
            out.done = true;
            return out;
        };
        let cur = match &self.cache {
            Some((c, m)) if *c == custom => m.clone(),
            _ => {
                let m = made_from(&custom, themes.base_tokens(custom.mode));
                self.cache = Some((custom.clone(), m.clone()));
                m
            }
        };
        let pal = pc.cx.pal.clone();
        let look = pc.cx.look;
        let m = look.metrics();
        let results = check_contrast(&cur.tokens);
        let bad: Vec<&CheckResult> = results.iter().filter(|r| r.level != Level::Good).collect();
        let base = cur.based_on.as_deref().and_then(|b| themes.list.iter().find(|t| t.id == b));

        let x0 = pc.ui.cursor().min.x;
        let width = pc.ui.available_width();
        let top = pc.ui.cursor().min.y;
        let clip_top = pc.ui.clip_rect().top();
        // The top row stays in view as the page scrolls (`StickyPageTop`).
        let bar_y = top.max(clip_top);
        pc.ui.add_space(BAR_H + 10.0);

        // ---- the main column
        let main_x = x0 + SIDE_W + GAP;
        let main_w = (width - SIDE_W - GAP).max(200.0);
        let main_top = pc.ui.cursor().min.y;
        let mut child = pc.ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(main_x, main_top), vec2(main_w, 10_000.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(pc.ui.clip_rect());
        child.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let mut actions: Vec<Act> = Vec::new();
        {
            let mut mc = MainCx { ui: &mut child, cx: &mut *pc.cx, salt: pc.salt, said: &mut pc.said };
            self.main(&mut mc, &cur, &results, &bad, &mut actions);
        }
        let main_bottom = child.min_rect().bottom();
        pc.ui.advance_cursor_after_rect(Rect::from_min_max(pos2(x0, main_top), pos2(x0 + width, main_bottom.max(main_top + self.side_h))));

        // ---- the side column, which keeps beside you as the colours scroll
        let natural = main_top + 4.0;
        let stuck = natural.max(clip_top + BAR_H + 10.0);
        let side_y = if self.side_h > 0.0 { stuck.min((main_bottom - self.side_h).max(natural)) } else { stuck };
        let mut side = pc.ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x0, side_y), vec2(SIDE_W, 2000.0))).layout(egui::Layout::top_down(egui::Align::Min)));
        side.set_clip_rect(pc.ui.clip_rect());
        {
            let mut sc = MainCx { ui: &mut side, cx: &mut *pc.cx, salt: pc.salt, said: &mut pc.said };
            self.side(&mut sc, themes, p, &cur, base.map(|b| b.name.as_str()), &mut actions, &mut out);
        }
        self.side_h = side.min_rect().height();

        // ---- the top row, over the rest
        self.top_bar(pc, Rect::from_min_size(pos2(x0, bar_y), vec2(width, BAR_H)), &pal, look, &cur, p, &mut out);
        let _ = m;

        // ---- what was pressed
        for a in actions {
            self.apply(a, themes, p, &cur, base.map(|b| b.name.clone()), &bad, &mut out);
        }
        out
    }

    fn top_bar(&mut self, pc: &mut PageCx, r: Rect, pal: &Palette, look: crate::app::shell::theme::Look, cur: &Made, p: &mut Prefs, out: &mut EditOut) {
        // A wash over what scrolls beneath, a little wider than the page so nothing peeks past its edges.
        pc.ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() - 30.0, r.top() - 9.0), pos2(r.right() + 30.0, r.bottom() + 6.0)), 0.0, pal.panel);
        let back = Btn::new("All themes").small().icon("prev");
        let bs = btn_size(pc.ui, pc.cx, &back);
        let br = Rect::from_min_size(pos2(r.left(), r.center().y - bs.y / 2.0), bs);
        pc.mark("All themes", br);
        if button(pc.ui, pc.cx, pc.salt.with("th-back"), br, &back, true) {
            out.done = true;
        }
        let name_r = Rect::from_min_max(pos2(br.right() + 10.0, r.top()), pos2(r.right(), r.bottom()));
        let mut name = cur.name.clone();
        let id = pc.salt.with("th-name");
        // The name box: the page colour, a line round it, big bold words.
        let m = look.metrics();
        pc.ui.painter().rect_filled(name_r, cr(m.radius_small), pal.bg);
        let mut child = pc.ui.new_child(egui::UiBuilder::new().max_rect(name_r.shrink2(vec2(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let te = egui::TextEdit::singleline(&mut name).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(look, 800, 16.0)).text_color(pal.text).hint_text(egui::RichText::new("Name your theme").color(pal.faint)).desired_width(name_r.width() - 20.0).align(egui::Align2::LEFT_CENTER);
        let resp = child.add(te);
        pc.ui.painter().rect_stroke(name_r, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        if resp.has_focus() {
            pc.ui.painter().rect_stroke(name_r, cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
        }
        let mut name = name.chars().take(MAX_NAME).collect::<String>();
        if resp.lost_focus() && name.trim().is_empty() {
            name = "My theme".into();
        }
        if name != cur.name {
            save_custom(p, &Made { name, ..cur.clone() });
            out.changed = true;
        }
    }

    /// The picture, the buttons and the mode switch down the left.
    #[allow(clippy::too_many_arguments)]
    fn side(&mut self, c: &mut MainCx, themes: &Themes, p: &Prefs, cur: &Made, base_name: Option<&str>, acts: &mut Vec<Act>, out: &mut EditOut) {
        let look = c.cx.look;
        let m = look.metrics();
        let pal = c.cx.pal.clone();
        let h = theme_art::card_height(SIDE_W);
        let (pic, _) = c.ui.allocate_exact_size(vec2(SIDE_W, h), Sense::hover());
        let preview = Palette::from_theme(&crate::app::shell::theme::Theme { id: cur.id.clone(), name: cur.name.clone(), mode: cur.mode, tokens: cur.tokens.clone() });
        theme_art::draw(c.ui.painter(), look, &preview, pic, theme_art::CARD);
        c.ui.add_space(10.0);

        // Hold to peek, and Use for.
        let in_use = is_in_use(p, cur);
        let peek = Btn::new("Hold to peek").small().icon("eye");
        let use_label = if in_use { format!("In use for {}", mode_label(cur.mode)) } else { format!("Use for {}", mode_label(cur.mode)) };
        let mut use_b = Btn::new(&use_label).small();
        use_b.primary = !in_use;
        if in_use {
            use_b = use_b.icon("check");
        }
        let (ps, us) = (btn_size(c.ui, c.cx, &peek), btn_size(c.ui, c.cx, &use_b));
        let (row, _) = c.ui.allocate_exact_size(vec2(SIDE_W, ps.y.max(us.y)), Sense::hover());
        let (pr, ur) = if ps.x + 6.0 + us.x <= SIDE_W { (Rect::from_min_size(row.min, ps), Rect::from_min_size(pos2(row.left() + ps.x + 6.0, row.top()), us)) } else { (Rect::from_min_size(row.min, ps), Rect::from_min_size(pos2(row.left(), row.top()), us)) };
        let wrapped = ps.x + 6.0 + us.x > SIDE_W;
        let ur = if wrapped {
            c.ui.add_space(us.y + 6.0);
            ur.translate(vec2(0.0, ps.y + 6.0))
        } else {
            ur
        };
        c.mark("Hold to peek", pr);
        button(c.ui, c.cx, c.salt.with("th-peek"), pr, &peek, true);
        let down = c.ui.input(|i| i.pointer.primary_down() && i.pointer.press_origin().is_some_and(|o| pr.contains(o)));
        if down {
            out.peek = true;
        }
        if button(c.ui, c.cx, c.salt.with("th-use"), ur, &use_b, !in_use) {
            acts.push(Act::Use);
        }
        c.ui.add_space(10.0);

        // This theme is for dark or light.
        let words = crate::app::shell::widgets::layout(c.ui.painter(), "This theme is for", font(look, 400, m.fs_small), pal.muted);
        let (wr, _) = c.ui.allocate_exact_size(vec2(SIDE_W, words.size().y + 4.0), Sense::hover());
        c.ui.painter().galley(wr.min, words, Color32::PLACEHOLDER);
        let seg = Control::Seg { options: vec![Opt::new("dark", "Dark").icon("moon"), Opt::new("light", "Light").icon("sun")], value: cur.mode.name().into() };
        let sz = seg.size(c.ui, c.cx);
        let (sr, _) = c.ui.allocate_exact_size(vec2(SIDE_W, sz.y), Sense::hover());
        if let Some(Change::Seg(v)) = control(c.ui, c.cx, c.salt.with("th-mode"), Rect::from_min_size(sr.min, sz), &seg, true) {
            acts.push(Act::Mode(if v == "light" { Mode::Light } else { Mode::Dark }));
        }
        c.ui.add_space(10.0);

        // Undo, Redo, Reset, Duplicate, Export, Delete: as many to a row as fit.
        let mut tools: Vec<(Act, Btn, bool)> = vec![
            (Act::Undo, Btn::new("Undo").small().icon("undo"), !self.past.is_empty()),
            (Act::Redo, Btn::new("Redo").small().icon("redo"), !self.future.is_empty()),
            (Act::Reset, Btn::new("Reset").small(), true),
            (Act::Duplicate, Btn::new("Duplicate").small().icon("duplicate"), true),
            (Act::Export, Btn::new("Export").small().icon("export"), true),
        ];
        let _ = base_name;
        tools.push((if self.confirm_delete { Act::Delete } else { Act::AskDelete }, if self.confirm_delete { Btn::new("Really delete?").small() } else { Btn::new("Delete").small().icon("trash") }, true));
        let (mut x, mut y, mut row_h) = (0.0f32, 0.0f32, 0.0f32);
        let flow_top = c.ui.cursor().min;
        let sizes: Vec<egui::Vec2> = tools.iter().map(|(_, b, _)| btn_size(c.ui, c.cx, b)).collect();
        let mut rects = Vec::new();
        for s in &sizes {
            if x > 0.0 && x + s.x > SIDE_W {
                x = 0.0;
                y += row_h + 6.0;
                row_h = 0.0;
            }
            rects.push(Rect::from_min_size(flow_top + vec2(x, y), *s));
            x += s.x + 6.0;
            row_h = row_h.max(s.y);
        }
        c.ui.allocate_exact_size(vec2(SIDE_W, y + row_h), Sense::hover());
        let rects_of_delete = *rects.last().unwrap_or(&Rect::NOTHING);
        for (((act, b, on), r), _) in tools.into_iter().zip(rects).zip(sizes) {
            let delete_ask = matches!(act, Act::Delete);
            let pressed = if delete_ask { danger_button(c, c.salt.with("th-del"), r, &b) } else { button(c.ui, c.cx, c.salt.with(("th-tool", b.label.clone())), r, &b, on) };
            if pressed {
                acts.push(act);
            }
        }
        // Anything pressed that is not the button puts it back (it loses focus in the browser).
        if self.confirm_delete {
            let delete_r = rects_of_delete;
            if c.ui.input(|i| i.pointer.any_pressed()) && !c.ui.input(|i| i.pointer.interact_pos()).is_some_and(|pos| delete_r.contains(pos)) {
                self.confirm_delete = false;
            }
        }
        let _ = themes;
    }

    /// The helper, the check and every group of colours.
    fn main(&mut self, c: &mut MainCx, cur: &Made, results: &[CheckResult], bad: &[&CheckResult], acts: &mut Vec<Act>) {
        let look = c.cx.look;
        let m = look.metrics();
        let pal = c.cx.pal.clone();
        let w = c.ui.available_width();
        c.ui.add_space(4.0);

        // ---- Start from a colour
        let g_body = wrapped(c.ui.painter(), "Pick one colour you like and Frameling works out a whole set to go with it. You can undo it, and change anything after.", font(look, 400, m.fs_small), pal.muted, w - 24.0, 1.4);
        let head = crate::app::shell::widgets::layout(c.ui.painter(), "Start from a colour", font(look, 700, 14.0), pal.text);
        let row_h = 36.0;
        let box_h = 12.0 + head.size().y + 4.0 + g_body.size().y + 10.0 + row_h + 12.0;
        let (br, _) = c.ui.allocate_exact_size(vec2(w, box_h), Sense::hover());
        panel_box(c.ui, &pal, br, m.radius, pal.line_soft);
        c.mark("Start from a colour", Rect::from_min_size(br.min + vec2(12.0, 12.0), head.size()));
        c.ui.painter().galley(br.min + vec2(12.0, 12.0), head.clone(), Color32::PLACEHOLDER);
        c.ui.painter().galley(br.min + vec2(12.0, 12.0 + head.size().y + 4.0), g_body.clone(), Color32::PLACEHOLDER);
        let ry = br.top() + 12.0 + head.size().y + 4.0 + g_body.size().y + 10.0;
        let sw = Rect::from_min_size(pos2(br.left() + 12.0, ry), vec2(36.0, 36.0));
        {
            let mut child = c.ui.new_child(egui::UiBuilder::new().max_rect(sw));
            let skin = Skin::new(&pal, look);
            let f = ColourField { id: c.salt.with("th-seed"), label: "Colour to start from", value: &self.seed, alpha: false, why: THEME_WHY, size: 36.0, ring: false, square: true, edge: 2.0, quick: false };
            if let Some(v) = colour_field(&mut child, skin, &f).changed {
                self.seed = v;
            }
        }
        let seg = Control::Seg { options: vec![Opt::new("dark", "Dark").icon("moon"), Opt::new("light", "Light").icon("sun")], value: self.seed_mode.name().into() };
        let ssz = seg.size(c.ui, c.cx);
        let sr = Rect::from_min_size(pos2(sw.right() + 10.0, ry + (36.0 - ssz.y) / 2.0), ssz);
        if let Some(Change::Seg(v)) = control(c.ui, c.cx, c.salt.with("th-seedmode"), sr, &seg, true) {
            self.seed_mode = if v == "light" { Mode::Light } else { Mode::Dark };
        }
        let mut mk = Btn::new("Make my palette").icon("palette");
        mk.primary = true;
        let ms = btn_size(c.ui, c.cx, &mk);
        let mr = Rect::from_min_size(pos2(sr.right() + 10.0, ry + (36.0 - ms.y) / 2.0), ms);
        c.mark("Make my palette", mr);
        if button(c.ui, c.cx, c.salt.with("th-palette"), mr, &mk, true) {
            acts.push(Act::Palette(self.seed.clone(), self.seed_mode));
        }
        c.ui.add_space(8.0);

        // ---- Is it easy to read
        let msg = if bad.is_empty() { "Everything looks easy to read.".to_string() } else if bad.len() == 1 { "1 thing may be hard to read or see.".to_string() } else { format!("{} things may be hard to read or see.", bad.len()) };
        let g = crate::app::shell::widgets::layout(c.ui.painter(), &msg, font(look, 700, m.fs), pal.text);
        let fix = Btn::new("Fix them for me").small();
        let fs = btn_size(c.ui, c.cx, &fix);
        let ch = (g.size().y.max(if bad.is_empty() { 0.0 } else { fs.y })) + 24.0;
        let (cr_, _) = c.ui.allocate_exact_size(vec2(w, ch), Sense::hover());
        c.ui.add_space(0.0);
        panel_box(c.ui, &pal, cr_.translate(vec2(0.0, 0.0)), m.radius, if bad.is_empty() { pal.line_soft } else { pal.danger });
        let icon = if bad.is_empty() { "check" } else { "warning" };
        c.cx.icons.paint_at(c.ui, icon, pos2(cr_.left() + 12.0 + 7.0, cr_.center().y), 14.0, pal.text);
        c.ui.painter().galley(pos2(cr_.left() + 12.0 + 20.0, cr_.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        c.mark(&msg, Rect::from_min_size(cr_.min + vec2(12.0, 6.0), vec2(w - 24.0, ch - 12.0)));
        if !bad.is_empty() {
            let r = Rect::from_min_size(pos2(cr_.right() - 12.0 - fs.x, cr_.center().y - fs.y / 2.0), fs);
            if button(c.ui, c.cx, c.salt.with("th-fixall"), r, &fix, true) {
                acts.push(Act::FixAll);
            }
        }
        c.ui.add_space(8.0);

        // ---- the groups
        for grp in EDITOR_GROUPS.iter() {
            c.ui.add_space(20.0);
            let h = crate::app::shell::widgets::layout(c.ui.painter(), grp.label, font(look, 700, 14.0), pal.text);
            let (hr, _) = c.ui.allocate_exact_size(vec2(w, h.size().y + 2.0), Sense::hover());
            c.mark(grp.label, Rect::from_min_size(hr.min, h.size()));
            c.ui.painter().galley(hr.min, h, Color32::PLACEHOLDER);
            let hint = wrapped(c.ui.painter(), grp.hint, font(look, 400, m.fs_small), pal.muted, w, 1.2);
            let (tr, _) = c.ui.allocate_exact_size(vec2(w, hint.size().y + 4.0), Sense::hover());
            c.ui.painter().galley(tr.min, hint, Color32::PLACEHOLDER);
            for ctl in controls_in(grp.id) {
                let probs = problems_for(results, ctl.token);
                let fixable = probs.iter().find(|r| r.check.fg == ctl.token).map(|r| r.check.clone());
                let value = cur.tokens.get(ctl.token).cloned().unwrap_or_default();
                self.colour_row(c, ctl.token, ctl.label, ctl.hint, &value, &probs, fixable.as_ref(), cur, acts);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn colour_row(&mut self, c: &mut MainCx, token: &str, label: &str, hint: &str, value: &str, warnings: &[&CheckResult], fix: Option<&Check>, cur: &Made, acts: &mut Vec<Act>) {
        let look = c.cx.look;
        let m = look.metrics();
        let pal = c.cx.pal.clone();
        let w = c.ui.available_width();
        let text_x = 36.0 + 12.0;
        let hex_w = 88.0;
        let text_w = (w - text_x - 12.0 - hex_w).max(60.0);
        let p = c.ui.painter().clone();
        let name = wrapped(&p, label, font(look, 700, m.fs), pal.text, text_w, 1.25);
        let hint_g = wrapped(&p, hint, font(look, 400, m.fs_small), pal.muted, text_w, 1.25);
        let warns: Vec<_> = warnings.iter().map(|r| wrapped(&p, &r.message, font(look, 700, m.fs_small), pal.danger, text_w - 17.0, 1.3)).collect();
        let fix_b = Btn::new("Make it easier to read").small();
        let fix_s = btn_size(c.ui, c.cx, &fix_b);
        let mut th = name.size().y + 2.0 + hint_g.size().y;
        for g in &warns {
            th += 2.0 + 2.0 + g.size().y;
        }
        let show_fix = fix.is_some() && !warnings.is_empty();
        if show_fix {
            th += 2.0 + 4.0 + fix_s.y;
        }
        let rh = th.max(36.0).max(30.0) + 16.0;
        let (r, _) = c.ui.allocate_exact_size(vec2(w, rh + 1.0), Sense::hover());
        p.line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
        c.mark(label, Rect::from_min_size(r.min + vec2(text_x, 8.0), vec2(name.size().x, name.size().y)));
        // The swatch.
        let sw = Rect::from_min_size(pos2(r.left(), r.top() + 8.0), vec2(36.0, 36.0));
        {
            let mut child = c.ui.new_child(egui::UiBuilder::new().max_rect(sw));
            let skin = Skin::new(&pal, look);
            let lab = label.to_string();
            let f = ColourField { id: c.salt.with(("th-sw", token)), label: &lab, value, alpha: false, why: THEME_WHY, size: 36.0, ring: false, square: true, edge: 2.0, quick: false };
            if let Some(v) = colour_field(&mut child, skin, &f).changed {
                acts.push(Act::Token(token.to_string(), v));
            }
        }
        // The words.
        let mut y = r.top() + 8.0;
        let x = r.left() + text_x;
        let (nh, hh) = (name.size().y, hint_g.size().y);
        p.galley(pos2(x, y), name, Color32::PLACEHOLDER);
        y += nh + 2.0;
        p.galley(pos2(x, y), hint_g, Color32::PLACEHOLDER);
        y += hh;
        for g in warns {
            y += 2.0 + 2.0;
            c.cx.icons.paint_at(c.ui, "warning", pos2(x + 6.5, y + 7.0), 13.0, pal.danger);
            let gh = g.size().y;
            p.galley(pos2(x + 17.0, y), g, Color32::PLACEHOLDER);
            y += gh;
        }
        if show_fix {
            y += 2.0 + 4.0;
            let br = Rect::from_min_size(pos2(x, y), fix_s);
            if button(c.ui, c.cx, c.salt.with(("th-fix", token)), br, &fix_b, true) {
                if let Some(chk) = fix {
                    acts.push(Act::Token(token.to_string(), fix_pair(&cur.tokens, chk)));
                }
            }
        }
        // The colour code.
        let hr = Rect::from_min_size(pos2(r.right() - hex_w, r.top() + 8.0), vec2(hex_w, 30.0));
        let id = c.salt.with(("th-hex", token));
        let focused = c.ui.memory(|mm| mm.has_focus(id));
        let mut text: String = if focused { c.ui.ctx().data(|d| d.get_temp(id.with("buf"))).unwrap_or_else(|| value.to_string()) } else { value.to_string() };
        let before = text.clone();
        p.rect_filled(hr, cr(m.radius_small), pal.bg);
        let mut child = c.ui.new_child(egui::UiBuilder::new().max_rect(hr.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let te = egui::TextEdit::singleline(&mut text).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(mono(m.fs_small)).text_color(pal.text).desired_width(hex_w - 16.0).char_limit(7).align(egui::Align2::LEFT_CENTER);
        let resp = child.add(te);
        p.rect_stroke(hr, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        if resp.has_focus() {
            p.rect_stroke(hr, cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
        }
        if text != before {
            let v = if text.starts_with('#') || text.is_empty() { text.clone() } else { format!("#{text}") };
            text = v.chars().take(7).collect();
            if text.len() == 7 && text[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
                acts.push(Act::Token(token.to_string(), text.to_lowercase()));
            }
        }
        if resp.has_focus() {
            c.ui.ctx().data_mut(|d| d.insert_temp(id.with("buf"), text));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply(&mut self, a: Act, themes: &Themes, p: &mut Prefs, cur: &Made, _base: Option<String>, bad: &[&CheckResult], out: &mut EditOut) {
        match a {
            Act::Use => {
                select_theme(p, &cur.id, cur.mode);
                out.changed = true;
            }
            Act::Mode(m) => {
                if m != cur.mode {
                    // Shadows and hover shades work differently in dark and light, so they are worked out again.
                    let t = derive_tokens(&switch_snap_mode(&cur.tokens, cur.mode, m), m, None);
                    self.commit(p, cur, Snap { tokens: t, mode: m }, None, out);
                }
            }
            Act::Undo => self.undo(p, cur, out),
            Act::Redo => self.redo(p, cur, out),
            Act::Reset => self.reset(p, themes, cur, out),
            Act::Duplicate => self.duplicate(themes, p, cur, out),
            Act::Export => {
                if let Some((say, _)) = export_file(cur) {
                    out.say = Some(say);
                }
            }
            Act::AskDelete => self.confirm_delete = true,
            Act::Delete => {
                delete_custom(p, themes, &cur.id);
                out.changed = true;
                out.done = true;
            }
            Act::Palette(seed, mode) => self.commit(p, cur, Snap { tokens: palette_from_colour(&seed, mode), mode }, None, out),
            Act::FixAll => self.fix_all(p, cur, bad, out),
            Act::Token(t, v) => self.set_token(p, cur, &t, &v, out),
        }
    }
}

fn mode_label(m: Mode) -> &'static str {
    if m == Mode::Dark { "dark mode" } else { "light mode" }
}

/// A thing the person did this frame, done once the page is drawn.
enum Act {
    Use,
    Mode(Mode),
    Undo,
    Redo,
    Reset,
    Duplicate,
    Export,
    AskDelete,
    Delete,
    Palette(String, Mode),
    FixAll,
    Token(String, String),
}

struct MainCx<'a, 'b, 'c> {
    ui: &'a mut Ui,
    cx: &'a mut super::widgets::Cx<'b>,
    salt: Id,
    said: &'c mut Vec<String>,
}

impl MainCx<'_, '_, '_> {
    /// Words on the page the search can find (the editor's are not lit; they are only named).
    fn mark(&mut self, label: &str, _rect: Rect) {
        self.said.push(label.to_string());
    }
}

/// Text wrapped at a width, with a line height as a multiple of the size (CSS `line-height`).
fn wrapped(p: &egui::Painter, text: &str, f: egui::FontId, c: Color32, w: f32, line: f32) -> std::sync::Arc<egui::Galley> {
    let size = f.size;
    let mut job = egui::text::LayoutJob::simple(text.to_string(), f, c, w.max(10.0));
    for sec in &mut job.sections {
        sec.format.line_height = Some(size * line);
    }
    p.layout_job(job)
}

/// A box with the panel's second shade, a thin line round it and rounded corners (`.th-helper`, `.th-check`).
fn panel_box(ui: &Ui, pal: &Palette, r: Rect, radius: f32, edge: Color32) {
    ui.painter().rect_filled(r, cr(radius), pal.panel_2);
    ui.painter().rect_stroke(r, cr(radius), Stroke::new(1.0, edge), StrokeKind::Inside);
}

/// The red button that asks "Really delete?" (`.th-danger`): the danger colour with words that read on it.
fn danger_button(c: &mut MainCx, id: Id, r: Rect, b: &Btn) -> bool {
    let pal = c.cx.pal.clone();
    let m = c.cx.look.metrics();
    let resp = c.ui.interact(r, id, Sense::click());
    let on = ensure_contrast(pal.bg, pal.danger, 4.5);
    let p = c.ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), pal.danger);
    if resp.hovered() {
        p.rect_stroke(r, cr(m.radius_small), Stroke::new(2.0, with_alpha_pub(on, 0.6)), StrokeKind::Inside);
        c.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let g = crate::app::shell::widgets::layout(&p, &b.label, font(c.cx.look, 600, m.fs_small), on);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp.clicked()
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::data;

    fn themes() -> Themes {
        Themes::from_json(&serde_json::from_str(data::THEMES).unwrap())
    }

    #[test]
    fn a_copy_is_yours_switched_on_and_remembers_where_it_came_from() {
        let mut t = themes();
        let mut p = Prefs::default();
        let copy = make_copy(&t, &mut p, "midnight-sketchbook").unwrap();
        assert_eq!(copy.name, "Midnight Sketchbook copy");
        assert_eq!(copy.based_on.as_deref(), Some("midnight-sketchbook"));
        assert_eq!(p.dark_theme, copy.id);
        assert_eq!(p.custom_themes.len(), 1);
        // The app draws it once the themes catch up with the preferences, every colour in place.
        assert!(t.sync_custom(&p.custom_themes));
        assert!(!t.sync_custom(&p.custom_themes));
        let drawn = t.get(&copy.id).unwrap();
        assert_eq!(drawn.tokens, t.get("midnight-sketchbook").unwrap().tokens);
        // A copy of a copy keeps the same house theme behind it, and a new name.
        let again = make_copy(&t, &mut p, &copy.id).unwrap();
        assert_eq!((again.name.as_str(), again.based_on.as_deref()), ("Midnight Sketchbook copy 2", Some("midnight-sketchbook")));
    }

    #[test]
    fn a_light_copy_goes_to_the_light_slot() {
        let t = themes();
        let mut p = Prefs::default();
        let copy = make_copy(&t, &mut p, "paper-and-honey").unwrap();
        assert_eq!((p.light_theme.as_str(), p.dark_theme.as_str()), (copy.id.as_str(), "midnight-sketchbook"));
    }

    #[test]
    fn there_is_a_limit_and_it_says_so() {
        let t = themes();
        let mut p = Prefs::default();
        for _ in 0..MAX_CUSTOM_THEMES {
            make_copy(&t, &mut p, "midnight-sketchbook").unwrap();
        }
        assert_eq!(make_copy(&t, &mut p, "midnight-sketchbook").unwrap_err(), "You have a lot of themes already. Delete one to make room.");
        assert_eq!(p.custom_themes.len(), MAX_CUSTOM_THEMES);
    }

    #[test]
    fn deleting_puts_the_slot_back_to_the_usual_theme_of_its_own_mode() {
        let t = themes();
        let mut p = Prefs::default();
        let copy = make_copy(&t, &mut p, "paper-and-honey").unwrap();
        // Used for the night too, so both slots hold it.
        p.dark_theme = copy.id.clone();
        delete_custom(&mut p, &t, &copy.id);
        assert!(p.custom_themes.is_empty());
        assert_eq!((p.light_theme.as_str(), p.dark_theme.as_str()), ("paper-and-honey", "paper-and-honey"));
    }

    #[test]
    fn what_is_in_use_is_by_the_themes_own_mode() {
        let t = themes();
        let mut p = Prefs::default();
        let copy = make_copy(&t, &mut p, "midnight-sketchbook").unwrap();
        assert!(is_in_use(&p, &copy));
        p.dark_theme = "moonlit-pond".into();
        assert!(!is_in_use(&p, &copy));
        select_theme(&mut p, &copy.id, copy.mode);
        assert!(is_in_use(&p, &copy));
    }

    #[test]
    fn next_theme_goes_on_to_yours() {
        let mut t = themes();
        let mut p = Prefs::default();
        let copy = make_copy(&t, &mut p, "midnight-sketchbook").unwrap();
        t.sync_custom(&p.custom_themes);
        let last_dark = t.list.iter().filter(|x| x.mode == Mode::Dark).next_back().unwrap().id.clone();
        assert_eq!(t.next(Mode::Dark, &last_dark).unwrap().id, copy.id);
        assert_eq!(t.next(Mode::Dark, &copy.id).unwrap().id, t.list.iter().find(|x| x.mode == Mode::Dark).unwrap().id);
    }

    #[test]
    fn the_words_stay_readable_whatever_colours_a_theme_has() {
        let mut pal = Palette::from_theme(&themes().list[0]);
        pal.panel = Color32::from_rgb(0x20, 0x20, 0x20);
        pal.text = Color32::from_rgb(0x25, 0x25, 0x25);
        pal.muted = Color32::from_rgb(0x28, 0x28, 0x28);
        let r = readable(&pal);
        assert!(crate::app::shell::contrast::contrast(r.text, r.panel) >= 4.5);
        assert!(crate::app::shell::contrast::contrast(r.muted, r.panel) >= 4.5);
    }

    #[test]
    fn a_theme_file_can_be_saved_and_read_back() {
        let mut t = themes();
        let mut p = Prefs::default();
        let copy = make_copy(&t, &mut p, "midnight-sketchbook").unwrap();
        let text = theme_to_file(&copy);
        let (names, ids) = names_and_ids(&t, &p);
        let base = |m: Mode| t.base_tokens(m).clone();
        match model::import_theme_text(&text, 1, &names, &ids, &base) {
            model::Imported::Ok(back) => {
                assert_eq!(back.tokens, copy.tokens);
                assert_eq!(back.name, "Midnight Sketchbook copy 2");
                assert_ne!(back.id, copy.id);
            }
            model::Imported::Err(e) => panic!("{e}"),
        }
        t.sync_custom(&p.custom_themes);
    }
}
