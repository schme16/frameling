//! The prompt jar's rules and its contents (`src/promptjar/logic.ts`, `jar.ts`, and `turnAway` in `actions.ts`). A prompt is only
//! words: no name, no time, no sender. The list holds nothing else.

use crate::gate::{Refusal, refusal};
use crate::text::{clean_chat_text, squeeze_space};
use serde_json::Value;

/// The most a prompt may say, in characters.
pub const PROMPT_MAX: usize = 80;
/// The most prompts the jar holds.
pub const JAR_MAX: usize = 50;
pub const DEFAULT_PACE_SECONDS: u32 = 3;
/// The pauses Preferences offers, in seconds.
pub const PACE_CHOICES: [u32; 5] = [1, 3, 8, 15, 30];

/// The pause for a remembered answer, in milliseconds. Anything that is not one of the offered pauses is the usual one.
pub fn pace_ms(answer: Option<&str>) -> f64 {
    let n: Option<u32> = answer.and_then(|a| a.trim().parse::<f64>().ok()).filter(|n| n.fract() == 0.0 && *n >= 0.0).map(|n| n as u32);
    match n {
        Some(n) if PACE_CHOICES.contains(&n) => n as f64 * 1000.0,
        _ => DEFAULT_PACE_SECONDS as f64 * 1000.0,
    }
}

/// How long until a prompt may go in, in milliseconds: 0 when it may now.
pub fn pace_left(now: f64, last: Option<f64>, wait_ms: f64) -> f64 {
    match last {
        None => 0.0,
        Some(l) => wait_ms.min((l + wait_ms - now).max(0.0)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slip {
    pub id: u64,
    pub text: String,
}

/// One prompt's words, cleaned the same way as every other thing a viewer wrote.
pub fn clean_prompt(raw: &Value) -> Option<String> {
    clean_chat_text(raw, PROMPT_MAX)
}

/// Two prompts are the same when they only differ in capitals and spacing.
pub fn same_words(a: &str, b: &str) -> bool {
    squeeze_space(&a.to_lowercase()) == squeeze_space(&b.to_lowercase())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddResult {
    Added,
    Duplicate,
    Full,
}

impl AddResult {
    pub fn word(self) -> &'static str {
        match self {
            AddResult::Added => "added",
            AddResult::Duplicate => "duplicate",
            AddResult::Full => "full",
        }
    }
}

/// Whether a prompt can go in. `held` is the jar plus the slip in the streamer's hand, `in_jar` how many are really in the jar.
pub fn can_add(held: &[&str], text: &str, in_jar: usize, max: usize) -> AddResult {
    if held.iter().any(|s| same_words(s, text)) {
        return AddResult::Duplicate;
    }
    if in_jar >= max { AddResult::Full } else { AddResult::Added }
}

/// Which slip a number between 0 and 1 picks. None for an empty jar.
pub fn pick_slip(len: usize, rand: f64) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some((len - 1).min((rand * len as f64).floor().max(0.0) as usize))
}

/// Splits something pasted into one prompt per line, cleaned, dropping what is empty or rubbish.
pub fn prompts_from_text(raw: &str) -> Vec<String> {
    raw.split('\n').filter_map(|l| clean_prompt(&Value::String(l.trim_end_matches('\r').to_string()))).collect()
}

/// Reads what storage gave back, cleaning each one again and keeping to the cap.
pub fn from_stored(raw: &Value, max: usize) -> Vec<String> {
    let Some(list) = raw.as_array() else { return vec![] };
    let mut out: Vec<String> = vec![];
    for v in list {
        let t = v.as_str().and_then(|s| clean_prompt(&Value::String(s.to_string())));
        if let Some(t) = t {
            if !out.iter().any(|o| same_words(o, &t)) {
                out.push(t);
            }
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// Says no, with why, to a prompt that cannot go in now. None when it can.
pub fn turn_away(jar_says: AddResult, now: f64, last: Option<f64>, wait_ms: f64) -> Option<Refusal> {
    if jar_says == AddResult::Full {
        return Some(refusal("full", None));
    }
    let left = pace_left(now, last, wait_ms);
    if left > 0.0 { Some(refusal("channel-wait", Some(left))) } else { None }
}

#[derive(Clone, Debug, Default)]
pub struct Jar {
    pub slips: Vec<Slip>,
    pub hand: Option<Slip>,
    pub said_full: bool,
    next_id: u64,
}

impl Jar {
    pub fn new() -> Jar {
        Jar { next_id: 1, ..Default::default() }
    }

    fn slip(&mut self, text: &str) -> Slip {
        let s = Slip { id: self.next_id.max(1), text: text.to_string() };
        self.next_id = s.id + 1;
        s
    }

    fn held(&self) -> Vec<&str> {
        self.slips.iter().map(|s| s.text.as_str()).chain(self.hand.iter().map(|s| s.text.as_str())).collect()
    }

    /// What adding these words would do, without doing it.
    pub fn would_add(&self, text: &str) -> AddResult {
        can_add(&self.held(), text, self.slips.len(), JAR_MAX)
    }

    /// Puts a cleaned prompt in. A full jar throws away nothing already inside.
    pub fn add(&mut self, text: &str) -> AddResult {
        let r = self.would_add(text);
        match r {
            AddResult::Added => {
                let s = self.slip(text);
                self.slips.push(s);
                self.said_full = false;
            }
            AddResult::Full => self.said_full = true,
            AddResult::Duplicate => {}
        }
        r
    }

    /// Notes that something was turned away for a full jar, so the card says so once.
    pub fn note_full(&mut self) {
        self.said_full = true;
    }

    pub fn count(&self) -> usize {
        self.slips.len()
    }

    /// Takes one out at random into the streamer's hand. A slip already in hand is done with and goes.
    pub fn pull_one(&mut self, rand: f64) -> Option<&Slip> {
        let i = pick_slip(self.slips.len(), rand)?;
        let s = self.slips.remove(i);
        self.hand = Some(s);
        self.said_full = false;
        self.hand.as_ref()
    }

    /// Takes this very slip out into the streamer's hand (chosen from the waiting list).
    pub fn pull_slip(&mut self, id: u64) -> Option<&Slip> {
        let i = self.slips.iter().position(|s| s.id == id)?;
        let s = self.slips.remove(i);
        self.hand = Some(s);
        self.said_full = false;
        self.hand.as_ref()
    }

    /// Puts the slip in hand back in the jar.
    pub fn put_back(&mut self) {
        if let Some(h) = self.hand.take() {
            self.slips.push(h);
        }
    }

    /// Throws the slip in hand away: "not this one".
    pub fn pass_on(&mut self) {
        self.hand = None;
    }

    /// Empties the jar and the hand in one go. Returns how many words went.
    pub fn empty(&mut self) -> usize {
        let n = self.slips.len() + usize::from(self.hand.is_some());
        self.slips.clear();
        self.hand = None;
        self.said_full = false;
        n
    }

    /// Brings back a kept jar: the words, cleaned again on the way in.
    pub fn load(&mut self, words: &[String]) {
        self.slips.clear();
        for w in words {
            let s = self.slip(w);
            self.slips.push(s);
        }
        self.hand = None;
        self.said_full = false;
    }

    /// What goes to storage when the jar is kept: the words and nothing else.
    pub fn stored(&self) -> Vec<String> {
        self.slips.iter().map(|s| s.text.clone()).collect()
    }
}
