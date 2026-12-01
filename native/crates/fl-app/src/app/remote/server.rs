//! The remote door's web server (`src/main/remoteDoor.ts`): 127.0.0.1 and nothing else, never a public address, and the key it needs. Each
//! request is read on its own thread, run through `handler::handle`, and what it asks of the app goes over a channel and is answered between
//! frames. Nothing here runs until the door is switched on: no port is open before that, not even one that refuses.
//!
//! Two files in the settings folder: `remote-door-key.txt` (the key, readable by this user only, so a tool you set up keeps working after a
//! restart) and `remote-door.json` ({ app, door, address, port, pid }: there while the door is open, so a script on this computer can find
//! the port if it had to move; it never holds the key).

use super::handler::{handle, Ask, Request, MAX_BODY};
use crate::app::shell::prefs::{config_dir, write_atomic};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Wakes the window so it looks at what was handed over.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub const KEY_FILE: &str = "remote-door-key.txt";
pub const FOUND_FILE: &str = "remote-door.json";
pub const DEFAULT_PORT: u16 = 47231;
/// When the port is busy and the person said "use the next free one", how many ports after it are tried.
pub const PORT_TRIES: u16 = 10;

pub fn valid_port(n: u32) -> bool {
    (1024..=65535).contains(&n)
}

/// What the app is asked, and the way back.
pub struct Pending {
    pub ask: Ask,
    pub reply: Sender<Option<Value>>,
}

fn base64url(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..=c.len() {
            out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// 24 bytes nobody can guess: the system's, when it gives them, mixed with this process's own random seeds and the clock.
fn random_bytes() -> [u8; 24] {
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    let mut os = [0u8; 32];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut os)).is_ok() {
        h.update(os);
    }
    for i in 0..4u64 {
        let mut s = std::collections::hash_map::RandomState::new().build_hasher();
        s.write_u64(i);
        h.update(s.finish().to_le_bytes());
    }
    h.update(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0).to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    let d = h.finalize();
    let mut out = [0u8; 24];
    out.copy_from_slice(&d[..24]);
    out
}

/// A new key: long enough to be unguessable, safe to paste into a header, and not mistakable for the actions door's (`fld_`).
pub fn make_key() -> String {
    format!("frd_{}", base64url(&random_bytes()))
}

fn good_key(k: &str) -> bool {
    k.strip_prefix("frd_").is_some_and(|r| r.len() >= 20 && r.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
}

/// The key kept in the settings folder, made (and written, readable by this user only) the first time.
pub fn read_or_make_key() -> String {
    let file = config_dir().map(|d| d.join(KEY_FILE));
    if let Some(k) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|k| k.trim().to_string()).filter(|k| good_key(k)) {
        return k;
    }
    write_key(&make_key())
}

pub fn write_key(key: &str) -> String {
    if let Some(file) = config_dir().map(|d| d.join(KEY_FILE)) {
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&file, format!("{key}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
        }
    }
    key.to_string()
}

/// A door that is open.
pub struct Server {
    pub port: u16,
    pub moved: bool,
    stop: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    PortBusy,
    Failed,
}

impl Server {
    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Opens the door on `port`, or (with `fallback`) the next free one after it.
    pub fn open(port: u16, fallback: bool, key: Arc<Mutex<String>>, tx: Sender<Pending>, wake: Wake) -> Result<Server, Problem> {
        let want = if valid_port(u32::from(port)) { port } else { DEFAULT_PORT };
        let mut result = Problem::PortBusy;
        for i in 0..=(if fallback { PORT_TRIES } else { 0 }) {
            let Some(p) = want.checked_add(i) else { break };
            // 127.0.0.1 only: not 0.0.0.0, not localhost (which may also mean ::1 or a LAN name), so nothing else on the network can reach it.
            match TcpListener::bind(("127.0.0.1", p)) {
                Ok(l) => {
                    let _ = l.set_nonblocking(true);
                    let stop = Arc::new(AtomicBool::new(false));
                    let (stop2, key2, tx2) = (stop.clone(), key, tx);
                    let wake2 = wake.clone();
                    std::thread::spawn(move || accept_loop(l, p, stop2, key2, tx2, wake2));
                    let s = Server { port: p, moved: p != want, stop };
                    if let Some(file) = config_dir().map(|d| d.join(FOUND_FILE)) {
                        write_atomic(&file, format!("{}\n", serde_json::json!({"app": "frameling", "door": "remote", "address": s.address(), "port": p, "pid": std::process::id()})).as_bytes());
                    }
                    return Ok(s);
                }
                Err(e) => {
                    result = if matches!(e.kind(), std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied) { Problem::PortBusy } else { Problem::Failed };
                    if result == Problem::Failed {
                        break;
                    }
                }
            }
        }
        Err(result)
    }

    pub fn close(self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(file) = config_dir().map(|d| d.join(FOUND_FILE)) {
            let _ = std::fs::remove_file(file);
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn accept_loop(l: TcpListener, port: u16, stop: Arc<AtomicBool>, key: Arc<Mutex<String>>, tx: Sender<Pending>, wake: Wake) {
    while !stop.load(Ordering::SeqCst) {
        match l.accept() {
            Ok((conn, _)) => {
                let (key, tx, stop, wake) = (key.clone(), tx.clone(), stop.clone(), wake.clone());
                std::thread::spawn(move || {
                    let _ = serve(conn, port, &key, &tx, &stop, &wake);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Reads one request (the head, then as many body bytes as it says, never more than the door takes), answers it, and closes.
fn read_request(conn: &mut TcpStream, port: u16) -> Option<Request> {
    conn.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
        let n = conn.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, url) = (first.next()?.to_string(), first.next()?.to_string());
    let mut headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in lines.take(40) {
        if let Some((k, v)) = l.split_once(':') {
            headers.entry(k.trim().to_ascii_lowercase()).or_default().push(v.trim().to_string());
        }
    }
    let want: usize = headers.get("content-length").and_then(|v| v.first()).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body: Vec<u8> = buf[head_end + 4..].to_vec();
    let cap = MAX_BODY + 1;
    while body.len() < want.min(cap) {
        let n = conn.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(cap);
    Some(Request { method, url, headers, body: String::from_utf8_lossy(&body).to_string(), port })
}

fn serve(mut conn: TcpStream, port: u16, key: &Arc<Mutex<String>>, tx: &Sender<Pending>, stop: &AtomicBool, wake: &Wake) -> std::io::Result<()> {
    let _ = conn.set_nonblocking(false);
    let Some(req) = read_request(&mut conn, port) else {
        return conn.shutdown(Shutdown::Both);
    };
    let k = key.lock().map(|k| k.clone()).unwrap_or_default();
    let r = handle(&req, &k, &mut |ask: &Ask| {
        let (reply, back) = channel();
        tx.send(Pending { ask: ask.clone(), reply }).ok()?;
        // The window may be asleep until something happens: wake it to answer.
        wake();
        // The door gives up first and ignores a late answer; a door that goes shut stops waiting.
        let mut left = ask.timeout_ms();
        while left > 0 && !stop.load(Ordering::SeqCst) {
            match back.recv_timeout(Duration::from_millis(100.min(left))) {
                Ok(v) => return v,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => left = left.saturating_sub(100),
                Err(_) => return None,
            }
        }
        None
    });
    let body = serde_json::to_vec(&r.body).unwrap_or_default();
    let mut head = format!("HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: close\r\n", r.status, reason_of(r.status), body.len());
    for (k, v) in &r.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    conn.write_all(head.as_bytes())?;
    conn.write_all(&body)?;
    conn.flush()?;
    conn.shutdown(Shutdown::Both)
}

fn reason_of(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

pub fn channel_pair() -> (Sender<Pending>, Receiver<Pending>) {
    channel()
}
