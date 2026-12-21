//! From a stream of samples to the presses, moves and releases the stroke code reads, the way a browser's pointer events do:
//! the pointer goes down when its first button goes down (the tip, a barrel button held over the page, a mouse button, the eraser
//! end touching), stays down while any is held, and comes up when the last is let go. A button added or let go meanwhile is a move
//! that says so. That is what `fl-pen::stream` was written against (`pointerdown`, `pointermove`, `pointerup`), so a barrel button set
//! to "Pick a colour" picks for as long as it is held, with the pen hovering or touching.

use super::sample::{RawPen, Source, bits};
use fl_pen::stream::Kind;

/// One press, move or release, with the sample it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenEvent {
    pub kind: Kind,
    /// The button that changed (0 tip or left, 1 middle, 2 right or the first barrel button, 5 eraser), or -1 for a plain move.
    pub button: i32,
    /// Every button down now, in the browser's bits.
    pub buttons: u32,
    pub raw: RawPen,
}

/// The button number a bit is, as a browser reports `PointerEvent.button`.
pub fn button_of_bit(bit: u32) -> i32 {
    match bit {
        bits::TIP => 0,
        bits::BARREL1 => 2,
        bits::BARREL2 => 1,
        bits::BARREL3 => 3,
        bits::BARREL4 => 4,
        bits::ERASER => 5,
        _ => -1,
    }
}

/// The lowest bit set, which is the button a report of several at once is taken to be about.
fn first_bit(mask: u32) -> u32 {
    mask & mask.wrapping_neg()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Edges {
    /// The buttons down as of the last sample.
    down: u32,
    source: Option<Source>,
    /// Where the last sample that was in range put the pointer: a pointer that goes away has no place of its own, so it lets go here.
    last_pos: Option<[f32; 2]>,
}

impl Edges {
    /// True while a button is down (a stroke would be open).
    pub fn pressed(&self) -> bool {
        self.down != 0
    }

    /// The pen has a button down.
    pub fn pen_pressed(&self) -> bool {
        self.down != 0 && self.source.is_some_and(|s| s.is_pen())
    }

    /// The mouse has a button down.
    pub fn mouse_pressed(&self) -> bool {
        self.down != 0 && self.source == Some(Source::Mouse)
    }

    /// The buttons that count as a press: the eraser end counts only while it touches, since a hovering eraser is not a button.
    fn press_of(s: &RawPen) -> u32 {
        if s.touching { s.buttons } else { s.buttons & !bits::ERASER }
    }

    /// Takes one sample, oldest first. Gives what the stroke code should be told, in order (a change of source ends the old
    /// pointer's press first).
    pub fn feed(&mut self, s: &RawPen) -> Vec<ScreenEvent> {
        let mut out = Vec::new();
        // A different kind of pointer took over: whatever the old one held ends where it was.
        if self.source.is_some_and(|o| o.is_pen() != s.source.is_pen() || (!s.source.is_pen() && o != s.source)) && self.down != 0 {
            out.push(ScreenEvent { kind: Kind::Up, button: button_of_bit(first_bit(self.down)), buttons: 0, raw: RawPen { buttons: 0, touching: false, pressure: 0.0, ..*s } });
            self.down = 0;
        }
        self.source = Some(s.source);
        if !s.in_range {
            // Gone: a press ends (a cancelled touch is thrown away), a hover just stops. It ends where the pointer last was, not
            // wherever the report says it went (a pen that moved off to another window), so the line doesn't jump.
            if self.down != 0 {
                let kind = if s.source == Source::Touch { Kind::Cancel } else { Kind::Up };
                out.push(ScreenEvent { kind, button: button_of_bit(first_bit(self.down)), buttons: 0, raw: RawPen { buttons: 0, touching: false, pos: self.last_pos.or(s.pos), ..*s } });
                self.down = 0;
            }
            return out;
        }
        if s.pos.is_some() {
            self.last_pos = s.pos;
        }
        let now = Self::press_of(s);
        let was = self.down;
        self.down = now;
        let ev = |kind, button, buttons| ScreenEvent { kind, button, buttons, raw: *s };
        match (was != 0, now != 0) {
            (false, true) => out.push(ev(Kind::Down, button_of_bit(first_bit(now)), now)),
            (true, true) => out.push(ev(Kind::Move, if now != was { button_of_bit(first_bit(now ^ was)) } else { -1 }, now)),
            (true, false) => out.push(ev(Kind::Up, button_of_bit(first_bit(was)), 0)),
            // A hover keeps the eraser bit so the cursor can show which end is near.
            (false, false) => out.push(ev(Kind::Move, -1, s.buttons & bits::ERASER)),
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pen(buttons: u32, touching: bool) -> RawPen {
        RawPen { buttons, touching, pressure: if touching { 0.5 } else { 0.0 }, source: Source::X11, ..Default::default() }
    }
    fn kinds(v: &[ScreenEvent]) -> Vec<(Kind, i32, u32)> {
        v.iter().map(|e| (e.kind, e.button, e.buttons)).collect()
    }

    #[test]
    fn a_pen_that_goes_away_mid_stroke_lets_go_where_it_last_was() {
        let mut e = Edges::default();
        let at = |x: f32, y: f32, touching: bool| RawPen { pos: Some([x, y]), ..pen(if touching { bits::TIP } else { 0 }, touching) };
        e.feed(&at(10.0, 10.0, true));
        e.feed(&at(20.0, 12.0, true));
        // The next report is from over another window, far away, with the tip up: the line ends at (20, 12), it doesn't jump.
        let gone = e.feed(&RawPen { in_range: false, pos: Some([800.0, 600.0]), source: Source::X11, ..Default::default() });
        assert_eq!(kinds(&gone), vec![(Kind::Up, 0, 0)]);
        assert_eq!(gone[0].raw.pos, Some([20.0, 12.0]));
        // And with no position at all, the lift is still given one.
        e.feed(&at(30.0, 30.0, true));
        let gone = e.feed(&RawPen { in_range: false, source: Source::X11, ..Default::default() });
        assert_eq!(gone[0].raw.pos, Some([30.0, 30.0]));
    }

    #[test]
    fn the_tip_goes_down_moves_and_comes_up() {
        let mut e = Edges::default();
        assert_eq!(kinds(&e.feed(&pen(0, false))), vec![(Kind::Move, -1, 0)]);
        assert_eq!(kinds(&e.feed(&pen(bits::TIP, true))), vec![(Kind::Down, 0, 1)]);
        assert_eq!(kinds(&e.feed(&pen(bits::TIP, true))), vec![(Kind::Move, -1, 1)]);
        assert_eq!(kinds(&e.feed(&pen(0, false))), vec![(Kind::Up, 0, 0)]);
    }

    #[test]
    fn a_barrel_button_over_the_page_is_a_press_of_its_own() {
        let mut e = Edges::default();
        assert_eq!(kinds(&e.feed(&pen(bits::BARREL1, false))), vec![(Kind::Down, 2, 2)]);
        // The tip joining it is a move, not a second press.
        assert_eq!(kinds(&e.feed(&pen(bits::BARREL1 | bits::TIP, true))), vec![(Kind::Move, 0, 3)]);
        // The tip lifting with the button still held is a move too: the stroke code decides what that means.
        assert_eq!(kinds(&e.feed(&pen(bits::BARREL1, false))), vec![(Kind::Move, 0, 2)]);
        assert_eq!(kinds(&e.feed(&pen(0, false))), vec![(Kind::Up, 2, 0)]);
    }

    #[test]
    fn the_second_barrel_button_is_the_middle_one() {
        let mut e = Edges::default();
        assert_eq!(kinds(&e.feed(&pen(bits::BARREL2, false))), vec![(Kind::Down, 1, 4)]);
    }

    #[test]
    fn the_tip_and_a_button_in_one_report_are_the_tip() {
        let mut e = Edges::default();
        assert_eq!(kinds(&e.feed(&pen(bits::TIP | bits::BARREL2, true))), vec![(Kind::Down, 0, 5)]);
    }

    #[test]
    fn the_eraser_end_is_a_press_only_while_it_touches() {
        let mut e = Edges::default();
        let hover = e.feed(&pen(bits::ERASER, false));
        assert_eq!(kinds(&hover), vec![(Kind::Move, -1, bits::ERASER)]);
        assert!(!e.pressed());
        let down = e.feed(&pen(bits::ERASER | bits::TIP, true));
        assert_eq!(kinds(&down), vec![(Kind::Down, 0, 33)]);
        assert_eq!(kinds(&e.feed(&pen(bits::ERASER, false))), vec![(Kind::Up, 0, 0)]);
    }

    #[test]
    fn a_pen_that_leaves_while_pressed_ends_its_stroke() {
        let mut e = Edges::default();
        e.feed(&pen(bits::TIP, true));
        let gone = e.feed(&RawPen { in_range: false, source: Source::X11, ..Default::default() });
        assert_eq!(kinds(&gone), vec![(Kind::Up, 0, 0)]);
        assert!(!e.pressed());
        // Leaving while hovering says nothing.
        assert!(e.feed(&RawPen { in_range: false, source: Source::X11, ..Default::default() }).is_empty());
    }

    #[test]
    fn a_finger_that_goes_away_is_thrown_away_not_finished() {
        let mut e = Edges::default();
        e.feed(&RawPen { buttons: 1, touching: true, source: Source::Touch, ..Default::default() });
        let gone = e.feed(&RawPen { in_range: false, source: Source::Touch, ..Default::default() });
        assert_eq!(kinds(&gone), vec![(Kind::Cancel, 0, 0)]);
    }

    #[test]
    fn a_mouse_taking_over_from_a_pen_ends_the_pens_press_first() {
        let mut e = Edges::default();
        e.feed(&pen(bits::TIP, true));
        let out = e.feed(&RawPen { source: Source::Mouse, buttons: 0, ..Default::default() });
        assert_eq!(kinds(&out), vec![(Kind::Up, 0, 0), (Kind::Move, -1, 0)]);
    }

    #[test]
    fn mouse_buttons_map_to_the_browsers_button_numbers() {
        let mut e = Edges::default();
        let m = |buttons| RawPen { source: Source::Mouse, buttons, touching: buttons & 1 != 0, ..Default::default() };
        assert_eq!(kinds(&e.feed(&m(bits::RIGHT))), vec![(Kind::Down, 2, 2)]);
        assert_eq!(kinds(&e.feed(&m(0))), vec![(Kind::Up, 2, 0)]);
        assert_eq!(kinds(&e.feed(&m(bits::MIDDLE))), vec![(Kind::Down, 1, 4)]);
    }
}
