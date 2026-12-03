//! What Quill does when nothing is going on: he potters round his room (`src/quillpet/potter.ts`). Pure functions over plain data (a random
//! number is passed in), so the whole thing is tested without a window or a clock.
//!
//! Two rules it is built around. Nothing here ever makes him worse off: there is no hunger, no tiredness and no counter that grows while
//! you're away, because the clock that moves him on only runs while the panel is on screen. And it must not read as a loop: no repeats back
//! to back, whatever he did lately is less likely, where he goes and for how long both vary, and a few doings have more than one way.

// The brain (`brain.rs`) decides what he does now. This is today's dice roll, kept as it was because the goldens hold it to the original.
#![allow(dead_code)]

use crate::app::mascot::timing::Beat;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doing {
    Wander,
    Draw,
    Window,
    Eat,
    Nap,
    Hop,
    Admire,
    Rest,
    Play,
}

pub const DOINGS: [Doing; 9] = [Doing::Wander, Doing::Draw, Doing::Window, Doing::Eat, Doing::Nap, Doing::Hop, Doing::Admire, Doing::Rest, Doing::Play];

/// The places in his room, as how far along it they are (0 is the left wall, 1 the right).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Bed,
    Window,
    Middle,
    Desk,
    Bowl,
}

pub const SPOTS: [Spot; 5] = [Spot::Bed, Spot::Window, Spot::Middle, Spot::Desk, Spot::Bowl];

impl Spot {
    pub fn x(self) -> f32 {
        match self {
            Spot::Bed => 0.14,
            Spot::Window => 0.36,
            Spot::Middle => 0.52,
            Spot::Desk => 0.72,
            Spot::Bowl => 0.88,
        }
    }
    /// The word the saved file uses for it.
    pub fn word(self) -> &'static str {
        match self {
            Spot::Bed => "bed",
            Spot::Window => "window",
            Spot::Middle => "middle",
            Spot::Desk => "desk",
            Spot::Bowl => "bowl",
        }
    }
    pub fn from_word(w: &str) -> Option<Spot> {
        SPOTS.into_iter().find(|s| s.word() == w)
    }
}

/// The hop he makes to get somewhere, as long as the clip.
pub const TRAVEL_MS: f64 = 780.0;

/// A moment of pottering: what he's doing, where, for how long, and the clips that show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub doing: Doing,
    pub spot: Spot,
    /// What to play, travel first when he's changing place. The last beat stays on.
    pub beats: Vec<Beat>,
    /// How long he stays at it, in ms. Always whole seconds, since the clock ticks once a second.
    pub ms: f64,
    /// Said in plain words under him.
    pub words: &'static str,
}

/// What's true right now that changes what he fancies.
#[derive(Clone, Copy, Debug, Default)]
pub struct PotterCtx {
    /// Whether he has tasted any colours, which is what he eats and admires.
    pub has_colours: bool,
    /// Milliseconds since anyone touched anything: the longer it's been quiet, the more he fancies a nap.
    pub since_input: f64,
    /// Whether a toy of yours is on his floor. Without one he has nothing to play with.
    pub has_toy: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Potter {
    pub mv: Move,
    /// ms left on this move.
    pub left: f64,
    /// What he did lately, newest last. Only used to vary the next thing.
    pub history: Vec<Doing>,
}

/// How many of his recent doings count against doing the same again.
pub const MEMORY: usize = 6;

fn weight(d: Doing) -> f64 {
    match d {
        Doing::Wander => 3.0,
        Doing::Draw => 2.5,
        Doing::Window => 2.5,
        Doing::Eat => 1.5,
        Doing::Nap => 1.2,
        Doing::Hop => 1.0,
        Doing::Admire => 1.2,
        Doing::Rest => 2.0,
        Doing::Play => 2.0,
    }
}

/// How long each doing lasts, in whole seconds (min, max).
fn seconds(d: Doing) -> (u32, u32) {
    match d {
        Doing::Wander => (3, 6),
        Doing::Draw => (8, 16),
        Doing::Window => (8, 18),
        Doing::Eat => (5, 9),
        Doing::Nap => (12, 26),
        Doing::Hop => (2, 4),
        Doing::Admire => (6, 10),
        Doing::Rest => (4, 10),
        Doing::Play => (6, 12),
    }
}

/// A nap this long is a proper curl-up.
const LONG_NAP_MS: f64 = 18_000.0;

fn between((lo, hi): (u32, u32), rng: &mut dyn FnMut() -> f64) -> u32 {
    lo + (rng() * (hi - lo + 1) as f64).floor() as u32
}

fn pick<T: Copy>(xs: &[T], rng: &mut dyn FnMut() -> f64) -> T {
    xs[(xs.len() - 1).min((rng() * xs.len() as f64).floor() as usize)]
}

/// The doings the next one is picked from, with how much he fancies each.
pub fn weights(history: &[Doing], ctx: &PotterCtx) -> Vec<(Doing, f64)> {
    let recent = &history[history.len().saturating_sub(MEMORY)..];
    let mut out = Vec::new();
    for d in DOINGS {
        // Never the same as a moment ago, and the more he did it lately, the less he fancies it.
        if recent.last() == Some(&d) {
            continue;
        }
        // Eating and admiring are about the colours he's tasted, so without any they aren't on the list.
        if matches!(d, Doing::Eat | Doing::Admire) && !ctx.has_colours {
            continue;
        }
        // Play is with the toy of yours on his floor, so with none there is nothing to play with.
        if d == Doing::Play && !ctx.has_toy {
            continue;
        }
        let mut w = weight(d) * 0.35f64.powi(recent.iter().filter(|r| **r == d).count() as i32);
        if d == Doing::Nap {
            w *= if ctx.since_input > 30_000.0 {
                2.0
            } else if ctx.since_input < 8_000.0 {
                0.4
            } else {
                1.0
            };
        }
        out.push((d, w));
    }
    out
}

fn choose_doing(history: &[Doing], ctx: &PotterCtx, rng: &mut dyn FnMut() -> f64) -> Doing {
    let w = weights(history, ctx);
    let mut r = rng() * w.iter().map(|(_, x)| x).sum::<f64>();
    for (d, x) in &w {
        r -= x;
        if r < 0.0 {
            return *d;
        }
    }
    w.last().map(|(d, _)| *d).unwrap_or(Doing::Rest)
}

/// One way of doing a thing, so the same doing doesn't look the same every time.
fn variant(doing: Doing, ms: f64, rng: &mut dyn FnMut() -> f64) -> (Vec<Beat>, &'static str) {
    match doing {
        Doing::Wander => (vec![Beat::new(if rng() < 0.7 { "idle" } else { "think" })], pick(&["Having a wander", "Pottering about", "Taking a stroll"], rng)),
        Doing::Draw => (vec![Beat::new("draw")], pick(&["Drawing something", "Doodling at his desk"], rng)),
        Doing::Window => {
            // Now and then something goes by outside and he points at it.
            if rng() < 0.25 {
                (vec![Beat::new("point")], pick(&["Spotted something outside"], rng))
            } else {
                (vec![Beat::new(if rng() < 0.6 { "think" } else { "idle" })], pick(&["Looking out of the window", "Watching the clouds"], rng))
            }
        }
        Doing::Eat => (vec![Beat::new("eat")], pick(&["Having a snack", "Munching a pencil colour"], rng)),
        Doing::Nap => {
            // He nuzzles into the cushion first, and a long nap goes properly under.
            let long = ms >= LONG_NAP_MS;
            (vec![Beat::held("nuzzle", 2400.0), Beat::new(if long { "deep-sleep" } else { "sleep" })], if long { pick(&["Curled up for a snooze"], rng) } else { pick(&["Having a nap"], rng) })
        }
        Doing::Hop => (vec![Beat::new("hop"), Beat::new("idle")], pick(&["Hopping for no reason"], rng)),
        Doing::Admire => (vec![Beat::new("holding")], pick(&["Admiring a pencil"], rng)),
        Doing::Rest => (vec![Beat::new("idle")], pick(&["Having a sit", "Thinking about nothing"], rng)),
        Doing::Play => {
            let second = if rng() < 0.5 { "point" } else { "idle" };
            (vec![Beat::new("hop"), Beat::new(second)], pick(&["Playing with your sprite", "Having a go with your toy", "Batting your sprite about"], rng))
        }
    }
}

/// Where a doing happens. Wandering goes somewhere else; the rest stay put unless they belong somewhere.
fn spot_for(doing: Doing, from: Spot, rng: &mut dyn FnMut() -> f64) -> Spot {
    match doing {
        Doing::Draw => Spot::Desk,
        Doing::Window => Spot::Window,
        Doing::Eat => Spot::Bowl,
        Doing::Nap => Spot::Bed,
        Doing::Play => Spot::Middle,
        Doing::Wander => {
            let others: Vec<Spot> = SPOTS.into_iter().filter(|s| *s != from).collect();
            pick(&others, rng)
        }
        _ => from,
    }
}

/// The next thing he does, from where he is and what he did lately.
pub fn pick_next(history: &[Doing], from: Spot, ctx: &PotterCtx, rng: &mut dyn FnMut() -> f64) -> Move {
    let doing = choose_doing(history, ctx, rng);
    let spot = spot_for(doing, from, rng);
    let stay = between(seconds(doing), rng) as f64 * 1000.0;
    let (anim, words) = variant(doing, stay, rng);
    // Getting there is a hop. It's part of the move's time, so a long walk doesn't make him late for the next thing.
    let beats = if spot == from {
        anim
    } else {
        let mut b = vec![Beat::held("hop", TRAVEL_MS)];
        b.extend(anim);
        b
    };
    Move { doing, spot, beats, ms: stay, words }
}

/// Where he starts: sitting in the middle for a few seconds, so opening the panel doesn't set him off at once.
pub fn start_potter() -> Potter {
    Potter { mv: Move { doing: Doing::Rest, spot: Spot::Middle, beats: vec![Beat::new("idle")], ms: 5000.0, words: "Pottering about" }, left: 5000.0, history: vec![] }
}

/// Moves `dt` ms on. When the move is over the next one is picked.
pub fn step_potter(p: &Potter, dt: f64, ctx: &PotterCtx, rng: &mut dyn FnMut() -> f64) -> Potter {
    let left = p.left - dt;
    if left > 0.0 {
        return Potter { left, ..p.clone() };
    }
    let mut history = p.history.clone();
    history.push(p.mv.doing);
    let skip = history.len().saturating_sub(MEMORY);
    history.drain(..skip);
    let mv = pick_next(&history, p.mv.spot, ctx, rng);
    Potter { left: mv.ms, mv, history }
}

/// A small seeded random number generator, for tests and for the variety check (the same one as today's).
pub fn seeded(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }
}

// ---------------------------------------------------------------- when he potters at all

/// Everything that decides whether the clock runs.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    /// A Quill is actually being drawn in his house (the pet is on, Show Quill is on).
    pub shown: bool,
    /// The panel is on screen: open, and not folded out of sight.
    pub on_screen: bool,
    /// The window has focus.
    pub focused: bool,
    /// The animation is playing. Playback gets every bit of the machine.
    pub playing: bool,
    /// Reduced motion is on.
    pub reduced: bool,
}

/// Whether the once-a-second clock runs at all. When it doesn't, there is no timer: not a slow one, none.
pub fn clock_runs(g: Gate) -> bool {
    g.shown && g.on_screen && g.focused && !g.playing
}

/// Whether he moves about. With reduced motion he settles in the middle and stays put.
pub fn potters(g: Gate) -> bool {
    clock_runs(g) && !g.reduced
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(colours: bool, toy: bool) -> PotterCtx {
        PotterCtx { has_colours: colours, since_input: 12_000.0, has_toy: toy }
    }

    #[test]
    fn the_same_thing_never_comes_twice_running() {
        let mut rng = seeded(7);
        let mut p = start_potter();
        let mut last = p.mv.doing;
        for _ in 0..400 {
            p = step_potter(&p, p.left, &ctx(true, true), &mut rng);
            assert_ne!(p.mv.doing, last);
            last = p.mv.doing;
        }
    }

    #[test]
    fn eating_needs_colours_and_playing_needs_a_toy() {
        let none = weights(&[], &ctx(false, false));
        assert!(none.iter().all(|(d, _)| !matches!(d, Doing::Eat | Doing::Admire | Doing::Play)));
        let all = weights(&[], &ctx(true, true));
        assert_eq!(all.len(), DOINGS.len());
    }

    #[test]
    fn what_he_did_a_lot_lately_he_fancies_less() {
        let fresh = weights(&[], &ctx(true, true));
        let tired = weights(&[Doing::Draw, Doing::Rest, Doing::Draw, Doing::Window], &ctx(true, true));
        let of = |w: &[(Doing, f64)], d| w.iter().find(|(x, _)| *x == d).map(|(_, w)| *w).unwrap();
        assert!(of(&tired, Doing::Draw) < of(&fresh, Doing::Draw) / 5.0);
        assert_eq!(of(&tired, Doing::Wander), of(&fresh, Doing::Wander));
    }

    #[test]
    fn a_nap_is_fancied_more_when_it_has_been_quiet() {
        let w = |s: f64| weights(&[], &PotterCtx { since_input: s, ..ctx(true, true) }).into_iter().find(|(d, _)| *d == Doing::Nap).unwrap().1;
        assert!(w(40_000.0) > w(12_000.0) && w(12_000.0) > w(2_000.0));
    }

    #[test]
    fn every_move_lasts_whole_seconds_and_a_walk_starts_with_the_hop() {
        let mut rng = seeded(3);
        for i in 0..200 {
            let from = SPOTS[i % 5];
            let m = pick_next(&[], from, &ctx(true, true), &mut rng);
            assert_eq!(m.ms % 1000.0, 0.0);
            if m.spot != from {
                assert_eq!(m.beats[0], Beat::held("hop", TRAVEL_MS));
            }
        }
    }

    #[test]
    fn he_goes_where_each_doing_belongs() {
        let mut rng = seeded(11);
        for _ in 0..300 {
            let m = pick_next(&[], Spot::Middle, &ctx(true, true), &mut rng);
            match m.doing {
                Doing::Draw => assert_eq!(m.spot, Spot::Desk),
                Doing::Window => assert_eq!(m.spot, Spot::Window),
                Doing::Eat => assert_eq!(m.spot, Spot::Bowl),
                Doing::Nap => assert_eq!(m.spot, Spot::Bed),
                Doing::Wander => assert_ne!(m.spot, Spot::Middle),
                _ => {}
            }
        }
    }

    #[test]
    fn it_moves_on_only_when_the_move_is_over() {
        let p = start_potter();
        let mut rng = seeded(1);
        assert_eq!(step_potter(&p, 1000.0, &ctx(true, true), &mut rng).mv, p.mv);
        assert_ne!(step_potter(&p, 5000.0, &ctx(true, true), &mut rng).mv, p.mv);
    }

    #[test]
    fn the_clock_only_runs_while_someone_could_see_it() {
        let g = Gate { shown: true, on_screen: true, focused: true, playing: false, reduced: false };
        assert!(clock_runs(g) && potters(g));
        assert!(!clock_runs(Gate { playing: true, ..g }));
        assert!(!clock_runs(Gate { focused: false, ..g }));
        assert!(!clock_runs(Gate { on_screen: false, ..g }));
        assert!(!clock_runs(Gate { shown: false, ..g }));
        assert!(clock_runs(Gate { reduced: true, ..g }) && !potters(Gate { reduced: true, ..g }));
    }

    #[test]
    fn the_random_numbers_are_the_same_ones_today_makes() {
        // The first three of seed 1 in today's `seeded`, so a room reads the same in both.
        let mut r = seeded(1);
        let got = [r(), r(), r()];
        for (g, want) in got.iter().zip([0.6270739405881613, 0.002735721180215478, 0.5274470399599522]) {
            assert!((g - want).abs() < 1e-12, "{g} vs {want}");
        }
    }
}
