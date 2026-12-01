//! Going live with OBS as plain decisions, with no socket, no clock and no screen (`src/streamsafe/obsLogic.ts`, the pill in
//! `src/ui/liveState.ts`, the status line in `ObsPanel.tsx`, and the messages obs-websocket-js sends to OBS 28's WebSocket server).
//! The connection itself, on a worker thread, is `fl-app`'s `app/stream/obs.rs`; it drives what is here.
//!
//! Frameling watches only OBS's streaming and recording switches. It reads nothing else from OBS and sends nothing but the
//! password (as OBS's own challenge-and-hash, never the password itself). It only ever talks to OBS on your own computer or your
//! own network.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Where OBS listens unless it was told otherwise (OBS > Tools > WebSocket Server Settings).
pub const DEFAULT_ADDRESS: &str = "localhost:4455";

/// The Outputs group of OBS's events (streaming, recording, replay buffer...), the only ones asked for.
pub const OUTPUT_EVENTS: u64 = 1 << 6;

/// The WebSocket subprotocol obs-websocket speaks when it carries JSON.
pub const SUBPROTOCOL: &str = "obswebsocket.json";

// ------------------------------------------------------------------------------------------------ the address

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub host: String,
    pub port: u32,
    pub url: String,
}

/// JavaScript's idea of white space (`\s` and `trim`), which is not Rust's: it has U+FEFF and lacks U+0085.
fn is_js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn is_private_v4(h: &str) -> bool {
    let parts: Vec<&str> = h.split('.').collect();
    if parts.len() != 4 || parts.iter().any(|p| p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let n: Vec<u32> = parts.iter().map(|p| p.parse().unwrap_or(999)).collect();
    if n.iter().any(|&x| x > 255) {
        return false;
    }
    let (a, b) = (n[0], n[1]);
    a == 127 || a == 10 || (a == 192 && b == 168) || (a == 172 && (16..=31).contains(&b)) || (a == 169 && b == 254)
}

/// Frameling only talks to OBS on your own computer or your own network, never to the internet.
pub fn is_own_network(host: &str) -> bool {
    let lower = host.to_lowercase();
    let h = lower.strip_prefix('[').unwrap_or(&lower);
    let h = h.strip_suffix(']').unwrap_or(h);
    if h == "localhost" || h == "::1" || is_private_v4(h) {
        return true;
    }
    if h.ends_with(".local") && h.chars().count() > 6 {
        return true;
    }
    if h.starts_with("fe80:") {
        return true;
    }
    // fc00::/7: fc or fd, then two more hex digits, then a colon.
    let b = h.as_bytes();
    b.len() >= 5 && b[0] == b'f' && (b[1] == b'c' || b[1] == b'd') && b[2].is_ascii_hexdigit() && b[3].is_ascii_hexdigit() && b[4] == b':'
}

fn strip_scheme(raw: &str) -> &str {
    let lower = raw.to_ascii_lowercase();
    for p in ["wss://", "ws://"] {
        if lower.starts_with(p) {
            return &raw[p.len()..];
        }
    }
    raw
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

const TYPE_IT: &str = "Type the address OBS shows, such as localhost:4455.";

/// `[host]` or `[host]:port`, the one shape that has colons inside the host.
fn bracketed(raw: &str) -> Option<(String, Option<&str>)> {
    let rest = raw.strip_prefix('[')?;
    let close = rest.find(']')?;
    if close == 0 {
        return None;
    }
    let host = &rest[..close];
    let after = &rest[close + 1..];
    if after.is_empty() {
        return Some((host.to_string(), None));
    }
    let port = after.strip_prefix(':')?;
    all_digits(port).then(|| (host.to_string(), Some(port)))
}

/// Reads what was typed in the address box: "localhost:4455", "192.168.1.20", "ws://pc.local:4456". The port is optional (4455
/// is OBS's own). Anything that is not your own computer or network is turned away with a plain reason.
pub fn parse_address(text: &str) -> Result<Address, String> {
    let trimmed = text.trim_matches(is_js_space);
    let mut raw = strip_scheme(trimmed);
    raw = raw.trim_end_matches('/');
    if raw.is_empty() {
        return Err(TYPE_IT.into());
    }
    if raw.chars().any(|c| is_js_space(c) || matches!(c, '/' | '?' | '#' | '@')) {
        return Err("That does not look like an address. Try localhost:4455.".into());
    }
    let colons = raw.matches(':').count();
    let mut port: Option<u64> = Some(4455);
    let host: String;
    if let Some((h, p)) = bracketed(raw) {
        host = h;
        if let Some(p) = p {
            port = p.parse::<u64>().ok();
        }
    } else if colons == 1 {
        let (h, p) = raw.split_once(':').unwrap_or((raw, ""));
        host = h.to_string();
        if !all_digits(p) {
            return Err("The part after the colon should be a number, such as 4455.".into());
        }
        port = p.parse::<u64>().ok();
    } else {
        host = raw.to_string();
    }
    if host.is_empty() {
        return Err(TYPE_IT.into());
    }
    let port = match port {
        Some(p) if (1..=65535).contains(&p) => p as u32,
        _ => return Err("The port should be a number from 1 to 65535. OBS usually uses 4455.".into()),
    };
    if !is_own_network(&host) {
        return Err("Frameling only talks to OBS on your own computer or your own network, not over the internet.".into());
    }
    let shown = if host.contains(':') { format!("[{host}]") } else { host.clone() };
    Ok(Address { url: format!("ws://{shown}:{port}"), host, port })
}

// ------------------------------------------------------------------------------------------------ what OBS says

/// What an OBS output state says about whether you are on air (or recording). Starting counts as on, so Stream-safe is up before
/// the first picture goes out; Stopping returns None, because it is still on until it says Stopped.
pub fn output_active(state: &str) -> Option<bool> {
    match state {
        "OBS_WEBSOCKET_OUTPUT_STARTING" | "OBS_WEBSOCKET_OUTPUT_STARTED" | "OBS_WEBSOCKET_OUTPUT_RECONNECTING" | "OBS_WEBSOCKET_OUTPUT_RECONNECTED" | "OBS_WEBSOCKET_OUTPUT_PAUSED" | "OBS_WEBSOCKET_OUTPUT_RESUMED" => Some(true),
        "OBS_WEBSOCKET_OUTPUT_STOPPED" => Some(false),
        _ => None,
    }
}

/// Why a try at reaching OBS did not work. Only `Password` needs the person; the rest is OBS not being there yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    Password,
    Refused,
    Address,
}

impl Failure {
    pub fn word(self) -> &'static str {
        match self {
            Failure::Unreachable => "unreachable",
            Failure::Password => "password",
            Failure::Refused => "refused",
            Failure::Address => "address",
        }
    }
    pub fn from_word(w: &str) -> Option<Failure> {
        Some(match w {
            "unreachable" => Failure::Unreachable,
            "password" => Failure::Password,
            "refused" => Failure::Refused,
            "address" => Failure::Address,
            _ => return None,
        })
    }
}

/// Sorts what went wrong (a close code from OBS, or a message from the network) into one of the reasons above.
pub fn classify_failure(code: Option<f64>, message: &str) -> Failure {
    // obs-websocket closes with 4009 when the password is wrong or missing.
    if code == Some(4009.0) || message.to_lowercase().contains("authentication failed") {
        return Failure::Password;
    }
    // 4010 an unsupported protocol version, 4011 the session was invalidated, 4012 and up are about requests.
    if code.is_some_and(|c| c >= 4000.0) {
        return Failure::Refused;
    }
    Failure::Unreachable
}

// ------------------------------------------------------------------------------------------------ the rulebook

/// `Password` and `Address` wait for the person (nothing will fix them by itself); `Waiting` is OBS simply not being there yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Off,
    Connecting,
    Connected,
    Waiting,
    Password,
    Address,
}

impl Link {
    pub fn word(self) -> &'static str {
        match self {
            Link::Off => "off",
            Link::Connecting => "connecting",
            Link::Connected => "connected",
            Link::Waiting => "waiting",
            Link::Password => "password",
            Link::Address => "address",
        }
    }
    pub fn from_word(w: &str) -> Option<Link> {
        Some(match w {
            "off" => Link::Off,
            "connecting" => Link::Connecting,
            "connected" => Link::Connected,
            "waiting" => Link::Waiting,
            "password" => Link::Password,
            "address" => Link::Address,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub link: Link,
    pub streaming: bool,
    pub recording: bool,
    /// Stream-safe is on right now (the controller keeps this up to date).
    pub safe: bool,
    /// Frameling switched Stream-safe on for this broadcast, so it is the one to offer to switch it off.
    pub owns: bool,
    /// Tries in a row that found no OBS, for the waiting between them.
    pub tries: u32,
}

pub const START: State = State { link: Link::Off, streaming: false, recording: false, safe: false, owns: false, tries: 0 };

impl State {
    pub fn to_json(self) -> Value {
        json!({"link": self.link.word(), "streaming": self.streaming, "recording": self.recording, "safe": self.safe, "owns": self.owns, "tries": self.tries})
    }
    pub fn from_json(v: &Value) -> Option<State> {
        Some(State { link: Link::from_word(v["link"].as_str()?)?, streaming: v["streaming"].as_bool()?, recording: v["recording"].as_bool()?, safe: v["safe"].as_bool()?, owns: v["owns"].as_bool()?, tries: v["tries"].as_u64()? as u32 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutKind {
    Stream,
    Record,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Enable,
    Disable,
    /// The wait is over, or the person pressed "Look for OBS now".
    Retry,
    Connected { streaming: bool, recording: bool },
    Failed(Failure),
    /// OBS went away: closed, or the connection dropped.
    Closed,
    Output { kind: OutKind, active: bool },
    /// Stream-safe was switched, by anyone.
    Safe(bool),
}

impl Event {
    pub fn from_json(v: &Value) -> Option<Event> {
        Some(match v["t"].as_str()? {
            "enable" => Event::Enable,
            "disable" => Event::Disable,
            "retry" => Event::Retry,
            "connected" => Event::Connected { streaming: v["streaming"].as_bool()?, recording: v["recording"].as_bool()? },
            "failed" => Event::Failed(Failure::from_word(v["why"].as_str()?)?),
            "closed" => Event::Closed,
            "output" => Event::Output { kind: if v["kind"].as_str()? == "stream" { OutKind::Stream } else { OutKind::Record }, active: v["active"].as_bool()? },
            "safe" => Event::Safe(v["on"].as_bool()?),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Connect,
    Disconnect,
    RetryIn(u64),
    CancelRetry,
    SafeOn,
    OfferOff,
}

impl Action {
    pub fn to_json(&self) -> Value {
        match self {
            Action::Connect => json!({"do": "connect"}),
            Action::Disconnect => json!({"do": "disconnect"}),
            Action::RetryIn(ms) => json!({"do": "retryIn", "ms": ms}),
            Action::CancelRetry => json!({"do": "cancelRetry"}),
            Action::SafeOn => json!({"do": "safeOn"}),
            Action::OfferOff => json!({"do": "offerOff"}),
        }
    }
}

/// How long to wait before looking for OBS again: quick at first (it may be starting), then easy, never more than 30 seconds.
pub fn retry_delay(tries: u32) -> u64 {
    [3000, 5000, 8000, 13000, 20000].get(tries.max(1) as usize - 1).copied().unwrap_or(30000)
}

/// True while anything is going out from OBS: on air, or recording.
pub fn is_live(s: &State) -> bool {
    s.streaming || s.recording
}

pub struct Step {
    pub state: State,
    pub actions: Vec<Action>,
}

fn step(state: State, actions: Vec<Action>) -> Step {
    Step { state, actions }
}

/// What changes when the live flag flips: turn Stream-safe on when going live, offer to turn it off when it ends.
fn live_change(before: &State, after: State) -> Step {
    let was = is_live(before);
    let now = is_live(&after);
    if !was && now {
        if after.safe {
            return step(State { owns: false, ..after }, vec![]);
        }
        return step(State { safe: true, owns: true, ..after }, vec![Action::SafeOn]);
    }
    if was && !now {
        let offer = after.owns && after.safe;
        return step(State { owns: false, ..after }, if offer { vec![Action::OfferOff] } else { vec![] });
    }
    step(after, vec![])
}

/// The whole going-live rulebook as one function: the state and an event go in, the new state and what to do come out. It never
/// does anything itself, so OBS missing, wrong, or vanishing mid-stream is just more events.
pub fn obs_step(state: &State, ev: &Event) -> Step {
    let state = *state;
    match ev {
        Event::Enable => {
            if state.link != Link::Off {
                return step(state, vec![]);
            }
            step(State { link: Link::Connecting, tries: 0, ..state }, vec![Action::Connect])
        }
        Event::Disable => {
            if state.link == Link::Off {
                return step(state, vec![]);
            }
            step(State { link: Link::Off, streaming: false, recording: false, owns: false, tries: 0, ..state }, vec![Action::CancelRetry, Action::Disconnect])
        }
        Event::Retry => {
            if !matches!(state.link, Link::Waiting | Link::Password | Link::Address) {
                return step(state, vec![]);
            }
            step(State { link: Link::Connecting, ..state }, vec![Action::CancelRetry, Action::Connect])
        }
        Event::Connected { streaming, recording } => {
            if state.link != Link::Connecting {
                return step(state, vec![]);
            }
            let next = State { link: Link::Connected, tries: 0, streaming: *streaming, recording: *recording, ..state };
            live_change(&State { streaming: false, recording: false, ..state }, next)
        }
        Event::Failed(why) => {
            if state.link != Link::Connecting {
                return step(state, vec![]);
            }
            match why {
                Failure::Password => return step(State { link: Link::Password, ..state }, vec![]),
                Failure::Address => return step(State { link: Link::Address, ..state }, vec![]),
                _ => {}
            }
            let tries = state.tries + 1;
            let ms = if *why == Failure::Refused { 30000 } else { retry_delay(tries) };
            step(State { link: Link::Waiting, tries, ..state }, vec![Action::RetryIn(ms)])
        }
        Event::Closed => {
            if state.link != Link::Connected {
                return step(state, vec![]);
            }
            let mut gone = live_change(&state, State { link: Link::Waiting, streaming: false, recording: false, tries: 1, ..state });
            gone.actions.push(Action::RetryIn(retry_delay(1)));
            gone
        }
        Event::Output { kind, active } => {
            if state.link != Link::Connected {
                return step(state, vec![]);
            }
            let after = match kind {
                OutKind::Stream => State { streaming: *active, ..state },
                OutKind::Record => State { recording: *active, ..state },
            };
            live_change(&state, after)
        }
        Event::Safe(on) => {
            if state.safe == *on {
                return step(state, vec![]);
            }
            // Switched off by hand: whatever was offered is moot. Switched on by hand mid-broadcast is theirs, not ours.
            step(State { safe: *on, owns: if *on { state.owns } else { false }, ..state }, vec![])
        }
    }
}

// ------------------------------------------------------------------------------------------------ the words

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Live,
    Ready,
    Waiting,
    Attention,
}

impl Tone {
    pub fn word(self) -> &'static str {
        match self {
            Tone::Live => "live",
            Tone::Ready => "ready",
            Tone::Waiting => "waiting",
            Tone::Attention => "attention",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub tone: Tone,
    pub label: &'static str,
    pub detail: &'static str,
}

/// What the little indicator says, or None when the link is switched off (nothing to show).
pub fn look(s: &State) -> Option<Look> {
    let l = |tone, label, detail| Some(Look { tone, label, detail });
    match s.link {
        Link::Off => None,
        Link::Connecting => l(Tone::Waiting, "OBS: looking", "Looking for OBS."),
        Link::Waiting => l(Tone::Waiting, "OBS: not found", "OBS is not running, or its WebSocket server is off. Frameling keeps looking quietly."),
        Link::Password => l(Tone::Attention, "OBS: password", "OBS wants a password Frameling does not have, or has the wrong one. Press to fix it."),
        Link::Address => l(Tone::Attention, "OBS: address", "Frameling cannot use the address typed for OBS. Press to fix it."),
        Link::Connected => {
            if is_live(s) {
                if s.streaming { l(Tone::Live, "OBS: live", "You are live in OBS.") } else { l(Tone::Live, "OBS: recording", "OBS is recording.") }
            } else {
                l(Tone::Ready, "OBS: connected", "Connected to OBS. Stream-safe turns on by itself when you start streaming or recording.")
            }
        }
    }
}

/// One plain sentence about where the link is, for the settings.
pub fn status_line(s: &State) -> &'static str {
    match s.link {
        Link::Off => "Off. Frameling is not looking for OBS.",
        Link::Connecting => "Looking for OBS...",
        Link::Waiting => "OBS is not running, or its WebSocket server is off. That is fine: Frameling keeps looking quietly.",
        Link::Password => "OBS wants a password. Type it below.",
        Link::Address => "That address does not work. Try localhost:4455.",
        Link::Connected => {
            if !is_live(s) {
                "Connected to OBS."
            } else if s.streaming {
                "Connected. OBS is streaming, so Stream-safe is on."
            } else {
                "Connected. OBS is recording, so Stream-safe is on."
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ the pill

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Live,
    Rec,
    Ready,
    Looking,
    Quiet,
    Fix,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Live => "live",
            Kind::Rec => "rec",
            Kind::Ready => "ready",
            Kind::Looking => "looking",
            Kind::Quiet => "quiet",
            Kind::Fix => "fix",
        }
    }
}

/// Green is connected and ready, red is recording or streaming, nothing else is either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    Green,
    Red,
    Plain,
    Fix,
}

impl Colour {
    pub fn word(self) -> &'static str {
        match self {
            Colour::Green => "green",
            Colour::Red => "red",
            Colour::Plain => "plain",
            Colour::Fix => "fix",
        }
    }
}

/// What OBS is, in one word of mood.
pub fn kind_of(s: &State) -> Option<Kind> {
    Some(match s.link {
        Link::Off => return None,
        Link::Connecting => Kind::Looking,
        Link::Waiting => Kind::Quiet,
        Link::Password | Link::Address => Kind::Fix,
        Link::Connected => {
            if s.streaming {
                Kind::Live
            } else if s.recording {
                Kind::Rec
            } else {
                Kind::Ready
            }
        }
    })
}

pub fn colour_of(k: Kind) -> Colour {
    match k {
        Kind::Ready => Colour::Green,
        Kind::Live | Kind::Rec => Colour::Red,
        Kind::Fix => Colour::Fix,
        _ => Colour::Plain,
    }
}

fn word_beside(k: Kind, link: Link) -> &'static str {
    match k {
        Kind::Live => "Live",
        Kind::Rec => "Rec",
        Kind::Ready => "OBS ready",
        Kind::Looking => "OBS...",
        Kind::Quiet => "No OBS",
        Kind::Fix => if link == Link::Address { "OBS: address" } else { "OBS: password" },
    }
}

fn word_alone(k: Kind, link: Link) -> &'static str {
    match k {
        Kind::Live => "Live",
        Kind::Rec => "Recording",
        Kind::Ready => "OBS: connected",
        Kind::Looking => "OBS: looking",
        Kind::Quiet => "OBS: not found",
        Kind::Fix => if link == Link::Address { "OBS: address" } else { "OBS: password" },
    }
}

fn obs_said(k: Kind, s: &State) -> &'static str {
    match k {
        Kind::Live => if s.recording && s.streaming { "You are live in OBS, and recording" } else { "You are live in OBS" },
        Kind::Rec => "OBS is recording",
        Kind::Ready => "Connected to OBS",
        Kind::Looking => "Looking for OBS",
        Kind::Quiet => "OBS is not running, or its WebSocket server is off. Frameling keeps looking quietly",
        Kind::Fix => if s.link == Link::Address { "Frameling cannot use the address typed for OBS" } else { "OBS wants a password Frameling does not have, or has the wrong one" },
    }
}

fn short_said(k: Kind) -> &'static str {
    match k {
        Kind::Live => "Live in OBS",
        Kind::Rec => "OBS is recording",
        Kind::Ready => "OBS connected",
        Kind::Looking => "Looking for OBS",
        Kind::Quiet => "OBS not found",
        Kind::Fix => "OBS needs you",
    }
}

/// The words on the audience part of the pill. Exactly these, so nobody takes it for a broadcast light.
pub const AUDIENCE_WORD: &str = "Audience participation: on";

#[derive(Clone, Debug, PartialEq)]
pub struct ObsPart {
    pub kind: Kind,
    pub colour: Colour,
    pub word: &'static str,
    pub fix: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    /// The look of the whole pill's edge: yellow for audience on, otherwise whatever OBS is.
    pub tone: Option<Kind>,
    pub audience: bool,
    pub obs: Option<ObsPart>,
    /// The sentence for the tooltip and for screen readers.
    pub label: String,
    /// The line under it in the tooltip.
    pub detail: String,
}

/// What the pill shows, or None when there is nothing to say (audience features off and Going live with OBS off).
pub fn pill(audience: bool, waiting: u64, s: &State) -> Option<Pill> {
    let kind = kind_of(s);
    if !audience && kind.is_none() {
        return None;
    }
    let obs = kind.map(|k| ObsPart { kind: k, colour: colour_of(k), word: if audience { word_beside(k, s.link) } else { word_alone(k, s.link) }, fix: k == Kind::Fix });
    let said = kind.map(|k| obs_said(k, s)).unwrap_or("");
    let (label, detail) = match (audience, kind) {
        (true, Some(k)) => (
            format!("{AUDIENCE_WORD}{}. {}", if waiting > 0 { format!(", {waiting} waiting") } else { String::new() }, short_said(k)),
            format!("{said}. Press for the queue and OBS. Turning audience participation off does not stop your stream."),
        ),
        (true, None) => (format!("{AUDIENCE_WORD}{}", if waiting > 0 { format!(", {waiting} waiting") } else { String::new() }), "Press the arrow to see what is waiting.".to_string()),
        (false, _) => (obs.as_ref().map(|o| o.word.to_string()).unwrap_or_default(), format!("{said}. Press for more.")),
    };
    Some(Pill { tone: if audience { None } else { kind }, audience, obs, label, detail })
}

// ------------------------------------------------------------------------------------------------ the messages

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// OBS's challenge answer: base64(sha256(base64(sha256(password + salt)) + challenge)). The password never goes over the wire.
pub fn auth_string(salt: &str, challenge: &str, password: &str) -> String {
    let secret = base64(&Sha256::digest(format!("{password}{salt}").as_bytes()));
    base64(&Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

/// The Identify message: our protocol version (the one OBS said in its Hello), the events we want, and the answer to the
/// challenge when OBS asked for one and there is a password to answer with.
pub fn identify(rpc_version: &Value, auth: Option<(&str, &str)>, password: &str) -> Value {
    let mut d = serde_json::Map::new();
    d.insert("rpcVersion".into(), rpc_version.clone());
    d.insert("eventSubscriptions".into(), json!(OUTPUT_EVENTS));
    if let Some((salt, challenge)) = auth {
        if !password.is_empty() {
            d.insert("authentication".into(), json!(auth_string(salt, challenge, password)));
        }
    }
    json!({"op": 1, "d": d})
}

/// A request for one thing OBS can tell us.
pub fn request(id: &str, kind: &str) -> Value {
    json!({"op": 6, "d": {"requestId": id, "requestType": kind}})
}

pub const GET_STREAM: &str = "GetStreamStatus";
pub const GET_RECORD: &str = "GetRecordStatus";

/// One message from OBS, read down to what Frameling uses.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Hello { rpc_version: Value, auth: Option<(String, String)> },
    Identified,
    /// A stream or record switch changed. `active` is None for "Stopping" and anything unknown: nothing changes yet.
    Output { kind: OutKind, active: Option<bool> },
    Response { id: String, ok: bool, active: bool },
    Other,
}

/// Reads a message. Anything that is not understood is `Other`, never an error.
pub fn parse(text: &str) -> Incoming {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Incoming::Other };
    let d = &v["d"];
    match v["op"].as_u64() {
        Some(0) => {
            let auth = d["authentication"].as_object().and_then(|a| Some((a.get("salt")?.as_str()?.to_string(), a.get("challenge")?.as_str()?.to_string())));
            Incoming::Hello { rpc_version: d["rpcVersion"].clone(), auth }
        }
        Some(2) => Incoming::Identified,
        Some(5) => {
            let kind = match d["eventType"].as_str() {
                Some("StreamStateChanged") => OutKind::Stream,
                Some("RecordStateChanged") => OutKind::Record,
                _ => return Incoming::Other,
            };
            let data = &d["eventData"];
            let active = match data["outputState"].as_str() {
                Some(s) if !s.is_empty() => output_active(s),
                _ => data["outputActive"].as_bool(),
            };
            Incoming::Output { kind, active }
        }
        Some(7) => Incoming::Response { id: d["requestId"].as_str().unwrap_or_default().to_string(), ok: d["requestStatus"]["result"].as_bool().unwrap_or(false), active: d["responseData"]["outputActive"].as_bool().unwrap_or(false) },
        _ => Incoming::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_auth_answer_is_the_documented_one() {
        // From obs-websocket's protocol page: password "supersecretpassword".
        let a = auth_string("lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=", "supersecretpassword");
        assert_eq!(a, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }

    #[test]
    fn addresses_are_read_and_the_outside_world_is_turned_away() {
        assert_eq!(parse_address("localhost").unwrap().url, "ws://localhost:4455");
        assert_eq!(parse_address(" ws://192.168.1.20:4456/ ").unwrap().url, "ws://192.168.1.20:4456");
        assert_eq!(parse_address("[::1]:4460").unwrap().url, "ws://[::1]:4460");
        assert!(parse_address("example.com").is_err());
        assert!(parse_address("localhost:0").is_err());
        assert!(parse_address("localhost:x").is_err());
    }
}
