//! Preferences > Diagnostics > Mouse wheel (`src/tablet/check/WheelCheck.tsx`): what your mouse wheel actually reports, and what the
//! canvas would do with it. Scroll over the box and it shows the reading and the zoom that comes of it, from the same calls the canvas
//! makes (`app/canvas/wheel.rs`), so this can never drift from the real thing. The last few events are kept, so a wheel that sends many
//! small events shows as a run of small ones.

use egui::{pos2, vec2, Align2, Color32, Event, MouseWheelUnit, Sense};

use super::canvas_link::CanvasSettings;
use super::page::PageCx;
use super::widgets::cr;
use crate::app::canvas::view::{js_round, wheel_zoom_factor, WheelKind, ZoomStep};
use crate::app::canvas::wheel::{is_unusual_notch, wheel_intent, zoom_step, NotchLearner, WheelEventLike, WheelIntent, WheelLike, WheelStream, DEFAULT_NOTCH};
use crate::app::shell::theme::font;

/// How many events the readout keeps.
pub const KEEP: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub delta_y: f64,
    pub delta_mode: u8,
    pub ctrl: bool,
    /// Whether the canvas zooms for it, or slides the page (the wheel set to scroll, no Ctrl).
    pub zooms: bool,
    /// The step size the canvas gave it: Ctrl, Alt and Shift change this, never what the mouse says.
    pub step: ZoomStep,
    /// How many pixels this wheel says for one notch, as learned.
    pub notch: f64,
    pub kind: WheelKind,
    /// How much the canvas would zoom for it.
    pub factor: f64,
    /// Events in the last quarter second: a high-resolution wheel sends a burst where an ordinary one sends one.
    pub burst: usize,
}

#[derive(Clone)]
struct State {
    stream: WheelStream,
    seen: Vec<Reading>,
    /// Where the box was drawn last frame, so the wheel over it can be taken before the page's own scrolling gets it.
    at: Option<egui::Rect>,
}

impl Default for State {
    fn default() -> State {
        State { stream: WheelStream::new(NotchLearner::new(DEFAULT_NOTCH)), seen: Vec::new(), at: None }
    }
}

fn memo() -> egui::Id {
    egui::Id::unique("diagnostics-wheel-check")
}

/// Takes the wheel over the box before the page scrolls with it (the page's scroll area reads it first, so the box would otherwise
/// slide away from under the pointer). Called by the window, before it draws the page, while Diagnostics is showing.
pub fn claim(ctx: &egui::Context, s: &CanvasSettings) {
    let mut st: State = ctx.data_mut(|d| d.get_temp(memo())).unwrap_or_default();
    let (Some(at), Some(pos)) = (st.at, ctx.input(|i| i.pointer.latest_pos())) else { return };
    if !at.contains(pos) {
        return;
    }
    let (events, now) = ctx.input(|i| (i.events.clone(), i.time * 1000.0));
    let mut took = false;
    for e in events {
        if let Event::MouseWheel { unit, delta, modifiers, .. } = e {
            // The web's wheel says positive going down, a notch is 100 pixels there and egui counts a notch as a line.
            let (dy, mode) = match unit {
                MouseWheelUnit::Line => (-delta.y as f64 * 100.0, 0),
                MouseWheelUnit::Page => (-delta.y as f64, 2),
                MouseWheelUnit::Point => (-delta.y as f64, 0),
            };
            if dy != 0.0 {
                let rd = read(&mut st, dy, mode, modifiers, now, s);
                st.seen.insert(0, rd);
                st.seen.truncate(KEEP);
                took = true;
            }
        }
    }
    if took {
        ctx.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        ctx.data_mut(|d| d.insert_temp(memo(), st));
        ctx.request_repaint();
    }
}

const MODE_WORDS: [&str; 3] = ["pixels", "lines", "pages"];

pub fn mode_words(mode: u8) -> String {
    MODE_WORDS.get(mode as usize).map(|s| s.to_string()).unwrap_or_else(|| format!("mode {mode}"))
}

/// "+25%" or "-20%": how much a zoom factor changes the zoom.
pub fn percent(f: f64) -> String {
    format!("{}{}%", if f >= 1.0 { '+' } else { '-' }, js_round((f - 1.0).abs() * 100.0))
}

/// How the canvas reads it, in words.
pub fn says(r: &Reading, s: &CanvasSettings) -> String {
    if !r.zooms {
        return "nothing, it slides the page (hold Ctrl to zoom)".into();
    }
    let speed = s.zoom_speed.scale();
    let notch = |ctrl: bool| {
        let hand = WheelLike { ctrl, ..Default::default() };
        wheel_zoom_factor(-r.notch, 0, zoom_step(&hand, s.wheel_mode, s.wheel_ctrl), r.kind, 1.0, speed, r.notch)
    };
    if r.kind == WheelKind::Pinch {
        format!("{} for this pinch event", percent(r.factor))
    } else {
        format!("{} a notch ({} with Ctrl held)", percent(notch(false)), percent(notch(true)))
    }
}

/// What Ctrl did, in words: it never changes what the mouse says.
pub fn ctrl_words(r: &Reading) -> &'static str {
    if !r.ctrl {
        "No"
    } else if r.step == ZoomStep::Coarse {
        "Yes: the mouse says the same, but Frameling takes a bigger step"
    } else {
        "Yes: the mouse says the same, and Frameling zooms the same"
    }
}

/// One wheel event, read the way the canvas reads it. `dy` is the web's way round (positive is down).
fn read(st: &mut State, dy: f64, mode: u8, m: egui::Modifiers, now_ms: f64, s: &CanvasSettings) -> Reading {
    let e = WheelLike { delta_x: 0.0, delta_y: dy, delta_mode: mode, ctrl: m.ctrl, meta: m.mac_cmd, shift: m.shift, alt: m.alt };
    let intent = wheel_intent(&e, s.wheel_mode, s.wheel_ctrl);
    let (zooms, step) = match intent {
        WheelIntent::Zoom { step, .. } => (true, step),
        WheelIntent::Pan { .. } => (false, ZoomStep::Normal),
    };
    let ev = WheelEventLike { delta_y: dy, delta_mode: mode, ctrl: m.ctrl, meta: m.mac_cmd };
    let r = st.stream.read(&ev, now_ms, step, 1.0, s.zoom_speed.scale());
    Reading { delta_y: dy, delta_mode: mode, ctrl: m.ctrl || m.mac_cmd, zooms, step, notch: r.notch, kind: r.kind, factor: r.factor, burst: r.burst }
}

/// The section: its words, the box to scroll over, the reading and the history.
pub fn show(pc: &mut PageCx, s: &CanvasSettings) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    pc.intro("Zoom feeling too fast or too slow? Scroll over the box and it shows what your mouse told Frameling, and what the canvas does with it.");
    let mut st: State = pc.ui.ctx().data_mut(|d| d.get_temp(memo())).unwrap_or_default();
    let width = pc.ui.available_width().min(640.0);
    let rows = if st.seen.is_empty() { 0 } else { 7 };
    let h = if rows == 0 { 90.0 } else { 14.0 + rows as f32 * (m.fs_small + 7.0) + 8.0 };
    let (r, _) = pc.ui.allocate_exact_size(vec2(width, h), Sense::hover());
    st.at = Some(r);
    pc.ui.painter().rect_filled(r, cr(m.radius_small), pal.panel_2);
    let dashed = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    pc.ui.painter().extend(egui::Shape::dashed_line(&dashed, egui::Stroke::new(1.0, pal.line), 4.0, 3.0));
    match st.seen.first() {
        None => {
            pc.ui.painter().text(r.center(), Align2::CENTER_CENTER, "Scroll here", font(look, 600, m.fs), pal.faint);
        }
        Some(last) => {
            let notch_words = if is_unusual_notch(last.notch) { format!("{} pixels (the usual is {})", last.notch, DEFAULT_NOTCH) } else { format!("{} pixels", last.notch) };
            let lines: [(&str, String); 7] = [
                ("Your last scroll says", format!("{:.1} {}", last.delta_y, mode_words(last.delta_mode))),
                ("Ctrl held", ctrl_words(last).to_string()),
                ("Your screen scaling", "1".to_string()),
                ("Frameling takes a notch to be", notch_words),
                ("Events in a quarter second", last.burst.to_string()),
                ("Frameling counts it as", if last.kind == WheelKind::Pinch { "a trackpad pinch" } else { "a mouse wheel" }.to_string()),
                ("So the canvas zooms", says(last, s)),
            ];
            for (i, (k, v)) in lines.iter().enumerate() {
                let y = r.top() + 14.0 + i as f32 * (m.fs_small + 7.0);
                pc.ui.painter().text(pos2(r.left() + 14.0, y), Align2::LEFT_TOP, k, font(look, 600, m.fs_small), pal.muted);
                pc.ui.painter().text(pos2(r.left() + 230.0, y), Align2::LEFT_TOP, v, font(look, 600, m.fs_small), pal.text);
            }
        }
    }
    if let Some(last) = st.seen.first().filter(|l| is_unusual_notch(l.notch)) {
        let n = last.notch;
        let note = format!("Your wheel is not the usual kind. Most say {DEFAULT_NOTCH} pixels a notch and yours says {n}, so Frameling counts {n} as one notch and zooms the same quarter for it as for any other mouse.");
        pc.ui.add_space(6.0);
        small(pc, &note, width);
    }
    if st.seen.len() > 1 {
        pc.ui.add_space(6.0);
        let (hr, _) = pc.ui.allocate_exact_size(vec2(width, (m.fs_small + 6.0) * (st.seen.len() as f32 + 1.0)), Sense::hover());
        let cols = [0.0, 190.0, 280.0, 380.0, 480.0];
        let head = ["Says", "Step", "Scaling", "Counted as", "Zoom"];
        for (c, t) in head.iter().enumerate() {
            pc.ui.painter().text(pos2(hr.left() + cols[c], hr.top()), Align2::LEFT_TOP, t, font(look, 700, m.fs_small), pal.muted);
        }
        for (i, rd) in st.seen.iter().enumerate() {
            let y = hr.top() + (i as f32 + 1.0) * (m.fs_small + 6.0);
            let cells = [
                format!("{:.1} {}{}", rd.delta_y, mode_words(rd.delta_mode), if rd.ctrl { " (Ctrl)" } else { "" }),
                if rd.zooms { rd.step.name().to_string() } else { "slides".into() },
                "1".into(),
                if rd.kind == WheelKind::Pinch { "pinch" } else { "wheel" }.into(),
                if rd.zooms { percent(rd.factor) } else { "none".into() },
            ];
            for (c, t) in cells.iter().enumerate() {
                pc.ui.painter().text(pos2(hr.left() + cols[c], y), Align2::LEFT_TOP, t, font(look, 400, m.fs_small), Color32::from(pal.text));
            }
        }
    }
    pc.ui.add_space(8.0);
    small(pc, "A plain mouse usually says 100 pixels a notch and one event at a time. Frameling watches your wheel and works out what one notch says on it, so a notch zooms about a quarter whichever mouse you have. Many small events in a burst means a high-resolution wheel, and those add up by how far the wheel turned in all. Ctrl never changes what the mouse says, only the size of the step (see Ctrl with the wheel). If it still feels too fast or too slow, change Wheel zoom speed in Preferences > Behaviour.", width);
    pc.ui.ctx().data_mut(|d| d.insert_temp(memo(), st));
}

fn small(pc: &mut PageCx, text: &str, width: f32) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let g = pc.ui.painter().layout(text.to_string(), font(look, 400, m.fs_small), pal.muted, width);
    let (r, _) = pc.ui.allocate_exact_size(g.size(), Sense::hover());
    pc.ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::wheel::{WheelCtrl, WheelMode};

    fn settings() -> CanvasSettings {
        CanvasSettings { wheel_mode: WheelMode::Zoom, wheel_ctrl: WheelCtrl::Same, zoom_speed: crate::app::canvas::wheel::ZoomSpeed::Normal, space_tap_plays: true }
    }

    #[test]
    fn a_plain_notch_is_about_a_quarter_either_way() {
        let s = settings();
        let mut st = State::default();
        let r = read(&mut st, -100.0, 0, egui::Modifiers::NONE, 0.0, &s);
        assert!(r.zooms && r.kind == WheelKind::Wheel);
        assert_eq!(says(&r, &s), "+25% a notch (+25% with Ctrl held)");
        assert_eq!(percent(0.8), "-20%");
        assert_eq!(percent(1.25), "+25%");
    }

    #[test]
    fn with_the_wheel_set_to_scroll_it_slides_unless_ctrl_is_held() {
        let mut s = settings();
        s.wheel_mode = WheelMode::Scroll;
        let mut st = State::default();
        let r = read(&mut st, 100.0, 0, egui::Modifiers::NONE, 0.0, &s);
        assert!(!r.zooms);
        assert_eq!(says(&r, &s), "nothing, it slides the page (hold Ctrl to zoom)");
        let r = read(&mut st, 100.0, 0, egui::Modifiers::CTRL, 1000.0, &s);
        assert!(r.zooms && r.ctrl);
        assert_eq!(ctrl_words(&r), "Yes: the mouse says the same, and Frameling zooms the same");
    }

    #[test]
    fn ctrl_with_the_bigger_choice_takes_a_bigger_step_and_says_so() {
        let mut s = settings();
        s.wheel_ctrl = WheelCtrl::Bigger;
        let mut st = State::default();
        let r = read(&mut st, 100.0, 0, egui::Modifiers::CTRL, 0.0, &s);
        assert_eq!(r.step, ZoomStep::Coarse);
        assert_eq!(ctrl_words(&r), "Yes: the mouse says the same, but Frameling takes a bigger step");
        assert_eq!(ctrl_words(&Reading { ctrl: false, ..r }), "No");
    }

    #[test]
    fn the_units_are_named_and_an_odd_one_says_so() {
        assert_eq!(mode_words(0), "pixels");
        assert_eq!(mode_words(2), "pages");
        assert_eq!(mode_words(7), "mode 7");
    }
}
