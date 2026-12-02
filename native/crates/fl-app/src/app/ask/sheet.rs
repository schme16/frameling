//! The question sheet (`Ask` in `ChoiceDialog.tsx`, in the small dialog `Modal` makes): the question, each answer as a card with a
//! round mark, a tick box to remember it, on the first sheet ever the button that answers them all, and Learn more and OK.
//! Enter is OK, Escape and a press on the dim wash close it without an answer, and the arrow keys move the pick.

use egui::{Area, Color32, Context, CursorIcon, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use crate::app::shell::pointer::PointerExt;
use fl_doc::choices::{Answer, ChoiceDef, Choices};

use super::{Queue, Request, help_target, usual_label};
use crate::app::prefs::widgets::{Btn, Cx, button, cr};
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::{layout, shadow_shape};

/// `.ui-modal-sm`: 420 of room inside, and the border goes outside it.
pub const WIDTH: f32 = 420.0;
const SIDE: f32 = 20.0;
const HEAD_H: f32 = 55.0;

/// The remembered answer to what a press beside a dialog does (`ui.backdropClick`), shared with today's.
pub const BACKDROP_CHOICE: &str = "ui.backdropClick";

/// How far outside a dialog a press still counts as a near miss, in points (`NEAR_MISS`).
pub const NEAR_MISS: f32 = 24.0;

/// Whether a press on the dim wash closes the dialog: not when it just missed the box (the ring of dead space round it), and
/// otherwise only when the answer is "close". No answer yet counts as the default, which leaves it open.
pub fn backdrop_closes(press: Option<egui::Pos2>, dialog: Rect, mode: Option<&str>) -> bool {
    let Some(p) = press else { return false };
    !dialog.expand(NEAR_MISS).contains(p) && mode == Some("close")
}

/// What a press on the dim wash asks for (`pressedBackdrop`): nothing, closing the dialog, or first asking what a press there should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Nothing,
    Close,
    /// Nobody has said yet: ask once, remember the answer, and do what it says.
    Ask,
}

/// The rule for a press: a near miss of the box does nothing; further away follows the remembered answer, and asks when there is none.
pub fn backdrop_press_rule(press: Option<egui::Pos2>, dialog: Rect, remembered: Option<&str>) -> Press {
    let Some(p) = press else { return Press::Nothing };
    if dialog.expand(NEAR_MISS).contains(p) {
        return Press::Nothing;
    }
    match remembered {
        Some("close") => Press::Close,
        Some(_) => Press::Nothing,
        None => Press::Ask,
    }
}

/// Blends `a` over `b`: `color-mix(in srgb, a t%, b)`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Text wrapped to `width`, in a line height that is a multiple of the font's size (`line-height: 1.5`).
pub fn wrap(p: &egui::Painter, text: &str, f: egui::FontId, colour: Color32, width: f32, line_ratio: f32) -> std::sync::Arc<egui::Galley> {
    let size = f.size;
    let mut job = egui::text::LayoutJob::simple(text.to_string(), f, colour, width);
    job.wrap.max_width = width;
    for s in &mut job.sections {
        s.format.line_height = Some(size * line_ratio);
    }
    p.layout_job(job)
}

/// Where every part is, measured before anything is drawn so the sheet can be centred.
struct Plan {
    size: egui::Vec2,
    question: std::sync::Arc<egui::Galley>,
    question_at: f32,
    cards: Vec<Card>,
    remember: Option<(f32, std::sync::Arc<egui::Galley>)>,
    usual: Option<Usual>,
    foot_y: f32,
}

struct Card {
    y: f32,
    h: f32,
    label: std::sync::Arc<egui::Galley>,
    detail: Option<std::sync::Arc<egui::Galley>>,
}

struct Usual {
    y: f32,
    label: String,
    button_w: f32,
    words: std::sync::Arc<egui::Galley>,
}

fn plan(p: &egui::Painter, look: Look, pal: &Palette, def: &ChoiceDef, first_howmany: Option<usize>) -> Plan {
    let m = look.metrics();
    let inner = WIDTH - 2.0 * SIDE;
    let mut y = HEAD_H + 1.0 + 16.0;
    let question = wrap(p, &def.question, font(look, 400, m.fs), pal.text, inner, 1.5);
    let question_at = y;
    y += question.size().y + 14.0;
    let text_w = inner - 2.0 - 28.0 - 16.0 - 12.0;
    let mut cards = Vec::new();
    for (i, o) in def.options.iter().enumerate() {
        let label = layout(p, &o.label, font(look, 700, m.fs), pal.text);
        let detail = o.detail.as_ref().map(|d| wrap(p, d, font(look, 400, m.fs_small), pal.muted, text_w, 1.45));
        let h = 2.0 + 24.0 + label.size().y.max(19.0) + detail.as_ref().map(|d| 3.0 + d.size().y).unwrap_or(0.0);
        cards.push(Card { y, h, label, detail });
        y += h + if i + 1 < def.options.len() { 8.0 } else { 0.0 };
    }
    let mut remember = None;
    if !def.options.iter().all(|o| o.once == Some(true)) {
        y += 14.0;
        let g = wrap(p, "Remember my choice. You can change it any time in Preferences, Behaviour.", font(look, 400, m.fs_small), pal.muted, inner - 13.0 - 8.0 - 7.0, 1.4);
        let h = g.size().y.max(13.0);
        remember = Some((y, g));
        y += h;
    }
    let mut usual = None;
    if let Some(n) = first_howmany {
        y += 12.0 + 1.0 + 12.0;
        let label = usual_label(n);
        let bw = layout(p, &label, font(look, 600, m.fs), pal.text).size().x + 30.0;
        let words = wrap(p, "Every answer stays listed in Preferences, Behaviour, and the message after has an Undo.", font(look, 400, m.fs_small), pal.muted, inner, 1.4);
        usual = Some(Usual { y, label, button_w: bw, words: words.clone() });
        y += m.control_h + 6.0 + words.size().y;
    }
    y += 16.0;
    let foot_y = y;
    y += m.control_h + 16.0;
    Plan { size: vec2(WIDTH + 2.0, y + 1.0), question, question_at, cards, remember, usual, foot_y }
}

/// Draws the sheet that is up, if there is one.
pub fn show(ctx: &Context, q: &Queue, choices: &Choices, pal: &Palette, look: Look, icons: &mut Icons) {
    let Some((def, mut value, mut remember, first)) = q.front() else { return };
    let m = look.metrics();
    let screen = ctx.content_rect();
    let howmany = choices.usual_answer_ids().len();
    let painter = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("ask-measure")));
    let pl = plan(&painter, look, pal, &def, (first && howmany > 1).then_some(howmany));
    let rect = Rect::from_center_size(screen.center(), pl.size);
    let radius = m.radius + if look == Look::Cosy { 4.0 } else { 0.0 };
    let id = Id::unique(("ask-sheet", def.id.as_str()));
    let mut close = false;
    let mut ok = false;
    let mut usual = false;
    let mut learn = false;
    let mut picked: Option<(usize, bool)> = None;

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        close = true;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        ok = true;
    }
    let step = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown) || i.consume_key(Modifiers::NONE, Key::ArrowRight)) as i32 - (i.consume_key(Modifiers::NONE, Key::ArrowUp) || i.consume_key(Modifiers::NONE, Key::ArrowLeft)) as i32);
    if step != 0 && !def.options.is_empty() {
        let at = def.options.iter().position(|o| o.value == value).unwrap_or(0) as i32;
        let to = (at + step).clamp(0, def.options.len() as i32 - 1) as usize;
        picked = Some((to, false));
    }

    // The dim wash behind: a press near the box does nothing, and one well clear of it closes the sheet without an answer only if
    // "Pressing beside a dialog" is on Close (today's `pressedBackdrop`). It never asks from here: a question inside a question.
    let mode = choices.current_choice(BACKDROP_CHOICE);
    Area::new(id.with("wash")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click());
        crate::app::shell::frost::paint(ctx, ui.painter(), screen);
        ui.painter().rect_filled(screen, 0.0, pal.backdrop());
        if r.clicked() && backdrop_closes(r.interact_pointer_pos(), rect, mode.as_deref()) {
            close = true;
        }
    });

    // Where a quest card has to keep off, so the buttons stay clickable.
    crate::app::quests::targets::note(ctx, "question", rect);
    Area::new(id.with("box")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        ui.set_clip_rect(rect.expand(40.0));
        ui.allocate_exact_size(rect.size(), Sense::click());
        let p = ui.painter().clone();
        p.add(shadow_shape(rect, radius, &pal.shadow));
        p.rect_filled(rect, cr(radius), pal.panel);
        p.rect_stroke(rect, cr(radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let mut cx = Cx { pal, look, icons: &mut *icons };
        let at = |x: f32, y: f32| rect.min + vec2(x, y);

        // The title and the close button.
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
        let t = layout(&p, &def.title, font(look, 800, 17.0), pal.text);
        p.galley(pos2(head.left() + 21.0, head.center().y - t.size().y / 2.0), t, Color32::PLACEHOLDER);
        p.line_segment([pos2(head.left() + 1.0, head.bottom()), pos2(head.right() - 1.0, head.bottom())], Stroke::new(1.0, pal.line_soft));
        let x_r = Rect::from_center_size(pos2(head.right() - 14.0 - 15.0, head.center().y), vec2(30.0, 30.0));
        let x_resp = ui.interact(x_r, id.with("x"), Sense::click()).hand();
        if x_resp.hovered() {
            p.rect_filled(x_r, cr(m.radius_small), pal.hover_bg);
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        cx.icons.paint_at(ui, "close", x_r.center(), 16.0, pal.muted);
        if x_resp.clicked() {
            close = true;
        }

        // The question.
        p.galley(at(1.0 + SIDE, pl.question_at), pl.question.clone(), Color32::PLACEHOLDER);

        // Each answer.
        for (i, (c, o)) in pl.cards.iter().zip(&def.options).enumerate() {
            let r = Rect::from_min_size(at(1.0 + SIDE, c.y), vec2(WIDTH - 2.0 * SIDE, c.h));
            let resp = ui.interact(r, id.with(("opt", i)), Sense::click()).hand();
            let chosen = o.value == value;
            let (bg, border) = if chosen {
                (mix(pal.sunny, pal.panel_2, 0.12), pal.sunny)
            } else if resp.hovered() {
                (pal.panel_2, mix(pal.sunny, pal.line, 0.5))
            } else {
                (pal.panel_2, pal.line)
            };
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            p.rect_filled(r, cr(m.radius), bg);
            p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, border), StrokeKind::Inside);
            // The picked answer has the keyboard when the sheet opens, so it wears the focus ring (`initialFocus`).
            if chosen {
                p.rect_stroke(r.expand(3.0), cr(m.radius + 3.0), Stroke::new(2.0, pal.focus), StrokeKind::Inside);
            }
            // The round mark.
            let dot = pos2(r.left() + 1.0 + 14.0 + 8.0, r.top() + 1.0 + 12.0 + 2.0 + 8.0);
            p.circle_stroke(dot, 7.0, Stroke::new(2.0, if chosen { pal.sunny } else { pal.faint }));
            if chosen {
                p.circle_filled(dot, 3.8, pal.sunny);
            }
            let tx = r.left() + 1.0 + 14.0 + 16.0 + 12.0;
            let mut ty = r.top() + 1.0 + 12.0;
            // Strong text sits on a line a little taller than its letters.
            p.galley(pos2(tx, ty + (19.0 - c.label.size().y).max(0.0) / 2.0), c.label.clone(), Color32::PLACEHOLDER);
            ty += c.label.size().y.max(19.0) + 3.0;
            if let Some(d) = &c.detail {
                p.galley(pos2(tx, ty), d.clone(), Color32::PLACEHOLDER);
            }
            if resp.double_clicked() {
                picked = Some((i, true));
            } else if resp.clicked() {
                picked = Some((i, false));
            }
        }

        // Remember my choice.
        if let Some((y, g)) = &pl.remember {
            let r = Rect::from_min_size(at(1.0 + SIDE, *y), vec2(WIDTH - 2.0 * SIDE, g.size().y.max(13.0)));
            let resp = ui.interact(r, id.with("remember"), Sense::click()).hand();
            let bx = Rect::from_center_size(pos2(r.left() + 4.0 + 6.5, r.center().y), vec2(13.0, 13.0));
            // The browser's own tick box: a blue fill with a tick when on.
            let (fill, tick) = if pal.mode == crate::app::shell::theme::Mode::Dark { (Color32::from_rgb(153, 200, 255), Color32::from_rgb(59, 59, 59)) } else { (Color32::from_rgb(0, 117, 255), Color32::WHITE) };
            if remember {
                p.rect_filled(bx, cr(2.0), fill);
                cx.icons.paint_at(ui, "check", bx.center(), 11.0, tick);
            } else {
                p.rect_filled(bx, cr(2.0), pal.bg);
                p.rect_stroke(bx, cr(2.0), Stroke::new(1.0, pal.faint), StrokeKind::Inside);
            }
            p.galley(pos2(r.left() + 4.0 + 13.0 + 8.0 + 3.0, r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
            if resp.clicked() {
                remember = !remember;
            }
        }

        // The first sheet ever: the button that answers them all.
        if let Some(u) = &pl.usual {
            let lx = rect.left() + 1.0 + SIDE;
            let top = rect.top() + u.y - 12.0 - 1.0;
            p.line_segment([pos2(lx, top), pos2(lx + WIDTH - 2.0 * SIDE, top)], Stroke::new(1.0, pal.line_soft));
            let br = Rect::from_min_size(pos2(lx, rect.top() + u.y), vec2(u.button_w, m.control_h));
            if button(ui, &mut cx, id.with("usual"), br, &Btn::new(&u.label), true) {
                usual = true;
            }
            p.galley(pos2(lx, br.bottom() + 6.0), u.words.clone(), Color32::PLACEHOLDER);
        }

        // Learn more and OK.
        let fy = rect.top() + pl.foot_y;
        if def.help.is_some() {
            let lw = layout(&p, "Learn more", font(look, 600, m.fs), pal.muted).size().x + 14.0 * 2.0 + 20.0;
            let lr = Rect::from_min_size(pos2(rect.left() + 1.0 + SIDE, fy), vec2(lw, m.control_h));
            if button(ui, &mut cx, id.with("learn"), lr, &Btn::new("Learn more").icon("help").quiet(), true) {
                learn = true;
            }
        }
        let ow = layout(&p, "OK", font(look, 600, m.fs), pal.chosen_fg).size().x + 30.0;
        let or = Rect::from_min_size(pos2(rect.right() - 1.0 - SIDE - ow, fy), vec2(ow, m.control_h));
        if button(ui, &mut cx, id.with("ok"), or, &Btn { primary: true, ..Btn::new("OK") }, true) {
            ok = true;
        }
    });

    if let Some((i, now)) = picked {
        if let Some(o) = def.options.get(i) {
            value = o.value.clone();
            q.pick(&value);
            if now {
                ok = true;
            }
        }
    }
    q.set_remember(remember);
    if learn {
        if let Some(h) = &def.help {
            let (topic, anchor) = help_target(h);
            q.request(Request::Help { topic, anchor });
        }
    }
    if usual {
        q.answer_usual(choices);
        q.finish(Some(Answer { value: def.default.clone(), remember: false }));
    } else if ok {
        q.ok();
    } else if close {
        q.finish(None);
    }
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_beside_a_dialog_closes_it_only_when_that_is_the_answer_and_it_is_not_a_near_miss() {
        let d = Rect::from_min_size(pos2(100.0, 100.0), vec2(400.0, 300.0));
        let far = Some(pos2(20.0, 20.0));
        let near = Some(pos2(100.0 - 10.0, 250.0));
        assert!(backdrop_closes(far, d, Some("close")));
        assert!(!backdrop_closes(far, d, Some("stay")));
        assert!(!backdrop_closes(far, d, None), "no answer is the default, which stays");
        assert!(!backdrop_closes(near, d, Some("close")), "a near miss does nothing");
        assert!(!backdrop_closes(None, d, Some("close")));
    }

    #[test]
    fn a_press_far_from_the_box_asks_once_when_nobody_has_said() {
        let d = Rect::from_min_size(pos2(100.0, 100.0), vec2(400.0, 300.0));
        let far = Some(pos2(20.0, 20.0));
        let near = Some(pos2(100.0 - 24.0, 250.0));
        assert_eq!(backdrop_press_rule(far, d, None), Press::Ask);
        assert_eq!(backdrop_press_rule(far, d, Some("close")), Press::Close);
        assert_eq!(backdrop_press_rule(far, d, Some("stay")), Press::Nothing);
        assert_eq!(backdrop_press_rule(near, d, None), Press::Nothing, "within 24 px of the box nothing happens, and nothing is asked");
        assert_eq!(backdrop_press_rule(near, d, Some("close")), Press::Nothing);
        assert_eq!(backdrop_press_rule(None, d, None), Press::Nothing);
    }
}
