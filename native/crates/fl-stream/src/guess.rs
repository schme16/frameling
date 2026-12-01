//! The guessing game (`src/guess/`): is this guess the word (`match.ts`), and one round with its marks, counts and hints (`round.ts`).
//!
//! The word stays inside the round: the view never carries it while the round runs (only the letters the streamer gave away), and it
//! is in the view only once the round has ended, for the reveal. A guess is matched the moment it arrives and dropped: not the text,
//! not who sent it, only how many there were and how warm the closest one was.

use crate::hash::{fresh_salt, voter_mark};
use crate::text::{clean_chat_text, has_odd, tidy};
use crate::votes::js_round;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

static WORDS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../data/guess-words.json")).unwrap());

/// The built-in list: things that are fun to draw and quick to guess.
pub fn draw_words() -> Vec<String> {
    WORDS["drawWords"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

fn squash_word(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

static KNOWN: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let mut set = HashSet::new();
    for k in ["drawWords", "knownExtra"] {
        for v in WORDS[k].as_array().unwrap() {
            set.insert(squash_word(v.as_str().unwrap()));
        }
    }
    set
});

/// True when `squashed` is a word the lists know. Used to tell a typo from a different word.
pub fn is_known_word(squashed: &str) -> bool {
    KNOWN.contains(squashed)
}

/// One built-in word, from a number between 0 and 1, never one in `not` (compared in lower case).
pub fn pick_word(rand: f64, not: &[String]) -> String {
    let skip: HashSet<String> = not.iter().map(|w| w.to_lowercase()).collect();
    let all = draw_words();
    let pool: Vec<&String> = all.iter().filter(|w| !skip.contains(*w)).collect();
    let list: Vec<&String> = if pool.is_empty() { all.iter().collect() } else { pool };
    list[(list.len() - 1).min((rand * list.len() as f64).floor() as usize)].clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Exact,
    Tidy,
    Plural,
    Sound,
    Typo,
}

impl How {
    pub fn word(self) -> &'static str {
        match self {
            How::Exact => "exact",
            How::Tidy => "tidy",
            How::Plural => "plural",
            How::Sound => "sound",
            How::Typo => "typo",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    pub right: bool,
    pub how: Option<How>,
    pub alike: f64,
}

/// Plain, lower case, one line: no accents, apostrophes or punctuation, one space between words.
pub fn normalise(raw: &str) -> String {
    let stripped: String = raw.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect();
    let s: String = stripped.nfc().collect::<String>().to_lowercase().replace('ß', "ss").replace('&', " and ");
    let s: String = s.chars().filter(|c| !matches!(c, '\'' | '’' | '`')).collect();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_letter_or_number(c) {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim_matches(' ').to_string()
}

fn is_letter_or_number(c: char) -> bool {
    static LN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}]$").unwrap());
    let mut b = [0u8; 4];
    LN.is_match(c.encode_utf8(&mut b))
}

fn is_ln(c: char) -> bool {
    is_letter_or_number(c)
}

const ARTICLES: [&str; 3] = ["a", "an", "the"];
const LEAD_FILLER: [&str; 36] = ["is", "it", "its", "that", "thats", "this", "these", "those", "maybe", "perhaps", "i", "think", "guess", "my", "a", "an", "the", "looks", "like", "lol", "um", "uh", "hm", "hmm", "oh", "ah", "omg", "pls", "please", "are", "they", "there", "some", "ok", "okay", "so"];
const TRAIL_FILLER: [&str; 8] = ["lol", "lmao", "haha", "hehe", "pls", "please", "maybe", "perhaps"];

fn tokens(n: &str) -> Vec<String> {
    if n.is_empty() { vec![] } else { n.split(' ').map(String::from).collect() }
}

fn drop_lead(t: &[String], set: &[&str]) -> Vec<String> {
    let mut i = 0;
    while i + 1 < t.len() && set.contains(&t[i].as_str()) {
        i += 1;
    }
    t[i..].to_vec()
}

fn drop_trail(t: &[String], set: &[&str]) -> Vec<String> {
    let mut end = t.len();
    while end > 1 && set.contains(&t[end - 1].as_str()) {
        end -= 1;
    }
    t[..end].to_vec()
}

const IRREGULAR: [(&str, &str); 12] = [("mice", "mouse"), ("men", "man"), ("women", "woman"), ("children", "child"), ("feet", "foot"), ("teeth", "tooth"), ("geese", "goose"), ("people", "person"), ("oxen", "ox"), ("lice", "louse"), ("leaves", "leaf"), ("loaves", "loaf")];

fn singulars(w: &str) -> Vec<String> {
    let mut out = Vec::new();
    let len = w.chars().count();
    if let Some((_, s)) = IRREGULAR.iter().find(|(p, _)| *p == w) {
        out.push(s.to_string());
    }
    if len >= 4 && w.ends_with("ies") {
        out.push(format!("{}y", &w[..w.len() - 3]));
    }
    if len >= 4 && w.ends_with("ves") {
        out.push(format!("{}f", &w[..w.len() - 3]));
        out.push(format!("{}fe", &w[..w.len() - 3]));
    }
    if len >= 4 && ["ses", "xes", "zes", "ches", "shes", "oes"].iter().any(|e| w.ends_with(e)) {
        out.push(w[..w.len() - 2].to_string());
    }
    if len >= 4 && w.ends_with('s') && !(w.ends_with("ss") || w.ends_with("us") || w.ends_with("is")) {
        out.push(w[..w.len() - 1].to_string());
    }
    out
}

fn variants(t: &[String]) -> Vec<String> {
    if t.is_empty() {
        return vec![];
    }
    let head: String = t[..t.len() - 1].concat();
    let last = &t[t.len() - 1];
    let mut all: Vec<String> = vec![format!("{head}{last}")];
    let mut add = |s: String| {
        if !all.contains(&s) {
            all.push(s);
        }
    };
    for s in singulars(last) {
        add(format!("{head}{s}"));
    }
    for (p, s) in IRREGULAR {
        if s == last {
            add(format!("{head}{p}"));
        }
    }
    all
}

/// How a word sounds, roughly: ph is f, ck is k, a hard c is k, repeated letters are one.
pub fn sounds(w: &str) -> String {
    let s = w.replace("ph", "f").replace("ck", "k");
    let mut dedup = String::with_capacity(s.len());
    let mut last: Option<char> = None;
    for c in s.chars() {
        if Some(c) != last {
            dedup.push(c);
        }
        last = Some(c);
    }
    let chars: Vec<char> = dedup.chars().collect();
    let mut out = String::with_capacity(chars.len());
    for (i, c) in chars.iter().enumerate() {
        if *c == 'c' && !matches!(chars.get(i + 1), Some('e' | 'i' | 'y')) {
            out.push('k');
        } else {
            out.push(*c);
        }
    }
    out
}

/// Edits between two strings: insert, delete, change or swap two neighbours, each one edit. Gives up (returns max + 1) past `max`.
pub fn edit_distance(a: &str, b: &str, max: f64) -> f64 {
    let x: Vec<char> = a.chars().collect();
    let y: Vec<char> = b.chars().collect();
    if (x.len() as f64 - y.len() as f64).abs() > max {
        return max + 1.0;
    }
    let mut prev2: Vec<f64> = vec![];
    let mut prev: Vec<f64> = (0..=y.len()).map(|j| j as f64).collect();
    for i in 1..=x.len() {
        let mut cur: Vec<f64> = vec![0.0; y.len() + 1];
        cur[0] = i as f64;
        let mut row_min = i as f64;
        for j in 1..=y.len() {
            let cost = if x[i - 1] == y[j - 1] { 0.0 } else { 1.0 };
            let mut d = (prev[j] + 1.0).min(cur[j - 1] + 1.0).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && x[i - 1] == y[j - 2] && x[i - 2] == y[j - 1] {
                d = d.min(prev2[j - 2] + 1.0);
            }
            cur[j] = d;
            if d < row_min {
                row_min = d;
            }
        }
        if row_min > max {
            return max + 1.0;
        }
        prev2 = prev;
        prev = cur;
    }
    prev[y.len()]
}

/// How many letters out a word of this length may be.
pub fn slack(letters: usize) -> f64 {
    if letters <= 4 { 0.0 } else if letters <= 9 { 1.0 } else { 2.0 }
}

fn plain(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Is `guess` the word `answer`? See the top of `src/guess/match.ts` for exactly what counts.
pub fn match_guess(guess: &str, answer: &str) -> Match {
    let g = normalise(guess);
    let a = normalise(answer);
    if g.is_empty() || a.is_empty() {
        return Match { right: false, how: None, alike: 0.0 };
    }
    let done = |how| Match { right: true, how: Some(how), alike: 1.0 };
    if g == a {
        return done(How::Exact);
    }
    let gt = tokens(&g);
    let at = tokens(&a);
    let g_forms = [gt.clone(), drop_lead(&gt, &ARTICLES), drop_trail(&drop_lead(&gt, &LEAD_FILLER), &TRAIL_FILLER)];
    let a_forms = [at.clone(), drop_lead(&at, &ARTICLES)];
    let g_squash: Vec<String> = g_forms.iter().map(|t| t.concat()).collect();
    let a_squash: HashSet<String> = a_forms.iter().map(|t| t.concat()).collect();
    if g_squash.iter().any(|s| a_squash.contains(s)) {
        return done(How::Tidy);
    }
    let uniq = |v: Vec<String>| {
        let mut out: Vec<String> = Vec::new();
        for s in v {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    };
    let g_vars = uniq(g_forms.iter().flat_map(|t| variants(t)).collect());
    let a_vars = uniq(a_forms.iter().flat_map(|t| variants(t)).collect());
    if g_vars.iter().any(|s| a_vars.contains(s)) {
        return done(How::Plural);
    }
    let forgivable = |gv: &str, av: &str| gv == av || !is_known_word(gv);
    let mut alike: f64 = 0.0;
    let mut sound = false;
    let mut typo = false;
    for gv in &g_vars {
        for av in &a_vars {
            let fg = sounds(gv);
            let fa = sounds(av);
            let longest = fg.chars().count().max(fa.chars().count());
            if longest > 0 {
                alike = alike.max(1.0 - edit_distance(&fg, &fa, f64::INFINITY) / longest as f64);
            }
            if !forgivable(gv, av) || !plain(gv) || !plain(av) {
                continue;
            }
            if fg == fa {
                sound = true;
            }
            let t = slack(av.chars().count());
            if t > 0.0 && gv.chars().next() == av.chars().next() && edit_distance(gv, av, t) <= t {
                typo = true;
            }
        }
    }
    if sound {
        return done(How::Sound);
    }
    if typo {
        return done(How::Typo);
    }
    Match { right: false, how: None, alike: alike.min(0.99) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Warmth {
    None,
    Cold,
    Cool,
    Warm,
    Hot,
}

impl Warmth {
    pub fn word(self) -> &'static str {
        match self {
            Warmth::None => "none",
            Warmth::Cold => "cold",
            Warmth::Cool => "cool",
            Warmth::Warm => "warm",
            Warmth::Hot => "hot",
        }
    }
}

/// How close the nearest wrong guess is, as a word. It says how alike the spelling is and nothing about what the guess was.
pub fn warmth_of(alike: f64) -> Warmth {
    if alike >= 0.75 { Warmth::Hot } else if alike >= 0.55 { Warmth::Warm } else if alike >= 0.35 { Warmth::Cool } else { Warmth::Cold }
}

/// The warmer of two.
pub fn warmer(a: Warmth, b: Warmth) -> Warmth {
    if b > a { b } else { a }
}

/// Letters in a word, as the panel counts them: one number per word.
pub fn letter_counts(word: &str) -> Vec<usize> {
    word.split(crate::text::is_js_space).map(|w| w.chars().filter(|c| is_ln(*c)).count()).filter(|n| *n > 0).collect()
}

// ---------------------------------------------------------------- a round

pub const WORD_MAX: usize = 40;
pub const GUESS_MAX: usize = 60;
pub const NAME_MAX: usize = 24;
pub const PLAYER_ID_MAX: usize = 64;
pub const MAX_PLAYERS: usize = 5000;
pub const MAX_GUESSES_EACH: u32 = 25;
pub const RECENT_MAX: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    First,
    Timer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Solved,
    Timeup,
    Revealed,
}

impl Reason {
    pub fn word(self) -> &'static str {
        match self {
            Reason::Solved => "solved",
            Reason::Timeup => "timeup",
            Reason::Revealed => "revealed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turned {
    Closed,
    NoGuess,
    NoPlayer,
    TooMany,
    Full,
    Solved,
}

impl Turned {
    pub const ALL: [Turned; 6] = [Turned::Closed, Turned::NoGuess, Turned::NoPlayer, Turned::TooMany, Turned::Full, Turned::Solved];
    pub fn word(self) -> &'static str {
        match self {
            Turned::Closed => "closed",
            Turned::NoGuess => "no-guess",
            Turned::NoPlayer => "no-player",
            Turned::TooMany => "too-many",
            Turned::Full => "full",
            Turned::Solved => "solved",
        }
    }
    /// What the door says: a person who has already got it and one who has used up their guesses both hear `again`, so the door never says a word was right.
    pub fn door_word(self) -> &'static str {
        match self {
            Turned::Solved | Turned::TooMany => "again",
            t => t.word(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoundSetup {
    pub word: String,
    pub seconds: Option<u32>,
    pub ending: Ending,
}

/// The streamer's own words, tidied. Says why not in plain words when it cannot be a word.
pub fn clean_setup(raw: &Value) -> Result<RoundSetup, String> {
    let word = tidy(raw.get("word").unwrap_or(&Value::Null), WORD_MAX);
    if word.is_empty() {
        return Err("Give the round a word to draw.".into());
    }
    if letter_counts(&word).is_empty() {
        return Err("The word needs some letters in it.".into());
    }
    let seconds = raw.get("seconds").and_then(Value::as_f64).filter(|s| s.is_finite() && *s >= 10.0).map(|s| js_round(s).min(3600.0) as u32);
    let ending = if raw.get("ending").and_then(Value::as_str) == Some("timer") { Ending::Timer } else { Ending::First };
    Ok(RoundSetup { word, seconds, ending })
}

/// A player id as it may be used: a short string or a whole number, with nothing odd in it.
pub fn clean_player(raw: &Value) -> Option<String> {
    crate::votes::clean_voter(raw).filter(|t| t.encode_utf16().count() <= PLAYER_ID_MAX && !has_odd(t))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Winner {
    pub name: Option<String>,
    pub after_ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoundView {
    pub open: bool,
    pub letters: Vec<usize>,
    pub shown: Vec<Vec<Option<String>>>,
    pub hints_left: usize,
    pub players: u32,
    pub guesses: u32,
    pub solvers: u32,
    pub warmth: Warmth,
    pub started_at: f64,
    pub ends_at: Option<f64>,
    pub ended_at: Option<f64>,
    pub ending: Ending,
    pub reason: Option<Reason>,
    pub winner: Option<Winner>,
    pub answer: Option<String>,
    pub turned_away: HashMap<Turned, u64>,
}

impl RoundView {
    pub fn to_json(&self) -> Value {
        let mut turned = serde_json::Map::new();
        for t in Turned::ALL {
            turned.insert(t.word().into(), json!(self.turned_away.get(&t).copied().unwrap_or(0)));
        }
        json!({
            "status": if self.open { "open" } else { "ended" },
            "letters": self.letters,
            "shown": self.shown,
            "hintsLeft": self.hints_left,
            "players": self.players,
            "guesses": self.guesses,
            "solvers": self.solvers,
            "warmth": self.warmth.word(),
            "startedAt": self.started_at,
            "endsAt": self.ends_at,
            "endedAt": self.ended_at,
            "ending": match self.ending { Ending::First => "first", Ending::Timer => "timer" },
            "reason": self.reason.map(|r| r.word()),
            "winner": self.winner.as_ref().map(|w| json!({"name": w.name, "afterMs": w.after_ms})),
            "answer": self.answer,
            "turnedAway": turned,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub text: String,
    pub mark: String,
    pub right: bool,
    pub alike: f64,
    pub how: Option<How>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cast {
    Right,
    Wrong,
    Turned(Turned),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecentGuess {
    pub text: String,
    pub right: bool,
}

struct Player {
    n: u32,
    solved: bool,
}

pub struct Round {
    setup: RoundSetup,
    started_at: f64,
    word: String,
    letters: Vec<usize>,
    max_hints: usize,
    given: HashMap<(usize, usize), String>,
    turned: HashMap<Turned, u64>,
    marks: Option<HashMap<String, Player>>,
    salt: Option<Vec<u8>>,
    ended_at: Option<f64>,
    reason: Option<Reason>,
    players: u32,
    guesses: u32,
    solvers: u32,
    warmth: Warmth,
    winner: Option<Winner>,
    recent: Vec<RecentGuess>,
}

impl Round {
    pub fn new(setup: RoundSetup, now: f64, salt: Option<Vec<u8>>) -> Round {
        let letters = letter_counts(&setup.word);
        let total: usize = letters.iter().sum();
        Round {
            started_at: now,
            word: setup.word.clone(),
            max_hints: (total / 3).max(1),
            letters,
            given: HashMap::new(),
            turned: HashMap::new(),
            marks: Some(HashMap::new()),
            salt: Some(salt.unwrap_or_else(fresh_salt)),
            ended_at: None,
            reason: None,
            players: 0,
            guesses: 0,
            solvers: 0,
            warmth: Warmth::None,
            winner: None,
            recent: vec![],
            setup,
        }
    }

    pub fn is_open(&self) -> bool {
        self.ended_at.is_none()
    }

    fn refuse(&mut self, why: Turned) -> Turned {
        *self.turned.entry(why).or_insert(0) += 1;
        why
    }

    fn grid(&self) -> Vec<Vec<char>> {
        self.word.split(crate::text::is_js_space).map(|w| w.chars().filter(|c| is_ln(*c)).collect::<Vec<char>>()).filter(|w| !w.is_empty()).collect()
    }

    pub fn view(&self) -> RoundView {
        RoundView {
            open: self.ended_at.is_none(),
            letters: self.letters.clone(),
            shown: self.letters.iter().enumerate().map(|(wi, n)| (0..*n).map(|li| self.given.get(&(wi, li)).cloned()).collect()).collect(),
            hints_left: self.max_hints.saturating_sub(self.given.len()),
            players: self.players,
            guesses: self.guesses,
            solvers: self.solvers,
            warmth: self.warmth,
            started_at: self.started_at,
            ends_at: self.setup.seconds.map(|s| self.started_at + s as f64 * 1000.0),
            ended_at: self.ended_at,
            ending: self.setup.ending,
            reason: self.reason,
            winner: self.winner.clone(),
            answer: if self.ended_at.is_none() { None } else if self.word.is_empty() { None } else { Some(self.word.clone()) },
            turned_away: self.turned.clone(),
        }
    }

    /// Checks a guess without counting it. The raw id is turned into a mark here and goes no further.
    pub fn prepare(&mut self, guess: &Value, player: &Value, name: &Value, names: bool) -> Result<Prepared, Turned> {
        if self.ended_at.is_some() || self.salt.is_none() || self.marks.is_none() {
            return Err(self.refuse(Turned::Closed));
        }
        let Some(text) = clean_chat_text(guess, GUESS_MAX) else { return Err(self.refuse(Turned::NoGuess)) };
        let Some(id) = clean_player(player) else { return Err(self.refuse(Turned::NoPlayer)) };
        let mark = voter_mark(self.salt.as_ref().unwrap(), &id);
        let marks = self.marks.as_ref().unwrap();
        let before = marks.get(&mark);
        if before.is_some_and(|b| b.solved) {
            return Err(self.refuse(Turned::Solved));
        }
        if before.is_some_and(|b| b.n >= MAX_GUESSES_EACH) {
            return Err(self.refuse(Turned::TooMany));
        }
        if before.is_none() && marks.len() >= MAX_PLAYERS {
            return Err(self.refuse(Turned::Full));
        }
        let m = match_guess(&text, &self.word);
        let name = if m.right && names { clean_chat_text(name, NAME_MAX) } else { None };
        Ok(Prepared { text, mark, right: m.right, alike: m.alike, how: m.how, name })
    }

    /// Counts a prepared guess.
    pub fn cast(&mut self, p: &Prepared, now: f64) -> Cast {
        if self.ended_at.is_some() || self.marks.is_none() {
            return Cast::Turned(self.refuse(Turned::Closed));
        }
        let before = self.marks.as_ref().unwrap().get(&p.mark).map(|b| (b.solved, b.n));
        if before.is_some_and(|b| b.0) {
            return Cast::Turned(self.refuse(Turned::Solved));
        }
        if before.is_some_and(|b| b.1 >= MAX_GUESSES_EACH) {
            return Cast::Turned(self.refuse(Turned::TooMany));
        }
        if before.is_none() && self.marks.as_ref().unwrap().len() >= MAX_PLAYERS {
            return Cast::Turned(self.refuse(Turned::Full));
        }
        if before.is_none() {
            self.marks.as_mut().unwrap().insert(p.mark.clone(), Player { n: 0, solved: false });
            self.players += 1;
        }
        self.marks.as_mut().unwrap().get_mut(&p.mark).unwrap().n += 1;
        self.guesses += 1;
        self.recent.push(RecentGuess { text: p.text.clone(), right: p.right });
        if self.recent.len() > RECENT_MAX {
            self.recent.remove(0);
        }
        if p.right {
            self.marks.as_mut().unwrap().get_mut(&p.mark).unwrap().solved = true;
            self.solvers += 1;
            if self.winner.is_none() {
                self.winner = Some(Winner { name: p.name.clone(), after_ms: (now - self.started_at).max(0.0) });
            }
            return Cast::Right;
        }
        self.warmth = warmer(self.warmth, warmth_of(p.alike));
        Cast::Wrong
    }

    /// Gives away one more letter, chosen at random (`rand` is between 0 and 1). False when none are left.
    pub fn hint(&mut self, rand: f64) -> bool {
        if self.ended_at.is_some() || self.given.len() >= self.max_hints {
            return false;
        }
        let g = self.grid();
        let mut free: Vec<(usize, usize)> = vec![];
        for (wi, w) in g.iter().enumerate() {
            for li in 0..w.len() {
                if !self.given.contains_key(&(wi, li)) {
                    free.push((wi, li));
                }
            }
        }
        if free.is_empty() {
            return false;
        }
        let (wi, li) = free[(free.len() - 1).min((rand * free.len() as f64).floor() as usize)];
        self.given.insert((wi, li), g[wi][li].to_string());
        true
    }

    /// Ends the round: the salt and every mark are thrown away. Safe to call twice.
    pub fn end(&mut self, why: Reason, now: f64) {
        if self.ended_at.is_some() {
            return;
        }
        self.ended_at = Some(now);
        self.reason = Some(why);
        self.marks = None;
        self.recent.clear();
        if let Some(s) = self.salt.as_mut() {
            s.iter_mut().for_each(|b| *b = 0);
        }
        self.salt = None;
    }

    /// The word. Only for the streamer's peek (when allowed).
    pub fn secret(&self) -> &str {
        &self.word
    }

    /// The last few guesses, newest last. Gone when the round ends.
    pub fn recent(&self) -> &[RecentGuess] {
        &self.recent
    }

    /// Forgets the word and the name too. For when the result is closed.
    pub fn forget(&mut self, now: f64) {
        self.end(Reason::Revealed, now);
        self.word.clear();
        self.winner = None;
        self.given.clear();
    }

    pub fn held(&self) -> (Option<Vec<u8>>, usize, String, Option<String>, usize) {
        (self.salt.clone(), self.marks.as_ref().map_or(0, |m| m.len()), self.word.clone(), self.winner.as_ref().and_then(|w| w.name.clone()), self.recent.len())
    }
}

/// Whole seconds, the way a person says how long it took: "23 seconds", "1 minute 5 seconds".
pub fn took(ms: f64) -> String {
    let s = js_round(ms / 1000.0).max(1.0) as i64;
    let m = s / 60;
    let r = s % 60;
    let sec = |n: i64| if n == 1 { "1 second".to_string() } else { format!("{n} seconds") };
    if m == 0 {
        return sec(s);
    }
    let mm = if m == 1 { "1 minute".to_string() } else { format!("{m} minutes") };
    if r > 0 { format!("{mm} {}", sec(r)) } else { mm }
}
