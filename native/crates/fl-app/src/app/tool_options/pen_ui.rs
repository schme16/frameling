//! The pixel brush's "Pen, speed and fade" group in the Tool options panel (`DynamicsSection` in `src/dab/DynamicsOptions.tsx`, `CurveEditor.tsx`):
//! for Size, Flow, Opacity, Angle and Scatter, what moves it (pen pressure, tilt, twist, speed, direction, fading out or random), how much,
//! the other way round, and the shape of the response as a small graph you drag dots on. Then the taper and how long a fade runs. The logic is
//! in `pen_response.rs`; this draws it. Words are plain, with the paint program's term second.

use super::pen_response::{self as pr, Points, RouteView, Target, TARGETS};
use super::{fmt, ToolOptionsPanel, GAP};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, with_alpha};
use egui::{pos2, vec2, CornerRadius, Id, Key, Modifiers, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use fl_dab::curve::curve_at;
use fl_dab::dynamics::{FADE_MAX, FADE_MIN};
use serde_json::{json, Value};

/// Room round the graph's box for the dots at its edges, in points.
const PAD: f32 = 10.0;
/// How near a dot the pointer has to be to pick it up.
const REACH: f32 = 11.0;
/// How far outside the graph a dot is let go to take it away.
const DROP_OUT: f32 = 26.0;

impl ToolOptionsPanel {
    /// The whole group, folded away until opened.
    pub(super) fn pen_speed_fade(&mut self, ui: &mut Ui, s: Skin) {
        controls::fold(ui, s, "px-more-pen", "Pen, speed and fade", "Pressure, tilt, speed or a fade-out changing the size, flow, angle or scatter.", |ui| {
            for t in &TARGETS {
                self.route_row(ui, s, t);
                ui.add_space(GAP);
            }
            self.taper_rows(ui, s);
            if pr::uses_source(&self.state.borrow().brush, "fade") {
                let len = pr::fade_length(&self.state.borrow().brush);
                ui.add_space(GAP);
                let o = slider(ui, s, "px-fade-length", "Fade length", len, &SliderSpec::new(FADE_MIN, 600.0).curved(FADE_MAX), &format!("{} pixels of line", fmt(len)), true);
                if let Some(v) = o.value {
                    self.state.borrow_mut().set_brush_fields(&[("fadeLength", json!(v.round().clamp(FADE_MIN, FADE_MAX)))]);
                }
                ui.add_space(4.0);
                controls::tip(ui, s, "How far the stroke goes before a fade has run out.");
            }
        });
    }

    /// Writes a new list of routes into the brush in hand.
    fn put_dynamics(&self, make: impl FnOnce(&Value) -> Value) {
        let mut st = self.state.borrow_mut();
        let next = make(&st.brush);
        st.set_brush_fields(&[("dynamics", next)]);
    }

    /// One setting: a drop-down for what moves it, and under it (when something does) how much, the other way round and the shape.
    fn route_row(&mut self, ui: &mut Ui, s: Skin, t: &'static Target) {
        let brush = self.state.borrow().brush.clone();
        let route = pr::route_of(&brush, t.id);
        // The inputs worth offering, and the one a brush file chose when it is not among them. A row of choices rather than a drop-down: one
        // click, and it works inside the tool bar's More list too.
        let mut ids: Vec<&str> = t.sources.to_vec();
        if let Some(r) = &route {
            if !ids.contains(&r.from.as_str()) {
                ids.push(r.from.as_str());
            }
        }
        let mut labels: Vec<&str> = vec!["Nothing"];
        labels.extend(ids.iter().map(|i| pr::source_words(i).0));
        let selected = route.as_ref().and_then(|r| ids.iter().position(|i| *i == r.from)).map_or(0, |i| i + 1);
        if let Some(i) = controls::choice_rows(ui, s, ("px-dyn-from", t.id), t.label, &labels, selected, true, 4) {
            let from = (i > 0).then(|| ids[i - 1].to_string());
            self.put_dynamics(|b| pr::with_source(b, t.id, from.as_deref()));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, &route.as_ref().map_or(t.hint.to_string(), |r| pr::source_words(&r.from).1.to_string()));
        let Some(r) = route else { return };
        ui.add_space(GAP);
        let pct = (r.amount * 100.0).round();
        let o = slider(ui, s, ("px-dyn-amount", t.id), "Amount", pct, &SliderSpec::new(pr::AMOUNT_MIN, 100.0), &pr::amount_words(t.id, pct), true);
        if let Some(v) = o.value {
            self.put_dynamics(|b| pr::with_amount(b, t.id, v / 100.0));
        }
        ui.add_space(GAP);
        if controls::toggle(ui, s, ("px-dyn-invert", t.id), "The other way round", r.invert, true) {
            self.put_dynamics(|b| pr::with_invert(b, t.id, !r.invert));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Flips it: a pen that makes the mark bigger when pressed harder makes it smaller instead.");
        let more = pr::extra_routes(&brush, t.id);
        if more > 0 {
            ui.add_space(4.0);
            controls::tip(ui, s, &format!("And {more} more from the brush file, kept as they came."));
        }
        if r.from != "random" {
            ui.add_space(GAP);
            self.response_shape(ui, s, t, &r);
        }
    }

    /// The fold with the ready-made feels and the graph.
    fn response_shape(&mut self, ui: &mut Ui, s: Skin, t: &'static Target, r: &RouteView) {
        let title = if r.curve.is_some() { "Shape of the response (bent)" } else { "Shape of the response" };
        controls::fold(ui, s, ("px-dyn-shape", t.id), title, "Bend the line so a light press does more, or less, than a hard one.", |ui| {
            let now = r.points();
            let feels = pr::feels();
            let labels: Vec<&str> = feels.iter().map(|f| f.0).collect();
            let at = pr::feel_index(&now);
            let mut next: Option<Points> = None;
            if let Some(i) = controls::choice_rows(ui, s, ("px-dyn-feel", t.id), "Start from", &labels, at.unwrap_or(usize::MAX), true, 3) {
                next = Some(feels[i].2.clone());
            }
            ui.add_space(GAP);
            let (src, out) = (pr::source_words(&r.from).0.to_lowercase(), t.label.trim_end_matches(" follows").to_lowercase());
            if let Some(p) = curve_graph(ui, s, ("px-dyn-curve", t.id), &now) {
                next = Some(p);
            }
            ui.add_space(4.0);
            controls::tip(
                ui,
                s,
                &match at {
                    Some(i) => feels[i].1.to_string(),
                    None => format!("Your own shape. {} runs left to right; {out} goes up. Click the line to add a dot, double-click a dot to remove it.", capital(&src)),
                },
            );
            if let Some(p) = next {
                self.put_dynamics(|b| pr::with_curve(b, t.id, &p));
            }
        });
    }

    /// The taper switch and its four sliders.
    fn taper_rows(&mut self, ui: &mut Ui, s: Skin) {
        let taper = pr::taper_of(&self.state.borrow().brush);
        if controls::toggle(ui, s, "px-taper", "Thin to a point at the ends", taper.is_some(), true) {
            let v = if taper.is_some() { Value::Null } else { pr::default_taper() };
            self.state.borrow_mut().set_brush_fields(&[("taper", v)]);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "The line starts and ends in a point, whatever the pen is doing, so a mouse draws a tapered line too. The end is drawn when you let go.");
        let Some(t) = taper else { return };
        let widths = |v: f64| if v == 0.0 { "None".to_string() } else { format!("{} brush widths", fmt(v)) };
        let mut set = |me: &mut Self, key: &str, v: f64| {
            let mut st = me.state.borrow_mut();
            let next = pr::with_taper_field(&st.brush, key, v);
            st.set_brush_fields(&[("taper", next)]);
        };
        ui.add_space(GAP);
        let o = slider(ui, s, "px-taper-start", "Start taper", t.start * 10.0, &SliderSpec::new(0.0, 300.0), &widths(t.start), true);
        if let Some(v) = o.value {
            set(self, "start", v.round() / 10.0);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "How far the line runs before it is full width.");
        ui.add_space(GAP);
        let o = slider(ui, s, "px-taper-end", "End taper", t.end * 10.0, &SliderSpec::new(0.0, 300.0), &widths(t.end), true);
        if let Some(v) = o.value {
            set(self, "end", v.round() / 10.0);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "How far before its end the line begins to thin.");
        ui.add_space(GAP);
        let thin = (t.size * 100.0).round();
        let o = slider(ui, s, "px-taper-thin", "How thin the tip gets", thin, &SliderSpec::new(0.0, 100.0), &if thin >= 100.0 { "A point".to_string() } else { format!("{}% of the width", fmt(100.0 - thin)) }, true);
        if let Some(v) = o.value {
            set(self, "size", v.round() / 100.0);
        }
        ui.add_space(GAP);
        let faint = (t.opacity * 100.0).round();
        let o = slider(ui, s, "px-taper-faint", "How faint the tip gets", faint, &SliderSpec::new(0.0, 100.0), &if faint == 0.0 { "Not at all".to_string() } else { format!("down to {}%", fmt(100.0 - faint)) }, true);
        if let Some(v) = o.value {
            set(self, "opacity", v.round() / 100.0);
        }
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// The little graph: the response curve in a square, input left to right and effect upwards. Drag a dot; click the line to add one (up to
/// eight); drag a dot off the graph or double-click it to take it away; with the keyboard, Tab to a dot and use the arrow keys (Shift for
/// bigger steps) or Delete. Says the new points when they changed this frame.
pub fn curve_graph(ui: &mut Ui, s: Skin, id: impl std::hash::Hash + std::fmt::Debug, points: &[[f64; 2]]) -> Option<Points> {
    let id = Id::unique(id);
    let side = ui.available_width().clamp(90.0, 260.0);
    // The square, with a line of words under it saying which way the input runs.
    let (whole, _) = ui.allocate_exact_size(vec2(side, side + 18.0), Sense::hover());
    let rect = Rect::from_min_size(whole.min, vec2(side, side));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let inner = rect.shrink(PAD);
    let to_screen = |q: [f64; 2]| pos2(inner.left() + q[0] as f32 * inner.width(), inner.bottom() - q[1] as f32 * inner.height());
    let from_screen = |p: egui::Pos2| (((p.x - inner.left()) / inner.width()) as f64, 1.0 - ((p.y - inner.top()) / inner.height()) as f64);
    let mut cur: Points = points.to_vec();
    let mut changed = false;
    let drag_id = id.with("drag");
    let mut drag: Option<usize> = ui.ctx().data(|d| d.get_temp::<Option<usize>>(drag_id)).flatten();
    let pos = ui.input(|i| i.pointer.interact_pos());
    let (pressed, down, released) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released()));
    let hit = |cur: &Points, p: egui::Pos2| cur.iter().enumerate().map(|(i, q)| (i, to_screen(*q).distance(p))).filter(|(_, d)| *d <= REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
    // Where the button went down, not where the pointer is by now: a quick press and drag can arrive in one frame.
    let origin = ui.input(|i| i.pointer.press_origin());
    if pressed && (resp.hovered() || resp.is_pointer_button_down_on()) {
        if let Some(p) = origin.or(pos) {
            if let Some(i) = hit(&cur, p) {
                drag = Some(i);
            } else {
                let (x, y) = from_screen(p);
                if let Some((added, i)) = pr::add_point(&cur, x) {
                    cur = pr::move_point(&added, i, x, y);
                    drag = Some(i);
                    changed = true;
                }
            }
        }
    }
    let mut off = false;
    if let (Some(i), true, Some(p)) = (drag, down, pos) {
        let (x, y) = from_screen(p);
        let moved = pr::move_point(&cur, i, x, y);
        if moved != cur {
            cur = moved;
            changed = true;
        }
        off = i > 0 && i + 1 < cur.len() && !rect.expand(DROP_OUT).contains(p);
    }
    if released {
        if let Some(i) = drag.take() {
            if pos.is_some_and(|p| i > 0 && i + 1 < cur.len() && !rect.expand(DROP_OUT).contains(p)) {
                cur = pr::remove_point(&cur, i);
                changed = true;
            }
        }
    }
    if resp.double_clicked() {
        if let Some(i) = pos.and_then(|p| hit(&cur, p)) {
            let removed = pr::remove_point(&cur, i);
            if removed != cur {
                cur = removed;
                changed = true;
            }
        }
    }
    // The keyboard: each dot can be tabbed to.
    let mut focus: Option<usize> = None;
    let mut key_acts = Vec::new();
    for i in 0..cur.len() {
        let dot = Rect::from_center_size(to_screen(cur[i]), vec2(18.0, 18.0));
        let d = ui.interact(dot, id.with(("dot", i)), Sense::focusable_noninteractive());
        if d.has_focus() {
            focus = Some(i);
            ui.memory_mut(|m| m.set_focus_lock_filter(d.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            for (key, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, 1.0), (Key::ArrowDown, 0.0, -1.0)] {
                for (mods, big) in [(Modifiers::SHIFT, true), (Modifiers::NONE, false)] {
                    if ui.input_mut(|inp| inp.consume_key(mods, key)) {
                        key_acts.push((i, Some((dx * pr::key_step(big), dy * pr::key_step(big)))));
                    }
                }
            }
            for key in [Key::Delete, Key::Backspace] {
                if ui.input_mut(|inp| inp.consume_key(Modifiers::NONE, key)) {
                    key_acts.push((i, None));
                }
            }
        }
    }
    for (i, act) in key_acts {
        if i >= cur.len() {
            continue;
        }
        cur = match act {
            Some((dx, dy)) => pr::move_point(&cur, i, cur[i][0] + dx, cur[i][1] + dy),
            None => pr::remove_point(&cur, i),
        };
        changed = true;
    }
    ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));
    if resp.hovered() || drag.is_some() {
        let over = pos.is_some_and(|p| hit(&cur, p).is_some());
        ui.ctx().set_cursor_icon(if drag.is_some() { egui::CursorIcon::Grabbing } else if over { egui::CursorIcon::Grab } else { egui::CursorIcon::Crosshair });
    }

    // Drawing.
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let p = ui.painter();
    p.rect_filled(rect, rad, s.pal.panel_2);
    p.rect_stroke(rect, rad, Stroke::new(1.0, s.pal.line_soft), StrokeKind::Inside);
    p.rect_stroke(inner, 0.0, Stroke::new(1.0, with_alpha(s.pal.line, 0.8)), StrokeKind::Inside);
    for g in [0.25, 0.5, 0.75] {
        let (a, b) = (to_screen([g, 0.0]), to_screen([g, 1.0]));
        p.line_segment([a, b], Stroke::new(1.0, with_alpha(s.pal.line, 0.35)));
        let (a, b) = (to_screen([0.0, g]), to_screen([1.0, g]));
        p.line_segment([a, b], Stroke::new(1.0, with_alpha(s.pal.line, 0.35)));
    }
    p.line_segment([to_screen([0.0, 0.0]), to_screen([1.0, 1.0])], Stroke::new(1.0, with_alpha(s.pal.muted, 0.5)));
    let line: Vec<egui::Pos2> = (0..=64).map(|k| to_screen([k as f64 / 64.0, curve_at(&cur, k as f64 / 64.0)])).collect();
    p.add(Shape::line(line, Stroke::new(2.0, s.pal.sunny_deep)));
    for (i, q) in cur.iter().enumerate() {
        let c = to_screen(*q);
        let live = drag == Some(i);
        let fade = if live && off { 0.35 } else { 1.0 };
        p.circle_filled(c, if live { 7.0 } else { 5.5 }, with_alpha(s.pal.sunny_deep, fade));
        p.circle_stroke(c, if live { 7.0 } else { 5.5 }, Stroke::new(1.5, with_alpha(s.pal.panel_2, fade)));
        if focus == Some(i) {
            p.circle_stroke(c, 9.0, Stroke::new(2.0, s.pal.focus));
        }
    }
    // The two ends say which way the graph reads: the input runs from least to most.
    let small = font(s.look, 400, s.look.metrics().fs_small);
    let g = layout(p, "least", small.clone(), s.pal.faint);
    p.galley(pos2(inner.left(), rect.bottom() + 2.0), g, egui::Color32::PLACEHOLDER);
    let g = layout(p, "most", small, s.pal.faint);
    p.galley(pos2(inner.right() - g.size().x, rect.bottom() + 2.0), g, egui::Color32::PLACEHOLDER);
    (changed && cur != points).then_some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::theme::{Look, Palette, Themes};
    use egui::{Event, PointerButton, RawInput};

    thread_local! {
        static ORIGIN: std::cell::Cell<egui::Pos2> = const { std::cell::Cell::new(egui::Pos2::ZERO) };
    }

    fn pal() -> Palette {
        Palette::from_theme(&Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap()).list[0])
    }

    /// One frame of the graph with some input; says what it changed.
    fn frame(ctx: &egui::Context, events: Vec<Event>, pts: &Points) -> Option<Points> {
        let pal = pal();
        let skin = Skin::new(&pal, Look::Cosy);
        let mut out = None;
        let input = RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 600.0))), ..Default::default() };
        let mut shown = ctx.run_ui(input, |ui| {
            ORIGIN.with(|o| o.set(ui.cursor().min));
            out = curve_graph(ui, skin, ("test", "size"), pts);
        });
        shown.textures_delta.clear();
        out
    }

    fn key(k: Key, mods: Modifiers) -> Event {
        Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: mods }
    }

    fn focus_dot(ctx: &egui::Context, pts: &Points, i: usize) {
        frame(ctx, vec![], pts);
        ctx.memory_mut(|m| m.request_focus(Id::unique(("test", "size")).with(("dot", i))));
        frame(ctx, vec![], pts);
    }

    #[test]
    fn the_arrow_keys_move_a_dot_with_the_focus_and_shift_takes_bigger_steps() {
        let ctx = egui::Context::default();
        crate::app::shell::fonts::install(&ctx);
        let pts = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
        focus_dot(&ctx, &pts, 1);
        let up = frame(&ctx, vec![key(Key::ArrowUp, Modifiers::NONE)], &pts).expect("the dot moved");
        assert_eq!(up[1], [0.5, 0.52]);
        let right = frame(&ctx, vec![key(Key::ArrowRight, Modifiers::SHIFT)], &pts).expect("the dot moved");
        assert_eq!(right[1], [0.6, 0.5]);
        let left = frame(&ctx, vec![key(Key::ArrowLeft, Modifiers::NONE)], &pts).expect("the dot moved");
        assert_eq!(left[1], [0.48, 0.5]);
    }

    #[test]
    fn delete_takes_away_the_dot_with_the_focus_but_never_an_end() {
        let ctx = egui::Context::default();
        crate::app::shell::fonts::install(&ctx);
        let pts = vec![[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]];
        focus_dot(&ctx, &pts, 1);
        assert_eq!(frame(&ctx, vec![key(Key::Delete, Modifiers::NONE)], &pts), Some(pr::straight()));
        let ctx = egui::Context::default();
        focus_dot(&ctx, &pts, 0);
        assert_eq!(frame(&ctx, vec![key(Key::Delete, Modifiers::NONE)], &pts), None, "an end stays");
    }

    #[test]
    fn nothing_changes_while_nothing_is_touched() {
        let ctx = egui::Context::default();
        assert_eq!(frame(&ctx, vec![], &pr::straight()), None);
        assert_eq!(frame(&ctx, vec![], &pr::straight()), None);
    }

    #[test]
    fn a_click_on_the_line_adds_a_dot_there() {
        let ctx = egui::Context::default();
        crate::app::shell::fonts::install(&ctx);
        let pts = pr::straight();
        frame(&ctx, vec![], &pts);
        // The graph sits at the top left of the panel; click about a third of the way along it, on the line.
        let (origin, side) = (ORIGIN.with(|o| o.get()), 260.0_f32);
        let inner_w = side - 2.0 * PAD;
        let at = pos2(origin.x + PAD + inner_w * 0.3, origin.y + PAD + inner_w * 0.7);
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&ctx, vec![Event::PointerMoved(at)], &pts);
        let out = frame(&ctx, vec![press(true)], &pts).expect("a dot was added");
        assert_eq!(out.len(), 3);
        assert!((out[1][0] - 0.3).abs() < 0.03, "{out:?}");
        frame(&ctx, vec![press(false)], &out);
    }

    #[test]
    fn tab_reaches_each_dot_in_turn() {
        let ctx = egui::Context::default();
        crate::app::shell::fonts::install(&ctx);
        let pts = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
        frame(&ctx, vec![], &pts);
        let dots: Vec<Id> = (0..3).map(|i| Id::unique(("test", "size")).with(("dot", i))).collect();
        let mut seen = Vec::new();
        for _ in 0..6 {
            frame(&ctx, vec![key(Key::Tab, Modifiers::NONE)], &pts);
            let now = ctx.memory(|m| m.focused());
            if let Some(i) = dots.iter().position(|d| Some(*d) == now) {
                seen.push(i);
            }
        }
        assert!(seen.starts_with(&[0, 1, 2]), "{seen:?}");
    }
}
