//! Live review: what a reviewer can say, and the reader that turns anything arriving into one of those or into nothing
//! (`src/review/wire.ts`). Plain data only.
//!
//! What a reviewer can say is this list and no other: there is no member that carries a document, a patch or a command. The sharer's
//! side reads every message through [`read_from_reviewer`], which keeps only the fields it knows, with the same caps the file readers
//! use. A peer that is not an honest Frameling can fill the inbox with capped, cleaned junk and move a pointer dot, and nothing else.

use super::clean::{clean_review_text, clean_reviewer_name, slice_units};
use serde_json::{Map, Number, Value, json};

/// The most reviewers at once. The user's decision: up to four.
pub const MAX_REVIEWERS: usize = 4;

/// Colours of the four pointers, in the order people join. Chosen to stay apart from each other and from a mark's red.
pub const POINTER_COLOURS: [&str; 4] = ["#2f7dff", "#12a56a", "#e08a00", "#b34fd6"];

/// Limits from the notes' and marks' own readers, so a keep never writes more than a file reader would take back.
pub const MAX_TEXT: usize = 4000;
pub const MAX_REPLIES: usize = 200;
pub const MAX_NOTES: usize = 2000;
pub const MAX_MARKS: usize = 2000;
pub const MAX_POINTS: usize = 2000;
pub const MAX_MARK_TEXT: usize = 500;
pub const MIN_W: f64 = 1.0;
pub const MAX_W: f64 = 16.0;
pub const DEFAULT_W: f64 = 3.0;
pub const DEFAULT_COLOR: &str = "#ff3b5c";
/// Anything a reviewer sends that is outside this is not a point on a page.
const SANE: f64 = 1e6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByeWhy {
    Ended,
    Refused,
    Full,
    Removed,
}

impl ByeWhy {
    pub fn name(self) -> &'static str {
        match self {
            ByeWhy::Ended => "ended",
            ByeWhy::Refused => "refused",
            ByeWhy::Full => "full",
            ByeWhy::Removed => "removed",
        }
    }
    pub fn from_name(s: &str) -> Option<ByeWhy> {
        Some(match s {
            "ended" => ByeWhy::Ended,
            "refused" => ByeWhy::Refused,
            "full" => ByeWhy::Full,
            "removed" => ByeWhy::Removed,
            _ => return None,
        })
    }
}

/// A note the reviewer wrote. `x`, `y` are stage pixels. A reviewer can pin to the page or one frame, never a layer.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewNote {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub frame: Option<i64>,
    /// A signature of the frames and layers they were looking at, so the sharer can say if those have since moved.
    pub sig: Option<String>,
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewReply {
    pub id: String,
    /// The reviewer's own note this answers.
    pub to: String,
    pub text: String,
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewMark {
    /// The mark as a canvas mark (`CanvasMark`): id, kind, pts and the optional colour, w, text, pin and frame.
    pub mark: Value,
    pub sig: Option<String>,
}

/// A reviewer ticking one of their own notes done (or un-ticking it).
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewTick {
    pub id: String,
    pub to: String,
    pub done: bool,
}

/// What a reviewer says that is worth keeping: it is held until the other side acknowledges its id.
#[derive(Clone, Debug, PartialEq)]
pub enum ReviewItem {
    Note(ReviewNote),
    Reply(ReviewReply),
    Mark(ReviewMark),
    Tick(ReviewTick),
}

impl ReviewItem {
    /// Which id the item carries, for the acknowledgement.
    pub fn id(&self) -> &str {
        match self {
            ReviewItem::Note(n) => &n.id,
            ReviewItem::Reply(r) => &r.id,
            ReviewItem::Tick(t) => &t.id,
            ReviewItem::Mark(m) => m.mark.get("id").and_then(Value::as_str).unwrap_or(""),
        }
    }

    /// The message as it goes down the link and into a comments file.
    pub fn to_json(&self) -> Value {
        match self {
            ReviewItem::Note(n) => {
                let mut o = json!({"t": "note", "id": n.id, "x": num(n.x), "y": num(n.y), "text": n.text, "at": num(n.at)});
                if let Some(f) = n.frame {
                    o["frame"] = json!(f);
                }
                if let Some(s) = &n.sig {
                    o["sig"] = json!(s);
                }
                o
            }
            ReviewItem::Reply(r) => json!({"t": "reply", "id": r.id, "to": r.to, "text": r.text, "at": num(r.at)}),
            ReviewItem::Tick(t) => json!({"t": "tick", "id": t.id, "to": t.to, "done": t.done}),
            ReviewItem::Mark(m) => {
                let mut o = json!({"t": "mark", "mark": m.mark});
                if let Some(s) = &m.sig {
                    o["sig"] = json!(s);
                }
                o
            }
        }
    }
}

fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 { json!(v as i64) } else { Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FromReviewer {
    /// First message after the code is proved. `gid` is the reviewer's random id for this review, so a dropped link comes back as the same person.
    Join { name: String, gid: String },
    /// Out of step: send the whole drawing again.
    Hello,
    Point { n: f64, x: f64, y: f64, off: bool },
    Item(ReviewItem),
    /// The reviewer is finished.
    Done,
}

fn finite(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|f| f.is_finite())
}
fn coord(v: Option<&Value>) -> Option<f64> {
    finite(v).filter(|f| f.abs() <= SANE)
}
fn id_of(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?;
    (!s.is_empty() && s.chars().count() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))).then(|| s.to_string())
}
fn sig_of(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?;
    (s.encode_utf16().count() <= 200).then(|| s.to_string())
}
fn words(v: Option<&Value>) -> Option<String> {
    clean_review_text(v?.as_str()?, MAX_TEXT)
}

/// How many numbers a kind needs (min, max).
fn needs(kind: &str) -> Option<(usize, usize)> {
    Some(match kind {
        "arrow" | "circle" => (4, 4),
        "text" => (2, 2),
        "scribble" => (4, MAX_POINTS * 2),
        _ => return None,
    })
}

fn is_hex_colour(s: &str) -> bool {
    let Some(h) = s.strip_prefix('#') else { return false };
    matches!(h.len(), 3 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// One mark as `readMarks` keeps it (only the part a reviewer can use): None for one that is odd, never repaired into something else.
fn read_mark(m: &Value) -> Option<Value> {
    let o = m.as_object()?;
    let kind = o.get("kind")?.as_str()?;
    let (min, max) = needs(kind)?;
    let mut pts: Vec<f64> = Vec::new();
    let raw = o.get("pts")?.as_array()?;
    let take = if raw.len() % 2 == 1 { raw.len() - 1 } else { raw.len() };
    if take < min || take > max {
        return None;
    }
    // Every number must be finite; one that isn't spoils the mark (the odd one cut off by the even rule is not looked at).
    for v in raw {
        pts.push(v.as_f64().filter(|f| f.is_finite())?);
    }
    pts.truncate(take);
    if kind == "text" && o.get("text").and_then(Value::as_str).is_none_or(|t| t.trim().is_empty()) {
        return None;
    }
    let id = o.get("id").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("kind".into(), json!(kind));
    out.insert("pts".into(), Value::Array(pts.iter().map(|p| num(*p)).collect()));
    if let Some(c) = o.get("color").and_then(Value::as_str) {
        if is_hex_colour(c) && c.to_lowercase() != DEFAULT_COLOR {
            out.insert("color".into(), json!(c));
        }
    }
    if let Some(w) = finite(o.get("w")) {
        if w >= MIN_W && w != DEFAULT_W {
            out.insert("w".into(), num(w.min(MAX_W)));
        }
    }
    if kind == "text" {
        let t = slice_units(o["text"].as_str().unwrap(), MAX_MARK_TEXT);
        out.insert("text".into(), json!(t));
    }
    if o.get("pin").and_then(Value::as_str) == Some("frame") {
        if let Some(f) = finite(o.get("frame")).filter(|f| *f >= 0.0) {
            out.insert("pin".into(), json!("frame"));
            out.insert("frame".into(), json!(js_round(f) as i64));
        }
    }
    Some(Value::Object(out))
}

/// `Math.round`: halves go up.
fn js_round(f: f64) -> f64 {
    (f + 0.5).floor()
}

/// Anything that arrives from a reviewer, read as one of the closed list or None. Unknown fields are dropped, unknown kinds are
/// refused, every number is checked, words are cleaned. `now` stamps `at` when the peer's own is wrong, so a reviewer cannot claim
/// another time (the sharer's clock is the only one that counts for ordering).
pub fn read_from_reviewer(raw: &Value, now: f64) -> Option<FromReviewer> {
    let o = raw.as_object()?;
    let t = o.get("t")?.as_str()?;
    match t {
        "join" => {
            let gid = id_of(o.get("gid"))?;
            Some(FromReviewer::Join { name: clean_reviewer_name(o.get("name").and_then(Value::as_str), "Reviewer"), gid })
        }
        "hello" => Some(FromReviewer::Hello),
        "done" => Some(FromReviewer::Done),
        "point" => {
            let (n, x, y) = (finite(o.get("n"))?, coord(o.get("x"))?, coord(o.get("y"))?);
            Some(FromReviewer::Point { n, x, y, off: o.get("off") == Some(&Value::Bool(true)) })
        }
        "note" => {
            let (id, text) = (id_of(o.get("id"))?, words(o.get("text"))?);
            let (x, y) = (coord(o.get("x"))?, coord(o.get("y"))?);
            let frame = finite(o.get("frame")).filter(|f| *f >= 0.0 && *f < 1e6).map(|f| js_round(f) as i64);
            Some(FromReviewer::Item(ReviewItem::Note(ReviewNote { id, x, y, text, frame, sig: sig_of(o.get("sig")), at: now })))
        }
        "reply" => {
            let (id, to, text) = (id_of(o.get("id"))?, id_of(o.get("to"))?, words(o.get("text"))?);
            Some(FromReviewer::Item(ReviewItem::Reply(ReviewReply { id, to, text, at: now })))
        }
        "tick" => {
            let (id, to) = (id_of(o.get("id"))?, id_of(o.get("to"))?);
            let Value::Bool(done) = o.get("done")? else { return None };
            Some(FromReviewer::Item(ReviewItem::Tick(ReviewTick { id, to, done: *done })))
        }
        "mark" => {
            let rm = o.get("mark")?.as_object()?;
            id_of(rm.get("id"))?;
            let mut m = rm.clone();
            // Words on a mark are cleaned like a note's; anything but a text mark has none.
            if rm.get("kind").and_then(Value::as_str) == Some("text") {
                m.insert("text".into(), json!(words(rm.get("text")).unwrap_or_default()));
            } else {
                m.remove("text");
            }
            let mark = read_mark(&Value::Object(m))?;
            Some(FromReviewer::Item(ReviewItem::Mark(ReviewMark { mark, sig: sig_of(o.get("sig")) })))
        }
        _ => None,
    }
}

/// A fresh id for something a reviewer writes.
pub fn new_item_id(prefix: &str, now_ms: u64, random: u32) -> String {
    format!("{prefix}{}{}", to_base36(now_ms), format!("{:0>5}", to_base36((random % 36u32.pow(5)) as u64)))
}

fn to_base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut d = Vec::new();
    while n > 0 {
        d.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    d.reverse();
    String::from_utf8(d).unwrap()
}
