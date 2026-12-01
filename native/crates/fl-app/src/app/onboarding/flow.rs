//! The first-run hello's rules (`src/ui/onboarding/flow.ts`): which step shows, what was picked, what Quill says about it, what to suggest, and
//! which optional areas to put away. Plain data and plain functions, no window in them. Held to `goldens/onboarding/flow.json`.

#[cfg(test)]
use serde_json::{json, Value};

use crate::app::mascot::lines::{line, lines};

pub const STEPS: [&str; 5] = ["hello", "make", "themes", "prefs", "done"];

/// How long a step can sit untouched before Quill nods off.
pub const DOZE_MS: f64 = 20_000.0;
pub const MAX_NAME: usize = 80;
/// Everyone starts with this one: the others open up after it.
pub const FIRST_QUEST: &str = "first-animation";
/// A streamer's own quest: it is offered once the first one is done, ahead of the quests in their kind of art.
pub const STREAM_QUEST: &str = "go-live";

/// Which features are only for streaming, in the order the Features page lists them (`src/features/streamIds.ts`).
pub const STREAM_FEATURES: [&str; 9] = ["stream-door", "quill-reacts", "stream-dares", "stream-penmods", "prompt-jar", "stream-votes", "stream-guess", "stream-overlay", "stream-twitch"];
pub const STREAMING_NAME: &str = "Streaming tools";

pub struct Interest {
    pub id: &'static str,
    pub title: &'static str,
    pub blurb: &'static str,
    pub icon: &'static str,
}

/// The cards on "What would you like to make?" (the Interactives one is left out while Interactives is hidden, as it is).
pub const INTERESTS: [Interest; 6] = [
    Interest { id: "cartoons", title: "Sketches and cartoons", blurb: "Doodles that wiggle, blink and bounce.", icon: "brush" },
    Interest { id: "sprites", title: "Game sprites and pixel art", blurb: "Heroes, baddies and chunky little pixels.", icon: "pixel" },
    Interest { id: "tiles", title: "Tiles and levels", blurb: "Grass, walls and whole worlds to explore.", icon: "tiles" },
    Interest { id: "motion", title: "Explainers and motion graphics", blurb: "Logos, titles and smooth moves.", icon: "tween" },
    Interest { id: "play", title: "Just playing", blurb: "No plan at all. The best kind of plan.", icon: "heart" },
    Interest { id: "stream", title: "Streaming it live", blurb: "Chat joins in while you draw.", icon: "live" },
];

/// What Quill says when a card is picked.
pub fn reaction_of(id: &str) -> String {
    line(&format!("onboarding.make.{id}"), &[])
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlowState {
    pub step: &'static str,
    pub interests: Vec<String>,
    /// The name for the first animation.
    pub name: String,
    /// Set when the flow ends: `done`, or `skipped` part way.
    pub ended: Option<&'static str>,
    /// The last interest picked, for Quill's reaction.
    pub last_pick: Option<String>,
    /// Put away the areas none of the picks need, when the flow finishes.
    pub tuck: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FlowAction {
    Next,
    Back,
    #[cfg_attr(not(test), allow(dead_code))]
    Skip,
    Goto(String),
    Toggle(String),
    Name(String),
    Tuck(bool),
}

pub fn start_flow(name: &str) -> FlowState {
    FlowState { step: "hello", interests: Vec::new(), name: name.to_string(), ended: None, last_pick: None, tuck: true }
}

pub fn step_index(step: &str) -> usize {
    STEPS.iter().position(|s| *s == step).unwrap_or(0)
}

impl FlowState {
    #[cfg(test)]
    pub fn to_json(&self) -> Value {
        json!({ "step": self.step, "interests": self.interests, "name": self.name, "ended": self.ended, "lastPick": self.last_pick, "tuck": self.tuck })
    }
}

pub fn reduce_flow(s: &FlowState, a: &FlowAction) -> FlowState {
    if s.ended.is_some() {
        return s.clone();
    }
    let mut n = s.clone();
    match a {
        FlowAction::Next => {
            let i = step_index(s.step);
            if i >= STEPS.len() - 1 {
                n.ended = Some("done");
            } else {
                n.step = STEPS[i + 1];
            }
        }
        FlowAction::Back => {
            let i = step_index(s.step);
            if i > 0 {
                n.step = STEPS[i - 1];
            }
        }
        FlowAction::Skip => n.ended = Some("skipped"),
        FlowAction::Goto(step) => {
            if let Some(st) = STEPS.iter().find(|x| *x == step) {
                n.step = st;
            }
        }
        FlowAction::Toggle(id) => {
            if !INTERESTS.iter().any(|x| x.id == id) {
                return n;
            }
            let on = s.interests.contains(id);
            // Kept in the order of the cards, so the suggestion doesn't depend on click order.
            n.interests = INTERESTS.iter().map(|x| x.id.to_string()).filter(|x| if x == id { !on } else { s.interests.contains(x) }).collect();
            n.last_pick = if on { None } else { Some(id.clone()) };
        }
        FlowAction::Name(name) => {
            let units: Vec<u16> = name.encode_utf16().take(MAX_NAME).collect();
            n.name = String::from_utf16_lossy(&units);
        }
        FlowAction::Tuck(on) => n.tuck = *on,
    }
    n
}

/// What Quill says on the "what would you like to make" step.
pub fn make_reaction(interests: &[String], last_pick: Option<&str>) -> String {
    if let Some(p) = last_pick {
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

// ---------------------------------------------------------------- what to suggest

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Built-in workspace id (draw, animate, pixel).
    pub workspace: &'static str,
    /// Template id to open.
    pub template: &'static str,
    /// Quest id to offer.
    pub quest: String,
    /// Help topic ids worth a look, best first.
    pub help: Vec<String>,
    /// Template for "Just a blank page", when the plain starting page doesn't suit.
    pub blank: Option<&'static str>,
    /// A panel to bring to the front, when the workspace's first one isn't where this kind of work starts.
    pub panel: Option<&'static str>,
}

impl Plan {
    #[cfg(test)]
    pub fn to_json(&self) -> Value {
        let mut o = json!({ "workspace": self.workspace, "template": self.template, "quest": self.quest, "help": self.help });
        if let Some(b) = self.blank {
            o["blank"] = json!(b);
        }
        if let Some(p) = self.panel {
            o["panel"] = json!(p);
        }
        o
    }
}

struct Base {
    workspace: &'static str,
    template: &'static str,
    quest: &'static str,
    help: &'static [&'static str],
    blank: Option<&'static str>,
    panel: Option<&'static str>,
}

fn base_of(id: &str) -> &'static Base {
    const CARTOONS: Base = Base { workspace: "animate", template: "bouncing-ball", quest: "bouncing-ball", help: &["timeline-onion", "tool-brush", "timeline-frames"], blank: None, panel: None };
    const SPRITES: Base = Base { workspace: "pixel", template: "hero-sprites", quest: "pixel-pal", help: &["pixel-art", "palette", "export-sprite-sheets"], blank: Some("blank-pixel"), panel: None };
    const TILES: Base = Base { workspace: "pixel", template: "tileset", quest: "tiles", help: &["tileset", "tilemaps", "export-godot"], blank: Some("blank-level"), panel: Some("tileset") };
    const MOTION: Base = Base { workspace: "animate", template: "bouncing-logo", quest: "bouncing-ball", help: &["tweens", "easing", "motion-paths"], blank: None, panel: None };
    const PLAY: Base = Base { workspace: "draw", template: "blank-vector", quest: "fill-it-in", help: &["tool-brush", "command-palette", "examples"], blank: None, panel: None };
    const STREAM: Base = Base { workspace: "draw", template: "blank-vector", quest: "fill-it-in", help: &["audience", "stream-safe"], blank: None, panel: None };
    match id {
        "cartoons" => &CARTOONS,
        "sprites" => &SPRITES,
        "tiles" => &TILES,
        "motion" => &MOTION,
        "stream" => &STREAM,
        _ => &PLAY,
    }
}

/// Interests whose own quest makes a better first one than the 60-second animation (a pixel sprite, a tile).
const OWN_FIRST: [&str; 2] = ["sprites", "tiles"];

/// What to suggest for the picks: the first pick (in card order) picks the workspace and the template, help topics come from every pick, and the
/// quest is the 60-second one until that's done (sprite and tile people get their own first).
pub fn plan_for(interests: &[String], completed: &[String]) -> Plan {
    let all: Vec<&str> = INTERESTS.iter().map(|x| x.id).filter(|id| interests.iter().any(|i| i == id)).collect();
    // Streaming says how you share it, not what you make, so it never picks the workspace, template or quest.
    let picks: Vec<&str> = all.iter().copied().filter(|id| *id != "stream").collect();
    let lead = base_of(picks.first().copied().unwrap_or("play"));
    let mut help: Vec<String> = Vec::new();
    for id in if picks.is_empty() { vec!["play"] } else { picks.clone() } {
        for h in base_of(id).help {
            if !help.iter().any(|x| x == h) {
                help.push(h.to_string());
            }
        }
    }
    // A streamer's own help comes first, so it is not the one cut off.
    if all.contains(&"stream") {
        let mut front: Vec<String> = base_of("stream").help.iter().map(|s| s.to_string()).collect();
        front.extend(help);
        help = front;
    }
    let done = |q: &str| completed.iter().any(|c| c == q);
    let mut quest = FIRST_QUEST.to_string();
    // Sprite and tile people start with a quest in their own kind of art.
    let lead_id = picks.first().copied();
    if lead_id.is_some_and(|l| OWN_FIRST.contains(&l)) && !done(lead.quest) {
        quest = lead.quest.to_string();
    } else if done(FIRST_QUEST) {
        let mut next: Vec<&str> = picks.iter().map(|id| base_of(id).quest).collect();
        if all.contains(&"stream") {
            next.insert(0, STREAM_QUEST);
        }
        quest = next.iter().find(|q| !done(q)).copied().unwrap_or(lead.quest).to_string();
    }
    help.truncate(4);
    Plan { workspace: lead.workspace, template: lead.template, quest, help, blank: lead.blank, panel: lead.panel }
}

// ---------------------------------------------------------------- tucking away what was not asked for

/// The optional areas (Preferences > Features) each kind of making keeps on show.
pub fn interest_keeps(id: &str) -> Vec<&'static str> {
    match id {
        "cartoons" => vec!["audio", "text"],
        "sprites" => vec!["audio", "particles", "flow", "godot-export"],
        "tiles" => vec!["tiles", "audio", "particles", "flow", "godot-export"],
        "motion" => vec!["audio", "text", "camera", "particles"],
        "interactives" => vec!["audio", "text", "particles", "flow"],
        "stream" => STREAM_FEATURES.to_vec(),
        _ => vec![],
    }
}

/// Every area the hello may put away: the ones the picks keep (the streaming ones among them), plus Rig and Lip sync, which no pick keeps.
pub fn tuckable() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for id in ["cartoons", "sprites", "tiles", "motion", "interactives", "play", "stream"] {
        for f in interest_keeps(id) {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out.extend(["rig", "lipsync"]);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct TuckFeature {
    pub id: String,
    pub on: bool,
    /// Ids of the areas this one needs.
    pub requires: Vec<String>,
}

/// The areas to put away for these picks, in the order to switch them off. Nothing for no picks (the question was not answered), and an area that
/// a kept area needs stays on (Lip sync needs Audio, say). "Just playing" means no plan, so the making areas all stay; the streaming tools are the
/// one exception, because not picking "Streaming it live" is the answer that it is not for you.
pub fn features_to_tuck(interests: &[String], features: &[TuckFeature]) -> Vec<String> {
    if interests.is_empty() {
        return Vec::new();
    }
    let making: Vec<&String> = interests.iter().filter(|i| *i != "stream").collect();
    let no_plan = making.is_empty() || making.iter().any(|i| *i == "play");
    let keep: Vec<&str> = interests.iter().flat_map(|i| interest_keeps(i)).collect();
    let may = tuckable();
    let mut away: Vec<&TuckFeature> = features.iter().filter(|f| f.on && may.contains(&f.id.as_str()) && !keep.contains(&f.id.as_str()) && (!no_plan || STREAM_FEATURES.contains(&f.id.as_str()))).collect();
    // Whatever stays on keeps what it needs on too, so keep going until that settles.
    loop {
        let mut again = false;
        let stay: Vec<&TuckFeature> = features.iter().filter(|f| f.on && !away.iter().any(|a| a.id == f.id)).collect();
        for f in away.clone() {
            if stay.iter().any(|o| o.requires.iter().any(|r| *r == f.id)) {
                away.retain(|a| a.id != f.id);
                again = true;
            }
        }
        if !again {
            break;
        }
    }
    // One that needs another goes first, so the other is free to go.
    let needs_other = |f: &TuckFeature| f.requires.iter().any(|r| away.iter().any(|x| x.id == *r));
    away.iter().filter(|f| needs_other(f)).chain(away.iter().filter(|f| !needs_other(f))).map(|f| f.id.clone()).collect()
}

/// "Rig", "Rig and Lip sync", "Rig, Lip sync and Clip flow".
pub fn name_list(names: &[String]) -> String {
    match names.len() {
        0 | 1 => names.join(""),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

// ---------------------------------------------------------------- silly names

/// A silly name for a first animation, like "The Wobbly Pancake". `rand` is a source of numbers from 0 up to 1.
pub fn silly_name(rand: &mut dyn FnMut() -> f64, not: Option<&str>) -> String {
    let (adjectives, nouns, fallback) = (lines("sillyNames.adjectives", &[]), lines("sillyNames.nouns", &[]), lines("sillyNames.fallback", &[]));
    let mut pick = |list: &[String]| -> String { list[((rand() * list.len() as f64).floor() as usize).min(list.len() - 1)].clone() };
    for _ in 0..6 {
        let name = line("sillyNames.pattern", &[("adjective", &pick(&adjectives)), ("noun", &pick(&nouns))]);
        if Some(name.as_str()) != not {
            return name;
        }
    }
    if not == Some(fallback[0].as_str()) { fallback[1].clone() } else { fallback[0].clone() }
}

// ---------------------------------------------------------------- Quill's favourite theme

#[derive(Clone, Debug, PartialEq)]
pub struct ThemeLike {
    pub id: String,
    pub name: String,
    pub dark: bool,
}

fn mentions_strawberry(s: &str) -> bool {
    s.to_lowercase().contains("strawberry")
}

pub fn is_strawberry(t: Option<&ThemeLike>) -> bool {
    t.is_some_and(|t| mentions_strawberry(&t.id) || mentions_strawberry(&t.name))
}

/// Quill's favourite for a mode: the Strawberry theme if there is one (by id, then by name).
pub fn strawberry_for<'a>(themes: &'a [ThemeLike], dark: bool) -> Option<&'a ThemeLike> {
    let of_mode: Vec<&ThemeLike> = themes.iter().filter(|t| t.dark == dark).collect();
    let exact = if dark { "strawberry-night" } else { "strawberry" };
    of_mode.iter().find(|t| t.id == exact).or_else(|| of_mode.iter().find(|t| mentions_strawberry(&t.id))).or_else(|| of_mode.iter().find(|t| mentions_strawberry(&t.name))).copied()
}
