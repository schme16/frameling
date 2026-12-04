//! Going live with OBS, the connection side (`src/streamsafe/obsLink.ts`, `src/main/obsSession.ts`, `src/main/obs.ts`): one connection to
//! OBS's WebSocket server (obs-websocket 5.x, built into OBS 28 and newer), watching only the streaming and recording switches. It reads
//! nothing else from OBS and sends nothing but the password's challenge answer. The rules (which state follows which event, what to do
//! about it, how long to wait) are `fl_stream::obs`, held to today's TypeScript; this runs them.
//!
//! - `Line` is the connection, on a worker thread of its own, so a slow or missing OBS never holds up the window.
//! - `Ctl` is the controller on the screen's side: it follows the preferences (the switch, the address), keeps the quiet retry timer, and
//!   says what to do about Stream-safe. It does nothing itself outside this file: what it wants (switch Stream-safe, say a line, ask the
//!   "turn it off again?" question) comes back from `frame` as `Wants`, and whoever drives it does that.
//!
//! THE PASSWORD NEVER LEAVES THIS FILE. It is kept in memory only, so it lasts until Frameling closes (the way today's does on a computer
//! with no key store; native has no key store yet). It is never written to the preferences, a file or the log, and `Secret` prints as dots.
//! Off until switched on, and OBS not running is the ordinary case: a failed try is a quiet state with a quiet retry, never a message.

use fl_stream::obs::{self, Action, Event, Failure, Incoming, Link, OutKind, START, State};
use std::cell::RefCell;
use std::net::{TcpStream, ToSocketAddrs};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};

/// What the person is told, in the order they come up.
pub const SAID_CONNECTED: &str = "Connected to OBS. Stream-safe turns on by itself when you start streaming or recording.";
pub const SAID_STREAM_ON: &str = "OBS started streaming, so Stream-safe is on. File paths, names and keys show as stand-ins.";
pub const SAID_RECORD_ON: &str = "OBS started recording, so Stream-safe is on. File paths, names and keys show as stand-ins.";
pub const SAID_OFF: &str = "OBS stopped, so Stream-safe is off again.";

/// How long OBS gets to say hello and accept us before it counts as not being there.
pub const CONNECT_MS: u64 = 4000;

/// The answer to a password question. Prints as dots, so it can't end up in a log by accident.
#[derive(Clone, Default)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "Secret(none)" } else { "Secret(..)" })
    }
}

// ------------------------------------------------------------------------------------------------ the line

#[derive(Debug)]
enum Cmd {
    Connect { epoch: u64, host: String, port: u32, url: String, password: Secret, timeout: Duration },
    Disconnect,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Connected { epoch: u64, streaming: bool, recording: bool },
    Failed { epoch: u64, why: Failure },
    /// OBS went away, or the line dropped.
    Closed { epoch: u64 },
    Output { epoch: u64, kind: OutKind, active: bool },
}

/// The connection and the thread that holds it.
pub struct Line {
    tx: Sender<Cmd>,
    rx: Receiver<Msg>,
}

impl Line {
    pub fn start(wake: Option<egui::Context>) -> Line {
        let (tx, cmds) = channel();
        let (out, rx) = channel();
        std::thread::spawn(move || Worker { cmds, out, wake, session: None }.run());
        Line { tx, rx }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
    }
}

type Ws = WebSocket<TcpStream>;

struct Session {
    epoch: u64,
    ws: Ws,
}

struct Worker {
    cmds: Receiver<Cmd>,
    out: Sender<Msg>,
    wake: Option<egui::Context>,
    session: Option<Session>,
}

fn to_failure(e: &tungstenite::Error) -> Failure {
    let _ = e;
    Failure::Unreachable
}

/// Reads one text message, waiting no longer than `until`. `Ok(None)` is nothing yet; a close says why.
fn read_text(ws: &mut Ws, until: Instant) -> Result<Option<String>, Failure> {
    let left = until.saturating_duration_since(Instant::now()).max(Duration::from_millis(5));
    let _ = ws.get_mut().set_read_timeout(Some(left));
    match ws.read() {
        Ok(Message::Text(t)) => Ok(Some(t.as_str().to_string())),
        Ok(Message::Close(frame)) => {
            let (code, why) = frame.map(|f| (Some(u16::from(f.code) as f64), f.reason.to_string())).unwrap_or((None, String::new()));
            Err(obs::classify_failure(code, &why))
        }
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
            if Instant::now() >= until { Err(Failure::Unreachable) } else { Ok(None) }
        }
        Err(e) => Err(to_failure(&e)),
    }
}

fn send_json(ws: &mut Ws, v: &serde_json::Value) -> Result<(), Failure> {
    ws.send(Message::text(v.to_string())).map_err(|e| to_failure(&e))
}

/// Opens the line, says hello, and asks whether OBS is streaming or recording. What arrives meanwhile is kept for after.
fn open(host: &str, port: u32, url: &str, password: &Secret, timeout: Duration) -> Result<(Ws, bool, bool, Vec<(OutKind, bool)>), Failure> {
    let until = Instant::now() + timeout;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let addrs = (bare, port as u16).to_socket_addrs().map_err(|_| Failure::Unreachable)?;
    let mut stream = None;
    for a in addrs {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        if let Ok(s) = TcpStream::connect_timeout(&a, left) {
            stream = Some(s);
            break;
        }
    }
    let stream = stream.ok_or(Failure::Unreachable)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut req = url.into_client_request().map_err(|_| Failure::Address)?;
    req.headers_mut().insert("Sec-WebSocket-Protocol", tungstenite::http::HeaderValue::from_static(obs::SUBPROTOCOL));
    let (mut ws, _) = tungstenite::client(req, stream).map_err(|_| Failure::Unreachable)?;
    let mut early = vec![];
    // Hello, then Identify, then Identified.
    let mut identified = false;
    while !identified {
        let Some(text) = read_text(&mut ws, until)? else { continue };
        match obs::parse(&text) {
            Incoming::Hello { rpc_version, auth } => {
                let msg = obs::identify(&rpc_version, auth.as_ref().map(|(s, c)| (s.as_str(), c.as_str())), &password.0);
                send_json(&mut ws, &msg)?;
            }
            Incoming::Identified => identified = true,
            _ => {}
        }
    }
    send_json(&mut ws, &obs::request("1", obs::GET_STREAM))?;
    send_json(&mut ws, &obs::request("2", obs::GET_RECORD))?;
    let (mut streaming, mut recording) = (None, None);
    let until = Instant::now() + timeout;
    while streaming.is_none() || recording.is_none() {
        let Some(text) = read_text(&mut ws, until)? else { continue };
        match obs::parse(&text) {
            Incoming::Response { id, ok, active } => {
                if !ok {
                    return Err(Failure::Unreachable);
                }
                if id == "1" { streaming = Some(active) } else if id == "2" { recording = Some(active) }
            }
            Incoming::Output { kind, active: Some(a) } => early.push((kind, a)),
            _ => {}
        }
    }
    let _ = ws.get_mut().set_read_timeout(Some(Duration::from_millis(80)));
    Ok((ws, streaming.unwrap_or(false), recording.unwrap_or(false), early))
}

impl Worker {
    fn say(&self, m: Msg) {
        let _ = self.out.send(m);
        if let Some(c) = &self.wake {
            c.request_repaint();
        }
    }

    fn hang_up(&mut self) {
        if let Some(mut s) = self.session.take() {
            let _ = s.ws.close(None);
            let _ = s.ws.flush();
        }
    }

    /// Returns false when asked to stop for good.
    fn command(&mut self, c: Cmd) -> bool {
        match c {
            Cmd::Shutdown => {
                self.hang_up();
                return false;
            }
            Cmd::Disconnect => self.hang_up(),
            Cmd::Connect { epoch, host, port, url, password, timeout } => {
                self.hang_up();
                match open(&host, port, &url, &password, timeout) {
                    Ok((ws, streaming, recording, early)) => {
                        self.session = Some(Session { epoch, ws });
                        self.say(Msg::Connected { epoch, streaming, recording });
                        for (kind, active) in early {
                            self.say(Msg::Output { epoch, kind, active });
                        }
                    }
                    Err(why) => self.say(Msg::Failed { epoch, why }),
                }
            }
        }
        true
    }

    fn run(mut self) {
        loop {
            loop {
                match self.cmds.try_recv() {
                    Ok(c) => {
                        if !self.command(c) {
                            return;
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.hang_up();
                        return;
                    }
                }
            }
            let Some(s) = self.session.as_mut() else {
                match self.cmds.recv_timeout(Duration::from_millis(200)) {
                    Ok(c) => {
                        if !self.command(c) {
                            return;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                continue;
            };
            let epoch = s.epoch;
            match s.ws.read() {
                Ok(Message::Text(t)) => {
                    if let Incoming::Output { kind, active: Some(active) } = obs::parse(t.as_str()) {
                        self.say(Msg::Output { epoch, kind, active });
                    }
                }
                Ok(Message::Close(_)) => {
                    self.session = None;
                    self.say(Msg::Closed { epoch });
                }
                Ok(_) => {
                    let _ = s.ws.flush();
                }
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => {
                    self.session = None;
                    self.say(Msg::Closed { epoch });
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ the controller

/// What the controller reads from the rest of the app each frame.
#[derive(Clone, Debug)]
pub struct Inputs {
    /// The "Going live with OBS" switch.
    pub link_on: bool,
    pub address: String,
    /// Stream-safe is on right now.
    pub safe: bool,
}

/// What the controller wants done, for whoever drives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wants {
    /// Switch Stream-safe on or off.
    pub set_safe: Option<bool>,
    /// A short friendly line for the person.
    pub say: Vec<&'static str>,
    /// OBS stopped after Frameling switched Stream-safe on: ask whether to turn it off again, then call `answered`.
    pub offer_off: bool,
}

/// Where the settings page keeps what is being typed.
#[derive(Default)]
pub struct Typing {
    pub address: Option<String>,
    pub password: String,
    pub changing: bool,
}

pub struct Ctl {
    line: Line,
    pub state: State,
    epoch: u64,
    retry_at: Option<Instant>,
    quiet: bool,
    password: Secret,
    started: bool,
    linked: bool,
    address: String,
    last: Option<Inputs>,
    /// The mirror of the switch, for commands and the pill (set each frame).
    pub link_pref: bool,
    pub want_link: Option<bool>,
    pub typing: Typing,
    wants: Wants,
    answers: Rc<RefCell<Vec<bool>>>,
    queue: Vec<Event>,
}

impl Ctl {
    pub fn new(wake: Option<egui::Context>) -> Ctl {
        Ctl::over(Line::start(wake))
    }

    fn over(line: Line) -> Ctl {
        Ctl { line, state: START, epoch: 0, retry_at: None, quiet: true, password: Secret::default(), started: false, linked: false, address: String::new(), last: None, link_pref: false, want_link: None, typing: Typing::default(), wants: Wants::default(), answers: Rc::new(RefCell::new(vec![])), queue: vec![] }
    }

    /// Where the person's answer to "turn it off again?" is dropped.
    pub fn mailbox(&self) -> Rc<RefCell<Vec<bool>>> {
        self.answers.clone()
    }

    pub fn has_password(&self) -> bool {
        !self.password.is_empty()
    }

    /// True while OBS says it is streaming or recording, and only then: it is what Reviewers' names and the pill go by.
    pub fn on_air(&self) -> bool {
        self.state.link == Link::Connected && obs::is_live(&self.state)
    }

    /// Looks for OBS right now (the button, the command), instead of waiting for the next quiet try.
    pub fn look_now(&mut self) {
        self.quiet = false;
        self.dispatch(Event::Retry);
    }

    /// Hands over the password (None forgets it), then looks again. It never goes anywhere but the conversation with OBS.
    pub fn set_password(&mut self, password: Option<&str>) {
        self.password = Secret::new(password.unwrap_or(""));
        self.quiet = false;
        self.dispatch(Event::Retry);
    }

    fn dispatch(&mut self, ev: Event) {
        let mut pending = vec![ev];
        while !pending.is_empty() {
            let ev = pending.remove(0);
            let out = obs::obs_step(&self.state, &ev);
            self.state = out.state;
            for a in out.actions {
                self.run(a);
            }
            pending.append(&mut self.queue);
        }
    }

    fn run(&mut self, a: Action) {
        match a {
            Action::Connect => {
                self.epoch += 1;
                match obs::parse_address(&self.address) {
                    // A bad address is a plain event, a moment later.
                    Err(_) => self.queue.push(Event::Failed(Failure::Address)),
                    Ok(addr) => {
                        let _ = self.line.tx.send(Cmd::Connect { epoch: self.epoch, host: addr.host, port: addr.port, url: addr.url, password: self.password.clone(), timeout: Duration::from_millis(CONNECT_MS) });
                    }
                }
            }
            Action::Disconnect => {
                self.epoch += 1;
                let _ = self.line.tx.send(Cmd::Disconnect);
            }
            Action::CancelRetry => self.retry_at = None,
            Action::RetryIn(ms) => self.retry_at = Some(Instant::now() + Duration::from_millis(ms)),
            Action::SafeOn => {
                self.wants.set_safe = Some(true);
                self.wants.say.push(if self.state.recording && !self.state.streaming { SAID_RECORD_ON } else { SAID_STREAM_ON });
            }
            Action::OfferOff => self.wants.offer_off = true,
        }
    }

    /// Runs once a frame: follows the switch, the address and Stream-safe, hears the line, and keeps the quiet retry.
    pub fn frame(&mut self, inp: &Inputs, now: Instant) -> Wants {
        self.address = inp.address.clone();
        if !self.started {
            self.started = true;
            self.state.safe = inp.safe;
            // It was already on when Frameling opened: no "Connected" line.
            if inp.link_on {
                self.quiet = true;
                self.linked = true;
                self.dispatch(Event::Enable);
            }
        } else {
            let toggled = inp.link_on != self.linked;
            if toggled {
                self.linked = inp.link_on;
                if inp.link_on {
                    self.quiet = false;
                    self.dispatch(Event::Enable);
                } else {
                    self.dispatch(Event::Disable);
                }
            }
            if !toggled && self.last.as_ref().is_some_and(|l| l.address != inp.address) && self.state.link != Link::Off {
                self.dispatch(Event::Disable);
                self.dispatch(Event::Enable);
            }
            if inp.safe != self.state.safe {
                self.dispatch(Event::Safe(inp.safe));
            }
        }
        self.last = Some(inp.clone());
        while let Ok(m) = self.line.rx.try_recv() {
            self.heard(m);
        }
        if self.retry_at.is_some_and(|t| now >= t) {
            self.retry_at = None;
            self.quiet = true;
            self.dispatch(Event::Retry);
        }
        let answers: Vec<bool> = self.answers.borrow_mut().drain(..).collect();
        for turn_off in answers {
            // Going live again while the question was open, or Stream-safe already switched off: nothing to do.
            if turn_off && !obs::is_live(&self.state) && self.state.safe {
                self.wants.set_safe = Some(false);
                self.wants.say.push(SAID_OFF);
            }
        }
        std::mem::take(&mut self.wants)
    }

    /// When the next quiet try is due, so the screen can wake for it.
    pub fn next_wake(&self) -> Option<Instant> {
        self.retry_at
    }

    fn heard(&mut self, m: Msg) {
        match m {
            Msg::Connected { epoch, streaming, recording } if epoch == self.epoch && self.state.link == Link::Connecting => {
                let loud = !self.quiet;
                self.dispatch(Event::Connected { streaming, recording });
                if loud && self.state.link == Link::Connected && !obs::is_live(&self.state) {
                    self.wants.say.push(SAID_CONNECTED);
                }
            }
            Msg::Failed { epoch, why } if epoch == self.epoch => self.dispatch(Event::Failed(why)),
            Msg::Closed { epoch } if epoch == self.epoch => self.dispatch(Event::Closed),
            Msg::Output { epoch, kind, active } if epoch == self.epoch => self.dispatch(Event::Output { kind, active }),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tungstenite::handshake::server::{Request, Response};

    /// A pretend OBS on a real local socket. It speaks obs-websocket's side: Hello, Identify (checked against the password, if one is
    /// wanted), Identified, answers to the two status questions, and whatever the test pushes.
    struct Fake {
        port: u16,
        password: Arc<Mutex<Option<String>>>,
        streaming: Arc<AtomicBool>,
        recording: Arc<AtomicBool>,
        push: Sender<Option<serde_json::Value>>,
        seen: Arc<Mutex<Vec<serde_json::Value>>>,
        connections: Arc<AtomicUsize>,
        stop: Arc<AtomicBool>,
    }

    impl Fake {
        fn start(port: Option<u16>, password: Option<&str>) -> Fake {
            let listener = TcpListener::bind(("127.0.0.1", port.unwrap_or(0))).unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let (push, pushes) = channel::<Option<serde_json::Value>>();
            let f = Fake { port, password: Arc::new(Mutex::new(password.map(String::from))), streaming: Arc::new(AtomicBool::new(false)), recording: Arc::new(AtomicBool::new(false)), push, seen: Arc::new(Mutex::new(vec![])), connections: Arc::new(AtomicUsize::new(0)), stop: Arc::new(AtomicBool::new(false)) };
            let (pw, st, rc, seen, conns, stop) = (f.password.clone(), f.streaming.clone(), f.recording.clone(), f.seen.clone(), f.connections.clone(), f.stop.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let Ok((sock, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    };
                    sock.set_nonblocking(false).unwrap();
                    conns.fetch_add(1, Ordering::SeqCst);
                    let cb = |req: &Request, mut resp: Response| -> Result<Response, tungstenite::handshake::server::ErrorResponse> {
                        if req.headers().get("Sec-WebSocket-Protocol").and_then(|v| v.to_str().ok()) == Some(obs::SUBPROTOCOL) {
                            resp.headers_mut().insert("Sec-WebSocket-Protocol", tungstenite::http::HeaderValue::from_static(obs::SUBPROTOCOL));
                        }
                        Ok(resp)
                    };
                    let Ok(mut ws) = tungstenite::accept_hdr(sock, cb) else { continue };
                    let wanted = pw.lock().unwrap().clone();
                    let (salt, challenge) = ("lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=");
                    let mut hello = serde_json::json!({"op": 0, "d": {"obsWebSocketVersion": "5.5.4", "rpcVersion": 1}});
                    if wanted.is_some() {
                        hello["d"]["authentication"] = serde_json::json!({"challenge": challenge, "salt": salt});
                    }
                    let _ = ws.send(Message::text(hello.to_string()));
                    ws.get_mut().set_read_timeout(Some(Duration::from_millis(20))).unwrap();
                    'conn: while !stop.load(Ordering::SeqCst) {
                        // Whatever the test wants pushed (None hangs up).
                        while let Ok(p) = pushes.try_recv() {
                            match p {
                                Some(v) => {
                                    let _ = ws.send(Message::text(v.to_string()));
                                }
                                None => {
                                    let _ = ws.close(None);
                                    let _ = ws.flush();
                                    break 'conn;
                                }
                            }
                        }
                        match ws.read() {
                            Ok(Message::Text(t)) => {
                                let m: serde_json::Value = serde_json::from_str(t.as_str()).unwrap();
                                seen.lock().unwrap().push(m.clone());
                                if m["op"] == 1 {
                                    if let Some(p) = &wanted {
                                        let want = obs::auth_string(salt, challenge, p);
                                        if m["d"]["authentication"] != want {
                                            let _ = ws.close(Some(tungstenite::protocol::CloseFrame { code: 4009.into(), reason: "Authentication failed.".into() }));
                                            let _ = ws.flush();
                                            break 'conn;
                                        }
                                    }
                                    let _ = ws.send(Message::text(serde_json::json!({"op": 2, "d": {"negotiatedRpcVersion": 1}}).to_string()));
                                } else if m["op"] == 6 {
                                    let stream = m["d"]["requestType"] == obs::GET_STREAM;
                                    let on = if stream { st.load(Ordering::SeqCst) } else { rc.load(Ordering::SeqCst) };
                                    let r = serde_json::json!({"op": 7, "d": {"requestType": m["d"]["requestType"], "requestId": m["d"]["requestId"], "requestStatus": {"result": true, "code": 100}, "responseData": {"outputActive": on}}});
                                    let _ = ws.send(Message::text(r.to_string()));
                                }
                            }
                            Ok(Message::Close(_)) => break,
                            Ok(_) => {}
                            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                            Err(_) => break,
                        }
                    }
                }
            });
            f
        }

        fn event(&self, kind: &str, state: &str, active: bool) {
            let _ = self.push.send(Some(serde_json::json!({"op": 5, "d": {"eventType": kind, "eventIntent": 64, "eventData": {"outputActive": active, "outputState": state}}})));
        }

        fn hang_up(&self) {
            let _ = self.push.send(None);
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn inputs(port: u16, link_on: bool, safe: bool) -> Inputs {
        Inputs { link_on, address: format!("127.0.0.1:{port}"), safe }
    }

    /// Runs frames until `done` says so (or gives up after a few seconds), collecting what was wanted.
    fn until(c: &mut Ctl, inp: &mut Inputs, what: &str, done: impl Fn(&Ctl) -> bool) -> Wants {
        let mut all = Wants::default();
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let w = c.frame(inp, Instant::now());
            if let Some(s) = w.set_safe {
                inp.safe = s;
                all.set_safe = Some(s);
            }
            all.say.extend(w.say);
            all.offer_off |= w.offer_off;
            if done(c) {
                return all;
            }
            assert!(Instant::now() < end, "gave up waiting for {what} (state {:?})", c.state);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn it_connects_without_a_password_and_follows_streaming_and_a_dropped_line() {
        let obs = Fake::start(None, None);
        let mut c = Ctl::new(None);
        let mut inp = inputs(obs.port, true, false);
        // On when Frameling opened: quiet.
        let w = until(&mut c, &mut inp, "connected", |c| c.state.link == Link::Connected);
        assert!(w.say.is_empty(), "a start-up connection says nothing: {:?}", w.say);
        assert!(!c.on_air());
        // The Identify and the two questions went out exactly as today's client sends them.
        let seen = obs.seen.lock().unwrap().clone();
        assert_eq!(seen[0], serde_json::json!({"op": 1, "d": {"rpcVersion": 1, "eventSubscriptions": 64}}));
        assert_eq!(seen[1]["d"]["requestType"], "GetStreamStatus");
        assert_eq!(seen[2]["d"]["requestType"], "GetRecordStatus");
        drop(seen);
        // Starting to stream: on air, Stream-safe goes on, and it says so.
        obs.event("StreamStateChanged", "OBS_WEBSOCKET_OUTPUT_STARTING", true);
        let w = until(&mut c, &mut inp, "on air", |c| c.on_air());
        assert_eq!(w.set_safe, Some(true));
        assert_eq!(w.say, vec![SAID_STREAM_ON]);
        // Stopping changes nothing yet; Stopped asks whether to turn it off again.
        obs.event("StreamStateChanged", "OBS_WEBSOCKET_OUTPUT_STOPPING", true);
        obs.event("StreamStateChanged", "OBS_WEBSOCKET_OUTPUT_STOPPED", false);
        let w = until(&mut c, &mut inp, "off air", |c| !c.on_air());
        assert!(w.offer_off);
        // The answer, "turn it off", puts Stream-safe back.
        c.mailbox().borrow_mut().push(true);
        let w = until(&mut c, &mut inp, "answer", |_| true);
        assert_eq!(w.set_safe, Some(false));
        assert_eq!(w.say, vec![SAID_OFF]);
        // Going live in OBS and then OBS vanishing: the line drops, the state is quiet again and a retry is waiting.
        obs.event("RecordStateChanged", "OBS_WEBSOCKET_OUTPUT_STARTED", true);
        until(&mut c, &mut inp, "recording", |c| c.on_air());
        obs.hang_up();
        until(&mut c, &mut inp, "the line dropped", |c| c.state.link == Link::Waiting);
        assert!(!c.on_air());
        assert!(c.next_wake().is_some(), "a quiet retry is waiting");
    }

    #[test]
    fn a_dropped_line_is_found_again_when_obs_comes_back() {
        let obs = Fake::start(None, None);
        let port = obs.port;
        let mut c = Ctl::new(None);
        let mut inp = inputs(port, true, false);
        until(&mut c, &mut inp, "connected", |c| c.state.link == Link::Connected);
        obs.hang_up();
        until(&mut c, &mut inp, "waiting", |c| c.state.link == Link::Waiting);
        // The wait is the rulebook's first one, 3 seconds; skip ahead rather than sit through it.
        let due = c.next_wake().unwrap();
        assert!(due > Instant::now() + Duration::from_millis(2000) && due < Instant::now() + Duration::from_millis(3100));
        let w = c.frame(&inp, due + Duration::from_millis(1));
        assert!(w.say.is_empty(), "the quiet retry says nothing");
        until(&mut c, &mut inp, "connected again", |c| c.state.link == Link::Connected);
        assert!(obs.connections.load(Ordering::SeqCst) >= 2);
    }

    #[test]
    fn there_is_no_obs_at_first_and_the_look_now_button_finds_it() {
        // Nothing listens on this port yet.
        let probe = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let mut c = Ctl::new(None);
        let mut inp = inputs(port, true, false);
        until(&mut c, &mut inp, "waiting", |c| c.state.link == Link::Waiting);
        let obs = Fake::start(Some(port), None);
        c.look_now();
        let w = until(&mut c, &mut inp, "connected", |c| c.state.link == Link::Connected);
        assert_eq!(w.say, vec![SAID_CONNECTED], "pressing the button says when it worked");
        drop(obs);
    }

    #[test]
    fn a_password_is_asked_for_and_then_used_and_never_shown() {
        let obs = Fake::start(None, Some("supersecretpassword"));
        let mut c = Ctl::new(None);
        let mut inp = inputs(obs.port, true, false);
        // None given: OBS closes with 4009 and Frameling waits for the person.
        until(&mut c, &mut inp, "asking for the password", |c| c.state.link == Link::Password);
        assert!(c.next_wake().is_none(), "nothing will fix a password by itself");
        // A wrong one: still asking.
        c.set_password(Some("nope"));
        until(&mut c, &mut inp, "asking again", |c| c.state.link == Link::Password && c.has_password());
        // The right one.
        c.set_password(Some("supersecretpassword"));
        until(&mut c, &mut inp, "connected", |c| c.state.link == Link::Connected);
        // What went over the wire was the answer to the challenge, not the password.
        let seen = obs.seen.lock().unwrap().clone();
        let last = seen.iter().filter(|m| m["op"] == 1).next_back().unwrap();
        assert_eq!(last["d"]["authentication"], obs::auth_string("lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=", "supersecretpassword"));
        assert!(!seen.iter().any(|m| m.to_string().contains("supersecretpassword")));
        // It prints as dots.
        assert_eq!(format!("{:?}", Secret::new("supersecretpassword")), "Secret(..)");
        // Forgetting it: the next try is turned away again.
        c.set_password(None);
        assert!(!c.has_password());
    }

    #[test]
    fn already_on_air_when_frameling_arrives_turns_stream_safe_on() {
        let obs = Fake::start(None, None);
        obs.streaming.store(true, Ordering::SeqCst);
        let mut c = Ctl::new(None);
        let mut inp = inputs(obs.port, true, false);
        let w = until(&mut c, &mut inp, "connected and on air", |c| c.on_air());
        assert_eq!(w.set_safe, Some(true));
        // Stream-safe was already on: nothing to switch, and nothing to offer afterwards.
        let obs2 = Fake::start(None, None);
        obs2.recording.store(true, Ordering::SeqCst);
        let mut c2 = Ctl::new(None);
        let mut inp2 = inputs(obs2.port, true, true);
        let w = until(&mut c2, &mut inp2, "on air", |c| c.on_air());
        assert_eq!(w.set_safe, None);
        obs2.event("RecordStateChanged", "OBS_WEBSOCKET_OUTPUT_STOPPED", false);
        let w = until(&mut c2, &mut inp2, "off air", |c| !c.on_air());
        assert!(!w.offer_off, "it was already on, so it is not Frameling's to offer back");
    }

    #[test]
    fn switching_it_off_hangs_up_and_a_new_address_is_looked_at_again() {
        let obs = Fake::start(None, None);
        let mut c = Ctl::new(None);
        let mut inp = inputs(obs.port, true, false);
        until(&mut c, &mut inp, "connected", |c| c.state.link == Link::Connected);
        inp.link_on = false;
        until(&mut c, &mut inp, "off", |c| c.state.link == Link::Off);
        assert!(!c.on_air());
        // A bad address needs the person, not a retry.
        inp.link_on = true;
        inp.address = "example.com".into();
        until(&mut c, &mut inp, "the address wait", |c| c.state.link == Link::Address);
        assert!(c.next_wake().is_none());
        // Fixing the address is enough: it looks again at once.
        inp.address = format!("127.0.0.1:{}", obs.port);
        until(&mut c, &mut inp, "connected", |c| c.state.link == Link::Connected);
    }
}
