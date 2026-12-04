//! Send with a code and Receive with a code as jobs (`src/share/swarm.ts`): make a code, bring up an endpoint, announce, wait for the
//! person, and tell the app what happens. The conversation itself is `proto.rs`; the network is `net.rs`.

use crate::code::{MAX_WRONG, ShareCode, format_code, make_code};
use crate::derive::secret_to_w;
use crate::events::{ReceiveEvent, SendEvent};
use crate::net::{self, ALPN_SHARE, Direct, Network};
use crate::proto::{ReceiverOptions, SenderOptions, ShareReceiver, ShareSender};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::Handle;
use tokio::sync::Notify;

pub const SEND_EXPIRY_MS: u64 = 10 * 60_000;
pub const SEND_ANNOUNCE_MS: u64 = 30_000;
pub const RECEIVE_FIND_MS: u64 = 30_000;

/// Stops a job. Safe to call any number of times.
#[derive(Clone)]
pub struct Job {
    cancel: Arc<Notify>,
    over: Arc<AtomicBool>,
}

impl Job {
    fn new() -> Job {
        Job { cancel: Arc::new(Notify::new()), over: Arc::new(AtomicBool::new(false)) }
    }
    pub fn cancel(&self) {
        if !self.over.load(Ordering::SeqCst) {
            self.cancel.notify_one();
        }
    }
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }
}

pub struct SendJobOptions {
    pub network: Network,
    pub direct: Direct,
    pub bytes: Vec<u8>,
    pub expiry_ms: u64,
    pub announce_ms: u64,
    /// Tests only: a code you choose.
    pub code: Option<ShareCode>,
    pub max_wrong: u32,
    pub handshake_ms: u64,
}

impl SendJobOptions {
    pub fn new(network: Network, bytes: Vec<u8>) -> SendJobOptions {
        SendJobOptions { network, direct: Direct::default(), bytes, expiry_ms: crate::patience::ms(SEND_EXPIRY_MS), announce_ms: crate::patience::ms(SEND_ANNOUNCE_MS), code: None, max_wrong: MAX_WRONG, handshake_ms: crate::patience::ms(20_000) }
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Makes a code and waits for somebody to use it. The events say what happens; the job stops it.
pub fn start_send(rt: &Handle, o: SendJobOptions, emit: impl Fn(SendEvent) + Send + Sync + 'static) -> Job {
    let job = Job::new();
    let j = job.clone();
    let emit: Arc<dyn Fn(SendEvent) + Send + Sync> = Arc::new(emit);
    rt.spawn(async move {
        let say = {
            let (over, emit) = (j.over.clone(), emit.clone());
            move |e: SendEvent| {
                if over.load(Ordering::SeqCst) {
                    return;
                }
                let end = matches!(e, SendEvent::Sent | SendEvent::Burned | SendEvent::Stopped | SendEvent::Expired | SendEvent::Offline);
                if end {
                    over.store(true, Ordering::SeqCst);
                }
                emit(e);
            }
        };
        say(SendEvent::Starting);
        let code = o.code.clone().unwrap_or_else(make_code);
        let c2 = code.clone();
        let Ok(w) = tokio::task::spawn_blocking(move || secret_to_w(&c2)).await else { return say(SendEvent::Offline) };
        let key = net::endpoint_key(&code.meet);
        let Ok(ep) = net::bind(&o.network, Some(key), &[ALPN_SHARE], &o.direct).await else { return say(SendEvent::Offline) };
        o.direct.announce(&ep);
        // Announcing is what makes the code usable, so say nothing about it until that has finished.
        if !net::online(&ep, &o.network, &o.direct, o.announce_ms).await {
            say(SendEvent::Offline);
            ep.close().await;
            return;
        }
        let mut so = SenderOptions::new(o.bytes, w);
        so.max_wrong = o.max_wrong;
        so.handshake_ms = o.handshake_ms;
        // The sender's own events go through `say`, with Stopped turned into Expired when the clock ran out.
        let expired = Arc::new(AtomicBool::new(false));
        let sender = {
            let (say, expired) = (say.clone(), expired.clone());
            ShareSender::new(so, move |e| say(if e == SendEvent::Stopped && expired.load(Ordering::SeqCst) { SendEvent::Expired } else { e }))
        };
        say(SendEvent::Ready { code: format_code(&code), expires_at_ms: now_ms() + o.expiry_ms });
        let acceptor = {
            let (ep, sender) = (ep.clone(), sender.clone());
            tokio::spawn(async move {
                while let Some(ch) = net::accept(&ep).await {
                    let s = sender.clone();
                    tokio::spawn(async move { s.accept(ch).await });
                }
            })
        };
        let deadline = tokio::time::Instant::now() + Duration::from_millis(o.expiry_ms);
        let mut finished = tokio::time::interval(Duration::from_millis(100));
        loop {
            tokio::select! {
                _ = j.cancel.notified() => { sender.stop(); break; }
                _ = tokio::time::sleep_until(deadline), if !expired.load(Ordering::SeqCst) => {
                    // Somebody with the right code is mid-way through receiving: let them finish, then expire.
                    if sender.busy() { tokio::time::sleep(Duration::from_secs(5)).await; }
                    expired.store(true, Ordering::SeqCst);
                    sender.stop();
                    break;
                }
                _ = finished.tick() => { if sender.finished() { break; } }
            }
        }
        // A moment, so the last message of a finished transfer is not cut off by the connection closing.
        tokio::time::sleep(Duration::from_millis(300)).await;
        acceptor.abort();
        j.over.store(true, Ordering::SeqCst);
        ep.close().await;
    });
    job
}

pub struct ReceiveJobOptions {
    pub network: Network,
    pub direct: Direct,
    pub code: ShareCode,
    pub find_ms: u64,
    pub max_tries: u32,
    pub handshake_ms: u64,
}

impl ReceiveJobOptions {
    pub fn new(network: Network, code: ShareCode) -> ReceiveJobOptions {
        ReceiveJobOptions { network, direct: Direct::default(), code, find_ms: crate::patience::ms(RECEIVE_FIND_MS), max_tries: MAX_WRONG, handshake_ms: crate::patience::ms(20_000) }
    }
}

/// Looks for the sender by the code's meeting words, and checks the secret words with them over the connection.
pub fn start_receive(rt: &Handle, o: ReceiveJobOptions, emit: impl Fn(ReceiveEvent) + Send + Sync + 'static) -> Job {
    let job = Job::new();
    let j = job.clone();
    let emit: Arc<dyn Fn(ReceiveEvent) + Send + Sync> = Arc::new(emit);
    rt.spawn(async move {
        let say = {
            let (over, emit) = (j.over.clone(), emit.clone());
            move |e: ReceiveEvent| {
                if over.load(Ordering::SeqCst) {
                    return;
                }
                if matches!(e, ReceiveEvent::Received { .. } | ReceiveEvent::Refused | ReceiveEvent::Stopped | ReceiveEvent::NoOne | ReceiveEvent::Offline) {
                    over.store(true, Ordering::SeqCst);
                }
                emit(e);
            }
        };
        say(ReceiveEvent::Starting);
        let code = o.code.clone();
        let Ok(w) = tokio::task::spawn_blocking(move || secret_to_w(&code)).await else { return say(ReceiveEvent::Offline) };
        let Ok(ep) = net::bind(&o.network, None, &[ALPN_SHARE], &o.direct).await else { return say(ReceiveEvent::Offline) };
        if !net::online(&ep, &o.network, &o.direct, 15_000).await {
            say(ReceiveEvent::Offline);
            ep.close().await;
            return;
        }
        let mut ro = ReceiverOptions::new(w);
        ro.max_tries = o.max_tries;
        ro.handshake_ms = o.handshake_ms;
        let receiver = {
            let say = say.clone();
            ShareReceiver::new(ro, move |e| say(e))
        };
        say(ReceiveEvent::Looking);
        let finder = {
            let (ep, receiver, meet, direct) = (ep.clone(), receiver.clone(), o.code.meet.clone(), o.direct.clone());
            tokio::spawn(async move {
                while !receiver.finished() {
                    // Not there yet (not announced, or not started): look again shortly.
                    match net::dial(&ep, &meet, ALPN_SHARE, &direct).await {
                        Ok(ch) => receiver.attach(ch).await,
                        Err(_) => tokio::time::sleep(Duration::from_millis(1500)).await,
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            })
        };
        let mut deadline = tokio::time::Instant::now() + Duration::from_millis(o.find_ms);
        loop {
            tokio::select! {
                _ = j.cancel.notified() => { receiver.stop(); break; }
                _ = tokio::time::sleep_until(deadline) => {
                    // Somebody is sending, so it is not over yet: look again shortly.
                    if receiver.in_touch() { deadline = tokio::time::Instant::now() + Duration::from_secs(5); continue; }
                    // Tried and refused at least once means the answer is "that code did not work", not "nobody was there".
                    say(if receiver.tries_used() > 0 { ReceiveEvent::Refused } else { ReceiveEvent::NoOne });
                    receiver.stop();
                    break;
                }
                _ = tokio::time::sleep(Duration::from_millis(100)) => { if receiver.finished() { break; } }
            }
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        finder.abort();
        j.over.store(true, Ordering::SeqCst);
        ep.close().await;
    });
    job
}

// ---------------------------------------------------------------------------------------------------------- live review

use crate::live::{GuestCore, GuestEvent, GuestHandle, HostEvent, HostOptions, LiveHost, run_guest};
use crate::net::ALPN_REVIEW;

/// Starts a live review: makes a code, brings up the meeting place and tells the app when the code is ready. The first call works out
/// the code's password number, which takes a moment (it is made slow on purpose) and is worked out on a thread of its own.
pub fn start_host(rt: &Handle, network: Network, direct: Direct, code: Option<ShareCode>, emit: impl Fn(HostEvent) + Send + Sync + 'static) -> (LiveHost, Job) {
    let job = Job::new();
    let j = job.clone();
    let code = code.unwrap_or_else(make_code);
    let emit: Arc<dyn Fn(HostEvent) + Send + Sync> = Arc::new(emit);
    let host = {
        let (emit, over) = (emit.clone(), j.over.clone());
        // The password number is slow to make (scrypt), so it is made on a thread for blocking work and set before the code is given out.
        LiveHost::new(HostOptions::new([0u8; 32]), move |e| {
            if matches!(e, HostEvent::Stopped) {
                over.store(true, Ordering::SeqCst);
            }
            emit(e)
        })
    };
    let h = host.clone();
    rt.spawn(async move {
        emit(HostEvent::Starting);
        let c2 = code.clone();
        let Ok(w) = tokio::task::spawn_blocking(move || secret_to_w(&c2)).await else { return emit(HostEvent::Offline) };
        h.set_secret(w);
        let Ok(ep) = net::bind(&network, Some(net::endpoint_key(&code.meet)), &[ALPN_REVIEW], &direct).await else { return emit(HostEvent::Offline) };
        direct.announce(&ep);
        if !net::online(&ep, &network, &direct, SEND_ANNOUNCE_MS).await {
            emit(HostEvent::Offline);
            ep.close().await;
            return;
        }
        emit(HostEvent::Ready { code: format_code(&code) });
        let acceptor = {
            let (ep, h) = (ep.clone(), h.clone());
            tokio::spawn(async move {
                while let Some(ch) = net::accept(&ep).await {
                    let h = h.clone();
                    tokio::spawn(async move { h.accept(ch).await });
                }
            })
        };
        j.cancel.notified().await;
        h.stop();
        tokio::time::sleep(Duration::from_millis(600)).await;
        acceptor.abort();
        j.over.store(true, Ordering::SeqCst);
        ep.close().await;
    });
    (host, job)
}

/// Joins a live review by its code and keeps the link up (finding it again after a drop) until the review ends or `stop` is called.
pub fn start_guest(rt: &Handle, network: Network, direct: Direct, code: ShareCode, name: &str, gid: &str, emit: impl Fn(GuestEvent) + Send + Sync + 'static) -> GuestHandle {
    // The password number is made inside the guest's own task, off the caller's thread.
    let mut core = GuestCore::new(name, gid, [0u8; 32]);
    core.from_code = Some(code.clone());
    let meet = code.meet.clone();
    let ep: Arc<tokio::sync::OnceCell<Option<iroh::Endpoint>>> = Arc::new(tokio::sync::OnceCell::new());
    let emit: Arc<dyn Fn(GuestEvent) + Send + Sync> = Arc::new(emit);
    let (net2, dir2, em2) = (network.clone(), direct.clone(), emit.clone());
    run_guest(
        rt,
        core,
        move || {
            let (ep, network, direct, meet, emit) = (ep.clone(), net2.clone(), dir2.clone(), meet.clone(), em2.clone());
            async move {
                let e = ep.get_or_init(|| async { net::bind(&network, None, &[ALPN_REVIEW], &direct).await.ok() }).await.clone();
                let Some(e) = e else {
                    emit(GuestEvent::Offline);
                    return None;
                };
                net::dial(&e, &meet, ALPN_REVIEW, &direct).await.ok()
            }
        },
        move |e| emit(e),
        crate::patience::ms(RECEIVE_FIND_MS),
    )
}
