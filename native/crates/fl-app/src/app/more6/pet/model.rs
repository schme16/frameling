//! Quill as a pet: what he remembers and how he's feeling (`src/quillpet/model.ts`). Pure functions over plain data, so the whole thing
//! can be tested without a window, a clock or a store.
//!
//! The one rule it is built around: **nothing here ever makes Quill worse off.** Closeness only goes up, there is no meter that drains
//! while you're away, and there is no unhappy mood to fall into. Come back after a month and he's delighted, not sulking.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::memory::MemoryEntry;
use super::personality::{self, Habit, Personality};
use super::props::{Milestones, PropId};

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
    /// The pencil colours he had when he made it, for the styles that use them. Native only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colours: Vec<String>,
    /// The colour of the sky outside his window that day, for the postcard. Native only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky: Option<String>,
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
    /// The longest game of fetch you two have kept going. Native only.
    #[serde(rename = "bestRally", default, skip_serializing_if = "is_zero")]
    pub best_rally: u32,
    /// What kind of Quill he has grown into, from how you draw and play. Native only; a file without it gives a plain Quill.
    #[serde(default, deserialize_with = "super::personality::lenient", skip_serializing_if = "Personality::is_blank")]
    pub personality: Personality,
    /// Moments he remembers, newest last, 24 at most. Native only; a file without them gives an empty list.
    #[serde(default, deserialize_with = "super::memory::lenient", skip_serializing_if = "Vec::is_empty")]
    pub memories: Vec<MemoryEntry>,
    /// Every prop he has earned for his room. Only ever grows. Native only.
    #[serde(rename = "earnedProps", default, deserialize_with = "super::props::lenient", skip_serializing_if = "Vec::is_empty")]
    pub earned_props: Vec<PropId>,
    /// The ones out in the room, which you can put away or bring back. Native only.
    #[serde(rename = "placedProps", default, deserialize_with = "super::props::lenient", skip_serializing_if = "Vec::is_empty")]
    pub placed_props: Vec<PropId>,
    /// Things you have done together that earn props. Native only.
    #[serde(default, skip_serializing_if = "Milestones::is_blank")]
    pub milestones: Milestones,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Default for PetState {
    fn default() -> PetState {
        PetState { met_at: 0.0, closeness: 0.0, days: 0.0, last_day: String::new(), things: vec![], colours: vec![], seen: vec![], presents: vec![], last_present_at: 0.0, lately: None, best_rally: 0, personality: Personality::default(), memories: vec![], earned_props: vec![], placed_props: vec![], milestones: Milestones::default() }
    }
}

/// How many things and colours he keeps. Old ones drop off the front, nothing is ever taken as a punishment.
pub const MAX_THINGS: usize = 24;
pub const MAX_COLOURS: usize = 12;
/// How many things keep their shapes as well as their picture.
pub const MAX_SOURCES: usize = 3;
/// How many of his presents are kept.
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
    /// You two finished a doodle together.
    Doodled,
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
            PetEvent::Doodled => "doodled",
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
            PetEvent::Doodled => (3.0, 3),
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
    // What he learns about you from it: a colour tasted, a way of playing. Slow, and never a score.
    match ev {
        PetEvent::Fed(colour) => {
            learn_colour(&mut next, colour, 2, at);
            learn(&mut next, &mut c, Habit::Share);
        }
        PetEvent::Noticed(colour) => learn_colour(&mut next, colour, 1, at),
        PetEvent::Gave(_) => {
            learn(&mut next, &mut c, Habit::Share);
        }
        PetEvent::Petted => {
            learn(&mut next, &mut c, Habit::Scratch);
        }
        PetEvent::Played => {
            learn(&mut next, &mut c, Habit::Playback);
        }
        _ => {}
    }
    // The only line that touches closeness, and it only ever adds.
    next.closeness += gained;
    Applied { pet: next, count: c, gained }
}

/// One more of a habit of yours, nudging him a little if it counts today (see `personality::note`).
pub fn learn(pet: &mut PetState, count: &mut DayCount, h: Habit) -> bool {
    match personality::note(&pet.personality, count, h) {
        Some(p) => {
            pet.personality = p;
            true
        }
        None => false,
    }
}

/// He tastes a colour. When that makes one part of the wheel his favourite, or a new one, it is a moment worth keeping.
fn learn_colour(pet: &mut PetState, colour: &str, weight: u32, at: f64) {
    let before = pet.personality.favourite_hue();
    pet.personality = personality::taste(&pet.personality, colour, weight);
    let after = pet.personality.favourite_hue();
    if after.is_some() && after != before {
        let word = personality::hue_word(after.unwrap_or(0));
        pet.memories = super::memory::remember(&pet.memories, MemoryEntry { kind: super::memory::MemoryKind::FavouriteColour, label: word.into(), date_ms: at });
    }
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

/// Marks a moment as made a fuss of, so he doesn't do it twice.
pub fn mark_seen(pet: &PetState, id: &str) -> PetState {
    if pet.seen.iter().any(|s| s == id) {
        return pet.clone();
    }
    let mut p = pet.clone();
    p.seen.push(id.to_string());
    p
}

/// Why he'd make you something: you reached a new step of knowing each other, or you've given him a few things and a while has passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentReason {
    Stage,
    Thanks,
}

/// How many things he's been given since the last time he made you something.
pub fn given_since_present(pet: &PetState) -> usize {
    pet.things.iter().filter(|t| t.given_at > pet.last_present_at).count()
}

/// He keeps a present for every step of knowing each other, so he only marks each one once.
pub fn present_mark(stage: &Stage) -> String {
    format!("gift.{}", stage.id)
}

/// How many things he needs to have been given, and how long a wait, before he makes one just because.
pub const THANKS_THINGS: usize = 3;
pub const THANKS_DAYS: f64 = 2.0;

/// Whether Quill would like to make you something now, and why. He decides: there is no button for it, because a present you asked for
/// is a toy and a present that turns up is a moment.
///
/// Never more than one a day, never without a drawing of yours to work from, and never as a comment on your drawing. The quiet-moment
/// rule (not mid-stroke) lives with the clock, not here.
pub fn present_due(pet: &PetState, at: f64, tz: &jiff::tz::TimeZone) -> Option<PresentReason> {
    if !pet.things.iter().any(|t| t.source.is_some()) {
        return None;
    }
    if pet.last_present_at != 0.0 && day_key(pet.last_present_at, tz) == day_key(at, tz) {
        return None;
    }
    let stage = stage_of(pet.closeness);
    if stage.at > 0.0 && !pet.seen.contains(&present_mark(&stage)) {
        return Some(PresentReason::Stage);
    }
    let from = if pet.last_present_at != 0.0 { pet.last_present_at } else { pet.met_at };
    if given_since_present(pet) >= THANKS_THINGS && days_between(from, at, tz) >= THANKS_DAYS {
        return Some(PresentReason::Thanks);
    }
    None
}

/// The newest thing of yours he still has the drawing of: what he'd work from.
pub fn source_thing(pet: &PetState) -> Option<&PetThing> {
    pet.things.iter().rev().find(|t| t.source.is_some())
}

/// Puts a present on his shelf, oldest dropping off the front. Never touches anything else he remembers.
pub fn add_present(pet: &PetState, present: Present) -> PetState {
    let mut p = pet.clone();
    p.last_present_at = present.made_at;
    p.presents.push(present);
    let skip = p.presents.len().saturating_sub(MAX_PRESENTS);
    p.presents.drain(..skip);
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
        let p = Present { id: "p1".into(), kind: "crayon".into(), name: "Crayon".into(), picture: "x".into(), source: serde_json::json!({}), seed: 1.0, made_at: T0, opened: false, colours: vec![], sky: None };
        let pet = PetState { presents: vec![p], ..Default::default() };
        assert_eq!(unopened_count(&pet), 1);
        assert_eq!(unopened_count(&open_present(&pet, "p1")), 0);
        assert!(let_go_of_present(&pet, "p1").presents.is_empty());
    }

    fn grown(over: impl FnOnce(&mut PetState)) -> PetState {
        let mut p = PetState { met_at: AT - 30.0 * DAY, ..Default::default() };
        over(&mut p);
        p
    }

    /// Midday on a day in the middle of the month, so no timezone moves it across midnight.
    const AT: f64 = 1_700_000_000_000.0;

    fn given(id: &str, at: f64, with_source: bool) -> PetThing {
        thing(id, with_source, at)
    }

    #[test]
    fn he_makes_nothing_without_a_drawing_of_yours_to_work_from() {
        let tz = TimeZone::UTC;
        assert_eq!(present_due(&grown(|p| p.things = vec![given("a", AT, false)]), AT, &tz), None);
    }

    #[test]
    fn a_new_step_earns_one_and_each_step_only_once() {
        let tz = TimeZone::UTC;
        let p = grown(|p| {
            p.closeness = 40.0;
            p.things = vec![given("a", AT - DAY, true)];
        });
        assert_eq!(stage_of(p.closeness).id, "friends");
        assert_eq!(present_due(&p, AT, &tz), Some(PresentReason::Stage));
        let marked = mark_seen(&p, &present_mark(&stage_of(40.0)));
        assert_eq!(present_due(&marked, AT, &tz), None);
        assert_eq!(mark_seen(&marked, &present_mark(&stage_of(40.0))), marked);
    }

    #[test]
    fn a_few_things_and_a_wait_earn_a_thank_you() {
        let tz = TimeZone::UTC;
        let p = grown(|p| {
            p.things = (0..THANKS_THINGS).map(|i| given(&format!("t{i}"), AT - DAY, true)).collect();
            p.last_present_at = AT - THANKS_DAYS * DAY;
            p.seen = vec![present_mark(&stage_of(0.0))];
        });
        assert_eq!(given_since_present(&p), THANKS_THINGS);
        assert_eq!(present_due(&p, AT, &tz), Some(PresentReason::Thanks));
    }

    #[test]
    fn he_waits_when_he_has_had_too_few_or_not_long_enough_and_never_makes_two_in_a_day() {
        let tz = TimeZone::UTC;
        let soon = grown(|p| {
            p.things = vec![given("a", AT - DAY, true), given("b", AT - DAY, true), given("c", AT - DAY, true)];
            p.last_present_at = AT - 1000.0;
        });
        assert_eq!(present_due(&soon, AT, &tz), None);
        let few = grown(|p| {
            p.things = vec![given("a", AT - DAY, true)];
            p.last_present_at = AT - 9.0 * DAY;
        });
        assert_eq!(present_due(&few, AT, &tz), None);
        let same_day = grown(|p| {
            p.closeness = 400.0;
            p.things = vec![given("a", AT - DAY, true)];
            p.last_present_at = AT - 60_000.0;
        });
        assert_eq!(present_due(&same_day, AT, &tz), None);
    }

    #[test]
    fn he_works_from_the_newest_thing_he_still_has_the_drawing_of() {
        let p = grown(|p| p.things = vec![given("old", AT - 2.0 * DAY, true), given("new", AT - DAY, true), given("bare", AT, false)]);
        assert_eq!(source_thing(&p).map(|t| t.id.as_str()), Some("new"));
    }

    #[test]
    fn his_shelf_keeps_the_newest_few_and_remembers_when_the_last_was() {
        let mk = |i: usize| Present { id: format!("g{i}"), kind: "crayon".into(), name: "n".into(), picture: "x".into(), source: serde_json::json!({}), seed: 1.0, made_at: AT + i as f64, opened: false, colours: vec![], sky: None };
        let mut p = grown(|_| {});
        for i in 0..MAX_PRESENTS + 3 {
            p = add_present(&p, mk(i));
        }
        assert_eq!(p.presents.len(), MAX_PRESENTS);
        assert_eq!(p.presents[0].id, "g3");
        assert_eq!(p.last_present_at, AT + (MAX_PRESENTS + 2) as f64);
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
    #[test]
    fn an_old_file_without_a_personality_or_memories_opens_with_a_plain_quill() {
        let text = r##"{"metAt":5,"closeness":120,"days":9,"lastDay":"2026-01-01","things":[],"colours":["#fff"],"seen":[],"presents":[],"lastPresentAt":0,"bestRally":6}"##;
        let pet: PetState = serde_json::from_str(text).unwrap();
        assert!(pet.personality.is_blank() && pet.memories.is_empty());
        assert_eq!((pet.closeness, pet.best_rally), (120.0, 6));
        // And a plain Quill writes nothing extra, so a file that never learned anything is the file it was.
        let back = serde_json::to_value(&pet).unwrap();
        assert!(back.get("personality").is_none() && back.get("memories").is_none());
        // What he has learned is kept, and read back the same.
        let mut grown = pet.clone();
        grown.personality.energy_style = -0.4;
        grown.personality.hue_counts[7] = 3;
        grown.personality.toy_plays.insert("ball".into(), 4);
        grown.memories.push(MemoryEntry { kind: super::super::memory::MemoryKind::BestRally, label: "6".into(), date_ms: 5.0 });
        let again: PetState = serde_json::from_str(&serde_json::to_string(&grown).unwrap()).unwrap();
        assert_eq!(again, grown);
    }

    #[test]
    fn a_damaged_personality_or_memory_list_never_costs_him_the_rest() {
        let text = r##"{"closeness":77,"personality":{"energyStyle":"lots","hueCounts":"red"},"memories":[{"kind":"lateNight","dateMs":1},{"kind":42},"x"]}"##;
        let pet: PetState = serde_json::from_str(text).unwrap();
        assert_eq!(pet.closeness, 77.0);
        assert!(pet.personality.is_blank());
        assert_eq!(pet.memories.len(), 1);
        let wild: PetState = serde_json::from_str(r##"{"personality":{"energyStyle":9,"socialStyle":-4}}"##).unwrap();
        assert_eq!((wild.personality.energy_style, wild.personality.social_style), (1.0, -1.0));
    }

    #[test]
    fn what_he_is_given_and_what_you_do_teaches_him_slowly_and_never_costs_closeness() {
        let tz = TimeZone::UTC;
        let (mut pet, mut count) = (PetState::default(), DayCount::new());
        let before = pet.closeness;
        for i in 0..8 {
            let a = apply(&pet, &count, &PetEvent::Fed("#3b82f6".into()), T0 + i as f64, &tz);
            (pet, count) = (a.pet, a.count);
        }
        assert!(pet.closeness >= before);
        // Blue, eight times, doubled for being given: a favourite, and the moment is kept.
        assert_eq!(pet.personality.favourite_word(), Some("sky blue"));
        assert_eq!(pet.memories.iter().filter(|m| m.kind == super::super::memory::MemoryKind::FavouriteColour).count(), 1);
        assert!(pet.personality.social_style > 0.0 && pet.personality.social_style < 0.2, "sharing is a nudge, not a lurch");
        // A grey colour he notices says nothing.
        let a = apply(&pet, &count, &PetEvent::Noticed("#777777".into()), T0 + 99.0, &tz);
        assert_eq!(a.pet.personality.hue_counts, pet.personality.hue_counts);
        // Scratches and watching the animation nudge too, a day's worth at most.
        let (mut p2, mut c2) = (PetState::default(), DayCount::new());
        for i in 0..100 {
            let a = apply(&p2, &c2, &PetEvent::Petted, T0 + i as f64, &tz);
            (p2, c2) = (a.pet, a.count);
        }
        assert!(p2.personality.social_style > 0.2 && p2.personality.social_style < 0.3, "{}", p2.personality.social_style);
        let a = apply(&p2, &c2, &PetEvent::Played, T0 + 200.0, &tz);
        assert!(a.pet.personality.energy_style > 0.0);
    }
}
