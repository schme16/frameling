//! The actions door's request handling, as one function: a request in, an answer out (`src/main/doorHandler.ts`, `src/shared/streamDoor.ts`,
//! `src/shared/doorSay.ts`, `src/streamdoor/answer.ts`). No sockets here, so every rule (the key, the Origin refusal, what each verdict
//! becomes) is tested by calling it.
//!
//!   GET  /v1/actions        what can be run right now
//!   POST /v1/actions/<id>   run one; the body, if any, is JSON
//!
//! Every request needs the key (`Authorization: Bearer <key>`, or `X-Frameling-Key: <key>`), never in the address. A request that
//! carries an Origin header comes from a web page, and is refused before the key is even looked at.

use crate::gate::RejectReason;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Where the door first looks for a port.
pub const DEFAULT_DOOR_PORT: u16 = 47213;
/// When the port is busy and the person said "use the next free one", how many ports after it are tried.
pub const DOOR_PORT_TRIES: u16 = 10;
/// The most a request body may be, in characters.
pub const MAX_BODY: usize = 4096;
pub const PREFIX: &str = "/v1/actions";
/// How long to wait for the app to answer before telling the caller Frameling is not ready.
pub const ASK_TIMEOUT_MS: u64 = 4000;

/// Is this a port a person could have typed? Ports below 1024 need special rights, so they are not offered.
pub fn valid_door_port(n: i64) -> bool {
    (1024..=65535).contains(&n)
}

pub struct Request {
    pub method: String,
    /// The path and query as received.
    pub url: String,
    /// Lower-case names.
    pub headers: BTreeMap<String, String>,
    pub body: String,
    /// The port this door listens on (the Host header has to name it).
    pub port: u16,
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// What the door asks the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    List,
    Run { id: String, payload: Value },
}

pub trait DoorDeps {
    /// The key now in force, read per request so a new one acts at once.
    fn key(&self) -> String;
    /// Asks the app. None when it did not answer in time.
    fn ask(&mut self, op: Ask) -> Option<Value>;
}

fn json_response(status: u16, body: Value, headers: Vec<(String, String)>) -> Response {
    Response { status, headers, body }
}

fn fault(status: u16, reason: &str, message: &str, headers: Vec<(String, String)>) -> Response {
    json_response(status, json!({"ok": false, "reason": reason, "message": message}), headers)
}

/// Compares two keys without leaking, by how long it takes, where they differ.
pub fn same_key(given: &str, real: &str) -> bool {
    if given.is_empty() || real.is_empty() {
        return false;
    }
    let a = Sha256::digest(given.as_bytes());
    let b = Sha256::digest(real.as_bytes());
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        d |= x ^ y;
    }
    d == 0
}

/// The key a request brought, from either header, or "".
pub fn key_from(headers: &BTreeMap<String, String>) -> String {
    let auth = headers.get("authorization").map(String::as_str).unwrap_or("");
    let t = auth.trim_end();
    if t.len() > 7 && t[..6].eq_ignore_ascii_case("bearer") && t.as_bytes()[6].is_ascii_whitespace() {
        let rest = t[6..].trim_start();
        if !rest.is_empty() && !rest.contains(char::is_whitespace) {
            return rest.to_string();
        }
    }
    crate::text::js_trim(headers.get("x-frameling-key").map(String::as_str).unwrap_or("")).to_string()
}

/// True when the Host header names this machine and this port.
pub fn host_ok(host: &str, port: u16) -> bool {
    host.is_empty() || host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

/// True for a request that came from a web page: it carries an Origin, or the browser says it is not a direct visit.
pub fn from_a_web_page(headers: &BTreeMap<String, String>) -> bool {
    if headers.contains_key("origin") {
        return true;
    }
    let site = headers.get("sec-fetch-site").map(String::as_str).unwrap_or("");
    !site.is_empty() && site != "none"
}

fn path_of(url: &str) -> Option<String> {
    let base = url::Url::parse("http://127.0.0.1").ok()?;
    let u = base.join(url).ok()?;
    Some(u.path().to_string())
}

/// `decodeURIComponent`: None for a bad escape or bytes that are not text.
fn decode_component(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() || !b[i + 1].is_ascii_hexdigit() || !b[i + 2].is_ascii_hexdigit() {
                return None;
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    percent_encoding::percent_decode_str(s).decode_utf8().ok().map(|c| c.into_owned())
}

pub fn handle_request(req: &Request, deps: &mut dyn DoorDeps) -> Response {
    if from_a_web_page(&req.headers) {
        return fault(403, "origin-refused", "Web pages cannot use the actions door.", vec![]);
    }
    if !host_ok(req.headers.get("host").map(String::as_str).unwrap_or(""), req.port) {
        return fault(403, "host-refused", "Use the address 127.0.0.1 with the port Frameling shows.", vec![]);
    }
    if !same_key(&key_from(&req.headers), &deps.key()) {
        return fault(401, "unauthorized", "Send the key from Frameling as \"Authorization: Bearer <key>\".", vec![("WWW-Authenticate".into(), "Bearer".into())]);
    }
    let Some(path) = path_of(&req.url) else { return fault(400, "bad-request", "That address could not be read.", vec![]) };

    if path == PREFIX || path == format!("{PREFIX}/") {
        if req.method != "GET" {
            return fault(405, "method-not-allowed", "Use GET to list the actions.", vec![("Allow".into(), "GET".into())]);
        }
        let list = deps.ask(Ask::List).and_then(|v| clean_list(&v));
        return match list {
            None => fault(503, "not-ready", "Frameling did not answer. Is the drawing window open?", vec![]),
            Some(l) => json_response(200, json!({"ok": true, "on": l.on, "actions": l.actions.iter().map(DoorAction::to_json).collect::<Vec<_>>()}), vec![]),
        };
    }

    if let Some(rest) = path.strip_prefix(&format!("{PREFIX}/")) {
        if req.method != "POST" {
            return fault(405, "method-not-allowed", "Use POST to run an action.", vec![("Allow".into(), "POST".into())]);
        }
        let Some(id) = decode_component(rest) else { return fault(400, "bad-request", "That action name could not be read.", vec![]) };
        if id.is_empty() || id.contains('/') {
            return fault(404, "no-such-route", "No such address.", vec![]);
        }
        if req.body.encode_utf16().count() > MAX_BODY {
            return fault(413, "too-large", "That is more than an action needs.", vec![]);
        }
        let payload = if crate::text::js_trim(&req.body).is_empty() {
            Value::Null
        } else {
            match serde_json::from_str::<Value>(&req.body) {
                Ok(v) => v,
                Err(_) => return fault(400, "bad-request", "The body has to be JSON, or empty.", vec![]),
            }
        };
        let verdict = deps.ask(Ask::Run { id: id.clone(), payload }).and_then(|v| clean_verdict(&v));
        let Some(verdict) = verdict else { return fault(503, "not-ready", "Frameling did not answer. Is the drawing window open?", vec![]) };
        let mut headers = vec![];
        if let DoorVerdict::Refused { retry_in_ms: Some(ms), .. } = &verdict {
            headers.push(("Retry-After".into(), ((*ms as f64 / 1000.0).ceil().max(1.0) as u64).to_string()));
        }
        let mut body = verdict.to_json();
        if matches!(verdict, DoorVerdict::Refused { .. }) {
            body["say"] = json!(say_for(&id, &verdict));
        }
        return json_response(status_for_verdict(&verdict), body, headers);
    }
    fault(404, "no-such-route", "No such address. Try GET /v1/actions.", vec![])
}

#[derive(Clone, Debug, PartialEq)]
pub struct DoorAction {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub cooldown_ms: f64,
    pub touches_drawing: bool,
    pub ready: bool,
}

impl DoorAction {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "label": self.label, "kind": self.kind, "cooldownMs": crate::overlay::n(self.cooldown_ms), "touchesDrawing": self.touches_drawing, "ready": self.ready})
    }
}

pub struct DoorList {
    pub on: bool,
    pub actions: Vec<DoorAction>,
}

/// What the gate said, in the shape the app sends back.
#[derive(Clone, Debug, PartialEq)]
pub enum DoorVerdict {
    Ran,
    Queued { position: f64 },
    Refused { reason: RejectReason, retry_in_ms: Option<u64>, detail: Option<String> },
}

impl DoorVerdict {
    pub fn to_json(&self) -> Value {
        match self {
            DoorVerdict::Ran => json!({"ok": true, "outcome": "ran"}),
            DoorVerdict::Queued { position } => json!({"ok": true, "outcome": "queued", "position": crate::overlay::n(*position)}),
            DoorVerdict::Refused { reason, retry_in_ms, detail } => {
                let mut o = Map::new();
                o.insert("ok".into(), json!(false));
                o.insert("reason".into(), json!(reason.word()));
                if let Some(r) = retry_in_ms {
                    o.insert("retryInMs".into(), json!(r));
                }
                if let Some(d) = detail {
                    o.insert("detail".into(), json!(d));
                }
                Value::Object(o)
            }
        }
    }
}

/// The verdict of the gate as a door verdict.
pub fn verdict_of(v: &crate::gate::Verdict) -> DoorVerdict {
    match v {
        crate::gate::Verdict::Ran => DoorVerdict::Ran,
        crate::gate::Verdict::Queued { position } => DoorVerdict::Queued { position: *position as f64 },
        crate::gate::Verdict::Refused { reason, retry_in_ms, detail } => DoorVerdict::Refused { reason: *reason, retry_in_ms: *retry_in_ms, detail: detail.clone() },
    }
}

/// The HTTP status for what the gate said.
pub fn status_for_verdict(v: &DoorVerdict) -> u16 {
    match v {
        DoorVerdict::Ran => 200,
        DoorVerdict::Queued { .. } => 202,
        DoorVerdict::Refused { reason, .. } => match reason {
            RejectReason::Unknown => 404,
            RejectReason::Unavailable => 403,
            RejectReason::Invalid => 400,
            RejectReason::Cooldown | RejectReason::QueueFull => 429,
            RejectReason::Off => 503,
        },
    }
}

/// Checks what came back from the app is a verdict, and keeps only its known fields. Anything else is None.
pub fn clean_verdict(v: &Value) -> Option<DoorVerdict> {
    let o = v.as_object()?;
    if o.get("ok") == Some(&json!(true)) {
        return match o.get("outcome").and_then(Value::as_str) {
            Some("ran") => Some(DoorVerdict::Ran),
            Some("queued") => o.get("position").and_then(Value::as_f64).filter(|p| p.is_finite()).map(|position| DoorVerdict::Queued { position }),
            _ => None,
        };
    }
    if o.get("ok") == Some(&json!(false)) {
        let reason = RejectReason::from_word(o.get("reason")?.as_str()?)?;
        let retry_in_ms = o.get("retryInMs").and_then(Value::as_f64).filter(|r| r.is_finite()).map(|r| crate::votes::js_round(r).max(0.0) as u64);
        let detail = o.get("detail").and_then(Value::as_str).filter(|d| crate::gate::detail_ok(d)).map(String::from);
        return Some(DoorVerdict::Refused { reason, retry_in_ms, detail });
    }
    None
}

/// Checks the list the app sent back. None when it is not one.
pub fn clean_list(v: &Value) -> Option<DoorList> {
    let o = v.as_object()?;
    let on = o.get("on")?.as_bool()?;
    let mut actions = vec![];
    for a in o.get("actions")?.as_array()? {
        let x = a.as_object()?;
        actions.push(DoorAction { id: x.get("id")?.as_str()?.into(), label: x.get("label")?.as_str()?.into(), kind: x.get("kind")?.as_str()?.into(), cooldown_ms: x.get("cooldownMs")?.as_f64()?, touches_drawing: x.get("touchesDrawing") == Some(&json!(true)), ready: x.get("ready") != Some(&json!(false)) });
    }
    Some(DoorList { on, actions })
}

/// The seconds to wait, as a bot would say them: at least 1, rounded up.
pub fn wait_seconds(retry_in_ms: Option<u64>) -> u64 {
    ((retry_in_ms.unwrap_or(0) as f64 / 1000.0).ceil() as u64).max(1)
}

fn by_action(id: &str, detail: &str) -> Option<&'static str> {
    Some(match (id, detail) {
        ("vote.cast", "closed") => "No vote is running right now.",
        ("vote.cast", "no-option") => "That is not one of the options.",
        ("vote.cast", "no-voter") => "Your vote could not be counted.",
        ("vote.cast", "again") => "You have already voted.",
        ("vote.cast", "full") => "This vote cannot take any more voters.",
        ("guess.send", "closed") => "No guessing round is running right now.",
        ("guess.send", "no-guess") => "Say what you think it is.",
        ("guess.send", "no-player") => "Your guess could not be counted.",
        ("guess.send", "again") => "You cannot guess any more this round.",
        ("guess.send", "full") => "This round cannot take any more players.",
        ("jar.add", "no-prompt") => "Say what you would like drawn.",
        ("jar.add", "full") => "The prompt jar is full.",
        ("jar.add", "channel-wait") => "The prompt jar just took one.",
        _ => return None,
    })
}

/// One sentence a bot can repeat to chat for a request the door turned away. Always something, never empty.
pub fn say_for(action_id: &str, v: &DoorVerdict) -> String {
    let DoorVerdict::Refused { reason, retry_in_ms, detail } = v else { return String::new() };
    let own = detail.as_deref().and_then(|d| by_action(action_id, d));
    if *reason == RejectReason::QueueFull {
        return "Frameling is busy right now. Try again in a moment.".into();
    }
    if *reason == RejectReason::Cooldown {
        let wait = match retry_in_ms {
            None => String::new(),
            Some(_) => {
                let n = wait_seconds(*retry_in_ms);
                format!(" Try again in {n} second{}.", if n == 1 { "" } else { "s" })
            }
        };
        return format!("{}{wait}", own.unwrap_or("That was too soon after the last one."));
    }
    if let Some(o) = own {
        return o.into();
    }
    match reason {
        RejectReason::Off => "Frameling is not taking requests from chat right now.",
        RejectReason::Unknown => "Frameling does not know that action.",
        RejectReason::Unavailable => "That is not switched on in Frameling.",
        _ => "Frameling could not use that.",
    }
    .into()
}

/// A key is safe to put between double quotes when nothing in it could end the quotes or the line.
fn safe_key(k: &str) -> bool {
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.~+/=".contains(&b))
}

/// The one line that proves the actions door works: ask it for its list (`testCommand.ts`). None when the address or the key is not one that
/// can be pasted safely. Double quotes only, so the same line works in any terminal.
pub fn test_command(address: &str, key: &str) -> Option<String> {
    let a = address.trim().trim_end_matches('/');
    let ok = (a.starts_with("http://") || a.starts_with("https://")) && a.split_once("://").is_some_and(|(_, r)| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)));
    (ok && safe_key(key)).then(|| format!("curl -H \"Authorization: Bearer {key}\" {a}/v1/actions"))
}
