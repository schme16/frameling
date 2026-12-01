//! The "ask the first time" sheet (`ChoiceDialog.tsx`, `.ui-choice` in `ui.css`): a question with each answer as a card, a tick to
//! remember it, and OK. It is how the native choices system (`fl_doc::choices`) puts a question to the person; what it answers goes
//! back through the reply the choices store handed over.

use std::cell::RefCell;
use std::rc::Rc;

use egui::epaint::text::{LayoutJob, TextFormat};
use egui::{Area, Color32, Context, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use fl_doc::choices::{Answer, ChoiceDef, Reply};

use super::ui::{Dock, Env, Skin};
use super::view::cr;
use crate::app::prefs::widgets::{Btn, Cx, button};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{shadow_shape, with_alpha};

/// A question on its way to the screen: what is asked, and where the answer goes.
pub struct Pending {
    pub def: Rc<ChoiceDef>,
    pub reply: Reply,
}

/// What the choices store and the screen share: the question put, waiting to be shown.
pub type Queue = Rc<RefCell<Vec<Pending>>>;

/// The sheet on the screen.
pub struct Sheet {
    pub def: Rc<ChoiceDef>,
    pub value: String,
    pub remember: bool,
    pub reply: Option<Reply>,
}

const WIDTH: f32 = 420.0;

impl Dock {
    /// Takes the next question waiting, when none is up.
    fn next_question(&mut self) {
        if self.st.sheet.is_some() {
            return;
        }
        let next = {
            let mut q = self.shared.questions.borrow_mut();
            if q.is_empty() { None } else { Some(q.remove(0)) }
        };
        if let Some(p) = next {
            self.st.sheet = Some(Sheet { value: p.def.highlight.clone().unwrap_or_else(|| p.def.default.clone()), def: p.def, remember: true, reply: Some(p.reply) });
        }
    }

    pub fn draw_sheet(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        self.next_question();
        let Some(mut sheet) = self.st.sheet.take() else { return };
        let pal = &skin.pal;
        let m = &skin.m;
        let screen = ctx.content_rect();
        // The backdrop: the page colour, darker, over everything. It is a layer of its own below the sheet, and keeps presses from
        // reaching what is under it.
        let scrim = with_alpha(mix_black(pal.bg, 0.5), 0.82);
        Area::new(Id::new("dock-sheet-back")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(r, 0.0, scrim);
        });
        let def = sheet.def.clone();
        let inner_w = WIDTH - 40.0;
        let q = wrap(ctx, &def.question, font(skin.look, 400, m.fs), pal.text, inner_w, 1.5);
        // Each answer's card: the label, and what it does underneath.
        struct Card {
            value: String,
            label: std::sync::Arc<egui::Galley>,
            detail: Option<std::sync::Arc<egui::Galley>>,
            h: f32,
        }
        let cards: Vec<Card> = def
            .options
            .iter()
            .map(|o| {
                let label = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("dock-sheet-measure"))).layout_no_wrap(o.label.clone(), font(skin.look, 700, m.fs), pal.text);
                let detail = o.detail.as_ref().map(|d| wrap(ctx, d, font(skin.look, 400, m.fs_small), pal.muted, inner_w - 28.0 - 28.0, 1.45));
                let h = 24.0 + label.size().y + detail.as_ref().map_or(0.0, |d| 3.0 + d.size().y);
                Card { value: o.value.clone(), label, detail, h }
            })
            .collect();
        let show_remember = !def.options.iter().all(|o| o.once == Some(true));
        // The title may take two lines; the head grows with it.
        let title_g = wrap(ctx, &def.title, font(skin.look, 800, 17.0), pal.text, WIDTH - 20.0 - 14.0 - 28.0 - 12.0, 1.3);
        let head_h = (title_g.size().y + 24.0 + 1.0).max(49.0);
        // The first question a person meets carries the way to answer every one the usual way.
        let usual = env.shell.prefs_win.choices.usual_answer_ids();
        let show_usual = self.st.sheets_met == 0 && usual.len() > 1;
        let usual_label = format!("Answer all {} questions the usual way and stop asking", usual.len());
        let rem_g = wrap(ctx, "Remember my choice. You can change it any time in Preferences, Behaviour.", font(skin.look, 400, m.fs_small), pal.muted, inner_w - 24.0, 1.3);
        let rem_h = rem_g.size().y.max(20.0);
        let usual_note = wrap(ctx, "Every answer stays listed in Preferences, Behaviour, and the message after has an Undo.", font(skin.look, 400, m.fs_small), pal.muted, inner_w, 1.4);
        let usual_h = if show_usual { 12.0 + 1.0 + m.control_h + 6.0 + usual_note.size().y } else { 0.0 };
        let body_h = 16.0 + q.size().y + 14.0 + cards.iter().map(|c| c.h).sum::<f32>() + 8.0 * cards.len().saturating_sub(1) as f32 + if show_remember { 14.0 + rem_h } else { 0.0 } + usual_h + 16.0 + m.control_h + 16.0;
        let h = head_h + body_h;
        let at = pos2(screen.center().x - WIDTH / 2.0, (screen.center().y - h / 2.0).max(16.0));
        let mut answer: Option<Option<Answer>> = None;
        let mut answer_usual = false;
        let modal = Area::new(Id::new("dock-sheet")).order(Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(WIDTH, h), Sense::hover());
            let p = ui.painter().clone();
            let radius = if skin.look == crate::app::shell::theme::Look::Cosy { m.radius + 4.0 } else { m.radius };
            p.add(shadow_shape(r, radius, &pal.shadow));
            p.rect_filled(r, cr(radius), pal.panel);
            p.rect_stroke(r, cr(radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
            // The title, and the cross.
            p.galley(pos2(r.left() + 20.0, r.top() + head_h / 2.0 - title_g.size().y / 2.0), title_g.clone(), Color32::PLACEHOLDER);
            p.line_segment([pos2(r.left(), r.top() + head_h), pos2(r.right(), r.top() + head_h)], Stroke::new(1.0, pal.line_soft));
            let xr = Rect::from_center_size(pos2(r.right() - 14.0 - 14.0, r.top() + head_h / 2.0), vec2(28.0, 28.0));
            let xresp = ui.interact(xr, Id::new("dock-sheet-x"), Sense::click());
            if xresp.hovered() {
                p.rect_filled(xr, cr(m.radius_small), pal.hover_bg);
            }
            env.shell.icons_mut().paint_at(ui, "close", xr.center(), 14.0, if xresp.hovered() { pal.text } else { pal.muted });
            if xresp.clicked() {
                answer = Some(None);
            }
            let mut y = r.top() + head_h + 16.0;
            p.galley(pos2(r.left() + 20.0, y), q.clone(), Color32::PLACEHOLDER);
            y += q.size().y + 14.0;
            for c in &cards {
                let cr_ = Rect::from_min_size(pos2(r.left() + 20.0, y), vec2(inner_w, c.h));
                let on = sheet.value == c.value;
                let resp = ui.interact(cr_, Id::new(("dock-sheet-card", c.value.as_str())), Sense::click());
                let fill = if on { mix(pal.sunny, pal.panel_2, 0.12) } else { pal.panel_2 };
                let border = if on { pal.sunny } else if resp.hovered() { mix(pal.sunny, pal.line, 0.5) } else { pal.line };
                p.rect_filled(cr_, cr(m.radius), fill);
                p.rect_stroke(cr_, cr(m.radius), Stroke::new(1.0, border), StrokeKind::Inside);
                if on {
                    // The picked one has the keyboard: up and down pick another.
                    p.rect_stroke(cr_.expand(1.0), cr(m.radius + 1.0), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
                }
                let dot = pos2(cr_.left() + 14.0 + 8.0, cr_.top() + 12.0 + 2.0 + 8.0);
                p.circle_stroke(dot, 7.0, Stroke::new(2.0, if on { pal.sunny } else { pal.faint }));
                if on {
                    p.circle_filled(dot, 3.6, pal.sunny);
                }
                p.galley(pos2(cr_.left() + 14.0 + 16.0 + 12.0, cr_.top() + 12.0), c.label.clone(), Color32::PLACEHOLDER);
                if let Some(d) = &c.detail {
                    p.galley(pos2(cr_.left() + 14.0 + 16.0 + 12.0, cr_.top() + 12.0 + c.label.size().y + 3.0), d.clone(), Color32::PLACEHOLDER);
                }
                if resp.clicked() {
                    sheet.value = c.value.clone();
                }
                if resp.double_clicked() {
                    answer = Some(Some(Answer { value: c.value.clone(), remember: sheet.remember }));
                }
                y += c.h + 8.0;
            }
            y -= 8.0;
            if show_remember {
                y += 14.0;
                let box_r = Rect::from_min_size(pos2(r.left() + 20.0, y + 2.0), vec2(16.0, 16.0));
                let row = Rect::from_min_size(pos2(r.left() + 20.0, y), vec2(inner_w, rem_h));
                let resp = ui.interact(row, Id::new("dock-sheet-remember"), Sense::click());
                p.rect_filled(box_r, cr(4.0), if sheet.remember { pal.sunny } else { pal.panel_2 });
                p.rect_stroke(box_r, cr(4.0), Stroke::new(1.5, if sheet.remember { pal.sunny } else { pal.faint }), StrokeKind::Inside);
                if sheet.remember {
                    env.shell.icons_mut().paint_at(ui, "check", box_r.center(), 12.0, pal.chosen_fg);
                }
                p.galley(pos2(row.left() + 24.0, row.center().y - rem_g.size().y / 2.0), rem_g.clone(), Color32::PLACEHOLDER);
                if resp.clicked() {
                    sheet.remember = !sheet.remember;
                }
                y += rem_h;
            }
            if show_usual {
                y += 12.0;
                ui.painter().line_segment([pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y)], Stroke::new(1.0, pal.line_soft));
                y += 1.0;
                let w = layout_w(ui, &usual_label, font(skin.look, 600, m.fs)) + 30.0;
                let ur = Rect::from_min_size(pos2(r.left() + 20.0, y), vec2(w, m.control_h));
                let mut cx = Cx { pal, look: skin.look, icons: env.shell.icons_mut() };
                if button(ui, &mut cx, Id::new("dock-sheet-usual"), ur, &Btn::new(&usual_label), true) {
                    answer_usual = true;
                }
                y += m.control_h + 6.0;
                p.galley(pos2(r.left() + 20.0, y), usual_note.clone(), Color32::PLACEHOLDER);
                y += usual_note.size().y;
            }
            y += 16.0;
            // The foot: Learn more at the left, OK at the right.
            let ok_w = 64.0;
            let mut cx = Cx { pal, look: skin.look, icons: env.shell.icons_mut() };
            let ok = Rect::from_min_size(pos2(r.right() - 20.0 - ok_w, y), vec2(ok_w, m.control_h));
            let mut okb = Btn::new("OK");
            okb.primary = true;
            if button(ui, &mut cx, Id::new("dock-sheet-ok"), ok, &okb, true) {
                answer = Some(Some(Answer { value: sheet.value.clone(), remember: sheet.remember }));
            }
            if def.help.is_some() {
                let lm = Rect::from_min_size(pos2(r.left() + 20.0, y), vec2(112.0, m.control_h));
                if button(ui, &mut cx, Id::new("dock-sheet-learn"), lm, &Btn::new("Learn more").icon("help").quiet(), true) {
                    self.shared.notes.borrow_mut().push("The help pages are not in the native app yet.".into());
                }
            }
        });
        let _ = modal;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            answer = Some(None);
        }
        // The answers are a radio group: the arrows move through it.
        let at = def.options.iter().position(|o| o.value == sheet.value).unwrap_or(0) as i64;
        let (up, down) = ctx.input(|i| (i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowRight)));
        if up || down {
            let n = def.options.len() as i64;
            sheet.value = def.options[(at + if down { 1 } else { -1 }).rem_euclid(n) as usize].value.clone();
        }
        if answer_usual {
            // Every question gets its usual answer, this one included, and the message after has an Undo.
            let ids = env.shell.prefs_win.choices.set_usual_answers();
            let n = ids.len();
            self.st.sheets_met += 1;
            self.model.borrow_mut().flush();
            self.toast_with_undo(
                &format!("Answered {n} questions the usual way. Nothing will ask now."),
                "Undo",
                std::boxed::Box::new(move |dock: &mut Dock, shell: &mut crate::app::shell::Shell| {
                    shell.prefs_win.choices.forget_answers(&ids);
                    dock.shared.notes.borrow_mut().push(format!("Put back. Those {n} questions will ask again."));
                }),
            );
            answer = Some(Some(Answer { value: def.default.clone(), remember: false }));
        }
        if ctx.input(|i| i.key_pressed(Key::Enter)) && answer.is_none() {
            answer = Some(Some(Answer { value: sheet.value.clone(), remember: sheet.remember }));
        }
        match answer {
            Some(a) => {
                if let Some(reply) = sheet.reply.take() {
                    reply(a);
                }
                // The first sheet a person meets is the one with the button that answers the lot.
                if !answer_usual {
                    self.st.sheets_met += 1;
                    self.model.borrow_mut().flush();
                }
                ctx.request_repaint();
            }
            None => self.st.sheet = Some(sheet),
        }
    }
}

fn layout_w(ui: &egui::Ui, text: &str, f: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), f, Color32::WHITE).size().x
}

fn wrap(ctx: &Context, text: &str, f: egui::FontId, c: Color32, width: f32, line: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f.clone(), color: c, line_height: Some((f.size * line).round()), ..Default::default() });
    job.wrap.max_width = width;
    ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("dock-sheet-measure"))).layout_job(job)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn mix_black(a: Color32, t: f32) -> Color32 {
    mix(Color32::BLACK, a, t)
}
