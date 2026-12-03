//! What kind of Quill he is. Three leanings that grow slowly out of how you really draw and play with him, and a favourite colour from the
//! ones he has tasted. Nothing here is ever shown as a number: it comes out as a plain two-word tag (`trait_title`), a little more bounce or
//! calm in how he hops, and what he fancies doing (`mul`, which the brain already asks, so nothing else had to change when this arrived).
//!
//! Pure on purpose, like the rest of his mind: every function takes the state and gives back a new one, so a whole month of drawing can be
//! run in a test. And like the rest of it, nothing here is a score. A leaning is a leaning, never a grade, and none of them is better.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::model::DayCount;
use super::objects::Kind;

/// How far one counted habit moves a leaning towards where it points, as a share of the way. Small on purpose: it takes days of real use.
pub const STEP: f32 = 0.015;
/// How many colours he must have tasted before he has a favourite.
pub const FAVOURITE_AFTER: u32 = 6;
/// How far a leaning must have gone before it shows in what he says or is called.
pub const FLAVOUR_AT: f32 = 0.25;

/// Each leaning runs from -1 to 1, and all of him starts in the middle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Personality {
    /// Dreamy and cosy (-1) to zippy and bouncy (1).
    #[serde(default)]
    pub energy_style: f32,
    /// Painterly (-1) to pixel and sprite-crafty (1).
    #[serde(default)]
    pub craft_style: f32,
    /// Quiet and shy (-1) to a show-off who likes company (1).
    #[serde(default)]
    pub social_style: f32,
    /// How many colours he has tasted or been given in each twelfth of the colour wheel, starting at red.
    #[serde(default)]
    pub hue_counts: [u32; 12],
    /// How often he has played with each toy, so he comes to have a favourite.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toy_plays: BTreeMap<String, u32>,
}

impl Personality {
    /// Nothing learned yet: the file need not carry it.
    pub fn is_blank(&self) -> bool {
        *self == Personality::default()
    }

    /// Back inside the lines, whatever a damaged or hand-edited file said.
    pub fn tidy(mut self) -> Personality {
        for v in [&mut self.energy_style, &mut self.craft_style, &mut self.social_style] {
            *v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
        }
        self
    }

    /// How much more or less he fancies a kind of doing, from 0.70 to 1.35. A leaning of 1 is worth a third more of what it likes, and a
    /// little less of what it doesn't.
    pub fn mul(&self, kind: Kind) -> f32 {
        let clean = |v: f32| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
        let (e, c, s) = (clean(self.energy_style), clean(self.craft_style), clean(self.social_style));
        let m = match kind {
            Kind::Play | Kind::Stroll => 1.0 + 0.35 * e,
            Kind::Sleep | Kind::Rest => 1.0 - 0.3 * e,
            Kind::Social => 1.0 + 0.35 * s,
            // A dreamer likes a long look out of the window, and a crafty one likes his pencils whichever way he leans.
            Kind::Look => 1.0 - 0.2 * e,
            Kind::Create => 1.0 + 0.2 * c.abs(),
            Kind::Snack => 1.0,
        };
        m.clamp(0.70, 1.35)
    }

    /// How high his hops go and how brisk they are, as multiples of the usual: a zippy Quill bounces higher and gets on with it, a cosy
    /// one takes it low and slow. Never far from 1, so he is still plainly himself.
    pub fn hop_style(&self) -> (f32, f32) {
        let e = if self.energy_style.is_finite() { self.energy_style.clamp(-1.0, 1.0) } else { 0.0 };
        (1.0 + 0.18 * e, 1.0 + 0.12 * e)
    }

    /// Which of his leanings is the strongest, as the kind of remark he makes. None while none of them has got going.
    pub fn flavour(&self) -> Option<Flavour> {
        let (axis, v) = [(0, self.energy_style), (1, self.craft_style), (2, self.social_style)].into_iter().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
        if !(v.abs() >= FLAVOUR_AT) {
            return None;
        }
        Some(match (axis, v > 0.0) {
            (0, false) => Flavour::Cosy,
            (0, true) => Flavour::Zippy,
            (1, false) => Flavour::Painterly,
            (1, true) => Flavour::Pixel,
            (_, false) => Flavour::Quiet,
            (_, true) => Flavour::ShowOff,
        })
    }

    /// His favourite colour: the part of the wheel he has been given the most of. None until he has tasted enough of them, and while two
    /// of them are neck and neck, so it never flickers between two.
    pub fn favourite_hue(&self) -> Option<usize> {
        let total: u32 = self.hue_counts.iter().fold(0u32, |a, n| a.saturating_add(*n));
        if total < FAVOURITE_AFTER {
            return None;
        }
        let (best, n) = self.hue_counts.iter().copied().enumerate().max_by_key(|&(i, n)| (n, std::cmp::Reverse(i)))?;
        let runner = self.hue_counts.iter().enumerate().filter(|&(i, _)| i != best).map(|(_, n)| *n).max().unwrap_or(0);
        (n > runner && n as f32 >= total as f32 * 0.25).then_some(best)
    }

    /// Whether a colour is in his favourite part of the wheel.
    pub fn likes(&self, hex: &str) -> bool {
        matches!((self.favourite_hue(), hue_bucket(hex)), (Some(f), Some(b)) if f == b)
    }

    /// His favourite colour in words ("teal"), once he has one.
    pub fn favourite_word(&self) -> Option<&'static str> {
        self.favourite_hue().map(hue_word)
    }

    /// The toy he plays with most, once it has been played with a few times.
    pub fn favourite_toy(&self) -> Option<&str> {
        self.toy_plays.iter().filter(|(_, n)| **n >= 3).max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))).map(|(id, _)| id.as_str())
    }
}

/// The leaning that is strongest in him: how his remarks are filed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavour {
    Cosy,
    Zippy,
    Painterly,
    Pixel,
    Quiet,
    ShowOff,
}

impl Flavour {
    /// The id of his remarks of this kind in `lines.json`.
    pub fn line_id(self) -> &'static str {
        match self {
            Flavour::Cosy => "pet.personality.cosy",
            Flavour::Zippy => "pet.personality.zippy",
            Flavour::Painterly => "pet.personality.painterly",
            Flavour::Pixel => "pet.personality.pixel",
            Flavour::Quiet => "pet.personality.quiet",
            Flavour::ShowOff => "pet.personality.showoff",
        }
    }
}

// ---------------------------------------------------------------- what moves them

/// A thing you do that nudges him one way or another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habit {
    /// A vector or soft-paint stroke.
    Vector,
    /// A pixel or tile stroke.
    Pixel,
    /// A slow, quiet stretch of drawing.
    Calm,
    /// A brisk run of strokes.
    Brisk,
    /// Drawing late at night.
    Night,
    /// Drawing for a long while without a word to him.
    Alone,
    /// Watching the animation play.
    Playback,
    /// A game of fetch.
    Fetch,
    /// Asking for a trick.
    Trick,
    /// A scratch.
    Scratch,
    /// Giving him a drawing or a colour.
    Share,
}

#[derive(Clone, Copy)]
enum Axis {
    Energy,
    Craft,
    Social,
}

impl Habit {
    fn key(self) -> &'static str {
        match self {
            Habit::Vector => "drift.vector",
            Habit::Pixel => "drift.pixel",
            Habit::Calm => "drift.calm",
            Habit::Brisk => "drift.brisk",
            Habit::Night => "drift.night",
            Habit::Alone => "drift.alone",
            Habit::Playback => "drift.playback",
            Habit::Fetch => "drift.fetch",
            Habit::Trick => "drift.trick",
            Habit::Scratch => "drift.scratch",
            Habit::Share => "drift.share",
        }
    }

    /// Which leaning it moves, which way, how much of a step it is worth, how many of them make one count, and how many counts a day.
    fn rule(self) -> (Axis, f32, f32, u32, u32) {
        match self {
            Habit::Vector => (Axis::Craft, -1.0, 1.0, 8, 24),
            Habit::Pixel => (Axis::Craft, 1.0, 1.0, 8, 24),
            Habit::Calm => (Axis::Energy, -1.0, 1.0, 1, 24),
            Habit::Night => (Axis::Energy, -1.0, 1.5, 1, 24),
            Habit::Brisk => (Axis::Energy, 1.0, 1.0, 1, 24),
            Habit::Playback => (Axis::Energy, 1.0, 1.0, 1, 10),
            Habit::Fetch => (Axis::Energy, 1.0, 2.0, 1, 10),
            Habit::Alone => (Axis::Social, -1.0, 0.6, 1, 24),
            Habit::Trick => (Axis::Social, 1.0, 2.0, 1, 10),
            Habit::Scratch => (Axis::Social, 1.0, 1.0, 1, 20),
            Habit::Share => (Axis::Social, 1.0, 1.0, 1, 12),
        }
    }
}

/// Moves a leaning a small share of the way to a target. It can never go past the target, so it can never leave -1 to 1.
pub fn nudge(v: f32, target: f32, weight: f32) -> f32 {
    let v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
    (v + (target.clamp(-1.0, 1.0) - v) * (STEP * weight).clamp(0.0, 1.0)).clamp(-1.0, 1.0)
}

/// One more of a habit. Only some of them count (a stroke in eight, and only so many of a kind in a day), so a long afternoon can't turn
/// him upside down and a leaning is days of real use in the making. Gives the new him when it counted, and None when it didn't. The day's
/// tally is `count`, which starts empty each day.
pub fn note(p: &Personality, count: &mut DayCount, h: Habit) -> Option<Personality> {
    let (axis, target, weight, every, cap) = h.rule();
    let n = count.get(h.key()).copied().unwrap_or(0).saturating_add(1);
    count.insert(h.key().to_string(), n);
    if n % every != 0 || n / every > cap {
        return None;
    }
    let mut next = p.clone();
    match axis {
        Axis::Energy => next.energy_style = nudge(p.energy_style, target, weight),
        Axis::Craft => next.craft_style = nudge(p.craft_style, target, weight),
        Axis::Social => next.social_style = nudge(p.social_style, target, weight),
    }
    Some(next)
}

/// He tastes a colour: it goes in its part of the wheel. Colours with no colour to them (greys, black, white) are left out, because
/// they say nothing about which he likes.
pub fn taste(p: &Personality, hex: &str, weight: u32) -> Personality {
    let Some(b) = hue_bucket(hex) else { return p.clone() };
    let mut next = p.clone();
    next.hue_counts[b] = next.hue_counts[b].saturating_add(weight);
    next
}

/// Which twelfth of the colour wheel a `#rgb` or `#rrggbb` colour is in, red first. None for a grey, a near-black or a near-white.
pub fn hue_bucket(hex: &str) -> Option<usize> {
    let h = hex.trim().trim_start_matches('#');
    if !h.is_ascii() {
        return None;
    }
    let (r, g, b) = match h.len() {
        6 | 8 => (u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?),
        3 => {
            let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
            (d(0)?, d(1)?, d(2)?)
        }
        _ => return None,
    };
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    if hi < 0.12 || d < 0.08 || d / hi < 0.15 {
        return None;
    }
    let deg = if hi == r { 60.0 * ((g - b) / d).rem_euclid(6.0) } else if hi == g { 60.0 * ((b - r) / d + 2.0) } else { 60.0 * ((r - g) / d + 4.0) };
    Some((((deg + 15.0).rem_euclid(360.0)) / 30.0) as usize % 12)
}

/// A part of the colour wheel in plain words.
pub fn hue_word(bucket: usize) -> &'static str {
    ["red", "orange", "yellow", "lime", "green", "mint", "teal", "sky blue", "blue", "purple", "pink", "rose"][bucket % 12]
}

/// What a tag says about him, in two or three plain words, warm and never a number. Whichever of his energy and company leanings is
/// stronger picks the first word, and how he likes to make things picks the last.
pub fn trait_title(p: &Personality) -> &'static str {
    let lean = |v: f32| if v >= FLAVOUR_AT { 1 } else if v <= -FLAVOUR_AT { -1 } else { 0 };
    let (e, c, s) = (p.energy_style, p.craft_style, p.social_style);
    let (le, lc, ls) = (lean(e), lean(c), lean(s));
    if le == 0 && lc == 0 && ls == 0 {
        return "Settling in";
    }
    if le < 0 && ls < 0 {
        return "Quiet night-owl";
    }
    // The first word comes from energy or company, whichever he leans harder on.
    let first = match (le != 0, ls != 0) {
        (false, false) => None,
        (true, false) => Some((true, le)),
        (false, true) => Some((false, ls)),
        (true, true) => Some(if e.abs() >= s.abs() { (true, le) } else { (false, ls) }),
    };
    let col = (lc + 1) as usize;
    match first {
        None => ["Warm-toned sketcher", "Settling in", "Pixel buddy"][col],
        Some((true, -1)) => ["Cosy sketcher", "Cosy daydreamer", "Cosy pixel buddy"][col],
        Some((true, _)) => ["Bouncy painter", "Bouncy pal", "Bouncy pixel buddy"][col],
        Some((false, -1)) => ["Quiet sketcher", "Quiet doodler", "Quiet pixel buddy"][col],
        Some((false, _)) => ["Show-off sketcher", "Friendly show-off", "Show-off pixel buddy"][col],
    }
}

// ---------------------------------------------------------------- reading the file

/// Reads what is saved, forgiving: a file that says something odd about him gives a plain Quill back, never a lost pet.
pub fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Personality, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(serde_json::from_value::<Personality>(v).map(Personality::tidy).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lean(e: f32, c: f32, s: f32) -> Personality {
        Personality { energy_style: e, craft_style: c, social_style: s, ..Default::default() }
    }

    #[test]
    fn a_plain_quill_weighs_everything_the_same_and_a_leaning_stays_in_range() {
        let none = Personality::default();
        for k in [Kind::Sleep, Kind::Rest, Kind::Look, Kind::Play, Kind::Snack, Kind::Create, Kind::Social, Kind::Stroll] {
            assert_eq!(none.mul(k), 1.0);
        }
        let zippy = lean(1.0, 0.0, 1.0);
        assert!(zippy.mul(Kind::Play) > 1.3 && (zippy.mul(Kind::Sleep) - 0.7).abs() < 1e-6);
        let wild = lean(50.0, -9.0, -50.0);
        for k in [Kind::Sleep, Kind::Play, Kind::Social, Kind::Look, Kind::Create] {
            assert!((0.70..=1.35).contains(&wild.mul(k)), "{k:?}");
        }
        assert_eq!(lean(f32::NAN, f32::NAN, f32::NAN).mul(Kind::Play), 1.0);
    }

    #[test]
    fn five_hundred_of_anything_stays_inside_minus_one_and_one() {
        let all = [Habit::Vector, Habit::Pixel, Habit::Calm, Habit::Brisk, Habit::Night, Habit::Alone, Habit::Playback, Habit::Fetch, Habit::Trick, Habit::Scratch, Habit::Share];
        for h in all {
            let (_, target, weight, _, _) = h.rule();
            let mut v = 0.0f32;
            for _ in 0..500 {
                let next = nudge(v, target, weight);
                // Smooth: it moves towards the target and never takes a big step.
                assert!((next - v).abs() <= 0.031 && (next - target).abs() <= (v - target).abs() + 1e-6, "{h:?}");
                v = next;
                assert!((-1.0..=1.0).contains(&v), "{h:?}: {v}");
            }
            assert!(v.abs() > 0.95, "{h:?} gets there in the end: {v}");
        }
    }

    #[test]
    fn five_hundred_strokes_of_one_kind_in_one_day_move_him_only_a_little() {
        let mut p = Personality::default();
        let mut count = DayCount::new();
        let mut counted = 0;
        for _ in 0..500 {
            if let Some(n) = note(&p, &mut count, Habit::Vector) {
                p = n;
                counted += 1;
            }
        }
        assert_eq!(counted, 24, "a stroke in eight, and no more than 24 in a day");
        assert!(p.craft_style < -0.25 && p.craft_style > -0.35, "{}", p.craft_style);
        assert_eq!((p.energy_style, p.social_style), (0.0, 0.0));
        let mut q = Personality::default();
        let mut count = DayCount::new();
        for _ in 0..500 {
            q = note(&q, &mut count, Habit::Pixel).unwrap_or(q);
        }
        assert!(q.craft_style > 0.25 && q.craft_style <= 1.0);
    }

    #[test]
    fn days_of_it_make_a_leaning_and_a_new_day_starts_the_tally_again() {
        let mut p = Personality::default();
        for _day in 0..10 {
            let mut count = DayCount::new();
            for _ in 0..200 {
                p = note(&p, &mut count, Habit::Pixel).unwrap_or(p);
                p = note(&p, &mut count, Habit::Fetch).unwrap_or(p);
            }
        }
        assert!(p.craft_style > 0.9 && p.energy_style > 0.9, "{p:?}");
        assert!(p.craft_style <= 1.0 && p.energy_style <= 1.0);
    }

    #[test]
    fn the_tag_is_warm_words_and_never_a_number() {
        assert_eq!(trait_title(&Personality::default()), "Settling in");
        assert_eq!(trait_title(&lean(-0.6, 0.0, 0.0)), "Cosy daydreamer");
        assert_eq!(trait_title(&lean(0.7, 0.5, 0.0)), "Bouncy pixel buddy");
        assert_eq!(trait_title(&lean(-0.5, -0.4, -0.5)), "Quiet night-owl");
        assert_eq!(trait_title(&lean(0.0, -0.6, 0.4)), "Show-off sketcher");
        assert_eq!(trait_title(&lean(0.1, -0.6, 0.1)), "Warm-toned sketcher");
        // Every corner of the cube has something to say, and it reads like words.
        for e in [-0.8, 0.0, 0.8] {
            for c in [-0.8, 0.0, 0.8] {
                for s in [-0.8, 0.0, 0.8] {
                    let t = trait_title(&lean(e, c, s));
                    assert!(t.chars().all(|ch| ch.is_alphabetic() || ch == ' ' || ch == '-') && t.split(' ').count() <= 3, "{t}");
                }
            }
        }
    }

    #[test]
    fn colours_land_in_their_part_of_the_wheel_and_greys_in_none() {
        assert_eq!(hue_bucket("#e5484d"), Some(0));
        assert_eq!(hue_bucket("#ff0000"), Some(0));
        assert_eq!(hue_bucket("#ff8800"), Some(1));
        assert_eq!(hue_bucket("#00ff00"), Some(4));
        assert_eq!(hue_bucket("#22a559"), Some(5));
        assert_eq!(hue_bucket("#3b82f6"), Some(7));
        assert_eq!(hue_bucket("#0000ff"), Some(8));
        assert_eq!(hue_bucket("#f0f"), Some(10));
        assert_eq!(hue_bucket("#808080"), None);
        assert_eq!(hue_bucket("#000000"), None);
        assert_eq!(hue_bucket("#ffffff"), None);
        assert_eq!(hue_bucket("nope"), None);
        assert_eq!(hue_bucket(""), None);
        assert_eq!(hue_bucket("#éééééé"), None);
    }

    #[test]
    fn a_favourite_colour_needs_a_few_tastes_and_a_clear_winner() {
        let mut p = Personality::default();
        assert_eq!(p.favourite_hue(), None);
        for hex in ["#3b82f6", "#3b82f6", "#e5484d", "#22a559"] {
            p = taste(&p, hex, 1);
        }
        assert_eq!(p.favourite_hue(), None, "too few so far");
        for hex in ["#2563eb", "#3b82f6"] {
            p = taste(&p, hex, 1);
        }
        assert_eq!(p.favourite_hue(), Some(7));
        assert_eq!(p.favourite_word(), Some("sky blue"));
        assert!(p.likes("#60a5fa") && !p.likes("#e5484d") && !p.likes("#888888"));
        // A tie is no favourite at all, so it doesn't flicker.
        let tie = Personality { hue_counts: [5, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], ..Default::default() };
        assert_eq!(tie.favourite_hue(), None);
        // Greys say nothing.
        assert_eq!(taste(&Personality::default(), "#777777", 3), Personality::default());
    }

    #[test]
    fn he_plays_most_with_the_toy_he_has_played_with_most() {
        let mut p = Personality::default();
        assert_eq!(p.favourite_toy(), None);
        p.toy_plays.insert("ball".into(), 2);
        assert_eq!(p.favourite_toy(), None, "two goes isn't a favourite");
        p.toy_plays.insert("ball".into(), 5);
        p.toy_plays.insert("sprite".into(), 3);
        assert_eq!(p.favourite_toy(), Some("ball"));
    }

    #[test]
    fn his_hops_follow_his_energy_and_never_far() {
        assert_eq!(Personality::default().hop_style(), (1.0, 1.0));
        let (hi, fast) = lean(1.0, 0.0, 0.0).hop_style();
        let (lo, slow) = lean(-1.0, 0.0, 0.0).hop_style();
        assert!(hi > 1.1 && lo < 0.9 && fast > 1.05 && slow < 0.95);
    }

    #[test]
    fn his_strongest_leaning_files_his_remarks() {
        assert_eq!(Personality::default().flavour(), None);
        assert_eq!(lean(0.2, 0.0, 0.0).flavour(), None);
        assert_eq!(lean(-0.5, 0.3, 0.0).flavour(), Some(Flavour::Cosy));
        assert_eq!(lean(0.1, 0.6, 0.0).flavour(), Some(Flavour::Pixel));
        assert_eq!(lean(0.0, 0.0, 0.9).flavour(), Some(Flavour::ShowOff));
    }

    #[test]
    fn a_damaged_file_gives_back_a_plain_quill() {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "lenient")]
            p: Personality,
        }
        let bad: Holder = serde_json::from_str(r#"{"p": {"energyStyle": "lots", "hueCounts": [1,2]}}"#).unwrap();
        assert!(bad.p.is_blank());
        let wild: Holder = serde_json::from_str(r#"{"p": {"energyStyle": 40, "craftStyle": -9}}"#).unwrap();
        assert_eq!((wild.p.energy_style, wild.p.craft_style), (1.0, -1.0));
        let none: Holder = serde_json::from_str("{}").unwrap();
        assert!(none.p.is_blank());
    }
}
