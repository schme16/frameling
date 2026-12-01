//! The counting for a vote (`src/votes/tally.ts`): a vote is made, people cast into it, it ends. No screen and no clock of its own.
//!
//! It COUNTS. It never decides anything and never touches the drawing. ONE VOTE EACH comes from a voter id the streamer's tool sends:
//! the id is turned into a mark with a salt made fresh for this vote the moment it arrives, and only the mark is kept. When the vote
//! ends the salt and every mark are thrown away.

use crate::hash::{fresh_salt, voter_mark};
use crate::text::{has_odd, js_trim, tidy, tidy_str};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const MIN_OPTIONS: usize = 2;
pub const MAX_OPTIONS: usize = 6;
pub const QUESTION_MAX: usize = 80;
pub const OPTION_MAX: usize = 40;
/// The most different voters one vote remembers a mark for.
pub const MAX_VOTERS: usize = 5000;
/// The longest a voter id may be, in characters (UTF-16 units, as today's).
pub const VOTER_ID_MAX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turned {
    Closed,
    NoOption,
    NoVoter,
    Again,
    Full,
}

impl Turned {
    pub const ALL: [Turned; 5] = [Turned::Closed, Turned::NoOption, Turned::NoVoter, Turned::Again, Turned::Full];
    pub fn word(self) -> &'static str {
        match self {
            Turned::Closed => "closed",
            Turned::NoOption => "no-option",
            Turned::NoVoter => "no-voter",
            Turned::Again => "again",
            Turned::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgainWay {
    First,
    Latest,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoIdWay {
    Refuse,
    Count,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ways {
    pub again: AgainWay,
    pub no_id: NoIdWay,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoteSetup {
    pub question: String,
    pub options: Vec<String>,
    pub seconds: Option<u32>,
}

/// The streamer's own words, tidied: one line, cut to length, empty options dropped, repeats dropped. A plain reason when it cannot be a vote.
pub fn clean_setup(raw: &Value) -> Result<VoteSetup, String> {
    let question = tidy(raw.get("question").unwrap_or(&Value::Null), QUESTION_MAX);
    if question.is_empty() {
        return Err("Give the vote a question.".into());
    }
    let mut options: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(list) = raw.get("options").and_then(Value::as_array) {
        for o in list {
            let t = tidy(o, OPTION_MAX);
            if t.is_empty() || !seen.insert(t.to_lowercase()) {
                continue;
            }
            options.push(t);
        }
    }
    if options.len() < MIN_OPTIONS {
        return Err(format!("A vote needs at least {MIN_OPTIONS} different options."));
    }
    if options.len() > MAX_OPTIONS {
        return Err(format!("A vote can have at most {MAX_OPTIONS} options."));
    }
    let seconds = raw.get("seconds").and_then(Value::as_f64).filter(|s| s.is_finite() && *s >= 5.0).map(|s| js_round(s).min(3600.0) as u32);
    Ok(VoteSetup { question, options, seconds })
}

/// `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    None,
    Winner(usize),
    Tie(Vec<usize>),
}

/// Who is ahead. No votes at all is `None`; the top count shared is a `Tie`. Never picks a winner out of a tie.
pub fn outcome_of(counts: &[i64]) -> Outcome {
    let top = counts.iter().copied().max().unwrap_or(0).max(0);
    if top == 0 {
        return Outcome::None;
    }
    let at: Vec<usize> = counts.iter().enumerate().filter(|(_, c)| **c == top).map(|(i, _)| i).collect();
    if at.len() == 1 { Outcome::Winner(at[0]) } else { Outcome::Tie(at) }
}

/// Whole-number percentages of the total that add up to 100 (the biggest remainders get the spare points). Zeros for no votes.
pub fn percents(counts: &[i64]) -> Vec<i64> {
    let total: i64 = counts.iter().sum();
    if total == 0 {
        return counts.iter().map(|_| 0).collect();
    }
    let exact: Vec<f64> = counts.iter().map(|c| *c as f64 / total as f64 * 100.0).collect();
    let mut out: Vec<i64> = exact.iter().map(|e| e.floor() as i64).collect();
    let mut spare = 100 - out.iter().sum::<i64>();
    let mut order: Vec<(usize, f64)> = exact.iter().enumerate().map(|(i, e)| (i, e - e.floor())).collect();
    order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    for (i, _) in order {
        if spare <= 0 {
            break;
        }
        out[i] += 1;
        spare -= 1;
    }
    out
}

/// What the screen may know about a vote. Counts and words only: no marks, no salt, no ids.
#[derive(Clone, Debug, PartialEq)]
pub struct VoteView {
    pub open: bool,
    pub question: String,
    pub options: Vec<String>,
    pub counts: Vec<i64>,
    pub total: i64,
    pub started_at: f64,
    pub ends_at: Option<f64>,
    pub ended_at: Option<f64>,
    pub turned_away: HashMap<Turned, u64>,
    pub outcome: Outcome,
}

impl VoteView {
    /// Today's shape, for the goldens and for the overlay.
    pub fn to_json(&self) -> Value {
        let mut turned = serde_json::Map::new();
        for t in Turned::ALL {
            turned.insert(t.word().into(), json!(self.turned_away.get(&t).copied().unwrap_or(0)));
        }
        json!({
            "status": if self.open { "open" } else { "ended" },
            "question": self.question,
            "options": self.options,
            "counts": self.counts,
            "total": self.total,
            "startedAt": self.started_at,
            "endsAt": self.ends_at,
            "endedAt": self.ended_at,
            "turnedAway": turned,
            "outcome": match &self.outcome { Outcome::None => json!({"kind": "none"}), Outcome::Winner(i) => json!({"kind": "winner", "index": i}), Outcome::Tie(v) => json!({"kind": "tie", "indices": v}) },
        })
    }
}

/// What `prepare` hands back: the option (0-based) and the voter's mark for this vote, or None for a voter with no id.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub option: usize,
    pub mark: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cast {
    Counted,
    Changed,
    Turned(Turned),
}

/// The index (0-based) an option request means. A number or digits are the option's place (1 is the first); words match an option's label.
pub fn option_index(raw: &Value, options: &[String]) -> Option<usize> {
    match raw {
        Value::Number(n) => {
            let i = n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15).map(|f| f as i64))?;
            (i >= 1 && (i as usize) <= options.len()).then(|| (i - 1) as usize)
        }
        Value::String(s) => {
            let t = tidy_str(s, OPTION_MAX).to_lowercase();
            if !t.is_empty() && t.len() <= 2 && t.bytes().all(|b| b.is_ascii_digit()) {
                let n: usize = t.parse().ok()?;
                return (n >= 1 && n <= options.len()).then(|| n - 1);
            }
            if t.is_empty() { None } else { options.iter().position(|o| o.to_lowercase() == t) }
        }
        _ => None,
    }
}

/// A voter id as it may be used: a short string or a whole number, with nothing odd in it.
pub fn clean_voter(raw: &Value) -> Option<String> {
    let v: String = match raw {
        Value::Number(n) => {
            let i = n.as_i64().filter(|i| i.abs() <= 9_007_199_254_740_991).or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_991.0).map(|f| f as i64))?;
            i.to_string()
        }
        Value::String(s) => s.clone(),
        _ => return None,
    };
    let t = js_trim(&v);
    (!t.is_empty() && t.encode_utf16().count() <= VOTER_ID_MAX && !has_odd(t)).then(|| t.to_string())
}

pub struct Vote {
    setup: VoteSetup,
    started_at: f64,
    counts: Vec<i64>,
    turned: HashMap<Turned, u64>,
    marks: Option<HashMap<String, usize>>,
    salt: Option<Vec<u8>>,
    ended_at: Option<f64>,
}

impl Vote {
    pub fn new(setup: VoteSetup, now: f64, salt: Option<Vec<u8>>) -> Vote {
        let n = setup.options.len();
        Vote { setup, started_at: now, counts: vec![0; n], turned: HashMap::new(), marks: Some(HashMap::new()), salt: Some(salt.unwrap_or_else(fresh_salt)), ended_at: None }
    }

    pub fn is_open(&self) -> bool {
        self.ended_at.is_none()
    }

    fn refuse(&mut self, why: Turned) -> Turned {
        *self.turned.entry(why).or_insert(0) += 1;
        why
    }

    pub fn view(&self) -> VoteView {
        VoteView {
            open: self.ended_at.is_none(),
            question: self.setup.question.clone(),
            options: self.setup.options.clone(),
            counts: self.counts.clone(),
            total: self.counts.iter().sum(),
            started_at: self.started_at,
            ends_at: self.setup.seconds.map(|s| self.started_at + s as f64 * 1000.0),
            ended_at: self.ended_at,
            turned_away: self.turned.clone(),
            outcome: outcome_of(&self.counts),
        }
    }

    /// Checks a request without counting it. The raw voter id is turned into a mark here and goes no further.
    pub fn prepare(&mut self, option: &Value, voter: &Value, ways: Ways) -> Result<Prepared, Turned> {
        if self.ended_at.is_some() || self.salt.is_none() || self.marks.is_none() {
            return Err(self.refuse(Turned::Closed));
        }
        let Some(option) = option_index(option, &self.setup.options) else { return Err(self.refuse(Turned::NoOption)) };
        let Some(id) = clean_voter(voter) else {
            return if ways.no_id == NoIdWay::Count { Ok(Prepared { option, mark: None }) } else { Err(self.refuse(Turned::NoVoter)) };
        };
        let mark = voter_mark(self.salt.as_ref().unwrap(), &id);
        let marks = self.marks.as_ref().unwrap();
        let before = marks.get(&mark).copied();
        if let Some(b) = before {
            if ways.again == AgainWay::First || b == option {
                return Err(self.refuse(Turned::Again));
            }
        }
        if before.is_none() && marks.len() >= MAX_VOTERS {
            return Err(self.refuse(Turned::Full));
        }
        Ok(Prepared { option, mark: Some(mark) })
    }

    /// Counts a prepared vote.
    pub fn cast(&mut self, p: &Prepared, ways: Ways) -> Cast {
        if self.ended_at.is_some() || self.marks.is_none() {
            return Cast::Turned(self.refuse(Turned::Closed));
        }
        let Some(mark) = &p.mark else {
            // No id, so no way to tell doubles apart: counted, and that is all that is known.
            if ways.no_id != NoIdWay::Count {
                return Cast::Turned(self.refuse(Turned::NoVoter));
            }
            self.counts[p.option] += 1;
            return Cast::Counted;
        };
        let before = self.marks.as_ref().unwrap().get(mark).copied();
        if let Some(b) = before {
            if ways.again == AgainWay::First || b == p.option {
                return Cast::Turned(self.refuse(Turned::Again));
            }
            self.counts[b] -= 1;
            self.counts[p.option] += 1;
            self.marks.as_mut().unwrap().insert(mark.clone(), p.option);
            return Cast::Changed;
        }
        if self.marks.as_ref().unwrap().len() >= MAX_VOTERS {
            return Cast::Turned(self.refuse(Turned::Full));
        }
        self.marks.as_mut().unwrap().insert(mark.clone(), p.option);
        self.counts[p.option] += 1;
        Cast::Counted
    }

    /// Ends the vote: the salt and every mark are thrown away. Safe to call twice.
    pub fn end(&mut self, now: f64) {
        if self.ended_at.is_some() {
            return;
        }
        self.ended_at = Some(now);
        self.marks = None;
        if let Some(s) = self.salt.as_mut() {
            s.iter_mut().for_each(|b| *b = 0);
        }
        self.salt = None;
    }

    /// For tests only: what is held in memory right now.
    pub fn held(&self) -> (Option<Vec<u8>>, Vec<String>) {
        (self.salt.clone(), self.marks.as_ref().map(|m| { let mut k: Vec<String> = m.keys().cloned().collect(); k.sort(); k }).unwrap_or_default())
    }
}

/// The lengths on offer, in seconds. 0 is "until I end it".
pub const LENGTHS: [(u32, &str); 4] = [(30, "30 seconds"), (60, "1 minute"), (120, "2 minutes"), (0, "Until I end it")];

/// The one line that says how it ended, in plain words (`resultLine` in `VoteLayer.tsx`).
pub fn result_line(v: &VoteView) -> String {
    let votes = |n: i64| if n == 1 { "1 vote".to_string() } else { format!("{n} votes") };
    match &v.outcome {
        Outcome::None => "No votes came in.".into(),
        Outcome::Winner(i) => format!("{} wins with {} of {}.", v.options[*i], votes(v.counts[*i]), v.total),
        Outcome::Tie(ix) => format!("A tie: {}, {} each.", ix.iter().map(|i| v.options[*i].clone()).collect::<Vec<_>>().join(" and "), votes(v.counts[ix[0]])),
    }
}

/// `clock` in `VoteLayer.tsx`: seconds as `m:ss`.
pub fn clock(s: i64) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

/// Seconds left, rounded up, never below zero.
pub fn seconds_left(ends_at: f64, now: f64) -> i64 {
    ((ends_at - now) / 1000.0).ceil().max(0.0) as i64
}
