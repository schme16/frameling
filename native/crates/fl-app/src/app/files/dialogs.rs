//! The windows the file side asks with: the "Save changes?" question (`SaveQuestionDialog.tsx`), an ask-once question (`ChoiceDialog.tsx`),
//! Open recent (`RecentDialog.tsx`) and Recover unsaved work (`RecoverDialog.tsx`). Each is state and one function that draws it
//! and says what the person did.

use super::ctl::{After, KeptRow};
use super::pictures::{Pictures, decode_png};
use super::quill::{self, Qx};
use crate::app::mascot::scripts;
use super::recent::RecentFile;
use super::ui::{self, BlendOver, Kind};
use super::words::{Clock, SAVE_ANSWERS, SaveChoice, ago_words, full_date, kept_words, save_changes_question};
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::theme::font;
use egui::{Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use fl_doc::choices::{Answer, ChoiceDef, Reply};
use jiff::tz::TimeZone;

// ---------------------------------------------------------------- Save changes?

pub struct Unsaved {
    pub name: String,
    pub never_saved: bool,
    pub after: Option<After>,
}

impl Unsaved {
    pub fn new(name: String, never_saved: bool, after: After) -> Unsaved {
        Unsaved { name, never_saved, after: Some(after) }
    }
}

/// The question, with Save under the keyboard, Escape as Cancel, and a press beside it doing nothing (never Don't save).
pub fn unsaved(ctx: &Context, cx: &mut Cx, q: &Unsaved, qx: Qx) -> Option<SaveChoice> {
    let mut answer = None;
    ui::raise(ctx, "unsaved");
    let _ = ui::backdrop_press(ctx, cx.pal, "unsaved");
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        answer = Some(SaveChoice::Cancel);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        answer = Some(SaveChoice::Save);
    }
    let words = save_changes_question(&q.name, q.never_saved);
    let (pal, look) = (cx.pal.clone(), cx.look);
    ui::window(ctx, cx, "unsaved", 460.0, true, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 4 }).show(ui, |ui| {
            ui.set_width(416.0);
            // Quill asking, with his bubble (with him turned off there is none; with him elsewhere, just the words).
            if qx.on {
                quill::says(ui, cx, &qx, 416.0, &qx.q.line(if q.never_saved { "save.ask.never" } else { "save.ask" }, &[]), &scripts::held_then_idle("think", 2400.0), 96.0, 600);
                ui::gap(ui, 14.0);
            }
            ui::words(ui, &words.message, 800, 17.0, pal.text, look, 416.0);
            ui::gap(ui, 10.0);
            ui::words(ui, &words.detail, 400, 13.0, pal.muted, look, 416.0);
        });
        ui::gap(ui, 16.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 18 }).show(ui, |ui| {
            ui.set_width(416.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, label) in words.buttons.iter().enumerate() {
                    let clicked = if i == 0 { ui::btn_ring(ui, cx, Id::unique(("files-unsaved", i)), label, Kind::Primary) } else { ui::btn(ui, cx, Id::unique(("files-unsaved", i)), label, Kind::Plain, true) };
                    if clicked {
                        answer = Some(SAVE_ANSWERS[i]);
                    }
                }
            });
        });
    });
    answer
}

// ---------------------------------------------------------------- Quit with several unsaved drawings

/// One unsaved drawing on the quit sheet, and what to do with it.
pub struct QuitRow {
    pub id: u64,
    pub name: String,
    pub never_saved: bool,
    pub save: bool,
}

/// The sheet that asks about every unsaved drawing at once, where Quit would otherwise ask once for each.
pub struct QuitSheet {
    pub rows: Vec<QuitRow>,
}

pub enum QuitAnswer {
    Cancel,
    /// Each drawing (by tab number) and whether to save it.
    Go(Vec<(u64, bool)>),
}

/// The words on the main button of the quit sheet, from what is chosen: it says what will happen.
pub fn quit_go_label(save: usize, total: usize) -> &'static str {
    if save == total {
        "Save all and quit"
    } else if save == 0 {
        "Quit without saving"
    } else {
        "Quit"
    }
}

/// The question: every unsaved drawing with Save or Don't save, and the one button that carries it out. Escape is Cancel.
pub fn quit_sheet(ctx: &Context, cx: &mut Cx, q: &mut QuitSheet) -> Option<QuitAnswer> {
    let mut answer = None;
    ui::raise(ctx, "quit-sheet");
    let _ = ui::backdrop_press(ctx, cx.pal, "quit-sheet");
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        answer = Some(QuitAnswer::Cancel);
    }
    let go = |q: &QuitSheet| QuitAnswer::Go(q.rows.iter().map(|r| (r.id, r.save)).collect());
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        answer = Some(go(q));
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let n = q.rows.len();
    ui::window(ctx, cx, "quit-sheet", 480.0, true, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 4 }).show(ui, |ui| {
            ui.set_width(436.0);
            ui::words(ui, &format!("{n} drawings have changes that aren't saved"), 800, 17.0, pal.text, look, 436.0);
            ui::gap(ui, 8.0);
            ui::words(ui, "Pick what to do with each one. What you don't save waits a week in Recover unsaved work.", 400, 13.0, pal.muted, look, 436.0);
            ui::gap(ui, 12.0);
            for (i, r) in q.rows.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let label = if r.never_saved { format!("{} (never saved)", r.name) } else { r.name.clone() };
                    ui::words(ui, &label, 600, 14.0, pal.text, look, 250.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::btn(ui, cx, Id::unique(("quit-nosave", i)), "Don't save", if r.save { Kind::Plain } else { Kind::Primary }, true) {
                            r.save = false;
                        }
                        if ui::btn(ui, cx, Id::unique(("quit-save", i)), "Save", if r.save { Kind::Primary } else { Kind::Plain }, true) {
                            r.save = true;
                        }
                    });
                });
                ui::gap(ui, 6.0);
            }
        });
        ui::gap(ui, 10.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 18 }).show(ui, |ui| {
            ui.set_width(436.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let saving = q.rows.iter().filter(|r| r.save).count();
                if ui::btn_ring(ui, cx, Id::unique("quit-go"), quit_go_label(saving, n), Kind::Primary) {
                    answer = Some(go(q));
                }
                if ui::btn(ui, cx, Id::unique("quit-none"), "Don't save any", Kind::Plain, saving > 0) {
                    q.rows.iter_mut().for_each(|r| r.save = false);
                }
                if ui::btn(ui, cx, Id::unique("quit-cancel"), "Cancel", Kind::Plain, true) {
                    answer = Some(QuitAnswer::Cancel);
                }
            });
        });
    });
    answer
}

#[cfg(test)]
mod quit_tests {
    use super::*;

    #[test]
    fn the_main_button_says_what_will_happen() {
        assert_eq!(quit_go_label(3, 3), "Save all and quit");
        assert_eq!(quit_go_label(0, 3), "Quit without saving");
        assert_eq!(quit_go_label(1, 3), "Quit");
    }
}

// ---------------------------------------------------------------- Remove template

/// "Remove "name" from your templates?", asked in a window as today's `removeTemplate` does.
pub struct RemoveTemplate {
    pub name: String,
    pub path: std::path::PathBuf,
}

/// True: remove it. False: leave it. None: still asking.
pub fn remove_template(ctx: &Context, cx: &mut Cx, q: &RemoveTemplate) -> Option<bool> {
    let mut answer = None;
    ui::raise(ctx, "remove-template");
    let _ = ui::backdrop_press(ctx, cx.pal, "remove-template");
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        answer = Some(false);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        answer = Some(true);
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    ui::window(ctx, cx, "remove-template", 420.0, true, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 4 }).show(ui, |ui| {
            ui.set_width(376.0);
            ui::words(ui, "Remove template", 800, 17.0, pal.text, look, 376.0);
            ui::gap(ui, 10.0);
            ui::words(ui, &format!("Remove \"{}\" from your templates?", q.name), 600, 14.0, pal.text, look, 376.0);
            ui::gap(ui, 6.0);
            ui::words(ui, "Drawings you started from it stay as they are.", 400, 13.0, pal.muted, look, 376.0);
        });
        ui::gap(ui, 16.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 18 }).show(ui, |ui| {
            ui.set_width(376.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui::btn_ring(ui, cx, Id::unique("files-remove-yes"), "Remove", Kind::Primary) {
                    answer = Some(true);
                }
                if ui::btn(ui, cx, Id::unique("files-remove-no"), "Cancel", Kind::Plain, true) {
                    answer = Some(false);
                }
            });
        });
    });
    answer
}

// ---------------------------------------------------------------- an ask-once question

/// A question waiting for its answer.
pub struct ChoiceAsk {
    pub def: ChoiceDef,
    reply: Option<Reply>,
    value: String,
    remember: bool,
}

impl ChoiceAsk {
    pub fn new(def: ChoiceDef, reply: Reply) -> ChoiceAsk {
        let value = def.highlight.clone().unwrap_or_else(|| def.default.clone());
        let remember = def.remember_off != Some(true);
        ChoiceAsk { def, reply: Some(reply), value, remember }
    }

    /// Hands the answer back (None: the sheet was closed without picking).
    pub fn reply(mut self, a: Option<Answer>) {
        if let Some(r) = self.reply.take() {
            r(a);
        }
    }
}

/// What the sheet says to do: nothing yet, close it with no answer, or answer.
pub enum AskOut {
    Open,
    Closed,
    Answered(Answer),
}

/// `backdrop`: what "Pressing beside a dialog" is set to (`ui.backdropClick`): a press near the sheet does nothing, and one well clear of it
/// closes it only when this says "close" (today's `pressedBackdrop`).
pub fn ask_choice(ctx: &Context, cx: &mut Cx, a: &mut ChoiceAsk, qx: Qx, backdrop: Option<&str>) -> AskOut {
    let mut out = AskOut::Open;
    ui::raise(ctx, "choice");
    let press = ui::backdrop_press(ctx, cx.pal, "choice");
    let closes = crate::app::ask::sheet::backdrop_closes(press, ui::last_window_rect(ctx, "choice").unwrap_or(egui::Rect::NOTHING), backdrop);
    if closes || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = AskOut::Closed;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    ui::window(ctx, cx, "choice", 420.0, true, |ui, cx| {
        // The head: the title, and a close button.
        let head = egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 14, top: 12, bottom: 12 }).show(ui, |ui| {
            ui.set_width(386.0);
            ui.horizontal(|ui| {
                ui.set_height(30.0);
                ui::words(ui, &a.def.title, 800, 17.0, pal.text, look, 340.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    let resp = ui.interact(r, Id::unique("files-choice-x"), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, cr(m.radius_small), pal.hover_bg);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    cx.icons.paint_at(ui, "close", r.center(), 16.0, pal.muted);
                    if resp.clicked() {
                        out = AskOut::Closed;
                    }
                });
            });
        });
        ui::line(ui, &pal, head.response.rect.width());
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 16 }).show(ui, |ui| {
            ui.set_width(380.0);
            if a.def.quill == Some(true) && qx.here {
                // Quill beside the question (`.ui-choice-quill`).
                let side = qx.q.drawn(64.0);
                let g = ui::measure(ui, &a.def.question, 400, 13.0, look, 380.0 - side - 12.0);
                let (r, _) = ui.allocate_exact_size(vec2(380.0, side.max(g.size().y)), Sense::hover());
                qx.q.paint(ui.painter(), pos2(r.left(), r.center().y - side / 2.0), &scripts::held_then_idle("wave", 1400.0), 64.0);
                let g = ui.painter().layout(a.def.question.clone(), font(look, 400, 13.0), pal.text, 380.0 - side - 12.0);
                ui.painter().galley(pos2(r.left() + side + 12.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            } else {
                ui::words(ui, &a.def.question, 400, 13.0, pal.text, look, 380.0);
            }
            ui::gap(ui, 14.0);
            for (i, o) in a.def.options.iter().enumerate() {
                let on = a.value == o.value;
                let g_label = ui::measure(ui, &o.label, 700, 13.0, look, 330.0);
                let g_detail = o.detail.as_ref().map(|d| ui::measure(ui, d, 400, 12.0, look, 330.0));
                let h = 24.0 + g_label.size().y + g_detail.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
                let (r, _) = ui.allocate_exact_size(vec2(380.0, h), Sense::hover());
                let resp = ui.interact(r, Id::unique(("files-choice-opt", i)), Sense::click());
                let p = ui.painter();
                let fill = if on { ui::dim(pal.sunny, 0.12).blend_over(pal.panel_2) } else { pal.panel_2 };
                let edge = if on { pal.sunny } else if resp.hovered() { ui::dim(pal.sunny, 0.5).blend_over(pal.line) } else { pal.line };
                p.rect_filled(r, cr(m.radius), fill);
                p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, edge), StrokeKind::Inside);
                let dot = pos2(r.left() + 14.0 + 8.0, r.top() + 12.0 + 2.0 + 8.0);
                p.circle_stroke(dot, 7.0, Stroke::new(2.0, if on { pal.sunny } else { pal.faint }));
                if on {
                    p.circle_filled(dot, 3.5, pal.sunny);
                }
                let tx = r.left() + 14.0 + 16.0 + 12.0;
                p.galley(pos2(tx, r.top() + 12.0), ui.painter().layout(o.label.clone(), font(look, 700, 13.0), pal.text, 330.0), Color32::PLACEHOLDER);
                if let (Some(d), Some(g)) = (&o.detail, &g_detail) {
                    let _ = g;
                    p.galley(pos2(tx, r.top() + 12.0 + g_label.size().y + 3.0), p.layout(d.clone(), font(look, 400, 12.0), pal.muted, 330.0), Color32::PLACEHOLDER);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    a.value = o.value.clone();
                }
                if resp.double_clicked() {
                    out = AskOut::Answered(Answer { value: o.value.clone(), remember: a.remember });
                }
                ui::gap(ui, 8.0);
            }
            if !a.def.options.iter().all(|o| o.once == Some(true)) {
                ui::gap(ui, 6.0);
                ui::tick(ui, cx, Id::unique("files-choice-remember"), &mut a.remember, "Remember my choice. You can change it any time in Preferences, Behaviour.", 400, pal.muted, 12.0);
            }
            ui::gap(ui, 16.0);
            ui::right_aligned(ui, 380.0, m.control_h, |ui| {
                if ui::btn(ui, cx, Id::unique("files-choice-ok"), "OK", Kind::Primary, true) {
                    out = AskOut::Answered(Answer { value: a.value.clone(), remember: a.remember });
                }
            });
        });
    });
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        out = AskOut::Answered(Answer { value: a.value.clone(), remember: a.remember });
    }
    out
}

// ---------------------------------------------------------------- Open recent

pub struct RecentList {
    pub rows: Vec<RecentFile>,
    pics: Pictures,
    pub clock: Clock,
}

pub enum RecentOut {
    Open,
    Close,
    OpenFile(String),
    Remove(String),
    Clear,
}

impl RecentList {
    pub fn new(ctx: &Context, rows: Vec<RecentFile>) -> RecentList {
        let files = rows.iter().map(|r| if r.missing { std::path::PathBuf::new() } else { std::path::PathBuf::from(&r.path) }).collect();
        RecentList { pics: Pictures::start(ctx, files), rows, clock: Clock::from_env() }
    }
}

/// The folder a drawing lives in, in words (`describePlace`).
pub fn place(path: &str) -> String {
    let dir = super::names::dir_name(path);
    format!("in {}", if dir.is_empty() { path } else { &dir })
}

/// A little picture in a box the same size with or without one, so nothing jumps as pictures arrive.
pub(crate) fn picture_box(ui: &mut Ui, cx: &mut Cx, size: egui::Vec2, tex: Option<&TextureHandle>) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let m = cx.look.metrics();
    let p = ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), cx.pal.raised);
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, cx.pal.line_soft), StrokeKind::Inside);
    match tex {
        Some(t) => {
            let inner = r.shrink(1.0);
            let ts = t.size_vec2();
            let k = (inner.width() / ts.x).min(inner.height() / ts.y);
            let img = Rect::from_center_size(inner.center(), ts * k);
            checker(&p, img, cx.pal.text, cx.pal.raised);
            p.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => cx.icons.paint_at(ui, "open", r.center(), (size.x / 3.4).round(), cx.pal.muted),
    }
}

/// The soft checkerboard that shows through where a drawing is see-through.
fn checker(p: &egui::Painter, r: Rect, text: Color32, base: Color32) {
    let (a, b) = (ui::dim(text, 0.04).blend_over(base), ui::dim(text, 0.09).blend_over(base));
    p.rect_filled(r, 2.0, a);
    let cell = 10.0;
    let (nx, ny) = ((r.width() / cell).ceil() as i32, (r.height() / cell).ceil() as i32);
    for y in 0..ny {
        for x in 0..nx {
            if (x + y) % 2 == 0 {
                let c = Rect::from_min_size(pos2(r.left() + x as f32 * cell, r.top() + y as f32 * cell), vec2(cell, cell)).intersect(r);
                p.rect_filled(c, 0.0, b);
            }
        }
    }
}

pub fn recent(ctx: &Context, cx: &mut Cx, l: &mut RecentList, tz: &TimeZone, now: f64, qx: Qx) -> RecentOut {
    let mut out = RecentOut::Open;
    l.pics.poll(ctx);
    if ui_backdrop_io(ctx, cx, "recent") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = RecentOut::Close;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    ui::window(ctx, cx, "recent", 480.0, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(440.0);
            ui::words(ui, "Open recent", 800, 18.0, pal.text, look, 440.0);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 8, bottom: 12 }).show(ui, |ui| {
            ui.set_width(440.0);
            if l.rows.is_empty() {
                quill::empty(ui, cx, &qx, 440.0, "empty.recent", "Nothing here yet. Drawings you open or save show up here.", &scripts::one("draw"));
                return;
            }
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 220.0).clamp(120.0, 560.0)).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(430.0);
                let first_ok = l.rows.iter().position(|r| !r.missing);
                let rows = l.rows.clone();
                for (i, f) in rows.iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(vec2(430.0, 70.0), Sense::hover());
                    let main = Rect::from_min_size(r.min, vec2(430.0 - 30.0, 70.0));
                    let resp = ui.interact(main, Id::unique(("files-recent", i)), if f.missing { Sense::hover() } else { Sense::click() });
                    let hot = ui.rect_contains_pointer(r);
                    if resp.hovered() && !f.missing {
                        ui.painter().rect_filled(main, cr(m.radius_small), pal.hover_bg);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let _ = first_ok;
                    let faded = if f.missing { 0.7 } else { 1.0 };
                    let pic = Rect::from_min_size(pos2(main.left() + 10.0, main.center().y - 27.0), vec2(72.0, 54.0));
                    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(pic));
                    picture_box(&mut inner, cx, vec2(72.0, 54.0), l.pics.textures.get(i).and_then(|t| t.as_ref()));
                    let tx = pic.right() + 12.0;
                    // A long name or folder is cut short with dots, so it never runs out over the edge of the window.
                    let room = (main.right() - tx - 8.0).max(40.0);
                    let name = crate::app::shell::widgets::layout_fit(ui.painter(), &f.name, font(look, 700, m.fs), ui::dim(pal.text, faded), room, false);
                    let when = if f.missing { "Can't find this file. It was".to_string() } else { ago_words(f.opened_at, now, tz, l.clock) };
                    let sub = crate::app::shell::widgets::layout_fit(ui.painter(), &format!("{when} {}", place(&f.path)), font(look, 400, m.fs_small), ui::dim(pal.muted, faded), room, false);
                    let y0 = main.center().y - (name.size().y + 2.0 + sub.size().y) / 2.0;
                    ui.painter().galley(pos2(tx, y0), name.clone(), Color32::PLACEHOLDER);
                    ui.painter().galley(pos2(tx, y0 + name.size().y + 2.0), sub, Color32::PLACEHOLDER);
                    if resp.clicked() {
                        out = RecentOut::OpenFile(f.path.clone());
                    }
                    // The cross to take it off the list: shown on a hover, and always on a missing one.
                    let x = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(28.0, 28.0));
                    let xr = ui.interact(x, Id::unique(("files-recent-x", i)), Sense::click());
                    if hot || f.missing {
                        if xr.hovered() {
                            ui.painter().rect_filled(x, 14.0, pal.hover_bg);
                        }
                        cx.icons.paint_at(ui, "close", x.center(), 14.0, if xr.hovered() { pal.text } else { pal.muted });
                    }
                    if xr.clicked() {
                        out = RecentOut::Remove(f.path.clone());
                    }
                    ui::gap(ui, 4.0);
                }
            });
        });
        ui::line(ui, &pal, 480.0);
        let foot = egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(440.0);
            ui::right_aligned(ui, 440.0, m.control_h, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui::io_btn(ui, cx, Id::unique("files-recent-close"), "Close", true, false) {
                    out = RecentOut::Close;
                }
                if !l.rows.is_empty() && ui::io_btn(ui, cx, Id::unique("files-recent-clear"), "Clear list", false, false) {
                    out = RecentOut::Clear;
                }
            });
        });
        let _ = foot;
    });
    out
}

/// The lighter wash the file dialogs sit on (`.io-backdrop`): the page colour, 70%.
fn ui_backdrop_io(ctx: &Context, cx: &Cx, id: &str) -> bool {
    let screen = ctx.content_rect();
    let mut hit = false;
    egui::Area::new(Id::unique(("files-backdrop", id))).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, ui::dim(cx.pal.bg, 0.7));
        hit = r.clicked();
    });
    hit
}

// ---------------------------------------------------------------- Recover unsaved work

pub struct RecoverList {
    pub rows: Vec<KeptRow>,
    thumbs: Vec<Option<TextureHandle>>,
    made: bool,
    pub clock: Clock,
}

pub enum RecoverOut {
    Open,
    Close,
    OpenRow(usize),
    Delete(usize),
}

impl RecoverList {
    pub fn new(rows: Vec<KeptRow>) -> RecoverList {
        RecoverList { thumbs: vec![None; rows.len()], rows, made: false, clock: Clock::from_env() }
    }

    pub fn remove(&mut self, i: usize) {
        self.rows.remove(i);
        self.thumbs.remove(i);
    }
}

pub fn recover(ctx: &Context, cx: &mut Cx, l: &mut RecoverList, tz: &TimeZone, now: f64, qx: Qx) -> RecoverOut {
    let mut out = RecoverOut::Open;
    if !l.made {
        l.made = true;
        for (i, r) in l.rows.iter().enumerate() {
            l.thumbs[i] = r.k.thumb.as_deref().and_then(super::b64::data_url_bytes).and_then(|b| decode_png(&b)).map(|img| ctx.load_texture(format!("kept-{i}"), img, TextureOptions::LINEAR));
        }
    }
    if ui_backdrop_io(ctx, cx, "recover") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        out = RecoverOut::Close;
    }
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    ui::window(ctx, cx, "recover", 480.0, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 4 }).show(ui, |ui| {
            ui.set_width(440.0);
            ui::words(ui, "Recover unsaved work", 800, 18.0, pal.text, look, 440.0);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 14, top: 8, bottom: 12 }).show(ui, |ui| {
            ui.set_width(446.0);
            // The paragraph's own margin, 1em above and below.
            ui::gap(ui, m.fs);
            ui::words(ui, "Drawings you chose not to save are kept here for 7 days, in case you change your mind.", 400, m.fs, pal.muted, look, 440.0);
            ui::gap(ui, m.fs);
            if l.rows.is_empty() {
                quill::empty(ui, cx, &qx, 440.0, "empty.recover", "Nothing to recover. Work you leave unsaved shows up here for a week.", &scripts::one("idle"));
                return;
            }
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 260.0).clamp(120.0, 520.0)).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(440.0);
                for i in 0..l.rows.len() {
                    let k = l.rows[i].k.clone();
                    let (ow, dw) = (ui::io_btn_size(ui, cx, "Open"), ui::io_btn_size(ui, cx, "Delete"));
                    // The words take what the picture and the two buttons leave (`grid-template-columns: 64px 1fr auto auto`, gap 10).
                    let text_w = 440.0 - 64.0 - 10.0 - ow.x - dw.x - 20.0 - 6.0;
                    let paint = ui.painter().clone();
                    let name = paint.layout(if k.name.is_empty() { "Untitled".into() } else { k.name.clone() }, font(look, 700, m.fs), pal.text, text_w);
                    let changed = paint.layout(format!("Last changed {}", kept_words(k.saved_at, now, tz, l.clock)), font(look, 400, m.fs_small), pal.muted, text_w);
                    let until = paint.layout(format!("Kept until {}", full_date(k.kept_at + 7.0 * 24.0 * 3600.0 * 1000.0, tz, l.clock)), font(look, 400, m.fs_small), pal.muted, text_w);
                    let total = name.size().y + changed.size().y + until.size().y;
                    let (r, _) = ui.allocate_exact_size(vec2(440.0, total.max(64.0)), Sense::hover());
                    let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left(), r.center().y - 32.0), vec2(64.0, 64.0))));
                    picture_box(&mut cell, cx, vec2(64.0, 64.0), l.thumbs[i].as_ref());
                    let tx = r.left() + 64.0 + 10.0;
                    let mut y = r.center().y - total / 2.0;
                    for g in [name, changed, until] {
                        let h = g.size().y;
                        ui.painter().galley(pos2(tx, y), g, Color32::PLACEHOLDER);
                        y += h;
                    }
                    let dr = Rect::from_min_size(pos2(r.right() - 6.0 - dw.x, r.center().y - dw.y / 2.0), dw);
                    let or = Rect::from_min_size(pos2(dr.left() - 10.0 - ow.x, r.center().y - ow.y / 2.0), ow);
                    if ui::io_button(ui, cx, Id::unique(("files-recover-open", i)), or, "Open", true, i == 0) {
                        out = RecoverOut::OpenRow(i);
                    }
                    if ui::io_button(ui, cx, Id::unique(("files-recover-del", i)), dr, "Delete", false, false) {
                        out = RecoverOut::Delete(i);
                    }
                    ui::gap(ui, 8.0);
                }
            });
        });
        ui::line(ui, &pal, 480.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.set_width(440.0);
            ui::right_aligned(ui, 440.0, m.control_h, |ui| {
                if ui::io_btn(ui, cx, Id::unique("files-recover-close"), "Close", true, l.rows.is_empty()) {
                    out = RecoverOut::Close;
                }
            });
        });
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::choices::ChoiceOption;

    fn def(remember_off: bool) -> ChoiceDef {
        let mut d = ChoiceDef::new("x.y", "X", "Which?", vec![ChoiceOption::new("a", "A"), ChoiceOption::new("b", "B")], "a", "Drawing");
        d.remember_off = remember_off.then_some(true);
        d
    }

    #[test]
    fn remember_my_choice_starts_ticked_unless_the_question_says_to_start_unticked() {
        assert!(ChoiceAsk::new(def(false), Box::new(|_| {})).remember);
        assert!(!ChoiceAsk::new(def(true), Box::new(|_| {})).remember);
    }
}
