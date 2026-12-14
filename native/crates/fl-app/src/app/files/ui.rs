//! The small drawn pieces the file side's windows share: the dim wash behind, the window itself, wrapped words, buttons, a text box
//! and a tick box, all painted by hand to match today's (`.ui-backdrop`, `.ui-modal`, `.ui-btn`, `.ui-field`, `.ui-check`).

use crate::app::prefs::widgets::{Btn, Cx, button, btn_size, cr};
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::with_alpha;
use egui::{Area, Color32, Context, Id, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::sync::Arc;

thread_local! {
    /// The remembered answers, for what a press beside a dialog does (`ui.backdropClick`). Set once when the app starts.
    static CHOICES: std::cell::RefCell<Option<fl_doc::choices::Choices>> = const { std::cell::RefCell::new(None) };
    /// Dialogs whose question was just answered "close": the dialog closes on its next look at the wash.
    static ANSWERED: std::cell::RefCell<Vec<(String, std::time::Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Hands over the book of remembered answers, so every dialog follows `ui.backdropClick`.
pub fn set_backdrop_choices(c: fl_doc::choices::Choices) {
    CHOICES.with(|x| *x.borrow_mut() = Some(c));
}

/// The dim wash behind a window. True when the dialog should close because of it: a press within 24 px of the box does nothing, and one
/// further away follows what "Pressing beside a dialog" is set to, which is asked the first time and then remembered (today's
/// `pressedBackdrop`).
pub fn backdrop(ctx: &Context, pal: &Palette, id: &str) -> bool {
    backdrop_with(ctx, pal.backdrop(), id)
}

/// The same, for a window that dims the page its own way.
pub fn backdrop_with(ctx: &Context, fill: Color32, id: &str) -> bool {
    backdrop_around(ctx, fill, id, last_window_rect(ctx, id))
}

/// The same, for a window that knows where its box is (Preferences, Help).
pub fn backdrop_around(ctx: &Context, fill: Color32, id: &str, rect: Option<Rect>) -> bool {
    use crate::app::ask::sheet::{backdrop_press_rule, Press, BACKDROP_CHOICE};
    let answered = ANSWERED.with(|a| {
        let mut a = a.borrow_mut();
        a.retain(|(_, t)| t.elapsed().as_secs_f32() < 2.0);
        let before = a.len();
        a.retain(|(i, _)| i != id);
        a.len() != before
    });
    let press = backdrop_press_fill(ctx, fill, id);
    if answered {
        return true;
    }
    let Some(choices) = CHOICES.with(|c| c.borrow().clone()) else { return press.is_some() };
    let rect = rect.unwrap_or(Rect::NOTHING);
    match backdrop_press_rule(press, rect, choices.remembered_choice(BACKDROP_CHOICE).as_deref()) {
        Press::Nothing => false,
        Press::Close => true,
        Press::Ask => {
            let (id, wake) = (id.to_string(), ctx.clone());
            let _ = choices.with_choice(
                BACKDROP_CHOICE,
                move |v| {
                    if v == "close" {
                        ANSWERED.with(|a| a.borrow_mut().push((id.clone(), std::time::Instant::now())));
                        wake.request_repaint();
                    }
                },
                &Default::default(),
            );
            false
        }
    }
}

/// The dim wash behind a window, and where it was pressed (None when it was not).
pub fn backdrop_press(ctx: &Context, pal: &Palette, id: &str) -> Option<egui::Pos2> {
    backdrop_press_fill(ctx, pal.backdrop(), id)
}

fn backdrop_press_fill(ctx: &Context, fill: Color32, id: &str) -> Option<egui::Pos2> {
    let screen = ctx.content_rect();
    let mut hit = None;
    let wash = Id::unique(("files-backdrop", id));
    Area::new(wash).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, fill);
        if r.clicked() {
            hit = r.interact_pointer_pos().or(Some(pos2(-1.0e6, -1.0e6)));
        }
    });
    // egui lifts whatever area is pressed to the top, which would put the wash over its own window. A sublayer always sits straight
    // above its parent, so the window stays on its wash however either is raised.
    ctx.set_sublayer(egui::LayerId::new(Order::Foreground, wash), egui::LayerId::new(Order::Foreground, window_over(id)));
    hit
}

/// The area of the window that the wash called `id` sits behind.
pub fn window_over(id: &str) -> Id {
    match id {
        "prefs" => Id::unique("prefs-window"),
        "help" => Id::unique("help-window"),
        _ => Id::unique(("files-window", id)),
    }
}

/// Where the window called `id` sat last frame, for telling a press beside it from one well away from it.
pub fn last_window_rect(ctx: &Context, id: &str) -> Option<Rect> {
    ctx.data(|d| d.get_temp(Id::unique(("files-window-rect", id))))
}

/// A window in the middle of the screen: the panel colour, a line round it, a shadow. `width` is the room inside, `max_h` how tall
/// it may grow before its body scrolls (None: as tall as it is). Returns what `add` returns and the window's rectangle.
pub fn window<R>(ctx: &Context, cx: &mut Cx, id: &str, width: f32, pop: bool, add: impl FnOnce(&mut Ui, &mut Cx) -> R) -> (R, Rect) {
    let m = cx.look.metrics();
    // `.ui-modal` is rounder than `.io-modal` in the cosy look.
    let radius = m.radius + if pop && cx.look == Look::Cosy { 4.0 } else { 0.0 };
    let pal = cx.pal.clone();
    let screen = ctx.content_rect();
    // Centred by the height it had last frame (the first frame draws it unseen, to find out); it may be as tall as the screen allows.
    let key = Id::unique(("files-window-height", id));
    let last: f32 = ctx.data(|d| d.get_temp(key)).unwrap_or(0.0);
    let pos = pos2(screen.center().x - (width + 2.0) / 2.0, if last > 0.0 { (screen.center().y - last / 2.0).max(screen.top() + 24.0) } else { screen.top() + 24.0 });
    let mut out = None;
    let resp = Area::new(Id::unique(("files-window", id))).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        // The room it may take is the screen's, whatever size it was the last time (an Area only offers what it had).
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos, vec2(width + 2.0, screen.height() - 48.0))));
        if last <= 0.0 {
            child.set_opacity(0.0);
        }
        egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(radius)).shadow(pal.shadow.egui()).show(&mut child, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.spacing_mut().window_margin = egui::Margin::ZERO;
            out = Some(add(ui, cx));
        });
        ui.allocate_rect(child.min_rect(), Sense::hover());
    });
    ctx.data_mut(|d| d.insert_temp(Id::unique(("files-window-rect", id)), resp.response.rect));
    let h = resp.response.rect.height();
    if (h - last).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(key, h));
        ctx.request_repaint();
    }
    (out.expect("the window drew"), resp.response.rect)
}

/// Words that wrap inside `width`. Returns the room they took.
pub fn words(ui: &mut Ui, text: &str, weight: u16, size: f32, color: Color32, look: Look, width: f32) -> Rect {
    let g = ui.painter().layout(text.to_string(), font(look, weight, size), color, width);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    r
}

/// Words laid out but not drawn, for a size.
pub fn measure(ui: &Ui, text: &str, weight: u16, size: f32, look: Look, width: f32) -> Arc<egui::Galley> {
    ui.painter().layout(text.to_string(), font(look, weight, size), Color32::WHITE, width)
}

/// Puts what `add` draws at the right edge of a strip `width` wide and `height` tall (a foot of buttons, the last one first).
pub fn right_aligned<R>(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(width, height), egui::Layout::right_to_left(egui::Align::Center), add).inner
}

/// Raises a window and the wash behind it above everything else (for a question that comes while another window is up).
pub fn raise(ctx: &Context, id: &str) {
    ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::unique(("files-backdrop", id))));
    ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::unique(("files-window", id))));
}

pub fn gap(ui: &mut Ui, h: f32) {
    ui.allocate_space(vec2(0.0, h));
}

pub fn line(ui: &mut Ui, pal: &Palette, width: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, pal.line_soft);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Primary,
    Quiet,
}

/// A button the size of its words. True when pressed.
pub fn btn(ui: &mut Ui, cx: &mut Cx, id: Id, label: &str, kind: Kind, enabled: bool) -> bool {
    let mut b = Btn::new(label);
    b.primary = kind == Kind::Primary;
    b.quiet = kind == Kind::Quiet;
    let size = btn_size(ui, cx, &b);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    button(ui, cx, id, r, &b, enabled)
}

/// A button with the keyboard ring round it, the one Enter presses: a gold line two points outside (`outline: 2px solid var(--focus)`).
pub fn btn_ring(ui: &mut Ui, cx: &mut Cx, id: Id, label: &str, kind: Kind) -> bool {
    let mut b = Btn::new(label);
    b.primary = kind == Kind::Primary;
    b.quiet = kind == Kind::Quiet;
    let size = btn_size(ui, cx, &b);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let m = cx.look.metrics();
    ui.painter().rect_stroke(r.expand(2.0), cr(m.radius_small + 2.0), Stroke::new(2.0, cx.pal.focus), StrokeKind::Outside);
    button(ui, cx, id, r, &b, true)
}

/// A button with an icon in front.
pub fn btn_icon(ui: &mut Ui, cx: &mut Cx, id: Id, icon: &'static str, label: &str, kind: Kind) -> bool {
    let mut b = Btn::new(label).icon(icon);
    b.primary = kind == Kind::Primary;
    b.quiet = kind == Kind::Quiet;
    let size = btn_size(ui, cx, &b);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    button(ui, cx, id, r, &b, true)
}

/// A text box (`.ui-field input`): the page colour, a line round it, a gold ring when it has the keyboard.
pub fn input(ui: &mut Ui, cx: &Cx, id: Id, text: &mut String, width: f32, hint: &str) -> egui::Response {
    let m = cx.look.metrics();
    let h = m.control_h + 2.0;
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let pal = cx.pal;
    ui.painter().rect_filled(r, cr(m.radius_small), pal.bg);
    let te = egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(cx.look, 400, m.fs)).text_color(pal.text).hint_text(egui::RichText::new(hint).color(pal.faint)).desired_width(width - 20.0).align(egui::Align2::LEFT_CENTER);
    let resp = ui.put(Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 1.0), pos2(r.right() - 10.0, r.bottom() - 1.0)).translate(vec2(0.0, -crate::app::shell::widgets::text_lift(m.fs))), te);
    ui.painter().rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    if resp.has_focus() {
        ui.painter().rect_stroke(r, cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    resp
}

/// A tick box with words beside it (`.ui-check`). True when it was pressed.
pub fn tick(ui: &mut Ui, cx: &Cx, id: Id, on: &mut bool, label: &str, weight: u16, color: Color32, size: f32) -> bool {
    let pal = cx.pal;
    // The words wrap under themselves when there is no room, rather than running off the edge.
    let g = ui.painter().layout(label.to_string(), font(cx.look, weight, size), color, (ui.available_width() - 24.0).max(24.0));
    let (r, _) = ui.allocate_exact_size(vec2(16.0 + 8.0 + g.size().x, 20f32.max(g.size().y)), Sense::hover());
    let resp = ui.interact(r, id, Sense::click());
    let boxr = Rect::from_center_size(pos2(r.left() + 8.0, r.top() + 10.0), vec2(16.0, 16.0));
    let p = ui.painter();
    p.rect_filled(boxr, cr(3.0), if *on { pal.sunny } else { pal.bg });
    p.rect_stroke(boxr, cr(3.0), Stroke::new(1.0, if *on { pal.sunny } else { pal.faint }), StrokeKind::Inside);
    if *on {
        let c = boxr.center();
        let ink = pal.chosen_fg;
        p.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 1.0, c.y + 3.5)], Stroke::new(2.0, ink));
        p.line_segment([pos2(c.x - 1.0, c.y + 3.5), pos2(c.x + 4.5, c.y - 3.5)], Stroke::new(2.0, ink));
    }
    if resp.has_focus() {
        p.rect_stroke(boxr, cr(3.0), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    p.galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

pub fn dim(c: Color32, a: f32) -> Color32 {
    with_alpha(c, a)
}

/// `top.blend_over(base)`: a colour with some see-through in it laid over another.
pub trait BlendOver {
    fn blend_over(self, base: Color32) -> Color32;
}

impl BlendOver for Color32 {
    fn blend_over(self, base: Color32) -> Color32 {
        base.blend(self)
    }
}

// ---------------------------------------------------------------- the pill buttons of the file dialogs (`.io-btn`)

/// How big a pill button is: 16px each side of its bold words, 7px above and below, and the line round it.
pub fn io_btn_size(ui: &Ui, cx: &Cx, label: &str) -> egui::Vec2 {
    let g = ui.painter().layout_no_wrap(label.to_string(), font(cx.look, 700, cx.look.metrics().fs), Color32::WHITE);
    vec2(g.size().x + 32.0 + 2.0, g.size().y + 14.0 + 2.0)
}

/// A pill-shaped button in a given place: raised with a line, or the chosen colour when `primary`. `ring` is the keyboard's gold line.
pub fn io_button(ui: &mut Ui, cx: &mut Cx, id: Id, r: Rect, label: &str, primary: bool, ring: bool) -> bool {
    let pal = cx.pal;
    let resp = ui.interact(r, id, Sense::click());
    let hot = resp.hovered();
    let radius = cr(r.height() / 2.0);
    let (bg, border, fg) = if primary {
        (if hot { pal.chosen_bg.lerp_to_gamma(Color32::WHITE, 0.06) } else { pal.chosen_bg }, Color32::TRANSPARENT, pal.chosen_fg)
    } else {
        (if hot { pal.hover_bg } else { pal.raised }, pal.line, pal.text)
    };
    let p = ui.painter().clone();
    if ring {
        p.rect_stroke(r.expand(2.0), cr(r.height() / 2.0 + 2.0), Stroke::new(2.0, pal.focus), StrokeKind::Outside);
    }
    p.rect_filled(r, radius, bg);
    p.rect_stroke(r, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    let g = p.layout_no_wrap(label.to_string(), font(cx.look, 700, cx.look.metrics().fs), fg);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// A pill button in the flow.
pub fn io_btn(ui: &mut Ui, cx: &mut Cx, id: Id, label: &str, primary: bool, ring: bool) -> bool {
    let size = io_btn_size(ui, cx, label);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    io_button(ui, cx, id, r, label, primary, ring)
}

#[cfg(test)]
mod wash_tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    /// A press on the dim wash used to lift it over its own window (egui raises whatever is pressed). The window must stay on top.
    #[test]
    fn a_press_on_the_wash_leaves_its_window_on_top() {
        let ctx = Context::default();
        let window = Rect::from_min_size(pos2(300.0, 200.0), vec2(200.0, 150.0));
        let frame = |events: Vec<Event>| {
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))), events, ..Default::default() };
            let mut out = ctx.run_pass(raw, |ctx| {
                let _ = backdrop_press_fill(ctx, Color32::BLACK, "t");
                Area::new(window_over("t")).order(Order::Foreground).fixed_pos(window.min).show(ctx, |ui| {
                    ui.allocate_exact_size(window.size(), Sense::click());
                });
            });
            out.textures_delta.clear();
        };
        frame(vec![]);
        frame(vec![]);
        let at = pos2(40.0, 40.0);
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(vec![Event::PointerMoved(at), press(true)]);
        frame(vec![press(false)]);
        frame(vec![]);
        assert_eq!(ctx.layer_id_at(window.center()), Some(egui::LayerId::new(Order::Foreground, window_over("t"))));
    }
}
