//! The part of Preferences > Pen and tablet for a tablet's own buttons, keys and dials: a row for each control, with a **Learn** button that
//! waits for the control to be pressed or turned and shows what arrived, and the action it should do. The rules are `app/tablet`.

use super::page::PageCx;
use super::pen_page::PenLink;
use super::widgets::{self, Btn, Change, Control, Opt};
use crate::app::shell::theme::font;
use crate::app::tablet::{controls, Tablet, ACTIONS};
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Stroke};

const ROW_H: f32 = 38.0;
const NONE: &str = "none";

pub fn show(pc: &mut PageCx, link: &mut PenLink) {
    let tablet = link.tablet.clone();
    let mut tb = tablet.borrow_mut();
    pc.group("Your tablet's buttons and dials");
    super::pen_page::note(pc, "Many tablets send their buttons, keys and dials as ordinary key presses, scrolling or mouse buttons. To teach Frameling one, press Learn on its row and then press the button or turn the dial. Pick what it should do beside it. While Learn is waiting, the control does nothing else, so a button that normally undoes won't undo.");
    let seen = tb.learn.last.clone();
    super::pen_page::note(pc, &match &seen {
        Some(s) => format!("The last thing your tablet sent: {s}."),
        None => "Nothing has come from a tablet control yet. Press one while Learn is waiting, or just press one now and it shows here.".to_string(),
    });
    let mut group = "";
    for c in controls(tb.extra_keys) {
        if c.group != group {
            group = c.group;
            let (pal, look) = (pc.cx.pal, pc.cx.look);
            let m = look.metrics();
            pc.ui.add_space(6.0);
            let g = pc.ui.painter().layout_no_wrap(group.to_string(), font(look, 700, m.fs_small), pal.muted);
            let (r, _) = pc.ui.allocate_exact_size(vec2(pc.ui.available_width(), g.size().y + 4.0), Sense::hover());
            pc.ui.painter().galley(pos2(r.left(), r.top()), g, Color32::PLACEHOLDER);
        }
        row(pc, &mut tb, &c.id, &c.label);
    }
    pc.ui.add_space(8.0);
    if let Some(Change::Switch(v)) = pc.row("tablet.also", "Also do what a key normally does", Some("A key your tablet sends (Ctrl+Z, say) is taken over by the action you chose. Turn this on and it still does its usual job as well."), Some(Control::Switch { on: tb.also_usual }), None) {
        tb.also_usual = v;
        tb.dirty = true;
    }
    if pc.button("tablet-more", "Another key row", Some("Add a row for a sixth key, and so on")) {
        tb.add_key_row();
    }
}

/// One control: its name, the learn button (which shows what it sends), the action, and Clear.
fn row(pc: &mut PageCx, tb: &mut Tablet, id: &str, label: &str) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let w = pc.ui.available_width();
    let (r, _) = pc.ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    pc.ui.painter().line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
    let g = pc.ui.painter().layout_no_wrap(label.to_string(), font(look, 600, m.fs), pal.text);
    pc.ui.painter().galley(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let b = tb.binding(id).cloned();
    let waiting = tb.learn.waiting.as_deref() == Some(id);
    let sends = b.as_ref().and_then(|b| b.trigger.as_ref()).map(|t| t.words());
    let learn_text = if waiting { "Press it now...".to_string() } else { sends.clone().unwrap_or_else(|| "Learn".to_string()) };
    let mut btn = Btn::new(&learn_text);
    btn.primary = waiting;
    btn.quiet = !waiting && sends.is_none();
    let col = |x0: f32, x1: f32| Rect::from_min_max(pos2(r.left() + w * x0, r.center().y - 15.0), pos2(r.left() + w * x1, r.center().y + 15.0));
    let learn_rect = col(0.30, 0.52);
    let sel_rect = col(0.54, 0.86);
    let clear_rect = col(0.88, 1.0);
    let ctx = pc.ui.ctx().clone();
    if let Some(Change::Button(_)) = widgets::control(pc.ui, pc.cx, Id::unique(("tablet-learn", id)), learn_rect, &Control::Buttons(vec![btn]), true) {
        if waiting { tb.stop_learning() } else { tb.start_learning(id) }
    }
    let mut options = vec![Opt::new(NONE, "Does nothing yet")];
    options.extend(ACTIONS.iter().map(|(cmd, name)| Opt::new(cmd, name)));
    let value = b.as_ref().and_then(|b| b.command.clone()).unwrap_or_else(|| NONE.to_string());
    if let Some(Change::Select(v)) = widgets::control(pc.ui, pc.cx, Id::unique(("tablet-do", id)), sel_rect, &Control::Select { options, value, max: 280.0, min: 0.0 }, true) {
        tb.set_command(id, (v != NONE).then_some(v));
    }
    if b.is_some() && matches!(widgets::control(pc.ui, pc.cx, Id::unique(("tablet-clear", id)), clear_rect, &Control::Buttons(vec![Btn::new("Clear").quiet().small()]), true), Some(Change::Button(_))) {
        tb.clear(id);
    }
    if waiting {
        ctx.request_repaint();
    }
}
