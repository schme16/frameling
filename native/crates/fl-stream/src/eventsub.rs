//! Listening to Twitch over EventSub on a WebSocket (`src/main/twitchEventSub.ts`), with no socket and no clock in it. Frameling opens
//! the connection, so Twitch needs no address of ours and there is no server to keep running. This is only the state of the
//! connection: welcome, keep-alives, notices, Twitch asking us to move to another address, the line dropping, and trying again.
//! Whoever drives it does what it says (`Out`) and tells it what happened.
//!
//! Privacy: a notice is read through `normalise_notice`, which keeps no name unless asked for names. Only the ids of the last
//! notices are held (to throw away repeats), for as long as Frameling is listening.

use crate::twitch::{Event, Kind, Listening, normalise_notice};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};

pub const EVENTSUB_URL: &str = "wss://eventsub.wss.twitch.tv/ws";
/// Extra time beyond Twitch's keep-alive interval before a quiet line counts as dropped.
pub const QUIET_MARGIN_MS: u64 = 5000;
/// A notice older than this is a replay, not news.
pub const STALE_MS: f64 = 10.0 * 60_000.0;
const SEEN_MAX: usize = 200;

/// How long to wait before try number `attempt` (0 first): 1 second, doubling, never more than 30.
pub fn backoff(attempt: u32) -> u64 {
    (1000u64.saturating_mul(1u64 << attempt.min(20))).min(30_000)
}

/// What the driver has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Open a line to `url`. Messages and the end of it are reported with this `line`.
    Open { line: u64, url: String, moved: bool },
    /// Close that line (it is not listened to any more).
    Close { line: u64 },
    /// Make the Twitch subscriptions for a new session, then call `subscribed`.
    Subscribe { line: u64, session: String, kinds: Vec<Kind> },
    Event(Event),
    State { listening: Listening, refused: Vec<Kind> },
    /// Twitch says the sign-in no longer holds.
    AuthLost,
    /// (Re)start the quiet timer: if it runs out, call `lost(line)`. Replaces the one before.
    Watch { line: u64, ms: u64 },
    CancelWatch,
    /// (Re)start the retry timer: when it runs out, call `retry`. Replaces the one before.
    Retry { ms: u64 },
    CancelRetry,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubscribeOutcome {
    pub refused: Vec<Kind>,
    pub auth_lost: bool,
    pub offline: bool,
}

pub struct EventSub {
    url: String,
    kinds: Vec<Kind>,
    names: bool,
    running: bool,
    attempt: u32,
    refused: Vec<Kind>,
    current: Option<u64>,
    moving: Option<u64>,
    moved: HashSet<u64>,
    line: u64,
    seen: HashSet<String>,
    order: VecDeque<String>,
    listening: Listening,
    keepalive: f64,
}

impl EventSub {
    pub fn new(url: Option<&str>) -> EventSub {
        EventSub { url: url.unwrap_or(EVENTSUB_URL).into(), kinds: vec![], names: false, running: false, attempt: 0, refused: vec![], current: None, moving: None, moved: HashSet::new(), line: 0, seen: HashSet::new(), order: VecDeque::new(), listening: Listening::Off, keepalive: 10.0 }
    }

    pub fn state(&self) -> Listening {
        self.listening
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Starts listening for these kinds. Does nothing for an empty list. Safe to call twice.
    pub fn start(&mut self, kinds: &[Kind], names: bool) -> Vec<Out> {
        self.kinds = kinds.to_vec();
        self.names = names;
        if self.running || kinds.is_empty() {
            return vec![];
        }
        self.running = true;
        self.attempt = 0;
        let mut out = vec![];
        self.open(Listening::Connecting, &mut out);
        out
    }

    /// Closes everything and forgets what was seen. Safe to call twice.
    pub fn stop(&mut self) -> Vec<Out> {
        let mut out = vec![];
        self.stop_into(&mut out);
        out
    }

    fn stop_into(&mut self, out: &mut Vec<Out>) {
        self.running = false;
        out.push(Out::CancelRetry);
        out.push(Out::CancelWatch);
        self.drop_gen(self.current, out);
        self.drop_gen(self.moving, out);
        self.current = None;
        self.moving = None;
        self.seen.clear();
        self.order.clear();
        self.refused.clear();
        self.set(Listening::Off, out);
    }

    fn set(&mut self, l: Listening, out: &mut Vec<Out>) {
        self.listening = l;
        out.push(Out::State { listening: l, refused: self.refused.clone() });
    }

    fn drop_gen(&mut self, g: Option<u64>, out: &mut Vec<Out>) {
        if let Some(g) = g {
            self.moved.remove(&g);
            out.push(Out::Close { line: g });
        }
    }

    fn open(&mut self, state: Listening, out: &mut Vec<Out>) {
        self.set(state, out);
        let g = self.attach(false, out);
        self.current = Some(g);
    }

    fn attach(&mut self, moved: bool, out: &mut Vec<Out>) -> u64 {
        self.line += 1;
        let g = self.line;
        if moved {
            self.moved.insert(g);
        }
        out.push(Out::Open { line: g, url: String::new(), moved });
        g
    }

    /// Where a line is to be opened: the real address, or the one Twitch asked us to go to. The driver reads the `url` of `Out::Open`
    /// (filled in by `with_urls`).
    fn arm_watch(&mut self, seconds: f64, out: &mut Vec<Out>) {
        out.push(Out::CancelWatch);
        out.push(Out::Watch { line: self.current.map_or(u64::MAX, |g| g), ms: (seconds * 1000.0 + QUIET_MARGIN_MS as f64) as u64 });
    }

    /// The line dropped (or went quiet). Try again, slowly at first.
    pub fn lost(&mut self, line: u64) -> Vec<Out> {
        let mut out = vec![];
        self.lost_into(line, &mut out);
        out
    }

    fn lost_into(&mut self, line: u64, out: &mut Vec<Out>) {
        if !self.running {
            return;
        }
        if self.moving == Some(line) {
            // The new address never worked.
            self.drop_gen(self.moving, out);
            self.moving = None;
            return;
        }
        if self.current != Some(line) {
            return;
        }
        self.drop_gen(self.current, out);
        self.drop_gen(self.moving, out);
        self.current = None;
        self.moving = None;
        out.push(Out::CancelWatch);
        self.set(Listening::Reconnecting, out);
        let wait = backoff(self.attempt);
        self.attempt += 1;
        out.push(Out::CancelRetry);
        out.push(Out::Retry { ms: wait });
    }

    /// The retry timer ran out.
    pub fn retry(&mut self) -> Vec<Out> {
        let mut out = vec![];
        if self.running {
            self.open(Listening::Reconnecting, &mut out);
        }
        out
    }

    /// The Twitch subscriptions for a session were made (or not).
    pub fn subscribed(&mut self, line: u64, o: SubscribeOutcome) -> Vec<Out> {
        let mut out = vec![];
        if !self.running || self.current != Some(line) {
            return out;
        }
        self.refused = o.refused;
        if o.auth_lost {
            out.push(Out::AuthLost);
            self.stop_into(&mut out);
            return out;
        }
        if o.offline {
            self.lost_into(line, &mut out);
            return out;
        }
        self.attempt = 0;
        self.set(Listening::Listening, &mut out);
        out
    }

    /// One text message arrived on line `line`. `now` is epoch milliseconds.
    pub fn message(&mut self, line: u64, text: &str, now: f64) -> Vec<Out> {
        let mut out = vec![];
        if !self.running {
            return out;
        }
        let Ok(m) = serde_json::from_str::<Value>(text) else { return out };
        let empty = Value::Null;
        let meta = m.get("metadata").unwrap_or(&empty);
        let payload = m.get("payload").unwrap_or(&empty);
        let kind = meta.get("message_type").and_then(Value::as_str).unwrap_or("");
        let is_live = self.current == Some(line);
        let moved = self.moved.contains(&line);
        if is_live {
            let k = self.keepalive;
            self.arm_watch(k, &mut out);
        }
        match kind {
            "session_welcome" => {
                let session = payload.get("session").unwrap_or(&empty);
                let id = session.get("id").and_then(Value::as_str).unwrap_or("");
                let keep = session.get("keepalive_timeout_seconds").and_then(Value::as_f64).unwrap_or(10.0);
                self.keepalive = keep;
                if id.is_empty() {
                    return out;
                }
                if moved {
                    // Twitch moved the live session: its subscriptions came with it. Swap and close the old line.
                    let old = self.current;
                    self.current = Some(line);
                    self.moving = None;
                    self.drop_gen(old, &mut out);
                    self.arm_watch(keep, &mut out);
                    return out;
                }
                self.arm_watch(keep, &mut out);
                out.push(Out::Subscribe { line, session: id.to_string(), kinds: self.kinds.clone() });
            }
            "session_keepalive" => {}
            "session_reconnect" => {
                let url = payload.get("session").and_then(|s| s.get("reconnect_url")).and_then(Value::as_str).unwrap_or("");
                if url.is_empty() || self.moving.is_some() || !url.starts_with("wss://") {
                    return out;
                }
                let g = self.attach(true, &mut out);
                self.moving = Some(g);
                // The url goes with the Open just pushed.
                if let Some(Out::Open { url: u, .. }) = out.last_mut() {
                    *u = url.to_string();
                }
            }
            "revocation" => {
                if payload.get("subscription").and_then(|s| s.get("status")).and_then(Value::as_str) == Some("authorization_revoked") {
                    out.push(Out::AuthLost);
                    self.stop_into(&mut out);
                }
            }
            "notification" => {
                let id = meta.get("message_id").and_then(Value::as_str).unwrap_or("");
                if !id.is_empty() {
                    if self.seen.contains(id) {
                        return out;
                    }
                    self.seen.insert(id.to_string());
                    self.order.push_back(id.to_string());
                    if self.order.len() > SEEN_MAX {
                        if let Some(old) = self.order.pop_front() {
                            self.seen.remove(&old);
                        }
                    }
                }
                if let Some(stamp) = meta.get("message_timestamp").and_then(Value::as_str).and_then(parse_timestamp) {
                    if now - stamp > STALE_MS {
                        return out;
                    }
                }
                let sub = meta.get("subscription_type").and_then(Value::as_str).unwrap_or("");
                if let Some(e) = normalise_notice(sub, payload.get("event").unwrap_or(&empty), self.names) {
                    if self.kinds.contains(&e.kind()) {
                        out.push(Out::Event(e));
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// The addresses to open: the real one, and the one Twitch asked us to move to. Fills in the url of the plain `Open`s.
    pub fn with_urls(&self, outs: Vec<Out>) -> Vec<Out> {
        outs.into_iter()
            .map(|o| match o {
                Out::Open { line, url, moved } if url.is_empty() => Out::Open { line, url: self.url.clone(), moved },
                o => o,
            })
            .collect()
    }
}

/// `Date.parse` for the stamps Twitch sends: `2023-07-15T21:36:50.123456789Z`. None for anything else.
pub fn parse_timestamp(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b't' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, sec) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let mut i = 19;
    let mut frac_ms = 0.0;
    if b.get(i) == Some(&b'.') {
        let start = i + 1;
        i = start;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let digits = &s[start..i];
        if digits.is_empty() {
            return None;
        }
        let three: String = digits.chars().chain("000".chars()).take(3).collect();
        frac_ms = three.parse::<f64>().ok()?;
    }
    let offset_min: i64 = match b.get(i) {
        Some(b'Z') | Some(b'z') if i + 1 == b.len() => 0,
        Some(b'+') | Some(b'-') if i + 6 == b.len() && b[i + 3] == b':' => {
            let sign = if b[i] == b'-' { -1 } else { 1 };
            sign * (s.get(i + 1..i + 3)?.parse::<i64>().ok()? * 60 + s.get(i + 4..i + 6)?.parse::<i64>().ok()?)
        }
        _ => return None,
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 24 || mi > 59 || sec > 59 {
        return None;
    }
    // Days from 1970-01-01 (Howard Hinnant's civil algorithm).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(((days * 86400 + h * 3600 + mi * 60 + sec - offset_min * 60) as f64) * 1000.0 + frac_ms)
}
