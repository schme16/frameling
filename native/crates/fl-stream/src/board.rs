//! Stream control, the board, as plain data and pure functions (`src/streamboard/tiles.ts`, `layout.ts`, `privacy.ts`, `model.ts`,
//! `side.ts`). A tile is a face on a command that already exists: it holds no logic of its own, it only says which command to run for
//! the state the stream is in, and what to write on the button.

use crate::guess::RoundView;
use crate::votes::{Outcome, VoteView, percents};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    None,
    Open,
    Result,
}

impl Phase {
    pub fn word(self) -> &'static str {
        match self {
            Phase::None => "none",
            Phase::Open => "open",
            Phase::Result => "result",
        }
    }
}

/// What is going on, as numbers and flags.
#[derive(Clone, Debug, PartialEq)]
pub struct Situation {
    pub vote: Phase,
    pub vote_total: i64,
    pub guess: Phase,
    pub guess_players: i64,
    pub hints_left: i64,
    pub jar_count: usize,
    pub jar_hand: bool,
    pub audience_on: bool,
    pub drawing_allowed: bool,
    pub waiting: usize,
    pub dares_going: bool,
    pub pen_mod_on: bool,
    pub stream_safe: bool,
    pub capture_open: bool,
    pub asks: bool,
}

pub const QUIET: Situation = Situation { vote: Phase::None, vote_total: 0, guess: Phase::None, guess_players: 0, hints_left: 0, jar_count: 0, jar_hand: false, audience_on: false, drawing_allowed: false, waiting: 0, dares_going: false, pen_mod_on: false, stream_safe: false, capture_open: false, asks: false };

impl Situation {
    pub fn from_json(v: &Value) -> Situation {
        let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let ph = |k: &str| match v.get(k).and_then(Value::as_str) {
            Some("open") => Phase::Open,
            Some("result") => Phase::Result,
            _ => Phase::None,
        };
        Situation { vote: ph("vote"), vote_total: n("voteTotal"), guess: ph("guess"), guess_players: n("guessPlayers"), hints_left: n("hintsLeft"), jar_count: n("jarCount") as usize, jar_hand: b("jarHand"), audience_on: b("audienceOn"), drawing_allowed: b("drawingAllowed"), waiting: n("waiting") as usize, dares_going: b("daresGoing"), pen_mod_on: b("penModOn"), stream_safe: b("streamSafe"), capture_open: b("captureOpen"), asks: b("asks") }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Action,
    Switch,
    Audience,
}

impl Tone {
    pub fn word(self) -> &'static str {
        match self {
            Tone::Action => "action",
            Tone::Switch => "switch",
            Tone::Audience => "audience",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub command: &'static str,
    pub label: String,
    pub caption: String,
    pub on: Option<bool>,
    pub needs_window: bool,
    pub asks: Option<bool>,
}

impl Face {
    pub fn to_json(&self) -> Value {
        let mut o = json!({"command": self.command, "label": self.label, "caption": self.caption, "on": self.on, "needsWindow": self.needs_window});
        if let Some(a) = self.asks {
            o["asks"] = json!(a);
        }
        o
    }
}

pub struct TileDef {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub tone: Tone,
    pub default_on: bool,
    pub face: fn(&Situation) -> Face,
}

fn plural(n: i64, one: &str, many: Option<&str>) -> String {
    format!("{n} {}", if n == 1 { one.to_string() } else { many.map(String::from).unwrap_or_else(|| format!("{one}s")) })
}
fn on_off(on: bool) -> String {
    if on { "On".into() } else { "Off".into() }
}
fn face(command: &'static str, label: &str, caption: &str, on: Option<bool>, needs_window: bool) -> Face {
    Face { command, label: label.into(), caption: caption.into(), on, needs_window, asks: None }
}

pub const TILES: [TileDef; 14] = [
    TileDef {
        id: "vote",
        name: "Vote",
        about: "Starts a vote, ends it and shows the result, then puts the result away. The button follows what the vote is doing.",
        tone: Tone::Action,
        default_on: true,
        face: |s| match s.vote {
            Phase::Open => face("votes.end", "End the vote", &(plural(s.vote_total, "vote", None) + " in"), None, false),
            Phase::Result => face("votes.close", "Put the result away", "The vote is over", None, false),
            Phase::None => face("votes.start", "Start a vote", "", None, true),
        },
    },
    TileDef {
        id: "guess",
        name: "Guessing game",
        about: "Starts a guessing round, reveals the word, then puts the result away. The word shows on the board below only while the board is private.",
        tone: Tone::Action,
        default_on: true,
        face: |s| match s.guess {
            Phase::Open => face("guess.end", "Reveal the word", &(if s.guess_players > 0 { format!("{} guessing", plural(s.guess_players, "person", Some("people"))) } else { "Nobody has guessed yet".into() }), None, false),
            Phase::Result => face("guess.close", "Put the result away", "The round is over", None, false),
            Phase::None => face("guess.start", "Start a guessing game", "", None, true),
        },
    },
    TileDef { id: "hint", name: "Hint", about: "Shows one more letter of the secret word to everyone.", tone: Tone::Action, default_on: true, face: |s| face("guess.hint", "Give a hint", &(if s.guess == Phase::Open { format!("{} left", s.hints_left) } else { String::new() }), None, false) },
    TileDef { id: "jar", name: "Prompt jar", about: "Pulls a prompt out of the jar. What it says stays covered until you press to read it.", tone: Tone::Action, default_on: true, face: |s| face("promptjar.pull", if s.jar_hand { "Pull another prompt" } else { "Pull a prompt" }, &format!("{} in the jar", s.jar_count), None, false) },
    TileDef { id: "pass", name: "Pass on the prompt", about: "Throws away the prompt you pulled out.", tone: Tone::Action, default_on: true, face: |_| face("promptjar.pass", "Pass on this prompt", "", None, false) },
    TileDef { id: "putback", name: "Put the prompt back", about: "Puts the prompt you pulled out back in the jar, to come up another time.", tone: Tone::Action, default_on: false, face: |_| face("promptjar.putBack", "Put the prompt back", "", None, false) },
    TileDef {
        id: "audience",
        name: "Audience participation",
        about: "Lets viewers take part. Off until you switch it on. Pressing it while on switches everything off.",
        tone: Tone::Audience,
        default_on: true,
        face: |s| {
            let mut f = face("audience.toggle", "Audience participation", &on_off(s.audience_on), Some(s.audience_on), false);
            f.asks = Some(!s.audience_on && s.asks);
            f
        },
    },
    TileDef { id: "interrupt", name: "Let them interrupt", about: "Lets dares and pen tricks reach your drawing. Each is one step Undo takes back.", tone: Tone::Switch, default_on: true, face: |s| face("audience.drawing", "Let them interrupt my drawing", &on_off(s.drawing_allowed), Some(s.drawing_allowed), false) },
    TileDef { id: "queue", name: "Empty the queue", about: "Throws away everything waiting its turn. What is already happening carries on.", tone: Tone::Action, default_on: true, face: |s| face("audience.clearQueue", "Empty the queue", &(if s.waiting > 0 { format!("{} waiting", s.waiting) } else { "Nothing waiting".into() }), None, false) },
    TileDef { id: "dares", name: "Put the dares back", about: "Ends every dare that is going and puts your view and colours back.", tone: Tone::Action, default_on: true, face: |s| face("dares.stop", "Put every dare back", if s.dares_going { "A dare is going" } else { "" }, None, false) },
    TileDef { id: "pen", name: "Put my pen back", about: "Takes a pen modifier off right now.", tone: Tone::Action, default_on: true, face: |s| face("penmods.stop", "Put my pen back", if s.pen_mod_on { "A pen trick is on" } else { "" }, None, false) },
    TileDef { id: "safe", name: "Stream-safe", about: "Hides file paths, your name and keys behind stand-ins, so nothing slips out on stream.", tone: Tone::Switch, default_on: true, face: |s| face("view.streamSafe", "Stream-safe", &on_off(s.stream_safe), Some(s.stream_safe), false) },
    TileDef { id: "capture", name: "Capture view", about: "Opens or closes the clean window your streaming program captures.", tone: Tone::Switch, default_on: false, face: |s| face("capture.toggle", "Capture view", &on_off(s.capture_open), Some(s.capture_open), false) },
    TileDef { id: "obs", name: "Look for OBS", about: "Asks Frameling to look for OBS again right now.", tone: Tone::Action, default_on: false, face: |_| face("stream.obsLook", "Look for OBS", "", None, false) },
];

pub fn tile_by_id(id: &str) -> Option<&'static TileDef> {
    TILES.iter().find(|t| t.id == id)
}

/// The one red button, kept apart from the tiles and in the same place every time.
pub const STOP_COMMAND: &str = "audience.kill";
pub const STOP_LABEL: &str = "Stop everything";

// ---------------------------------------------------------------- layout

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub shown: Vec<String>,
    pub hidden: Vec<String>,
    pub size: usize,
}

pub const SIZE_STEPS: [&str; 4] = ["Small", "Medium", "Big", "Huge"];
pub const DEFAULT_SIZE: usize = 1;
/// The smallest a button may be, for each size.
pub const MIN_TILE_PX: [f32; 4] = [150.0, 190.0, 250.0, 340.0];

impl Layout {
    pub fn to_json(&self) -> Value {
        json!({"shown": self.shown, "hidden": self.hidden, "size": self.size})
    }
}

pub fn default_layout() -> Layout {
    Layout { shown: TILES.iter().filter(|t| t.default_on).map(|t| t.id.into()).collect(), hidden: TILES.iter().filter(|t| !t.default_on).map(|t| t.id.into()).collect(), size: DEFAULT_SIZE }
}

/// A saved layout read back, or the default for anything that is not one. Buttons that no longer exist are dropped, and a button this
/// version added since the layout was saved joins the end (shown if it is on by default, otherwise put away).
pub fn read_layout(raw: &Value) -> Layout {
    let Some(r) = raw.as_object() else { return default_layout() };
    let mut seen = std::collections::HashSet::new();
    let mut take = |v: Option<&Value>| -> Vec<String> {
        let mut out = vec![];
        if let Some(a) = v.and_then(Value::as_array) {
            for x in a {
                if let Some(s) = x.as_str() {
                    if tile_by_id(s).is_some() && seen.insert(s.to_string()) {
                        out.push(s.to_string());
                    }
                }
            }
        }
        out
    };
    let mut shown = take(r.get("shown"));
    let mut hidden = take(r.get("hidden"));
    for k in TILES.iter() {
        if seen.contains(k.id) {
            continue;
        }
        if k.default_on { shown.push(k.id.into()) } else { hidden.push(k.id.into()) }
    }
    let size = r.get("size").and_then(Value::as_f64).filter(|s| s.fract() == 0.0 && *s >= 0.0 && (*s as usize) < SIZE_STEPS.len()).map_or(DEFAULT_SIZE, |s| s as usize);
    Layout { shown, hidden, size }
}

pub fn same_layout(a: &Layout, b: &Layout) -> bool {
    a == b
}

/// Puts `id` at position `to` among the shown buttons (a button that was put away comes back). Others shift along.
pub fn move_to(l: &Layout, id: &str, to: f64) -> Layout {
    if !l.shown.iter().any(|x| x == id) && !l.hidden.iter().any(|x| x == id) {
        return l.clone();
    }
    let mut shown: Vec<String> = l.shown.iter().filter(|x| *x != id).cloned().collect();
    let at = (crate::votes::js_round(to).max(0.0) as usize).min(shown.len());
    shown.insert(at, id.to_string());
    Layout { shown, hidden: l.hidden.iter().filter(|x| *x != id).cloned().collect(), size: l.size }
}

/// Puts `id` where `target` is, so it takes that spot and the ones from there on move along.
pub fn move_onto(l: &Layout, id: &str, target: &str) -> Layout {
    match l.shown.iter().position(|x| x == target) {
        Some(to) if id != target => move_to(l, id, to as f64),
        _ => l.clone(),
    }
}

/// One step earlier (-1) or later (+1). Stops at the ends.
pub fn nudge(l: &Layout, id: &str, step: i32) -> Layout {
    let Some(at) = l.shown.iter().position(|x| x == id) else { return l.clone() };
    let to = at as i64 + step as i64;
    if to < 0 || to >= l.shown.len() as i64 { l.clone() } else { move_to(l, id, to as f64) }
}

/// Puts a button away. It stays in the tray, so it can come back.
pub fn put_away(l: &Layout, id: &str) -> Layout {
    if !l.shown.iter().any(|x| x == id) {
        return l.clone();
    }
    let mut hidden = l.hidden.clone();
    hidden.push(id.into());
    Layout { shown: l.shown.iter().filter(|x| *x != id).cloned().collect(), hidden, size: l.size }
}

/// Brings a put-away button back, at the end.
pub fn bring_back(l: &Layout, id: &str) -> Layout {
    if l.hidden.iter().any(|x| x == id) { move_to(l, id, l.shown.len() as f64) } else { l.clone() }
}

pub fn resize(l: &Layout, step: i32) -> Layout {
    let size = (l.size as i64 + step as i64).clamp(0, SIZE_STEPS.len() as i64 - 1) as usize;
    if size == l.size { l.clone() } else { Layout { size, ..l.clone() } }
}

// ---------------------------------------------------------------- privacy

#[derive(Clone, Debug, PartialEq)]
pub struct PrivacyFacts {
    pub answer: Option<String>,
    pub on_stream: bool,
    pub apart: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Capture,
    Apart,
    OnStream,
    SameScreen,
    Everything,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::Capture => "capture",
            Why::Apart => "apart",
            Why::OnStream => "onstream",
            Why::SameScreen => "same-screen",
            Why::Everything => "everything",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Privacy {
    pub private: bool,
    pub why: Why,
}

pub fn privacy_of(f: &PrivacyFacts) -> Privacy {
    if f.on_stream {
        return Privacy { private: false, why: Why::OnStream };
    }
    match f.answer.as_deref() {
        Some("capture") => Privacy { private: true, why: Why::Capture },
        Some("display") => if f.apart { Privacy { private: true, why: Why::Apart } } else { Privacy { private: false, why: Why::SameScreen } },
        _ => Privacy { private: false, why: Why::Everything },
    }
}

/// Whether the board covers secrets and unread words: the opposite of private.
pub fn board_covers(f: &PrivacyFacts) -> bool {
    !privacy_of(f).private
}

/// What the board says about itself in one line, in the plain words the streamer reads.
pub fn privacy_line(p: &Privacy) -> &'static str {
    match p.why {
        Why::Capture => "Private: your viewers only see the capture window, so everything shows plainly here.",
        Why::Apart => "Private: this is on a screen your viewers do not see, so everything shows plainly here.",
        Why::OnStream => "On stream: your viewers can see this board, so secrets and chat words stay covered.",
        Why::SameScreen => "Covered: this board is on the same screen as your drawing, which your viewers see. Move it to your other screen.",
        Why::Everything => "Covered: your viewers might see this board, so secrets and chat words stay covered until you press to read them.",
    }
}

// ---------------------------------------------------------------- the model

#[derive(Clone, Debug, PartialEq)]
pub struct CommandInfo {
    pub exists: bool,
    pub enabled: bool,
    pub reason: Option<String>,
}

pub const MISSING_WHY: &str = "That button has nothing to run. Streaming tools may be switched off: turn them on in Preferences > Streaming.";

/// The words for a command that cannot run now. Empty when it can.
pub fn why_not(info: Option<&CommandInfo>) -> String {
    match info {
        None => MISSING_WHY.into(),
        Some(i) if !i.exists => MISSING_WHY.into(),
        Some(i) if i.enabled => String::new(),
        Some(i) => i.reason.as_deref().map(|r| r.trim()).filter(|r| !r.is_empty()).unwrap_or("Not available right now.").into(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileView {
    pub id: String,
    pub command: String,
    pub label: String,
    pub caption: String,
    pub on: Option<bool>,
    pub tone: Tone,
    pub enabled: bool,
    pub why: String,
}

/// The tiles the layout shows, each with what it says now and whether it will work.
pub fn tile_views(sit: &Situation, layout: &Layout, info: &dyn Fn(&str) -> Option<CommandInfo>) -> Vec<TileView> {
    layout
        .shown
        .iter()
        .filter_map(|id| {
            let def = tile_by_id(id)?;
            let f = (def.face)(sit);
            let why = why_not(info(f.command).as_ref());
            Some(TileView { id: id.clone(), command: f.command.into(), label: f.label, caption: f.caption, on: f.on, tone: def.tone, enabled: why.is_empty(), why })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum PressPlan {
    Say(String),
    Run { raise: bool, ask: bool },
}

/// What pressing a button does. A command that is not there, or not usable now, says why on the board instead of nothing happening.
/// A button that opens a setup dialog brings the drawing window forward unless the streamer said to leave it.
pub fn press_plan(tile: &str, sit: &Situation, info: Option<&CommandInfo>, front: Option<&str>) -> PressPlan {
    let Some(def) = tile_by_id(tile) else { return PressPlan::Say(MISSING_WHY.into()) };
    let why = why_not(info);
    if !why.is_empty() {
        return PressPlan::Say(why);
    }
    let f = (def.face)(sit);
    PressPlan::Run { raise: f.asks == Some(true) || (f.needs_window && front != Some("stay")), ask: f.needs_window && front.is_none() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptView {
    pub id: u64,
    pub covered: bool,
    pub text: Option<String>,
}

/// The pulled prompt as the board may see it. Covered words are left out here, not hidden later.
pub fn prompt_view(hand: Option<(u64, &str)>, covers: bool, read_id: Option<u64>, scrub: &dyn Fn(&str) -> String) -> Option<PromptView> {
    let (id, text) = hand?;
    let covered = covers && read_id != Some(id);
    Some(PromptView { id, covered, text: if covered { None } else { Some(scrub(text)) } })
}

// ---------------------------------------------------------------- the private side

#[derive(Clone, Debug, PartialEq)]
pub struct VoteOpt {
    pub text: String,
    pub count: i64,
    pub percent: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoteSide {
    pub phase: Phase,
    pub question: String,
    pub options: Vec<VoteOpt>,
    pub total: i64,
    pub ends_at: Option<f64>,
    pub outcome: String,
}

/// Who won, in words. A tie names every option in it and never picks one.
pub fn outcome_words(o: &Outcome, options: &[String]) -> String {
    match o {
        Outcome::Winner(i) => format!("{} won", options.get(*i).map(String::as_str).unwrap_or("One option")),
        Outcome::Tie(ix) => format!("A tie: {}", ix.iter().map(|i| options.get(*i).map(String::as_str).unwrap_or("?")).collect::<Vec<_>>().join(", ")),
        Outcome::None => "Nobody voted".into(),
    }
}

pub fn vote_side(phase: Phase, view: Option<&VoteView>) -> VoteSide {
    let Some(v) = view.filter(|_| phase != Phase::None) else { return VoteSide { phase: Phase::None, question: String::new(), options: vec![], total: 0, ends_at: None, outcome: String::new() } };
    let pct = percents(&v.counts);
    VoteSide {
        phase,
        question: v.question.clone(),
        options: v.options.iter().enumerate().map(|(i, t)| VoteOpt { text: t.clone(), count: v.counts.get(i).copied().unwrap_or(0), percent: pct.get(i).copied().unwrap_or(0) }).collect(),
        total: v.total,
        ends_at: if phase == Phase::Open { v.ends_at } else { None },
        outcome: if phase == Phase::Result { outcome_words(&v.outcome, &v.options) } else { String::new() },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuessRow {
    pub text: Option<String>,
    pub right: bool,
}

/// The guesses as the board may list them, newest first. While covered, no word is in them.
pub fn guess_rows(recent: &[(String, bool)], covers: bool, read: bool, secret_showing: bool, scrub: &dyn Fn(&str) -> String) -> Vec<GuessRow> {
    let open = !covers || read;
    recent.iter().rev().map(|(text, right)| GuessRow { right: *right, text: if !open || (*right && !secret_showing) { None } else { Some(scrub(text)) } }).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuessSide {
    pub phase: Phase,
    pub players: u32,
    pub guesses: u32,
    pub solvers: u32,
    pub warmth: String,
    pub hints_left: usize,
    pub ends_at: Option<f64>,
    pub shown: Vec<Vec<Option<String>>>,
    pub word: Option<String>,
    pub answer: Option<String>,
    pub rows: Vec<GuessRow>,
    pub rows_covered: bool,
    pub can_write: bool,
}

pub fn guess_side(phase: Phase, view: Option<&RoundView>, secret: Option<&str>, recent: &[(String, bool)], covers: bool, read: bool, scrub: &dyn Fn(&str) -> String) -> GuessSide {
    let v = view.filter(|_| phase != Phase::None);
    let open = phase == Phase::Open;
    let word = if open && !covers { secret.map(String::from) } else { None };
    GuessSide {
        phase: if v.is_none() { Phase::None } else { phase },
        players: v.map_or(0, |v| v.players),
        guesses: v.map_or(0, |v| v.guesses),
        solvers: v.map_or(0, |v| v.solvers),
        warmth: v.map_or("none", |v| v.warmth.word()).into(),
        hints_left: if open { v.map_or(0, |v| v.hints_left) } else { 0 },
        ends_at: if open { v.and_then(|v| v.ends_at) } else { None },
        shown: v.map(|v| v.shown.clone()).unwrap_or_default(),
        word: word.clone(),
        answer: if phase == Phase::Result { v.and_then(|v| v.answer.clone()) } else { None },
        rows: if open { guess_rows(recent, covers, read, word.is_some(), scrub) } else { vec![] },
        rows_covered: open && covers && !read && !recent.is_empty(),
        can_write: !covers,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlipRow {
    pub id: u64,
    pub covered: bool,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct JarSide {
    pub count: usize,
    pub max: usize,
    pub slips: Vec<SlipRow>,
    pub any_covered: bool,
    pub any_read: bool,
}

/// The whole waiting list. Covered slips carry no words; a slip is read one at a time, or all at once.
pub fn jar_side(slips: &[(u64, String)], max: usize, covers: bool, read: &std::collections::HashSet<u64>, scrub: &dyn Fn(&str) -> String) -> JarSide {
    let rows: Vec<SlipRow> = slips
        .iter()
        .map(|(id, text)| {
            let covered = covers && !read.contains(id);
            SlipRow { id: *id, covered, text: if covered { None } else { Some(scrub(text)) } }
        })
        .collect();
    JarSide { count: rows.len(), max, any_covered: rows.iter().any(|r| r.covered), any_read: covers && slips.iter().any(|(id, _)| read.contains(id)), slips: rows }
}

/// Which slips stay read after the list changes: only those still in the jar.
pub fn keep_read(read: &std::collections::HashSet<u64>, slips: &[(u64, String)]) -> std::collections::HashSet<u64> {
    let ids: std::collections::HashSet<u64> = slips.iter().map(|s| s.0).collect();
    read.iter().copied().filter(|i| ids.contains(i)).collect()
}
