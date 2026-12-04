//! The stream overlay (`src/shared/streamOverlay.ts`, `src/main/overlayHandler.ts`, `overlayHub.ts`). The overlay is a web page on
//! camera, so it is built the other way round from everything else: it is not handed the app's state and asked to hide the private
//! parts, it is handed a short list of plain facts (this word, this many seconds, this count) and nothing else can ride along.
//! `clean_overlay_state` is the gate: unknown fields are dropped, every word is cut, boiled down and scrubbed of paths, web
//! addresses, @names, e-mail addresses and anything that looks like a key.

use crate::door::{host_ok, same_key};
use crate::text::{is_js_space, js_trim, take_chars, without_links_and_mentions};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

pub const OVERLAY_PREFIX: &str = "/overlay";
/// How often the page asks for what is going on, in ms.
pub const OVERLAY_POLL_MS: u64 = 400;
/// A state older than this is treated as empty.
pub const OVERLAY_STALE_MS: f64 = 15_000.0;
pub const OVERLAY_ANIMS: [&str; 7] = ["cheer", "hop", "eat", "nuzzle", "wave", "holding", "think"];
pub const WORDS_MAX: usize = 120;
pub const LABEL_MAX: usize = 40;
pub const OPTIONS_MAX: usize = 6;
pub const CHIPS_MAX: usize = 3;
pub const TIMER_SPLITS_MAX: usize = 4;
pub const TIMER_KINDS: [&str; 3] = ["pomodoro", "stopwatch", "countdown"];

#[derive(Clone, Debug, PartialEq)]
pub struct Quill {
    pub id: i64,
    pub anim: String,
    pub words: String,
    pub sign: bool,
    pub until: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub text: String,
    pub started_at: f64,
    pub ends_at: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Countdown {
    pub text: String,
    pub ends_at: f64,
    pub over: bool,
    pub until: f64,
}
/// A split on the timer card: what it was called, the time it was taken at, how far ahead or behind the best run, and whether the lap was the best yet.
#[derive(Clone, Debug, PartialEq)]
pub struct TimerSplit {
    pub name: String,
    pub time: String,
    pub delta: Option<String>,
    pub gold: bool,
}
/// The timer the streamer is showing (the Timers panel): which kind, what it is called now, the time on its face, and the last few splits.
#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    pub kind: String,
    pub label: String,
    pub text: String,
    pub running: bool,
    pub splits: Vec<TimerSplit>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    pub ends_at: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub id: i64,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct VoteOption {
    pub label: String,
    pub votes: i64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Vote {
    pub open: bool,
    pub question: String,
    pub options: Vec<VoteOption>,
    pub ends_at: Option<f64>,
    pub winner: i64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub text: String,
    pub raised: String,
    pub accent: String,
    pub line: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub theme: Option<Theme>,
    pub quill: Option<Quill>,
    pub banner: Option<Banner>,
    pub countdown: Option<Countdown>,
    pub chips: Vec<Chip>,
    pub prompt: Option<Prompt>,
    pub vote: Option<Vote>,
    /// Only the native app has this (its Timers panel); today's overlay has no timer.
    pub timer: Option<Timer>,
}

/// A number as JavaScript writes it: a whole one has no `.0`.
pub fn n(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9.0e15 { json!(v as i64) } else { json!(v) }
}

impl State {
    pub fn to_json(&self) -> Value {
        let mut out = self.base_json();
        if let (Some(t), Some(o)) = (&self.timer, out.as_object_mut()) {
            o.insert("timer".into(), json!({"kind": t.kind, "label": t.label, "text": t.text, "running": t.running, "splits": t.splits.iter().map(|x| json!({"name": x.name, "time": x.time, "delta": x.delta, "gold": x.gold})).collect::<Vec<_>>()}));
        }
        out
    }

    fn base_json(&self) -> Value {
        json!({
            "theme": self.theme.as_ref().map(|t| json!({"dark": t.dark, "text": t.text, "raised": t.raised, "accent": t.accent, "line": t.line})),
            "quill": self.quill.as_ref().map(|q| json!({"id": q.id, "anim": q.anim, "words": q.words, "sign": q.sign, "until": n(q.until)})),
            "banner": self.banner.as_ref().map(|b| json!({"text": b.text, "startedAt": n(b.started_at), "endsAt": n(b.ends_at)})),
            "countdown": self.countdown.as_ref().map(|c| json!({"text": c.text, "endsAt": n(c.ends_at), "over": c.over, "until": n(c.until)})),
            "chips": self.chips.iter().map(|c| json!({"label": c.label, "endsAt": n(c.ends_at)})).collect::<Vec<_>>(),
            "prompt": self.prompt.as_ref().map(|p| json!({"id": p.id, "text": p.text})),
            "vote": self.vote.as_ref().map(|v| json!({"status": if v.open { "open" } else { "ended" }, "question": v.question, "options": v.options.iter().map(|o| json!({"label": o.label, "votes": o.votes})).collect::<Vec<_>>(), "endsAt": v.ends_at.map(n), "winner": v.winner})),
        })
    }
}

static INVISIBLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{C}\u{200b}-\u{200f}\u{202a}-\u{202e}\u{2060}-\u{206f}\u{feff}]").unwrap());
static EMAILS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_.+-]+@[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+").unwrap());
static KEYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u:\b)fld_[A-Za-z0-9_-]{6,}").unwrap());
static LONG_RUNS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_-]{24,}").unwrap());

/// Plain words for the overlay, cut to `max` characters. Anything not a string is "".
pub fn overlay_text(raw: &Value, max: usize) -> String {
    let Value::String(raw) = raw else { return String::new() };
    let cut = crate::text::slice_utf16(raw, 600);
    let scrubbed = crate::scrub::scrub_paths_always(&cut);
    let nfc: String = scrubbed.nfc().collect();
    let a = EMAILS.replace_all(&nfc, " ");
    let a = without_links_and_mentions(&a);
    let a = KEYS.replace_all(&a, " ");
    let a = LONG_RUNS.replace_all(&a, " ");
    // `[\s\u00a0]+` to one space: JavaScript's `\s` already holds the no-break space.
    let mut b = String::with_capacity(a.len());
    let mut sp = false;
    for c in a.chars() {
        if is_js_space(c) {
            if !sp {
                b.push(' ');
            }
            sp = true;
        } else {
            b.push(c);
            sp = false;
        }
    }
    let b = INVISIBLE.replace_all(&b, "");
    let mut c = String::with_capacity(b.len());
    let mut prev = false;
    for ch in b.chars() {
        if ch == ' ' {
            if prev {
                continue;
            }
            prev = true;
        } else {
            prev = false;
        }
        c.push(ch);
    }
    let t = take_chars(js_trim(&c), max);
    js_trim(&t).to_string()
}

fn is_hex(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()))
}

fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

/// A day: times further off than this are nonsense for a dare or a vote, so the item is dropped.
const FAR_MS: f64 = 24.0 * 3600.0 * 1000.0;
fn sane(t: Option<f64>, now: f64) -> Option<f64> {
    t.filter(|t| (t - now).abs() <= FAR_MS)
}

fn trunc(n: f64) -> i64 {
    n.trunc() as i64
}

/// Everything the overlay may carry, from whatever came in. Fields not listed here are never read, so they cannot get through; an item
/// that is wrong in any way is left out whole instead of repaired.
pub fn clean_overlay_state(raw: &Value, now: f64) -> State {
    let mut out = State::default();
    let Some(o) = raw.as_object() else { return out };
    if let Some(t) = o.get("theme").and_then(Value::as_object) {
        if ["text", "raised", "accent", "line"].iter().all(|k| t.get(*k).is_some_and(is_hex)) {
            let g = |k: &str| t[k].as_str().unwrap().to_string();
            out.theme = Some(Theme { dark: t.get("dark") == Some(&json!(true)), text: g("text"), raised: g("raised"), accent: g("accent"), line: g("line") });
        }
    }
    if let Some(q) = o.get("quill").and_then(Value::as_object) {
        let words = overlay_text(q.get("words").unwrap_or(&Value::Null), WORDS_MAX);
        let until = sane(num(q.get("until")), now);
        let anim = q.get("anim").and_then(Value::as_str).filter(|a| OVERLAY_ANIMS.contains(a)).unwrap_or("cheer").to_string();
        if let Some(until) = until {
            out.quill = Some(Quill { id: trunc(num(q.get("id")).unwrap_or(0.0)), anim, words, sign: q.get("sign") == Some(&json!(true)), until });
        }
    }
    if let Some(b) = o.get("banner").and_then(Value::as_object) {
        let text = overlay_text(b.get("text").unwrap_or(&Value::Null), WORDS_MAX);
        let started = sane(num(b.get("startedAt")), now);
        let ends = sane(num(b.get("endsAt")), now);
        if let (false, Some(e), Some(s)) = (text.is_empty(), ends, started) {
            out.banner = Some(Banner { text, started_at: s, ends_at: e });
        }
    }
    if let Some(c) = o.get("countdown").and_then(Value::as_object) {
        let ends = num(c.get("endsAt"));
        let until = num(c.get("until")).or(ends);
        if let (Some(e), Some(u)) = (sane(ends, now), sane(until, now)) {
            out.countdown = Some(Countdown { text: overlay_text(c.get("text").unwrap_or(&Value::Null), LABEL_MAX * 2), ends_at: e, over: c.get("over") == Some(&json!(true)), until: u });
        }
    }
    if let Some(list) = o.get("chips").and_then(Value::as_array) {
        for x in list.iter().take(CHIPS_MAX) {
            let k = x.as_object();
            let label = k.map(|k| overlay_text(k.get("label").unwrap_or(&Value::Null), LABEL_MAX)).unwrap_or_default();
            let ends = k.and_then(|k| num(k.get("endsAt")));
            if let (false, Some(e)) = (label.is_empty(), sane(ends, now)) {
                out.chips.push(Chip { label, ends_at: e });
            }
        }
    }
    if let Some(p) = o.get("prompt").and_then(Value::as_object) {
        let text = overlay_text(p.get("text").unwrap_or(&Value::Null), WORDS_MAX);
        if !text.is_empty() {
            out.prompt = Some(Prompt { id: trunc(num(p.get("id")).unwrap_or(0.0)), text });
        }
    }
    if let Some(t) = o.get("timer").and_then(Value::as_object) {
        let kind = t.get("kind").and_then(Value::as_str).filter(|k| TIMER_KINDS.contains(k));
        let text = overlay_text(t.get("text").unwrap_or(&Value::Null), 12);
        if let (Some(kind), false, true) = (kind, text.is_empty(), text.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '.')) {
            let splits = t.get("splits").and_then(Value::as_array).map(|l| l.iter().rev().take(TIMER_SPLITS_MAX).rev().filter_map(Value::as_object).filter_map(|x| {
                let name = overlay_text(x.get("name").unwrap_or(&Value::Null), LABEL_MAX);
                let time = overlay_text(x.get("time").unwrap_or(&Value::Null), 12);
                let delta = Some(overlay_text(x.get("delta").unwrap_or(&Value::Null), 12)).filter(|d| !d.is_empty());
                (!name.is_empty() && !time.is_empty()).then(|| TimerSplit { name, time, delta, gold: x.get("gold") == Some(&json!(true)) })
            }).collect()).unwrap_or_default();
            out.timer = Some(Timer { kind: kind.to_string(), label: overlay_text(t.get("label").unwrap_or(&Value::Null), LABEL_MAX), text, running: t.get("running") == Some(&json!(true)), splits });
        }
    }
    if let Some(v) = o.get("vote").and_then(Value::as_object) {
        if let Some(list) = v.get("options").and_then(Value::as_array) {
            let question = overlay_text(v.get("question").unwrap_or(&Value::Null), 80);
            let mut options: Vec<VoteOption> = vec![];
            for x in list.iter().take(OPTIONS_MAX) {
                let k = x.as_object();
                let label = k.map(|k| overlay_text(k.get("label").unwrap_or(&Value::Null), LABEL_MAX)).unwrap_or_default();
                let votes = k.and_then(|k| num(k.get("votes")));
                match (label.is_empty(), votes) {
                    (false, Some(votes)) => options.push(VoteOption { label, votes: trunc(votes).clamp(0, 1_000_000) }),
                    _ => {
                        options.clear();
                        break;
                    }
                }
            }
            // A time that is not a number is read as none, as today's does.
            let ends = match v.get("endsAt") {
                None | Some(Value::Null) => None,
                other => num(other),
            };
            let status = v.get("status").and_then(Value::as_str);
            if let (true, Some(open)) = (options.len() >= 2, status.filter(|s| *s == "open" || *s == "ended").map(|s| s == "open")) {
                if ends.is_none_or(|t| sane(Some(t), now).is_some()) {
                    let w = num(v.get("winner")).filter(|w| w.fract() == 0.0 && *w >= 0.0 && (*w as usize) < options.len());
                    out.vote = Some(Vote { open, question, options, ends_at: ends, winner: w.map_or(-1, |w| w as i64) });
                }
            }
        }
    }
    out
}

/// What is still true at `now`: a reaction, a countdown or a chip whose time has gone is dropped.
pub fn live_overlay(s: &State, now: f64) -> State {
    State {
        theme: s.theme.clone(),
        quill: s.quill.clone().filter(|q| q.until > now),
        banner: s.banner.clone().filter(|b| b.ends_at > now),
        countdown: s.countdown.clone().filter(|c| c.until > now),
        chips: s.chips.iter().filter(|c| c.ends_at > now).cloned().collect(),
        prompt: s.prompt.clone(),
        vote: s.vote.clone(),
        timer: s.timer.clone(),
    }
}

/// True when there is nothing at all to show.
pub fn overlay_is_empty(s: &State) -> bool {
    s.quill.is_none() && s.banner.is_none() && s.countdown.is_none() && s.chips.is_empty() && s.prompt.is_none() && s.vote.is_none() && s.timer.is_none()
}

/// Words that must never appear on the overlay whatever the app says: who is signed in to this computer, and what it is called.
pub fn private_words_of(user: &str, host: &str) -> Vec<String> {
    let first_label = host.split('.').next().unwrap_or("");
    let mut out: Vec<String> = vec![];
    for w in [user, first_label] {
        let t = js_trim(w).to_string();
        if t.chars().count() >= 4 && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The state with every one of `words` taken out (whole words, any case).
pub fn without_words(state: &State, words: &[String]) -> State {
    if words.is_empty() {
        return state.clone();
    }
    let esc: Vec<String> = words.iter().map(|w| fancy_regex::escape(w).into_owned()).collect();
    let re = fancy_regex::Regex::new(&format!(r"(?i)(?<![\p{{L}}\p{{N}}])(?:{})(?![\p{{L}}\p{{N}}])", esc.join("|")));
    let Ok(re) = re else { return State::default() };
    let text = state.to_json().to_string();
    let replaced = re.replace_all(&text, "");
    match serde_json::from_str::<Value>(&replaced) {
        Ok(v) => state_from_json(&v),
        Err(_) => State::default(),
    }
}

/// A state read back from its own JSON (nothing is re-checked: it was cleaned already).
pub fn state_from_json(v: &Value) -> State {
    let o = v.as_object();
    let get = |k: &str| o.and_then(|o| o.get(k)).filter(|x| !x.is_null());
    let mut s = State::default();
    if let Some(t) = get("theme").and_then(Value::as_object) {
        let g = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        s.theme = Some(Theme { dark: t.get("dark") == Some(&json!(true)), text: g("text"), raised: g("raised"), accent: g("accent"), line: g("line") });
    }
    let f = |m: &Map<String, Value>, k: &str| m.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let st = |m: &Map<String, Value>, k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if let Some(q) = get("quill").and_then(Value::as_object) {
        s.quill = Some(Quill { id: f(q, "id") as i64, anim: st(q, "anim"), words: st(q, "words"), sign: q.get("sign") == Some(&json!(true)), until: f(q, "until") });
    }
    if let Some(b) = get("banner").and_then(Value::as_object) {
        s.banner = Some(Banner { text: st(b, "text"), started_at: f(b, "startedAt"), ends_at: f(b, "endsAt") });
    }
    if let Some(c) = get("countdown").and_then(Value::as_object) {
        s.countdown = Some(Countdown { text: st(c, "text"), ends_at: f(c, "endsAt"), over: c.get("over") == Some(&json!(true)), until: f(c, "until") });
    }
    if let Some(list) = get("chips").and_then(Value::as_array) {
        s.chips = list.iter().filter_map(Value::as_object).map(|c| Chip { label: st(c, "label"), ends_at: f(c, "endsAt") }).collect();
    }
    if let Some(p) = get("prompt").and_then(Value::as_object) {
        s.prompt = Some(Prompt { id: f(p, "id") as i64, text: st(p, "text") });
    }
    if let Some(t) = get("timer").and_then(Value::as_object) {
        s.timer = Some(Timer {
            kind: st(t, "kind"),
            label: st(t, "label"),
            text: st(t, "text"),
            running: t.get("running") == Some(&json!(true)),
            splits: t.get("splits").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_object).map(|x| TimerSplit { name: st(x, "name"), time: st(x, "time"), delta: x.get("delta").and_then(Value::as_str).map(String::from), gold: x.get("gold") == Some(&json!(true)) }).collect()).unwrap_or_default(),
        });
    }
    if let Some(v) = get("vote").and_then(Value::as_object) {
        s.vote = Some(Vote {
            open: v.get("status").and_then(Value::as_str) == Some("open"),
            question: st(v, "question"),
            options: v.get("options").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_object).map(|o| VoteOption { label: st(o, "label"), votes: f(o, "votes") as i64 }).collect()).unwrap_or_default(),
            ends_at: v.get("endsAt").and_then(Value::as_f64),
            winner: v.get("winner").and_then(Value::as_f64).map_or(-1, |w| w as i64),
        });
    }
    s
}

// ---------------------------------------------------------------- the handler

pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub port: u16,
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub struct Asset {
    pub kind: &'static str,
    pub data: Vec<u8>,
}

pub trait Deps {
    fn token(&self) -> String;
    fn enabled(&self) -> bool;
    /// What the app last said, already cleaned, and when it said it.
    fn latest(&self) -> Option<(State, f64)>;
    fn asset(&self, name: &str) -> Option<Asset>;
    fn now(&self) -> f64;
}

/// Headers on every answer: nothing cached, nothing sniffed, nothing leaked in a Referer, nothing framed, nothing but its own files loaded.
pub fn overlay_headers() -> Vec<(String, String)> {
    [
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect()
}

fn reply(status: u16, kind: &str, body: Vec<u8>, extra: &[(&str, String)]) -> Response {
    let mut headers = overlay_headers();
    headers.push(("Content-Type".into(), kind.into()));
    for (k, v) in extra {
        headers.push((k.to_string(), v.clone()));
    }
    Response { status, headers, body }
}

fn plain(status: u16, text: &str, extra: &[(&str, String)]) -> Response {
    reply(status, "text/plain; charset=utf-8", text.as_bytes().to_vec(), extra)
}

/// True for a path this handler owns, so the server knows to hand it here and not to the door.
pub fn is_overlay_path(url: &str) -> bool {
    let p = url.split('?').next().unwrap_or("");
    p == OVERLAY_PREFIX || p.starts_with(&format!("{OVERLAY_PREFIX}/"))
}

/// Is this request one that came from some other web page?
pub fn from_another_page(headers: &BTreeMap<String, String>, port: u16) -> bool {
    if let Some(origin) = headers.get("origin") {
        if *origin != format!("http://127.0.0.1:{port}") && *origin != format!("http://localhost:{port}") {
            return true;
        }
    }
    let site = headers.get("sec-fetch-site").map(String::as_str).unwrap_or("");
    !site.is_empty() && site != "none" && site != "same-origin"
}

/// The answer to a request on the overlay's path. Never says why a token was wrong.
pub fn handle_request(req: &Request, deps: &dyn Deps) -> Response {
    const NOT_FOUND: &str = "Nothing here.";
    if req.method != "GET" && req.method != "HEAD" {
        return plain(405, "The overlay can only be read.", &[("Allow", "GET, HEAD".into())]);
    }
    if !host_ok(req.headers.get("host").map(String::as_str).unwrap_or(""), req.port) {
        return plain(403, "Use the address 127.0.0.1 with the port Frameling shows.", &[]);
    }
    if from_another_page(&req.headers, req.port) {
        return plain(403, "Web pages cannot use the overlay.", &[]);
    }
    let Ok(base) = url::Url::parse("http://127.0.0.1") else { return plain(500, "Something went wrong inside Frameling.", &[]) };
    let Ok(u) = base.join(&req.url) else { return plain(400, "That address could not be read.", &[]) };
    let path = u.path().to_string();
    let parts: Vec<&str> = path.split('/').collect();
    let token = parts.get(2).copied().unwrap_or("");
    if !deps.enabled() || token.is_empty() || !same_key(token, &deps.token()) {
        return plain(404, NOT_FOUND, &[]);
    }
    let name = parts.get(3..).map(|p| p.join("/")).unwrap_or_default();
    if parts.len() > 4 {
        return plain(404, NOT_FOUND, &[]);
    }
    if name == "state" {
        let now = deps.now();
        let fresh = match deps.latest() {
            Some((s, at)) if now - at <= OVERLAY_STALE_MS => live_overlay(&s, now),
            _ => State::default(),
        };
        return reply(200, "application/json; charset=utf-8", json!({"ok": true, "now": n(now), "state": fresh.to_json()}).to_string().into_bytes(), &[]);
    }
    if name.is_empty() && parts.len() == 3 {
        return reply(308, "text/plain; charset=utf-8", b"Redirecting.".to_vec(), &[("Location", format!("{OVERLAY_PREFIX}/{token}/"))]);
    }
    match deps.asset(&name) {
        None => plain(404, NOT_FOUND, &[]),
        Some(a) => reply(200, a.kind, a.data, &[]),
    }
}
