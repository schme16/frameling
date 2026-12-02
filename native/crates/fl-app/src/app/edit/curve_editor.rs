//! The easing as an editable graph (`src/symbols/CurveEditor.tsx`): time runs left to right, the move bottom (start) to top (end).
//! Dashed lines mark the start and end, and the range grows to show overshoot. Dragging a handle, or nudging it with the arrow keys,
//! makes it a custom curve: four numbers `[x1, y1, x2, y2]`, the same ones the document stores and the in-betweens play.
//!
//! The maths of the graph (where things sit, what a drag asks for, how far a key nudges) is plain functions at the top, held to today's
//! numbers in the tests; the drawing and the pointer come after.

use crate::app::controls::Skin;
use crate::app::shell::theme::font;
use egui::{pos2, vec2, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use fl_doc::ease::{bezier_for, ease};
use fl_doc::jv::num;
use serde_json::Value;

/// The graph's own size, in the units the pictures are drawn in (`W`, `H`, `pad`). It is scaled to the width on offer.
pub const W: f64 = 220.0;
pub const H: f64 = 128.0;
pub const PAD: f64 = 12.0;
/// The widest the graph is drawn (`.sy-curve` max-width).
pub const MAX_WIDTH: f32 = 260.0;
/// How far a handle may go up and down.
const LOW: f64 = -2.0;
const HIGH: f64 = 3.0;

/// The curve as four numbers: a preset's nearest bezier, or the custom curve itself.
pub fn handles_of(e: &Value) -> [f64; 4] {
    bezier_for(e)
}

/// What a round to two places gives in JavaScript (`Math.round(x * 100) / 100`: halves go up).
pub fn round2(x: f64) -> f64 {
    (x * 100.0 + 0.5).floor() / 100.0
}

/// The lowest and highest value the graph shows: room for the start and end lines and any overshoot, and the handles (`lo`, `hi`).
pub fn range_of(e: &Value) -> (f64, f64) {
    let h = handles_of(e);
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for i in 0..=60 {
        let v = ease(Some(e), i as f64 / 60.0);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    lo = lo.min(h[1]).min(h[3]);
    hi = hi.max(h[1]).max(h[3]);
    (lo - 0.08, hi + 0.08)
}

/// Where time `t` (0..1) and value `v` sit on the graph, in graph units (`sx`, `sy`).
pub fn to_graph(lo: f64, hi: f64, t: f64, v: f64) -> (f64, f64) {
    (PAD + t * (W - PAD * 2.0), PAD + ((hi - v) / (hi - lo)) * (H - PAD * 2.0))
}

/// Which time and value a spot on the graph (in graph units) stands for (`fromScreen`): the time kept inside 0..1.
pub fn from_graph(lo: f64, hi: f64, x: f64, y: f64) -> (f64, f64) {
    (((x - PAD) / (W - PAD * 2.0)).clamp(0.0, 1.0), hi - ((y - PAD) / (H - PAD * 2.0)) * (hi - lo))
}

/// The curve with one handle (0 is the start's, 1 the end's) dragged to a spot on the graph: kept in its limits, to two places.
pub fn drag_to(start: [f64; 4], which: usize, x: f64, y: f64, lo: f64, hi: f64) -> [f64; 4] {
    let (t, v) = from_graph(lo, hi, x, y);
    let v = round2(v.clamp(LOW, HIGH));
    let t = round2(t);
    let mut next = start;
    next[which * 2] = t;
    next[which * 2 + 1] = v;
    next
}

/// An arrow key on a handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nudge {
    Left,
    Right,
    Up,
    Down,
}

/// The curve with one handle nudged by an arrow key: 0.02 a press, 0.1 with Shift. Time stays in 0..1, the value in its limits.
pub fn nudge(h: [f64; 4], which: usize, key: Nudge, shift: bool) -> [f64; 4] {
    let d = if shift { 0.1 } else { 0.02 };
    let mut next = h;
    let i = which * 2;
    match key {
        Nudge::Left => next[i] = (next[i] - d).max(0.0),
        Nudge::Right => next[i] = (next[i] + d).min(1.0),
        Nudge::Up => next[i + 1] = (next[i + 1] + d).min(HIGH),
        Nudge::Down => next[i + 1] = (next[i + 1] - d).max(LOW),
    }
    next.map(round2)
}

/// The curve as the document stores it.
pub fn as_value(h: [f64; 4]) -> Value {
    Value::Array(h.iter().map(|x| num(*x)).collect())
}

/// What the graph asked for this frame.
pub enum CurveOut {
    /// A handle is being dragged: the new curve, and which drag it is (so one drag is one undo step).
    Drag(Value, u64),
    /// An arrow key moved a handle.
    Key(Value),
}

/// The range the graph holds still while a handle is being dragged, so the curve does not slide under the pointer.
#[derive(Clone, Copy)]
struct Held {
    lo: f64,
    hi: f64,
    drag: u64,
}

/// Draws the graph for `ease` and answers a drag or a key. Painted in the palette, so it reads in both themes.
pub fn curve_editor(ui: &mut Ui, sk: Skin, ease_now: &Value) -> Option<CurveOut> {
    let pal = sk.pal;
    let m = sk.look.metrics();
    let width = ui.available_width().min(MAX_WIDTH).max(80.0);
    let k = width / W as f32;
    // The height stays put whatever the width, so a scroll bar coming and going can't make the panel pulse.
    let ky = MAX_WIDTH / W as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, H as f32 * ky), Sense::hover());
    let at = |x: f64, y: f64| -> Pos2 { pos2(rect.left() + x as f32 * k, rect.top() + y as f32 * ky) };
    let held_id = Id::unique("sy-ease-held");
    let held: Option<Held> = ui.data(|d| d.get_temp(held_id));
    let handles = handles_of(ease_now);
    let (lo, hi) = match held {
        Some(h) => (h.lo, h.hi),
        None => range_of(ease_now),
    };
    let pt = |t: f64, v: f64| {
        let (x, y) = to_graph(lo, hi, t, v);
        at(x, y)
    };
    let p = ui.painter().clone();
    let radius = egui::CornerRadius::same(m.radius_small.round().clamp(0.0, 255.0) as u8);
    p.rect_filled(rect, radius, pal.panel_2);
    p.rect_stroke(rect, radius, Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    let p = p.with_clip_rect(rect);
    for v in [0.0, 1.0] {
        p.add(Shape::dashed_line(&[pt(0.0, v), pt(1.0, v)], Stroke::new(1.0, pal.line), 3.0 * k, 3.0 * k));
    }
    let small = font(sk.look, 400, 9.0 * k);
    let end = p.layout_no_wrap("end".to_string(), small.clone(), pal.faint);
    let top_right = pt(1.0, 1.0);
    p.galley(pos2(top_right.x - 2.0 * k - end.size().x, top_right.y - 4.0 * k - end.size().y), end, pal.faint);
    let start = p.layout_no_wrap("start".to_string(), small, pal.faint);
    let bottom_left = pt(0.0, 0.0);
    p.galley(pos2(bottom_left.x + 2.0 * k, bottom_left.y + 11.0 * k - start.size().y), start, pal.faint);
    let line: Vec<Pos2> = (0..=60)
        .map(|i| {
            let t = i as f64 / 60.0;
            pt(t, ease(Some(ease_now), t))
        })
        .collect();
    p.add(Shape::line(line, Stroke::new(2.5 * k, pal.grape)));
    p.line_segment([pt(0.0, 0.0), pt(handles[0], handles[1])], Stroke::new(1.0, pal.muted));
    p.line_segment([pt(1.0, 1.0), pt(handles[2], handles[3])], Stroke::new(1.0, pal.muted));

    let mut out = None;
    let labels = ["Start of the curve", "End of the curve"];
    let tips = ["Drag to shape how it starts", "Drag to shape how it stops"];
    for which in 0..2usize {
        let c = pt(handles[which * 2], handles[which * 2 + 1]);
        let hit = Rect::from_center_size(c, vec2(18.0 * k.max(1.0), 18.0 * k.max(1.0)));
        let id = Id::unique(("sy-ease-handle", which));
        let resp = ui.interact(hit, id, Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, labels[which]));
        let resp = resp.on_hover_text(tips[which]);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        if resp.drag_started() {
            let n = ui.data_mut(|d| {
                let n: &mut u64 = d.get_temp_mut_or_default(Id::unique("sy-ease-drags"));
                *n += 1;
                *n
            });
            ui.data_mut(|d| d.insert_temp(held_id, Held { lo, hi, drag: n }));
        }
        if resp.dragged() {
            if let (Some(pos), Some(h)) = (resp.interact_pointer_pos(), ui.data(|d| d.get_temp::<Held>(held_id))) {
                let (gx, gy) = (((pos.x - rect.left()) / k) as f64, ((pos.y - rect.top()) / ky) as f64);
                out = Some(CurveOut::Drag(as_value(drag_to(handles, which, gx, gy, h.lo, h.hi)), h.drag));
            }
        }
        if resp.drag_stopped() {
            ui.data_mut(|d| d.remove::<Held>(held_id));
        }
        // Arrow keys nudge the focused handle, so the curve works without a mouse too.
        if resp.has_focus() {
            ui.memory_mut(|mem| {
                mem.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() });
            });
            let shift = ui.input(|i| i.modifiers.shift);
            let keys = ui.input(|i| {
                let mut v = Vec::new();
                for (key, n) in [(egui::Key::ArrowLeft, Nudge::Left), (egui::Key::ArrowRight, Nudge::Right), (egui::Key::ArrowUp, Nudge::Up), (egui::Key::ArrowDown, Nudge::Down)] {
                    for _ in 0..i.num_presses(key) {
                        v.push(n);
                    }
                }
                v
            });
            if !keys.is_empty() {
                let mut h = handles;
                for n in keys {
                    h = nudge(h, which, n, shift);
                }
                out = Some(CurveOut::Key(as_value(h)));
            }
        }
        let (fill, edge, w) = (pal.sunny, if resp.has_focus() { pal.focus } else { pal.text }, if resp.has_focus() { 3.0 } else { 1.5 });
        p.circle(c, 6.0 * k, fill, Stroke::new(w * k, edge));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} vs {b}");
    }

    #[test]
    fn range_matches_todays_editor() {
        // Worked out with today's `CurveEditor.tsx` over the same curves.
        for (e, lo, hi) in [
            (json!("linear"), -0.08, 1.08),
            (json!("easeInOut"), -0.08, 1.08),
            (json!("backOut"), -0.08, 1.355),
            (json!("elasticOut"), -0.08, 1.68),
            (json!("bounceOut"), -0.08, 1.38),
            (json!([0.3, 1.6, 0.7, -0.4]), -0.48, 1.68),
            (json!([0.5, -2, 0.5, 3]), -2.08, 3.08),
        ] {
            let (a, b) = range_of(&e);
            close(a, lo);
            close(b, hi);
        }
    }

    #[test]
    fn graph_and_pointer_agree() {
        let (lo, hi) = (-0.08, 1.08);
        for (t, v) in [(0.0, 0.0), (1.0, 1.0), (0.37, 0.62), (0.9, -0.05)] {
            let (x, y) = to_graph(lo, hi, t, v);
            let (t2, v2) = from_graph(lo, hi, x, y);
            close(t, t2);
            close(v, v2);
        }
        // The start sits at the left padding and the end at the right one.
        close(to_graph(lo, hi, 0.0, 0.0).0, PAD);
        close(to_graph(lo, hi, 1.0, 0.0).0, W - PAD);
        // Time never leaves 0..1 however far the pointer goes.
        assert_eq!(from_graph(lo, hi, -50.0, 10.0).0, 0.0);
        assert_eq!(from_graph(lo, hi, 900.0, 10.0).0, 1.0);
    }

    #[test]
    fn a_drag_moves_one_handle_and_keeps_the_limits() {
        let start = [0.25, 0.1, 0.25, 1.0];
        let (lo, hi) = range_of(&json!(start));
        let (x, y) = to_graph(lo, hi, 0.5, 0.5);
        assert_eq!(drag_to(start, 0, x, y, lo, hi), [0.5, 0.5, 0.25, 1.0]);
        assert_eq!(drag_to(start, 1, x, y, lo, hi), [0.25, 0.1, 0.5, 0.5]);
        // Far above and below: the value stops at 3 and -2, time at 0 and 1.
        assert_eq!(drag_to(start, 0, -999.0, -999.0, lo, hi), [0.0, 3.0, 0.25, 1.0]);
        assert_eq!(drag_to(start, 1, 999.0, 999.0, lo, hi), [0.25, 0.1, 1.0, -2.0]);
    }

    #[test]
    fn rounds_the_way_javascript_does() {
        close(round2(0.125), 0.13);
        close(round2(-0.125), -0.12);
        close(round2(0.333333), 0.33);
        close(round2(1.0), 1.0);
    }

    #[test]
    fn keys_nudge_by_a_little_or_a_lot() {
        let h = [0.42, 0.0, 0.58, 1.0];
        assert_eq!(nudge(h, 0, Nudge::Right, false), [0.44, 0.0, 0.58, 1.0]);
        assert_eq!(nudge(h, 0, Nudge::Left, true), [0.32, 0.0, 0.58, 1.0]);
        assert_eq!(nudge(h, 1, Nudge::Up, false), [0.42, 0.0, 0.58, 1.02]);
        assert_eq!(nudge(h, 1, Nudge::Down, true), [0.42, 0.0, 0.58, 0.9]);
        // Stops at the ends.
        assert_eq!(nudge([0.01, 0.0, 0.99, 3.0], 0, Nudge::Left, false)[0], 0.0);
        assert_eq!(nudge([0.01, 0.0, 0.99, 3.0], 1, Nudge::Right, true)[2], 1.0);
        assert_eq!(nudge([0.0, 0.0, 1.0, 3.0], 1, Nudge::Up, false)[3], 3.0);
        assert_eq!(nudge([0.0, -2.0, 1.0, 1.0], 0, Nudge::Down, false)[1], -2.0);
    }

    #[test]
    fn a_preset_starts_a_drag_from_its_nearest_curve() {
        assert_eq!(handles_of(&json!("easeInOut")), [0.42, 0.0, 0.58, 1.0]);
        assert_eq!(handles_of(&json!("backOut")), [0.175, 0.885, 0.32, 1.275]);
        // A curve already custom is itself.
        assert_eq!(handles_of(&json!([0.1, 0.2, 0.3, 0.4])), [0.1, 0.2, 0.3, 0.4]);
    }

    #[test]
    fn the_curve_is_stored_as_four_plain_numbers() {
        assert_eq!(as_value([0.5, 0.0, 0.25, 1.0]), json!([0.5, 0, 0.25, 1]));
        assert!(fl_doc::ease::is_easing(&as_value([0.3, 1.6, 0.7, -0.4])));
    }

    #[test]
    fn a_dragged_curve_plays_like_todays() {
        // Today's `ease(curve, t)` for these times, from `src/core/ease.ts`.
        for (curve, want) in [
            ([0.3, 1.6, 0.7, -0.4], [0.3999783072165386, 0.6404943045136384, 0.5750000000000002, 0.47472841860358245, 0.6576034774968192]),
            ([0.5, -2.0, 0.5, 3.0], [-0.32688849503880885, -0.4705372848827191, 0.5, 1.470537284882719, 1.32688849503881]),
        ] {
            let e = as_value(curve);
            for (t, w) in [0.1, 0.25, 0.5, 0.75, 0.9].into_iter().zip(want) {
                assert!((ease(Some(&e), t) - w).abs() < 1e-9, "{curve:?} at {t}");
            }
        }
    }
}
