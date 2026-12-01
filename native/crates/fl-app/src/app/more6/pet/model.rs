//! Quill as a pet: what he remembers and how he's feeling (`src/quillpet/model.ts`). Pure functions over plain data, so the whole thing
//! can be tested without a window, a clock or a store.
//!
//! The one rule it is built around: **nothing here ever makes Quill worse off.** Closeness only goes up, there is no meter that drains
//! while you're away, and there is no unhappy mood to fall into. Come back after a month and he's delighted, not sulking.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A thing you gave him: a drawing of yours, kept as a small picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PetThing {
    pub id: String,
    /// What it was called when you gave it (the layer's, the drawing's, or what you typed).
    pub name: String,
    /// A small PNG data URL, kept little on purpose.
    pub picture: String,
    /// When you gave it, ms since 1970.
    #[serde(rename = "givenAt")]
    pub given_at: f64,
    /// The shapes themselves, for the newest few things only (see `MAX_SOURCES`), so he can make something back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
}

/// Something Quill made for you, out of a drawing you gave him.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Present {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub picture: String,
    pub source: Value,
    pub seed: f64,
    #[serde(rename = "madeAt")]
    pub made_at: f64,
    /// True once you've opened it. He never once asks why you haven't.
    #[serde(default)]
    pub opened: bool,
}

/// Everything Quill remembers between runs (the same file the Electron app keeps in its local storage, as JSON).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PetState {
    #[serde(rename = "metAt", default)]
    pub met_at: f64,
    #[serde(default)]
    pub closeness: f64,
    #[serde(default)]
    pub days: f64,
    #[serde(rename = "lastDay", default)]
    pub last_day: String,
    #[serde(default)]
    pub things: Vec<PetThing>,
    #[serde(default)]
    pub colours: Vec<String>,
    #[serde(default)]
    pub seen: Vec<String>,
    #[serde(default)]
    pub presents: Vec<Present>,
    #[serde(rename = "lastPresentAt", default)]
    pub last_present_at: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lately: Option<Value>,
}

impl Default for PetState {
    fn default() -> PetState {
        PetState { met_at: 0.0, closeness: 0.0, days: 0.0, last_day: String::new(), things: vec![], colours: vec![], seen: vec![], presents: vec![], last_present_at: 0.0, lately: None }
    }
}

/// How many things and colours he keeps. Old ones drop off the front, nothing is ever taken as a punishment.
pub const MAX_THINGS: usize = 24;
pub const MAX_COLOURS: usize = 12;
/// How many things keep their shapes as well as their picture.
pub const MAX_SOURCES: usize = 3;
/// How many of his presents are kept (the presents he makes come with the crayon work, still to port).
#[allow(dead_code)]
pub const MAX_PRESENTS: usize = 8;

/// Something that happened that Quill would care about. The parts that tell him of finishing, quests and colours come later.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum PetEvent {
    Drew,
    Played,
    Finished,
    Quest,
    Petted,
    Gave(PetThing),
    Fed(String),
    Noticed(String),
    Visited,
}

impl PetEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            PetEvent::Drew => "drew",
            PetEvent::Played => "played",
            PetEvent::Finished => "finished",
            PetEvent::Quest => "quest",
            PetEvent::Petted => "petted",
            PetEvent::Gave(_) => "gave",
            PetEvent::Fed(_) => "fed",
            PetEvent::Noticed(_) => "noticed",
            PetEvent::Visited => "visited",
        }
    }

    /// What each is worth, and how many times a day it can count. The cap is there so closeness means "we've been at this a while", not
    /// "you left the app open".
    fn worth(&self) -> (f64, u32) {
        match self {
            PetEvent::Drew => (1.0, 40),
            PetEvent::Played => (1.0, 10),
            PetEvent::Finished => (5.0, 8),
            PetEvent::Quest => (10.0, 20),
            PetEvent::Petted => (1.0, 20),
            PetEvent::Gave(_) => (4.0, 12),
            PetEvent::Fed(_) => (2.0, 12),
            // A colour he picks up just by watching you draw. Worth nothing, so drawing can't be used to farm closeness.
            PetEvent::Noticed(_) => (0.0, 0),
            PetEvent::Visited => (3.0, 1),
        }
    }
}

/// How many of each kind have counted today. Kept beside the saved state, not in it: a new day starts empty.
pub type DayCount = std::collections::BTreeMap<String, u32>;

pub struct Applied {
    pub pet: PetState,
    pub count: DayCount,
    /// Points actually added (0 when the day's cap for that kind is used up).
    pub gained: f64,
}

/// The day an instant falls on, in the person's own time zone, as `YYYY-MM-DD`.
pub fn day_key(at: f64, tz: &jiff::tz::TimeZone) -> String {
    let z = jiff::Timestamp::from_millisecond(at as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(tz.clone());
    format!("{:04}-{:02}-{:02}", z.year(), z.month(), z.day())
}

/// Whole days between two instants, by the day they fall on, never negative.
#[allow(dead_code)]
pub fn days_between(from: f64, to: f64, tz: &jiff::tz::TimeZone) -> f64 {
    if from == 0.0 || to <= from {
        return 0.0;
    }
    let day = |ms: f64| {
        let z = jiff::Timestamp::from_millisecond(ms as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(tz.clone());
        jiff::civil::date(z.year(), z.month(), z.day()).to_zoned(jiff::tz::TimeZone::UTC).map(|d| d.timestamp().as_millisecond() as f64).unwrap_or(0.0)
    };
    ((day(to) - day(from)) / 86_400_000.0).round().max(0.0)
}

/// Takes in something that happened and gives back what Quill remembers now. Never lowers anything.
pub fn apply(pet: &PetState, count: &DayCount, ev: &PetEvent, at: f64, tz: &jiff::tz::TimeZone) -> Applied {
    let day = day_key(at, tz);
    // A new day: the caps start again, and the day itself counts once.
    let fresh = pet.last_day != day;
    let mut c: DayCount = if fresh { DayCount::new() } else { count.clone() };
    let mut next = pet.clone();
    if fresh {
        next.last_day = day;
        next.days += 1.0;
    }
    if next.met_at == 0.0 {
        next.met_at = at;
    }
    let (points, per_day) = ev.worth();
    let used = c.get(ev.kind()).copied().unwrap_or(0);
    let gained = if used >= per_day { 0.0 } else { points };
    if gained > 0.0 {
        c.insert(ev.kind().to_string(), used + 1);
    }
    match ev {
        PetEvent::Gave(thing) => {
            next.things.retain(|t| t.id != thing.id);
            next.things.push(thing.clone());
            let skip = next.things.len().saturating_sub(MAX_THINGS);
            next.things.drain(..skip);
            next.things = keep_newest_sources(next.things, MAX_SOURCES);
        }
        PetEvent::Fed(colour) | PetEvent::Noticed(colour) => {
            next.colours.retain(|x| !x.eq_ignore_ascii_case(colour));
            next.colours.push(colour.clone());
            let skip = next.colours.len().saturating_sub(MAX_COLOURS);
            next.colours.drain(..skip);
        }
        _ => {}
    }
    // The only line that touches closeness, and it only ever adds.
    next.closeness += gained;
    Applied { pet: next, count: c, gained }
}

/// Only the newest few things keep their shapes. The older ones keep their picture and lose the drawing, so his collection can grow
/// without his corner growing with it.
pub fn keep_newest_sources(mut things: Vec<PetThing>, max: usize) -> Vec<PetThing> {
    let with = things.iter().filter(|t| t.source.is_some()).count();
    if with <= max {
        return things;
    }
    let mut over = with - max;
    for t in &mut things {
        if over > 0 && t.source.is_some() {
            t.source = None;
            over -= 1;
        }
    }
    things
}

/// Takes one of his things away, because you asked. The only thing that ever shrinks, and never on its own.
pub fn let_go(pet: &PetState, id: &str) -> PetState {
    PetState { things: pet.things.iter().filter(|t| t.id != id).cloned().collect(), ..pet.clone() }
}

pub fn let_go_of_present(pet: &PetState, id: &str) -> PetState {
    PetState { presents: pet.presents.iter().filter(|p| p.id != id).cloned().collect(), ..pet.clone() }
}

pub fn open_present(pet: &PetState, id: &str) -> PetState {
    let mut p = pet.clone();
    for x in &mut p.presents {
        if x.id == id {
            x.opened = true;
        }
    }
    p
}

/// How many presents are waiting to be opened, for the dot on the Presents tab.
pub fn unopened_count(pet: &PetState) -> usize {
    pet.presents.iter().filter(|p| !p.opened).count()
}

// ---------------------------------------------------------------- how well you know each other

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    pub id: &'static str,
    /// What it's called, in plain words.
    pub name: &'static str,
    /// Closeness needed to reach it.
    pub at: f64,
}

pub const STAGES: [Stage; 5] = [
    Stage { id: "met", name: "Just met", at: 0.0 },
    Stage { id: "friends", name: "Friends", at: 30.0 },
    Stage { id: "good", name: "Good friends", at: 120.0 },
    Stage { id: "best", name: "Best friends", at: 350.0 },
    Stage { id: "always", name: "Inseparable", at: 900.0 },
];

pub fn stage_of(closeness: f64) -> Stage {
    let mut out = STAGES[0];
    for s in STAGES {
        if closeness >= s.at {
            out = s;
        }
    }
    out
}

/// The next one along, and how far there is to go. None once you're as close as it gets.
pub fn next_stage(closeness: f64) -> Option<(Stage, f64)> {
    STAGES.iter().find(|s| closeness < s.at).map(|s| (*s, s.at - closeness))
}

/// How far through the current step you are, 0 to 1. Full at the last one.
pub fn stage_progress(closeness: f64) -> f64 {
    let now = stage_of(closeness);
    match next_stage(closeness) {
        None => 1.0,
        Some((n, _)) => ((closeness - now.at) / (n.at - now.at)).clamp(0.0, 1.0),
    }
}

// ---------------------------------------------------------------- how he's feeling right now

/// Worked out fresh every time from what's happening, never stored, so it can't rot while you're away. There's no unhappy one in the
/// list, and that's on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Asleep,
    Sleepy,
    Cosy,
    Curious,
    Happy,
    Excited,
    Proud,
}

/// What's going on, as the panel sees it.
#[derive(Clone, Copy, Debug)]
pub struct NowCtx {
    /// Milliseconds since you last touched anything.
    pub since_input: f64,
    /// Milliseconds since your last edit, or infinity if you haven't drawn this run.
    pub since_edit: f64,
    pub playing: bool,
    pub just_finished: bool,
    pub just_fussed: bool,
    /// Days since you were last here.
    pub days_away: f64,
}

/// Left alone this long and the doze becomes a proper sleep.
#[allow(dead_code)]
pub const DEEP_SLEEP_MS: f64 = 15.0 * 60.0 * 1000.0;

impl NowCtx {
    #[allow(dead_code)]
    pub const NONE: NowCtx = NowCtx { since_input: 0.0, since_edit: f64::INFINITY, playing: false, just_finished: false, just_fussed: false, days_away: 0.0 };
}

/// His mood. Order matters: the loudest thing wins.
pub fn mood_now(c: NowCtx) -> Mood {
    if c.just_finished {
        return Mood::Proud;
    }
    if c.just_fussed {
        return Mood::Happy;
    }
    // Back after a break is a happy thing. This is the line that keeps him from ever sulking about it.
    if c.days_away >= 1.0 && c.since_input < 20_000.0 {
        return Mood::Excited;
    }
    if c.playing {
        return Mood::Excited;
    }
    if c.since_edit < 4000.0 {
        return Mood::Happy;
    }
    if c.since_input > 180_000.0 {
        return Mood::Asleep;
    }
    if c.since_input > 60_000.0 {
        return Mood::Sleepy;
    }
    if c.since_edit < 60_000.0 {
        return Mood::Curious;
    }
    Mood::Cosy
}

/// What he's doing, said in plain words under his picture.
pub fn mood_words(m: Mood) -> &'static str {
    match m {
        Mood::Asleep => "Fast asleep",
        Mood::Sleepy => "Dozing off",
        Mood::Cosy => "Pottering about",
        Mood::Curious => "Watching you work",
        Mood::Happy => "Happy",
        Mood::Excited => "Excited",
        Mood::Proud => "Proud of you",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz::TimeZone;

    const DAY: f64 = 86_400_000.0;
    const T0: f64 = 1_700_000_000_000.0;

    fn thing(id: &str, with_source: bool, at: f64) -> PetThing {
        PetThing { id: id.into(), name: id.into(), picture: "data:image/png;base64,AAAA".into(), given_at: at, source: with_source.then(|| serde_json::json!({"shapes": []})) }
    }

    #[test]
    fn closeness_only_ever_goes_up_and_each_kind_has_a_cap_for_the_day() {
        let tz = TimeZone::UTC;
        let (mut pet, mut count) = (PetState::default(), DayCount::new());
        let mut last = 0.0;
        for i in 0..60 {
            let a = apply(&pet, &count, &PetEvent::Drew, T0 + i as f64, &tz);
            assert!(a.pet.closeness >= last);
            last = a.pet.closeness;
            (pet, count) = (a.pet, a.count);
        }
        // Forty strokes count a point each, and the rest of the day's are worth nothing.
        assert_eq!(pet.closeness, 40.0);
        assert_eq!(pet.days, 1.0);
        // A new day starts the caps again, and counts as a day.
        let a = apply(&pet, &count, &PetEvent::Drew, T0 + DAY, &tz);
        assert_eq!((a.pet.closeness, a.pet.days, a.gained), (41.0, 2.0, 1.0));
    }

    #[test]
    fn what_he_was_given_is_kept_newest_and_few_keep_their_shapes() {
        let tz = TimeZone::UTC;
        let (mut pet, mut count) = (PetState::default(), DayCount::new());
        for i in 0..30 {
            let a = apply(&pet, &count, &PetEvent::Gave(thing(&format!("t{i}"), true, T0 + i as f64)), T0 + i as f64, &tz);
            (pet, count) = (a.pet, a.count);
        }
        assert_eq!(pet.things.len(), MAX_THINGS);
        assert_eq!(pet.things.first().unwrap().id, "t6");
        assert_eq!(pet.things.iter().filter(|t| t.source.is_some()).count(), MAX_SOURCES);
        assert!(pet.things.last().unwrap().source.is_some(), "the newest keep their shapes");
        // Giving the same thing again does not make two.
        let a = apply(&pet, &count, &PetEvent::Gave(thing("t29", false, T0)), T0 + 99.0, &tz);
        assert_eq!(a.pet.things.iter().filter(|t| t.id == "t29").count(), 1);
        assert_eq!(let_go(&a.pet, "t29").things.len(), MAX_THINGS - 1);
    }

    #[test]
    fn colours_are_tasted_once_in_any_case_and_worth_nothing() {
        let tz = TimeZone::UTC;
        let a = apply(&PetState::default(), &DayCount::new(), &PetEvent::Noticed("#FF0000".into()), T0, &tz);
        let b = apply(&a.pet, &a.count, &PetEvent::Noticed("#ff0000".into()), T0 + 1.0, &tz);
        assert_eq!(b.pet.colours, vec!["#ff0000".to_string()]);
        assert_eq!(b.gained, 0.0);
    }

    #[test]
    fn the_steps_of_knowing_each_other() {
        assert_eq!(stage_of(0.0).id, "met");
        assert_eq!(stage_of(30.0).id, "friends");
        assert_eq!(stage_of(349.0).id, "good");
        assert_eq!(stage_of(5000.0).id, "always");
        assert_eq!(next_stage(100.0).map(|(s, g)| (s.id, g)), Some(("good", 20.0)));
        assert_eq!(next_stage(400.0).map(|(s, g)| (s.id, g)), Some(("always", 500.0)));
        assert!(next_stage(900.0).is_none());
        assert_eq!(stage_progress(75.0), 0.5);
        assert_eq!(stage_progress(2000.0), 1.0);
    }

    #[test]
    fn he_is_never_unhappy_and_the_loudest_thing_wins() {
        let base = NowCtx { since_input: 0.0, since_edit: f64::INFINITY, ..NowCtx::NONE };
        assert_eq!(mood_now(NowCtx { just_finished: true, just_fussed: true, ..base }), Mood::Proud);
        assert_eq!(mood_now(NowCtx { just_fussed: true, ..base }), Mood::Happy);
        assert_eq!(mood_now(NowCtx { days_away: 30.0, ..base }), Mood::Excited);
        assert_eq!(mood_now(NowCtx { playing: true, ..base }), Mood::Excited);
        assert_eq!(mood_now(NowCtx { since_edit: 1000.0, ..base }), Mood::Happy);
        assert_eq!(mood_now(NowCtx { since_input: 200_000.0, ..base }), Mood::Asleep);
        assert_eq!(mood_now(NowCtx { since_input: 90_000.0, ..base }), Mood::Sleepy);
        assert_eq!(mood_now(NowCtx { since_edit: 30_000.0, ..base }), Mood::Curious);
        assert_eq!(mood_now(base), Mood::Cosy);
        for m in [Mood::Asleep, Mood::Sleepy, Mood::Cosy, Mood::Curious, Mood::Happy, Mood::Excited, Mood::Proud] {
            assert!(!mood_words(m).is_empty());
        }
    }

    #[test]
    fn days_are_counted_by_the_calendar() {
        let tz = TimeZone::UTC;
        assert_eq!(days_between(T0, T0 + DAY * 3.0, &tz), 3.0);
        assert_eq!(days_between(0.0, T0, &tz), 0.0);
        assert_eq!(days_between(T0, T0 - 5.0, &tz), 0.0);
        assert_eq!(day_key(T0, &tz), "2023-11-14");
    }

    #[test]
    fn presents_are_opened_and_let_go_on_request() {
        let p = Present { id: "p1".into(), kind: "crayon".into(), name: "Crayon".into(), picture: "x".into(), source: serde_json::json!({}), seed: 1.0, made_at: T0, opened: false };
        let pet = PetState { presents: vec![p], ..Default::default() };
        assert_eq!(unopened_count(&pet), 1);
        assert_eq!(unopened_count(&open_present(&pet, "p1")), 0);
        assert!(let_go_of_present(&pet, "p1").presents.is_empty());
    }

    #[test]
    fn the_state_reads_back_what_electron_wrote() {
        let text = r##"{"metAt":5,"closeness":12,"days":2,"lastDay":"2026-01-01","things":[{"id":"a","name":"A","picture":"data:x","givenAt":1}],"colours":["#fff"],"seen":["gift.met"],"presents":[],"lastPresentAt":0}"##;
        let pet: PetState = serde_json::from_str(text).unwrap();
        assert_eq!((pet.met_at, pet.closeness, pet.things.len()), (5.0, 12.0, 1));
        assert_eq!(serde_json::to_value(&pet).unwrap()["things"][0]["givenAt"], 1.0);
        // Anything missing is the usual.
        assert_eq!(serde_json::from_str::<PetState>("{}").unwrap(), PetState::default());
    }
}
