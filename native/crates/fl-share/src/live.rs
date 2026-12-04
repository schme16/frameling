//! Live review over one ordered connection per reviewer (`src/share/live.ts`, `src/review/lanes.ts`, `src/main/reviewHost.ts`,
//! `src/main/reviewGuest.ts`).
//!
//! The sharer (the host) keeps a meeting place open with a code. Each reviewer proves the code (the same password handshake as Send
//! with a code), says who they are, and waits to be let in. Then the host's picture goes down the link: the whole drawing first, then
//! patches as it changes, the host's pointer, and the look (which frame). What comes back is the reviewer's pointer and what they
//! write, read through the closed list in `review::wire`. Nothing a reviewer sends ever reaches the drawing from here: it is an event
//! for the sharer's inbox, and only Keep writes anything.
//!
//! What today's does with lanes and chunks, QUIC's one ordered stream does with a little priority queue ([`Lanes`]): small urgent
//! things (the admit, the acknowledgements, the goodbye) go first, then the pointer (only the newest), then the drawing and its
//! patches in order, then the look (only the newest). A big drawing is cut in pieces so a pointer never waits for all of it.

use crate::proto::{Channel, Proved, Reader, Writer, prove_as_receiver, prove_as_sender, read_frame, write_frame, Checked};
use crate::review::wire::{ByeWhy, FromReviewer, MAX_REVIEWERS, ReviewItem, read_from_reviewer};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, oneshot, watch};

/// A small message: a flag byte (0 = as it is, 1 = deflated), then JSON.
pub const K_JSON: u8 = 0x20;
/// A piece of the whole drawing: a flag byte (1 = first, 2 = last), the patch counter it is current to (4 bytes), then the bytes.
pub const K_DOC: u8 = 0x21;
/// A pixel brush's stroke so far, as blocks of its own picture (see `ink::pack_rects`).
pub const K_PIX: u8 = 0x22;
/// The most a frame carries after the code is proved.
pub const LIVE_MAX: usize = 64 * 1024;
/// A piece of the drawing.
pub const DOC_CHUNK: usize = 16 * 1024;
/// Messages smaller than this go as they are.
pub const COMPRESS_FROM: usize = 256;
/// A reviewer that falls this far behind is sent a whole drawing instead of the backlog.
pub const MAX_BACKLOG: usize = 400;
/// A reviewer this far behind on a pixel stroke is sent it again from the start.
pub const MAX_INK_QUEUE: usize = 48;

fn pack_json(v: &Value) -> Vec<u8> {
    let raw = serde_json::to_vec(v).unwrap_or_default();
    if raw.len() >= COMPRESS_FROM {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        if e.write_all(&raw).is_ok() {
            if let Ok(z) = e.finish() {
                if z.len() < raw.len() {
                    let mut out = vec![1];
                    out.extend(z);
                    return out;
                }
            }
        }
    }
    let mut out = vec![0];
    out.extend(raw);
    out
}

/// Takes the flag off and inflates when it says so. None for anything that is not a message (or is far too big once inflated).
pub fn unpack_json(b: &[u8]) -> Option<Value> {
    let (flag, body) = b.split_first()?;
    let raw = match flag {
        0 => body.to_vec(),
        1 => {
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(body).take(256 * 1024 * 1024).read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    serde_json::from_slice(&raw).ok()
}

/// One frame ready to go.
type Out = (u8, Vec<u8>);

#[derive(Default)]
struct LanesQ {
    urgent: VecDeque<Out>,
    pointer: Option<Out>,
    /// What a stroke in progress needs to arrive: the setup of a move, and the blocks of a pixel brush. Every one goes, in order, until
    /// the queue is longer than `MAX_INK_QUEUE` (the reviewer is far behind): it is then dropped and the stroke starts over.
    ink_q: VecDeque<Out>,
    /// How a stroke in progress looks now: the newest replaces the one before.
    ink: Option<Out>,
    ordered: VecDeque<Out>,
    look: Option<Out>,
    /// A seat that has not yet been given the whole drawing is sent no patches (they would apply to nothing).
    awaiting_doc: bool,
    closed: bool,
}

/// What goes down the one ordered stream to a reviewer, and in what order.
pub struct Lanes {
    q: Mutex<LanesQ>,
    wake: Notify,
}

impl Lanes {
    pub fn new() -> Arc<Lanes> {
        Arc::new(Lanes { q: Mutex::new(LanesQ { awaiting_doc: true, ..Default::default() }), wake: Notify::new() })
    }
    pub fn urgent(&self, m: &Value) {
        self.q.lock().unwrap().urgent.push_back((K_JSON, pack_json(m)));
        self.wake.notify_one();
    }
    pub fn pointer(&self, m: &Value) {
        self.q.lock().unwrap().pointer = Some((K_JSON, pack_json(m)));
        self.wake.notify_one();
    }
    pub fn look(&self, m: &Value) {
        self.q.lock().unwrap().look = Some((K_JSON, pack_json(m)));
        self.wake.notify_one();
    }
    /// How a stroke in progress looks now (the newest wins). Dropped while the whole drawing is still to come. How many bytes it took
    /// on the link, or None when it was too big to send.
    pub fn ink(&self, m: &Value) -> Option<usize> {
        let out = (K_JSON, pack_json(m));
        let n = out.1.len();
        if n > crate::ink::MAX_MESSAGE {
            return None;
        }
        let mut q = self.q.lock().unwrap();
        if q.awaiting_doc {
            return Some(0);
        }
        q.ink = Some(out);
        drop(q);
        self.wake.notify_one();
        Some(n)
    }
    /// Something about a stroke that must arrive, in order (a move's setup). The bytes it took, or None when it was too big to send.
    pub fn ink_setup(&self, m: &Value) -> Option<usize> {
        let out = (K_JSON, pack_json(m));
        let n = out.1.len();
        if n > crate::ink::MAX_MESSAGE {
            return None;
        }
        self.push_ink_q(out).then_some(n)
    }
    /// Blocks of a pixel brush's stroke, already packed. False when the reviewer is too far behind (the queue was cleared: say it all again).
    pub fn ink_pixels(&self, packed: Vec<u8>) -> bool {
        if packed.len() > LIVE_MAX {
            return false;
        }
        self.push_ink_q((K_PIX, packed))
    }
    fn push_ink_q(&self, out: Out) -> bool {
        let mut q = self.q.lock().unwrap();
        if q.awaiting_doc {
            return true;
        }
        if q.ink_q.len() >= MAX_INK_QUEUE {
            q.ink_q.clear();
            return false;
        }
        q.ink_q.push_back(out);
        drop(q);
        self.wake.notify_one();
        true
    }
    /// The stroke is over: what was waiting about it is forgotten, and the end goes in order with the patch that lands it.
    pub fn ink_end(&self, g: u64) {
        let mut q = self.q.lock().unwrap();
        q.ink = None;
        q.ink_q.clear();
        if q.awaiting_doc {
            return;
        }
        q.ordered.push_back((K_JSON, pack_json(&json!({"t": "ink", "g": g, "end": true}))));
        drop(q);
        self.wake.notify_one();
    }
    /// A change, in order. Dropped while the whole drawing is still to come; false means the backlog was too long and the caller should
    /// send the whole drawing (the backlog is cleared).
    pub fn ordered(&self, m: &Value) -> bool {
        let mut q = self.q.lock().unwrap();
        if q.awaiting_doc {
            return true;
        }
        if q.ordered.len() >= MAX_BACKLOG {
            q.ordered.clear();
            q.awaiting_doc = true;
            return false;
        }
        q.ordered.push_back((K_JSON, pack_json(m)));
        drop(q);
        self.wake.notify_one();
        true
    }
    /// The whole drawing: whatever waited behind is no longer needed.
    pub fn doc(&self, bytes: &[u8], seq: u32) {
        let mut q = self.q.lock().unwrap();
        q.ordered.clear();
        q.ink_q.clear();
        q.ink = None;
        q.awaiting_doc = false;
        let n = bytes.len().div_ceil(DOC_CHUNK).max(1);
        for i in 0..n {
            let part = &bytes[(i * DOC_CHUNK).min(bytes.len())..((i + 1) * DOC_CHUNK).min(bytes.len())];
            let mut p = vec![(if i == 0 { 1 } else { 0 }) | (if i == n - 1 { 2 } else { 0 })];
            p.extend_from_slice(&seq.to_be_bytes());
            p.extend_from_slice(part);
            q.ordered.push_back((K_DOC, p));
        }
        drop(q);
        self.wake.notify_one();
    }
    pub fn close(&self) {
        self.q.lock().unwrap().closed = true;
        self.wake.notify_one();
    }
    fn next(&self) -> Option<Option<Out>> {
        let mut q = self.q.lock().unwrap();
        // A stroke's own messages go before the drawing's patches (so the blocks come before the patch that lands them), the newest look last.
        if let Some(o) = q.urgent.pop_front().or_else(|| q.pointer.take()).or_else(|| q.ink_q.pop_front()).or_else(|| q.ink.take()).or_else(|| q.ordered.pop_front()).or_else(|| q.look.take()) {
            return Some(Some(o));
        }
        if q.closed { None } else { Some(None) }
    }
    /// Writes until closed or the stream breaks.
    pub async fn run(self: Arc<Self>, mut w: Writer) {
        loop {
            match self.next() {
                None => break,
                Some(Some((k, p))) => {
                    if write_frame(&mut w, k, &p).await.is_err() {
                        break;
                    }
                }
                Some(None) => self.wake.notified().await,
            }
        }
        // The stream half is closed with what is already written, so a goodbye is not cut off.
        let _ = w.shutdown_if_possible().await;
    }
}

trait Finish {
    async fn shutdown_if_possible(&mut self) -> std::io::Result<()>;
}
impl Finish for Writer {
    async fn shutdown_if_possible(&mut self) -> std::io::Result<()> {
        use tokio::io::AsyncWriteExt;
        self.flush().await
    }
}

// -------------------------------------------------------------------------------------------------------------- the host

/// What the sharer's window is told.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Starting,
    Ready { code: String },
    Offline,
    Stopped,
    Wrong { tries: u32, left: u32 },
    Burned,
    /// Somebody who proved the code is asking to come in.
    Knock { conn: u64, name: String },
    Seated { seat: usize, name: String, returning: bool },
    Left { seat: usize, name: String },
    TurnedAway { name: String, why: String },
    Item { seat: usize, name: String, item: ReviewItem },
    Pointer { seat: usize, n: f64, x: f64, y: f64, off: bool },
    Done { seat: usize, name: String },
    /// This seat (or every seat, when None) needs the whole drawing now.
    NeedDoc { seat: Option<usize> },
}

pub struct HostOptions {
    pub w: [u8; 32],
    pub max_wrong: u32,
    pub handshake_ms: u64,
    /// How long a knock waits to be answered.
    pub knock_ms: u64,
    pub max_seats: usize,
}

impl HostOptions {
    pub fn new(w: [u8; 32]) -> HostOptions {
        HostOptions { w, max_wrong: crate::code::MAX_WRONG, handshake_ms: crate::patience::ms(20_000), knock_ms: crate::patience::ms(120_000), max_seats: MAX_REVIEWERS }
    }
}

struct Seat {
    gid: String,
    name: String,
    lanes: Arc<Lanes>,
    /// The connection that owns the seat now; a returning reviewer's new connection takes over.
    conn: u64,
    present: bool,
}

struct HostState {
    seats: Vec<Option<Seat>>,
    knocks: HashMap<u64, oneshot::Sender<bool>>,
    wrong: u32,
    burned: bool,
    stopped: bool,
    seq: u32,
    open: usize,
    /// Links that proved the code and are still up.
    linked: usize,
}

pub struct LiveHost {
    o: Arc<HostOptions>,
    /// The password number. Worked out slowly, so a review may start with it still to come (`set_secret`); nobody is let in before it is.
    w: Arc<Mutex<[u8; 32]>>,
    st: Arc<Mutex<HostState>>,
    emit: Arc<dyn Fn(HostEvent) + Send + Sync>,
    next_conn: Arc<AtomicU64>,
    kill: Arc<watch::Sender<u64>>,
}

impl Clone for LiveHost {
    fn clone(&self) -> LiveHost {
        LiveHost { o: self.o.clone(), w: self.w.clone(), st: self.st.clone(), emit: self.emit.clone(), next_conn: self.next_conn.clone(), kill: self.kill.clone() }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

impl LiveHost {
    pub fn new(o: HostOptions, emit: impl Fn(HostEvent) + Send + Sync + 'static) -> LiveHost {
        let n = o.max_seats;
        LiveHost {
            w: Arc::new(Mutex::new(o.w)),
            o: Arc::new(o),
            st: Arc::new(Mutex::new(HostState { seats: (0..n).map(|_| None).collect(), knocks: HashMap::new(), wrong: 0, burned: false, stopped: false, seq: 0, open: 0, linked: 0 })),
            emit: Arc::new(emit),
            next_conn: Arc::new(AtomicU64::new(1)),
            kill: Arc::new(watch::channel(0).0),
        }
    }

    /// The password number, once it has been worked out (see `start_host`).
    pub fn set_secret(&self, w: [u8; 32]) {
        *self.w.lock().unwrap() = w;
    }

    fn say(&self, e: HostEvent) {
        (self.emit)(e);
    }

    /// Who is here now: seat and name.
    pub fn present(&self) -> Vec<(usize, String)> {
        let st = self.st.lock().unwrap();
        st.seats.iter().enumerate().filter_map(|(i, s)| s.as_ref().filter(|s| s.present).map(|s| (i, s.name.clone()))).collect()
    }

    /// Lets a knocking reviewer in.
    pub fn admit(&self, conn: u64) {
        if let Some(tx) = self.st.lock().unwrap().knocks.remove(&conn) {
            let _ = tx.send(true);
        }
    }

    pub fn refuse(&self, conn: u64) {
        if let Some(tx) = self.st.lock().unwrap().knocks.remove(&conn) {
            let _ = tx.send(false);
        }
    }

    /// Sends a goodbye and lets the seat go.
    pub fn remove(&self, seat: usize) {
        let lanes = self.st.lock().unwrap().seats.get(seat).and_then(|s| s.as_ref().map(|s| s.lanes.clone()));
        if let Some(l) = lanes {
            l.urgent(&json!({"t": "bye", "why": "removed"}));
            l.close();
        }
    }

    fn lanes(&self) -> Vec<Arc<Lanes>> {
        self.st.lock().unwrap().seats.iter().flatten().filter(|s| s.present).map(|s| s.lanes.clone()).collect()
    }

    /// The sharer's pointer, in stage pixels, to every reviewer.
    pub fn pointer(&self, n: u64, x: f64, y: f64, off: bool) {
        let mut m = json!({"t": "pointer", "n": n, "x": x, "y": y});
        if off {
            m["off"] = json!(true);
        }
        for l in self.lanes() {
            l.pointer(&m);
        }
    }

    pub fn look(&self, look: &Value) {
        let m = json!({"t": "look", "look": look});
        for l in self.lanes() {
            l.look(&m);
        }
    }

    /// The whole drawing (as `.frameling` bytes), to one seat or to everybody.
    pub fn send_doc(&self, seat: Option<usize>, bytes: &[u8]) {
        let (seq, targets): (u32, Vec<Arc<Lanes>>) = {
            let st = self.st.lock().unwrap();
            let t = st.seats.iter().enumerate().filter(|(i, _)| seat.is_none_or(|s| s == *i)).filter_map(|(_, s)| s.as_ref().filter(|s| s.present).map(|s| s.lanes.clone())).collect();
            (st.seq, t)
        };
        for l in targets {
            l.doc(bytes, seq);
        }
    }

    /// What changed since the last message, as patches already limited to what a reviewer may have. The counter goes up by one.
    pub fn send_patches(&self, patches: Value) {
        let seq = {
            let mut st = self.st.lock().unwrap();
            st.seq += 1;
            st.seq
        };
        let m = json!({"t": "patch", "seq": seq, "patches": patches});
        let mut need = false;
        for l in self.lanes() {
            if !l.ordered(&m) {
                need = true;
            }
        }
        if need {
            self.say(HostEvent::NeedDoc { seat: None });
        }
    }

    /// How the stroke in progress looks now, to every reviewer: the most bytes it took on any one link, or None when it was too big to
    /// send (it is then left for the patch that lands the stroke).
    pub fn ink(&self, m: &Value) -> Option<usize> {
        self.lanes().iter().try_fold(0usize, |top, l| l.ink(m).map(|n| top.max(n)))
    }

    /// Something about the stroke that must arrive, in order (the setup of a move). The same answer as `ink`.
    pub fn ink_setup(&self, m: &Value) -> Option<usize> {
        self.lanes().iter().try_fold(0usize, |top, l| l.ink_setup(m).map(|n| top.max(n)))
    }

    /// Blocks of a pixel brush's stroke (`ink::pack_rects`). False when a reviewer was too far behind, and the stroke should be said again.
    pub fn ink_pixels(&self, packed: &[u8]) -> bool {
        self.lanes().iter().fold(true, |ok, l| l.ink_pixels(packed.to_vec()) && ok)
    }

    /// The stroke `g` is over: it was drawn, or taken back.
    pub fn ink_end(&self, g: u64) {
        for l in self.lanes() {
            l.ink_end(g);
        }
    }

    /// These ids arrived and are safe: the reviewer's outbox may forget them.
    pub fn ack(&self, seat: usize, ids: &[String]) {
        let l = self.st.lock().unwrap().seats.get(seat).and_then(|s| s.as_ref().map(|s| s.lanes.clone()));
        if let Some(l) = l {
            l.urgent(&json!({"t": "ack", "ids": ids}));
        }
    }

    /// Lets every link go with no goodbye, as a broken network would (reviewers try again, and come back as themselves).
    pub fn drop_links(&self) {
        self.kill.send_modify(|n| *n += 1);
    }

    /// Ends the review for everyone.
    pub fn stop(&self) {
        let (already, lanes) = {
            let mut st = self.st.lock().unwrap();
            let a = st.stopped;
            st.stopped = true;
            for (_, tx) in st.knocks.drain() {
                let _ = tx.send(false);
            }
            (a, st.seats.iter().flatten().map(|s| s.lanes.clone()).collect::<Vec<_>>())
        };
        for l in lanes {
            l.urgent(&json!({"t": "bye", "why": "ended"}));
            l.close();
        }
        if !already {
            self.say(HostEvent::Stopped);
        }
        let (kill, st) = (self.kill.clone(), self.st.clone());
        // Let the goodbyes go before the connections are let go: each reviewer hangs up when they have read theirs, so wait for the links to
        // be gone, and only let go of what is left after a few seconds (a reviewer whose connection has died would never hang up). (A thread
        // of its own: the window calls this with no runtime in hand.)
        std::thread::spawn(move || {
            let end = std::time::Instant::now() + crate::patience::duration(Duration::from_secs(3));
            while st.lock().unwrap().linked > 0 && std::time::Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
            kill.send_modify(|n| *n += 1);
        });
    }

    /// How many reviewers are still linked. After `stop`, this falls to none as each one reads their goodbye and hangs up.
    pub fn links(&self) -> usize {
        self.st.lock().unwrap().linked
    }

    fn wrong_try(&self) {
        let (tries, left, burned) = {
            let mut st = self.st.lock().unwrap();
            if st.burned || st.stopped {
                return;
            }
            st.wrong += 1;
            let left = self.o.max_wrong.saturating_sub(st.wrong);
            st.burned = left == 0;
            (st.wrong, left, st.burned)
        };
        self.say(if burned { HostEvent::Burned } else { HostEvent::Wrong { tries, left } });
    }

    /// Takes one incoming connection all the way to its end.
    pub async fn accept(&self, ch: Channel) {
        {
            let mut st = self.st.lock().unwrap();
            if st.burned || st.stopped || st.open >= 4 + self.o.max_seats {
                return;
            }
            st.open += 1;
        }
        let w = *self.w.lock().unwrap();
        let proved = prove_as_sender(ch, w, self.o.handshake_ms).await;
        self.st.lock().unwrap().open -= 1;
        match proved {
            Proved::Failed => {}
            Proved::Wrong => self.wrong_try(),
            Proved::Yes { reader, writer, .. } => {
                let mut kill = self.kill.subscribe();
                let seated: Arc<Mutex<Option<(u64, usize, String, Arc<Lanes>)>>> = Default::default();
                self.st.lock().unwrap().linked += 1;
                tokio::select! {
                    _ = self.serve(reader, writer, seated.clone()) => {}
                    _ = kill.changed() => {}
                }
                {
                    let mut st = self.st.lock().unwrap();
                    st.linked = st.linked.saturating_sub(1);
                }
                // However it ended, the seat is let go (a returning reviewer's new connection owns it by then, and is left alone).
                let gone = seated.lock().unwrap().take();
                if let Some((conn, seat, name, lanes)) = gone {
                    let ours = {
                        let mut st = self.st.lock().unwrap();
                        match st.seats[seat].as_mut() {
                            Some(s) if s.conn == conn && s.present => {
                                s.present = false;
                                true
                            }
                            _ => false,
                        }
                    };
                    lanes.close();
                    if ours && !self.st.lock().unwrap().stopped {
                        self.say(HostEvent::Left { seat, name });
                    }
                }
            }
        }
    }

    async fn serve(&self, mut reader: Reader, writer: Writer, seated: Arc<Mutex<Option<(u64, usize, String, Arc<Lanes>)>>>) {
        let conn = self.next_conn.fetch_add(1, Ordering::SeqCst);
        // The first thing a reviewer says is who they are.
        let first = tokio::time::timeout(crate::patience::duration(Duration::from_secs(15)), read_frame(&mut reader, LIVE_MAX)).await;
        let Ok(Ok((K_JSON, body))) = first else { return };
        let Some(Value::Object(_)) = unpack_json(&body) else { return };
        let Some(FromReviewer::Join { name, gid }) = read_from_reviewer(&unpack_json(&body).unwrap(), now_ms()) else { return };
        let lanes = Lanes::new();
        // A reviewer coming back after a drop takes their own seat again, with no knock.
        let returning = self.st.lock().unwrap().seats.iter().position(|s| s.as_ref().is_some_and(|s| s.gid == gid));
        let seat = if let Some(i) = returning {
            self.take_seat(i, conn, &lanes, &name, true);
            i
        } else {
            let free = self.st.lock().unwrap().seats.iter().position(|s| s.is_none());
            if free.is_none() {
                self.say(HostEvent::TurnedAway { name: name.clone(), why: "full".into() });
                let l = Lanes::new();
                l.urgent(&json!({"t": "bye", "why": "full"}));
                l.close();
                l.run(writer).await;
                return;
            }
            // Ask the sharer.
            let (tx, rx) = oneshot::channel();
            self.st.lock().unwrap().knocks.insert(conn, tx);
            self.say(HostEvent::Knock { conn, name: name.clone() });
            let ok = tokio::time::timeout(Duration::from_millis(self.o.knock_ms), rx).await.ok().and_then(|r| r.ok()).unwrap_or(false);
            self.st.lock().unwrap().knocks.remove(&conn);
            if !ok {
                self.say(HostEvent::TurnedAway { name: name.clone(), why: "refused".into() });
                let l = Lanes::new();
                l.urgent(&json!({"t": "bye", "why": "refused"}));
                l.close();
                l.run(writer).await;
                return;
            }
            // The seat may have been taken while the sharer thought: take the next free one.
            let free = {
                let mut st = self.st.lock().unwrap();
                st.seats.iter().position(|s| s.is_none()).inspect(|&i| {
                    st.seats[i] = Some(Seat { gid: gid.clone(), name: name.clone(), lanes: lanes.clone(), conn, present: true });
                })
            };
            let Some(i) = free else {
                self.say(HostEvent::TurnedAway { name: name.clone(), why: "full".into() });
                return;
            };
            i
        };
        *seated.lock().unwrap() = Some((conn, seat, name.clone(), lanes.clone()));
        let writer_task = tokio::spawn(lanes.clone().run(writer));
        lanes.urgent(&json!({"t": "admitted", "seat": seat, "name": name}));
        self.say(HostEvent::Seated { seat, name: name.clone(), returning: returning.is_some() });
        self.say(HostEvent::NeedDoc { seat: Some(seat) });
        // Everything after this is what the reviewer says.
        loop {
            let Ok((kind, body)) = read_frame(&mut reader, LIVE_MAX).await else { break };
            if kind != K_JSON {
                break;
            }
            let Some(raw) = unpack_json(&body) else { break };
            let Some(m) = read_from_reviewer(&raw, now_ms()) else { continue };
            match m {
                FromReviewer::Join { .. } => {}
                FromReviewer::Hello => self.say(HostEvent::NeedDoc { seat: Some(seat) }),
                FromReviewer::Point { n, x, y, off } => self.say(HostEvent::Pointer { seat, n, x, y, off }),
                FromReviewer::Item(item) => self.say(HostEvent::Item { seat, name: name.clone(), item }),
                FromReviewer::Done => self.say(HostEvent::Done { seat, name: name.clone() }),
            }
        }
        // Gone: the caller lets the seat go and says so. The writer is let finish what it has (a goodbye).
        lanes.close();
        let _ = writer_task.await;
    }

    fn take_seat(&self, i: usize, conn: u64, lanes: &Arc<Lanes>, name: &str, _returning: bool) {
        let old = {
            let mut st = self.st.lock().unwrap();
            let s = st.seats[i].as_mut().unwrap();
            let old = s.lanes.clone();
            s.lanes = lanes.clone();
            s.conn = conn;
            s.present = true;
            s.name = name.to_string();
            old
        };
        // The old connection is let go.
        old.close();
    }
}

// ------------------------------------------------------------------------------------------------------------- the guest

/// What the reviewer's window is told.
#[derive(Clone, Debug, PartialEq)]
pub enum GuestEvent {
    Starting,
    Looking,
    /// The code is being checked.
    Checking,
    Wrong { tries: u32, left: u32 },
    Refused,
    NoOne,
    Offline,
    /// The code was right; the sharer has been asked to let you in.
    Knocking,
    Admitted { seat: usize, name: String },
    /// A piece of the whole drawing has all arrived: the `.frameling` bytes and the patch counter they are current to.
    Doc { bytes: Vec<u8>, seq: u32 },
    Patch { seq: u32, patches: Value },
    /// How the sharer's stroke in progress looks, or that it ended (`t: "ink"`).
    Ink(Value),
    /// Blocks of a pixel brush's stroke in progress.
    InkPixels(Vec<u8>),
    Look(Value),
    Pointer { n: f64, x: f64, y: f64, off: bool },
    /// The link dropped and is being found again.
    Trying,
    Back,
    Bye(ByeWhy),
    Stopped,
}

enum ToHost {
    Point(Value),
    Item(Value),
    Hello,
    Done,
}

/// The reviewer's end. Everything is queued here and sent when the link is up; an item is held until the sharer acknowledges it.
pub struct GuestHandle {
    tx: tokio::sync::mpsc::UnboundedSender<ToHost>,
    pub stop: Arc<Notify>,
    stopped: Arc<AtomicBool>,
}

impl GuestHandle {
    pub fn point(&self, n: u64, x: f64, y: f64, off: bool) {
        let mut m = json!({"t": "point", "n": n, "x": x, "y": y});
        if off {
            m["off"] = json!(true);
        }
        let _ = self.tx.send(ToHost::Point(m));
    }
    /// Something worth keeping (see `ReviewItem::to_json`). It is sent again after a drop until acknowledged.
    pub fn item(&self, m: Value) {
        let _ = self.tx.send(ToHost::Item(m));
    }
    /// Out of step: ask for the whole drawing again.
    pub fn hello(&self) {
        let _ = self.tx.send(ToHost::Hello);
    }
    pub fn done(&self) {
        let _ = self.tx.send(ToHost::Done);
    }
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.stop.notify_one();
    }
}

/// The messages in a guest's own link loop, shared between connection attempts so a drop loses nothing.
pub struct GuestCore {
    pub name: String,
    pub gid: String,
    pub w: [u8; 32],
    /// A code whose password number is still to be worked out: `run_guest` does it first, off the thread that started the guest.
    pub from_code: Option<crate::code::ShareCode>,
    pub max_tries: u32,
    pub handshake_ms: u64,
}

/// One link's life: prove, join, then read and write until something breaks. Returns how it ended.
pub enum LinkEnd {
    /// The sharer said goodbye (or turned us away): do not come back.
    Bye(ByeWhy),
    /// The code was wrong or the guesses ran out.
    Wrong,
    Broken,
    Never,
}

impl GuestCore {
    pub fn new(name: &str, gid: &str, w: [u8; 32]) -> GuestCore {
        GuestCore { name: name.into(), gid: gid.into(), w, from_code: None, max_tries: crate::code::MAX_WRONG, handshake_ms: crate::patience::ms(20_000) }
    }
}

/// Runs a guest over a source of connections (`dial` makes the next one). Reconnects after a drop until the review ends.
pub fn run_guest<F, Fut>(rt: &tokio::runtime::Handle, mut core: GuestCore, mut dial: F, emit: impl Fn(GuestEvent) + Send + Sync + 'static, find_ms: u64) -> GuestHandle
where
    F: FnMut() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Option<Channel>> + Send + 'static,
{
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ToHost>();
    let stop = Arc::new(Notify::new());
    let stopped = Arc::new(AtomicBool::new(false));
    let handle = GuestHandle { tx, stop: stop.clone(), stopped: stopped.clone() };
    let emit: Arc<dyn Fn(GuestEvent) + Send + Sync> = Arc::new(emit);
    rt.spawn(async move {
        emit(GuestEvent::Starting);
        emit(GuestEvent::Looking);
        if let Some(code) = core.from_code.take() {
            // Scrypt is slow on purpose: it runs on a thread for blocking work, never on the window's.
            let Ok(w) = tokio::task::spawn_blocking(move || crate::derive::secret_to_w(&code)).await else { return emit(GuestEvent::Offline) };
            core.w = w;
        }
        let tries = Arc::new(Mutex::new(0u32));
        // What was written and not yet acknowledged, by id, in order.
        let mut held: Vec<(String, Value)> = Vec::new();
        let mut joined_before = false;
        let started = tokio::time::Instant::now();
        let mut ever = false;
        loop {
            if stopped.load(Ordering::SeqCst) {
                emit(GuestEvent::Stopped);
                return;
            }
            let ch = tokio::select! {
                c = dial() => c,
                _ = stop.notified() => { emit(GuestEvent::Stopped); return; }
            };
            let Some(ch) = ch else {
                if !ever && started.elapsed() > Duration::from_millis(find_ms) {
                    emit(if *tries.lock().unwrap() > 0 { GuestEvent::Refused } else { GuestEvent::NoOne });
                    return;
                }
                if ever {
                    emit(GuestEvent::Trying);
                }
                tokio::time::sleep(Duration::from_millis(1500)).await;
                continue;
            };
            let t2 = tries.clone();
            let (max, em) = (core.max_tries, emit.clone());
            let checked = prove_as_receiver(ch, core.w, core.handshake_ms, move || {
                let mut t = t2.lock().unwrap();
                if *t >= max {
                    return false;
                }
                *t += 1;
                em(GuestEvent::Checking);
                true
            })
            .await;
            match checked {
                Checked::Failed => {
                    tokio::time::sleep(Duration::from_millis(1000)).await;
                    continue;
                }
                Checked::Wrong => {
                    let t = *tries.lock().unwrap();
                    let left = core.max_tries.saturating_sub(t);
                    if left == 0 {
                        emit(GuestEvent::Refused);
                        return;
                    }
                    emit(GuestEvent::Wrong { tries: t, left });
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                Checked::Yes { reader, writer, .. } => {
                    ever = true;
                    if joined_before {
                        emit(GuestEvent::Back);
                    }
                    let end = guest_link(&core, reader, writer, &mut rx, &mut held, &emit, &stop, &stopped, &mut joined_before).await;
                    match end {
                        LinkEnd::Bye(why) => {
                            emit(GuestEvent::Bye(why));
                            return;
                        }
                        _ if stopped.load(Ordering::SeqCst) => {
                            emit(GuestEvent::Stopped);
                            return;
                        }
                        _ => {
                            emit(GuestEvent::Trying);
                            tokio::time::sleep(Duration::from_millis(1000)).await;
                        }
                    }
                }
            }
        }
    });
    handle
}

#[allow(clippy::too_many_arguments)]
async fn guest_link(
    core: &GuestCore,
    mut reader: Reader,
    mut writer: Writer,
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<ToHost>,
    held: &mut Vec<(String, Value)>,
    emit: &Arc<dyn Fn(GuestEvent) + Send + Sync>,
    stop: &Arc<Notify>,
    stopped: &Arc<AtomicBool>,
    joined_before: &mut bool,
) -> LinkEnd {
    let send = |v: &Value| pack_json(v);
    if write_frame(&mut writer, K_JSON, &send(&json!({"t": "join", "name": core.name, "gid": core.gid}))).await.is_err() {
        return LinkEnd::Broken;
    }
    emit(GuestEvent::Knocking);
    // What was held back goes again, in order.
    for (_, m) in held.iter() {
        if write_frame(&mut writer, K_JSON, &send(m)).await.is_err() {
            return LinkEnd::Broken;
        }
    }
    let mut doc: Vec<u8> = Vec::new();
    // Reading runs on its own task so a half-read frame is never lost when something else is ready.
    let (ftx, mut frx) = tokio::sync::mpsc::unbounded_channel::<std::io::Result<(u8, Vec<u8>)>>();
    let reader_task = tokio::spawn(async move {
        loop {
            let r = read_frame(&mut reader, LIVE_MAX).await;
            let end = r.is_err();
            if ftx.send(r).is_err() || end {
                break;
            }
        }
    });
    let end = loop {
        tokio::select! {
            _ = stop.notified() => { break LinkEnd::Broken; }
            out = rx.recv() => {
                let Some(out) = out else { break LinkEnd::Broken };
                let m = match out {
                    ToHost::Point(m) => m,
                    ToHost::Hello => json!({"t": "hello"}),
                    ToHost::Done => json!({"t": "done"}),
                    ToHost::Item(m) => {
                        let id = match m.get("t").and_then(Value::as_str) {
                            Some("mark") => m["mark"]["id"].as_str().unwrap_or("").to_string(),
                            _ => m["id"].as_str().unwrap_or("").to_string(),
                        };
                        if !held.iter().any(|(i, _)| *i == id) { held.push((id, m.clone())); }
                        m
                    }
                };
                if write_frame(&mut writer, K_JSON, &send(&m)).await.is_err() { break LinkEnd::Broken; }
            }
            f = frx.recv() => {
                let Some(Ok((kind, body))) = f else { break LinkEnd::Broken };
                if kind == K_DOC {
                    if body.len() < 5 { break LinkEnd::Broken; }
                    let (flags, seq) = (body[0], u32::from_be_bytes([body[1], body[2], body[3], body[4]]));
                    if flags & 1 != 0 { doc.clear(); }
                    doc.extend_from_slice(&body[5..]);
                    if doc.len() > crate::proto::MAX_BYTES as usize { break LinkEnd::Broken; }
                    if flags & 2 != 0 { emit(GuestEvent::Doc { bytes: std::mem::take(&mut doc), seq }); }
                    continue;
                }
                if kind == K_PIX {
                    emit(GuestEvent::InkPixels(body));
                    continue;
                }
                if kind != K_JSON { break LinkEnd::Broken; }
                let Some(m) = unpack_json(&body) else { break LinkEnd::Broken };
                match m.get("t").and_then(Value::as_str) {
                    Some("admitted") => {
                        *joined_before = true;
                        emit(GuestEvent::Admitted { seat: m["seat"].as_u64().unwrap_or(0) as usize, name: m["name"].as_str().unwrap_or("").to_string() });
                    }
                    Some("ack") => {
                        let ids: Vec<&str> = m["ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                        held.retain(|(i, _)| !ids.contains(&i.as_str()));
                    }
                    Some("bye") => break LinkEnd::Bye(m["why"].as_str().and_then(ByeWhy::from_name).unwrap_or(ByeWhy::Ended)),
                    Some("pointer") => emit(GuestEvent::Pointer { n: m["n"].as_f64().unwrap_or(0.0), x: m["x"].as_f64().unwrap_or(0.0), y: m["y"].as_f64().unwrap_or(0.0), off: m["off"] == json!(true) }),
                    Some("look") => emit(GuestEvent::Look(m["look"].clone())),
                    Some("ink") => emit(GuestEvent::Ink(m)),
                    Some("patch") => emit(GuestEvent::Patch { seq: m["seq"].as_u64().unwrap_or(0) as u32, patches: m["patches"].clone() }),
                    _ => {}
                }
            }
        }
    };
    reader_task.abort();
    let _ = stopped;
    end
}
