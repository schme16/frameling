//! The ring's rules, with nothing drawn and nothing app-specific: which place a movement points at, where each chip sits, and the
//! small state machine for hold, flick, tap and aim. Ported from Barro's quick menu (`radial.rs`) so it feels the same.
//!
//! Hold the key (or the pen's button) and the ring opens round the pointer. **Flick**: move toward a place and let go. Which place is the
//! direction alone, never how far, so it is a movement of the wrist and not an aim. A quick tap, with no movement, leaves the ring open
//! to aim at a place and click it. Esc, or a click in the middle, puts it away.

use egui::{Pos2, Rect, Vec2};

pub const SLOTS: usize = 12;
/// The pointer has to go this far from where the ring opened (points) before it has chosen anything.
pub const DEAD: f32 = 16.0;
/// The ring's reach (a circle's radius), to the middle of a tile, and a tile's size.
pub const REACH: Vec2 = Vec2::new(136.0, 136.0);
pub const CHIP: Vec2 = Vec2::new(68.0, 58.0);
/// A press let go within this long (seconds), with the pointer still, leaves the ring open.
pub const TAP: f64 = 0.35;

/// Which place a movement of `v` (points, down is positive) points at, if it has gone far enough to point at any: the angle clockwise
/// from straight up, in twelfths of a turn.
pub fn slot_of(v: Vec2) -> Option<usize> {
    if v.length() < DEAD {
        return None;
    }
    let turn = v.x.atan2(-v.y).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    Some((turn * SLOTS as f32).round() as usize % SLOTS)
}

/// Where the middle of place `slot` is from the ring's centre: on the circle the tiles sit on, in the direction that picks it.
pub fn slot_at(slot: usize) -> Vec2 {
    let a = slot as f32 / SLOTS as f32 * std::f32::consts::TAU;
    Vec2::new(a.sin(), -a.cos()) * REACH.x
}

/// Where the ring's centre goes for a pointer at `at` in a view `view`: at the pointer, unless that would put a chip off the edge.
pub fn centre_for(at: Pos2, view: Rect) -> Pos2 {
    let half = REACH + CHIP / 2.0 + Vec2::splat(6.0);
    // Room under the ring too, for the line that says what a pick will do.
    let inner = Rect::from_min_max(view.min + half, view.max - half - Vec2::new(0.0, 40.0));
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return view.center();
    }
    Pos2::new(at.x.clamp(inner.min.x, inner.max.x), at.y.clamp(inner.min.y, inner.max.y))
}

/// What the app tells the ring each frame.
#[derive(Clone, Copy, Debug)]
pub struct Input {
    /// The hold key is down.
    pub key: bool,
    /// The pen's button that opens the ring is down.
    pub barrel: bool,
    /// The command was run (from the palette or a menu): open it, left open.
    pub ask: bool,
    pub pointer: Option<Pos2>,
    /// The tip (or the mouse button) went down, or came up, since the last frame.
    pub tip_pressed: bool,
    pub tip_released: bool,
    pub escape: bool,
    /// Seconds, from any steady clock.
    pub now: f64,
    /// Where it may open: the pointer over the canvas with no stroke going, or None.
    pub may_open: Option<Pos2>,
    pub view: Rect,
    /// The place the tool in hand sits on, if it is on the ring: it starts out as the one aimed at (and picked on a let-go that never moved).
    pub in_hand: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Key,
    Barrel,
    Asked,
}

#[derive(Clone, Copy, Debug)]
struct Open {
    /// Where the pointer was: the choice is the way it has gone from here.
    origin: Pos2,
    /// Where the ring is drawn.
    centre: Pos2,
    by: By,
    /// Left open for a click to choose.
    sticky: bool,
    since: f64,
    /// The pointer went far enough to choose something.
    chose: bool,
    /// The tip went down after it opened: lifting it is a pick.
    touched: bool,
    /// The place of the tool in hand when it opened: aimed at until the pointer has gone anywhere.
    pre: Option<usize>,
}

#[derive(Default, Debug)]
pub struct Ring {
    open: Option<Open>,
    was_key: bool,
    was_barrel: bool,
}

/// What a frame did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Done {
    /// Nothing ended: still open, still shut, or just left open for a click.
    Nothing,
    /// A place was picked.
    Picked(usize),
    /// It was put away with nothing picked.
    Closed,
}

impl Ring {
    pub fn active(&self) -> bool {
        self.open.is_some()
    }

    /// How long it has been up, in seconds, for the way it opens.
    pub fn age(&self, now: f64) -> Option<f64> {
        self.open.map(|o| (now - o.since).max(0.0))
    }

    /// When it opened (the clock `Input::now` is on), to tell one opening from the next.
    pub fn since(&self) -> Option<f64> {
        self.open.map(|o| o.since)
    }

    /// Where it is drawn, and whether it was left open for a click.
    pub fn centre(&self) -> Option<Pos2> {
        self.open.map(|o| o.centre)
    }
    pub fn sticky(&self) -> bool {
        self.open.is_some_and(|o| o.sticky)
    }

    /// The place the pointer points at now, while it is up. Until the pointer has gone anywhere, it is the place of the tool in hand
    /// (if that is on the ring): that one starts out chosen.
    pub fn pointing(&self, pointer: Option<Pos2>) -> Option<usize> {
        let o = self.open.as_ref()?;
        let from = if o.sticky { o.centre } else { o.origin };
        pointer.and_then(|p| slot_of(p - from)).or(if o.chose { None } else { o.pre })
    }

    /// The ring's line from the middle toward where the pointer points, for drawing: (start, unit direction).
    pub fn aim(&self, pointer: Option<Pos2>) -> Option<Vec2> {
        let o = self.open.as_ref()?;
        let from = if o.sticky { o.centre } else { o.origin };
        let v = pointer? - from;
        (v.length() >= DEAD).then(|| v.normalized())
    }

    /// Runs the machine for a frame.
    pub fn update(&mut self, i: &Input) -> Done {
        let opener = if i.key { Some(By::Key) } else if i.barrel { Some(By::Barrel) } else { None };
        let rising = (i.key && !self.was_key) || (i.barrel && !self.was_barrel);
        self.was_key = i.key;
        self.was_barrel = i.barrel;

        let Some(o) = self.open.as_mut() else {
            if let (true, Some(by), Some(at)) = (rising, opener, i.may_open) {
                self.open = Some(Open { origin: at, centre: centre_for(at, i.view), by, sticky: false, since: i.now, chose: false, touched: false, pre: i.in_hand.filter(|s| *s < SLOTS) });
            } else if i.ask {
                let at = i.pointer.filter(|p| i.view.contains(*p)).unwrap_or(i.view.center());
                self.open = Some(Open { origin: at, centre: centre_for(at, i.view), by: By::Asked, sticky: true, since: i.now, chose: false, touched: false, pre: i.in_hand.filter(|s| *s < SLOTS) });
            }
            return Done::Nothing;
        };

        if i.escape {
            return self.close(None);
        }
        let from = if o.sticky { o.centre } else { o.origin };
        let slot = i.pointer.and_then(|p| slot_of(p - from));
        // Nothing aimed at yet: the tool in hand is the choice, so a let-go that never moved keeps it.
        let slot = slot.or(if o.chose { None } else { o.pre });
        o.chose |= i.pointer.is_some_and(|p| slot_of(p - from).is_some());
        o.touched |= i.tip_pressed;
        let (sticky, touched, chose, since, by) = (o.sticky, o.touched, o.chose, o.since, o.by);
        let held = match by {
            By::Key => i.key,
            By::Barrel => i.barrel,
            By::Asked => false,
        };
        // The tip lifting after it touched down while the ring was up picks, as does letting go of what held it.
        if (i.tip_released && touched) || (!sticky && !held) {
            // A tap, with the pointer still and the tip never down, leaves it open to aim at one.
            if !chose && !touched && i.now - since < TAP && !sticky {
                if let Some(o) = self.open.as_mut() {
                    o.sticky = true;
                }
                return Done::Nothing;
            }
            return self.close(slot);
        }
        Done::Nothing
    }

    /// Something was dropped on it: it stays open for more, until Esc or a pick, and letting go of what held it no longer picks.
    pub fn stay_open(&mut self) {
        if let Some(o) = self.open.as_mut() {
            o.sticky = true;
            o.touched = false;
            o.chose = false;
            o.pre = None;
        }
    }

    fn close(&mut self, slot: Option<usize>) -> Done {
        self.open = None;
        slot.map_or(Done::Closed, Done::Picked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))
    }
    fn at() -> Pos2 {
        Pos2::new(500.0, 350.0)
    }
    fn input(now: f64) -> Input {
        Input { key: false, barrel: false, ask: false, pointer: Some(at()), tip_pressed: false, tip_released: false, escape: false, now, may_open: Some(at()), view: view(), in_hand: None }
    }

    #[test]
    fn a_flick_picks_by_direction_alone() {
        // Up is the first place, right the fourth, down the seventh, left the tenth.
        assert_eq!(slot_of(Vec2::new(0.0, -30.0)), Some(0));
        assert_eq!(slot_of(Vec2::new(30.0, 0.0)), Some(3));
        assert_eq!(slot_of(Vec2::new(0.0, 30.0)), Some(6));
        assert_eq!(slot_of(Vec2::new(-30.0, 0.0)), Some(9));
        // How far makes no difference.
        assert_eq!(slot_of(Vec2::new(300.0, -5.0)), slot_of(Vec2::new(20.0, -0.5)));
        // A little off the line still picks the same place.
        assert_eq!(slot_of(Vec2::new(8.0, -30.0)), Some(0));
        // Thirty degrees round from straight up is the second place, sixty the third.
        assert_eq!(slot_of(Vec2::new(20.0, -35.0)), Some(1));
        assert_eq!(slot_of(Vec2::new(35.0, -20.0)), Some(2));
    }

    #[test]
    fn nothing_is_chosen_inside_the_dead_zone() {
        assert_eq!(slot_of(Vec2::new(4.0, 3.0)), None);
        assert_eq!(slot_of(Vec2::ZERO), None);
        assert_eq!(slot_of(Vec2::new(0.0, -(DEAD - 0.5))), None);
        assert_eq!(slot_of(Vec2::new(0.0, -(DEAD + 0.5))), Some(0));
    }

    #[test]
    fn every_place_picks_itself_from_where_its_chip_is() {
        for s in 0..SLOTS {
            assert_eq!(slot_of(slot_at(s)), Some(s), "place {s}");
        }
    }

    #[test]
    fn the_round_tiles_do_not_touch() {
        // They are drawn round-cornered, so what counts is how far apart their middles are, against the tile's height.
        for a in 0..SLOTS {
            for b in a + 1..SLOTS {
                let apart = (slot_at(a) - slot_at(b)).length();
                assert!(apart >= CHIP.y, "{a} and {b} are {apart} apart");
            }
        }
    }

    #[test]
    fn the_ring_is_kept_inside_the_view() {
        let v = Rect::from_min_size(Pos2::ZERO, Vec2::new(853.0, 480.0));
        for p in [Pos2::new(5.0, 5.0), Pos2::new(850.0, 470.0), Pos2::new(400.0, 240.0)] {
            let c = centre_for(p, v);
            for s in 0..SLOTS {
                let r = Rect::from_center_size(c + slot_at(s), CHIP);
                assert!(v.contains_rect(r), "place {s} for {p:?}: {r:?}");
            }
            assert!(v.max.y - (c.y + REACH.y + 72.0) >= 0.0, "the line under the ring is in view");
        }
        // A view too small to hold it opens in the middle.
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 200.0));
        assert_eq!(centre_for(Pos2::new(1.0, 1.0), tiny), tiny.center());
    }

    #[test]
    fn hold_flick_and_let_go_picks_the_place_the_pointer_went() {
        let mut r = Ring::default();
        let t = 10.0;
        let mut i = input(t);
        i.key = true;
        assert_eq!(r.update(&i), Done::Nothing);
        assert!(r.active());
        // The pointer goes right (the fourth place) and the key comes up.
        i.pointer = Some(at() + Vec2::new(60.0, 2.0));
        i.now = t + 0.9;
        assert_eq!(r.update(&i), Done::Nothing, "still held");
        i.key = false;
        assert_eq!(r.update(&i), Done::Picked(3));
        assert!(!r.active());
    }

    #[test]
    fn the_pens_button_does_it_too() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.barrel = true;
        r.update(&i);
        assert!(r.active());
        i.pointer = Some(at() + Vec2::new(-2.0, -50.0));
        i.now = 1.5;
        i.barrel = false;
        assert_eq!(r.update(&i), Done::Picked(0));
    }

    #[test]
    fn a_quick_tap_leaves_it_open_and_a_click_on_a_place_picks_it() {
        let mut r = Ring::default();
        let t = 5.0;
        let mut i = input(t);
        i.key = true;
        r.update(&i);
        i.key = false;
        i.now = t + 0.12;
        assert_eq!(r.update(&i), Done::Nothing);
        assert!(r.active(), "a quick tap with no movement stays up");
        assert!(r.sticky());
        // Aim at the left one (the tenth place) and press and lift.
        i.pointer = Some(at() + Vec2::new(-150.0, 0.0));
        i.tip_pressed = true;
        i.now = t + 0.9;
        assert_eq!(r.update(&i), Done::Nothing);
        i.tip_pressed = false;
        i.tip_released = true;
        assert_eq!(r.update(&i), Done::Picked(9));
        assert!(!r.active());
    }

    #[test]
    fn a_slow_tap_with_no_movement_puts_it_away() {
        let mut r = Ring::default();
        let t = 1.0;
        let mut i = input(t);
        i.key = true;
        r.update(&i);
        i.key = false;
        i.now = t + 2.0;
        assert_eq!(r.update(&i), Done::Closed);
        assert!(!r.active(), "held long and let go in the middle: cancelled");
    }

    #[test]
    fn a_click_in_the_middle_puts_it_away_and_picks_nothing() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.ask = true;
        r.update(&i);
        assert!(r.active() && r.sticky());
        i.ask = false;
        i.tip_pressed = true;
        i.now = 2.0;
        r.update(&i);
        i.tip_pressed = false;
        i.tip_released = true;
        assert_eq!(r.update(&i), Done::Closed);
    }

    #[test]
    fn escape_puts_it_away() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        r.update(&i);
        assert!(r.active());
        i.pointer = Some(at() + Vec2::new(60.0, 0.0));
        i.escape = true;
        assert_eq!(r.update(&i), Done::Closed);
        assert!(!r.active());
    }

    #[test]
    fn it_opens_only_where_it_may() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        i.may_open = None;
        r.update(&i);
        assert!(!r.active(), "over a panel or in a stroke it stays shut");
    }

    #[test]
    fn a_key_already_down_does_not_open_it_when_the_pointer_comes_in() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        i.may_open = None;
        r.update(&i);
        i.may_open = Some(at());
        i.now = 2.0;
        r.update(&i);
        assert!(!r.active(), "only pressing the key opens it");
    }

    #[test]
    fn it_opens_round_the_pointer_and_aims_from_there() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        r.update(&i);
        assert_eq!(r.centre(), Some(at()));
        assert_eq!(r.pointing(Some(at() + Vec2::new(0.0, 40.0))), Some(6));
        assert_eq!(r.pointing(Some(at() + Vec2::new(3.0, 3.0))), None);
        assert!(r.aim(Some(at() + Vec2::new(0.0, 40.0))).is_some());
        assert!(r.aim(Some(at())).is_none());
    }

    #[test]
    fn the_tool_in_hand_is_aimed_at_until_the_pointer_goes_elsewhere() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        i.in_hand = Some(4);
        r.update(&i);
        assert_eq!(r.pointing(Some(at())), Some(4), "chosen from the start, with no movement");
        assert_eq!(r.pointing(None), Some(4));
        // Aiming at another place wins.
        assert_eq!(r.pointing(Some(at() + Vec2::new(0.0, 40.0))), Some(6));
        // Having gone out and come back to the middle, nothing is chosen.
        i.pointer = Some(at() + Vec2::new(0.0, 40.0));
        i.now = 1.2;
        r.update(&i);
        assert_eq!(r.pointing(Some(at())), None);
        i.pointer = Some(at());
        i.key = false;
        i.now = 1.5;
        assert_eq!(r.update(&i), Done::Closed);
    }

    #[test]
    fn letting_go_without_moving_picks_the_tool_in_hand_but_a_tap_still_stays_open() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        i.in_hand = Some(4);
        r.update(&i);
        i.key = false;
        i.now = 1.1;
        assert_eq!(r.update(&i), Done::Nothing, "a quick tap leaves it open");
        assert!(r.sticky());
        // A click then keeps what is in hand.
        i.tip_pressed = true;
        i.now = 2.0;
        r.update(&i);
        i.tip_pressed = false;
        i.tip_released = true;
        assert_eq!(r.update(&i), Done::Picked(4));
        // Held long and let go without moving.
        let mut r = Ring::default();
        let mut i = input(5.0);
        i.key = true;
        i.in_hand = Some(4);
        r.update(&i);
        i.key = false;
        i.now = 6.0;
        assert_eq!(r.update(&i), Done::Picked(4));
    }

    #[test]
    fn a_place_that_is_not_on_the_ring_is_not_chosen() {
        let mut r = Ring::default();
        let mut i = input(1.0);
        i.key = true;
        i.in_hand = Some(SLOTS);
        r.update(&i);
        assert_eq!(r.pointing(Some(at())), None);
    }
}
