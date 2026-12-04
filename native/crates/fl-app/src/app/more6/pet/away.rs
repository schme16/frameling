//! What Quill got up to when you weren't looking, and what he remembers (`src/quillpet/whileAway.ts`). Pure functions over plain data (a
//! random number is passed in), so the whole thing is tested without a window or a clock.
//!
//! The promise it is built around, and the tests hold it. Nothing here ever makes him worse off, and nothing here counts: how long you
//! were out only decides how MANY nice things he had time for, and the answer only ever goes up. It is used once, to choose them, and then
//! dropped: never kept, never shown, never worded. What he remembers is only what you gave him and the date you gave it, never "how long
//! ago". Every one of his doings is a good one. He was fine. He was busy.

use jiff::tz::TimeZone;
use serde_json::{json, Value};

use super::model::PetState;
use super::potter::{Spot, SPOTS};
use crate::app::mascot::lines::lines;

#[derive(Clone, Debug, PartialEq)]
pub enum Happening {
    Drew { v: usize, seed: u32, colours: Vec<String> },
    Moved { v: usize, thing_id: String, name: String, to: Spot },
    Slept { v: usize, spot: Spot },
    Remembered { v: usize, thing_id: String, name: String, given_at: f64 },
    Watched { v: usize },
    Sorted { v: usize },
    Found { v: usize },
}

impl Happening {
    pub fn kind(&self) -> &'static str {
        match self {
            Happening::Drew { .. } => "drew",
            Happening::Moved { .. } => "moved",
            Happening::Slept { .. } => "slept",
            Happening::Remembered { .. } => "remembered",
            Happening::Watched { .. } => "watched",
            Happening::Sorted { .. } => "sorted",
            Happening::Found { .. } => "found",
        }
    }

    fn v(&self) -> usize {
        match self {
            Happening::Drew { v, .. } | Happening::Moved { v, .. } | Happening::Slept { v, .. } | Happening::Remembered { v, .. } | Happening::Watched { v } | Happening::Sorted { v } | Happening::Found { v } => *v,
        }
    }

    /// As the saved file keeps it (the same shape today's writes).
    pub fn to_json(&self) -> Value {
        match self {
            Happening::Drew { v, seed, colours } => json!({"kind": "drew", "v": v, "seed": seed, "colours": colours}),
            Happening::Moved { v, thing_id, name, to } => json!({"kind": "moved", "v": v, "thingId": thing_id, "name": name, "to": to.word()}),
            Happening::Slept { v, spot } => json!({"kind": "slept", "v": v, "spot": spot.word()}),
            Happening::Remembered { v, thing_id, name, given_at } => json!({"kind": "remembered", "v": v, "thingId": thing_id, "name": name, "givenAt": given_at}),
            h => json!({"kind": h.kind(), "v": h.v()}),
        }
    }
}

/// What he got up to, and the day it was made, so one return only ever makes one lot.
#[derive(Clone, Debug, PartialEq)]
pub struct Lately {
    pub day: String,
    pub did: Vec<Happening>,
    /// True once the news has been on screen, so it doesn't hang about for ever.
    pub seen: bool,
}

impl Lately {
    pub fn to_json(&self) -> Value {
        let mut v = json!({"day": self.day, "did": self.did.iter().map(Happening::to_json).collect::<Vec<_>>()});
        if self.seen {
            v["seen"] = json!(true);
        }
        v
    }
}

/// The most he does at once.
pub const MOST_THINGS: usize = 4;

/// A long break gives him a rarer thing to find. Which is only ever more to come back to, never less.
pub const RARE_AFTER: f64 = 21.0;

/// How many things he had time for. This is the ONLY place the length of a break is used, it only goes up, and the answer is a count
/// of good things. 0 for the same day, because nothing needs saying.
pub fn how_many(gap_days: f64) -> usize {
    if gap_days.is_nan() || gap_days < 1.0 {
        0
    } else if gap_days < 3.0 {
        1
    } else if gap_days < 10.0 {
        2
    } else if gap_days < RARE_AFTER {
        3
    } else {
        MOST_THINGS
    }
}

fn pick<T: Clone>(xs: &[T], rng: &mut dyn FnMut() -> f64) -> T {
    xs[(xs.len() - 1).min((rng() * xs.len() as f64).floor() as usize)].clone()
}

fn shuffled<T>(mut out: Vec<T>, rng: &mut dyn FnMut() -> f64) -> Vec<T> {
    for i in (1..out.len()).rev() {
        let j = (rng() * (i + 1) as f64).floor() as usize;
        out.swap(i, j);
    }
    out
}

/// The places he can fall asleep that aren't his bed, because the point is that it's somewhere new.
pub const NAP_SPOTS: [Spot; 4] = [Spot::Window, Spot::Middle, Spot::Desk, Spot::Bowl];

/// Where he fell asleep, in words ("Fell asleep {place}").
pub fn slept_place(s: Spot) -> &'static str {
    match s {
        Spot::Bed => "on the bed",
        Spot::Window => "on the windowsill",
        Spot::Middle => "in the middle of the floor",
        Spot::Desk => "at the desk",
        Spot::Bowl => "by the bowl",
    }
}

/// Where a toy ended up, in words ("{name} lives {place} now").
pub fn toy_place(s: Spot) -> &'static str {
    match s {
        Spot::Bed => "by the bed",
        Spot::Window => "by the window",
        Spot::Middle => "in the middle of the room",
        Spot::Desk => "on the desk",
        Spot::Bowl => "by the bowl",
    }
}

/// The plain words under him while he's found asleep somewhere new.
pub fn slept_words(s: Spot) -> String {
    format!("Fast asleep {}", slept_place(s))
}

/// How many ways each doing has of being said (the count of its lines in lines.json). The tests keep this honest.
pub fn ways(kind: &str) -> usize {
    match kind {
        "drew" | "moved" | "slept" | "found" => 3,
        "watched" => 4,
        "sorted" | "remembered" => 2,
        _ => 1,
    }
}

fn way(kind: &str, rng: &mut dyn FnMut() -> f64) -> usize {
    (rng() * ways(kind) as f64).floor() as usize
}

/// How far a leaning has to go before it tilts what he gets up to.
const LEAN: f32 = 0.25;

/// The colours he drew with: the last few you gave him, and his favourite among them when he has one.
fn drawing_colours(pet: &PetState) -> Vec<String> {
    let mut out: Vec<String> = pet.colours.iter().rev().take(4).rev().cloned().collect();
    if let Some(fav) = pet.colours.iter().rev().find(|c| pet.personality.likes(c)) {
        if !out.contains(fav) {
            if out.len() >= 4 {
                out.remove(0);
            }
            out.push(fav.clone());
        }
    }
    out
}

/// What he got up to, given that you were out for `gap_days`. Every one of them is something nice: there is no sad one in the list, so
/// there is nothing a longer break could pick. Falls back on what is always possible (he naps, he watches the window, he draws) so a brand
/// new Quill has as much to show as one with a full shelf. Never repeats a kind.
pub fn what_he_did(pet: &PetState, gap_days: f64, rng: &mut dyn FnMut() -> f64) -> Vec<Happening> {
    let count = how_many(gap_days);
    if count == 0 {
        return vec![];
    }
    #[derive(Clone, Copy)]
    enum K {
        Drew,
        Slept,
        Watched,
        Moved,
        Remembered,
        Sorted,
    }
    let mut pool = vec![K::Drew, K::Slept, K::Watched];
    if !pet.things.is_empty() {
        pool.push(K::Moved);
        pool.push(K::Remembered);
    }
    if pet.colours.len() > 1 {
        pool.push(K::Sorted);
    }
    // The rare find comes first when a long break earns it, so it's never the thing that gets cut.
    let rare = if gap_days >= RARE_AFTER { vec![Happening::Found { v: way("found", rng) }] } else { vec![] };
    // What he is like leans what he gets up to, never what he doesn't: a cosy one naps and watches the window, a zippy one plays with
    // what you gave him, a crafty one draws. A stable sort, so a plain Quill keeps the order the dice gave him.
    let mut order = shuffled(pool, rng);
    let me = &pet.personality;
    order.sort_by_key(|k| {
        !match k {
            K::Slept | K::Watched => me.energy_style <= -LEAN,
            K::Moved => me.energy_style >= LEAN || me.social_style >= LEAN,
            K::Drew => me.craft_style.abs() >= LEAN,
            K::Remembered | K::Sorted => me.social_style <= -LEAN,
        }
    });
    let mut out = rare.clone();
    for k in order.into_iter().take(count.saturating_sub(rare.len())) {
        out.push(match k {
            K::Drew => Happening::Drew { v: way("drew", rng), seed: (rng() * 0x7fff_ffff as f64).floor() as u32, colours: drawing_colours(pet) },
            K::Slept => Happening::Slept { v: way("slept", rng), spot: pick(&NAP_SPOTS, rng) },
            K::Watched => Happening::Watched { v: way("watched", rng) },
            K::Moved => {
                let t = pick(&pet.things, rng);
                Happening::Moved { v: way("moved", rng), thing_id: t.id, name: t.name, to: pick(&SPOTS, rng) }
            }
            K::Remembered => {
                let t = pick(&pet.things, rng);
                Happening::Remembered { v: way("remembered", rng), thing_id: t.id, name: t.name, given_at: t.given_at }
            }
            K::Sorted => Happening::Sorted { v: way("sorted", rng) },
        });
    }
    out
}

/// Returns a pet that has come back to find things done, or the same pet when there is nothing to add: the same day, or the news for
/// today is already made (so closing and opening the app again changes nothing).
pub fn come_back(pet: &PetState, gap_days: f64, today: &str, rng: &mut dyn FnMut() -> f64) -> PetState {
    if read_lately(pet.lately.as_ref()).is_some_and(|l| l.day == today) {
        return pet.clone();
    }
    let did = what_he_did(pet, gap_days, rng);
    if did.is_empty() {
        return pet.clone();
    }
    PetState { lately: Some(Lately { day: today.into(), did, seen: false }.to_json()), ..pet.clone() }
}

/// Marks the news as looked at. The same pet when it already is, or when there is none.
pub fn mark_lately_seen(pet: &PetState) -> PetState {
    match read_lately(pet.lately.as_ref()) {
        Some(l) if !l.seen => PetState { lately: Some(Lately { seen: true, ..l }.to_json()), ..pet.clone() },
        _ => pet.clone(),
    }
}

/// Whether the news should be on show: made today, or not looked at yet. Never because of how old it is.
pub fn lately_showing(pet: &PetState, today: &str) -> Option<Lately> {
    read_lately(pet.lately.as_ref()).filter(|l| !l.did.is_empty() && (l.day == today || !l.seen))
}

// ---------------------------------------------------------------- what he remembers

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn day_number(ms: f64, tz: &TimeZone) -> (i16, i8, i8, i64) {
    let z = jiff::Timestamp::from_millisecond(ms as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH).to_zoned(tz.clone());
    let days = jiff::civil::date(z.year(), z.month(), z.day()).to_zoned(TimeZone::UTC).map(|d| d.timestamp().as_second() / 86_400).unwrap_or(0);
    (z.year(), z.month(), z.day(), days)
}

/// When he was given something, as a date: "today", "yesterday", "on 3 March", "on 3 March 2025". Never "3 weeks ago". A date says when
/// you gave it. A count of days would say, to anyone who wants to read it that way, how long you had been gone, and he doesn't keep that.
pub fn when_given(given_at: f64, now: f64, tz: &TimeZone) -> String {
    if given_at == 0.0 {
        return "once".into();
    }
    let (y, m, d, n_then) = day_number(given_at, tz);
    let (ny, _, _, n_now) = day_number(now, tz);
    let diff = n_now - n_then;
    if diff <= 0 {
        "today".into()
    } else if diff == 1 {
        "yesterday".into()
    } else {
        let year = if y == ny { String::new() } else { format!(" {y}") };
        format!("on {} {}{}", d, MONTHS[(m - 1) as usize], year)
    }
}

/// The words for one thing he did, in his voice. The version is fixed when he did it, so it reads the same every time.
pub fn say_happening(h: &Happening, now: f64, tz: &TimeZone) -> String {
    let all = match h {
        Happening::Drew { .. } => lines("pet.lately.drew", &[]),
        Happening::Moved { name, to, .. } => lines("pet.lately.moved", &[("name", name), ("place", toy_place(*to))]),
        Happening::Slept { spot, .. } => lines("pet.lately.slept", &[("place", slept_place(*spot))]),
        Happening::Watched { .. } => lines("pet.lately.watched", &[]),
        Happening::Sorted { .. } => lines("pet.lately.sorted", &[]),
        Happening::Found { .. } => lines("pet.lately.found", &[]),
        Happening::Remembered { name, given_at, .. } => lines("pet.lately.remembered", &[("name", name), ("when", &when_given(*given_at, now, tz))]),
    };
    if all.is_empty() {
        return String::new();
    }
    all[h.v() % all.len()].clone()
}

// ---------------------------------------------------------------- what he drew

const FALLBACK: [&str; 4] = ["#e07a5f", "#3d85c6", "#81b29a", "#f2cc8f"];

fn is_hex(c: &str) -> bool {
    let Some(h) = c.strip_prefix('#') else { return false };
    (3..=8).contains(&h.len()) && h.chars().all(|x| x.is_ascii_hexdigit())
}

/// One crayon line of his doodle: a run of points in a 64 x 48 picture, and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Doodle {
    pub pts: Vec<(f32, f32)>,
    pub colour: String,
}

/// A drawing of his: a sun over a hill, a house, a flower or a fish, in his own colours where he has any. The same seed gives the same
/// picture (it is the same wobble today's makes).
pub fn doodle(seed: u32, colours: &[String]) -> Vec<Doodle> {
    let mut r = super::crayon::rng(seed);
    let own: Vec<&String> = colours.iter().filter(|c| is_hex(c)).collect();
    let ink = |i: usize| -> String {
        if own.is_empty() {
            FALLBACK[i % FALLBACK.len()].to_string()
        } else {
            own[i % own.len()].clone()
        }
    };
    let mut out: Vec<Doodle> = Vec::new();
    let mut stroke = |pts: &[(f64, f64)], col: String, r: &mut dyn FnMut() -> f64| {
        let mut j = |n: f64| ((n + (r() - 0.5) * 3.0) * 10.0).round() / 10.0;
        let pts = pts.iter().map(|(x, y)| (j(*x) as f32, j(*y) as f32)).collect();
        out.push(Doodle { pts, colour: col });
    };
    let ring = |cx: f64, cy: f64, rad: f64, n: usize| -> Vec<(f64, f64)> { (0..n + 2).map(|i| (cx + (i as f64 / n as f64 * std::f64::consts::TAU).cos() * rad, cy + (i as f64 / n as f64 * std::f64::consts::TAU).sin() * rad)).collect() };
    let subject = (r() * 4.0).floor() as u32;
    match subject {
        0 => {
            // a sun over a hill
            stroke(&ring(46.0, 15.0, 7.0, 14), ink(0), &mut r);
            for i in 0..6 {
                let t = i as f64 / 6.0 * std::f64::consts::TAU;
                stroke(&[(46.0 + t.cos() * 10.0, 15.0 + t.sin() * 10.0), (46.0 + t.cos() * 14.0, 15.0 + t.sin() * 14.0)], ink(0), &mut r);
            }
            stroke(&[(4.0, 44.0), (18.0, 30.0), (34.0, 36.0), (48.0, 28.0), (60.0, 44.0)], ink(1), &mut r);
        }
        1 => {
            // a house
            stroke(&[(16.0, 44.0), (16.0, 26.0), (46.0, 26.0), (46.0, 44.0), (16.0, 44.0)], ink(0), &mut r);
            stroke(&[(12.0, 27.0), (31.0, 10.0), (50.0, 27.0)], ink(1), &mut r);
            stroke(&[(28.0, 44.0), (28.0, 34.0), (36.0, 34.0), (36.0, 44.0)], ink(2), &mut r);
        }
        2 => {
            // a flower
            stroke(&[(32.0, 44.0), (32.0, 26.0)], ink(1), &mut r);
            stroke(&[(32.0, 36.0), (42.0, 32.0)], ink(1), &mut r);
            for i in 0..5 {
                let t = i as f64 / 5.0 * std::f64::consts::TAU;
                stroke(&ring(32.0 + t.cos() * 7.0, 18.0 + t.sin() * 7.0, 4.5, 9), ink(0), &mut r);
            }
            stroke(&ring(32.0, 18.0, 3.0, 8), ink(2), &mut r);
        }
        _ => {
            // a fish
            stroke(&[(14.0, 28.0), (26.0, 17.0), (42.0, 20.0), (50.0, 28.0), (42.0, 36.0), (26.0, 39.0), (14.0, 28.0)], ink(0), &mut r);
            stroke(&[(50.0, 28.0), (60.0, 18.0), (60.0, 38.0), (50.0, 28.0)], ink(1), &mut r);
            stroke(&ring(24.0, 26.0, 1.6, 6), ink(2), &mut r);
        }
    }
    out
}

// ---------------------------------------------------------------- reading it back

/// Reads saved news back, dropping anything that doesn't look right. Never panics.
pub fn read_lately(x: Option<&Value>) -> Option<Lately> {
    let v = x?.as_object()?;
    let day = v.get("day")?.as_str()?.to_string();
    let raw = v.get("did")?.as_array()?;
    let num = |h: &Value, k: &str| h.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
    let st = |h: &Value, k: &str| h.get(k).and_then(Value::as_str).map(String::from);
    let mut did = Vec::new();
    for h in raw.iter().take(MOST_THINGS) {
        let Some(kind) = h.get("kind").and_then(Value::as_str) else { continue };
        let Some(vv) = num(h, "v") else { continue };
        if !matches!(kind, "drew" | "moved" | "slept" | "watched" | "sorted" | "found" | "remembered") {
            continue;
        }
        let vv = vv.floor().clamp(0.0, ways(kind) as f64 - 1.0) as usize;
        let one = match kind {
            "drew" => {
                let Some(seed) = num(h, "seed") else { continue };
                let colours = h.get("colours").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter(|c| is_hex(c)).take(4).map(String::from).collect()).unwrap_or_default();
                Happening::Drew { v: vv, seed: seed as u32, colours }
            }
            "moved" => {
                let (Some(thing_id), Some(name), Some(to)) = (st(h, "thingId"), st(h, "name"), st(h, "to").and_then(|t| Spot::from_word(&t))) else { continue };
                Happening::Moved { v: vv, thing_id, name, to }
            }
            "slept" => {
                let Some(spot) = st(h, "spot").and_then(|t| Spot::from_word(&t)) else { continue };
                Happening::Slept { v: vv, spot }
            }
            "remembered" => {
                let (Some(thing_id), Some(name), Some(given_at)) = (st(h, "thingId"), st(h, "name"), num(h, "givenAt")) else { continue };
                Happening::Remembered { v: vv, thing_id, name, given_at }
            }
            "watched" => Happening::Watched { v: vv },
            "sorted" => Happening::Sorted { v: vv },
            _ => Happening::Found { v: vv },
        };
        did.push(one);
    }
    if did.is_empty() {
        None
    } else {
        Some(Lately { day, did, seen: v.get("seen").is_some_and(|s| s.as_bool().unwrap_or(false)) })
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{PetState, PetThing};
    use super::super::potter::seeded;
    use super::*;

    fn pet_with(things: usize, colours: usize) -> PetState {
        let mut p = PetState::default();
        for i in 0..things {
            p.things.push(PetThing { id: format!("t{i}"), name: format!("Thing {i}"), picture: "data:image/png;base64,AAAA".into(), given_at: 1_700_000_000_000.0 + i as f64, source: None });
        }
        p.colours = (0..colours).map(|i| format!("#00{i}000")).collect();
        p
    }

    #[test]
    fn a_longer_break_only_ever_means_more_to_come_back_to() {
        let mut last = 0;
        for d in [0.0, 0.5, 1.0, 2.0, 3.0, 9.0, 10.0, 20.0, 21.0, 400.0] {
            let n = how_many(d);
            assert!(n >= last, "{d}: {n} < {last}");
            last = n;
        }
        assert_eq!(how_many(0.0), 0);
        assert_eq!(how_many(1.0), 1);
        assert_eq!(how_many(400.0), MOST_THINGS);
    }

    #[test]
    fn he_never_repeats_a_kind_and_always_has_something_to_do() {
        for seed in 0..60 {
            let mut rng = seeded(seed);
            let did = what_he_did(&pet_with(0, 0), 30.0, &mut rng);
            assert!(!did.is_empty());
            let mut kinds: Vec<_> = did.iter().map(|h| h.kind()).collect();
            kinds.sort();
            kinds.dedup();
            assert_eq!(kinds.len(), did.len());
        }
    }

    #[test]
    fn a_new_quill_has_no_toy_to_move_and_no_pencils_to_sort() {
        for seed in 0..60 {
            let mut rng = seeded(seed);
            let did = what_he_did(&pet_with(0, 1), 12.0, &mut rng);
            assert!(did.iter().all(|h| !matches!(h, Happening::Moved { .. } | Happening::Remembered { .. } | Happening::Sorted { .. })));
        }
    }

    #[test]
    fn the_rare_find_is_first_after_a_long_break_and_never_cut() {
        let mut rng = seeded(5);
        let did = what_he_did(&pet_with(3, 3), 25.0, &mut rng);
        assert!(matches!(did[0], Happening::Found { .. }));
        assert_eq!(did.len(), MOST_THINGS);
    }

    #[test]
    fn coming_back_makes_one_lot_a_day() {
        let pet = pet_with(2, 2);
        let mut rng = seeded(2);
        let a = come_back(&pet, 4.0, "2026-12-02", &mut rng);
        assert!(a.lately.is_some());
        assert_eq!(come_back(&a, 9.0, "2026-12-02", &mut rng), a);
        // Not away, so nothing to say.
        assert_eq!(come_back(&pet, 0.0, "2026-12-03", &mut rng), pet);
    }

    #[test]
    fn the_news_hangs_about_until_it_is_looked_at_or_the_day_ends() {
        let mut rng = seeded(2);
        let a = come_back(&pet_with(2, 2), 4.0, "2026-12-02", &mut rng);
        assert!(lately_showing(&a, "2026-12-02").is_some());
        assert!(lately_showing(&a, "2026-12-09").is_some());
        let seen = mark_lately_seen(&a);
        assert!(lately_showing(&seen, "2026-12-02").is_some());
        assert!(lately_showing(&seen, "2026-12-03").is_none());
        assert_eq!(mark_lately_seen(&seen), seen);
    }

    #[test]
    fn he_says_a_date_never_how_long_ago() {
        let tz = TimeZone::UTC;
        let now = jiff::civil::date(2026, 12, 2).at(12, 0, 0, 0).to_zoned(tz.clone()).unwrap().timestamp().as_millisecond() as f64;
        let day = |y: i16, m: i8, d: i8| jiff::civil::date(y, m, d).at(9, 0, 0, 0).to_zoned(TimeZone::UTC).unwrap().timestamp().as_millisecond() as f64;
        assert_eq!(when_given(day(2026, 12, 2), now, &tz), "today");
        assert_eq!(when_given(day(2026, 12, 1), now, &tz), "yesterday");
        assert_eq!(when_given(day(2026, 3, 3), now, &tz), "on 3 March");
        assert_eq!(when_given(day(2025, 3, 3), now, &tz), "on 3 March 2025");
        assert_eq!(when_given(0.0, now, &tz), "once");
    }

    #[test]
    fn every_way_of_saying_it_is_a_line_there_is() {
        for (kind, vars) in [("drew", vec![]), ("moved", vec![("name", "x"), ("place", "y")]), ("slept", vec![("place", "y")]), ("watched", vec![]), ("sorted", vec![]), ("found", vec![]), ("remembered", vec![("name", "x"), ("when", "today")])] {
            let got = lines(&format!("pet.lately.{kind}"), &vars);
            assert_eq!(got.len(), ways(kind), "{kind}");
            assert!(got.iter().all(|l| !l.contains('{')));
        }
    }

    #[test]
    fn what_is_saved_reads_back_the_same_and_junk_is_dropped() {
        let mut rng = seeded(8);
        let a = come_back(&pet_with(3, 3), 15.0, "2026-12-02", &mut rng);
        let back = read_lately(a.lately.as_ref()).unwrap();
        assert_eq!(back.to_json(), a.lately.clone().unwrap());
        assert!(read_lately(Some(&json!({"day": "x", "did": [{"kind": "sulked", "v": 0}]}))).is_none());
        assert!(read_lately(Some(&json!("nope"))).is_none());
        let r = read_lately(Some(&json!({"day": "x", "did": [{"kind": "watched", "v": 99}, {"kind": "slept", "v": 0, "spot": "attic"}]}))).unwrap();
        assert_eq!(r.did, vec![Happening::Watched { v: 3 }]);
    }

    #[test]
    fn his_doodle_is_the_same_for_the_same_seed_and_uses_his_colours() {
        let c = vec!["#112233".to_string(), "nope".to_string()];
        assert_eq!(doodle(4, &c), doodle(4, &c));
        assert!(doodle(4, &c).iter().all(|d| d.colour == "#112233"));
        assert!(doodle(4, &[]).iter().all(|d| FALLBACK.contains(&d.colour.as_str())));
        // A sun, a house, a flower and a fish don't all take the same number of lines.
        let sizes: std::collections::BTreeSet<usize> = (0..40).map(|s| doodle(s, &[]).len()).collect();
        assert_eq!(sizes.into_iter().collect::<Vec<_>>(), vec![3, 8]);
    }

    #[test]
    fn what_he_is_like_leans_what_he_got_up_to_and_a_plain_quill_is_unchanged() {
        let kinds = |p: &PetState, seed: u32| -> Vec<&'static str> { what_he_did(p, 4.0, &mut seeded(seed)).iter().map(Happening::kind).collect() };
        let plain = pet_with(3, 3);
        let mut cosy = plain.clone();
        cosy.personality.energy_style = -0.8;
        let mut zippy = plain.clone();
        zippy.personality.energy_style = 0.8;
        let mut crafty = plain.clone();
        crafty.personality.craft_style = 0.7;
        for seed in 1..40 {
            let k = kinds(&cosy, seed);
            assert!(k.iter().take(2).all(|x| matches!(*x, "slept" | "watched")), "cosy, seed {seed}: {k:?}");
            let k = kinds(&zippy, seed);
            assert_eq!(k[0], "moved", "zippy, seed {seed}: {k:?}");
            assert_eq!(kinds(&crafty, seed)[0], "drew", "crafty, seed {seed}");
        }
        // He is still told only nice things, the same number of them, and a plain Quill's day is what the dice said before.
        for seed in 1..10 {
            assert_eq!(kinds(&cosy, seed).len(), kinds(&plain, seed).len());
        }
        let mut not_plain = plain.clone();
        not_plain.personality.energy_style = 0.1;
        for seed in 1..10 {
            assert_eq!(kinds(&not_plain, seed), kinds(&plain, seed));
        }
    }

    #[test]
    fn he_draws_with_his_favourite_colour_among_the_ones_he_has() {
        let mut p = pet_with(0, 0);
        p.colours = ["#e5484d", "#3b82f6", "#22a559", "#f5a524", "#8b5cf6", "#ec4899"].iter().map(|s| s.to_string()).collect();
        for hex in ["#e5484d", "#e5484d", "#e5484d", "#22a559", "#f5a524", "#8b5cf6"] {
            p.personality = super::super::personality::taste(&p.personality, hex, 1);
        }
        assert_eq!(p.personality.favourite_word(), Some("red"));
        let drew = what_he_did(&p, 4.0, &mut seeded(3)).into_iter().find_map(|h| if let Happening::Drew { colours, .. } = h { Some(colours) } else { None });
        if let Some(colours) = drew {
            assert!(colours.contains(&"#e5484d".to_string()) && colours.len() <= 4, "{colours:?}");
        }
        assert!(drawing_colours(&p).contains(&"#e5484d".to_string()));
    }
}
