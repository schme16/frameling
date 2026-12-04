//! What quests look like (`QuestBar.tsx`, `Celebration.tsx`, `Medal.tsx`, `Spotlight.tsx`, `quests.css`): the ring round what a step points at, the
//! guide card with Quill (or the small bar it tucks down to), the Great work card, and the badge card with its confetti.

use super::catalogue::{catalogue, is_unlocked};
use super::place::{Boxf, CardMode, Insets, Place, PlaceIn, Size, Spot, place_card, pointer_near};
use super::runtime::{Cmd, QState};
use super::sentences::break_sentences;
use super::targets;
use super::types::{Badge, QuestDef, Show, StepDef, Target};
use crate::app::files::quill::{Qx, says, says_parts};
use crate::app::mascot::{lines, stage};
use crate::app::prefs::widgets::{Btn, Cx, btn_size, button, cr, with_alpha_pub};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::{Palette, font};
use crate::app::shell::widgets::layout;
use crate::app::shell::Shell;
use egui::{Area, Color32, Context, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// The card's widths, widest first, and the small bar it tucks down to.
const WIDE: f64 = 420.0;
const NARROW: f64 = 320.0;
const BAR: Size = Size { w: 270.0, h: 40.0 };

fn boxf(r: Rect) -> Boxf {
    Boxf { left: r.left().round() as f64, top: r.top().round() as f64, right: r.right().round() as f64, bottom: r.bottom().round() as f64 }
}

/// A theme colour token (`--grape`) as the colour it is in the palette.
pub fn token(pal: &Palette, t: &str) -> Color32 {
    match t {
        "--grape" => pal.grape,
        "--rose" => pal.rose,
        "--sunny" => pal.sunny,
        "--sky" => pal.sky,
        "--mint" => pal.mint,
        "--peach" => pal.peach,
        _ => pal.accent,
    }
}

/// A round badge in the quest's colour. Unearned ones are an empty outline, so you can see what is still to find.
pub fn medal(cx: &mut Cx, ui: &mut Ui, at: Pos2, size: f32, badge: &Badge, earned: bool) {
    let pal = cx.pal;
    let p = ui.painter().clone();
    let c = at + vec2(size / 2.0, size / 2.0);
    if earned {
        let col = token(pal, &badge.color);
        p.circle_filled(c, size / 2.0 + 3.0, with_alpha_pub(col, 0.3));
        p.circle_filled(c, size / 2.0, col);
        // The shade along the bottom edge.
        p.circle_stroke(c + vec2(0.0, 1.5), size / 2.0 - 1.5, Stroke::new(3.0, Color32::from_black_alpha(36)));
        p.circle_filled(c, size / 2.0 - 2.0, col);
        cx.icons.paint_at(ui, &badge.icon, c, size * 0.48, Color32::from_rgb(0x1d, 0x1b, 0x26));
    } else {
        p.circle_stroke(c, size / 2.0 - 1.0, Stroke::new(2.0, pal.line));
        cx.icons.paint_at(ui, "lock", c, size * 0.48, pal.faint);
    }
}

// ---------------------------------------------------------------- the ring

/// The ring round what the step points at: soft and pulsing, or quiet and inside the edge when it is as big as the canvas.
fn ring(ctx: &Context, pal: &Palette, r: Rect, canvas: Option<Rect>, calm: bool) {
    let p = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("quest-ring")));
    let big = canvas.is_some_and(|c| r.width() * r.height() > c.width() * c.height() * 0.6);
    let t = ctx.input(|i| i.time) as f32;
    let pulse = if calm { 0.0 } else { (t * std::f32::consts::TAU / 1.8).sin() * 0.5 + 0.5 };
    if big {
        let inner = r.shrink(2.0);
        p.rect_stroke(inner, cr(12.0), Stroke::new(3.0, with_alpha_pub(pal.sunny, 0.22)), StrokeKind::Inside);
        p.rect_stroke(inner, cr(12.0), Stroke::new(2.0, with_alpha_pub(pal.sunny, 0.7)), StrokeKind::Inside);
        return;
    }
    let r = r.expand(2.0);
    p.rect_stroke(r, cr(14.0), Stroke::new(14.0 + 8.0 * pulse, with_alpha_pub(pal.sunny, 0.06 + 0.04 * pulse)), StrokeKind::Outside);
    p.rect_stroke(r, cr(13.0), Stroke::new(3.0 + 3.0 * pulse, with_alpha_pub(pal.sunny, 0.3 - 0.14 * pulse)), StrokeKind::Outside);
    p.rect_stroke(r, cr(12.0), Stroke::new(2.0, pal.sunny), StrokeKind::Inside);
    if !calm {
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
    }
}

// ---------------------------------------------------------------- the card

/// For the harness that drives the card with a pointer (`FRAMELING_LOG_QUESTS=1`): says where each button is, when it moves.
fn log_button(key: &str, label: &str, r: Rect) {
    thread_local! {
        static LAST: std::cell::RefCell<std::collections::HashMap<String, String>> = std::cell::RefCell::new(Default::default());
    }
    if std::env::var_os("FRAMELING_LOG_QUESTS").is_none() {
        return;
    }
    let line = format!("QUESTBTN {key}:{label} {} {}", r.center().x.round(), r.center().y.round());
    LAST.with(|m| {
        if m.borrow().get(&format!("{key}:{label}")) != Some(&line) {
            println!("{line}");
            m.borrow_mut().insert(format!("{key}:{label}"), line);
        }
    });
}

/// Words that wrap at `width`.
fn wrap_text(p: &egui::Painter, text: &str, f: egui::FontId, color: Color32, width: f32, line_h: f32) -> std::sync::Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple(text.to_string(), f, color, width);
    for s in &mut j.sections {
        s.format.line_height = Some(line_h);
    }
    p.layout_job(j)
}

/// A round 24px button with an icon (`.qb-x`, `.qb-tuck`).
fn round_btn(ui: &mut Ui, cx: &mut Cx, id: Id, centre: Pos2, icon: &str, tip: &str) -> bool {
    let r = Rect::from_center_size(centre, vec2(24.0, 24.0));
    let resp = ui.interact(r, id, Sense::click()).hand();
    if resp.hovered() {
        ui.painter().circle_filled(centre, 12.0, cx.pal.hover_bg);
    }
    cx.icons.paint_at(ui, icon, centre, 14.0, if resp.hovered() { cx.pal.text } else { cx.pal.muted });
    let _ = tip;
    resp.clicked()
}

/// The progress dots: done ones sunny, this one a ring a little bigger.
fn dots(ui: &mut Ui, cx: &Cx, at: Pos2, n: usize, step: usize) -> f32 {
    let p = ui.painter().clone();
    for i in 0..n {
        let c = at + vec2(4.5 + i as f32 * 14.0, 0.0);
        if i < step {
            p.circle_filled(c, 4.5, cx.pal.sunny);
        } else if i == step {
            p.circle_stroke(c, 4.5 * 1.2 - 1.0, Stroke::new(2.0, cx.pal.sunny));
        } else {
            p.circle_filled(c, 4.5, cx.pal.line);
        }
    }
    n as f32 * 14.0 - 5.0
}

/// How wide a row of those buttons is, with the gaps between.
fn buttons_width(ui: &Ui, cx: &Cx, list: &[(&str, Option<&'static str>, bool, bool)]) -> f32 {
    list.iter()
        .map(|(label, icon, _, _)| {
            let mut b = Btn::new(label).small();
            b.icon = *icon;
            btn_size(ui, cx, &b).x
        })
        .sum::<f32>()
        + 6.0 * list.len().saturating_sub(1) as f32
}

/// Buttons laid out from the right edge: each is `(label, icon, quiet, primary)`; says which was pressed.
fn button_row(ui: &mut Ui, cx: &mut Cx, right: f32, cy: f32, key: &str, list: &[(&str, Option<&'static str>, bool, bool)]) -> Option<usize> {
    let mut x = right;
    let mut hit = None;
    for (i, (label, icon, quiet, primary)) in list.iter().enumerate().rev() {
        let mut b = Btn::new(label).small();
        b.quiet = *quiet;
        b.primary = *primary;
        b.icon = *icon;
        let sz = btn_size(ui, cx, &b);
        let r = Rect::from_min_size(pos2(x - sz.x, cy - 12.0), vec2(sz.x, 24.0));
        if button(ui, cx, Id::unique(("quest-btn", key, i)), r, &b, true) {
            hit = Some(i);
        }
        log_button(key, label, r);
        x -= sz.x + 6.0;
    }
    hit
}

struct Drawn {
    height: f32,
    cmds: Vec<Cmd>,
    /// Pressed on the header: the card is being dragged.
    drag: Option<egui::Vec2>,
    drag_end: bool,
    home: bool,
}

/// The card's insides at `width`.
/// The arrow keys on a header that has the keyboard move the card, Shift for bigger steps, and Home lets it find its own place again.
fn nudge_keys(ctx: &Context, resp: &egui::Response, cmds: &mut Vec<Cmd>) -> bool {
    if !resp.has_focus() {
        return false;
    }
    let mut home = false;
    ctx.input_mut(|i| {
        for (key, dx, dy) in [(egui::Key::ArrowLeft, -1, 0), (egui::Key::ArrowRight, 1, 0), (egui::Key::ArrowUp, 0, -1), (egui::Key::ArrowDown, 0, 1)] {
            if i.consume_key(egui::Modifiers::NONE, key) {
                cmds.push(Cmd::Nudge(dx, dy, false));
            }
            if i.consume_key(egui::Modifiers::SHIFT, key) {
                cmds.push(Cmd::Nudge(dx, dy, true));
            }
        }
        home = i.consume_key(egui::Modifiers::NONE, egui::Key::Home);
    });
    home
}

fn card_ui(ui: &mut Ui, cx: &mut Cx, st: &mut QState, quest: &'static QuestDef, step: &'static StepDef, index: usize, width: f32, _pointing: bool, qx_on: bool, here: bool) -> Drawn {
    let pal = cx.pal.clone();
    let m = cx.look.metrics();
    let mut cmds: Vec<Cmd> = Vec::new();
    let origin = ui.cursor().min;
    // Room round the words: 18 at the sides, 14 above and below, 10 between the parts.
    let pad_x = 18.0;
    let inner = width - pad_x * 2.0;
    let mut y = 14.0f32;
    let hint_on = st.progress().hint && step.hint.is_some();

    // The header: the quest's icon, its name, how far along, tuck away, put down.
    let head = Rect::from_min_size(origin + vec2(pad_x, y), vec2(inner, 24.0));
    let resp = ui.interact(head.shrink2(vec2(0.0, 0.0)), Id::unique("quest-card-head"), Sense::click_and_drag());
    let mut drag = None;
    let mut drag_end = false;
    if resp.dragged() {
        drag = Some(resp.drag_delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if resp.drag_stopped() {
        drag_end = true;
    }
    let home = resp.double_clicked() | nudge_keys(ui.ctx(), &resp, &mut cmds);
    // A header that has the keyboard shows a ring, so it is plain which one the arrows move.
    if resp.has_focus() {
        ui.painter().rect_stroke(head.expand(2.0), cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    let p = ui.painter().clone();
    p.circle_filled(head.left_center() + vec2(12.0, 0.0), 12.0, pal.chosen_bg);
    cx.icons.paint_at(ui, &quest.icon, head.left_center() + vec2(12.0, 0.0), 16.0, pal.chosen_fg);
    let count = format!("Step {} of {}", index + 1, quest.steps.len());
    let count_g = layout(&p, &count, font(cx.look, 400, m.fs_small), pal.muted);
    let right_end = head.right() - 24.0 * 2.0 - 8.0;
    p.galley(pos2(right_end - count_g.size().x, head.center().y - count_g.size().y / 2.0), count_g.clone(), Color32::PLACEHOLDER);
    let title_room = (right_end - count_g.size().x - 8.0) - (head.left() + 32.0);
    let title_g = crate::app::shell::widgets::layout_fit(&p, &quest.title, font(cx.look, 700, m.fs), pal.text, title_room.max(40.0), false);
    p.galley(pos2(head.left() + 32.0, head.center().y - title_g.size().y / 2.0), title_g, Color32::PLACEHOLDER);
    if round_btn(ui, cx, Id::unique("quest-tuck"), pos2(head.right() - 36.0, head.center().y), "chevron-down", "Tuck the card away for a moment") {
        cmds.push(if st.no_room { Cmd::Peek(false) } else { Cmd::Tuck(true) });
    }
    if round_btn(ui, cx, Id::unique("quest-x"), pos2(head.right() - 12.0, head.center().y), "close", "Put this quest down for now") {
        cmds.push(Cmd::Stop);
    }
    y += 24.0 + 10.0;

    let last = index + 1 == quest.steps.len();
    let praise = st.praise.as_ref().map(|p| (p.key, p.text.clone(), p.did.clone()));
    // Quill says the step (or the Great work card says what you just did), with his bubble.
    let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(origin + vec2(pad_x, y), vec2(inner, 600.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    let top = sub.cursor().min.y;
    let words_y;
    {
        let beats = st.script.as_ref().map(|(_, b)| b.clone()).unwrap_or_default();
        let qx = Qx { on: qx_on, here, q: &st.quill };
        if let Some((_, text, did)) = &praise {
            let did = did.clone().unwrap_or_else(|| format!("That's step {} of {} done.", index, quest.steps.len()));
            let great = if qx_on { text.clone() } else { "Great work!".to_string() };
            says_parts(&mut sub, cx, &qx, inner, &[(great, pal.ok, 700), (format!("\n{}", break_sentences(&did)), pal.text, 600)], &beats, 96.0);
        } else {
            says(&mut sub, cx, &qx, inner, &break_sentences(&step.say), &beats, 96.0, 600);
        }
        words_y = sub.min_rect().max.y - top;
    }
    y += words_y;

    if praise.is_none() {
        if let Some(why) = &step.why {
            y += 10.0;
            let g = wrap_text(&p, &break_sentences(why), font(cx.look, 400, m.fs_small), pal.muted, inner, m.fs_small * 1.45);
            p.galley(origin + vec2(pad_x, y), g.clone(), Color32::PLACEHOLDER);
            y += g.size().y;
        }
        if hint_on {
            y += 10.0;
            let hint = break_sentences(step.hint.as_deref().unwrap_or(""));
            let g = wrap_text(&p, &hint, font(cx.look, 400, m.fs_small), pal.text, inner - 16.0 - 20.0 - 8.0, m.fs_small * 1.45);
            let h = g.size().y + 20.0;
            let r = Rect::from_min_size(origin + vec2(pad_x, y), vec2(inner, h));
            let tint = Color32::from_rgb(((pal.sunny.r() as u16 * 14 + pal.panel_2.r() as u16 * 86) / 100) as u8, ((pal.sunny.g() as u16 * 14 + pal.panel_2.g() as u16 * 86) / 100) as u8, ((pal.sunny.b() as u16 * 14 + pal.panel_2.b() as u16 * 86) / 100) as u8);
            p.rect_filled(r, cr(m.radius_small), tint);
            cx.icons.paint_at(ui, "info", r.left_top() + vec2(12.0 + 7.0, 10.0 + 8.0), 14.0, pal.sunny_deep);
            p.galley(r.left_top() + vec2(12.0 + 14.0 + 8.0, 10.0), g, Color32::PLACEHOLDER);
            y += h;
        }
    }

    // The foot: how far along, and what to press. The buttons that go with this card, then whether they fit beside the dots.
    y += 14.0;
    let can_show = matches!(step.show, Show::Command(_)) || !super::effects::show(&quest.id, &step.id).is_empty();
    let mut list: Vec<(&str, Option<&'static str>, bool, bool)> = Vec::new();
    let mut keys: Vec<&str> = Vec::new();
    if praise.is_some() {
        list.push(("Next", None, false, true));
    } else {
        if index > 0 {
            list.push(("Back", None, true, false));
            keys.push("back");
        }
        if step.help.is_some() {
            list.push(("Tell me more", None, true, false));
            keys.push("help");
        }
        list.push((if last { "Not now" } else { "Skip" }, None, true, false));
        keys.push("skip");
        if can_show {
            list.push(("Show me", Some("show-me"), false, true));
            keys.push("show");
        }
    }
    // Four buttons and the dots will not sit on one line in the narrow card. The dots take a line of their own above them, and when the
    // buttons are too wide even alone the main one goes on the dots' line and the quiet ones below it.
    let dots_w = quest.steps.len() as f32 * 14.0 - 5.0;
    let all_w = buttons_width(ui, cx, &list);
    let right = origin.x + width - pad_x;
    let split = all_w > inner && list.len() > 1;
    let stacked = all_w + dots_w + 16.0 > inner;
    dots(ui, cx, pos2(origin.x + pad_x, origin.y + y + 12.0), quest.steps.len(), index);
    let key = if praise.is_some() { "great" } else { "step" };
    let mut hit: Option<usize> = None;
    if split {
        let last_i = list.len() - 1;
        if button_row(ui, cx, right, origin.y + y + 12.0, key, &list[last_i..]).is_some() {
            hit = Some(last_i);
        }
        y += 24.0 + 6.0;
        hit = button_row(ui, cx, right, origin.y + y + 12.0, key, &list[..last_i]).or(hit);
    } else {
        if stacked {
            y += 24.0 + 6.0;
        }
        hit = button_row(ui, cx, right, origin.y + y + 12.0, key, &list);
    }
    if praise.is_some() {
        if hit == Some(0) {
            cmds.push(Cmd::ClearPraise);
        }
        // Enter and Space carry on, as the focused Next button does in Electron.
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            cmds.push(Cmd::ClearPraise);
        }
    } else if let Some(i) = hit {
        match keys[i] {
            "back" => cmds.push(Cmd::Back),
            "help" => cmds.push(Cmd::Help(step.help.clone().unwrap_or_default())),
            "skip" => cmds.push(if step.has_done { Cmd::Skip } else { Cmd::Next }),
            _ => cmds.push(Cmd::ShowMe),
        }
    }
    y += 24.0 + 14.0;
    Drawn { height: y, cmds, drag, drag_end, home }
}

/// The small bar: the card put out of the way, or too big for the room there is. One press brings it back.
fn bar_ui(ui: &mut Ui, cx: &mut Cx, st: &QState, quest: &'static QuestDef, index: usize, rect: Rect) -> Vec<Cmd> {
    let pal = cx.pal.clone();
    let m = cx.look.metrics();
    let p = ui.painter().clone();
    let c = pos2(rect.left() + 8.0 + 12.0, rect.center().y);
    p.circle_filled(c, 12.0, pal.chosen_bg);
    cx.icons.paint_at(ui, &quest.icon, c, 16.0, pal.chosen_fg);
    let count = format!("{} of {}", index + 1, quest.steps.len());
    let g = layout(&p, &count, font(cx.look, 400, m.fs_small), pal.muted);
    let btn_c = pos2(rect.right() - 8.0 - 12.0, rect.center().y);
    p.galley(pos2(btn_c.x - 18.0 - g.size().x, rect.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    let room = (btn_c.x - 18.0 - g.size().x - 8.0) - (c.x + 20.0);
    let t = crate::app::shell::widgets::layout_fit(&p, &quest.title, font(cx.look, 700, m.fs), pal.text, room.max(30.0), false);
    p.galley(pos2(c.x + 20.0, rect.center().y - t.size().y / 2.0), t, Color32::PLACEHOLDER);
    let mut cmds = Vec::new();
    let head = ui.interact(rect, Id::unique("quest-bar-head"), Sense::click_and_drag());
    if nudge_keys(ui.ctx(), &head, &mut cmds) {
        cmds.push(Cmd::CardHome);
    }
    if head.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    if round_btn(ui, cx, Id::unique("quest-untuck"), btn_c, "chevron-up", "Open the quest card") {
        cmds.push(if st.card.tucked && !st.no_room { Cmd::Tuck(false) } else { Cmd::Peek(true) });
        if st.card.tucked && st.no_room {
            cmds.push(Cmd::Tuck(false));
            cmds.push(Cmd::Peek(true));
        }
    }
    cmds
}

/// Draws whatever the quests show: the ring, the card, the badge card. Called once a frame, last, so it sits over everything.
pub fn show(ctx: &Context, shell: &mut Shell, st: &mut QState, canvas: Option<Rect>) {
    let pal = shell.palette().clone();
    let look = shell.look();
    let m = look.metrics();
    let screen = ctx.content_rect();

    if st.playing().is_none() {
        st.revealed = None;
    }
    if let Some((quest, step, index)) = st.playing() {
        // Every panel the step's words send you to is put where it can be seen as the step begins, so none has to be hunted for.
        let key = (quest.id.clone(), step.id.clone());
        if st.revealed.as_ref() != Some(&key) {
            st.revealed = Some(key);
            let named = super::effects::panels_in(&[step.say.as_str(), step.why.as_deref().unwrap_or(""), step.hint.as_deref().unwrap_or("")]);
            if !named.is_empty() {
                st.hooks.dock.borrow_mut().reveal(&named);
            }
            // A tool the step points at is kept in view on the left rail, however short the window.
            match &step.target {
                Target::Sel(s) => targets::want_tool_in_view(ctx, s),
                _ => targets::want_tool_in_view(ctx, &[]),
            }
        }
        let sels: &[String] = match &step.target {
            Target::Sel(s) => s,
            _ => &[],
        };
        let target = match &step.target {
            Target::Rule => targets::resolve_keys(ctx, &targets::rule_keys(&quest.id, &step.id)),
            _ => targets::resolve(ctx, sels),
        };
        // What the step points at, and the canvas: the card keeps off both.
        if let Some(t) = target {
            ring(ctx, &pal, t, canvas, st.reduce_motion);
        }
        let pointing = target.is_some();
        st.script_for(quest, step, pointing);
        let view = Size { w: screen.width() as f64, h: screen.height() as f64 };
        st.view = (view.w, view.h);
        let wide = WIDE.min(view.w - 24.0);
        let widths: Vec<f64> = if wide > NARROW { vec![wide, NARROW] } else { vec![wide] };
        let known = st.heights.iter().next().map(|(w, h)| (*w as f64, *h as f64));
        let height_at = |w: f64, st: &QState| st.heights.get(&(w as i64)).map(|h| *h as f64).unwrap_or_else(|| known.map(|(kw, kh)| (kh * (1.0 + 0.55 * (kw / w - 1.0))).round()).unwrap_or(220.0));
        let sizes: Vec<Size> = widths.iter().map(|w| Size { w: *w, h: height_at(*w, st) }).collect();
        // The canvas, and a question Frameling is asking (a quest that is about one): its buttons must stay clickable.
        let question = targets::find(ctx, "question");
        // The panels the step's words send you to stay uncovered too, so the card never hides what it is telling you to use.
        let named = super::effects::panels_in(&[step.say.as_str(), step.why.as_deref().unwrap_or(""), step.hint.as_deref().unwrap_or("")]);
        let named_boxes: Vec<Rect> = named.iter().filter_map(|id| targets::find(ctx, &format!("panel:{id}"))).filter(|r| r.intersects(screen)).collect();
        let plain_avoid: Vec<Boxf> = canvas.into_iter().chain(question).map(boxf).collect();
        let avoid: Vec<Boxf> = plain_avoid.iter().copied().chain(named_boxes.into_iter().map(boxf)).collect();
        let input = PlaceIn { view, insets: Insets { top: Some(m.bar_h as f64 + 8.0), bottom: Some(36.0), ..Default::default() }, sizes, bar: BAR, target: target.map(boxf), avoid, current: st.placed, pinned: st.card.pinned, tucked: st.card.tucked, peek: st.card.peek };
        // When keeping off those panels leaves room only for the small bar, the card goes where it used to: reading the step matters more.
        let has_named = input.avoid.len() > plain_avoid.len();
        let solve = |inp: &PlaceIn| {
            let placed = place_card(inp);
            if placed.mode == CardMode::Bar && !inp.tucked && has_named {
                let plain = place_card(&PlaceIn { avoid: plain_avoid.clone(), ..inp.clone() });
                if plain.mode == CardMode::Card {
                    return plain;
                }
            }
            placed
        };
        let place = solve(&input);
        st.no_room = solve(&PlaceIn { pinned: None, ..input.clone() }).mode == CardMode::Bar;
        st.placed = Some(place);
        st.seen_boxes = [target, canvas].into_iter().flatten().collect();
        let at = st.drag.map(|d| Place { left: d.left, top: d.top, ..place }).unwrap_or(place);
        // When there is no room and the card sits over something, it fades while the pointer is near what it covers.
        let mut opacity = 1.0;
        if place.covers && place.mode == CardMode::Card {
            let me = Rect::from_min_size(pos2(at.left as f32, at.top as f32), vec2(at.w as f32, at.h as f32));
            let ptr = ctx.pointer_latest_pos().map(|p| Spot { left: p.x as f64, top: p.y as f64 });
            if st.seen_boxes.iter().any(|b| b.intersects(me) && pointer_near(Some(boxf(*b)), ptr, 40.0)) {
                opacity = 0.3;
            }
        }
        let here = {
            stage::want(ctx, "quest", "bar");
            stage::holds(ctx, "quest", "bar")
        };
        let on = st.show_quill;
        let mut cmds: Vec<Cmd> = Vec::new();
        let mut drawn_h = place.h as f32;
        let mut dragging: Option<egui::Vec2> = None;
        let (mut drag_end, mut home) = (false, false);
        st.quill.ensure(ctx);
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        let id = Id::unique("quest-card");
        Area::new(id).order(Order::Foreground).fixed_pos(pos2(at.left as f32, at.top as f32)).interactable(true).show(ctx, |ui| {
            ui.set_opacity(opacity);
            ui.set_width(at.w as f32);
            let top_left = ui.cursor().min;
            let back = ui.painter().add(egui::Shape::Noop);
            // The card takes the presses that land on it, so they never reach what is behind (the canvas, the timeline). Its buttons come later and win.
            let _ = ui.interact(Rect::from_min_size(top_left, vec2(at.w as f32, if place.mode == CardMode::Bar { 40.0 } else { st.heights.get(&(place.w as i64)).copied().unwrap_or(place.h as f32) })), Id::unique("quest-card-block"), Sense::click_and_drag());
            if place.mode == CardMode::Bar {
                let r = Rect::from_min_size(top_left, vec2(at.w as f32, 40.0));
                let _ = ui.allocate_rect(r, Sense::hover());
                cmds.extend(bar_ui(ui, &mut cx, st, quest, index, r));
                drawn_h = 40.0;
            } else {
                let d = card_ui(ui, &mut cx, st, quest, step, index, at.w as f32, pointing, on, here);
                drawn_h = d.height;
                let _ = ui.allocate_rect(Rect::from_min_size(top_left, vec2(at.w as f32, d.height)), Sense::hover());
                cmds.extend(d.cmds);
                dragging = d.drag;
                drag_end = d.drag_end;
                home = d.home;
            }
            let r = Rect::from_min_size(top_left, vec2(at.w as f32, drawn_h));
            let radius = cr(m.radius);
            let edge = Color32::from_rgb(((pal.sunny.r() as u16 * 45 + pal.line.r() as u16 * 55) / 100) as u8, ((pal.sunny.g() as u16 * 45 + pal.line.g() as u16 * 55) / 100) as u8, ((pal.sunny.b() as u16 * 45 + pal.line.b() as u16 * 55) / 100) as u8);
            let glow = if dragging.is_some() { Some(Stroke::new(3.0, with_alpha_pub(pal.sunny, 0.35))) } else { None };
            let mut shapes = vec![crate::app::shell::widgets::shadow_shape(r, m.radius, &pal.shadow), egui::Shape::rect_filled(r, radius, pal.panel), egui::Shape::rect_stroke(r, radius, Stroke::new(1.0, edge), StrokeKind::Inside)];
            if let Some(g) = glow {
                shapes.push(egui::Shape::rect_stroke(r.expand(1.5), radius, g, StrokeKind::Outside));
            }
            ui.painter().set(back, egui::Shape::Vec(shapes));
        });
        // Go live is all on the Streaming page of Preferences, so the card and the ring stay above that window.
        if quest.id == "go-live" {
            ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::unique("quest-ring")));
            ctx.move_to_top(egui::LayerId::new(Order::Foreground, id));
        }
        if place.mode == CardMode::Card {
            st.heights.insert(place.w as i64, drawn_h);
        }
        if let Some(d) = dragging {
            let cur = st.drag.unwrap_or(Spot { left: place.left, top: place.top });
            st.drag = Some(Spot { left: (cur.left + d.x as f64).clamp(4.0, (view.w - place.w - 4.0).max(4.0)), top: (cur.top + d.y as f64).clamp(4.0, (view.h - drawn_h as f64 - 4.0).max(4.0)) });
        }
        if drag_end {
            if let Some(s) = st.drag.take() {
                if (s.left - place.left).abs() > 0.5 || (s.top - place.top).abs() > 0.5 {
                    cmds.push(Cmd::Pin(s));
                }
            }
        }
        if home {
            cmds.push(Cmd::CardHome);
        }
        st.cmds.extend(cmds);
    }
    celebration(ctx, shell, st);
}

// ---------------------------------------------------------------- the badge card

fn confetti(ctx: &Context, pal: &Palette, origin: Pos2, t_ms: f64) {
    let p = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("quest-confetti")));
    let colours = [pal.sunny, pal.rose, pal.grape, pal.sky, pal.mint];
    for i in 0..30 {
        let a = (i as f32 / 30.0) * std::f32::consts::TAU + (i % 3) as f32 * 0.2;
        let r = 110.0 + ((i * 37) % 90) as f32;
        let (dx, dy) = (a.cos() * r, a.sin() * r * 0.75 - 30.0);
        let rot = (((i * 53) % 360) as f32 - 180.0).to_radians();
        let delay = ((i % 7) * 20) as f64;
        let t = ((t_ms - delay) / 1600.0).clamp(0.0, 1.0) as f32;
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        // Flies out fast and settles: the curve of `cubic-bezier(.15,.7,.3,1)`, near enough.
        let e = 1.0 - (1.0 - t).powi(3);
        let pos = origin + vec2(dx * e, (dy + 70.0) * e);
        let alpha = if t > 0.7 { 1.0 - (t - 0.7) / 0.3 } else { 1.0 };
        let scale = 0.4 + 0.6 * e;
        let col = with_alpha_pub(colours[i % 5], alpha);
        if i % 4 == 0 {
            p.circle_filled(pos, 4.5 * scale, col);
        } else {
            let (w, h) = (8.0 * scale, 12.0 * scale);
            let (s, c) = (rot * e).sin_cos();
            let corner = |x: f32, y: f32| pos + vec2(x * c - y * s, x * s + y * c);
            p.add(egui::Shape::convex_polygon(vec![corner(-w / 2.0, -h / 2.0), corner(w / 2.0, -h / 2.0), corner(w / 2.0, h / 2.0), corner(-w / 2.0, h / 2.0)], col, Stroke::NONE));
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(16));
}

/// The badge card at the end of a quest. Confetti unless motion is turned down. Never blocks anything.
fn celebration(ctx: &Context, shell: &mut Shell, st: &mut QState) {
    let Some(party) = &st.party else { return };
    if std::env::var_os("FRAMELING_LOG_QUESTS").is_some() && st.now_ms() - party.started < 50.0 {
        println!("QUESTPARTY");
    }
    let (quest, badge, key, started) = (party.quest, party.badge.clone(), party.key, party.started);
    let pal = shell.palette().clone();
    let look = shell.look();
    let m = look.metrics();
    let screen = ctx.content_rect();
    let progress = st.progress().clone();
    let next = catalogue().quests.iter().find(|q| q.id != quest.id && !progress.completed.contains(&q.id) && is_unlocked(q, &progress) && q.features.iter().all(|f| !f.starts_with("stream-")));
    let width = 440.0f32.min(screen.width() - 24.0);
    let heading = match &badge {
        Some(b) => lines::line("quests.badge", &[("badge", &b.name)]),
        None => lines::line("quests.finished", &[]),
    };
    let sub = quest.finish.clone().unwrap_or_else(|| lines::line("quests.finishedQuest", &[("quest", &quest.title)]));
    st.quill.ensure(ctx);
    let on = st.show_quill;
    let here = {
        stage::want(ctx, "quest", "");
        stage::holds(ctx, "quest", "")
    };
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    let (mut close, mut go_next) = (false, false);
    let t_ms = st.now_ms() - started;
    let rise = (t_ms / 400.0).clamp(0.0, 1.0) as f32;
    let _ = key;
    let quill_side = if on && here { st.quill.drawn(96.0) - 12.0 } else { 0.0 };
    Area::new(Id::unique("quest-party")).order(Order::Foreground).fixed_pos(pos2(screen.center().x - width / 2.0, 72.0 - 12.0 * (1.0 - rise))).show(ctx, |ui| {
        ui.set_opacity(rise);
        let p = ui.painter().clone();
        let top_left = ui.cursor().min;
        let back = p.add(egui::Shape::Noop);
        let pad = 14.0;
        let medal_w = if badge.is_some() { 56.0 + 14.0 } else { 0.0 };
        let text_x = pad + if quill_side > 0.0 { quill_side + 14.0 } else { 0.0 } + medal_w;
        let text_w = width - text_x - pad - 24.0 - 14.0;
        let head_g = wrap_text(&p, &heading, font(look, 700, 15.0), pal.text, text_w, 15.0 * 1.3);
        let sub_g = wrap_text(&p, &sub, font(look, 400, m.fs), pal.muted, text_w, m.fs * 1.45);
        let btn = next.map(|q| Btn { label: format!("Next: {}", q.title), icon: None, small: true, primary: true, quiet: false, enabled: true });
        let btn_sz = btn.as_ref().map(|b| btn_size(ui, &cx, b));
        let text_h = head_g.size().y + 4.0 + sub_g.size().y + btn_sz.map(|s| 4.0 + 4.0 + s.y).unwrap_or(0.0);
        let content_h = text_h.max(if quill_side > 0.0 { 96.0 - 12.0 } else { 0.0 }).max(if badge.is_some() { 56.0 } else { 0.0 });
        let h = content_h + pad * 2.0;
        let r = Rect::from_min_size(top_left, vec2(width, h));
        let _ = ui.interact(r, Id::unique("quest-party-block"), Sense::click_and_drag());
        let mid = r.center().y;
        if quill_side > 0.0 {
            st.quill.paint(&p, pos2(r.left() + pad - 10.0, mid - st.quill.drawn(96.0) / 2.0), &[crate::app::mascot::timing::Beat::held("cheer", 2800.0), crate::app::mascot::timing::Beat::new("idle")], 96.0);
        }
        if let Some(b) = &badge {
            let x = r.left() + pad + if quill_side > 0.0 { quill_side + 14.0 } else { 0.0 };
            medal(&mut cx, ui, pos2(x, mid - 28.0), 56.0, b, true);
        }
        let mut ty = mid - text_h / 2.0;
        p.galley(pos2(r.left() + text_x, ty), head_g.clone(), Color32::PLACEHOLDER);
        ty += head_g.size().y + 4.0;
        p.galley(pos2(r.left() + text_x, ty), sub_g.clone(), Color32::PLACEHOLDER);
        ty += sub_g.size().y;
        if let (Some(b), Some(sz)) = (&btn, btn_sz) {
            ty += 8.0;
            if button(ui, &mut cx, Id::unique("quest-party-next"), Rect::from_min_size(pos2(r.left() + text_x, ty), sz), b, true) {
                go_next = true;
            }
        }
        if round_btn(ui, &mut cx, Id::unique("quest-party-x"), pos2(r.right() - pad - 12.0, r.top() + pad + 12.0), "close", "Close (Esc)") {
            close = true;
        }
        let edge = Color32::from_rgb(((pal.sunny.r() as u16 * 55 + pal.line.r() as u16 * 45) / 100) as u8, ((pal.sunny.g() as u16 * 55 + pal.line.g() as u16 * 45) / 100) as u8, ((pal.sunny.b() as u16 * 55 + pal.line.b() as u16 * 45) / 100) as u8);
        p.set(back, egui::Shape::Vec(vec![crate::app::shell::widgets::shadow_shape(r, m.radius, &pal.shadow), egui::Shape::rect_filled(r, cr(m.radius), pal.panel), egui::Shape::rect_stroke(r, cr(m.radius), Stroke::new(1.0, edge), StrokeKind::Inside)]));
        if !st.reduce_motion {
            confetti(ui.ctx(), &pal, r.left_top() + vec2(44.0, 40.0), t_ms);
        }
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if go_next {
        if let Some(q) = next {
            st.cmds.push(Cmd::Play(q.id.clone()));
        }
    }
    if close || go_next {
        st.cmds.push(Cmd::DismissParty);
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}
