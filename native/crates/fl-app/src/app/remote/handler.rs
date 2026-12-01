//! The remote door's request handling as one pure function (`src/main/remoteHandler.ts`, with the checks of `doorHandler.ts`): a request in,
//! an answer out. No sockets here, so every rule (the key, the Origin refusal, the routes) is held to today's by calling it.
//!
//!   GET  /v1                   hello: what this is, and what it can do
//!   GET  /v1/state             where you are: frame, layer, selection, size, whether anything is in the way
//!   GET  /v1/document          a summary of the open drawing: size, frames, layers, shape counts (no pictures, no file path)
//!   GET  /v1/commands          every command the door may press, and whether each can run right now
//!   POST /v1/commands/<id>     press one command (one Undo step)
//!   POST /v1/run               { steps: [{ command } | { set }], label? }  a list of presses and choices, together one Undo step
//!   POST /v1/script            { code, name? }  JavaScript, run in the Scripts sandbox (one Undo step)
//!
//! Every request needs the key (`Authorization: Bearer <key>` or `X-Frameling-Key: <key>`), never in the address. A request that carries an
//! Origin header comes from a web page and is refused before the key is looked at.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const PREFIX: &str = "/v1";
/// What a caller may send in one request (a script of a few thousand lines fits).
pub const MAX_BODY: usize = 128 * 1024;

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub method: String,
    pub url: String,
    /// Lower-case names; a header sent twice has both values, first first.
    pub headers: BTreeMap<String, Vec<String>>,
    pub body: String,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

/// What the door asks the app. Reads are always answered; `Run` and `Script` change the drawing.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Hello,
    State,
    Document,
    Commands,
    /// The JSON body, or None when there was none (which is not the same as a body of `null`).
    Run(Option<Value>),
    Script(Option<Value>),
}

impl Ask {
    #[cfg(test)]
    pub fn to_json(&self) -> Value {
        match self {
            Ask::Hello => json!({"op": "hello"}),
            Ask::State => json!({"op": "state"}),
            Ask::Document => json!({"op": "document"}),
            Ask::Commands => json!({"op": "commands"}),
            Ask::Run(b) => b.as_ref().map_or(json!({"op": "run"}), |b| json!({"op": "run", "body": b})),
            Ask::Script(b) => b.as_ref().map_or(json!({"op": "script"}), |b| json!({"op": "script", "body": b})),
        }
    }

    /// How long the door waits for the app, by what was asked (a script may take a while).
    pub fn timeout_ms(&self) -> u64 {
        match self {
            Ask::Script(_) => 30_000,
            Ask::Run(_) => 20_000,
            _ => 4_000,
        }
    }
}

fn first<'a>(r: &'a Request, name: &str) -> &'a str {
    r.headers.get(name).and_then(|v| v.first()).map_or("", String::as_str)
}

/// Compares two keys without leaking, by how long it takes, where they differ (`sameKey`).
pub fn same_key(given: &str, real: &str) -> bool {
    if given.is_empty() || real.is_empty() {
        return false;
    }
    let (a, b) = (Sha256::digest(given.as_bytes()), Sha256::digest(real.as_bytes()));
    a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The key a request brought, from either header, or "" (`keyFrom`).
pub fn key_from(r: &Request) -> String {
    let auth = first(r, "authorization");
    let t = auth.trim_end();
    if t.len() > 7 && t.is_char_boundary(6) && t[..6].eq_ignore_ascii_case("bearer") && t[6..].starts_with(char::is_whitespace) {
        let k = t[6..].trim_start();
        if !k.is_empty() && !k.contains(char::is_whitespace) {
            return k.to_string();
        }
    }
    first(r, "x-frameling-key").trim().to_string()
}

/// True when the Host header names this machine and this port (`hostOk`).
pub fn host_ok(host: &str, port: u16) -> bool {
    host.is_empty() || host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

/// True for a request that came from a web page: it carries an Origin, or the browser says it is not a direct visit (`fromAWebPage`).
pub fn from_a_web_page(r: &Request) -> bool {
    if r.headers.contains_key("origin") {
        return true;
    }
    let site = first(r, "sec-fetch-site");
    !site.is_empty() && site != "none"
}

/// `decodeURIComponent`: None for a bad percent sequence or bytes that are not UTF-8.
pub fn decode_component(t: &str) -> Option<String> {
    let b = t.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = t.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(h, 16).ok().filter(|_| h.bytes().all(|c| c.is_ascii_hexdigit()))?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn json_answer(status: u16, body: Value) -> Response {
    Response { status, headers: BTreeMap::new(), body }
}

fn fault(status: u16, reason: &str, message: &str) -> Response {
    json_answer(status, json!({"ok": false, "reason": reason, "message": message}))
}

fn with_header(mut r: Response, k: &str, v: &str) -> Response {
    r.headers.insert(k.into(), v.into());
    r
}

const STATUSES: [u64; 6] = [200, 400, 403, 409, 422, 503];

/// Checks what came back from the app is an answer; anything else is None (the caller then hears "not ready") (`cleanAnswer`).
pub fn clean_answer(v: &Value) -> Option<(u16, Value)> {
    let o = v.as_object()?;
    let status = o.get("status").and_then(Value::as_f64).filter(|n| STATUSES.contains(&(*n as u64)) && n.fract() == 0.0)? as u16;
    let body = o.get("body").filter(|b| b.is_object())?.clone();
    Some((status, body))
}

/// A request in, an answer out. `key` is the key now in force; `ask` asks the app and may give None when it did not answer in time.
pub fn handle(req: &Request, key: &str, ask: &mut dyn FnMut(&Ask) -> Option<Value>) -> Response {
    if from_a_web_page(req) {
        return fault(403, "origin-refused", "Web pages cannot use the remote door.");
    }
    if !host_ok(first(req, "host"), req.port) {
        return fault(403, "host-refused", "Use the address 127.0.0.1 with the port Frameling shows.");
    }
    if !same_key(&key_from(req), key) {
        return with_header(fault(401, "unauthorized", "Send the key from Frameling as \"Authorization: Bearer <key>\"."), "WWW-Authenticate", "Bearer");
    }
    let raw = req.url.split(['?', '#']).next().unwrap_or("");
    let path = raw.trim_end_matches('/').to_string();
    let mut forward = |op: Ask| -> Response {
        match ask(&op).and_then(|a| clean_answer(&a)) {
            Some((status, body)) => json_answer(status, body),
            None => fault(503, "not-ready", "Frameling did not answer. Is the drawing window open?"),
        }
    };
    let only = |method: &str| -> Option<Response> {
        (req.method != method).then(|| with_header(fault(405, "method-not-allowed", &format!("Use {method} for this one.")), "Allow", method))
    };
    for (route, op) in [("", Ask::Hello), ("/state", Ask::State), ("/document", Ask::Document), ("/commands", Ask::Commands)] {
        if path == format!("{PREFIX}{route}") {
            return only("GET").unwrap_or_else(|| forward(op));
        }
    }
    if let Some(rest) = path.strip_prefix(&format!("{PREFIX}/commands/")) {
        if let Some(no) = only("POST") {
            return no;
        }
        let Some(id) = decode_component(rest) else { return fault(400, "bad-request", "That command name could not be read.") };
        if id.is_empty() || id.contains('/') {
            return fault(404, "no-such-route", "No such address.");
        }
        return forward(Ask::Run(Some(json!({"steps": [{"command": id}]}))));
    }
    if path == format!("{PREFIX}/run") || path == format!("{PREFIX}/script") {
        if let Some(no) = only("POST") {
            return no;
        }
        if req.body.encode_utf16().count() > MAX_BODY {
            return fault(413, "too-large", "That is more than the remote door takes in one request.");
        }
        let body = if req.body.trim().is_empty() {
            None
        } else {
            match serde_json::from_str::<Value>(&req.body) {
                Ok(v) => Some(v),
                Err(_) => return fault(400, "bad-request", "The body has to be JSON, or empty."),
            }
        };
        return forward(if path.ends_with("/run") { Ask::Run(body) } else { Ask::Script(body) });
    }
    fault(404, "no-such-route", "No such address. Try GET /v1.")
}
