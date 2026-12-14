//! The help browser (`src/ui/HelpBrowser.tsx`, the big window): a list of topics, a search, and the topic page drawn from its Markdown
//! with the picture or clip for the mode in use. F1 and the Help command open it (on the topic for what the pointer is over, or the
//! contents), "Learn more" on a question sheet and every `?` in Preferences and the Export window open it on their own topic, and a
//! link in a topic goes to another topic or runs a command.
//!
//! The words of the topics (`native/data/help/<id>.md`) are in the program; the 856 pictures and clips are not, they are
//! read from the `help` folder beside it (`media.rs`), as today's read `help/` from the app's own files. Clips play through FFmpeg
//! (`video.rs`).

#[cfg(test)]
mod audit;
pub mod markdown;
pub mod media;
pub mod panel;
pub mod pictures;
pub mod rich;
pub mod search;
pub mod video;
pub mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use egui::{Align2, Area, Color32, Context, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use fl_doc::registry::{HelpTopic, Registry};

use crate::app::files::quill::{Qx, Quill};
use crate::app::prefs::widgets::{Btn, Cx, btn_size, button, cr};
use crate::app::shell::icons::Icons;
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::{Look, Mode, Palette, font};
use crate::app::shell::widgets::{layout, layout_spaced, shadow_shape, themed_scroll};
use markdown::{Block, HelpLink};
use media::HelpMode;
use pictures::{Media, Shown};
use search::{Hit, Index, Section};
use view::{Click, Page, Style};

#[derive(Clone, Debug, Default, PartialEq)]
struct Nav {
    topic: Option<String>,
    anchor: Option<String>,
}

#[derive(Default)]
pub struct Outcome {
    pub close: bool,
    /// A command a topic's link asked to run.
    pub command: Option<String>,
    /// "Back to the question": the sheet that stepped aside has its turn again.
    pub back_to_question: bool,
}

/// What the browser reads from the app for one frame.
pub struct Model<'a> {
    pub registry: &'a Registry,
    pub pal: &'a Palette,
    pub look: Look,
    pub icons: &'a mut Icons,
    pub mode: Mode,
    pub reduce_motion: bool,
    pub show_quill: bool,
    /// The title of a question that stepped aside for the help, if one is waiting.
    pub waiting_for: Option<String>,
}

#[derive(Default)]
pub struct Help {
    pub open: bool,
    nav: Nav,
    history: Vec<Nav>,
    query: String,
    index: Option<Index>,
    hits: Vec<Hit>,
    hits_for: Option<String>,
    blocks: Option<(String, Vec<Block>)>,
    /// A heading to bring into view, and for how many more frames to ask (the first frames are still being measured).
    anchor: Option<(String, u8)>,
    focus_search: bool,
    media: Option<Media>,
    quill: Option<Quill>,
    /// Drawn in the Help panel of the dock, with narrower margins, not in the big window.
    compact: bool,
}

/// F1 over a part of the screen: the topic that part says it is about. A part marks itself while the pointer is over it (`point_at`),
/// and F1 reads what the last frame had.
mod pointed {
    use egui::{Context, Id};

    #[derive(Clone, Default)]
    struct Marks {
        now: Option<String>,
        last: Option<String>,
    }

    fn id() -> Id {
        Id::unique("help-pointed-at")
    }

    /// Marks `topic` as what the pointer is over, if `over` is true. Parts drawn later (nearer the pointer) win.
    pub fn mark(ctx: &Context, over: bool, topic: &str) {
        if over {
            ctx.data_mut(|d| d.get_temp_mut_or_default::<Marks>(id()).now = Some(topic.to_string()));
        }
    }

    /// Called once at the start of a frame: what was marked last frame is now what F1 reads.
    pub fn roll(ctx: &Context) {
        ctx.data_mut(|d| {
            let m = d.get_temp_mut_or_default::<Marks>(id());
            m.last = m.now.take();
        });
    }

    pub fn current(ctx: &Context) -> Option<String> {
        ctx.data(|d| d.get_temp::<Marks>(id()).and_then(|m| m.last))
    }
}

/// The same, for a part that knows its rectangle and not a response.
pub fn point_at_rect(ctx: &Context, rect: Rect, topic: &str) {
    pointed::mark(ctx, ctx.pointer_latest_pos().is_some_and(|p| rect.contains(p)), topic);
}

/// A part of the app asks for a help topic to be opened (the `?` in Preferences, the Export window's, a panel's). The shell opens it
/// at the start of the next frame, so a part never needs the shell in its hand.
pub fn ask(ctx: &Context, topic: &str, anchor: Option<&str>) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<(String, Option<String>)>>(Id::unique("help-asked")).push((topic.to_string(), anchor.map(str::to_string))));
    ctx.request_repaint();
}

/// The topics asked for since the last time, oldest first.
pub fn take_requests(ctx: &Context) -> Vec<(String, Option<String>)> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<(String, Option<String>)>>(Id::unique("help-asked"))))
}

/// Once a frame, before the keys are read.
pub fn roll_pointer(ctx: &Context) {
    pointed::roll(ctx);
}

/// What F1 should show: the topic under the pointer, if it is one the registry has.
pub fn pointed_topic(ctx: &Context, reg: &Registry) -> Option<String> {
    pointed::current(ctx).filter(|t| reg.get_help(t).is_some())
}

/// The words of every built-in topic, loaded into the registry once (`loadHelpBodies`).
pub fn ensure_bodies(reg: &Registry) {
    if reg.help_bodies_loaded() {
        return;
    }
    // The tests hold today's words to the goldens, so they get exactly today's; the app adds what only the native Quill has.
    reg.set_help_bodies(if cfg!(test) { crate::app::shell::data::help_bodies() } else { crate::app::shell::data::help_bodies_native() });
}

impl Help {
    pub fn new() -> Help {
        Help::default()
    }

    /// Opens on a topic (and a heading inside it), or on the contents when there is none; `query` starts a search.
    pub fn open_at(&mut self, reg: &Registry, topic: Option<&str>, anchor: Option<&str>, query: Option<&str>) {
        let topic = topic.filter(|t| reg.get_help(t).is_some()).map(str::to_string);
        self.nav = Nav { anchor: topic.as_ref().and(anchor).map(str::to_string), topic };
        self.history.clear();
        self.query = query.unwrap_or("").to_string();
        self.anchor = self.nav.anchor.clone().map(|a| (a, 6));
        self.blocks = None;
        self.media = None;
        self.focus_search = true;
        self.open = true;
    }

    /// The topic on show, for the tests.
    #[cfg(test)]
    pub fn nav_topic(&self) -> Option<&str> {
        self.nav.topic.as_deref()
    }

    pub fn close(&mut self) {
        self.open = false;
        // The clip stops with the window.
        self.media = None;
    }

    /// Goes to a topic from where the person is, keeping the way back.
    pub fn go(&mut self, reg: &Registry, id: &str, anchor: Option<&str>) {
        if reg.get_help(id).is_none() {
            return;
        }
        if self.nav.topic.is_some() {
            self.history.push(self.nav.clone());
            let n = self.history.len();
            if n > 30 {
                self.history.drain(..n - 30);
            }
        }
        self.nav = Nav { topic: Some(id.to_string()), anchor: anchor.map(str::to_string) };
        self.anchor = anchor.map(|a| (a.to_string(), 6));
        self.query.clear();
        self.blocks = None;
        self.media = None;
    }

    fn back(&mut self) {
        let prev = self.history.pop();
        self.nav = prev.unwrap_or_default();
        self.anchor = self.nav.anchor.clone().map(|a| (a, 6));
        self.blocks = None;
        self.media = None;
    }

    fn hits(&mut self, reg: &Registry) -> &[Hit] {
        let q = self.query.clone();
        if q.trim().is_empty() {
            return &[];
        }
        if self.hits_for.as_deref() != Some(q.as_str()) {
            let index = self.index.get_or_insert_with(|| Index::build(reg, &reg.all_help()));
            self.hits = index.search(&q, 14);
            self.hits_for = Some(q);
        }
        &self.hits
    }

    /// Puts the help over everything else that is open (the windows that raise themselves each frame are drawn after it). Call it once the
    /// frame's windows are all drawn.
    pub fn raise(&self, ctx: &Context) {
        if self.open {
            ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::unique(("files-backdrop", "help"))));
            ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::unique("help-window")));
        }
    }

    // ------------------------------------------------------------ the window

    pub fn show(&mut self, ctx: &Context, m: &mut Model) -> Outcome {
        let mut out = Outcome::default();
        if !self.open {
            return out;
        }
        ensure_bodies(m.registry);
        let screen = ctx.content_rect();
        let (look, pal) = (m.look, m.pal.clone());
        let metrics = look.metrics();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            out.close = true;
        }

        // `.ui-modal-lg`: 900 by 640 of room, and a one pixel border outside that.
        let width = (screen.width() - 48.0).min(900.0) + 2.0;
        let height = (screen.height() - 48.0).min(640.0) + 2.0;
        let rect = Rect::from_center_size(screen.center(), vec2(width, height));
        let radius = metrics.radius + if look == Look::Cosy { 4.0 } else { 0.0 };
        let mut go: Option<(String, Option<String>)> = None;
        let mut back = false;
        let mut click: Option<Click> = None;

        // The dim wash behind: a press near the box does nothing, and one well clear of it follows "Pressing beside a dialog".
        if crate::app::files::ui::backdrop_around(ctx, pal.backdrop(), "help", Some(rect)) {
            out.close = true;
        }
        Area::new(Id::unique("help-window")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            ui.set_clip_rect(rect.expand(40.0));
            ui.allocate_exact_size(rect.size(), Sense::click());
            let p = ui.painter().clone();
            p.add(shadow_shape(rect, radius, &pal.shadow));
            p.rect_filled(rect, cr(radius), pal.panel);
            let mut cx = Cx { pal: &pal, look, icons: &mut *m.icons };

            // The title and the close button.
            let head = Rect::from_min_size(rect.min, vec2(width, 55.0));
            let t = layout(&p, "Help", font(look, 800, 17.0), pal.text);
            p.galley(pos2(head.left() + 20.0, head.center().y - t.size().y / 2.0), t, Color32::PLACEHOLDER);
            p.line_segment([pos2(head.left() + 1.0, head.bottom()), pos2(head.right() - 1.0, head.bottom())], Stroke::new(1.0, pal.line_soft));
            let close = Rect::from_center_size(pos2(head.right() - 14.0 - 15.0, head.center().y), vec2(30.0, 30.0));
            let cresp = ui.interact(close, Id::unique("help-close"), Sense::click()).hand();
            if cresp.hovered() {
                p.rect_filled(close, cr(metrics.radius_small), pal.hover_bg);
            }
            cx.icons.paint_at(ui, "close", close.center(), 16.0, pal.muted);
            if cresp.clicked() {
                out.close = true;
            }

            let mut top = head.bottom() + 1.0;
            // A question stepped aside to let this be read: say so, and offer the way back.
            if let Some(title) = &m.waiting_for {
                let bar = Rect::from_min_size(pos2(rect.left() + 1.0, top), vec2(width - 2.0, 41.0));
                let sunny = |a: u8, b: u8| ((a as f32) * 0.22 + (b as f32) * 0.78).round() as u8;
                p.rect_filled(bar, 0.0, Color32::from_rgb(sunny(pal.sunny.r(), pal.panel.r()), sunny(pal.sunny.g(), pal.panel.g()), sunny(pal.sunny.b(), pal.panel.b())));
                p.line_segment([pos2(bar.left(), bar.bottom()), pos2(bar.right(), bar.bottom())], Stroke::new(1.0, pal.line_soft));
                let b = Btn::new("Back to the question");
                let bs = btn_size(ui, &cx, &b);
                let br = Rect::from_min_size(pos2(bar.right() - 14.0 - bs.x, bar.center().y - bs.y / 2.0), bs);
                if button(ui, &mut cx, Id::unique("help-back-to-question"), br, &b, true) {
                    out.back_to_question = true;
                }
                let words = format!("Your question is waiting: {title}. Esc takes you back to it.");
                let g = crate::app::shell::widgets::layout_fit(&p, &words, font(look, 400, metrics.fs_small), pal.text, br.left() - bar.left() - 34.0, false);
                p.galley(pos2(bar.left() + 20.0, bar.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                top = bar.bottom() + 1.0;
            }

            let body = Rect::from_min_max(pos2(rect.left() + 1.0, top), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
            let side_w = 240.0f32.min(body.width() * 0.4);
            let side = Rect::from_min_max(body.min, pos2(body.left() + side_w, body.bottom()));
            let main = Rect::from_min_max(pos2(side.right(), body.top()), body.max);

            // The list on the left: the search box, then the contents.
            let rr = cr(radius - 1.0);
            p.rect_filled(side, egui::CornerRadius { nw: 0, ne: 0, sw: rr.sw, se: 0 }, pal.panel_2);
            p.line_segment([pos2(side.right() - 0.5, side.top()), pos2(side.right() - 0.5, side.bottom())], Stroke::new(1.0, pal.line_soft));
            let box_h = metrics.control_h + 2.0;
            let box_r = Rect::from_min_size(pos2(side.left() + 10.0, side.top() + 10.0), vec2(side_w - 20.0, box_h));
            self.search_box(ui, &mut cx, box_r);
            let list = Rect::from_min_max(pos2(side.left() + 10.0, box_r.bottom() + 4.0), pos2(side.right() - 1.0, side.bottom()));
            if let Some(c) = self.contents(ui, &mut cx, list, m.registry) {
                go = Some((c, None));
            }

            // The page on the right.
            let searching = !self.query.trim().is_empty();
            if searching {
                if let Some(c) = self.results(ui, &mut cx, main, m.registry, m.show_quill) {
                    go = Some(c);
                }
            } else if let Some(id) = self.nav.topic.clone() {
                if let Some(t) = m.registry.get_help(&id) {
                    let c = self.article(ui, &mut cx, main, m.registry, &t, m.mode, m.reduce_motion);
                    match c {
                        Some(ArticleOut::Back) => back = true,
                        Some(ArticleOut::Click(c)) => click = Some(c),
                        None => {}
                    }
                }
            } else if let Some(id) = self.home(ui, &mut cx, main, m.registry) {
                go = Some((id, None));
            }
            p.rect_stroke(rect, cr(radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        });

        if let Some((id, anchor)) = go {
            self.go(m.registry, &id, anchor.as_deref());
        }
        if back {
            self.back();
        }
        match click {
            Some(Click::Help(HelpLink { topic, anchor })) => self.go(m.registry, &topic, anchor.as_deref()),
            Some(Click::Url(u)) => ctx.open_url(egui::OpenUrl::new_tab(u)),
            Some(Click::Command(id)) => out.command = Some(id),
            None => {}
        }
        if let Some((a, n)) = self.anchor.take() {
            if n > 1 {
                self.anchor = Some((a, n - 1));
            }
            ctx.request_repaint();
        }
        if out.close || out.back_to_question {
            self.close();
        }
        out
    }

    // ------------------------------------------------------------ the pieces

    fn search_box(&mut self, ui: &mut Ui, cx: &mut Cx, r: Rect) {
        let (pal, look) = (cx.pal, cx.look);
        let m = look.metrics();
        let p = ui.painter().clone();
        p.rect_filled(r, cr(m.radius_small), pal.bg);
        let te = egui::TextEdit::singleline(&mut self.query).id(Id::unique("help-search")).frame(egui::Frame::NONE).margin(0.0).font(font(look, 400, m.fs)).text_color(pal.text).hint_text(egui::RichText::new("Search help").color(pal.faint)).desired_width(r.width() - 40.0).align(Align2::LEFT_CENTER);
        let resp = ui.put(Rect::from_min_max(pos2(r.left() + 33.0, r.top() + 0.5), pos2(r.right() - 9.0, r.top() + 26.5)), te);
        if self.focus_search {
            resp.request_focus();
            if resp.has_focus() {
                self.focus_search = false;
            }
        }
        p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        if resp.has_focus() {
            p.rect_stroke(r, cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
        }
        cx.icons.paint_at(ui, "search", pos2(r.left() + 17.5, r.center().y), 15.0, pal.faint);
    }

    /// The topics by section. Returns the one pressed.
    fn contents(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect, reg: &Registry) -> Option<String> {
        let (pal, look) = (cx.pal, cx.look);
        let m = look.metrics();
        let mut pressed = None;
        let groups: Vec<Section> = search::sections(&reg.all_help());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        themed_scroll(&mut child, pal, "help-contents", |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(8.0);
            let w = ui.available_width() - 8.0 - 8.0;
            for g in &groups {
                ui.add_space(14.0);
                let h = layout_spaced(ui.painter(), &g.name.to_uppercase(), font(look, 800, 11.0), pal.faint, 0.88);
                let (hr, _) = ui.allocate_exact_size(vec2(w, h.size().y + 4.0), Sense::hover());
                ui.painter().galley(pos2(hr.left() + 8.0 + 8.0, hr.top()), h, Color32::PLACEHOLDER);
                for t in &g.topics {
                    let chosen = self.nav.topic.as_deref() == Some(t.id.as_str());
                    let galley = layout_wrapped(ui, &t.title, font(look, 600, m.fs), if chosen { pal.chosen_fg } else { pal.text }, w - 20.0);
                    let (row, resp) = ui.allocate_exact_size(vec2(w + 8.0, galley.size().y + 10.0), Sense::click());
                    let inner = Rect::from_min_size(pos2(row.left() + 8.0, row.top()), vec2(w, row.height()));
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let hot = resp.hovered();
                    if chosen {
                        ui.painter().rect_filled(inner, cr(m.radius_small), pal.chosen_bg);
                    } else if hot {
                        ui.painter().rect_filled(inner, cr(m.radius_small), pal.hover_bg);
                    }
                    ui.painter().galley(pos2(inner.left() + 10.0, inner.top() + 5.0), galley, Color32::PLACEHOLDER);
                    if hot {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        pressed = Some(t.id.clone());
                    }
                }
            }
            ui.add_space(16.0);
        });
        pressed
    }

    /// The matches for what was typed. Returns the one pressed.
    fn results(&mut self, ui: &mut Ui, cx: &mut Cx, main: Rect, reg: &Registry, show_quill: bool) -> Option<(String, Option<String>)> {
        let (pal, look) = (cx.pal, cx.look);
        let m = look.metrics();
        let hits: Vec<Hit> = self.hits(reg).to_vec();
        let mut pressed = None;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(main).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(main.intersect(ui.clip_rect()));
        let quill = self.quill.get_or_insert_with(Quill::new);
        quill.ensure(ui.ctx());
        let quill: &Quill = quill;
        themed_scroll(&mut child, pal, "help-results", |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(8.0 + 4.0);
            let w = ui.available_width() - 8.0 - 8.0 - 8.0;
            if hits.is_empty() {
                let qx = Qx { on: show_quill, here: show_quill, q: quill };
                crate::app::files::quill::empty(ui, cx, &qx, w, "empty.help", "No help topics match that.", &crate::app::mascot::scripts::held_then_idle("think", 2400.0));
            }
            for (i, h) in hits.iter().enumerate() {
                let title = match &h.heading {
                    Some(hd) => format!("{} > {}", h.topic.title, hd),
                    None => h.topic.title.clone(),
                };
                let tg = layout_wrapped(ui, &title, font(look, 700, m.fs), pal.text, w - 20.0);
                let sg = layout_wrapped(ui, &h.snippet, font(look, 400, m.fs_small), pal.muted, w - 20.0);
                let height = tg.size().y + 2.0 + sg.size().y + 16.0;
                let (row, resp) = ui.allocate_exact_size(vec2(w + 8.0, height), Sense::click());
                let inner = Rect::from_min_size(pos2(row.left() + 8.0 + 4.0, row.top()), vec2(w - 8.0, height));
                if resp.hovered() {
                    ui.painter().rect_filled(inner, cr(m.radius_small), pal.hover_bg);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.painter().galley(pos2(inner.left() + 10.0, inner.top() + 8.0), tg.clone(), Color32::PLACEHOLDER);
                ui.painter().galley(pos2(inner.left() + 10.0, inner.top() + 8.0 + tg.size().y + 2.0), sg, Color32::PLACEHOLDER);
                if resp.clicked() {
                    pressed = Some((h.topic.id.clone(), h.anchor.clone()));
                }
                if i + 1 < hits.len() {
                    ui.add_space(4.0);
                }
            }
        });
        pressed
    }

    /// The first page, before a topic is picked. Returns the card pressed.
    fn home(&mut self, ui: &mut Ui, cx: &mut Cx, main: Rect, reg: &Registry) -> Option<String> {
        let (pal, look) = (cx.pal, cx.look);
        let m = look.metrics();
        let p = ui.painter().clone();
        let cards: Vec<Rc<HelpTopic>> = ["welcome", "command-palette", "keyboard-shortcuts", "workspaces"].iter().filter_map(|id| reg.get_help(id)).collect();
        let col_w = ((main.width() - 48.0).min(480.0) - 10.0) / 2.0;
        let w = col_w * 2.0 + 10.0;
        let layouts: Vec<_> = cards.iter().map(|t| (layout_wrapped(ui, &t.title, font(look, 700, m.fs), pal.text, col_w - 24.0), layout_wrapped(ui, &t.summary, font(look, 400, m.fs_small), pal.muted, col_w - 24.0))).collect();
        let heights: Vec<f32> = layouts.iter().map(|(a, b)| a.size().y + 3.0 + b.size().y + 20.0).collect();
        let rows: Vec<f32> = heights.chunks(2).map(|c| c.iter().cloned().fold(0.0, f32::max)).collect();
        let total = 28.0 + 8.0 + 30.0 + 6.0 + 20.0 + 16.0 + rows.iter().sum::<f32>() + 10.0 * (rows.len().saturating_sub(1)) as f32;
        let mut y = main.center().y - total / 2.0;
        let cx_ = main.center().x;
        cx.icons.paint_at(ui, "book", pos2(cx_, y + 14.0), 28.0, pal.sunny_deep);
        y += 28.0 + 6.0;
        let h2 = layout(&p, "How can we help?", font(look, 800, 22.0), pal.text);
        p.galley(pos2(cx_ - h2.size().x / 2.0, y), h2.clone(), Color32::PLACEHOLDER);
        y += h2.size().y + 4.0;
        let line = layout(&p, "Pick something from the list, or search. Pressing F1 over any button comes straight here.", font(look, 400, 14.0), pal.muted);
        let lw = main.width() - 48.0;
        let lg = layout_wrapped(ui, "Pick something from the list, or search. Pressing F1 over any button comes straight here.", font(look, 400, 14.0), pal.muted, lw.min(line.size().x + 1.0));
        p.galley(pos2(cx_ - lg.size().x / 2.0, y), lg.clone(), Color32::PLACEHOLDER);
        y += lg.size().y + 16.0;
        let mut pressed = None;
        let mut row_y = y;
        for (r, chunk) in cards.chunks(2).enumerate() {
            for (c, t) in chunk.iter().enumerate() {
                let i = r * 2 + c;
                let rc = Rect::from_min_size(pos2(cx_ - w / 2.0 + c as f32 * (col_w + 10.0), row_y), vec2(col_w, rows[r]));
                let resp = ui.interact(rc, Id::unique(("help-card", t.id.as_str())), Sense::click());
                let hot = resp.hovered();
                p.rect_filled(rc, cr(m.radius), pal.raised);
                p.rect_stroke(rc, cr(m.radius), Stroke::new(1.0, if hot { pal.sunny } else { pal.line }), StrokeKind::Inside);
                p.galley(pos2(rc.left() + 12.0, rc.top() + 10.0), layouts[i].0.clone(), Color32::PLACEHOLDER);
                p.galley(pos2(rc.left() + 12.0, rc.top() + 10.0 + layouts[i].0.size().y + 3.0), layouts[i].1.clone(), Color32::PLACEHOLDER);
                if hot {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    pressed = Some(t.id.clone());
                }
            }
            row_y += rows[r] + 10.0;
        }
        pressed
    }

    fn article(&mut self, ui: &mut Ui, cx: &mut Cx, main: Rect, reg: &Registry, t: &Rc<HelpTopic>, mode: Mode, reduce_motion: bool) -> Option<ArticleOut> {
        let (pal, look) = (cx.pal, cx.look);
        let m = look.metrics();
        if self.blocks.as_ref().map(|b| b.0.as_str()) != Some(t.id.as_str()) {
            self.blocks = Some((t.id.clone(), markdown::parse_blocks(&reg.help_body(t))));
        }
        let hm = if mode == Mode::Dark { HelpMode::Dark } else { HelpMode::Light };
        if let Some(media) = &t.media {
            if self.media.as_ref().map(|m| &m.key) != Some(&(t.id.clone(), hm)) {
                self.media = Some(Media::load(ui.ctx(), &t.id, media, hm, reduce_motion));
            }
        }
        let (_, blocks) = self.blocks.take().expect("parsed above");
        let anchor = self.anchor.as_ref().map(|a| a.0.clone());
        let mut result = None;
        let history = !self.history.is_empty();
        let compact = self.compact;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(main).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(main.intersect(ui.clip_rect()));
        let media = &mut self.media;
        themed_scroll(&mut child, pal, ("help-article", t.id.as_str()), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let pad = if compact { 8.0 } else { 22.0 };
            let inner_w = ui.available_width() - 2.0 * pad - 8.0;
            let x0 = ui.max_rect().left() + pad;
            ui.add_space(12.0);
            // The way back, and where this topic sits.
            let label = if history { "Back" } else { "Contents" };
            let b = Btn { small: true, ..Btn::new(label).icon("chevron-left").quiet() };
            let bs = btn_size(ui, cx, &b);
            let (row, _) = ui.allocate_exact_size(vec2(inner_w, 26.0), Sense::hover());
            let br = Rect::from_min_size(pos2(x0, row.center().y - 13.0), vec2(bs.x, 26.0));
            if button(ui, cx, Id::unique("help-back"), br, &b, true) {
                result = Some(ArticleOut::Back);
            }
            let sec = layout(ui.painter(), &t.section, font(look, 400, m.fs_small), pal.faint);
            ui.painter().galley(pos2(br.right() + 10.0, row.center().y - sec.size().y / 2.0), sec, Color32::PLACEHOLDER);
            ui.add_space(10.0);
            let h2 = layout_wrapped(ui, &t.title, font(look, 800, if compact { 18.0 } else { 22.0 }), pal.text, inner_w);
            let (r, _) = ui.allocate_exact_size(vec2(inner_w, h2.size().y), Sense::hover());
            ui.painter().galley(pos2(x0, r.top()), h2, Color32::PLACEHOLDER);
            ui.add_space(4.0);
            let sum = layout_job_wrapped(ui, &t.summary, font(look, 400, 14.0), pal.muted, inner_w, 14.0 * 1.5);
            let (r, _) = ui.allocate_exact_size(vec2(inner_w, sum.size().y), Sense::hover());
            ui.painter().galley(pos2(x0, r.top()), sum, Color32::PLACEHOLDER);
            ui.add_space(8.0);
            if let Some(media) = media.as_mut() {
                draw_media(ui, cx, media, x0, inner_w);
            }
            let rect = Rect::from_min_size(pos2(x0, ui.cursor().top()), vec2(inner_w, 0.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min, vec2(inner_w, 100000.0))).layout(egui::Layout::top_down(egui::Align::Min)));
            inner.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let page = Page { st: Style { pal, look }, anchor: anchor.as_deref(), id: Id::unique(("help-md", t.id.as_str())) };
            if let Some(c) = page.show(&mut inner, &blocks) {
                result = Some(ArticleOut::Click(c));
            }
            let used = inner.min_rect();
            ui.allocate_rect(Rect::from_min_max(pos2(ui.max_rect().left(), used.top()), pos2(ui.max_rect().right(), used.bottom() + 28.0)), Sense::hover());
        });
        self.blocks = Some((t.id.clone(), blocks));
        result
    }
}

enum ArticleOut {
    Back,
    Click(Click),
}

fn layout_wrapped(ui: &Ui, text: &str, f: egui::FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    layout_job_wrapped(ui, text, f, color, width, 0.0)
}

fn layout_job_wrapped(ui: &Ui, text: &str, f: egui::FontId, color: Color32, width: f32, line_h: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_format(text.to_string(), egui::TextFormat { font_id: f, color, line_height: (line_h > 0.0).then_some(line_h), ..Default::default() });
    job.wrap = egui::text::TextWrapping::wrap_at_width(width.max(1.0));
    ui.painter().layout_job(job)
}

/// The picture or clip, at its own size or the width there is, with a border; a clip has a play and pause button over its corner.
fn draw_media(ui: &mut Ui, cx: &mut Cx, media: &mut Media, x0: f32, avail: f32) {
    let (pal, look) = (cx.pal, cx.look);
    let m = look.metrics();
    let ctx = ui.ctx().clone();
    let (tex, size, mut note) = match &mut media.shown {
        Shown::Missing => return,
        Shown::Still { tex, size } => (tex.clone(), *size, None),
        Shown::Clip(c) => {
            c.update(&ctx);
            (c.live.clone().unwrap_or_else(|| c.poster.clone()), c.size, c.note())
        }
    };
    let scale = (avail / size.x).min(1.0);
    let draw = size * scale;
    let (row, _) = ui.allocate_exact_size(vec2(avail, draw.y), Sense::hover());
    let r = Rect::from_min_size(pos2(x0, row.top()), draw);
    ui.painter().rect_filled(r, cr(m.radius), pal.panel_2);
    ui.put(r, egui::Image::new(egui::load::SizedTexture::new(tex.id(), draw)).corner_radius(cr(m.radius)));
    ui.painter().rect_stroke(r, cr(m.radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    if let Shown::Clip(c) = &mut media.shown {
        let resp = ui.interact(r, Id::unique("help-clip"), Sense::click());
        let playing = c.is_playing();
        let b = Rect::from_min_size(pos2(r.right() - 8.0 - m.control_h, r.bottom() - 8.0 - m.control_h), vec2(m.control_h, m.control_h));
        let bresp = ui.interact(b, Id::unique("help-clip-btn"), Sense::click());
        ui.painter().add(shadow_shape(b, m.radius_small, &pal.shadow_small));
        ui.painter().rect_filled(b, cr(m.radius_small), if bresp.hovered() { pal.hover_bg } else { pal.panel });
        cx.icons.paint_at(ui, if playing { "pause" } else { "play" }, b.center(), 16.0, pal.muted);
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() || bresp.clicked() {
            c.toggle(&ctx);
        }
        note = c.note();
    }
    ui.add_space(12.0);
    if let Some(n) = note {
        let g = layout_wrapped(ui, &n, font(look, 400, m.fs_small), pal.muted, avail);
        let (row, _) = ui.allocate_exact_size(vec2(avail, g.size().y + 8.0), Sense::hover());
        ui.painter().galley(pos2(x0, row.top() - 4.0), g, Color32::PLACEHOLDER);
    }
}

