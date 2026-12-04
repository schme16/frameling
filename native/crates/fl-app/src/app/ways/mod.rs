//! How a pixel sprite is built (`src/pixel/wayCommands.ts`, `wayOps.ts`, `ChangeWay.tsx`): the window that changes the way, and the commands
//! that make it move, turn timeline frames into boards and boards back into frames. What each change does to the document, with today's
//! undo step and words, is `fl_doc::boards::way`, held to today's TypeScript (`goldens/pixelrest2/ways.json.gz`).
//!
//! Left for later: Quill's lines on the first move (a plain toast instead).

use crate::app::ask::{Kind, Queue, ToastOpts};
use crate::app::boards::{Ask, Boards};
use crate::app::files::quill::{self, Qx};
use crate::app::files::ui::BlendOver;
use crate::app::files::{ui, way_art};
use crate::app::mascot::{scripts, stage};
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{pos2, vec2, Color32, Context, Galley, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind};
use std::sync::Arc;
use fl_doc::boards::way::{board_count, is_pixel_doc, way_of, Change, Way, WayChoice};
use fl_doc::jv::{f, list, s};
use fl_doc::store::UiPatch;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const MAX_WIDTH: f32 = 900.0;

struct Form {
    choices: Vec<WayChoice>,
    now: Way,
    pick: Way,
}

/// The window, and what the commands ask of it.
pub struct Ways {
    boards: Rc<Boards>,
    asks: Queue,
    open: RefCell<Option<Form>>,
    want: Cell<bool>,
}

impl Ways {
    pub fn new(boards: Rc<Boards>, asks: Queue) -> Rc<Ways> {
        Rc::new(Ways { boards, asks, open: RefCell::new(None), want: Cell::new(false) })
    }

    /// Moves the open sprite to another way, as one undo step, and says what happened (or why not) in a toast.
    pub fn change(&self, to: Way, say: bool) -> Change {
        let r = {
            let st = self.boards.store.borrow();
            if !is_pixel_doc(st.doc()) {
                Change::Problem("This is not a pixel sprite.".into())
            } else {
                drop(st);
                self.boards.with(|o| o.change_way(to))
            }
        };
        match &r {
            Change::Problem(p) => {
                if say {
                    self.asks.toast(p, ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
                }
            }
            Change::Ok(note) => {
                {
                    let mut st = self.boards.store.borrow_mut();
                    let (length, layers) = (f(st.doc(), "length"), list(st.doc(), "layers").to_vec());
                    let mut patch = UiPatch::default();
                    if st.ui().frame > length - 1.0 {
                        patch.frame = Some(0.0);
                    }
                    let active = st.ui().active_layer_id.clone();
                    if !layers.iter().any(|l| s(l, "id") == active.as_deref()) {
                        if let Some(last) = layers.last() {
                            patch.active_layer_id = Some(s(last, "id").map(String::from));
                        }
                    }
                    st.set_ui(patch);
                }
                let many = board_count(self.boards.store.borrow().doc()) > 1;
                self.boards.ask(if many { Ask::FitAll } else { Ask::ZoomToOpen });
                if say {
                    self.asks.toast(note, ToastOpts { kind: Some(Kind::Success), ..Default::default() });
                }
            }
        }
        r
    }

    /// Draws the window while it is open.
    pub fn show(&self, ctx: &Context, shell: &mut Shell) {
        if self.want.replace(false) {
            let st = self.boards.store.borrow();
            let choices = fl_doc::boards::way::way_choices(st.doc());
            let now = way_of(st.doc());
            *self.open.borrow_mut() = Some(Form { choices, now, pick: now });
        }
        let Some(mut fm) = self.open.borrow_mut().take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "change-way");
        let mut done: Option<bool> = None;
        if ui::backdrop(ctx, &pal, "change-way") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            done = Some(false);
        }
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        // Quill speaks the first line, when he is on and nothing with a higher claim has him (`QuillSays surface="dialog"`).
        let (icons, quill, on) = shell.icons_and_quill(ctx);
        let here = on && {
            stage::want(ctx, "dialog", "change-way");
            stage::holds(ctx, "dialog", "change-way")
        };
        let qx = Qx { on, here, q: quill };
        let mut cx = Cx { pal: &pal, look, icons };
        let width = (ctx.content_rect().width() - 48.0).clamp(420.0, MAX_WIDTH);
        ui::window(ctx, &mut cx, "change-way", width, true, |ui, cx| body(ui, cx, &mut fm, &qx, width, enter, &mut done));
        match done {
            Some(true) => {
                if fm.pick != fm.now {
                    // The window stays when the change cannot be made, so the reason is still in front of you.
                    if matches!(self.change(fm.pick, true), Change::Problem(_)) {
                        *self.open.borrow_mut() = Some(fm);
                    }
                }
            }
            Some(false) => {}
            None => *self.open.borrow_mut() = Some(fm),
        }
    }
}

/// One card's words, laid out: the name, what the way is called in the trade (italic), and what changing to it would do.
struct CardText {
    name: Arc<Galley>,
    term: Arc<Galley>,
    detail: Arc<Galley>,
}

fn wrapped(p: &egui::Painter, text: &str, f: egui::FontId, color: Color32, w: f32, italic: bool) -> Arc<Galley> {
    let mut j = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f, color, italics: italic, line_height: None, ..Default::default() });
    j.wrap = TextWrapping::wrap_at_width(w);
    p.layout_job(j)
}

fn body(ui: &mut egui::Ui, cx: &mut Cx, fm: &mut Form, qx: &Qx, width: f32, enter: bool, done: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = width - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Change how this sprite is built", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 10.0);
        // Quill's bubble, or with him off the same advice as plain words.
        if qx.on {
            quill::says(ui, cx, qx, inner, &qx.q.line("pixel.way.change", &[]), &scripts::held_then_idle("think", 2400.0), 56.0, 400);
        } else {
            ui::words(ui, "Pick the one that suits what you are making. Nothing is lost, and Undo takes it back in one step.", 400, m.fs, pal.muted, look, inner);
        }
        ui::gap(ui, 12.0);
        // The four ways side by side, each with its little picture (`.px-way-cards`, four columns and 12px between).
        let gap = 12.0;
        let cw = ((inner - gap * 3.0) / 4.0).floor();
        let pad = 10.0;
        let p = ui.painter().clone();
        let texts: Vec<CardText> = fm
            .choices
            .iter()
            .map(|c| {
                let term = if c.current { format!("{}. This is how it is built now.", c.way.term()) } else { c.way.term().to_string() };
                CardText {
                    name: p.layout_no_wrap(c.way.name().to_string(), font(look, 800, 15.0), pal.text),
                    term: wrapped(&p, &term, font(look, 400, m.fs_small), pal.muted, cw - 2.0 * pad, true),
                    detail: wrapped(&p, &c.detail, font(look, 400, m.fs_small), pal.muted, cw - 2.0 * pad, false),
                }
            })
            .collect();
        let art_h = way_art::art_height(cw - 2.0 * pad);
        let heights: Vec<f32> = texts.iter().map(|t| pad + art_h + 6.0 + t.name.size().y + 6.0 + t.term.size().y + 6.0 + t.detail.size().y + pad + 2.0).collect();
        let tall = heights.iter().cloned().fold(0.0, f32::max);
        let (area, _) = ui.allocate_exact_size(vec2(inner, tall), Sense::hover());
        for (i, c) in fm.choices.clone().iter().enumerate() {
            let on = fm.pick == c.way;
            let off = c.off.is_some();
            let r = Rect::from_min_size(area.min + vec2(i as f32 * (cw + gap), 0.0), vec2(cw, tall));
            let resp = ui.interact(r, Id::unique(("change-way-card", i)), Sense::click());
            let hot = resp.hovered() && !off;
            let rr = if hot { r.translate(vec2(0.0, -2.0)) } else { r };
            let fade = if off { 0.55 } else { 1.0 };
            let radius = cr(m.radius);
            p.rect_filled(rr, radius, ui::dim(pal.raised, fade));
            if on {
                p.rect_stroke(rr.expand(2.0), cr(m.radius + 2.0), Stroke::new(2.0, ui::dim(pal.chosen_bg, 0.35)), StrokeKind::Inside);
            }
            let edge = if on { pal.chosen_bg } else if hot { ui::dim(pal.chosen_bg, 0.55).blend_over(pal.line) } else { pal.line };
            p.rect_stroke(rr, radius, Stroke::new(2.0, ui::dim(edge, fade)), StrokeKind::Inside);
            let art = Rect::from_min_size(rr.min + vec2(pad + 1.0, pad + 1.0), vec2(cw - 2.0 * pad - 2.0, art_h));
            let kind = match c.way {
                Way::Picture => crate::app::files::new_doc::Way::Picture,
                Way::Animation => crate::app::files::new_doc::Way::Animation,
                Way::Boards => crate::app::files::new_doc::Way::Boards,
                Way::Sheet => crate::app::files::new_doc::Way::Sheet,
            };
            crate::app::files::pixel_chooser::art(ui, cx, art, kind, fade);
            let t = &texts[i];
            let mut y = art.bottom() + 6.0;
            let ink = if off { pal.muted } else { pal.text };
            let name = p.layout_no_wrap(c.way.name().to_string(), font(look, 800, 15.0), ui::dim(ink, fade));
            p.galley(pos2(art.left(), y), name, Color32::PLACEHOLDER);
            y += t.name.size().y + 6.0;
            p.galley(pos2(art.left(), y), t.term.clone(), ui::dim(pal.muted, fade));
            y += t.term.size().y + 6.0;
            p.galley(pos2(art.left(), y), t.detail.clone(), ui::dim(pal.muted, fade));
            if hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && !off {
                fm.pick = c.way;
            }
            if resp.double_clicked() && !off && c.way != fm.now {
                fm.pick = c.way;
                *done = Some(true);
            }
        }
        ui::gap(ui, 12.0);
        // The reason a way can't be picked: the one clicked on, else every one that can't, quietly (`.px-way-off`).
        let chosen_off = fm.choices.iter().find(|c| c.way == fm.pick).and_then(|c| c.off.clone());
        let (why, loud) = match chosen_off {
            Some(w) => (w, true),
            None => (fm.choices.iter().filter(|c| c.off.is_some()).map(|c| format!("{}: {}", c.way.name(), c.off.clone().unwrap_or_default())).collect::<Vec<_>>().join(" "), false),
        };
        if !why.is_empty() {
            let g = wrapped(&p, &why, font(look, 400, m.fs_small), if loud { pal.text } else { pal.muted }, inner - 24.0, false);
            let (r, _) = ui.allocate_exact_size(vec2(inner, g.size().y + 16.0), Sense::hover());
            let bg = if loud { ui::dim(pal.danger, 0.14).blend_over(pal.panel) } else { pal.panel_2 };
            p.rect_filled(r, cr(m.radius_small), bg);
            p.galley(pos2(r.left() + 12.0, r.top() + 8.0), g, Color32::PLACEHOLDER);
        }
    });
    ui::line(ui, &pal, width);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 16 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, m.control_h, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let can = fm.pick != fm.now;
            if ui::io_btn(ui, cx, Id::unique("change-way-go"), "Change it", true, can) || (enter && can) {
                *done = Some(true);
            }
            if ui::io_btn(ui, cx, Id::unique("change-way-cancel"), "Cancel", false, false) {
                *done = Some(false);
            }
        });
    });
}

/// `pixel.changeWay`, `pixel.makeItMove`, `pixel.framesToBoards` and `pixel.boardsToFrames`.
pub fn register(table: &mut CommandTable, ways: &Rc<Ways>) {
    let pixel = |w: &Rc<Ways>| {
        let w = w.clone();
        move || w.boards.store.try_borrow().map(|s| is_pixel_doc(s.doc())).unwrap_or(false)
    };
    let w = ways.clone();
    table.register("pixel.changeWay", Handler::new(move || w.want.set(true)).enabled(pixel(ways)));
    let (w, en, en2) = (ways.clone(), pixel(ways), ways.clone());
    table.register(
        "pixel.makeItMove",
        Handler::new(move || {
            let r = w.change(Way::Animation, false);
            match r {
                Change::Ok(note) => w.asks.toast(&note, ToastOpts { kind: Some(Kind::Success), ..Default::default() }),
                Change::Problem(p) => w.asks.toast(&p, ToastOpts { kind: Some(Kind::Warn), ..Default::default() }),
            };
        })
        .enabled(move || en() && en2.boards.store.try_borrow().map(|s| way_of(s.doc()) == Way::Picture).unwrap_or(false)),
    );
    let (w, en, en2) = (ways.clone(), pixel(ways), ways.clone());
    table.register(
        "pixel.framesToBoards",
        Handler::new(move || {
            w.change(Way::Boards, true);
        })
        .enabled(move || en() && en2.boards.store.try_borrow().map(|s| board_count(s.doc()) <= 1 && f(s.doc(), "length") > 1.0).unwrap_or(false)),
    );
    let (w, en, en2) = (ways.clone(), pixel(ways), ways.clone());
    table.register(
        "pixel.boardsToFrames",
        Handler::new(move || {
            w.change(Way::Animation, true);
        })
        .enabled(move || en() && en2.boards.store.try_borrow().map(|s| board_count(s.doc()) > 1).unwrap_or(false)),
    );
}
