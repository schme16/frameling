//! Telling the makers what happened (today's `src/beta/`: `report.ts`, `outcome.ts`, `send.ts`, `crashAsk.ts`).
//!
//! The rules the whole thing is built around, held by the tests:
//! 1. Nothing is ever sent on its own. No background telemetry, no ping on start-up, no counting of what you do. A report leaves this
//!    computer when you press Send, after the window has shown you every word of it, and not before.
//! 2. Nothing personal goes in it. No file paths, no file names, no drawing, no words you typed (apart from the note you wrote and the
//!    contact you chose to give). What the shape of the document is, yes; what is in it, never.
//! 3. The key to send with is a write-only ingest key: it can add a report and nothing else. It comes from the build environment
//!    (`FRAMELING_INGEST_KEY`, with `FRAMELING_INGEST_URL` for the board) and is never in the repository. A build made without one has
//!    no Send button, and says so plainly, so a tester doesn't think their own internet is failing.

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::crash::{CrashNotes, RunFacts};

/// The build's ingest settings, or `None` in a build made without a key (which is every ordinary build).
#[derive(Clone, Copy, Debug)]
pub struct Ingest {
    pub url: &'static str,
    pub key: &'static str,
}

const DEFAULT_URL: &str = "https://project-boards.shanegadsby.com";

pub fn ingest() -> Option<Ingest> {
    let key = option_env!("FRAMELING_INGEST_KEY").map(str::trim).filter(|k| !k.is_empty())?;
    let url = option_env!("FRAMELING_INGEST_URL").map(str::trim).filter(|u| !u.is_empty()).unwrap_or(DEFAULT_URL);
    Some(Ingest { url, key })
}

/// Whether this build was made with a key (what the "Let me send reports" switch starts as: on in a beta build, off in an ordinary one).
pub const KEY_AT_BUILD: bool = match option_env!("FRAMELING_INGEST_KEY") {
    Some(k) => !k.is_empty(),
    None => false,
};

/// Whether this build can send at all.
pub fn can_send() -> bool {
    ingest().is_some()
}

/// The board's host, quoted in the words about finding it.
pub const BOARD_HOST: &str = "project-boards.shanegadsby.com";

/// The testers' page: everything a beta tester needs, on one page that needs no login.
pub const BETA_PAGE: &str = "https://project-boards.shanegadsby.com/s/qUR_fOzbJGN9T1_ItQ3HEJ6u";

// ---------------------------------------------------------------------------------------------
// The report

/// The board's ingest shape (the Reports tab). Every field is optional at the far end; we fill what we can.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct IngestReport {
    pub title: String,
    pub kind: &'static str,
    pub app: String,
    pub version: String,
    pub platform: String,
    /// Only when the person typed one. Never taken from an account or a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    pub summary: String,
    pub text: String,
    pub data: Value,
}

pub const MAX_NOTE: usize = 4000;
/// The board turns away anything bigger. We stay well under it and say so rather than being cut off.
pub const MAX_BYTES: usize = 256_000;

/// Anything that looks like a path, an address or a home folder, taken out of free text before it goes.
pub fn scrub(text: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;
    static RES: OnceLock<[Regex; 4]> = OnceLock::new();
    let res = RES.get_or_init(|| {
        [
            Regex::new(r#"[A-Za-z]:\\[^\s"']+"#).unwrap(),
            Regex::new(r"(?:/[\w.-]+){2,}/?").unwrap(),
            Regex::new(r"\bfile://\S+").unwrap(),
            Regex::new(r"[\w.+-]+@[\w-]+\.[\w.]+").unwrap(),
        ]
    });
    let t = res[0].replace_all(text, "<a path>");
    let t = res[1].replace_all(&t, "<a path>");
    let t = res[2].replace_all(&t, "<a path>");
    res[3].replace_all(&t, "<an address>").into_owned()
}

/// What this computer is, kept to what helps sort out a blank or slow canvas.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct MachineFacts {
    pub os: String,
    pub cpus: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// The graphics card and how Frameling draws on it, as wgpu names them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphics: Option<String>,
}

/// The shape of a document, with nothing of what is drawn in it.
pub fn doc_shape(doc: &Value) -> Value {
    let layers = doc.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut kinds = Map::new();
    for l in &layers {
        let k = l.get("kind").and_then(Value::as_str).unwrap_or("unknown").to_string();
        let n = kinds.get(&k).and_then(Value::as_u64).unwrap_or(0) + 1;
        kinds.insert(k, json!(n));
    }
    json!({
        "width": doc.get("width").cloned().unwrap_or(Value::Null),
        "height": doc.get("height").cloned().unwrap_or(Value::Null),
        "frames": doc.get("length").cloned().unwrap_or(Value::Null),
        "fps": doc.get("fps").cloned().unwrap_or(Value::Null),
        "layers": layers.len(),
        "kinds": kinds,
        "artboards": doc.get("artboards").and_then(Value::as_array).map_or(1, Vec::len),
        "clips": doc.get("clips").and_then(Value::as_array).map_or(0, Vec::len),
        "hasAudio": doc.get("audio").and_then(Value::as_array).is_some_and(|a| !a.is_empty()),
    })
}

/// The parts of a report you write by hand.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// What the person typed.
    pub note: String,
    /// How to get back to them, only if they chose to give it. Kept exactly as typed: the preview shows it as it will be sent.
    pub contact: String,
    /// Where in the app it happened, as a plain word ("Export", "Drawing").
    pub place: String,
    pub env: Map<String, Value>,
    pub shape: Option<Value>,
    /// Only when the person left "Include details of this computer" on.
    pub machine: Option<MachineFacts>,
    /// The last few things that went wrong, already made safe.
    pub problems: Vec<String>,
}

fn first_line(text: &str, max: usize) -> String {
    text.lines().next().unwrap_or("").chars().take(max).collect()
}

/// Builds the report. Pure: the same parts always give the same thing, which is what lets the window show it first.
pub fn build_report(p: &Parts) -> IngestReport {
    let note: String = scrub(&p.note).chars().take(MAX_NOTE).collect::<String>().trim().to_string();
    let first = first_line(&note, 120);
    let contact: String = p.contact.trim().chars().take(200).collect();
    let mut data = Map::new();
    data.insert("where".into(), json!(p.place));
    data.insert("env".into(), Value::Object(p.env.clone()));
    if let Some(s) = &p.shape {
        data.insert("doc".into(), s.clone());
    }
    if let Some(m) = &p.machine {
        data.insert("machine".into(), serde_json::to_value(m).unwrap_or(Value::Null));
    }
    if !p.problems.is_empty() {
        let tail = &p.problems[p.problems.len().saturating_sub(20)..];
        data.insert("problems".into(), json!(tail.iter().map(|x| scrub(x).chars().take(500).collect::<String>()).collect::<Vec<_>>()));
    }
    IngestReport {
        title: if first.is_empty() { "A note from a beta tester".into() } else { first.clone() },
        kind: "beta",
        app: "Frameling (native)".into(),
        version: p.env.get("appVersion").and_then(Value::as_str).unwrap_or("").into(),
        platform: p.env.get("platform").and_then(Value::as_str).unwrap_or("").into(),
        contact: (!contact.is_empty()).then_some(contact),
        summary: if first.is_empty() { "No note".into() } else { first },
        text: note,
        data: Value::Object(data),
    }
}

/// Exactly what will be sent, laid out to be read. The window shows this and nothing else goes.
pub fn report_text(r: &IngestReport) -> String {
    serde_json::to_string_pretty(r).unwrap_or_default()
}

/// Whether it will fit. Too big means the note or the problems list is enormous.
pub fn report_fits(r: &IngestReport) -> bool {
    report_text(r).len() <= MAX_BYTES
}

/// What this copy is: the version, the system, the screen's session. No paths, no names.
pub fn env_facts(extra: &[(&str, Value)]) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("appVersion".into(), json!(env!("CARGO_PKG_VERSION")));
    m.insert("app".into(), json!("native"));
    m.insert("platform".into(), json!(format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)));
    if cfg!(target_os = "linux") {
        let session = std::env::var("XDG_SESSION_TYPE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| if std::env::var_os("WAYLAND_DISPLAY").is_some() { "wayland".into() } else { "x11".into() });
        m.insert("session".into(), json!(session));
    }
    for (k, v) in extra {
        m.insert((*k).into(), v.clone());
    }
    m
}

/// Total memory in MB, where the system says (Linux; elsewhere it is left out rather than guessed).
pub fn total_memory_mb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb / 1024)
}

/// The details of this computer a report may carry.
pub fn machine_facts(graphics: Option<String>) -> MachineFacts {
    MachineFacts { os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH), cpus: std::thread::available_parallelism().map_or(0, |n| n.get()), memory_mb: total_memory_mb().map(|m| (m / 100) * 100), graphics }
}

// ---------------------------------------------------------------------------------------------
// A crash report

/// Below this, the computer had little room left, which is what the system's out-of-memory stop looks like from outside.
pub const LOW_FREE_MB: u64 = 400;

/// How the crash is put in the report's first line. With the facts it can be truer: a restart, or no memory left.
pub fn say_how(notes: &CrashNotes) -> String {
    let stopped = match notes.how.as_str() {
        "window" => return "The app hit a bug and stopped during the last run.".to_string(),
        "both" => "The app hit a bug, and Frameling then stopped without closing properly.",
        _ => "Frameling stopped without closing properly last time.",
    };
    let f = notes.facts.as_ref();
    if f.is_some_and(|f| f.restarted) {
        return format!("{stopped} The computer restarted or lost power after that, so that may be the cause.");
    }
    if f.and_then(|f| f.lowest_free_mb).is_some_and(|m| m < LOW_FREE_MB) {
        return format!("{stopped} The computer was nearly out of memory, so the system may have stopped it.");
    }
    stopped.to_string()
}

/// The facts, as a line or two a person can read. Empty when there are none (an older run, or one that stopped at once).
pub fn say_facts(f: Option<&RunFacts>) -> String {
    let Some(f) = f else { return String::new() };
    let mut parts = Vec::new();
    if let Some(m) = f.ran_minutes {
        parts.push(format!("It had been open about {m} minute{}.", if m == 1 { "" } else { "s" }));
    }
    if let Some(m) = f.peak_mb {
        parts.push(format!("At its biggest Frameling used about {m} MB."));
    }
    if let Some(m) = f.lowest_free_mb {
        parts.push(format!("The computer had as little as {m} MB free."));
    }
    parts.join(" ")
}

/// The report for a crash. Built from the notes and what this computer is, and nothing else: no drawing, no file names, no words
/// anyone typed. Pure, so the window can show exactly what would go.
pub fn crash_report(notes: &CrashNotes, env: Map<String, Value>, contact: &str, machine: Option<MachineFacts>) -> IngestReport {
    let headline = say_how(notes);
    let mut r = build_report(&Parts { note: headline, contact: contact.to_string(), place: "after a crash".into(), env, shape: None, machine, problems: notes.events.clone() });
    r.kind = "crash";
    // The headline is the title and summary; the text adds only what the headline doesn't say.
    r.text = say_facts(notes.facts.as_ref());
    if !notes.version.is_empty() {
        r.version = notes.version.clone();
    }
    if !notes.platform.is_empty() {
        r.platform = notes.platform.clone();
    }
    if let Value::Object(d) = &mut r.data {
        d.insert("crash".into(), json!({ "how": notes.how, "startedAt": notes.started_at, "version": notes.version, "platform": notes.platform, "facts": notes.facts }));
    }
    r
}

// ---------------------------------------------------------------------------------------------
// What happened when a report tried to leave, in plain words

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoKey,
    TooBig,
    TooOften,
    Refused,
    Server,
    Intercepted,
    Offline,
    Dns,
    Certificate,
    Proxy,
    Timeout,
    Blocked,
    Cutoff,
    Unreachable,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub why: Why,
    pub detail: Option<String>,
}

pub type Outcome = Result<(), Failure>;

/// Plain words for each way it can go wrong, each saying whose side the trouble is on.
pub fn send_words(why: Why) -> String {
    match why {
        Why::NoKey => "This copy of Frameling wasn't made with a way to send reports, so it isn't your internet. Save the file instead and send it however you like.".into(),
        Why::TooBig => "That report is too big to send. Shorten the note and try again.".into(),
        Why::TooOften => "That is a lot of reports in a short while. Have a cup of tea and try again in a few minutes.".into(),
        Why::Refused => "The board turned the report away: the key in this copy isn't accepted. Your internet is fine; ask for a newer copy of Frameling.".into(),
        Why::Server => "The board is having trouble right now. That's on our side, not yours. Try again later, or save the file instead.".into(),
        Why::Intercepted => "Something between you and the board answered instead of the board, like a wi-fi sign-in page, a company filter or a firewall. Sign in to the network or try another one, or save the file instead.".into(),
        Why::Offline => "This computer says it isn't online, so nothing went. It will not be sent by itself later: press Send again when you're back.".into(),
        Why::Dns => format!("This computer couldn't find the board's address ({BOARD_HOST}). That's the network, a VPN or a DNS setting, not Frameling. Try another network, or save the file instead."),
        Why::Certificate => "The board's security certificate wasn't trusted, so nothing went. A work or school network that checks traffic can cause that, and so can a wrong date or time on this computer.".into(),
        Why::Proxy => "A proxy on this network stopped the connection. Try another network, or save the file instead.".into(),
        Why::Timeout => "The board took too long to answer, so Frameling stopped waiting. It will not try again by itself: press Send in a minute.".into(),
        Why::Blocked => "Something on this computer (a firewall, a security setting or an ad blocker) stopped the request before it left. Save the file instead and send it however you like.".into(),
        Why::Cutoff => "The connection was refused or cut off on the way, which points at a firewall or a filter on this network. Try another network, or save the file instead.".into(),
        Why::Unreachable => "Couldn't reach the board, and nothing says why. It will not try again by itself: press Send when you want to.".into(),
        Why::Failed => "That didn't go through. Save the file instead and send it however you like.".into(),
    }
}

/// The words, with the technical detail after them so a tester can quote it.
pub fn say_failure(f: &Failure) -> String {
    match &f.detail {
        Some(d) => format!("{} ({d})", send_words(f.why)),
        None => send_words(f.why),
    }
}

/// What came back from the board, or what stopped it coming back.
#[derive(Clone, Debug)]
pub enum Reply {
    Answer { status: u16, json_ok: Option<bool> },
    /// The network's own error, as text.
    Error(String),
}

/// Which kind of trouble a network error means. Anything unknown is just "unreachable".
pub fn why_from_error(text: &str, online: bool) -> Why {
    let t = text.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["timed out", "timeout"]) {
        Why::Timeout
    } else if has(&["host not found", "dns", "resolve", "name or service", "no such host", "lookup"]) {
        Why::Dns
    } else if has(&["certificate", "unknownissuer", "unknown issuer", "invalidcert", "badcert", "tls", "rustls"]) {
        Why::Certificate
    } else if has(&["permission denied", "access denied", "blocked", "not permitted"]) {
        Why::Blocked
    } else if has(&["proxy", "tunnel"]) {
        Why::Proxy
    } else if has(&["network is unreachable", "internet disconnected", "network unreachable"]) {
        Why::Offline
    } else if has(&["refused", "reset", "closed", "aborted", "broken pipe", "unreachable", "connection failed"]) {
        Why::Cutoff
    } else if online {
        Why::Unreachable
    } else {
        Why::Offline
    }
}

/// Turns whatever came back into success or the right kind of failure. A sign-in page or filter sends HTML even with a 200, so only
/// the board's own JSON answer counts.
pub fn outcome_of(reply: &Reply, online: bool) -> Outcome {
    let fail = |why, detail: Option<String>| Err(Failure { why, detail });
    match reply {
        Reply::Error(e) => {
            let why = why_from_error(e, online);
            fail(why, None)
        }
        Reply::Answer { status, json_ok } => {
            let status = *status;
            let board = json_ok.is_some();
            let not_board = || Some(format!("HTTP {status}, not the board's answer"));
            match status {
                200..=299 => match json_ok {
                    Some(false) | None => fail(Why::Intercepted, not_board()),
                    Some(true) => Ok(()),
                },
                429 => fail(Why::TooOften, None),
                413 => fail(Why::TooBig, None),
                407 => fail(Why::Proxy, Some("HTTP 407".into())),
                500.. => fail(Why::Server, Some(format!("HTTP {status}"))),
                401 | 403 => {
                    if board {
                        fail(Why::Refused, Some(format!("HTTP {status}")))
                    } else {
                        fail(Why::Intercepted, not_board())
                    }
                }
                _ => {
                    if board {
                        fail(Why::Failed, Some(format!("HTTP {status}")))
                    } else {
                        fail(Why::Intercepted, not_board())
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Sending

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(10)))
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .http_status_as_error(false)
        .https_only(!cfg!(test))
        .user_agent(format!("frameling-native/{}", env!("CARGO_PKG_VERSION")))
        .build();
    ureq::Agent::new_with_config(config)
}

fn reply_of(result: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Reply {
    match result {
        Err(e) => Reply::Error(e.to_string()),
        Ok(mut r) => {
            let status = r.status().as_u16();
            let is_json = r.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.to_ascii_lowercase().contains("json"));
            let text = r.body_mut().with_config().limit(4000).read_to_string().unwrap_or_default();
            // Only the board answers in JSON: HTML is a sign-in page or a filter in the way.
            let json_ok = if is_json { serde_json::from_str::<Value>(&text).ok().filter(Value::is_object).map(|v| v.get("ok").and_then(Value::as_bool) != Some(false)) } else { None };
            Reply::Answer { status, json_ok }
        }
    }
}

/// Is the board there, and does it accept the key this build carries? Sends no report. Says which of the two failed.
pub fn check_board(base: Option<&str>) -> Result<(), (Failure, &'static str)> {
    let Some(i) = ingest() else { return Err((Failure { why: Why::NoKey, detail: None }, "key")) };
    let base = base.unwrap_or(i.url);
    let a = agent();
    outcome_of(&reply_of(a.get(&format!("{base}/api/health")).call()), true).map_err(|f| (f, "board"))?;
    outcome_of(&reply_of(a.get(&format!("{base}/api/ingest")).header("Authorization", &format!("Bearer {}", i.key)).call()), true).map_err(|f| (f, "key"))
}

/// Sends one report. Never called on its own: only ever from the button the person presses, after the window has shown them the text.
pub fn send_report(report: &IngestReport) -> Outcome {
    send_to(report, ingest().map(|i| (i.url, i.key)))
}

fn send_to(report: &IngestReport, to: Option<(&str, &str)>) -> Outcome {
    let Some((url, key)) = to else { return Err(Failure { why: Why::NoKey, detail: None }) };
    if !report_fits(report) {
        return Err(Failure { why: Why::TooBig, detail: None });
    }
    let reply = reply_of(agent().post(&format!("{url}/api/ingest")).header("Authorization", &format!("Bearer {key}")).header("Content-Type", "application/json").send(report_text(report)));
    outcome_of(&reply, true)
}

#[cfg(test)]
mod tests;
