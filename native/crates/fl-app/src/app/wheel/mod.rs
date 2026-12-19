//! The tool wheel: hold the backtick key (or the pen's button, set in Preferences > Pen and tablet) and a ring of twelve places opens
//! round the pointer. Flick toward one and let go to take it; tap the key to leave the ring open and click one. The places are tools
//! and a few quick actions (swap colours, bigger, smaller, undo, redo), with one set for vector layers and one for pixel layers, and
//! each is yours to change in Preferences.
//!
//! - `ring.rs`: which place a movement picks, where the chips sit, and the hold, flick, tap and aim rules (pure, tested).
//! - `places.rs`: what can sit on the wheel, the usual twelve, and `wheel.json`.
//! - `motion.rs`: how it fans open and shut, and how the picked place flies to the middle (pure timing maths, tested).
//! - `bloop.rs`: a colour carried to the open colour wheel turns into a blob that previews the place it is over and springs into it.
//! - `paint.rs`: the picture. `wiggle.rs`: the wiggled circles it is made of (pure shape maths, tested).
//! - this file: reads the frame's pen samples, runs the ring, and says which place was picked. The window does what a pick means by
//!   running its command (`host.rs`).

pub mod bloop;
pub mod colours;
pub mod edit;
pub mod motion;
pub mod paint;
pub mod places;
pub mod ring;
pub mod wiggle;

use std::cell::Cell;
use std::rc::Rc;

use egui::{Pos2, Rect};

use super::pen::sample::RawPen;
use places::{Kind, Prefs};
use ring::{Done, Input, Ring};

/// What the window tells the wheel each frame.
pub struct Frame<'a> {
    /// The pen's (or mouse's) samples this frame, oldest first.
    pub samples: &'a [RawPen],
    /// Where egui last saw the pointer, for a frame with no sample yet.
    pub egui_pointer: Option<Pos2>,
    /// The hold key is down and nothing else wants it (not typing, no Ctrl or Alt).
    pub key: bool,
    pub escape: bool,
    /// The pen button that opens the wheel, as the bit its samples carry (0 when none is set to).
    pub barrel_bit: u32,
    /// The canvas.
    pub view: Rect,
    /// A press may start here (not under a panel, a menu or a window).
    pub open_ok: &'a dyn Fn(Pos2) -> bool,
    /// The kind of layer in hand.
    pub kind: Kind,
    /// The tool in hand (its name, like `brush`; empty when none): if it is on the ring it starts out chosen and shown as in hand.
    pub tool: &'a str,
    pub now: f64,
}

/// The keys as the window sees them this frame, for deciding whether a wheel's hold key is down.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Keys {
    pub backtick: bool,
    pub shift: bool,
    /// Ctrl, Alt or Command is down: no wheel opens on top of a shortcut.
    pub other_mod: bool,
    /// A text box has the keyboard: typing a backtick there is a letter, not a wheel.
    pub typing: bool,
}

/// Whether the tool wheel's key is down. To open it is the backtick key alone (not Shift, which is the colour wheel's, and not while the
/// colour wheel is up, nor on top of a shortcut or typing). Once it is up, only the backtick key being down matters: pressing Ctrl, Alt or
/// Shift, or a text box taking the keyboard, never puts it away; letting go of the key does.
pub fn tool_key(k: Keys, up: bool, other_up: bool) -> bool {
    k.backtick && (up || (!k.shift && !other_up && !k.other_mod && !k.typing))
}

/// Whether the colour wheel's keys are held: to open it is Shift and the backtick key together. Once it is up it stays up as long as
/// either of the two is down, whichever you let go of first, and only when both are up does it close and pick. Other keys never touch it.
pub fn colour_key(k: Keys, up: bool, other_up: bool) -> bool {
    if up {
        k.backtick || k.shift
    } else {
        k.backtick && k.shift && !other_up && !k.other_mod && !k.typing
    }
}

pub struct Wheel {
    pub ring: Ring,
    pub prefs: Prefs,
    pub kind: Kind,
    /// Set by the "Tool wheel" command: open it, left open.
    pub ask: Rc<Cell<bool>>,
    touching: bool,
    barrel: bool,
    last_pos: Option<Pos2>,
    /// The ring went away in the frame just run, so what the let-go did is not the page's either.
    just_closed: bool,
    /// How the ring last went away, so its picture can finish (the picked one settling into the accent colour) after the ring is gone.
    pub bye: Option<Bye>,
    /// The places and the tool in hand as the ring last drew them, so its goodbye shows what was there (not what a pick has just changed).
    pub last_look: Option<(Vec<Option<paint::Chip>>, Option<paint::Chip>)>,
    /// A tool or colour is being dragged to it: the press and let-go are the drag's, not a pick.
    pub carrying: bool,
    /// The blob a colour carried to this wheel turns into (see `bloop.rs`).
    pub bloop: bloop::Bloop,
}

/// A ring that has just gone: where it was, which opening it was, which place was picked (None if it was put away), and when.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bye {
    pub centre: Pos2,
    pub since: f64,
    pub picked: Option<usize>,
    pub at: f64,
}

/// The place on the ring the tool in hand sits on, if it is on it.
pub fn place_of_tool(prefs: &Prefs, kind: Kind, tool: &str) -> Option<usize> {
    if tool.is_empty() {
        return None;
    }
    let id = format!("tools.{tool}");
    prefs.slots(kind).iter().take(ring::SLOTS).position(|s| s.as_deref() == Some(id.as_str()))
}

impl Wheel {
    pub fn new(prefs: Prefs) -> Wheel {
        Wheel { ring: Ring::default(), prefs, kind: Kind::Vector, ask: Rc::new(Cell::new(false)), touching: false, barrel: false, last_pos: None, just_closed: false, bye: None, last_look: None, carrying: false, bloop: Default::default() }
    }

    /// Up, or went away this frame: the pen's presses are not the page's (a stroke is never started by a click on the wheel).
    pub fn busy(&self) -> bool {
        self.ring.active() || self.just_closed
    }

    /// Runs a frame. Gives the id of the place picked, if one was.
    pub fn update(&mut self, f: &Frame) -> Option<String> {
        self.kind = f.kind;
        let in_hand = place_of_tool(&self.prefs, f.kind, f.tool);
        match self.update_slot(f, in_hand) {
            Done::Picked(slot) => self.prefs.id(self.kind, slot).map(str::to_owned),
            _ => None,
        }
    }

    /// Runs a frame and says what it did, in places (`colours.rs` is a wheel of colours: its places are not in the prefs). `in_hand` is
    /// the place that starts out chosen.
    pub fn update_slot(&mut self, f: &Frame, in_hand: Option<usize>) -> Done {
        let (mut pressed, mut released) = (false, false);
        for s in f.samples {
            let down = s.touching && s.in_range;
            pressed |= down && !self.touching;
            released |= !down && self.touching;
            self.touching = down;
            if s.in_range {
                if let Some(p) = s.pos {
                    self.last_pos = Some(Pos2::new(p[0], p[1]));
                }
                self.barrel = f.barrel_bit != 0 && s.buttons & f.barrel_bit != 0;
            } else {
                self.barrel = false;
            }
        }
        if self.carrying {
            (pressed, released) = (false, false);
        }
        let pointer = self.last_pos.or(f.egui_pointer);
        // A stroke going (the tip is down) is never interrupted.
        let may_open = pointer.filter(|p| !self.touching && f.view.contains(*p) && (f.open_ok)(*p));
        let ask = self.ask.replace(false) && !f.key;
        let input = Input { key: f.key, barrel: self.barrel, ask, pointer, tip_pressed: pressed, tip_released: released, escape: f.escape, now: f.now, may_open, view: f.view, in_hand };
        let was = self.ring.centre().zip(self.ring.since());
        let done = self.ring.update(&input);
        self.just_closed = done != Done::Nothing;
        if self.ring.active() {
            self.bye = None;
        } else if let (Some((centre, since)), true) = (was, done != Done::Nothing) {
            self.bye = Some(Bye { centre, since, picked: if let Done::Picked(s) = done { Some(s) } else { None }, at: f.now });
        }
        done
    }

    pub fn pointer(&self, egui_pointer: Option<Pos2>) -> Option<Pos2> {
        self.last_pos.or(egui_pointer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::pen::sample::bits;
    use egui::Vec2;

    fn view() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))
    }
    fn sample(x: f32, y: f32, touching: bool, buttons: u32) -> RawPen {
        RawPen { pos: Some([x, y]), touching, buttons, in_range: true, ..Default::default() }
    }
    fn frame<'a>(samples: &'a [RawPen], key: bool, barrel_bit: u32, now: f64, ok: &'a dyn Fn(Pos2) -> bool) -> Frame<'a> {
        Frame { samples, egui_pointer: None, key, escape: false, barrel_bit, view: view(), open_ok: ok, kind: Kind::Vector, tool: "", now }
    }

    #[test]
    fn the_key_and_a_flick_take_the_place_in_that_direction() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        assert_eq!(w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &ok)), None);
        assert!(w.ring.active());
        assert_eq!(w.update(&frame(&[sample(560.0, 352.0, false, 0)], true, 0, 1.4, &ok)), None);
        // Let go of the key: right is the fourth place, Bigger.
        assert_eq!(w.update(&frame(&[sample(560.0, 352.0, false, 0)], false, 0, 1.5, &ok)).as_deref(), Some(places::BIGGER));
        assert!(!w.ring.active());
    }

    #[test]
    fn the_pens_button_opens_it_and_letting_go_picks() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        let b = bits::BARREL1;
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], false, b, 1.0, &ok));
        assert!(!w.ring.active(), "the button is not down yet");
        w.update(&frame(&[sample(500.0, 350.0, false, b)], false, b, 1.1, &ok));
        assert!(w.ring.active());
        w.update(&frame(&[sample(498.0, 300.0, false, b)], false, b, 1.4, &ok));
        // Up is the first place: the vector set starts with the brush.
        assert_eq!(w.update(&frame(&[sample(498.0, 300.0, false, 0)], false, b, 1.5, &ok)).as_deref(), Some("tools.brush"));
    }

    #[test]
    fn the_tool_wheel_opens_on_the_key_alone_and_stays_up_while_it_is_held() {
        let k = Keys { backtick: true, ..Default::default() };
        assert!(tool_key(k, false, false));
        assert!(!tool_key(Keys { shift: true, ..k }, false, false), "shift is the colour wheel's");
        assert!(!tool_key(k, false, true), "not while the colour wheel is up");
        assert!(!tool_key(Keys { other_mod: true, ..k }, false, false));
        assert!(!tool_key(Keys { typing: true, ..k }, false, false));
        // Up: Shift, Ctrl, Alt or a text box change nothing.
        for extra in [Keys { shift: true, ..k }, Keys { other_mod: true, ..k }, Keys { typing: true, ..k }] {
            assert!(tool_key(extra, true, false));
        }
        assert!(!tool_key(Keys::default(), true, false), "letting go of the key lets go of the wheel");
    }

    #[test]
    fn the_colour_wheel_opens_on_both_keys_and_stays_up_while_either_is_held() {
        let both = Keys { backtick: true, shift: true, ..Default::default() };
        assert!(colour_key(both, false, false));
        assert!(!colour_key(Keys { shift: false, ..both }, false, false), "the backtick alone is the tool wheel's");
        assert!(!colour_key(Keys { backtick: false, ..both }, false, false));
        assert!(!colour_key(both, false, true));
        assert!(!colour_key(Keys { other_mod: true, ..both }, false, false));
        // Up: let go of Shift first, or of the backtick first, and it stays; both let go and it goes.
        assert!(colour_key(Keys { shift: false, ..both }, true, false));
        assert!(colour_key(Keys { backtick: false, ..both }, true, false));
        assert!(!colour_key(Keys::default(), true, false));
        // A stray Ctrl, Alt or typing while it is up changes nothing.
        assert!(colour_key(Keys { other_mod: true, typing: true, ..both }, true, false));
    }

    #[test]
    fn the_colour_wheel_stays_open_through_a_staggered_let_go_and_picks_once_at_the_end() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        let both = Keys { backtick: true, shift: true, ..Default::default() };
        let held = |keys: Keys, now: f64, w: &mut Wheel| {
            let key = colour_key(keys, w.ring.active(), false);
            w.update_slot(&frame(&[sample(560.0, 352.0, false, 0)], key, 0, now, &ok), None)
        };
        assert_eq!(held(both, 1.0, &mut w), Done::Nothing);
        assert!(w.ring.active());
        // A long hold with the keys down: still open, no timeout.
        assert_eq!(held(both, 9.0, &mut w), Done::Nothing);
        assert!(w.ring.active());
        // Shift lets go first, the wheel stays; then the backtick lets go and it closes.
        assert_eq!(held(Keys { shift: false, ..both }, 9.5, &mut w), Done::Nothing);
        assert!(w.ring.active());
        assert_ne!(held(Keys::default(), 10.0, &mut w), Done::Nothing);
        assert!(!w.ring.active());
    }

    #[test]
    fn the_other_barrel_button_does_not_open_it() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        w.update(&frame(&[sample(500.0, 350.0, false, bits::BARREL2)], false, bits::BARREL1, 1.0, &ok));
        assert!(!w.ring.active());
    }

    #[test]
    fn a_pixel_layer_takes_from_the_pixel_set() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        let s0 = [sample(500.0, 350.0, false, 0)];
        let mut f = frame(&s0, true, 0, 1.0, &ok);
        f.kind = Kind::Pixel;
        w.update(&f);
        let s = [sample(500.0, 300.0, false, 0)];
        let mut f = frame(&s, true, 0, 1.3, &ok);
        f.kind = Kind::Pixel;
        w.update(&f);
        let mut f = frame(&s, false, 0, 1.4, &ok);
        f.kind = Kind::Pixel;
        assert_eq!(w.update(&f).as_deref(), Some("tools.pencil"));
    }

    #[test]
    fn it_stays_shut_over_a_panel_and_during_a_stroke() {
        let mut w = Wheel::new(Prefs::default());
        let shut = |_: Pos2| false;
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &shut));
        assert!(!w.ring.active(), "over a panel");
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        w.update(&frame(&[sample(500.0, 350.0, true, bits::TIP)], true, 0, 1.0, &ok));
        assert!(!w.ring.active(), "the tip is down: a stroke is going");
    }

    #[test]
    fn a_tap_of_the_key_leaves_it_open_and_a_click_picks() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &ok));
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], false, 0, 1.1, &ok));
        assert!(w.ring.active() && w.ring.sticky());
        // Move to the left place (the tenth: Smaller), press the tip, lift it.
        w.update(&frame(&[sample(350.0, 350.0, false, 0)], false, 0, 1.5, &ok));
        w.update(&frame(&[sample(350.0, 350.0, true, bits::TIP)], false, 0, 1.6, &ok));
        assert_eq!(w.update(&frame(&[sample(350.0, 350.0, false, 0)], false, 0, 1.7, &ok)).as_deref(), Some(places::SMALLER));
    }

    #[test]
    fn the_command_opens_it_and_a_held_key_wins_over_the_command() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        w.ask.set(true);
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], false, 0, 1.0, &ok));
        assert!(w.ring.active() && w.ring.sticky(), "from the palette it stays open");
        assert!(!w.ask.get());
        // With the key down in the same frame the key's own way (hold and flick) is used.
        let mut w = Wheel::new(Prefs::default());
        w.ask.set(true);
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &ok));
        assert!(w.ring.active() && !w.ring.sticky());
    }

    #[test]
    fn presses_are_the_wheels_while_it_is_up_and_the_frame_it_goes() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        assert!(!w.busy());
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &ok));
        assert!(w.busy(), "up");
        w.update(&frame(&[sample(560.0, 350.0, false, 0)], false, 0, 1.3, &ok));
        assert!(w.busy(), "the frame it goes");
        w.update(&frame(&[sample(560.0, 350.0, false, 0)], false, 0, 1.4, &ok));
        assert!(!w.busy(), "after that a new stroke can start at once");
    }

    #[test]
    fn an_empty_place_picks_nothing() {
        let mut p = Prefs::default();
        p.vector[3] = None;
        let mut w = Wheel::new(p);
        let ok = |_: Pos2| true;
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &ok));
        w.update(&frame(&[sample(560.0, 350.0, false, 0)], true, 0, 1.3, &ok));
        assert_eq!(w.update(&frame(&[sample(560.0, 350.0, false, 0)], false, 0, 1.4, &ok)), None);
    }

    #[test]
    fn a_pick_leaves_a_goodbye_for_the_picture_and_a_new_opening_clears_it() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 1.0, &ok));
        assert!(w.bye.is_none());
        w.update(&frame(&[sample(560.0, 352.0, false, 0)], true, 0, 1.4, &ok));
        w.update(&frame(&[sample(560.0, 352.0, false, 0)], false, 0, 1.5, &ok));
        let b = w.bye.expect("it went");
        assert_eq!((b.picked, b.since, b.at), (Some(3), 1.0, 1.5));
        assert_eq!(b.centre, Pos2::new(500.0, 350.0));
        // Put away with Esc: gone, with nothing picked.
        w.update(&frame(&[sample(500.0, 350.0, false, 0)], true, 0, 3.0, &ok));
        assert!(w.bye.is_none(), "open again");
        let held = [sample(500.0, 350.0, false, 0)];
        let mut f = frame(&held, true, 0, 3.1, &ok);
        f.escape = true;
        w.update(&f);
        assert_eq!(w.bye.map(|b| b.picked), Some(None));
    }

    fn with_tool<'a>(mut f: Frame<'a>, tool: &'a str) -> Frame<'a> {
        f.tool = tool;
        f
    }

    #[test]
    fn the_tool_in_hand_is_found_on_the_ring_by_its_place() {
        let p = Prefs::default();
        // The vector set starts with the brush, at the top.
        assert_eq!(place_of_tool(&p, Kind::Vector, "brush"), Some(0));
        assert_eq!(place_of_tool(&p, Kind::Vector, "no-such-tool"), None);
        assert_eq!(place_of_tool(&p, Kind::Vector, ""), None);
        let mut p = Prefs::default();
        p.vector[0] = None;
        assert_eq!(place_of_tool(&p, Kind::Vector, "brush"), None, "taken off the ring");
    }

    #[test]
    fn the_tool_in_hand_starts_chosen_and_a_let_go_that_never_moved_keeps_it() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        let s = [sample(500.0, 350.0, false, 0)];
        w.update(&with_tool(frame(&s, true, 0, 1.0, &ok), "brush"));
        assert_eq!(w.ring.pointing(Some(Pos2::new(500.0, 350.0))), Some(0), "the brush place is the one aimed at");
        // Held a good while without moving, then let go: the brush is the pick (so nothing changes).
        w.update(&with_tool(frame(&s, true, 0, 1.8, &ok), "brush"));
        assert_eq!(w.update(&with_tool(frame(&s, false, 0, 2.0, &ok), "brush")).as_deref(), Some("tools.brush"));
        assert!(!w.ring.active());
    }

    #[test]
    fn aiming_elsewhere_beats_the_tool_in_hand_and_a_tool_off_the_ring_changes_nothing() {
        let ok = |_: Pos2| true;
        let s = [sample(500.0, 350.0, false, 0)];
        let right = [sample(560.0, 352.0, false, 0)];
        let mut w = Wheel::new(Prefs::default());
        w.update(&with_tool(frame(&s, true, 0, 1.0, &ok), "brush"));
        w.update(&with_tool(frame(&right, true, 0, 1.4, &ok), "brush"));
        assert_eq!(w.update(&with_tool(frame(&right, false, 0, 1.5, &ok), "brush")).as_deref(), Some(places::BIGGER));
        // A tool that is not on the ring: nothing is chosen, as before.
        let mut w = Wheel::new(Prefs::default());
        w.update(&with_tool(frame(&s, true, 0, 1.0, &ok), "no-such-tool"));
        assert_eq!(w.ring.pointing(Some(Pos2::new(500.0, 350.0))), None);
        w.update(&with_tool(frame(&s, true, 0, 1.8, &ok), "no-such-tool"));
        assert_eq!(w.update(&with_tool(frame(&s, false, 0, 2.0, &ok), "no-such-tool")), None);
    }

    #[test]
    fn a_tap_still_leaves_it_open_with_the_tool_in_hand_chosen_and_a_click_keeps_it() {
        let mut w = Wheel::new(Prefs::default());
        let ok = |_: Pos2| true;
        let s = [sample(500.0, 350.0, false, 0)];
        w.update(&with_tool(frame(&s, true, 0, 1.0, &ok), "brush"));
        assert_eq!(w.update(&with_tool(frame(&s, false, 0, 1.1, &ok), "brush")), None);
        assert!(w.ring.active() && w.ring.sticky(), "a tap leaves it open");
        assert_eq!(w.ring.pointing(Some(Pos2::new(500.0, 350.0))), Some(0));
        // Aim at Smaller and back to the middle: the brush is no longer the choice.
        w.update(&with_tool(frame(&[sample(350.0, 350.0, false, 0)], false, 0, 1.5, &ok), "brush"));
        assert_eq!(w.ring.pointing(Some(Pos2::new(350.0, 350.0))), Some(9));
        assert_eq!(w.ring.pointing(Some(Pos2::new(500.0, 350.0))), None);
    }
}
