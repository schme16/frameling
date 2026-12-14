//! The pen check as a walk: one step at a time, in order, and it only moves when the person says so. This is the plain logic of it (which
//! step is on, which are done or skipped, what a button step has heard and whether it is waiting to be told "yes, that's it"), with
//! no window in it, so it is tested with made-up presses. The window (`pen_check.rs`) feeds it and draws it.
//!
//! The two button steps are the part that was missing. A pen button may come as the pen's own button, or as a key, a key combination,
//! a mouse button or a tablet button, depending on the tablet's driver. The step takes the pen's own button as it is. Anything else it
//! hears is put to the person ("Heard Ctrl+Z. Is that this button?") and only kept when they say yes, so a stray key never counts.

use fl_pen::settings::PenSettings;

use super::pen_check::{Step, STEPS};
use crate::app::pen::sample::bits;
use crate::app::tablet::trigger::Trigger;

/// How a pen button reached Frameling.
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    /// The pen's own button, as the bit it came in (`bits::BARREL1` or `bits::BARREL2`).
    Pen(u32),
    /// A key, a mouse button or a tablet button: the pen settings keep it, so the pen path can treat it as the button.
    Other(Trigger),
}

/// What a button step heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard<'a> {
    Pen(u32),
    Other(&'a Trigger),
}

/// What the step did with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// It was the pen's own button: the step is done.
    Taken,
    /// Something else: waiting for "Use it" or "Try again".
    Candidate,
    /// The same button as the step before: not the one asked for.
    SameAgain,
    /// Not for this step.
    Ignored,
}

/// Where a move left the walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// On the next step.
    On,
    /// That was the last step: the summary is next.
    Finished,
    /// It could not move (the step is not done, or there is no step before).
    Stayed,
}

#[derive(Clone, Debug, Default)]
pub struct Walk {
    pub step: usize,
    pub done: Vec<Step>,
    pub skipped: Vec<Step>,
    /// How the first and second button came, once heard.
    pub sent: [Option<Sent>; 2],
    /// Something that is not the pen's own button was heard: waiting for the person to say whether it is this button.
    pub candidate: Option<Trigger>,
    /// The step heard the button it already has from the step before.
    pub same_again: bool,
}

/// Which of the two buttons a step is for.
pub fn button_slot(step: Step) -> Option<usize> {
    match step {
        Step::Barrel1 => Some(0),
        Step::Barrel2 => Some(1),
        _ => None,
    }
}

/// Whether a trigger can be a pen button at all. The keys that move round a window, and the scrolls, cannot.
pub fn can_be_button(t: &Trigger) -> bool {
    match t {
        Trigger::Scroll(_) => false,
        Trigger::Key(k) => !matches!(k.as_str(), "Escape" | "Tab" | "Enter"),
        _ => true,
    }
}

impl Walk {
    pub fn new() -> Walk {
        Walk::default()
    }

    pub fn current(&self) -> Step {
        STEPS[self.step.min(STEPS.len() - 1)]
    }

    pub fn is_done(&self, s: Step) -> bool {
        self.done.contains(&s)
    }

    pub fn is_skipped(&self, s: Step) -> bool {
        self.skipped.contains(&s)
    }

    /// The step in hand is finished with, one way or the other, so Next may be pressed.
    pub fn can_next(&self) -> bool {
        let c = self.current();
        self.is_done(c) || self.is_skipped(c)
    }

    /// The step has been seen to be done.
    pub fn finish_step(&mut self, s: Step) {
        self.skipped.retain(|x| *x != s);
        if !self.done.contains(&s) {
            self.done.push(s);
        }
    }

    fn leave_step(&mut self) {
        self.candidate = None;
        self.same_again = false;
    }

    fn advance(&mut self) -> Moved {
        self.leave_step();
        if self.step + 1 >= STEPS.len() {
            Moved::Finished
        } else {
            self.step += 1;
            Moved::On
        }
    }

    /// Next: only when the step in hand is done or was skipped.
    pub fn next(&mut self) -> Moved {
        if !self.can_next() {
            return Moved::Stayed;
        }
        self.advance()
    }

    /// "My pen doesn't have this" or Skip: the step is left, marked as skipped, and the next one starts. A button step that was heard
    /// lets go of what it heard.
    pub fn skip(&mut self) -> Moved {
        let c = self.current();
        self.done.retain(|x| *x != c);
        if !self.skipped.contains(&c) {
            self.skipped.push(c);
        }
        if let Some(i) = button_slot(c) {
            self.sent[i] = None;
        }
        self.advance()
    }

    /// Back to the step before. What it had is kept, so Next goes forward again.
    pub fn back(&mut self) -> Moved {
        if self.step == 0 {
            return Moved::Stayed;
        }
        self.leave_step();
        self.step -= 1;
        Moved::On
    }

    /// A press heard while a button step is on.
    pub fn hear(&mut self, h: Heard) -> Reply {
        let c = self.current();
        let Some(i) = button_slot(c) else { return Reply::Ignored };
        if self.is_done(c) {
            return Reply::Ignored;
        }
        match h {
            Heard::Pen(bit) => {
                // The same button again is not the other one.
                if i == 1 && self.sent[0] == Some(Sent::Pen(bit)) {
                    self.same_again = true;
                    return Reply::SameAgain;
                }
                self.sent[i] = Some(Sent::Pen(bit));
                self.candidate = None;
                self.same_again = false;
                self.finish_step(c);
                Reply::Taken
            }
            Heard::Other(t) => {
                if !can_be_button(t) {
                    return Reply::Ignored;
                }
                if i == 1 && self.sent[0] == Some(Sent::Other(t.clone())) {
                    self.same_again = true;
                    return Reply::SameAgain;
                }
                self.candidate = Some(t.clone());
                self.same_again = false;
                Reply::Candidate
            }
        }
    }

    /// "Use it": the thing that was heard is this button.
    pub fn use_candidate(&mut self) -> bool {
        let c = self.current();
        let (Some(i), Some(t)) = (button_slot(c), self.candidate.take()) else { return false };
        self.sent[i] = Some(Sent::Other(t));
        self.same_again = false;
        self.finish_step(c);
        true
    }

    /// "Try again": forget what the step heard, and wait for the press again.
    pub fn try_again(&mut self) {
        let c = self.current();
        if let Some(i) = button_slot(c) {
            self.sent[i] = None;
            self.done.retain(|x| *x != c);
        }
        self.leave_step();
    }

    /// How a button reached Frameling, in words for the summary. None: not heard (skipped, or no such button).
    pub fn sent_words(&self, i: usize) -> Option<String> {
        match self.sent.get(i)?.as_ref()? {
            Sent::Pen(_) => Some("the pen's own button".into()),
            Sent::Other(t) => Some(t.words()),
        }
    }

    /// Puts what the walk found into the pen settings: the keys and buttons that are really pen buttons, and the buttons the wrong way
    /// round. A button the walk did not hear (skipped, or never reached) leaves the settings as they were.
    pub fn apply(&self, s: &mut PenSettings) {
        for (i, slot) in [&mut s.learned.button1, &mut s.learned.button2].into_iter().enumerate() {
            match &self.sent[i] {
                Some(Sent::Pen(_)) => *slot = None,
                Some(Sent::Other(t)) => *slot = Some(t.to_text()),
                None => {}
            }
        }
        // Which of the pen's own bits is the button nearest the tip: the tablet says, and the settings follow it.
        let own = |i: usize| match &self.sent[i] {
            Some(Sent::Pen(b)) => Some(*b),
            _ => None,
        };
        if let Some(b) = own(0) {
            s.pen.swap_buttons = b == bits::BARREL2;
        } else if let Some(b) = own(1) {
            s.pen.swap_buttons = b == bits::BARREL1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(step: Step) -> Walk {
        Walk { step: STEPS.iter().position(|s| *s == step).unwrap(), ..Walk::new() }
    }
    fn key(k: &str) -> Trigger {
        Trigger::Key(k.into())
    }

    #[test]
    fn it_only_moves_on_when_the_step_is_done_or_skipped() {
        let mut w = Walk::new();
        assert_eq!(w.next(), Moved::Stayed, "nothing heard yet");
        assert_eq!(w.step, 0);
        w.finish_step(Step::Hover);
        assert_eq!(w.next(), Moved::On);
        assert_eq!(w.current(), Step::Pressure);
        assert_eq!(w.next(), Moved::Stayed);
    }

    #[test]
    fn skip_marks_the_step_and_starts_the_next() {
        let mut w = at(Step::Twist);
        assert_eq!(w.skip(), Moved::On);
        assert_eq!((w.current(), w.skipped.clone()), (Step::Eraser, vec![Step::Twist]));
        // Back to it: it is settled, so Next goes forward without doing it.
        w.back();
        assert_eq!(w.current(), Step::Twist);
        assert!(w.can_next());
        // Doing it after all takes it off the skipped list.
        w.finish_step(Step::Twist);
        assert!(w.skipped.is_empty() && w.is_done(Step::Twist));
    }

    #[test]
    fn back_stops_at_the_first_step_and_keeps_what_a_step_had() {
        let mut w = Walk::new();
        assert_eq!(w.back(), Moved::Stayed);
        w.finish_step(Step::Hover);
        w.next();
        assert_eq!(w.back(), Moved::On);
        assert!(w.is_done(Step::Hover) && w.can_next());
    }

    #[test]
    fn the_last_step_finishes_the_walk() {
        let mut w = at(Step::Keys);
        assert_eq!(w.skip(), Moved::Finished);
        let mut w = at(Step::Keys);
        w.finish_step(Step::Keys);
        assert_eq!(w.next(), Moved::Finished);
    }

    #[test]
    fn the_pens_own_button_is_taken_at_once() {
        let mut w = at(Step::Barrel1);
        assert_eq!(w.hear(Heard::Pen(bits::BARREL1)), Reply::Taken);
        assert!(w.is_done(Step::Barrel1) && w.can_next());
        assert_eq!(w.sent_words(0).as_deref(), Some("the pen's own button"));
    }

    #[test]
    fn anything_else_is_asked_about_and_only_kept_when_the_person_says_yes() {
        let mut w = at(Step::Barrel2);
        assert_eq!(w.hear(Heard::Other(&key("Ctrl+Alt+Z"))), Reply::Candidate);
        assert_eq!(w.candidate, Some(key("Ctrl+Alt+Z")));
        assert!(!w.can_next(), "a key that was only heard does not finish the step");
        // A different key replaces the first guess.
        assert_eq!(w.hear(Heard::Other(&key("Alt"))), Reply::Candidate);
        assert!(w.use_candidate());
        assert!(w.is_done(Step::Barrel2) && w.candidate.is_none());
        assert_eq!(w.sent[1], Some(Sent::Other(key("Alt"))));
        assert_eq!(w.sent_words(1).as_deref(), Some("Alt"));
    }

    #[test]
    fn try_again_forgets_what_was_heard() {
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Other(&key("B")));
        w.try_again();
        assert!(w.candidate.is_none() && !w.is_done(Step::Barrel1));
        w.hear(Heard::Other(&key("B")));
        w.use_candidate();
        w.try_again();
        assert!(w.sent[0].is_none() && !w.is_done(Step::Barrel1), "a done button can be done over");
    }

    #[test]
    fn the_second_button_is_not_the_first_one_again() {
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Pen(bits::BARREL1));
        w.next();
        assert_eq!(w.hear(Heard::Pen(bits::BARREL1)), Reply::SameAgain);
        assert!(w.same_again && !w.is_done(Step::Barrel2));
        assert_eq!(w.hear(Heard::Pen(bits::BARREL2)), Reply::Taken);
        assert!(!w.same_again);
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Other(&key("Space")));
        w.use_candidate();
        w.next();
        assert_eq!(w.hear(Heard::Other(&key("Space"))), Reply::SameAgain);
    }

    #[test]
    fn the_pens_own_button_beats_a_guess_that_came_with_it() {
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Other(&Trigger::Mouse(crate::app::tablet::trigger::MouseKey::Right)));
        assert_eq!(w.hear(Heard::Pen(bits::BARREL1)), Reply::Taken);
        assert!(w.candidate.is_none());
    }

    #[test]
    fn keys_that_move_round_a_window_and_dials_are_not_buttons() {
        let mut w = at(Step::Barrel1);
        for t in [key("Escape"), key("Tab"), key("Enter"), Trigger::Scroll(crate::app::tablet::trigger::Dir::Up)] {
            assert_eq!(w.hear(Heard::Other(&t)), Reply::Ignored);
        }
        assert!(w.candidate.is_none());
        // And a step that is not a button step hears nothing.
        let mut w = at(Step::Tilt);
        assert_eq!(w.hear(Heard::Pen(bits::BARREL1)), Reply::Ignored);
    }

    #[test]
    fn a_done_button_step_ignores_more_presses_until_it_is_done_over() {
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Pen(bits::BARREL1));
        assert_eq!(w.hear(Heard::Other(&key("X"))), Reply::Ignored);
        assert_eq!(w.hear(Heard::Pen(bits::BARREL2)), Reply::Ignored);
        assert_eq!(w.sent[0], Some(Sent::Pen(bits::BARREL1)));
    }

    #[test]
    fn skipping_a_button_step_lets_go_of_what_it_heard() {
        let mut w = at(Step::Barrel2);
        w.hear(Heard::Other(&key("Alt")));
        w.use_candidate();
        w.skip();
        assert!(w.sent[1].is_none());
    }

    #[test]
    fn what_was_heard_goes_into_the_pen_settings() {
        let mut s = PenSettings::default();
        s.learned.button1 = Some("key:Space".into());
        let mut w = at(Step::Barrel1);
        // Button 1 is the pen's own, button 2 comes as a key (the tablet in the report).
        w.hear(Heard::Pen(bits::BARREL1));
        w.next();
        w.hear(Heard::Other(&key("Ctrl+Alt+Z")));
        w.use_candidate();
        w.apply(&mut s);
        assert_eq!(s.learned.button1, None, "the pen's own button needs no key");
        assert_eq!(s.learned.button2.as_deref(), Some("key:Ctrl+Alt+Z"));
        assert!(!s.pen.swap_buttons);
    }

    #[test]
    fn a_pen_whose_first_button_comes_as_the_other_bit_swaps_them() {
        let mut s = PenSettings::default();
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Pen(bits::BARREL2));
        w.next();
        w.hear(Heard::Pen(bits::BARREL1));
        w.apply(&mut s);
        assert!(s.pen.swap_buttons);
        // A pen that does it the usual way puts it back.
        let mut w = at(Step::Barrel1);
        w.hear(Heard::Pen(bits::BARREL1));
        w.apply(&mut s);
        assert!(!s.pen.swap_buttons);
    }

    #[test]
    fn a_skipped_button_leaves_the_settings_alone() {
        let mut s = PenSettings::default();
        s.learned.button2 = Some("mouse:right".into());
        s.pen.swap_buttons = true;
        let mut w = at(Step::Barrel1);
        w.skip();
        w.skip();
        w.apply(&mut s);
        assert_eq!((s.learned.button2.as_deref(), s.pen.swap_buttons), (Some("mouse:right"), true));
    }
}
