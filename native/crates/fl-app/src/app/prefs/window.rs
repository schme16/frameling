//! The Preferences window (`PrefsModal.tsx`): a dim wash over the app, a box with a title, the search box, the page tabs down the
//! left and the page on the right. It is the shell's: the shell opens it (the Preferences command, or a setting picked in the
//! palette), hands it the preferences to change, and applies what changed. A page lives in its own file.

use std::rc::Rc;
use crate::app::shell::pointer::PointerExt;
use std::time::Instant;

use egui::{Align2, Area, Color32, Context, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use fl_doc::choices::{ChoiceDef, Choices};
use fl_doc::keys;
use fl_doc::registry::Registry;

use crate::app::shell::icons::Icons;
use crate::app::shell::prefs::Prefs;
use crate::app::shell::theme::{Look, Palette, Themes, font};
use crate::app::shell::widgets::{layout, shadow_shape, themed_scroll};

use super::index::{self, PrefRow};
use super::page::PageCx;
use super::pages::{PAGES, Page};
use super::palette_link::{self, Slot};
use super::search::{DEFAULT_LIMIT, Hit, Index};
use super::widgets::{self, Cx, cr};
use super::{behaviour, choices as store, general, keyboard, later, light, search_box, themes};

/// Everything the window reads and changes, lent by the shell for one frame.
pub struct Model<'a> {
    pub prefs: &'a mut Prefs,
    pub registry: &'a Registry,
    pub themes: &'a Themes,
    /// The mode the app is in now (dark or light), which "Make my own theme" copies from.
    pub mode: crate::app::shell::theme::Mode,
    pub pal: &'a Palette,
    pub look: Look,
    pub icons: &'a mut Icons,
    pub mac: bool,
    /// The menus and the changes behind them, for the Menus page.
    pub menus: &'a mut super::menus_page::Link,
    /// The pen settings and the pad's samples, for the Pen and tablet page.
    pub pen: &'a mut super::pen_page::PenLink,
    /// What the Plugins and Features pages show and ask for.
    pub plugins: &'a mut super::plugins_link::PluginsLink,
    /// The performance settings and what was found about drawing, for the Performance page.
    pub perf: &'a mut super::perf_page::PerfLink,
    /// The snapping choices, for the Snapping page.
    pub snap: &'a mut super::snap_page::SnapLink,
    /// The workspaces, for the Workspaces page.
    pub ws: &'a mut super::workspaces_page::WsLink,
}

/// What happened, for the shell to act on.
#[derive(Default)]
pub struct Outcome {
    pub close: bool,
    /// A preference changed, so it should be saved and applied.
    pub changed: bool,
    pub say: Option<String>,
    /// The person asked the search to look in the help instead.
    pub help_for: Option<String>,
    /// A help topic a page asked for.
    pub help_topic: Option<String>,
}

pub struct Window {
    pub open: bool,
    pub page: Page,
    query: String,
    at: usize,
    scroll_hit: bool,
    focus_search: bool,
    /// Words to find on the page once it has drawn, and light.
    light: Option<String>,
    lit: Option<(usize, Instant)>,
    want_scroll: bool,
    focus_cmd: Option<String>,
    key: keyboard::State,
    menus: super::menus_page::State,
    /// The words on the page as it drew last frame.
    said: Vec<String>,
    index: Option<Index>,
    palette_index: Option<Index>,
    defs: Vec<Rc<ChoiceDef>>,
    pub choices: Choices,
    /// Where toasts go (the shell sets it): answering every question at once says so with an Undo.
    pub asks: Option<crate::app::ask::Queue>,
    /// The keymap the index's command rows were made with.
    index_for: Option<(String, keys::Overrides)>,
    page_changed: bool,
    /// The Themes page: the theme open in the editor, and Hold to peek.
    pub themes_state: themes::State,
    /// Frames drawn since the window opened (the first few are for measuring).
    opened_frames: u32,
}

impl Window {
    /// `persist`: the remembered answers are kept in the settings folder (tests keep them in memory).
    pub fn new(defs: Vec<ChoiceDef>, persist: bool) -> Window {
        let choices = store::load(&defs, persist);
        Window {
            open: false,
            page: Page::General,
            query: String::new(),
            at: 0,
            scroll_hit: false,
            focus_search: false,
            light: None,
            lit: None,
            want_scroll: false,
            focus_cmd: None,
            key: keyboard::State::default(),
            menus: Default::default(),
            said: Vec::new(),
            index: None,
            palette_index: None,
            defs: defs.into_iter().map(Rc::new).collect(),
            choices,
            asks: None,
            index_for: None,
            page_changed: false,
            themes_state: themes::State::default(),
            opened_frames: 0,
        }
    }

    /// The ids of the remembered answers the Behaviour and Streaming pages list.
    pub fn def_ids(&self) -> Vec<String> {
        self.defs.iter().map(|d| d.id.clone()).collect()
    }

    /// Lists a remembered answer only the native app has on Behaviour (or Streaming), and in the search, next to today's.
    pub fn add_def(&mut self, def: ChoiceDef) {
        let def = Rc::new(def);
        match self.defs.iter().position(|d| d.id == def.id) {
            Some(at) => self.defs[at] = def,
            None => self.defs.push(def),
        }
        self.index = None;
        self.palette_index = None;
        self.index_for = None;
    }

    /// Opens at a page, optionally scrolled to a command (Keyboard) or lighting a row by its words.
    pub fn open_at(&mut self, page: Page, command: Option<&str>, light: Option<&str>) {
        self.open = true;
        self.opened_frames = 0;
        self.page = page;
        self.query.clear();
        self.at = 0;
        self.focus_cmd = command.map(str::to_string);
        self.light = light.map(str::to_string);
        self.lit = None;
        self.want_scroll = command.is_some() || light.is_some();
        self.key = keyboard::State::default();
        self.page_changed = true;
        // The search box takes the keyboard when it opens (`data-autofocus`).
        self.focus_search = true;
    }

    /// Opens with the search box ready to type in (the Search settings command).
    pub fn open_search(&mut self) {
        self.open_at(self.page, None, None);
        self.focus_search = true;
    }

    /// Types into the search box (for a harness).
    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
        self.at = 0;
    }

    /// The theme being made, while the window is open on the Themes page with the editor up: the whole app shows it as it changes.
    pub fn editing_theme(&self) -> Option<&str> {
        if self.open && self.page == Page::Themes { self.themes_state.editing() } else { None }
    }

    pub fn close(&mut self) {
        self.themes_state.stop();
        self.open = false;
        self.key.rec = None;
        self.key.clash = None;
    }

    /// The words on the page as it drew last frame.
    #[allow(dead_code)]
    pub fn said(&self) -> &[String] {
        &self.said
    }

    /// Which of those words is lit now.
    #[allow(dead_code)]
    pub fn lit_row(&self) -> Option<usize> {
        self.lit.map(|(i, _)| i)
    }

    /// A key is being recorded, so the shortcut handler stands back.
    pub fn recording(&self) -> bool {
        self.open && self.key.rec.is_some()
    }

    fn ensure_index(&mut self, registry: &Registry, prefs: &Prefs) {
        let now = (prefs.keymap_set.clone(), prefs.keymap.clone());
        if self.index.is_some() && self.index_for.as_ref() == Some(&now) {
            return;
        }
        let commands = registry.all_commands();
        let layered = keys::layered_overrides(&prefs.keymap_set, &commands, &prefs.keymap);
        let defs: Vec<ChoiceDef> = self.defs.iter().map(|d| (**d).clone()).collect();
        let mut rows = index::all_rows(&commands, &defs, &layered);
        // What only the native app has, so the search finds it too.
        rows.extend(index::native_rows());
        if self.palette_index.is_none() {
            self.palette_index = Some(Index::new(palette_link::palette_rows(&rows)));
        }
        self.index = Some(Index::new(rows));
        self.index_for = Some(now);
    }

    /// The palette's list with a few settings let in (`withSettings`): where each of `hits` goes, and the settings between them.
    pub fn palette_slots(&mut self, registry: &Registry, prefs: &Prefs, query: &str, hits: usize) -> Vec<Slot> {
        if super::fields::js_trim(query).is_empty() {
            return (0..hits).map(Slot::Hit).collect();
        }
        self.ensure_index(registry, prefs);
        palette_link::with_settings(self.palette_index.as_ref().expect("built above"), hits, query, 6, 3)
    }

    /// A row the palette found, as the window needs it to open there.
    pub fn palette_row(&self, row: usize) -> Option<&PrefRow> {
        self.palette_index.as_ref().and_then(|i| i.rows.get(row))
    }

    /// Opens at a row found in the palette.
    pub fn open_row(&mut self, row: &PrefRow) {
        self.open_at(row.page, row.command_id.as_deref(), if row.command_id.is_some() { None } else { Some(row.find.as_deref().unwrap_or(&row.label)) });
    }

    /// Draws the window over everything and reports what happened.
    pub fn show(&mut self, ctx: &Context, m: &mut Model) -> Outcome {
        let mut out = Outcome::default();
        if !self.open {
            return out;
        }
        // Hold to peek: the window steps aside while the button is down, so the whole app shows in the theme being made.
        if self.themes_state.peek {
            if ctx.input(|i| i.pointer.any_down()) {
                ctx.request_repaint();
                return out;
            }
            self.themes_state.peek = false;
        }
        if self.page != Page::Themes {
            self.themes_state.stop();
        }
        // The search box asks for the keyboard until it has it; a press somewhere else is the person choosing a box of their own.
        if self.focus_search && ctx.input(|i| i.pointer.any_pressed()) && self.opened_frames > 2 {
            self.focus_search = false;
        }
        self.opened_frames = self.opened_frames.saturating_add(1);
        self.ensure_index(m.registry, m.prefs);
        let screen = ctx.content_rect();
        let look = m.look;
        let metrics = look.metrics();
        let mut pal = m.pal.clone();
        // A theme being made can be any colours at all: the words round it are moved only as far as they need to be to read.
        if self.editing_theme().is_some() {
            pal = super::theme_editor::readable(&pal);
        }

        // A key being recorded takes everything, so Escape cancels that first.
        let all = m.registry.all_commands();
        let env = keyboard::Env { all: &all, mac: m.mac };
        if self.key.rec.is_some() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.key.rec = None;
            } else if let Some(say) = keyboard::listen(ctx, m.prefs, &mut self.key, &env) {
                out.say = Some(say);
            }
            out.changed = true;
        } else if self.query.trim().is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            out.close = true;
        }

        // 900 by 640 of room inside, and the one-pixel border goes outside that (`.ui-modal` is content-box), so the box is 902 by 642.
        let width = (screen.width() - 48.0).min(900.0) + 2.0;
        // `FRAMELING_PREFS_HEIGHT=1300` makes the window taller, for a picture of a whole page.
        let room: f32 = std::env::var("FRAMELING_PREFS_HEIGHT").ok().and_then(|v| v.parse().ok()).unwrap_or(640.0);
        let height = (screen.height() - 48.0).min(room) + 2.0;
        let rect = Rect::from_center_size(screen.center(), vec2(width, height));
        let radius = metrics.radius + if look == Look::Cosy { 4.0 } else { 0.0 };
        let mut tip: Option<(egui::Pos2, String, String)> = None;

        // The dim wash behind: a press near the box does nothing, and one well clear of it follows "Pressing beside a dialog".
        if crate::app::files::ui::backdrop_around(ctx, pal.backdrop(), "prefs", Some(rect)) {
            out.close = true;
        }
        Area::new(Id::unique("prefs-window")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            ui.set_clip_rect(rect.expand(40.0));
            let (_, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            let p = ui.painter().clone();
            p.add(shadow_shape(rect, radius, &pal.shadow));
            p.rect_filled(rect, cr(radius), pal.panel);
            p.rect_stroke(rect, cr(radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            let mut cx = Cx { pal: &pal, look, icons: &mut *m.icons };

            // The title and the close button.
            let head_h = 55.0;
            let head = Rect::from_min_size(rect.min, vec2(width, head_h));
            let t = layout(&p, "Preferences", font(look, 800, 17.0), pal.text);
            p.galley(pos2(head.left() + 20.0, head.center().y - t.size().y / 2.0), t, Color32::PLACEHOLDER);
            p.line_segment([pos2(head.left() + 1.0, head.bottom()), pos2(head.right() - 1.0, head.bottom())], Stroke::new(1.0, pal.line_soft));
            let close = Rect::from_center_size(pos2(head.right() - 14.0 - 15.0, head.center().y), vec2(30.0, 30.0));
            let cr_ = ui.interact(close, Id::unique("prefs-close"), Sense::click()).hand();
            if cr_.hovered() {
                p.rect_filled(close, cr(metrics.radius_small), pal.hover_bg);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            cx.icons.paint_at(ui, "close", close.center(), 16.0, pal.muted);
            if cr_.clicked() {
                out.close = true;
            }

            // The search row.
            let srow = Rect::from_min_size(pos2(rect.left(), head.bottom() + 1.0), vec2(width, metrics.control_h + 22.0));
            let hits: Vec<Hit> = self.index.as_ref().map(|i| i.search(&self.query, DEFAULT_LIMIT)).unwrap_or_default();
            let sid = Id::unique("prefs-search");
            let sb = search_box::draw_box(ui, &mut cx, srow, &mut self.query, &mut self.focus_search, hits.len(), &mut self.at, sid);
            if sb.changed {
                self.scroll_hit = true;
            }
            p.line_segment([pos2(srow.left() + 1.0, srow.bottom()), pos2(srow.right() - 1.0, srow.bottom())], Stroke::new(1.0, pal.line_soft));
            let body = Rect::from_min_max(pos2(rect.left() + 1.0, srow.bottom() + 1.0), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
            let searching = !self.query.trim().is_empty();

            if searching {
                let index = self.index.as_ref().expect("built above");
                let rows = &index.rows;
                let keys_of = |r: &PrefRow| -> Vec<String> {
                    let Some(id) = &r.command_id else { return Vec::new() };
                    let layered = keys::layered_overrides(&m.prefs.keymap_set, &all, &m.prefs.keymap);
                    all.iter().find(|c| &c.id == id).and_then(|c| keys::effective_keys(c.as_ref(), &layered).first().map(|k| keys::combo_parts(k, m.mac))).unwrap_or_default()
                };
                let r = search_box::draw_results(ui, &mut cx, body, rows, &hits, &keys_of, &mut self.at, &self.query, &mut self.scroll_hit);
                if r.help_instead || sb.help_instead {
                    out.help_for = Some(self.query.trim().to_string());
                }
                if let Some(i) = r.go.or(sb.go) {
                    if let Some(h) = hits.get(i) {
                        let row = rows[h.row].clone();
                        self.query.clear();
                        self.open_row(&row);
                    }
                }
                return;
            }

            // The page tabs.
            let nav = Rect::from_min_max(body.min, pos2(body.min.x + 200.0, body.max.y));
            p.rect_filled(nav, egui::CornerRadius { nw: 0, ne: 0, sw: cr(radius).sw, se: 0 }, pal.panel_2);
            p.line_segment([pos2(nav.right(), nav.top()), pos2(nav.right(), nav.bottom())], Stroke::new(1.0, pal.line_soft));
            let mut y = nav.top() + 12.0;
            for info in PAGES {
                let r = Rect::from_min_size(pos2(nav.left() + 12.0, y), vec2(nav.width() - 24.0, 34.0));
                let resp = ui.interact(r, Id::unique(("prefs-tab", info.id)), Sense::click()).hand();
                let chosen = self.page == info.page;
                if chosen {
                    p.rect_filled(r, cr(metrics.radius_small), pal.chosen_bg);
                } else if resp.hovered() {
                    p.rect_filled(r, cr(metrics.radius_small), pal.hover_bg);
                }
                let fg = if chosen { pal.chosen_fg } else { pal.text };
                cx.icons.paint_at(ui, info.icon, pos2(r.left() + 12.0 + 8.0, r.center().y), 16.0, fg);
                let g = layout(&p, info.label, font(look, 700, metrics.fs), fg);
                p.galley(pos2(r.left() + 12.0 + 16.0 + 8.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if resp.clicked() && !chosen {
                    self.page = info.page;
                    self.light = None;
                    self.lit = None;
                    self.focus_cmd = None;
                    self.page_changed = true;
                }
                y += 38.0;
            }

            // The page.
            let page_area = Rect::from_min_max(pos2(nav.right() + 1.0, body.top()), pos2(body.right() - 5.0, body.bottom() - 5.0));
            // The words sit this far in from the page's edge, so a lit row's wash has room round them.
            let row_pad = look.metrics().row_pad_x;
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(page_area.shrink2(vec2(18.0 - row_pad, 0.0))).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(page_area.intersect(ui.clip_rect()));
            let page = self.page;
            // F1 over a page reads the page's own help topic.
            crate::app::help::point_at_rect(ctx, page_area, page.info().help);
            // The editor scrolls on its own, from the top, and the gallery keeps its place for when you come back.
            let scroll_id = ("prefs-page", page.id(), self.themes_state.editing().is_some());
            let reset_top = std::mem::take(&mut self.page_changed);
            let lit = self.lit;
            let scroll_now = self.want_scroll && (lit.is_some() || self.focus_cmd.is_some());
            let focus_cmd = self.focus_cmd.clone();
            let (said, page_out, explain, scrolled) = {
                let defs = &self.defs;
                let choices = &self.choices;
                let asks = self.asks.clone();
                let key_state = &mut self.key;
                let menus_state = &mut self.menus;
                let menus_link = &mut *m.menus;
                let pen_link = &mut *m.pen;
                let plugins_link = &mut *m.plugins;
                let perf_link = &mut *m.perf;
                let snap_link = &mut *m.snap;
                let ws_link = &mut *m.ws;
                let registry = m.registry;
                let mac = m.mac;
                let prefs = &mut *m.prefs;
                let theme_list = m.themes;
                let app_mode = m.mode;
                let themes_state = &mut self.themes_state;
                let mut result = None;
                // The wheel over Diagnostics' wheel box is the box's, not the page's.
                if page == Page::Diagnostics {
                    super::wheel_check::claim(ctx, &super::canvas_link::CanvasSettings::read(choices));
                }
                let _ = reset_top;
                themed_scroll(&mut child, &pal, scroll_id, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(row_pad as i8, 0)).show(ui, |ui| {
                        ui.add_space(9.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let salt = Id::unique(("prefs", page.id()));
                        let show_words = prefs.show_explanations;
                        let mut pc = PageCx::new(ui, &mut cx, show_words, lit, scroll_now, salt);
                        let po = match page {
                            Page::General => general::show(&mut pc, prefs),
                            Page::Themes => themes::show(&mut pc, theme_list, prefs, themes_state, app_mode),
                            Page::Behaviour => {
                                let say = behaviour::show(&mut pc, defs, choices, asks.as_ref());
                                general::PageOut { say, ..Default::default() }
                            }
                            Page::Diagnostics => super::diagnostics::show(&mut pc, prefs, choices),
                            Page::Keyboard => keyboard::show(&mut pc, key_state, &env, prefs, focus_cmd.as_deref()),
                            Page::Menus => {
                                super::menus_page::show(&mut pc, menus_state, menus_link, registry, mac);
                                general::PageOut::default()
                            }
                            Page::Workspaces => {
                                super::workspaces_page::show(&mut pc, ws_link);
                                general::PageOut::default()
                            }
                            Page::Snapping => {
                                // The view options are the canvas's, kept by the app, not by the preferences.
                                super::snap_page::show(&mut pc, snap_link);
                                general::PageOut::default()
                            }
                            Page::Pen => {
                                super::pen_page::show(&mut pc, pen_link);
                                general::PageOut::default()
                            }
                            Page::Plugins => {
                                super::plugins_page::show(&mut pc, plugins_link);
                                general::PageOut::default()
                            }
                            Page::Features => {
                                super::plugins_page::show_features(&mut pc, plugins_link);
                                general::PageOut::default()
                            }
                            Page::Performance => {
                                let go = super::perf_page::show(&mut pc, perf_link);
                                general::PageOut { go, ..Default::default() }
                            }
                            other => {
                                let changed = later::show(&mut pc, other, defs, choices, prefs);
                                general::PageOut { changed, ..Default::default() }
                            }
                        };
                        pc.ui.add_space(24.0);
                        result = Some((std::mem::take(&mut pc.said), po, pc.explain.take(), scroll_now && !pc.scroll));
                    });
                });
                result.expect("the page drew")
            };
            self.said = said;
            if scrolled {
                self.want_scroll = false;
            }
            tip = explain;
            if page_out.changed {
                out.changed = true;
            }
            if let Some(say) = page_out.say {
                out.say = Some(say);
            }
            if page_out.help.is_some() {
                out.help_topic = page_out.help;
            }
            if let Some(go) = page_out.go {
                self.page = go;
                self.page_changed = true;
            }
        });

        // Words to light, found once the page has said what is on it.
        if let Some(words) = self.light.clone() {
            if !self.said.is_empty() {
                self.light = None;
                if let Some(i) = light::find_on_page(&self.said, &words) {
                    self.lit = Some((i, Instant::now()));
                    self.want_scroll = true;
                } else {
                    self.want_scroll = false;
                }
                ctx.request_repaint();
            }
        }
        if let Some((at, title, words)) = tip {
            let mut icons_unused = ();
            let _ = &mut icons_unused;
            let cx = Cx { pal: &pal, look, icons: &mut *m.icons };
            widgets::tip(ctx, &cx, at, &title, &words);
        }
        // Keep the choices' answers in the canvas's hands: the shell reads them each frame.
        let _ = Align2::CENTER_CENTER;
        if out.close {
            self.close();
        }
        out
    }
}
