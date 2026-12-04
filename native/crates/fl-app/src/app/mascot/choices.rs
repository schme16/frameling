#![allow(dead_code)]
//! What Quill picks to say: how a cheer is chosen, the first-run hello's reactions, silly names, his favourite theme and the reactions'
//! look (`src/quests/feedback.ts`, `src/ui/onboarding/flow.ts`, `src/quillreacts/react.ts`).

use super::lines::{line, lines};

/// The cheer for the Nth step done (the first is 1): the cheers go round in turn.
pub fn praise_text(pixel: bool, key: usize) -> String {
    let list = lines(if pixel { "pixel.quest.praise" } else { "quests.praise" }, &[]);
    if list.is_empty() {
        return String::new();
    }
    list[key % list.len()].clone()
}

/// What the first-run hello offers to make, with Quill's reaction to each pick. Things for Interactives is left out while Interactives is hidden.
pub const INTERACTIVES_ON: bool = false;

pub const INTERESTS: [&str; 7] = ["cartoons", "sprites", "tiles", "motion", "interactives", "play", "stream"];

pub fn interests() -> Vec<&'static str> {
    INTERESTS.iter().copied().filter(|i| *i != "interactives" || INTERACTIVES_ON).collect()
}

fn reaction_of(interest: &str) -> String {
    line(&format!("onboarding.make.{interest}"), &[])
}

/// What Quill says on the "what would you like to make" step.
pub fn make_reaction(interests: &[&str], last_pick: Option<&str>) -> String {
    if let Some(p) = last_pick.filter(|p| self::interests().contains(p)) {
        return reaction_of(p);
    }
    if interests.len() >= 4 {
        return line("onboarding.make.lots", &[]);
    }
    if !interests.is_empty() {
        return line("onboarding.make.some", &[]);
    }
    line("onboarding.make.none", &[])
}

/// A silly name for a first animation, like "The Wobbly Pancake". `rand` gives numbers from 0 up to 1.
pub fn silly_name(mut rand: impl FnMut() -> f64, not: Option<&str>) -> String {
    let adjectives = lines("sillyNames.adjectives", &[]);
    let nouns = lines("sillyNames.nouns", &[]);
    let fallback = lines("sillyNames.fallback", &[]);
    let mut pick = |list: &[String]| list[((rand() * list.len() as f64).floor().max(0.0) as usize).min(list.len() - 1)].clone();
    for _ in 0..6 {
        let name = line("sillyNames.pattern", &[("adjective", &pick(&adjectives)), ("noun", &pick(&nouns))]);
        if Some(name.as_str()) != not {
            return name;
        }
    }
    if Some(fallback[0].as_str()) == not { fallback[1].clone() } else { fallback[0].clone() }
}

/// A theme as far as Quill's favourite goes.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeLike {
    pub id: String,
    pub name: String,
    pub dark: bool,
}

fn has_strawberry(s: &str) -> bool {
    s.to_lowercase().contains("strawberry")
}

/// Quill's favourite for a mode: the Strawberry theme if there is one (by id, then by name).
pub fn strawberry_for(themes: &[ThemeLike], dark: bool) -> Option<&ThemeLike> {
    let of_mode: Vec<&ThemeLike> = themes.iter().filter(|t| t.dark == dark).collect();
    let exact = of_mode.iter().find(|t| t.id == if dark { "strawberry-night" } else { "strawberry" });
    if let Some(e) = exact {
        return Some(e);
    }
    of_mode.iter().find(|t| has_strawberry(&t.id)).or_else(|| of_mode.iter().find(|t| has_strawberry(&t.name))).copied()
}

pub fn is_strawberry(id: &str, name: &str) -> bool {
    has_strawberry(id) || has_strawberry(name)
}

/// Which one of a set, from a number between 0 and 1.
pub fn pick_of<T>(xs: &[T], rand: f64) -> &T {
    let i = (rand * xs.len() as f64).floor();
    &xs[(i.max(0.0) as usize).min(xs.len() - 1)]
}

/// The reactions Quill gives the people watching (a cheer, a hop, a snack, a nuzzle, a wave): what he does and the set of lines to pick from.
pub struct Look {
    pub anim: &'static str,
    /// How long the loop plays (eating, nuzzling) so it stops by itself.
    pub hold: Option<f64>,
    pub ms: u64,
    pub words: &'static str,
}

pub fn reaction_look(name: &str) -> Option<Look> {
    Some(match name {
        "cheer" => Look { anim: "cheer", hold: None, ms: 4200, words: "stream.cheer" },
        "hop" => Look { anim: "hop", hold: None, ms: 3600, words: "stream.hop" },
        "snack" => Look { anim: "eat", hold: Some(2600.0), ms: 3800, words: "stream.snack" },
        "nuzzle" => Look { anim: "nuzzle", hold: Some(2600.0), ms: 3800, words: "stream.nuzzle" },
        "wave" => Look { anim: "wave", hold: None, ms: 3600, words: "stream.wave" },
        _ => return None,
    })
}
