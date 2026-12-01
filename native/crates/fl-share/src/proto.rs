//! The conversation between the person sending and the person receiving, once a connection exists (`src/share/protocol.ts`). Works on
//! any pair of async byte streams, so it runs the same over iroh and over the in-memory pairs the tests use.
//!
//! ```text
//!   receiver (A)                        sender (B)
//!   HELLO  pA                  ----->
//!                              <-----   REPLY  pB
//!   CONFIRM cA                 ----->   (checks it; a wrong one counts as a wrong try and ends here)
//!                              <-----   CONFIRM cB
//!   (checks cB)
//!                              <-----   OFFER  total size
//!                              <-----   DATA   ... DATA
//!   DONE                       ----->
//! ```
//!
//! The drawing is only ever written after both confirmations have checked out, so a wrong code gets nothing but a refusal. Both
//! confirmations are bound to the connection's own handshake (the AAD of RFC 9382 section 4), so a stranger who sits between the two and
//! relays them gets two different channels, and neither confirmation matches.
//!
//! Every limit that matters lives here: how many wrong tries, how many half-open connections, how long each may take.

use crate::derive::{ID_RECEIVER, ID_SENDER};
use crate::events::{ReceiveEvent, SendEvent};
use crate::spake2::{Finished, Options, Role, Spake2};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;

pub const VERSION: u8 = 1;
pub mod t {
    pub const HELLO: u8 = 1;
    pub const REPLY: u8 = 2;
    pub const CONFIRM_A: u8 = 3;
    pub const CONFIRM_B: u8 = 4;
    pub const OFFER: u8 = 5;
    pub const DATA: u8 = 6;
    pub const DONE: u8 = 7;
}
/// Before the code has been proved, nothing a stranger sends may be bigger than this.
pub const PRE_AUTH_MAX: usize = 256;
/// A piece of the drawing.
pub const CHUNK: usize = 32 * 1024;
/// Frames after the code is proved: a chunk plus a little.
pub const POST_AUTH_MAX: usize = CHUNK + 64;
/// The most a copy may be, so a confused or hostile peer cannot ask for the whole memory.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub type Reader = Box<dyn AsyncRead + Unpin + Send>;
pub type Writer = Box<dyn AsyncWrite + Unpin + Send>;

/// One connection: its two halves, and the bytes both ends of THIS connection agree on (iroh's TLS keying material), which the
/// handshake is bound to.
pub struct Channel {
    pub reader: Reader,
    pub writer: Writer,
    pub binding: Vec<u8>,
}

impl Channel {
    pub fn new(r: impl AsyncRead + Unpin + Send + 'static, w: impl AsyncWrite + Unpin + Send + 'static, binding: Vec<u8>) -> Channel {
        Channel { reader: Box::new(r), writer: Box::new(w), binding }
    }
}

/// The binding as the handshake uses it: a label, then the connection's own bytes. None when the connection gave none.
pub fn channel_binding(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.is_empty() {
        return None;
    }
    let mut out = b"frameling share v1 channel".to_vec();
    out.extend_from_slice(raw);
    Some(out)
}

/// One length-prefixed frame off a stream. Fails on anything malformed or bigger than `max`.
pub async fn read_frame(r: &mut (impl AsyncRead + Unpin), max: usize) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 5];
    r.read_exact(&mut head).await?;
    let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too big"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok((head[0], body))
}

pub async fn write_frame(w: &mut (impl AsyncWrite + Unpin), kind: u8, payload: &[u8]) -> io::Result<()> {
    let mut buf = Vec::with_capacity(5 + payload.len());
    buf.push(kind);
    buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    buf.extend_from_slice(payload);
    w.write_all(&buf).await?;
    w.flush().await
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_string())
}

async fn within<T>(ms: u64, f: impl std::future::Future<Output = io::Result<T>>) -> io::Result<T> {
    match tokio::time::timeout(Duration::from_millis(ms), f).await {
        Ok(r) => r,
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "too slow")),
    }
}

/// How the sender's side of the code check ended.
pub enum Proved {
    /// The code was right: here are the halves, with the key.
    Yes { reader: Reader, writer: Writer, key: [u8; 16] },
    /// The other end sent a wrong confirmation: one try used. They get nothing back, not even our own confirmation, which would let
    /// them test offline.
    Wrong,
    /// Anything else: not our protocol, too slow, a broken connection.
    Failed,
}

/// The sender's half of the code check: HELLO in, REPLY out, CONFIRM_A in (checked), CONFIRM_B out.
pub async fn prove_as_sender(mut ch: Channel, w: [u8; 32], handshake_ms: u64) -> Proved {
    let Some(bind) = channel_binding(&ch.binding) else { return Proved::Failed };
    let step: io::Result<Option<Finished>> = within(handshake_ms, async {
        let (kind, hello) = read_frame(&mut ch.reader, PRE_AUTH_MAX).await?;
        if kind != t::HELLO || hello.len() != 66 || hello[0] != VERSION {
            return Err(bad("hello"));
        }
        let spake = Spake2::new(Options { role: Role::B, w, id_a: ID_RECEIVER, id_b: ID_SENDER, aad: &bind, x: None }).map_err(bad)?;
        let mine = spake.message;
        let result = spake.finish(&hello[1..]).ok_or_else(|| bad("point"))?;
        let mut reply = vec![VERSION];
        reply.extend_from_slice(&mine);
        write_frame(&mut ch.writer, t::REPLY, &reply).await?;
        let (kind, confirm) = read_frame(&mut ch.reader, PRE_AUTH_MAX).await?;
        if kind != t::CONFIRM_A {
            return Err(bad("confirm"));
        }
        if !result.verify(&confirm) {
            return Ok(None);
        }
        write_frame(&mut ch.writer, t::CONFIRM_B, &result.confirm).await?;
        Ok(Some(result))
    })
    .await;
    match step {
        Ok(Some(r)) => Proved::Yes { reader: ch.reader, writer: ch.writer, key: r.key },
        Ok(None) => Proved::Wrong,
        Err(_) => Proved::Failed,
    }
}

/// How the receiver's side ended.
pub enum Checked {
    Yes { reader: Reader, writer: Writer, key: [u8; 16] },
    /// We sent our confirmation and were not shown theirs: a wrong code, or a sender that gave up on us.
    Wrong,
    /// Nothing was sent that could be tested (a broken or odd connection before it got that far).
    Failed,
}

/// The receiver's half: HELLO out, REPLY in, CONFIRM_A out (the moment the other end gets a guess, so `on_guess` counts it and may
/// say no), CONFIRM_B in.
pub async fn prove_as_receiver(mut ch: Channel, w: [u8; 32], handshake_ms: u64, mut on_guess: impl FnMut() -> bool) -> Checked {
    let Some(bind) = channel_binding(&ch.binding) else { return Checked::Failed };
    let mut guessed = false;
    let step: io::Result<Option<Finished>> = within(handshake_ms, async {
        let spake = Spake2::new(Options { role: Role::A, w, id_a: ID_RECEIVER, id_b: ID_SENDER, aad: &bind, x: None }).map_err(bad)?;
        let mut hello = vec![VERSION];
        hello.extend_from_slice(&spake.message);
        write_frame(&mut ch.writer, t::HELLO, &hello).await?;
        let (kind, reply) = read_frame(&mut ch.reader, PRE_AUTH_MAX).await?;
        if kind != t::REPLY || reply.len() != 66 || reply[0] != VERSION {
            return Err(bad("reply"));
        }
        let result = spake.finish(&reply[1..]).ok_or_else(|| bad("point"))?;
        if !on_guess() {
            return Err(bad("no more tries"));
        }
        guessed = true;
        write_frame(&mut ch.writer, t::CONFIRM_A, &result.confirm).await?;
        let (kind, theirs) = read_frame(&mut ch.reader, PRE_AUTH_MAX).await?;
        if kind != t::CONFIRM_B || !result.verify(&theirs) {
            return Ok(None);
        }
        Ok(Some(result))
    })
    .await;
    match step {
        Ok(Some(r)) => Checked::Yes { reader: ch.reader, writer: ch.writer, key: r.key },
        Ok(None) => Checked::Wrong,
        Err(_) if guessed => Checked::Wrong,
        Err(_) => Checked::Failed,
    }
}

// ----------------------------------------------------------------------------------------------------- the sender

pub struct SenderOptions {
    /// The drawing, as .frameling bytes.
    pub bytes: Arc<Vec<u8>>,
    /// The handshake password number (see `derive.rs`).
    pub w: [u8; 32],
    /// Wrong tries before the code is retired.
    pub max_wrong: u32,
    /// Connections that have not yet proved the code, at once. Anything past this is turned away.
    pub max_open: usize,
    /// How long a connection has to prove the code, and how long it may go quiet while receiving.
    pub handshake_ms: u64,
    pub idle_ms: u64,
}

impl SenderOptions {
    pub fn new(bytes: Vec<u8>, w: [u8; 32]) -> SenderOptions {
        SenderOptions { bytes: Arc::new(bytes), w, max_wrong: crate::code::MAX_WRONG, max_open: 4, handshake_ms: crate::patience::ms(20_000), idle_ms: crate::patience::ms(30_000) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SState {
    Waiting,
    Sending,
    Done,
    Burned,
    Stopped,
}

struct SInner {
    state: SState,
    wrong: u32,
    open: usize,
}

/// One drawing, one code. Hand it every connection that arrives; it decides what to do with each.
#[derive(Clone)]
pub struct ShareSender {
    o: Arc<SenderOptions>,
    inner: Arc<Mutex<SInner>>,
    emit: Arc<dyn Fn(SendEvent) + Send + Sync>,
    /// Bumped to make every connection that is not the winner (or all of them) let go.
    kill: Arc<watch::Sender<u64>>,
}

impl ShareSender {
    pub fn new(o: SenderOptions, emit: impl Fn(SendEvent) + Send + Sync + 'static) -> ShareSender {
        ShareSender { o: Arc::new(o), inner: Arc::new(Mutex::new(SInner { state: SState::Waiting, wrong: 0, open: 0 })), emit: Arc::new(emit), kill: Arc::new(watch::channel(0).0) }
    }

    pub fn finished(&self) -> bool {
        matches!(self.inner.lock().unwrap().state, SState::Done | SState::Burned | SState::Stopped)
    }

    /// Whether somebody with the right code is receiving the drawing right now.
    pub fn busy(&self) -> bool {
        self.inner.lock().unwrap().state == SState::Sending
    }

    pub fn wrong_tries(&self) -> u32 {
        self.inner.lock().unwrap().wrong
    }

    /// Stops listening and lets every connection go. Safe to call twice.
    pub fn stop(&self) {
        let said = {
            let mut s = self.inner.lock().unwrap();
            let live = matches!(s.state, SState::Waiting | SState::Sending);
            if live {
                s.state = SState::Stopped;
            }
            live
        };
        if said {
            (self.emit)(SendEvent::Stopped);
        }
        self.kill.send_modify(|n| *n += 1);
    }

    /// Takes one incoming connection all the way to its end.
    pub async fn accept(&self, ch: Channel) {
        {
            let mut s = self.inner.lock().unwrap();
            if s.state != SState::Waiting || s.open >= self.o.max_open {
                return;
            }
            s.open += 1;
        }
        let mut kill = self.kill.subscribe();
        let proved = tokio::select! {
            p = prove_as_sender(ch, self.o.w, self.o.handshake_ms) => p,
            _ = kill.changed() => Proved::Failed,
        };
        self.inner.lock().unwrap().open -= 1;
        match proved {
            Proved::Failed => {}
            Proved::Wrong => self.wrong_try(),
            Proved::Yes { reader, writer, .. } => {
                {
                    let mut s = self.inner.lock().unwrap();
                    if s.state != SState::Waiting {
                        return;
                    }
                    s.state = SState::Sending;
                }
                // Nobody else can be mid-handshake now: one drawing goes to one person.
                self.kill.send_modify(|n| *n += 1);
                let mut kill = self.kill.subscribe();
                (self.emit)(SendEvent::Connected);
                let outcome = tokio::select! {
                    r = self.transfer(reader, writer) => r.is_ok(),
                    _ = kill.changed() => false,
                };
                let mut s = self.inner.lock().unwrap();
                if s.state == SState::Sending {
                    if outcome {
                        s.state = SState::Done;
                        drop(s);
                        (self.emit)(SendEvent::Sent);
                    } else {
                        // The code still works: whoever it was can try again.
                        s.state = SState::Waiting;
                        drop(s);
                        (self.emit)(SendEvent::Dropped);
                    }
                }
            }
        }
    }

    fn wrong_try(&self) {
        let (tries, left, burned) = {
            let mut s = self.inner.lock().unwrap();
            if s.state != SState::Waiting {
                return;
            }
            s.wrong += 1;
            let left = self.o.max_wrong.saturating_sub(s.wrong);
            if left == 0 {
                s.state = SState::Burned;
            }
            (s.wrong, left, left == 0)
        };
        if burned {
            self.kill.send_modify(|n| *n += 1);
            (self.emit)(SendEvent::Burned);
        } else {
            (self.emit)(SendEvent::Wrong { tries, left });
        }
    }

    async fn transfer(&self, mut reader: Reader, mut writer: Writer) -> io::Result<()> {
        let total = self.o.bytes.len();
        write_frame(&mut writer, t::OFFER, &(total as u32).to_be_bytes()).await?;
        let mut at = 0;
        while at < total {
            let end = (at + CHUNK).min(total);
            write_frame(&mut writer, t::DATA, &self.o.bytes[at..end]).await?;
            (self.emit)(SendEvent::Progress { done: end as u64, total: total as u64 });
            at = end;
        }
        // After the drawing: the only thing left to hear is that it arrived.
        let (kind, _) = within(self.o.idle_ms, read_frame(&mut reader, POST_AUTH_MAX)).await?;
        if kind == t::DONE { Ok(()) } else { Err(bad("done")) }
    }
}

// --------------------------------------------------------------------------------------------------- the receiver

pub struct ReceiverOptions {
    pub w: [u8; 32],
    /// Handshakes this side will start with a confirmation, in all. Each one hands the other end one guess, so it is capped.
    pub max_tries: u32,
    pub max_bytes: u64,
    pub handshake_ms: u64,
    pub idle_ms: u64,
}

impl ReceiverOptions {
    pub fn new(w: [u8; 32]) -> ReceiverOptions {
        ReceiverOptions { w, max_tries: crate::code::MAX_WRONG, max_bytes: MAX_BYTES, handshake_ms: crate::patience::ms(20_000), idle_ms: crate::patience::ms(30_000) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RState {
    Looking,
    Receiving,
    Done,
    Refused,
    Stopped,
}

struct RInner {
    state: RState,
    tries: u32,
    /// Connections that are part-way through the code check right now.
    checking: u32,
}

#[derive(Clone)]
pub struct ShareReceiver {
    o: Arc<ReceiverOptions>,
    inner: Arc<Mutex<RInner>>,
    emit: Arc<dyn Fn(ReceiveEvent) + Send + Sync>,
    kill: Arc<watch::Sender<u64>>,
}

impl ShareReceiver {
    pub fn new(o: ReceiverOptions, emit: impl Fn(ReceiveEvent) + Send + Sync + 'static) -> ShareReceiver {
        ShareReceiver { o: Arc::new(o), inner: Arc::new(Mutex::new(RInner { state: RState::Looking, tries: 0, checking: 0 })), emit: Arc::new(emit), kill: Arc::new(watch::channel(0).0) }
    }

    /// Whether the right sender has been found and the drawing is coming.
    pub fn receiving(&self) -> bool {
        self.inner.lock().unwrap().state == RState::Receiving
    }

    /// Whether somebody is being talked to right now: the drawing is coming, or the code is being checked with them. The time to find
    /// a sender is for finding one, so it never cuts off a conversation that has begun.
    pub fn in_touch(&self) -> bool {
        let s = self.inner.lock().unwrap();
        s.state == RState::Receiving || (s.state == RState::Looking && s.checking > 0)
    }

    pub fn finished(&self) -> bool {
        matches!(self.inner.lock().unwrap().state, RState::Done | RState::Refused | RState::Stopped)
    }

    pub fn tries_used(&self) -> u32 {
        self.inner.lock().unwrap().tries
    }

    pub fn stop(&self) {
        let said = {
            let mut s = self.inner.lock().unwrap();
            let live = !matches!(s.state, RState::Done | RState::Refused | RState::Stopped);
            if live {
                s.state = RState::Stopped;
            }
            live
        };
        if said {
            (self.emit)(ReceiveEvent::Stopped);
        }
        self.kill.send_modify(|n| *n += 1);
    }

    /// Takes a connection opened towards the sender all the way to its end.
    pub async fn attach(&self, ch: Channel) {
        if self.inner.lock().unwrap().state != RState::Looking {
            return;
        }
        let mut kill = self.kill.subscribe();
        let inner = self.inner.clone();
        let max = self.o.max_tries;
        let emit = self.emit.clone();
        self.inner.lock().unwrap().checking += 1;
        let checked = tokio::select! {
            c = prove_as_receiver(ch, self.o.w, self.o.handshake_ms, move || {
                let mut s = inner.lock().unwrap();
                if s.state != RState::Looking || s.tries >= max {
                    return false;
                }
                s.tries += 1;
                drop(s);
                emit(ReceiveEvent::Checking);
                true
            }) => c,
            _ = kill.changed() => {
                let mut s = self.inner.lock().unwrap();
                s.checking = s.checking.saturating_sub(1);
                return;
            }
        };
        {
            let mut s = self.inner.lock().unwrap();
            s.checking = s.checking.saturating_sub(1);
        }
        match checked {
            Checked::Failed => {}
            Checked::Wrong => {
                let (tries, left) = {
                    let mut s = self.inner.lock().unwrap();
                    if s.state != RState::Looking {
                        return;
                    }
                    let left = self.o.max_tries.saturating_sub(s.tries);
                    if left == 0 {
                        s.state = RState::Refused;
                    }
                    (s.tries, left)
                };
                if left == 0 {
                    (self.emit)(ReceiveEvent::Refused);
                } else {
                    (self.emit)(ReceiveEvent::Wrong { tries, left });
                }
            }
            Checked::Yes { reader, writer, .. } => {
                {
                    let mut s = self.inner.lock().unwrap();
                    if s.state != RState::Looking {
                        return;
                    }
                    s.state = RState::Receiving;
                }
                // Anybody else we were talking to is no longer wanted.
                self.kill.send_modify(|n| *n += 1);
                let mut kill = self.kill.subscribe();
                let got = tokio::select! {
                    r = self.download(reader, writer) => Some(r),
                    _ = kill.changed() => None,
                };
                let mut s = self.inner.lock().unwrap();
                if s.state != RState::Receiving {
                    return;
                }
                match got {
                    Some(Ok(bytes)) => {
                        s.state = RState::Done;
                        drop(s);
                        (self.emit)(ReceiveEvent::Received { bytes });
                    }
                    _ => {
                        // Right person, but the connection broke part-way. Looking again is safe: the code is still the code.
                        s.state = RState::Looking;
                        drop(s);
                        (self.emit)(ReceiveEvent::Dropped);
                    }
                }
            }
        }
    }

    async fn download(&self, mut reader: Reader, mut writer: Writer) -> io::Result<Vec<u8>> {
        let (kind, offer) = within(self.o.idle_ms, read_frame(&mut reader, POST_AUTH_MAX)).await?;
        if kind != t::OFFER || offer.len() != 4 {
            return Err(bad("offer"));
        }
        let total = u32::from_be_bytes([offer[0], offer[1], offer[2], offer[3]]) as u64;
        if total == 0 || total > self.o.max_bytes {
            return Err(bad("size"));
        }
        (self.emit)(ReceiveEvent::Progress { done: 0, total });
        let mut got = Vec::with_capacity(total.min(64 * 1024 * 1024) as usize);
        while (got.len() as u64) < total {
            let (kind, chunk) = within(self.o.idle_ms, read_frame(&mut reader, POST_AUTH_MAX)).await?;
            if kind != t::DATA || got.len() as u64 + chunk.len() as u64 > total {
                return Err(bad("data"));
            }
            got.extend_from_slice(&chunk);
            (self.emit)(ReceiveEvent::Progress { done: got.len() as u64, total });
        }
        write_frame(&mut writer, t::DONE, &[]).await?;
        // Let the DONE reach the sender before the connection goes: wait for the sender to hang up (it does, the moment it has it) rather
        // than for a fixed moment, which a busy machine can use up before the message is even sent. A sender that does not hang up is let
        // go after two seconds, with the drawing already in hand.
        let _ = within(crate::patience::ms(2_000), read_frame(&mut reader, POST_AUTH_MAX)).await;
        Ok(got)
    }
}
