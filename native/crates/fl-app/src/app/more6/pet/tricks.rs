//! The small tricks Quill learns as you two get closer. Each is a short routine of moves round his room, made from clips he already has, so
//! it costs no new pictures. Pure functions over plain data (a random number is passed in), tested without a window or a clock.
//!
//! Two rules it keeps, the same as the rest of his house. Tricks only ever come, never go: what he knows is worked out from how close you
//! are, and that only goes up, so being away for a month leaves him knowing everything he knew. And he never nags: he shows a trick when
//! you ask, or now and then when he feels like it while he's pottering, never to get your attention.

use super::model::{mark_seen, PetState, STAGES};
use super::potter::{Spot, TRAVEL_MS};
use crate::app::mascot::timing::Beat;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trick {
    DoubleHop,
    Bow,
    Fetch,
    Doodle,
    Lap,
    PlayDead,
}

/// In the order he learns them.
pub const TRICKS: [Trick; 6] = [Trick::DoubleHop, Trick::Bow, Trick::Fetch, Trick::Doodle, Trick::Lap, Trick::PlayDead];

impl Trick {
    pub fn id(self) -> &'static str {
        match self {
            Trick::DoubleHop => "double-hop",
            Trick::Bow => "bow",
            Trick::Fetch => "fetch",
            Trick::Doodle => "doodle",
            Trick::Lap => "lap",
            Trick::PlayDead => "play-dead",
        }
    }

    /// What it's called, in plain words.
    pub fn name(self) -> &'static str {
        match self {
            Trick::DoubleHop => "Double hop",
            Trick::Bow => "Take a bow",
            Trick::Fetch => "Fetch a pencil",
            Trick::Doodle => "Doodle on the window",
            Trick::Lap => "Show-off lap",
            Trick::PlayDead => "Play dead",
        }
    }

    /// Which step of knowing each other teaches it (`model::STAGES`).
    pub fn stage_id(self) -> &'static str {
        match self {
            Trick::DoubleHop | Trick::Bow => "friends",
            Trick::Fetch | Trick::Doodle => "good",
            Trick::Lap => "best",
            Trick::PlayDead => "always",
        }
    }

    /// The closeness at which he has it.
    pub fn learned_at(self) -> f64 {
        STAGES.iter().find(|s| s.id == self.stage_id()).map_or(f64::INFINITY, |s| s.at)
    }

    /// Said in plain words under him while he does it.
    pub fn words(self) -> &'static str {
        match self {
            Trick::DoubleHop => "Hop, hop!",
            Trick::Bow => "Taking a bow",
            Trick::Fetch => "Fetching a pencil",
            Trick::Doodle => "Doodling on the window",
            Trick::Lap => "A lap of the room",
            Trick::PlayDead => "Playing dead",
        }
    }

    /// What he says about it: the id of its set of lines.
    pub fn line_id(self) -> &'static str {
        match self {
            Trick::DoubleHop => "pet.trick.double-hop",
            Trick::Bow => "pet.trick.bow",
            Trick::Fetch => "pet.trick.fetch",
            Trick::Doodle => "pet.trick.doodle",
            Trick::Lap => "pet.trick.lap",
            Trick::PlayDead => "pet.trick.play-dead",
        }
    }
}

/// One part of a trick: where he is, what he plays, and how long it lasts (the hop to get there included).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub spot: Spot,
    pub beats: Vec<Beat>,
    pub ms: f64,
}

fn at(from: &mut Spot, spot: Spot, beats: Vec<Beat>, stay: f64) -> Step {
    let mut all = Vec::new();
    let mut ms = stay;
    // Getting somewhere is a hop first, as it is when he potters.
    if spot != *from {
        all.push(Beat::held("hop", TRAVEL_MS));
        ms += TRAVEL_MS;
    }
    all.extend(beats);
    *from = spot;
    Step { spot, beats: all, ms }
}

/// The parts of a trick, from where he stands now.
pub fn steps(t: Trick, from: Spot) -> Vec<Step> {
    let mut at_ = from;
    let f = &mut at_;
    match t {
        Trick::DoubleHop => vec![at(f, Spot::Middle, vec![Beat::held("hop", 1560.0), Beat::new("cheer")], 3200.0)],
        Trick::Bow => vec![at(f, Spot::Middle, vec![Beat::held("wave", 1600.0), Beat::new("cheer")], 3600.0)],
        Trick::Fetch => vec![
            at(f, Spot::Desk, vec![Beat::held("holding", 2000.0)], 2000.0),
            at(f, Spot::Middle, vec![Beat::held("holding", 1600.0), Beat::new("cheer")], 3400.0),
        ],
        Trick::Doodle => vec![at(f, Spot::Window, vec![Beat::held("draw", 4000.0), Beat::held("point", 1400.0), Beat::new("cheer")], 6400.0)],
        Trick::Lap => vec![
            at(f, Spot::Bowl, vec![Beat::held("idle", 300.0)], 300.0),
            at(f, Spot::Desk, vec![Beat::held("hop", 300.0)], 300.0),
            at(f, Spot::Window, vec![Beat::held("hop", 300.0)], 300.0),
            at(f, Spot::Bed, vec![Beat::held("hop", 300.0)], 300.0),
            at(f, Spot::Middle, vec![Beat::new("cheer")], 3000.0),
        ],
        Trick::PlayDead => vec![at(f, Spot::Middle, vec![Beat::held("oops", 1400.0), Beat::held("dazed", 2600.0), Beat::new("wake"), Beat::new("cheer")], 8000.0)],
    }
}

/// How long a whole trick takes, from where he is.
#[cfg(test)]
pub fn total_ms(t: Trick, from: Spot) -> f64 {
    steps(t, from).iter().map(|s| s.ms).sum()
}

/// The tricks he has at this closeness. Only ever more as it goes up.
pub fn known(closeness: f64) -> Vec<Trick> {
    TRICKS.into_iter().filter(|t| closeness >= t.learned_at()).collect()
}

/// The next one he'll learn, and how far there is to go. None once he has them all.
pub fn next_to_learn(closeness: f64) -> Option<(Trick, f64)> {
    TRICKS.into_iter().filter(|t| closeness < t.learned_at()).map(|t| (t, t.learned_at() - closeness)).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The mark in what he's kept that says you've been told he learned this.
pub fn mark(t: Trick) -> String {
    format!("trick:{}", t.id())
}

/// The ones he has that you haven't been told about yet, in the order he learned them.
pub fn to_announce(pet: &PetState) -> Vec<Trick> {
    known(pet.closeness).into_iter().filter(|t| !pet.seen.contains(&mark(*t))).collect()
}

/// Marks every trick he has as told. Returns the newest one, the one he shows off, when there was any news.
pub fn announce(pet: &PetState) -> Option<(PetState, Trick)> {
    let news = to_announce(pet);
    let newest = *news.last()?;
    let mut next = pet.clone();
    for t in news {
        next = mark_seen(&next, &mark(t));
    }
    Some((next, newest))
}

/// One he'll do next: never the one he just did, unless it's the only one he has.
pub fn pick(have: &[Trick], last: Option<Trick>, rng: &mut dyn FnMut() -> f64) -> Option<Trick> {
    let pool: Vec<Trick> = have.iter().copied().filter(|t| Some(*t) != last).collect();
    let pool = if pool.is_empty() { have.to_vec() } else { pool };
    if pool.is_empty() {
        return None;
    }
    Some(pool[((rng() * pool.len() as f64) as usize).min(pool.len() - 1)])
}

/// How likely he is to do one by himself when a moment of pottering is over.
pub const OF_HIS_OWN: f64 = 0.16;

/// A trick under way.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub trick: Trick,
    parts: Vec<Step>,
    idx: usize,
    left: f64,
}

impl Run {
    pub fn start(trick: Trick, from: Spot) -> Run {
        let parts = steps(trick, from);
        let left = parts[0].ms;
        Run { trick, parts, idx: 0, left }
    }

    pub fn part(&self) -> &Step {
        &self.parts[self.idx]
    }

    /// Where he ends up, for the potter to carry on from.
    pub fn last_spot(&self) -> Spot {
        self.parts[self.parts.len() - 1].spot
    }

    /// Moves `dt` ms on. None when it's over.
    pub fn advance(mut self, mut dt: f64) -> Option<Run> {
        while dt >= self.left {
            dt -= self.left;
            self.idx += 1;
            if self.idx >= self.parts.len() {
                return None;
            }
            self.left = self.parts[self.idx].ms;
        }
        self.left -= dt;
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::more6::pet::potter::seeded;

    const ANIMS: [&str; 18] = ["idle", "wave", "talk", "point", "cheer", "think", "draw", "sleep", "oops", "sad", "wave-sad", "dazed", "wake", "deep-sleep", "eat", "hop", "nuzzle", "holding"];

    fn pet(closeness: f64) -> PetState {
        PetState { closeness, ..PetState::default() }
    }

    #[test]
    fn he_learns_them_as_you_get_closer_and_never_forgets() {
        assert!(known(0.0).is_empty() && known(29.0).is_empty());
        assert_eq!(known(30.0), vec![Trick::DoubleHop, Trick::Bow]);
        assert_eq!(known(120.0).len(), 4);
        assert_eq!(known(350.0).len(), 5);
        assert_eq!(known(900.0), TRICKS.to_vec());
        let mut last = 0;
        for c in 0..1200 {
            let n = known(c as f64).len();
            assert!(n >= last, "it only ever goes up");
            last = n;
        }
    }

    #[test]
    fn what_comes_next_is_the_nearest_one_and_it_ends() {
        let (t, to_go) = next_to_learn(0.0).unwrap();
        assert_eq!((t, to_go), (Trick::DoubleHop, 30.0));
        assert_eq!(next_to_learn(100.0).map(|(t, g)| (t, g)), Some((Trick::Fetch, 20.0)));
        assert!(next_to_learn(900.0).is_none());
    }

    #[test]
    fn every_trick_uses_clips_he_has_and_runs_a_sensible_time() {
        for t in TRICKS {
            for from in crate::app::more6::pet::potter::SPOTS {
                let parts = steps(t, from);
                assert!(!parts.is_empty());
                for p in &parts {
                    assert!(p.ms >= 300.0);
                    assert!(!p.beats.is_empty());
                    for b in &p.beats {
                        assert!(ANIMS.contains(&b.anim.as_str()), "{} uses {}", t.id(), b.anim);
                    }
                    if p.beats[0].anim == "hop" && p.beats[0].hold == Some(TRAVEL_MS) {
                        assert!(p.ms >= TRAVEL_MS);
                    }
                }
                let total = total_ms(t, from);
                assert!((3000.0..=16000.0).contains(&total), "{} takes {total}", t.id());
            }
        }
    }

    #[test]
    fn a_step_that_changes_place_starts_with_the_hop() {
        let parts = steps(Trick::Fetch, Spot::Bed);
        assert_eq!(parts[0].spot, Spot::Desk);
        assert_eq!(parts[0].beats[0], Beat::held("hop", TRAVEL_MS));
        let already = steps(Trick::Fetch, Spot::Desk);
        assert_ne!(already[0].beats[0], Beat::held("hop", TRAVEL_MS));
    }

    #[test]
    fn tricks_are_told_once_and_the_newest_is_the_one_he_shows() {
        let p = pet(125.0);
        assert_eq!(to_announce(&p).len(), 4);
        let (next, newest) = announce(&p).unwrap();
        assert_eq!(newest, Trick::Doodle);
        assert!(to_announce(&next).is_empty());
        assert!(announce(&next).is_none());
        // Getting closer brings the next news, and only that.
        let later = PetState { closeness: 400.0, ..next };
        assert_eq!(to_announce(&later), vec![Trick::Lap]);
        // Nothing for someone he's only just met.
        assert!(announce(&pet(5.0)).is_none());
    }

    #[test]
    fn he_never_does_the_same_one_twice_running_unless_it_is_all_he_has() {
        let mut rng = seeded(5);
        let have = known(400.0);
        let mut last = None;
        for _ in 0..300 {
            let t = pick(&have, last, &mut rng).unwrap();
            assert_ne!(Some(t), last);
            last = Some(t);
        }
        let one = [Trick::Bow];
        assert_eq!(pick(&one, Some(Trick::Bow), &mut rng), Some(Trick::Bow));
        assert!(pick(&[], None, &mut rng).is_none());
    }

    #[test]
    fn a_run_goes_through_its_parts_and_ends() {
        let mut run = Run::start(Trick::Fetch, Spot::Middle);
        assert_eq!(run.part().spot, Spot::Desk);
        let first = run.part().ms;
        run = run.advance(first - 1.0).unwrap();
        assert_eq!(run.part().spot, Spot::Desk);
        run = run.advance(1.0).unwrap();
        assert_eq!(run.part().spot, Spot::Middle);
        assert_eq!(run.last_spot(), Spot::Middle);
        assert!(run.advance(1e6).is_none());
    }

    #[test]
    fn a_big_jump_in_time_skips_whole_parts_without_getting_stuck() {
        let run = Run::start(Trick::Lap, Spot::Middle);
        let total = total_ms(Trick::Lap, Spot::Middle);
        assert!(run.clone().advance(total - 10.0).is_some());
        assert!(run.advance(total).is_none());
    }

    #[test]
    fn every_trick_has_its_lines() {
        for t in TRICKS {
            assert!(!crate::app::mascot::lines::lines(t.line_id(), &[]).is_empty(), "{}", t.id());
            assert!(!t.name().contains('\u{2014}') && !t.words().contains('\u{2014}'));
        }
    }
}
