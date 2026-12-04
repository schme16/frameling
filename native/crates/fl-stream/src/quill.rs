//! What Quill does for the audience (`src/quillreacts/`): his reactions, his signs, and welcoming somebody new. The pure part: what an
//! arrival is, how a crowd of them is gathered into a turn, what he says for each, and the short in-memory lists that stop him
//! greeting the same person twice or a person you said no to. Nothing here shows anything or keeps anything on disk.

use crate::text::{clean_chat_text, clean_display_name};
use serde_json::Value;
use std::sync::LazyLock;

static LINES: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../fl-app/assets/mascot/lines.json")).unwrap_or(Value::Null));

/// All of a line entry (several bubbles, or a set to pick from) with `{gaps}` filled. A single line comes back as a list of one.
pub fn lines(id: &str, vars: &[(&str, &str)]) -> Vec<String> {
    let t = LINES.get(id).and_then(|e| e.get("text"));
    let list: Vec<String> = match t {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
        _ => vec![],
    };
    list.into_iter().map(|t| vars.iter().fold(t, |t, (k, v)| t.replace(&format!("{{{k}}}"), v))).collect()
}

/// Which of a set, from a number between 0 and 1.
pub fn pick<'a, T>(xs: &'a [T], rand: f64) -> Option<&'a T> {
    if xs.is_empty() { None } else { Some(&xs[(xs.len() - 1).min((rand.max(0.0) * xs.len() as f64).floor() as usize)]) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Cheer,
    Hop,
    Snack,
    Nuzzle,
    Wave,
}

pub const REACTIONS: [Reaction; 5] = [Reaction::Cheer, Reaction::Hop, Reaction::Snack, Reaction::Nuzzle, Reaction::Wave];

impl Reaction {
    pub fn word(self) -> &'static str {
        match self {
            Reaction::Cheer => "cheer",
            Reaction::Hop => "hop",
            Reaction::Snack => "snack",
            Reaction::Nuzzle => "nuzzle",
            Reaction::Wave => "wave",
        }
    }
    /// How long the toast stays, in ms.
    pub fn ms(self) -> u64 {
        match self {
            Reaction::Cheer => 4200,
            Reaction::Hop | Reaction::Wave => 3600,
            Reaction::Snack | Reaction::Nuzzle => 3800,
        }
    }
    /// The overlay's name for what he is doing (a snack is `eat`).
    pub fn overlay_anim(self) -> &'static str {
        match self {
            Reaction::Snack => "eat",
            r => r.word(),
        }
    }
    pub fn lines(self) -> Vec<String> {
        lines(&format!("stream.{}", self.word()), &[])
    }
}

/// The audience actions for the five reactions: id, label, which, cooldown.
pub const REACTION_ACTIONS: [(&str, &str, Reaction, f64); 5] = [
    ("quill.cheer", "Quill cheers", Reaction::Cheer, 6000.0),
    ("quill.hop", "Quill hops", Reaction::Hop, 6000.0),
    ("quill.snack", "Give Quill a snack", Reaction::Snack, 10_000.0),
    ("quill.nuzzle", "Give Quill a cuddle", Reaction::Nuzzle, 10_000.0),
    ("quill.wave", "Quill waves hello", Reaction::Wave, 6000.0),
];

pub const SIGN_ACTION: &str = "quill.sign";
/// Signs are slow on purpose: each one waits for a yes.
pub const SIGN_COOLDOWN: f64 = 30_000.0;
/// The most a sign may say, in characters.
pub const SIGN_MAX: usize = 60;
/// How long a sign stays up, in ms.
pub const SIGN_UP_MS: u64 = 9000;
/// How long the question "hold up this sign?" waits for a yes before it is dropped, in ms.
pub const SIGN_ASK_MS: u64 = 15_000;

/// One sign's words, or None when nothing worth showing is left.
pub fn clean_sign(raw: &Value) -> Option<String> {
    clean_chat_text(raw, SIGN_MAX)
}

// ---------------------------------------------------------------- welcomes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WelcomeKind {
    Follow,
    Sub,
    Cheer,
    Raid,
}

impl WelcomeKind {
    pub fn word(self) -> &'static str {
        match self {
            WelcomeKind::Follow => "follow",
            WelcomeKind::Sub => "sub",
            WelcomeKind::Cheer => "cheer",
            WelcomeKind::Raid => "raid",
        }
    }
    pub fn from_action(id: &str) -> Option<WelcomeKind> {
        crate::twitch::WELCOME_ACTIONS.iter().find(|a| a.0 == id).and_then(|a| match a.2 {
            "follow" => Some(WelcomeKind::Follow),
            "sub" => Some(WelcomeKind::Sub),
            "cheer" => Some(WelcomeKind::Cheer),
            "raid" => Some(WelcomeKind::Raid),
            _ => None,
        })
    }
}

/// One person (or one raid) arriving. `name` is already clean; `amount` is bits for a cheer and people for a raid.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrival {
    pub kind: WelcomeKind,
    pub name: Option<String>,
    pub amount: Option<u64>,
    pub resub: bool,
}

/// The most any one number may say.
pub const AMOUNT_MAX: f64 = 10_000_000.0;

/// What an arrival is, from whatever came in with the action. It never refuses. The name is dropped unless `names` is true.
pub fn parse_arrival(kind: WelcomeKind, raw: &Value, names: bool) -> Arrival {
    let o = raw.as_object();
    let name = if names { o.and_then(|o| o.get("name")).and_then(|n| clean_display_name(n, 25)) } else { None };
    let n = o.and_then(|o| o.get("amount")).and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(0.0, |n| n.floor().max(0.0).min(AMOUNT_MAX)) as u64;
    Arrival { kind, name, amount: (n > 0).then_some(n), resub: o.is_some_and(|o| o.get("resub") == Some(&Value::Bool(true))) }
}

/// A short list of names kept in memory only, newest last.
#[derive(Clone, Debug)]
pub struct Names {
    pub list: Vec<String>,
    pub cap: usize,
}

impl Names {
    pub fn new(cap: usize) -> Names {
        Names { list: vec![], cap }
    }
}

fn key_of(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    name.nfc().collect::<String>().to_lowercase()
}

pub fn has_name(n: &Names, name: &str) -> bool {
    n.list.contains(&key_of(name))
}

pub fn add_name(n: &mut Names, name: &str) {
    let k = key_of(name);
    n.list.retain(|x| *x != k);
    n.list.push(k);
    if n.list.len() > n.cap {
        let drop = n.list.len() - n.cap;
        n.list.drain(..drop);
    }
}

pub const RECENT_CAP: usize = 40;
pub const DECLINED_CAP: usize = 40;
pub const MAX_NAMES: usize = 4;
pub const MAX_RAIDS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub count: u64,
    pub names: Vec<String>,
    pub amount: u64,
    pub resubs: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pile {
    pub follow: Group,
    pub sub: Group,
    pub cheer: Group,
    pub raids: Vec<Arrival>,
}

impl Pile {
    pub fn size(&self) -> u64 {
        self.follow.count + self.sub.count + self.cheer.count + self.raids.len() as u64
    }
}

#[derive(Clone, Debug)]
pub struct Recent {
    pub follow: Names,
    pub sub: Names,
}

impl Recent {
    pub fn new() -> Recent {
        Recent { follow: Names::new(RECENT_CAP), sub: Names::new(RECENT_CAP) }
    }
}

impl Default for Recent {
    fn default() -> Self {
        Recent::new()
    }
}

/// Adds one arrival. A follower or subscriber already welcomed this session is skipped altogether. A name you said no to is counted but
/// its name is left out. Past the held names or raids it is only counted. Returns whether it was taken.
pub fn add_arrival(p: &mut Pile, a: &Arrival, recent: &Recent, declined: &Names) -> bool {
    let mut name = a.name.clone();
    if let Some(n) = &name {
        let seen = match a.kind {
            WelcomeKind::Follow => has_name(&recent.follow, n),
            WelcomeKind::Sub => has_name(&recent.sub, n),
            _ => false,
        };
        if seen {
            return false;
        }
        if has_name(declined, n) {
            name = None;
        }
    }
    if a.kind == WelcomeKind::Raid {
        if p.raids.len() >= MAX_RAIDS {
            return false;
        }
        p.raids.push(Arrival { name, ..a.clone() });
        return true;
    }
    let g = match a.kind {
        WelcomeKind::Follow => &mut p.follow,
        WelcomeKind::Sub => &mut p.sub,
        _ => &mut p.cheer,
    };
    g.count += 1;
    g.amount += a.amount.unwrap_or(0);
    if a.resub {
        g.resubs += 1;
    }
    if let Some(n) = name {
        if g.names.len() < MAX_NAMES && !g.names.contains(&n) {
            g.names.push(n);
        }
    }
    true
}

/// What Quill does in one go: one kind of arrival, everyone of that kind who was waiting.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub kind: WelcomeKind,
    pub count: u64,
    pub name: Option<String>,
    pub others: u64,
    pub amount: u64,
    pub resub: bool,
}

/// Quill's priority: a raid before a cheer before a subscriber before a follower.
pub const ORDER: [WelcomeKind; 4] = [WelcomeKind::Raid, WelcomeKind::Cheer, WelcomeKind::Sub, WelcomeKind::Follow];

/// The next turn, taken out of the pile, or None when nobody is waiting.
pub fn take_turn(p: &mut Pile) -> Option<Turn> {
    for kind in ORDER {
        if kind == WelcomeKind::Raid {
            if !p.raids.is_empty() {
                let r = p.raids.remove(0);
                return Some(Turn { kind, count: 1, name: r.name, others: 0, amount: r.amount.unwrap_or(0), resub: false });
            }
            continue;
        }
        let g = match kind {
            WelcomeKind::Follow => &mut p.follow,
            WelcomeKind::Sub => &mut p.sub,
            _ => &mut p.cheer,
        };
        if g.count == 0 {
            continue;
        }
        // Several cheers are said as a total, with no name: whose cheer it was would be a guess.
        let name = if kind == WelcomeKind::Cheer && g.count > 1 { None } else { g.names.first().cloned() };
        let turn = Turn { kind, count: g.count, others: if name.is_some() { g.count - 1 } else { 0 }, name, amount: g.amount, resub: g.resubs == g.count };
        *g = Group::default();
        return Some(turn);
    }
    None
}

/// What a turn looks like on screen: the toast's Quill clip, which clip the overlay plays, how long he stays.
pub struct Look {
    pub moment: &'static str,
    pub ms: u64,
}

pub fn look_for(kind: WelcomeKind) -> Look {
    match kind {
        WelcomeKind::Follow => Look { moment: "wave", ms: 3800 },
        WelcomeKind::Sub => Look { moment: "nuzzle", ms: 4200 },
        WelcomeKind::Cheer => Look { moment: "cheer", ms: 4200 },
        WelcomeKind::Raid => Look { moment: "cheer", ms: 6000 },
    }
}

/// The words for a turn. `named` says whether the name may be said.
pub fn welcome_words(t: &Turn, named: bool, rand: f64) -> String {
    let name = if named { t.name.clone() } else { None };
    let many = t.count > 1;
    let (nm, others, count, bits, raiders) = (name.clone().unwrap_or_default(), t.others.to_string(), t.count.to_string(), t.amount.to_string(), t.amount.max(1).to_string());
    let vars = [("name", nm.as_str()), ("others", others.as_str()), ("count", count.as_str()), ("bits", bits.as_str()), ("raiders", raiders.as_str())];
    let id = match t.kind {
        WelcomeKind::Raid => if name.is_some() { "stream.welcome.raid.named" } else { "stream.welcome.raid" },
        WelcomeKind::Cheer => if name.is_some() && !many { "stream.welcome.cheer.named" } else if many { "stream.welcome.cheer.many" } else { "stream.welcome.cheer" },
        WelcomeKind::Sub => if name.is_some() { if many { "stream.welcome.sub.crowd.named" } else if t.resub { "stream.welcome.resub.named" } else { "stream.welcome.sub.named" } } else if many { "stream.welcome.sub.crowd" } else { "stream.welcome.sub" },
        WelcomeKind::Follow => if name.is_some() { if many { "stream.welcome.follow.crowd.named" } else { "stream.welcome.follow.named" } } else if many { "stream.welcome.follow.crowd" } else { "stream.welcome.follow" },
    };
    let set = lines(id, &vars);
    pick(&set, rand).cloned().unwrap_or_default()
}

/// The question before a name is said, built from his lines.
pub fn ask_words(t: &Turn) -> String {
    let nm = t.name.clone().unwrap_or_default();
    let others = t.others.to_string();
    let vars = [("name", nm.as_str()), ("others", others.as_str())];
    lines(if t.others > 0 { "stream.welcome.ask.more" } else { "stream.welcome.ask" }, &vars).into_iter().next().unwrap_or_default()
}
