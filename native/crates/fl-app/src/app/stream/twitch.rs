//! Connect Twitch, the network side (`src/main/twitch*.ts`): signing in with the device code flow, keeping the sign-in fresh, listening
//! over EventSub on a WebSocket, reading the streamer's own reward names, and signing out for real. The same flow and the same
//! permissions as today's: a public app with no secret, a short code the person approves in a browser, and no relay of ours.
//!
//! A TOKEN NEVER LEAVES THIS FILE. The screen is only ever told that there is a sign-in, and whose (`Status`), and the device code is
//! handed over only to be drawn (and never while Stream-safe is on). The sign-in is kept in memory only: it lasts until Frameling closes,
//! the way today's does on a computer with no key store. Nothing here writes a token to a file or to the log.
//!
//! One worker thread does all of it, with short waits, so nothing blocks the window. The addresses are handed in so a pretend Twitch
//! (the tests') can stand in for the real one.

use fl_stream::eventsub::{EventSub, Out, SubscribeOutcome};
use fl_stream::twitch::{self, AppKind, Event, Kind, Listening, Problem, SignState, Status, covered_kinds, is_twitch_approval_address, scopes_for};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// The Twitch app this build signs in with. It is a public client with no secret: the id travels in every sign-in request anyway, so it
/// is not something that can be kept. Somebody who would rather use their own app pastes its id in Preferences > Streaming, which beats it.
pub const FRAMELINGS_OWN: &str = "wvn3dtyucsey0bcorph85kbiqapjnq";
/// Twitch asks apps to check their token about once an hour.
pub const VALIDATE_EVERY: Duration = Duration::from_secs(3600);
/// Refresh a little before the token runs out.
const REFRESH_EARLY_MS: f64 = 60_000.0;

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub id: String,
    pub helix: String,
    pub ws: String,
    /// The built-in client id ("" for none).
    pub client_id: String,
    /// Plain http allowed (the tests' pretend Twitch).
    pub insecure: bool,
}

impl Endpoints {
    pub fn real() -> Endpoints {
        let built_in = option_env!("FRAMELING_TWITCH_CLIENT_ID").filter(|s| !s.is_empty()).unwrap_or(FRAMELINGS_OWN);
        Endpoints { id: "https://id.twitch.tv/oauth2".into(), helix: "https://api.twitch.tv/helix".into(), ws: fl_stream::eventsub::EVENTSUB_URL.into(), client_id: built_in.into(), insecure: false }
    }
}

#[derive(Clone)]
struct Tokens {
    access: String,
    refresh: String,
    /// When the access token stops working, in milliseconds since 1970.
    expires_at: f64,
    scopes: Vec<String>,
    user_id: String,
    login: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reward {
    pub id: String,
    pub title: String,
    pub cost: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RewardsAnswer {
    Ok(Vec<Reward>),
    No(&'static str),
}

pub enum Cmd {
    SignIn(Vec<Kind>),
    CancelSignIn,
    SignOut,
    Listen { kinds: Vec<Kind>, names: bool },
    Stop,
    Rewards,
    SetApp(Option<String>),
    Shutdown,
}

pub enum Msg {
    Event(Event),
    Rewards(RewardsAnswer),
    /// Signing out finished: whether Twitch cancelled the token.
    SignedOut { revoked: bool },
}

#[derive(Clone, Debug)]
pub struct Shared {
    pub status: Status,
    /// The code to show while a sign-in waits, and its page. Read only to be drawn.
    pub code: Option<(String, String, f64)>,
}

pub struct TwitchLink {
    tx: Sender<Cmd>,
    pub rx: Receiver<Msg>,
    shared: Arc<Mutex<Shared>>,
}

impl TwitchLink {
    pub fn start(ep: Endpoints, own_app_file: Option<std::path::PathBuf>, wake: Option<egui::Context>) -> TwitchLink {
        let (tx, cmds) = channel();
        let (out, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared { status: Status::signed_out(), code: None }));
        let own = own_app_file.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v["clientId"].as_str().map(String::from)).filter(|id| twitch::looks_like_client_id(id));
        let mut w = Worker::new(ep, own, own_app_file, shared.clone(), out, wake);
        w.push();
        std::thread::spawn(move || w.run(cmds));
        TwitchLink { tx, rx, shared }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn status(&self) -> Status {
        self.shared.lock().map(|s| s.status.clone()).unwrap_or_else(|_| Status::signed_out())
    }

    /// The code and where to approve it, only while a sign-in waits.
    pub fn code(&self) -> Option<(String, String, f64)> {
        self.shared.lock().ok().and_then(|s| s.code.clone())
    }
}

impl Drop for TwitchLink {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

struct Pending {
    device_code: String,
    user_code: String,
    uri: String,
    scopes: Vec<String>,
    next_poll: Instant,
    wait: Duration,
    until: Instant,
    expires_at_ms: f64,
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

struct Worker {
    ep: Endpoints,
    own: Option<String>,
    own_file: Option<std::path::PathBuf>,
    agent: ureq::Agent,
    shared: Arc<Mutex<Shared>>,
    out: Sender<Msg>,
    wake: Option<egui::Context>,
    tokens: Option<Tokens>,
    pending: Option<Pending>,
    problem: Problem,
    scope_refused: Vec<Kind>,
    client_refused: Vec<Kind>,
    listening: Listening,
    es: EventSub,
    socks: HashMap<u64, Ws>,
    watch: Option<(Instant, u64)>,
    retry: Option<Instant>,
    validate_at: Option<Instant>,
    want_kinds: Vec<Kind>,
    names: bool,
}

#[derive(PartialEq)]
enum Valid {
    Ok { user_id: String, login: String, scopes: Vec<String> },
    Invalid,
    Offline,
}

impl Worker {
    fn new(ep: Endpoints, own: Option<String>, own_file: Option<std::path::PathBuf>, shared: Arc<Mutex<Shared>>, out: Sender<Msg>, wake: Option<egui::Context>) -> Worker {
        let cfg = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(10))).timeout_global(Some(Duration::from_secs(20))).http_status_as_error(false).https_only(!ep.insecure).user_agent(format!("frameling-native/{}", env!("CARGO_PKG_VERSION"))).build();
        let es = EventSub::new(Some(&ep.ws));
        Worker { ep, own, own_file, agent: ureq::Agent::new_with_config(cfg), shared, out, wake, tokens: None, pending: None, problem: Problem::None, scope_refused: vec![], client_refused: vec![], listening: Listening::Off, es, socks: HashMap::new(), watch: None, retry: None, validate_at: None, want_kinds: vec![], names: false }
    }

    fn client_id(&self) -> String {
        self.own.clone().unwrap_or_else(|| self.ep.client_id.clone())
    }

    fn app(&self) -> AppKind {
        if self.own.is_some() { AppKind::Own } else if !self.ep.client_id.is_empty() { AppKind::BuiltIn } else { AppKind::None }
    }

    fn status(&self) -> Status {
        let mut refused: Vec<Kind> = self.scope_refused.clone();
        for k in &self.client_refused {
            if !refused.contains(k) {
                refused.push(*k);
            }
        }
        let app = self.app();
        Status {
            app,
            can_save: false,
            state: if self.pending.is_some() { SignState::SigningIn } else if self.tokens.is_some() { SignState::SignedIn } else { SignState::SignedOut },
            login: self.tokens.as_ref().map(|t| t.login.clone()).unwrap_or_default(),
            scopes: self.tokens.as_ref().map(|t| t.scopes.clone()).unwrap_or_default(),
            listening: self.listening,
            refused,
            problem: if self.problem != Problem::None { self.problem } else if app == AppKind::None { Problem::NoApp } else { Problem::None },
        }
    }

    fn push(&mut self) {
        let code = self.pending.as_ref().map(|p| (p.user_code.clone(), p.uri.clone(), p.expires_at_ms));
        let st = self.status();
        if let Ok(mut s) = self.shared.lock() {
            s.status = st;
            s.code = code;
        }
        if let Some(c) = &self.wake {
            c.request_repaint();
        }
    }

    // ---------------------------------------------------------------- http

    fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<(u16, Value), ()> {
        let pairs: Vec<(&str, &str)> = form.to_vec();
        match self.agent.post(url).send_form(pairs) {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let text = r.body_mut().with_config().limit(64 * 1024).read_to_string().unwrap_or_default();
                Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
            }
            Err(_) => Err(()),
        }
    }

    fn validate(&self, token: &str) -> Valid {
        match self.agent.get(&format!("{}/validate", self.ep.id)).header("Authorization", &format!("OAuth {token}")).call() {
            Ok(mut r) => {
                let status = r.status().as_u16();
                if status == 401 {
                    return Valid::Invalid;
                }
                if status != 200 {
                    return Valid::Offline;
                }
                let v: Value = serde_json::from_str(&r.body_mut().with_config().limit(64 * 1024).read_to_string().unwrap_or_default()).unwrap_or(Value::Null);
                let Some(user_id) = v["user_id"].as_str().filter(|s| !s.is_empty()) else { return Valid::Invalid };
                Valid::Ok { user_id: user_id.into(), login: v["login"].as_str().unwrap_or("").into(), scopes: v["scopes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect() }
            }
            Err(_) => Valid::Offline,
        }
    }

    fn tokens_from(&self, body: &Value, now: f64) -> Result<Tokens, Valid> {
        let (access, refresh) = (body["access_token"].as_str().unwrap_or(""), body["refresh_token"].as_str().unwrap_or(""));
        if access.is_empty() || refresh.is_empty() {
            return Err(Valid::Invalid);
        }
        match self.validate(access) {
            Valid::Ok { user_id, login, scopes } => {
                let secs = body["expires_in"].as_f64().filter(|s| s.is_finite() && *s > 0.0).unwrap_or(3600.0);
                Ok(Tokens { access: access.into(), refresh: refresh.into(), expires_at: now + secs * 1000.0, scopes, user_id, login })
            }
            other => Err(other),
        }
    }

    fn revoke(&self, token: &str) -> bool {
        self.post_form(&format!("{}/revoke", self.ep.id), &[("client_id", &self.client_id()), ("token", token)]).is_ok_and(|(s, _)| s == 200)
    }

    /// A token that works now, refreshed when it is about to run out. None when the sign-in is over.
    fn fresh(&mut self, force: bool) -> Option<String> {
        let t = self.tokens.clone()?;
        if !force && t.expires_at - now_ms() > REFRESH_EARLY_MS {
            return Some(t.access);
        }
        let r = self.post_form(&format!("{}/token", self.ep.id), &[("client_id", &self.client_id()), ("grant_type", "refresh_token"), ("refresh_token", &t.refresh)]);
        match r {
            Err(()) => Some(t.access),
            Ok((400 | 401, _)) => {
                self.auth_lost();
                None
            }
            Ok((200, body)) => match self.tokens_from(&body, now_ms()) {
                Ok(n) => {
                    let a = n.access.clone();
                    self.tokens = Some(n);
                    Some(a)
                }
                Err(Valid::Invalid) => {
                    self.auth_lost();
                    None
                }
                Err(_) => Some(t.access),
            },
            Ok(_) => Some(t.access),
        }
    }

    /// A Twitch call with the token, retried once on a refreshed token when Twitch says the old one is no good.
    fn helix(&mut self, method: &str, path: &str, body: Option<Value>) -> Result<(u16, Value), &'static str> {
        for tries in 0..2 {
            let Some(token) = self.fresh(tries > 0) else { return Err("signed-out") };
            let url = format!("{}{path}", self.ep.helix);
            let cid = self.client_id();
            let res = if method == "POST" {
                self.agent.post(&url).header("Client-Id", &cid).header("Authorization", &format!("Bearer {token}")).header("Content-Type", "application/json").send(body.clone().unwrap_or(Value::Null).to_string())
            } else {
                self.agent.get(&url).header("Client-Id", &cid).header("Authorization", &format!("Bearer {token}")).call()
            };
            match res {
                Ok(mut r) => {
                    let status = r.status().as_u16();
                    if status == 401 && tries == 0 {
                        continue;
                    }
                    let v = serde_json::from_str(&r.body_mut().with_config().limit(256 * 1024).read_to_string().unwrap_or_default()).unwrap_or(Value::Null);
                    return Ok((status, v));
                }
                Err(_) => return Err("offline"),
            }
        }
        Err("signed-out")
    }

    // ---------------------------------------------------------------- the commands

    fn auth_lost(&mut self) {
        self.stop_listening_quiet();
        self.tokens = None;
        self.problem = Problem::NeedsSignIn;
        self.push();
    }

    fn sign_in(&mut self, kinds: Vec<Kind>) {
        let cid = self.client_id();
        if cid.is_empty() {
            self.problem = Problem::NoApp;
            return self.push();
        }
        self.pending = None;
        self.problem = Problem::None;
        let scopes = scopes_for(&kinds);
        let joined = scopes.join(" ");
        let got = self.post_form(&format!("{}/device", self.ep.id), &[("client_id", &cid), ("scopes", &joined)]);
        let Ok((200, b)) = got else {
            self.problem = Problem::Failed;
            return self.push();
        };
        let (dc, uc, uri) = (b["device_code"].as_str().unwrap_or(""), b["user_code"].as_str().unwrap_or(""), b["verification_uri"].as_str().unwrap_or(""));
        if dc.is_empty() || uc.is_empty() || uri.is_empty() {
            self.problem = Problem::Failed;
            return self.push();
        }
        let secs = |k: &str, d: f64| b[k].as_f64().filter(|s| s.is_finite() && *s > 0.0).unwrap_or(d);
        let (expires, interval) = (secs("expires_in", 1800.0), secs("interval", 5.0));
        self.pending = Some(Pending { device_code: dc.into(), user_code: uc.into(), uri: uri.into(), scopes, next_poll: Instant::now() + Duration::from_secs_f64(interval), wait: Duration::from_secs_f64(interval), until: Instant::now() + Duration::from_secs_f64(expires), expires_at_ms: now_ms() + expires * 1000.0 });
        self.push();
    }

    /// Asks Twitch whether the code was approved, when it is time to.
    fn poll_sign_in(&mut self) {
        let Some(p) = &self.pending else { return };
        if Instant::now() < p.next_poll {
            return;
        }
        if Instant::now() > p.until {
            self.pending = None;
            self.problem = Problem::Expired;
            return self.push();
        }
        let (cid, scopes, dc) = (self.client_id(), p.scopes.join(" "), p.device_code.clone());
        let r = self.post_form(&format!("{}/token", self.ep.id), &[("client_id", &cid), ("scopes", &scopes), ("device_code", &dc), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]);
        let Ok((status, body)) = r else {
            // The network blinked. Keep trying until the code runs out.
            if let Some(p) = self.pending.as_mut() {
                p.next_poll = Instant::now() + p.wait;
            }
            return;
        };
        if status == 200 {
            self.pending = None;
            match self.tokens_from(&body, now_ms()) {
                Ok(t) => {
                    let old = self.tokens.replace(t);
                    if let Some(o) = old {
                        if self.tokens.as_ref().is_some_and(|n| n.access != o.access) {
                            self.revoke(&o.access);
                        }
                    }
                    self.problem = Problem::None;
                }
                Err(Valid::Offline) => self.problem = Problem::Offline,
                Err(_) => self.problem = Problem::Failed,
            }
            return self.push();
        }
        let why = body["message"].as_str().filter(|s| !s.is_empty()).or_else(|| body["error"].as_str()).unwrap_or("").to_string();
        let lower = why.to_lowercase();
        if why.contains("authorization_pending") {
            if let Some(p) = self.pending.as_mut() {
                p.next_poll = Instant::now() + p.wait;
            }
        } else if why.contains("slow_down") {
            if let Some(p) = self.pending.as_mut() {
                p.wait += Duration::from_secs(5);
                p.next_poll = Instant::now() + p.wait;
            }
        } else {
            self.pending = None;
            self.problem = if why.contains("access_denied") { Problem::Denied } else if lower.contains("expired") || lower.contains("invalid device code") || lower.contains("invalid_grant") { Problem::Expired } else { Problem::Failed };
            self.push();
        }
    }

    fn sign_out(&mut self) {
        self.pending = None;
        self.stop_listening_quiet();
        let t = self.tokens.take();
        self.problem = Problem::None;
        self.scope_refused.clear();
        self.push();
        let revoked = match t {
            None => true,
            Some(t) => !self.client_id().is_empty() && self.revoke(&t.access),
        };
        let _ = self.out.send(Msg::SignedOut { revoked });
    }

    fn listen(&mut self, kinds: Vec<Kind>, names: bool) {
        self.want_kinds = kinds.clone();
        self.names = names;
        if self.tokens.is_none() || kinds.is_empty() || self.pending.is_some() {
            return self.push();
        }
        let Some(token) = self.fresh(false) else { return self.push() };
        match self.validate(&token) {
            Valid::Invalid => return self.auth_lost(),
            Valid::Ok { user_id, login, scopes } => {
                if let Some(t) = self.tokens.as_mut() {
                    t.scopes = scopes;
                    t.user_id = user_id;
                    t.login = login;
                }
            }
            Valid::Offline => {}
        }
        let granted = self.tokens.as_ref().map(|t| t.scopes.clone()).unwrap_or_default();
        let covered = covered_kinds(&kinds, &granted);
        self.scope_refused = kinds.iter().copied().filter(|k| !covered.contains(k)).collect();
        self.problem = Problem::None;
        if covered.is_empty() {
            return self.push();
        }
        let outs = self.es.start(&covered, names);
        self.drive(outs);
        self.validate_at = Some(Instant::now() + VALIDATE_EVERY);
        self.push();
    }

    fn stop_listening_quiet(&mut self) {
        let outs = self.es.stop();
        self.drive(outs);
        self.validate_at = None;
        self.scope_refused.clear();
        self.client_refused.clear();
        self.listening = Listening::Off;
    }

    fn rewards(&mut self) -> RewardsAnswer {
        let Some(t) = self.tokens.clone() else { return RewardsAnswer::No("signed-out") };
        match self.helix("GET", &format!("/channel_points/custom_rewards?broadcaster_id={}", t.user_id), None) {
            Err("signed-out") => RewardsAnswer::No("signed-out"),
            Err(_) => RewardsAnswer::No("failed"),
            Ok((403, _)) => RewardsAnswer::No("not-affiliate"),
            Ok((200, b)) => match b["data"].as_array() {
                None => RewardsAnswer::No("failed"),
                Some(list) => RewardsAnswer::Ok(list.iter().filter_map(|x| {
                    let (id, title) = (x["id"].as_str()?, x["title"].as_str()?);
                    (!id.is_empty() && !title.is_empty()).then(|| Reward { id: id.into(), title: title.chars().take(100).collect(), cost: x["cost"].as_i64().unwrap_or(0) })
                }).collect()),
            },
            Ok(_) => RewardsAnswer::No("failed"),
        }
    }

    fn set_app(&mut self, id: Option<String>) {
        let clean = id.map(|s| s.trim().to_string());
        if let Some(c) = &clean {
            if !c.is_empty() && !twitch::looks_like_client_id(c) {
                self.problem = Problem::Failed;
                return self.push();
            }
        }
        self.sign_out();
        self.own = clean.filter(|c| !c.is_empty());
        if let Some(f) = &self.own_file {
            match &self.own {
                Some(id) => {
                    let _ = std::fs::write(f, json!({"clientId": id}).to_string());
                }
                None => {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
        self.problem = Problem::None;
        self.push();
    }

    // ---------------------------------------------------------------- the line

    /// Makes every Twitch subscription the kinds need, for a new session.
    fn subscribe_session(&mut self, session: &str, kinds: &[Kind]) -> SubscribeOutcome {
        let Some(t) = self.tokens.clone() else { return SubscribeOutcome { refused: vec![], auth_lost: true, offline: false } };
        let mut refused = vec![];
        for k in kinds {
            let mut kind_refused = false;
            for s in k.info().subs {
                let body = json!({"type": s.kind, "version": s.version, "condition": k.condition(s.kind, &t.user_id), "transport": {"method": "websocket", "session_id": session}});
                match self.helix("POST", "/eventsub/subscriptions", Some(body)) {
                    Err("signed-out") => return SubscribeOutcome { refused, auth_lost: true, offline: false },
                    Err(_) => return SubscribeOutcome { refused, auth_lost: false, offline: true },
                    // 202 made it; 409 is already there (Twitch keeps one of each).
                    Ok((200 | 202 | 409, _)) => {}
                    Ok((401, _)) => return SubscribeOutcome { refused, auth_lost: true, offline: false },
                    Ok((429, _)) => return SubscribeOutcome { refused, auth_lost: false, offline: true },
                    Ok((s, _)) if s >= 500 => return SubscribeOutcome { refused, auth_lost: false, offline: true },
                    Ok(_) => kind_refused = true,
                }
            }
            if kind_refused {
                refused.push(*k);
            }
        }
        SubscribeOutcome { refused, auth_lost: false, offline: false }
    }

    /// Does what the line's state says: open a socket, close one, subscribe, tell the screen.
    fn drive(&mut self, outs: Vec<Out>) {
        let mut queue: std::collections::VecDeque<Out> = self.es.with_urls(outs).into();
        while let Some(o) = queue.pop_front() {
            let more: Vec<Out> = match o {
                Out::Open { line, url, .. } => match tungstenite::connect(url.as_str()) {
                    Ok((mut ws, _)) => {
                        set_timeout(&mut ws);
                        self.socks.insert(line, ws);
                        vec![]
                    }
                    Err(_) => self.es.lost(line),
                },
                Out::Close { line } => {
                    if let Some(mut ws) = self.socks.remove(&line) {
                        let _ = ws.close(None);
                    }
                    vec![]
                }
                Out::Subscribe { line, session, kinds } => {
                    let oc = self.subscribe_session(&session, &kinds);
                    self.es.subscribed(line, oc)
                }
                Out::Event(e) => {
                    let _ = self.out.send(Msg::Event(e));
                    if let Some(c) = &self.wake {
                        c.request_repaint();
                    }
                    vec![]
                }
                Out::State { listening, refused } => {
                    self.listening = listening;
                    self.client_refused = refused;
                    self.push();
                    vec![]
                }
                Out::AuthLost => {
                    self.auth_lost();
                    vec![]
                }
                Out::Watch { line, ms } => {
                    self.watch = Some((Instant::now() + Duration::from_millis(ms), line));
                    vec![]
                }
                Out::CancelWatch => {
                    self.watch = None;
                    vec![]
                }
                Out::Retry { ms } => {
                    self.retry = Some(Instant::now() + Duration::from_millis(ms));
                    vec![]
                }
                Out::CancelRetry => {
                    self.retry = None;
                    vec![]
                }
            };
            for m in self.es.with_urls(more).into_iter().rev() {
                queue.push_front(m);
            }
        }
    }

    fn read_lines(&mut self) {
        let lines: Vec<u64> = self.socks.keys().copied().collect();
        for line in lines {
            let mut outs = vec![];
            let mut dead = false;
            if let Some(ws) = self.socks.get_mut(&line) {
                match ws.read() {
                    Ok(Message::Text(t)) => outs = self.es.message(line, t.as_str(), now_ms()),
                    Ok(Message::Close(_)) => dead = true,
                    Ok(_) => {
                        let _ = ws.flush();
                    }
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => dead = true,
                }
            }
            if dead {
                self.socks.remove(&line);
                outs = self.es.lost(line);
            }
            if !outs.is_empty() {
                self.drive(outs);
            }
        }
    }

    fn run(&mut self, cmds: Receiver<Cmd>) {
        loop {
            // Commands first, then whatever is due.
            loop {
                match cmds.try_recv() {
                    Ok(Cmd::Shutdown) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        let outs = self.es.stop();
                        self.drive(outs);
                        return;
                    }
                    Ok(Cmd::SignIn(k)) => self.sign_in(k),
                    Ok(Cmd::CancelSignIn) => {
                        self.pending = None;
                        self.push();
                    }
                    Ok(Cmd::SignOut) => self.sign_out(),
                    Ok(Cmd::Listen { kinds, names }) => self.listen(kinds, names),
                    Ok(Cmd::Stop) => {
                        self.stop_listening_quiet();
                        self.push();
                    }
                    Ok(Cmd::Rewards) => {
                        let a = self.rewards();
                        let _ = self.out.send(Msg::Rewards(a));
                        if let Some(c) = &self.wake {
                            c.request_repaint();
                        }
                    }
                    Ok(Cmd::SetApp(id)) => self.set_app(id),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                }
            }
            self.poll_sign_in();
            if let Some((at, line)) = self.watch {
                if Instant::now() >= at {
                    self.watch = None;
                    if let Some(mut ws) = self.socks.remove(&line) {
                        let _ = ws.close(None);
                    }
                    let outs = self.es.lost(line);
                    self.drive(outs);
                }
            }
            if let Some(at) = self.retry {
                if Instant::now() >= at {
                    self.retry = None;
                    let outs = self.es.retry();
                    self.drive(outs);
                }
            }
            if let Some(at) = self.validate_at {
                if Instant::now() >= at {
                    self.validate_at = Some(Instant::now() + VALIDATE_EVERY);
                    if let Some(tk) = self.fresh(false) {
                        if self.validate(&tk) == Valid::Invalid {
                            self.auth_lost();
                        }
                    }
                }
            }
            if self.socks.is_empty() {
                std::thread::sleep(Duration::from_millis(60));
            } else {
                self.read_lines();
            }
        }
    }
}

fn set_timeout(ws: &mut Ws) {
    let d = Some(Duration::from_millis(60));
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(d);
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.get_mut().set_read_timeout(d);
        }
        _ => {}
    }
}

/// Opens Twitch's approval page, but only if it is one of Twitch's own.
pub fn approval_ok(uri: &str) -> bool {
    is_twitch_approval_address(uri)
}

#[cfg(test)]
mod tests {
    //! Against a pretend Twitch on this computer: the sign-in with a code, the permissions asked for, listening, a raid arriving, the
    //! rewards, and signing out for real. The real Twitch is not reached from here; what needs a real account is on the board.
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[derive(Default)]
    struct Seen {
        device: Vec<String>,
        token_polls: u32,
        revoked: Vec<String>,
        subs: Vec<Value>,
        helix_auth: Vec<(String, String)>,
        deny: bool,
        refuse_cheer: bool,
    }

    fn http_read(s: &mut std::net::TcpStream) -> (String, String, std::collections::HashMap<String, String>, String) {
        let mut buf = vec![];
        let mut chunk = [0u8; 2048];
        let head_end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            let n = s.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break buf.len();
            }
            buf.extend_from_slice(&chunk[..n]);
        };
        let head = String::from_utf8_lossy(&buf[..head_end.min(buf.len())]).into_owned();
        let mut lines = head.split("\r\n");
        let mut first = lines.next().unwrap_or("").split(' ');
        let (m, p) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
        let headers: std::collections::HashMap<String, String> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
        let want: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut body = buf.get(head_end + 4..).unwrap_or(&[]).to_vec();
        while body.len() < want {
            let n = s.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        (m, p, headers, String::from_utf8_lossy(&body).into_owned())
    }

    fn reply(s: &mut std::net::TcpStream, status: u16, body: &Value) {
        let b = body.to_string();
        let _ = s.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()).as_bytes());
    }

    fn fake(seen: Arc<Mutex<Seen>>) -> (Endpoints, Arc<Mutex<Option<Sender<()>>>>) {
        let http = TcpListener::bind("127.0.0.1:0").unwrap();
        let ws = TcpListener::bind("127.0.0.1:0").unwrap();
        let (hp, wp) = (http.local_addr().unwrap().port(), ws.local_addr().unwrap().port());
        let ping: Arc<Mutex<Option<Sender<()>>>> = Arc::new(Mutex::new(None));
        // The pretend EventSub: says hello, and sends a raid once somebody has subscribed.
        let (tx, rx) = channel::<()>();
        *ping.lock().unwrap() = Some(tx);
        std::thread::spawn(move || {
            for stream in ws.incoming().flatten() {
                let mut sock = tungstenite::accept(stream).unwrap();
                let stamp = "2999-01-01T00:00:00.000Z";
                let hello = json!({"metadata": {"message_id": "m0", "message_type": "session_welcome", "message_timestamp": stamp}, "payload": {"session": {"id": "S1", "keepalive_timeout_seconds": 10}}});
                sock.send(Message::text(hello.to_string())).unwrap();
                if rx.recv_timeout(Duration::from_secs(8)).is_ok() {
                    let n = json!({"metadata": {"message_id": "m1", "message_type": "notification", "message_timestamp": stamp, "subscription_type": "channel.raid"}, "payload": {"event": {"viewers": 7, "from_broadcaster_user_name": "Big Streamer", "from_broadcaster_user_id": "999"}}});
                    sock.send(Message::text(n.to_string())).unwrap();
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        let seen2 = seen.clone();
        let ping2 = ping.clone();
        std::thread::spawn(move || {
            for mut s in http.incoming().flatten() {
                let seen = seen2.clone();
                let ping = ping2.clone();
                std::thread::spawn(move || {
                    let (m, p, h, body) = http_read(&mut s);
                    let form: std::collections::HashMap<String, String> = body.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), v.replace('+', " ").replace("%3A", ":").replace("%3a", ":"))).collect();
                    let mut sn = seen.lock().unwrap();
                    match (m.as_str(), p.as_str()) {
                        ("POST", "/oauth2/device") => {
                            sn.device.push(form.get("scopes").cloned().unwrap_or_default());
                            reply(&mut s, 200, &json!({"device_code": "dc-secret", "user_code": "ABCDEFGH", "verification_uri": "https://www.twitch.tv/activate?device-code=ABCDEFGH", "expires_in": 1800, "interval": 1}));
                        }
                        ("POST", "/oauth2/token") if form.get("grant_type").map(String::as_str) == Some("urn:ietf:params:oauth:grant-type:device_code") => {
                            sn.token_polls += 1;
                            if sn.deny {
                                reply(&mut s, 400, &json!({"status": 400, "message": "access_denied"}));
                            } else if sn.token_polls < 2 {
                                reply(&mut s, 400, &json!({"status": 400, "message": "authorization_pending"}));
                            } else {
                                reply(&mut s, 200, &json!({"access_token": "at-secret", "refresh_token": "rt-secret", "expires_in": 3600}));
                            }
                        }
                        ("GET", "/oauth2/validate") => {
                            if h.get("authorization").map(String::as_str) == Some("OAuth at-secret") {
                                reply(&mut s, 200, &json!({"client_id": "x", "login": "streamer", "user_id": "42", "expires_in": 3000, "scopes": ["channel:read:redemptions", "bits:read"]}));
                            } else {
                                reply(&mut s, 401, &json!({"status": 401}));
                            }
                        }
                        ("POST", "/oauth2/revoke") => {
                            sn.revoked.push(form.get("token").cloned().unwrap_or_default());
                            reply(&mut s, 200, &json!({}));
                        }
                        ("POST", "/helix/eventsub/subscriptions") => {
                            let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                            sn.helix_auth.push((h.get("client-id").cloned().unwrap_or_default(), h.get("authorization").cloned().unwrap_or_default()));
                            let refuse = sn.refuse_cheer && v["type"] == "channel.cheer";
                            sn.subs.push(v);
                            if refuse {
                                reply(&mut s, 403, &json!({"status": 403}));
                            } else {
                                reply(&mut s, 202, &json!({"data": []}));
                                if let Some(t) = ping.lock().unwrap().as_ref() {
                                    let _ = t.send(());
                                }
                            }
                        }
                        ("GET", p) if p.starts_with("/helix/channel_points/custom_rewards") => {
                            assert!(p.contains("broadcaster_id=42"), "{p}");
                            reply(&mut s, 200, &json!({"data": [{"id": "r1", "title": "Hydrate", "cost": 100}, {"id": "", "title": "No id", "cost": 1}]}));
                        }
                        _ => reply(&mut s, 404, &json!({})),
                    }
                });
            }
        });
        (Endpoints { id: format!("http://127.0.0.1:{hp}/oauth2"), helix: format!("http://127.0.0.1:{hp}/helix"), ws: format!("ws://127.0.0.1:{wp}/ws"), client_id: "testclientid0123456789abc".into(), insecure: true }, ping)
    }

    fn wait_for(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        panic!("timed out waiting for {what}");
    }

    #[test]
    fn signing_in_listening_and_signing_out_against_a_pretend_twitch() {
        let seen = Arc::new(Mutex::new(Seen { refuse_cheer: true, ..Default::default() }));
        let (ep, _ping) = fake(seen.clone());
        let link = TwitchLink::start(ep, None, None);
        assert_eq!(link.status().state, SignState::SignedOut);
        link.send(Cmd::SignIn(vec![Kind::Redemption, Kind::Cheer, Kind::Raid]));
        wait_for("a code", 5, || link.code().is_some());
        let (code, uri, _) = link.code().unwrap();
        assert_eq!(code, "ABCDEFGH");
        assert!(approval_ok(&uri));
        assert_eq!(link.status().state, SignState::SigningIn);
        // Only the permissions the ticked kinds need, sorted, and none for a raid.
        assert_eq!(seen.lock().unwrap().device, vec!["bits:read channel:read:redemptions".to_string()]);
        wait_for("signed in", 10, || link.status().state == SignState::SignedIn);
        let st = link.status();
        assert_eq!(st.login, "streamer");
        assert!(link.code().is_none(), "the code is dropped once it is used");
        assert!(!st.can_save);
        link.send(Cmd::Listen { kinds: vec![Kind::Cheer, Kind::Raid], names: true });
        wait_for("listening", 10, || link.status().listening == Listening::Listening);
        let ev = loop {
            match link.rx.recv_timeout(Duration::from_secs(5)).expect("a raid") {
                Msg::Event(e) => break e,
                _ => continue,
            }
        };
        assert_eq!(ev, Event::Raid { viewers: 7, name: Some("Big Streamer".into()) });
        {
            let sn = seen.lock().unwrap();
            // One subscription for each kind, with the streamer's own id, and the token only ever in the header Twitch asks for.
            let types: Vec<&str> = sn.subs.iter().map(|s| s["type"].as_str().unwrap()).collect();
            assert!(types.contains(&"channel.cheer") && types.contains(&"channel.raid"), "{types:?}");
            let raid = sn.subs.iter().find(|s| s["type"] == "channel.raid").unwrap();
            assert_eq!(raid["condition"]["to_broadcaster_user_id"], "42");
            assert_eq!(raid["transport"], json!({"method": "websocket", "session_id": "S1"}));
            assert!(sn.helix_auth.iter().all(|(c, a)| c == "testclientid0123456789abc" && a == "Bearer at-secret"));
        }
        // Twitch refused the cheers: it says so, and carries on listening for the rest.
        wait_for("the refusal", 5, || link.status().refused.contains(&Kind::Cheer));
        assert_eq!(link.status().listening, Listening::Listening);
        link.send(Cmd::Rewards);
        let r = loop {
            match link.rx.recv_timeout(Duration::from_secs(5)).expect("rewards") {
                Msg::Rewards(r) => break r,
                _ => continue,
            }
        };
        assert_eq!(r, RewardsAnswer::Ok(vec![Reward { id: "r1".into(), title: "Hydrate".into(), cost: 100 }]));
        link.send(Cmd::SignOut);
        let revoked = loop {
            match link.rx.recv_timeout(Duration::from_secs(5)).expect("signed out") {
                Msg::SignedOut { revoked } => break revoked,
                _ => continue,
            }
        };
        assert!(revoked);
        assert_eq!(seen.lock().unwrap().revoked, vec!["at-secret".to_string()]);
        let st = link.status();
        assert_eq!((st.state, st.listening, st.login.as_str()), (SignState::SignedOut, Listening::Off, ""));
    }

    #[test]
    fn a_refused_code_says_so() {
        let seen = Arc::new(Mutex::new(Seen { deny: true, ..Default::default() }));
        let (ep, _ping) = fake(seen);
        let link = TwitchLink::start(ep, None, None);
        link.send(Cmd::SignIn(vec![Kind::Raid]));
        wait_for("a code", 5, || link.code().is_some());
        wait_for("the refusal", 10, || link.status().problem == Problem::Denied);
        assert_eq!(link.status().state, SignState::SignedOut);
    }

    #[test]
    fn a_client_id_that_is_not_one_is_not_taken() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (ep, _ping) = fake(seen);
        let link = TwitchLink::start(ep, None, None);
        link.send(Cmd::SetApp(Some("not an id".into())));
        wait_for("the problem", 5, || link.status().problem == Problem::Failed);
        assert_eq!(link.status().app, AppKind::BuiltIn);
    }
}
