//! The mouse and fingers, as samples: what the window's own pointer events say, for when no pen is in play. Every event of the frame
//! becomes a sample of its own (egui gives them all, in order), so a mouse stroke is as finely followed as the window allows.

use super::sample::{RawPen, Source, bits};

/// What the mouse buttons are as of the last event, between frames.
#[derive(Clone, Copy, Debug, Default)]
pub struct MouseState {
    pub buttons: u32,
    pub pos: Option<[f32; 2]>,
}

fn bit_of(b: egui::PointerButton) -> u32 {
    match b {
        egui::PointerButton::Primary => bits::LEFT,
        egui::PointerButton::Secondary => bits::RIGHT,
        egui::PointerButton::Middle => bits::MIDDLE,
        egui::PointerButton::Extra1 => 8,
        egui::PointerButton::Extra2 => 16,
    }
}

/// The mouse and touch samples in a frame's events. `t` is the frame's time (seconds); the events carry none of their own.
pub fn samples(events: &[egui::Event], t: f64, arrived: f64, state: &mut MouseState) -> Vec<RawPen> {
    let mut out = Vec::new();
    let mouse = |state: &MouseState, in_range: bool| RawPen { t, arrived, pos: state.pos, buttons: state.buttons, touching: state.buttons & bits::LEFT != 0, in_range, source: Source::Mouse, pressure: 0.0, ..Default::default() };
    for e in events {
        match e {
            egui::Event::PointerMoved(p) => {
                state.pos = Some([p.x, p.y]);
                out.push(mouse(state, true));
            }
            egui::Event::PointerButton { pos, button, pressed, .. } => {
                state.pos = Some([pos.x, pos.y]);
                if *pressed {
                    state.buttons |= bit_of(*button);
                } else {
                    state.buttons &= !bit_of(*button);
                }
                out.push(mouse(state, true));
            }
            // The pointer left, or the window lost focus (a screenshot tool or another window took the pointer): a press ends here, where the
            // pointer last was. The release may come to some other window, so a button still counted as held would only make the next move
            // carry on the line from this spot to wherever the pointer turns up.
            egui::Event::PointerGone | egui::Event::WindowFocused(false) => {
                if matches!(e, egui::Event::PointerGone) || state.buttons != 0 {
                    out.push(mouse(state, false));
                }
                state.buttons = 0;
                if matches!(e, egui::Event::PointerGone) {
                    state.pos = None;
                }
            }
            egui::Event::Touch { id, phase, pos, force, .. } => {
                let down = matches!(phase, egui::TouchPhase::Start | egui::TouchPhase::Move);
                out.push(RawPen {
                    t,
                    arrived,
                    pos: Some([pos.x, pos.y]),
                    pressure: force.unwrap_or(if down { 0.5 } else { 0.0 }).clamp(0.0, 1.0),
                    buttons: if down { bits::TIP } else { 0 },
                    touching: down,
                    // A cancelled touch is a finger that went away.
                    in_range: !matches!(phase, egui::TouchPhase::Cancel),
                    device: Some(id.0 as i64),
                    source: Source::Touch,
                    ..Default::default()
                });
            }
            _ => {}
        }
    }
    out
}

/// The pointer positions in a frame's events, oldest first: what a pen's samples with no position of their own are laid along.
pub fn pointer_path(events: &[egui::Event]) -> Vec<[f32; 2]> {
    events
        .iter()
        .filter_map(|e| match e {
            egui::Event::PointerMoved(p) => Some([p.x, p.y]),
            egui::Event::PointerButton { pos, .. } => Some([pos.x, pos.y]),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(x: f32, y: f32) -> egui::Event {
        egui::Event::PointerMoved(egui::pos2(x, y))
    }
    fn button(x: f32, y: f32, b: egui::PointerButton, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: egui::pos2(x, y), button: b, pressed, modifiers: Default::default() }
    }

    #[test]
    fn every_pointer_event_of_a_frame_is_a_sample_in_order() {
        let mut st = MouseState::default();
        let ev = [moved(1.0, 1.0), button(1.0, 1.0, egui::PointerButton::Primary, true), moved(2.0, 1.0), moved(3.0, 2.0), button(3.0, 2.0, egui::PointerButton::Primary, false)];
        let s = samples(&ev, 1.5, 9.0, &mut st);
        assert_eq!(s.len(), 5);
        assert_eq!(s.iter().map(|s| s.buttons).collect::<Vec<_>>(), vec![0, 1, 1, 1, 0]);
        assert_eq!(s.iter().map(|s| s.pos.unwrap()[0]).collect::<Vec<_>>(), vec![1.0, 1.0, 2.0, 3.0, 3.0]);
        assert!(s.iter().all(|s| s.source == Source::Mouse && s.arrived == 9.0));
        assert_eq!(st.buttons, 0);
    }

    #[test]
    fn a_button_held_between_frames_is_still_held() {
        let mut st = MouseState::default();
        samples(&[button(0.0, 0.0, egui::PointerButton::Secondary, true)], 0.0, 0.0, &mut st);
        let s = samples(&[moved(5.0, 5.0)], 0.0, 0.0, &mut st);
        assert_eq!(s[0].buttons, bits::RIGHT);
    }

    #[test]
    fn the_pointer_leaving_is_a_sample_that_says_so() {
        let mut st = MouseState::default();
        let s = samples(&[moved(1.0, 1.0), egui::Event::PointerGone], 0.0, 0.0, &mut st);
        assert!(s[0].in_range && !s[1].in_range);
    }

    #[test]
    fn a_window_that_loses_focus_lets_go_of_the_button_so_the_next_move_is_only_a_move() {
        let mut st = MouseState::default();
        let ev = [moved(1.0, 1.0), button(1.0, 1.0, egui::PointerButton::Primary, true), moved(5.0, 5.0), egui::Event::WindowFocused(false), moved(900.0, 700.0)];
        let s = samples(&ev, 0.0, 0.0, &mut st);
        // Press, move, then the loss says the pointer is gone, and the move after is a plain hover far away.
        assert_eq!(s.iter().map(|s| (s.in_range, s.buttons)).collect::<Vec<_>>(), vec![(true, 0), (true, 1), (true, 1), (false, 1), (true, 0)]);
        // With no button held, a lost focus says nothing at all.
        let s = samples(&[egui::Event::WindowFocused(false)], 0.0, 0.0, &mut st);
        assert!(s.is_empty());
    }

    #[test]
    fn a_pointer_that_left_with_a_button_held_does_not_come_back_pressed() {
        let mut st = MouseState::default();
        let s = samples(&[button(1.0, 1.0, egui::PointerButton::Primary, true), egui::Event::PointerGone, moved(300.0, 300.0)], 0.0, 0.0, &mut st);
        assert_eq!(s.last().map(|s| s.buttons), Some(0));
    }

    #[test]
    fn fingers_carry_their_force_and_their_number() {
        let mut st = MouseState::default();
        let t = |phase, force| egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(3), phase, pos: egui::pos2(4.0, 4.0), force };
        let s = samples(&[t(egui::TouchPhase::Start, Some(0.25)), t(egui::TouchPhase::Move, None), t(egui::TouchPhase::End, None), t(egui::TouchPhase::Cancel, None)], 0.0, 0.0, &mut st);
        assert_eq!(s[0].pressure, 0.25);
        assert_eq!(s[1].pressure, 0.5);
        assert!(s[0].touching && s[1].touching && !s[2].touching);
        assert!(s[2].in_range && !s[3].in_range);
        assert!(s.iter().all(|s| s.device == Some(3) && s.source == Source::Touch));
    }

    #[test]
    fn the_path_is_every_position_the_pointer_was_at() {
        let ev = [moved(1.0, 2.0), egui::Event::PointerGone, button(3.0, 4.0, egui::PointerButton::Primary, true)];
        assert_eq!(pointer_path(&ev), vec![[1.0, 2.0], [3.0, 4.0]]);
    }
}
