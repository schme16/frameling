//! What he notices on the canvas (`src/quillpet/watch.ts`): a change you made, an Undo, playing, a save. Pure on purpose: the window reads
//! the store each frame into a [`Seen`], [`Watch::step`] says what happened, and [`super::Shared::canvas`] tells him. Opening a file
//! isn't you drawing, so it never counts.

use std::collections::VecDeque;
use std::time::Instant;

/// How long a run of Undos counts together, in milliseconds.
pub const BURST_MS: f64 = 8000.0;
/// This many Undos inside that time reads as a struggle: he keeps quiet and is gentle.
#[allow(dead_code)]
pub const BURST_AT: usize = 4;
/// A change only earns closeness this often, so a stroke is worth the same as a sketch.
pub const DREW_EVERY_MS: f64 = 2000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PulseKind {
    Stroke,
    Undo,
    Save,
    Export,
}

/// The last thing that happened on the canvas, and what kind of layer it was on, for Phase 1's brain to read.
#[derive(Clone, PartialEq, Debug)]
pub struct CanvasPulse {
    pub at: Instant,
    pub kind: PulseKind,
    pub layer_kind: String,
}

/// Undos in a sliding window of [`BURST_MS`].
#[derive(Default, Debug)]
pub struct UndoBurst {
    stamps: VecDeque<f64>,
}

impl UndoBurst {
    pub fn note(&mut self, now_ms: f64) {
        self.stamps.push_back(now_ms);
        self.trim(now_ms);
    }

    fn trim(&mut self, now_ms: f64) {
        while self.stamps.front().is_some_and(|t| now_ms - t > BURST_MS) {
            self.stamps.pop_front();
        }
    }

    /// How many Undos in the last [`BURST_MS`].
    #[allow(dead_code)]
    pub fn count(&mut self, now_ms: f64) -> usize {
        self.trim(now_ms);
        self.stamps.len()
    }

    /// Four or more in the window: it isn't going well, and he'd best be gentle.
    #[allow(dead_code)]
    pub fn struggling(&mut self, now_ms: f64) -> bool {
        self.count(now_ms) >= BURST_AT
    }
}

/// What the window sees of the drawing this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub doc_version: u64,
    pub loads: u64,
    pub undos: u64,
    pub playing: bool,
    pub dirty: bool,
}

/// What changed since the frame before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// A drawing was put in (opened, new, a template): not you drawing.
    pub opened: bool,
    /// You changed the drawing (a stroke, an edit, an Undo or a Redo).
    pub edited: bool,
    pub undid: bool,
    /// Worth closeness this time (at most once in [`DREW_EVERY_MS`]).
    pub drew: bool,
    /// Playback has just started.
    pub played: bool,
}

#[derive(Default)]
pub struct Watch {
    last: Option<Seen>,
    last_drew: f64,
}

impl Watch {
    pub fn new() -> Watch {
        Watch { last: None, last_drew: f64::NEG_INFINITY }
    }

    pub fn step(&mut self, seen: &Seen, now_ms: f64) -> Step {
        let mut out = Step::default();
        let Some(prev) = self.last.replace(seen.clone()) else { return out };
        if seen.loads != prev.loads {
            out.opened = true;
            return out;
        }
        if seen.doc_version != prev.doc_version {
            if seen.undos != prev.undos {
                out.undid = true;
                out.edited = true;
            } else if seen.dirty {
                // A change that isn't yours (a copy's new id on Save as) leaves the drawing as clean as it was.
                out.edited = true;
            }
        }
        if out.edited && now_ms - self.last_drew >= DREW_EVERY_MS {
            self.last_drew = now_ms;
            out.drew = true;
        }
        out.played = seen.playing && !prev.playing;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(v: u64) -> Seen {
        Seen { doc_version: v, dirty: true, ..Default::default() }
    }

    #[test]
    fn four_undos_inside_eight_seconds_is_a_struggle_and_older_ones_roll_off() {
        let mut b = UndoBurst::default();
        for t in [0.0, 1000.0, 2000.0] {
            b.note(t);
        }
        assert!(!b.struggling(2500.0), "three is just tidying up");
        b.note(3000.0);
        assert!(b.struggling(3000.0));
        // The first one is more than eight seconds old by now.
        assert_eq!(b.count(8500.0), 3);
        assert!(!b.struggling(8500.0));
        assert_eq!(b.count(30_000.0), 0);
    }

    #[test]
    fn the_first_look_only_remembers_and_a_change_you_made_is_a_stroke() {
        let mut w = Watch::new();
        assert_eq!(w.step(&seen(5), 0.0), Step::default());
        let s = w.step(&seen(6), 10.0);
        assert!(s.edited && s.drew && !s.undid && !s.opened);
    }

    #[test]
    fn opening_a_file_is_not_you_drawing() {
        let mut w = Watch::new();
        w.step(&seen(1), 0.0);
        let s = w.step(&Seen { doc_version: 2, loads: 1, dirty: true, ..Default::default() }, 10.0);
        assert!(s.opened && !s.edited && !s.drew);
        // The change after it is yours again.
        let s = w.step(&Seen { doc_version: 3, loads: 1, dirty: true, ..Default::default() }, 20.0);
        assert!(s.edited);
    }

    #[test]
    fn a_change_that_leaves_the_file_clean_is_not_yours() {
        let mut w = Watch::new();
        w.step(&seen(1), 0.0);
        let s = w.step(&Seen { doc_version: 2, dirty: false, ..Default::default() }, 10.0);
        assert!(!s.edited);
    }

    #[test]
    fn an_undo_counts_as_a_change_and_says_so() {
        let mut w = Watch::new();
        w.step(&seen(1), 0.0);
        let s = w.step(&Seen { doc_version: 2, undos: 1, dirty: true, ..Default::default() }, 10.0);
        assert!(s.undid && s.edited);
    }

    #[test]
    fn closeness_is_only_earned_once_in_two_seconds() {
        let mut w = Watch::new();
        w.step(&seen(1), 0.0);
        assert!(w.step(&seen(2), 100.0).drew);
        assert!(!w.step(&seen(3), 900.0).drew);
        let s = w.step(&seen(4), 2200.0);
        assert!(s.drew && s.edited);
    }

    #[test]
    fn playing_is_noticed_once_when_it_starts() {
        let mut w = Watch::new();
        w.step(&seen(1), 0.0);
        let on = Seen { doc_version: 1, playing: true, ..Default::default() };
        assert!(w.step(&on, 10.0).played);
        assert!(!w.step(&on, 20.0).played);
    }
}
