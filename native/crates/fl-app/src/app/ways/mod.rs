//! How a pixel sprite is built (`src/pixel/wayCommands.ts`, `wayOps.ts`, `ChangeWay.tsx`): the window that changes the way, and the commands
//! that make it move, turn timeline frames into boards and boards back into frames. What each change does to the document, with today's
//! undo step and words, is `fl_doc::boards::way`, held to today's TypeScript (`goldens/pixelrest2/ways.json.gz`).
//!
//! Left for later: Quill's lines on the first move (a plain toast instead) and the little drawings on each way's card.

use crate::app::ask::{Kind, Queue, ToastOpts};
use crate::app::boards::{Ask, Boards};
use crate::app::files::ui;
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind};
use fl_doc::boards::way::{board_count, is_pixel_doc, way_of, Change, Way, WayChoice};
use fl_doc::jv::{f, list, s};
use fl_doc::store::UiPatch;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const WIDTH: f32 = 640.0;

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
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "change-way", WIDTH, true, |ui, cx| body(ui, cx, &mut fm, enter, &mut done));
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

fn body(ui: &mut egui::Ui, cx: &mut Cx, fm: &mut Form, enter: bool, done: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = WIDTH - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Change how this sprite is built", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 4.0);
        ui::words(ui, "Pick the one that suits what you are making. Nothing is lost, and Undo takes it back in one step.", 400, m.fs, pal.muted, look, inner);
        ui::gap(ui, 10.0);
        for c in fm.choices.clone() {
            let on = fm.pick == c.way;
            let term = if c.current { format!("{}. This is how it is built now.", c.way.term()) } else { c.way.term().to_string() };
            let detail_h = ui::measure(ui, &c.detail, 400, m.fs_small, look, inner - 28.0).size().y;
            let h = 14.0 + 22.0 + 18.0 + detail_h + 12.0;
            let (r, resp) = ui.allocate_exact_size(vec2(inner, h), Sense::click());
            let p = ui.painter().clone();
            let off = c.off.is_some();
            p.rect_filled(r, cr(m.radius), if off { pal.raised.gamma_multiply(0.5) } else { pal.raised });
            let line = if on { pal.chosen_bg } else if resp.hovered() && !off { pal.line.gamma_multiply(1.6) } else { pal.line };
            if on {
                p.rect_stroke(r.expand(2.0), cr(m.radius + 2.0), Stroke::new(2.0, pal.chosen_bg.gamma_multiply(0.35)), StrokeKind::Inside);
            }
            p.rect_stroke(r, cr(m.radius), Stroke::new(2.0, line), StrokeKind::Inside);
            let ink = if off { pal.muted } else { pal.text };
            let name = p.layout_no_wrap(c.way.name().to_string(), font(look, 800, 15.0), ink);
            p.galley(pos2(r.left() + 14.0, r.top() + 12.0), name, Color32::PLACEHOLDER);
            let t = p.layout_no_wrap(term, font(look, 400, m.fs_small), pal.muted);
            p.galley(pos2(r.left() + 14.0, r.top() + 34.0), t, Color32::PLACEHOLDER);
            let d = p.layout(c.detail.clone(), font(look, 400, m.fs_small), ink, inner - 28.0);
            p.galley(pos2(r.left() + 14.0, r.top() + 54.0), d, Color32::PLACEHOLDER);
            if resp.hovered() && !off {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && !off {
                fm.pick = c.way;
            }
            if resp.double_clicked() && !off && c.way != fm.now {
                fm.pick = c.way;
                *done = Some(true);
            }
            ui::gap(ui, 8.0);
        }
        // The reason a way can't be picked: the one clicked on, else every one that can't, quietly.
        let why: Vec<String> = fm.choices.iter().filter(|c| c.off.is_some()).map(|c| format!("{}: {}", c.way.name(), c.off.clone().unwrap_or_default())).collect();
        if !why.is_empty() {
            ui::words(ui, &why.join(" "), 400, m.fs_small, pal.muted, look, inner);
        }
    });
    ui::line(ui, &pal, WIDTH);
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
    let _ = Rect::NOTHING;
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
