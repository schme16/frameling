//! The actions door and the stream overlay, the desktop side (`src/main/actionsDoor.ts`, `overlayHub.ts`): a small web server on
//! 127.0.0.1 and nothing else (never a public address), the key the door needs, the token the overlay needs, and the bridge to the app,
//! where the gate lives. The rules for a request are `fl_stream::door` and `fl_stream::overlay`. A door request is handed to the app as
//! a job and the answer waited for (a few seconds, then "not ready"); an overlay request is answered here, from what the app last pushed.
//!
//! Files, both in the settings folder:
//!   stream-door-key.txt        the key, readable by this user only. Kept so tools you set up keep working after a restart.
//!   stream-door.json           { app, address, port, pid }: written while the door is open, removed when it closes, so a script on
//!                              this computer can find the port if it had to move. It never holds the key.
//!   stream-overlay-token.txt   the overlay's token, the same way. Not the door key, and it opens nothing but the overlay.

use fl_stream::door::{self, Ask, ASK_TIMEOUT_MS, DOOR_PORT_TRIES, DEFAULT_DOOR_PORT, MAX_BODY};
use fl_stream::overlay::{self, Asset, State as OverlayState};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const KEY_FILE: &str = "stream-door-key.txt";
pub const FOUND_FILE: &str = "stream-door.json";
pub const TOKEN_FILE: &str = "stream-overlay-token.txt";

fn random_url_safe(n: usize) -> String {
    let mut b = vec![0u8; n];
    if getrandom::getrandom(&mut b).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(7);
        for (i, x) in b.iter_mut().enumerate() {
            *x = ((t >> (i % 16)) as u8).wrapping_mul(31).wrapping_add(i as u8);
        }
    }
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    b.iter().map(|x| A[(*x as usize) % 64] as char).collect()
}

/// A new key: long enough to be unguessable, and safe to paste into a header.
pub fn make_key() -> String {
    format!("fld_{}", random_url_safe(32))
}

pub fn make_token() -> String {
    format!("ov_{}", random_url_safe(24))
}

fn key_ok(k: &str) -> bool {
    k.strip_prefix("fld_").is_some_and(|r| r.len() >= 20 && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

fn token_ok(k: &str) -> bool {
    k.strip_prefix("ov_").is_some_and(|r| r.len() >= 20 && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

fn write_secret(path: &Path, text: &str) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(path, format!("{text}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

/// The text kept in `dir/file`, made (and written, readable by this user only) the first time.
fn read_or_make(dir: &Path, file: &str, ok: fn(&str) -> bool, make: fn() -> String) -> String {
    if let Ok(t) = std::fs::read_to_string(dir.join(file)) {
        if ok(t.trim()) {
            return t.trim().to_string();
        }
    }
    let k = make();
    write_secret(&dir.join(file), &k);
    k
}

/// What the settings screen needs to know. Never the key.
#[derive(Clone, Debug, PartialEq)]
pub struct DoorStatus {
    pub running: bool,
    pub port: u16,
    pub address: String,
    /// The wanted port was busy and the next free one was used instead.
    pub moved: bool,
    /// Why it is not running, when it was asked to and could not: "port-busy" or "failed".
    pub problem: &'static str,
}

impl DoorStatus {
    pub fn closed(port: u16, problem: &'static str) -> DoorStatus {
        DoorStatus { running: false, port, address: String::new(), moved: false, problem }
    }
}

/// A door request waiting for the app.
pub struct Job {
    pub ask: Ask,
    pub reply: Sender<Option<Value>>,
}

struct Shared {
    key: Mutex<String>,
    token: Mutex<String>,
    overlay_on: AtomicBool,
    latest: Mutex<Option<(OverlayState, f64)>>,
    assets: Mutex<BTreeMap<String, (&'static str, Vec<u8>)>>,
    jobs: Mutex<Sender<Job>>,
    wake: Mutex<Option<egui::Context>>,
}

pub struct Server {
    dir: PathBuf,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    status: DoorStatus,
    pub jobs: Receiver<Job>,
    private_words: Vec<String>,
}

struct SharedDeps(Arc<Shared>);

impl overlay::Deps for SharedDeps {
    fn token(&self) -> String {
        self.0.token.lock().map(|t| t.clone()).unwrap_or_default()
    }
    fn enabled(&self) -> bool {
        self.0.overlay_on.load(Ordering::Relaxed)
    }
    fn latest(&self) -> Option<(OverlayState, f64)> {
        self.0.latest.lock().ok().and_then(|l| l.clone())
    }
    fn asset(&self, name: &str) -> Option<Asset> {
        self.0.assets.lock().ok().and_then(|a| a.get(name).map(|(k, d)| Asset { kind: k, data: d.clone() }))
    }
    fn now(&self) -> f64 {
        now_ms()
    }
}

struct SharedDoor<'a>(&'a Shared);

impl door::DoorDeps for SharedDoor<'_> {
    fn key(&self) -> String {
        self.0.key.lock().map(|k| k.clone()).unwrap_or_default()
    }
    fn ask(&mut self, op: Ask) -> Option<Value> {
        let (tx, rx) = channel();
        let sent = self.0.jobs.lock().ok().is_some_and(|j| j.send(Job { ask: op, reply: tx }).is_ok());
        if !sent {
            return None;
        }
        if let Ok(w) = self.0.wake.lock() {
            if let Some(c) = w.as_ref() {
                c.request_repaint();
            }
        }
        rx.recv_timeout(Duration::from_millis(ASK_TIMEOUT_MS)).ok().flatten()
    }
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

impl Server {
    pub fn new(dir: PathBuf, mascot: Option<(Vec<u8>, Vec<u8>)>, private_words: Vec<String>) -> Server {
        let (tx, rx) = channel();
        let mut assets: BTreeMap<String, (&'static str, Vec<u8>)> = BTreeMap::new();
        assets.insert(String::new(), ("text/html; charset=utf-8", include_bytes!("../../../../fl-stream/data/overlay.html").to_vec()));
        assets.insert("overlay.js".into(), ("text/javascript; charset=utf-8", include_bytes!("../../../../fl-stream/data/overlay.js").to_vec()));
        assets.insert("overlay.css".into(), ("text/css; charset=utf-8", include_bytes!("../../../../fl-stream/data/overlay.css").to_vec()));
        if let Some((png, json)) = mascot {
            assets.insert("quill.png".into(), ("image/png", png));
            assets.insert("quill.json".into(), ("application/json; charset=utf-8", json));
        }
        let key = read_or_make(&dir, KEY_FILE, key_ok, make_key);
        let token = read_or_make(&dir, TOKEN_FILE, token_ok, make_token);
        let shared = Arc::new(Shared { key: Mutex::new(key), token: Mutex::new(token), overlay_on: AtomicBool::new(false), latest: Mutex::new(None), assets: Mutex::new(assets), jobs: Mutex::new(tx), wake: Mutex::new(None) });
        Server { dir, shared, stop: Arc::new(AtomicBool::new(false)), status: DoorStatus::closed(DEFAULT_DOOR_PORT, ""), jobs: rx, private_words }
    }

    pub fn set_wake(&self, ctx: &egui::Context) {
        if let Ok(mut w) = self.shared.wake.lock() {
            *w = Some(ctx.clone());
        }
    }

    pub fn status(&self) -> &DoorStatus {
        &self.status
    }

    pub fn key(&self) -> String {
        self.shared.key.lock().map(|k| k.clone()).unwrap_or_default()
    }

    /// Makes a new key. The old one stops working at once.
    pub fn roll_key(&mut self) -> String {
        let k = make_key();
        write_secret(&self.dir.join(KEY_FILE), &k);
        if let Ok(mut g) = self.shared.key.lock() {
            *g = k.clone();
        }
        k
    }

    pub fn overlay_token(&self) -> String {
        self.shared.token.lock().map(|k| k.clone()).unwrap_or_default()
    }

    pub fn roll_token(&mut self) -> String {
        let k = make_token();
        write_secret(&self.dir.join(TOKEN_FILE), &k);
        if let Ok(mut g) = self.shared.token.lock() {
            *g = k.clone();
        }
        k
    }

    /// The full address of the overlay, or "" while the door is closed. The token is in it.
    pub fn overlay_url(&self) -> String {
        if self.status.address.is_empty() { String::new() } else { format!("{}{}/{}/", self.status.address, overlay::OVERLAY_PREFIX, self.overlay_token()) }
    }

    pub fn set_overlay_on(&self, on: bool) {
        self.shared.overlay_on.store(on, Ordering::Relaxed);
        if !on {
            if let Ok(mut l) = self.shared.latest.lock() {
                *l = None;
            }
        }
    }

    pub fn overlay_on(&self) -> bool {
        self.shared.overlay_on.load(Ordering::Relaxed)
    }

    /// What the app says is going on, cleaned. The words that must never show (the person's login and the computer's name) are taken out.
    pub fn push_overlay(&self, raw: &Value) {
        if !self.overlay_on() {
            return;
        }
        let now = now_ms();
        let clean = overlay::clean_overlay_state(raw, now);
        let clean = overlay::without_words(&clean, &self.private_words);
        if let Ok(mut l) = self.shared.latest.lock() {
            *l = Some((clean, now));
        }
    }

    /// Opens on `port`. `fallback`: when it is busy try the next ones. Safe to call while open.
    pub fn open(&mut self, port: u16, fallback: bool) -> DoorStatus {
        let want = if door::valid_door_port(port as i64) { port } else { DEFAULT_DOOR_PORT };
        if self.status.running {
            return self.status.clone();
        }
        let mut problem = "port-busy";
        for i in 0..=(if fallback { DOOR_PORT_TRIES } else { 0 }) {
            let p = want as u32 + i as u32;
            if p > 65535 {
                break;
            }
            match TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], p as u16))) {
                Ok(l) => {
                    self.stop = Arc::new(AtomicBool::new(false));
                    let (shared, stop) = (self.shared.clone(), self.stop.clone());
                    let port = p as u16;
                    let _ = l.set_nonblocking(true);
                    std::thread::spawn(move || accept_loop(l, shared, stop, port));
                    self.status = DoorStatus { running: true, port, address: format!("http://127.0.0.1:{port}"), moved: port != want, problem: "" };
                    write_found(&self.dir, &self.status);
                    return self.status.clone();
                }
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse || e.kind() == std::io::ErrorKind::PermissionDenied => continue,
                Err(_) => {
                    problem = "failed";
                    break;
                }
            }
        }
        self.status = DoorStatus::closed(want, problem);
        self.status.clone()
    }

    pub fn close(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let port = self.status.port;
        self.status = DoorStatus::closed(port, "");
        let _ = std::fs::remove_file(self.dir.join(FOUND_FILE));
        self.set_overlay_on(false);
    }
}

fn write_found(dir: &Path, s: &DoorStatus) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(FOUND_FILE), format!("{}\n", json!({"app": "frameling", "address": s.address, "port": s.port, "pid": std::process::id()})));
}

fn accept_loop(l: TcpListener, shared: Arc<Shared>, stop: Arc<AtomicBool>, port: u16) {
    while !stop.load(Ordering::Relaxed) {
        match l.accept() {
            Ok((s, _)) => {
                let shared = shared.clone();
                std::thread::spawn(move || handle(s, &shared, port));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(30)),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

struct Raw {
    method: String,
    url: String,
    headers: BTreeMap<String, String>,
    body: String,
}

fn read_request(s: &mut TcpStream) -> Option<Raw> {
    let _ = s.set_nonblocking(false);
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, url) = (first.next()?.to_string(), first.next()?.to_string());
    let mut headers = BTreeMap::new();
    for l in lines.take(40) {
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let want: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0).min(MAX_BODY * 4 + 8);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < want {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(want);
    Some(Raw { method, url, headers, body: String::from_utf8_lossy(&body).into_owned() })
}

fn status_text(code: u16) -> &'static str {
    match code {
        200 => "OK",
        202 => "Accepted",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

fn write_response(s: &mut TcpStream, status: u16, headers: &[(String, String)], body: &[u8], head_only: bool) {
    let mut out = format!("HTTP/1.1 {status} {}\r\n", status_text(status));
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    let _ = s.write_all(out.as_bytes());
    if !head_only {
        let _ = s.write_all(body);
    }
    let _ = s.flush();
    let _ = s.shutdown(Shutdown::Both);
}

fn handle(mut s: TcpStream, shared: &Arc<Shared>, port: u16) {
    let Some(r) = read_request(&mut s) else { return };
    if overlay::is_overlay_path(&r.url) {
        // A read-only page with a token of its own. Never the door's handler, so the door's Origin rule is untouched.
        let resp = overlay::handle_request(&overlay::Request { method: r.method.clone(), url: r.url, headers: r.headers, port }, &SharedDeps(shared.clone()));
        write_response(&mut s, resp.status, &resp.headers, &resp.body, r.method == "HEAD");
        return;
    }
    let req = door::Request { method: r.method, url: r.url, headers: r.headers, body: r.body, port };
    let resp = door::handle_request(&req, &mut SharedDoor(shared));
    let mut headers = vec![("Content-Type".to_string(), "application/json; charset=utf-8".to_string()), ("Cache-Control".into(), "no-store".into()), ("X-Content-Type-Options".into(), "nosniff".into())];
    headers.extend(resp.headers);
    write_response(&mut s, resp.status, &headers, resp.body.to_string().as_bytes(), false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(port: u16, text: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(text.as_bytes()).unwrap();
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        out
    }

    fn answer_jobs(srv: &Server, n: usize) {
        for _ in 0..n {
            let job = srv.jobs.recv_timeout(Duration::from_secs(3)).unwrap();
            let v = match job.ask {
                Ask::List => json!({"on": true, "actions": [{"id": "vote.cast", "label": "Cast a vote", "kind": "vote", "cooldownMs": 0, "touchesDrawing": false, "ready": true}]}),
                Ask::Run { id, .. } if id == "vote.cast" => json!({"ok": true, "outcome": "ran"}),
                Ask::Run { .. } => json!({"ok": false, "reason": "unknown"}),
            };
            let _ = job.reply.send(Some(v));
        }
    }

    #[test]
    fn the_door_and_the_overlay_answer_over_a_real_socket() {
        let dir = std::env::temp_dir().join(format!("frameling-door-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut srv = Server::new(dir.clone(), None, vec![]);
        let st = srv.open(48200, true);
        assert!(st.running, "{st:?}");
        let key = srv.key();
        assert!(key_ok(&key));
        // The key is on disk for this user only, and the port file never holds it.
        assert!(!std::fs::read_to_string(dir.join(FOUND_FILE)).unwrap().contains(&key));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(KEY_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let host = format!("127.0.0.1:{}", st.port);
        // No key: turned away without bothering the app.
        let r = request(st.port, &format!("GET /v1/actions HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert!(r.starts_with("HTTP/1.1 401"), "{r}");
        // A web page (it has an Origin) is turned away even with the key.
        let r = request(st.port, &format!("GET /v1/actions HTTP/1.1\r\nHost: {host}\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {key}\r\n\r\n"));
        assert!(r.starts_with("HTTP/1.1 403"), "{r}");
        let t = std::thread::scope(|sc| {
            let h = sc.spawn(|| request(st.port, &format!("GET /v1/actions HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {key}\r\n\r\n")));
            answer_jobs(&srv, 1);
            h.join().unwrap()
        });
        assert!(t.starts_with("HTTP/1.1 200"), "{t}");
        assert!(t.contains("\"vote.cast\""));
        let t = std::thread::scope(|sc| {
            let h = sc.spawn(|| request(st.port, &format!("POST /v1/actions/vote.cast HTTP/1.1\r\nHost: {host}\r\nX-Frameling-Key: {key}\r\nContent-Length: 14\r\n\r\n{{\"option\":2}}  ")));
            answer_jobs(&srv, 1);
            h.join().unwrap()
        });
        assert!(t.starts_with("HTTP/1.1 200") && t.contains("\"ran\""), "{t}");
        // The overlay: off, it does not exist; on, it shows only what was pushed, cleaned.
        let tok = srv.overlay_token();
        let r = request(st.port, &format!("GET /overlay/{tok}/state HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert!(r.starts_with("HTTP/1.1 404"), "{r}");
        srv.set_overlay_on(true);
        let now = now_ms();
        srv.push_overlay(&json!({"banner": {"text": "Draw a cat at C:\\Users\\bob\\x.png", "startedAt": now, "endsAt": now + 30000.0}, "secret": "ignored"}));
        let r = request(st.port, &format!("GET /overlay/{tok}/state HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
        assert!(r.contains("Draw a cat") && !r.contains("bob") && !r.contains("ignored"), "{r}");
        // The door key opens nothing on the overlay.
        let r = request(st.port, &format!("GET /overlay/{key}/state HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert!(r.starts_with("HTTP/1.1 404"), "{r}");
        let page = request(st.port, &format!("GET /overlay/{tok}/ HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert!(page.contains("Frameling overlay") && page.contains("Content-Security-Policy"), "{page}");
        // A second server on the same port falls to the next one.
        let dir2 = dir.join("two");
        let mut other = Server::new(dir2, None, vec![]);
        let st2 = other.open(st.port, true);
        assert!(st2.running && st2.moved && st2.port != st.port, "{st2:?}");
        other.close();
        let mut third = Server::new(dir.join("three"), None, vec![]);
        let st3 = third.open(st.port, false);
        assert!(!st3.running && st3.problem == "port-busy", "{st3:?}");
        // A rolled key stops the old one at once.
        let old = srv.key();
        let new = srv.roll_key();
        assert_ne!(old, new);
        let r = request(st.port, &format!("GET /v1/actions HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {old}\r\n\r\n"));
        assert!(r.starts_with("HTTP/1.1 401"), "{r}");
        srv.close();
        assert!(!dir.join(FOUND_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Words that must never appear on the overlay whatever the app says: who is signed in to this computer, and what it is called.
pub fn private_words() -> Vec<String> {
    let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let host = std::fs::read_to_string("/etc/hostname").ok().or_else(|| std::env::var("COMPUTERNAME").ok()).or_else(|| std::env::var("HOSTNAME").ok()).unwrap_or_default();
    overlay::private_words_of(&user, host.trim())
}
