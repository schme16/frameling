//! Send with a code and Receive with a code over real iroh endpoints: two endpoints in this process, talking over the loopback with no
//! servers (`Direct`), and, when `FL_SHARE_ONLINE=1`, over the public relays and address service with nothing but the code.

use fl_share::code::{ShareCode, format_code, make_code, parse_code};
use fl_share::events::{ReceiveEvent, SendEvent};
use fl_share::job::{ReceiveJobOptions, SendJobOptions, start_receive, start_send};
use fl_share::net::{Direct, Network};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn drawing() -> Vec<u8> {
    (0..300_000u32).map(|i| (i.wrapping_mul(131) % 253) as u8).collect()
}

async fn until<T>(what: &str, ms: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(std::time::Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

struct Run {
    sends: Arc<Mutex<Vec<SendEvent>>>,
    gets: Arc<Mutex<Vec<ReceiveEvent>>>,
}

async fn share(network: Network, direct: Direct, wrong: Option<ShareCode>) -> (Run, Vec<u8>) {
    let bytes = drawing();
    let rt = tokio::runtime::Handle::current();
    let sends: Arc<Mutex<Vec<SendEvent>>> = Default::default();
    let gets: Arc<Mutex<Vec<ReceiveEvent>>> = Default::default();
    let mut so = SendJobOptions::new(network.clone(), bytes.clone());
    so.direct = direct.clone();
    let s2 = sends.clone();
    let _send = start_send(&rt, so, move |e| s2.lock().unwrap().push(e));
    let code = until("the code", 40_000, || sends.lock().unwrap().iter().find_map(|e| if let SendEvent::Ready { code, .. } = e { Some(code.clone()) } else { None })).await;
    let typed = match &wrong {
        Some(w) => format!("{} {}", parse_code(&code).unwrap().meet.join(" "), w.secret.join(" ")),
        None => code.to_uppercase().replace('-', " "),
    };
    let mut ro = ReceiveJobOptions::new(network, parse_code(&typed).unwrap());
    ro.direct = direct;
    ro.find_ms = 25_000;
    let g2 = gets.clone();
    let _get = start_receive(&rt, ro, move |e| g2.lock().unwrap().push(e));
    (Run { sends, gets }, bytes)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_endpoints_on_the_loopback_share_a_drawing_by_code() {
    let (run, bytes) = share(Network::Public, Direct::new(), None).await;
    let got = until("the drawing", 40_000, || run.gets.lock().unwrap().iter().find_map(|e| if let ReceiveEvent::Received { bytes } = e { Some(bytes.clone()) } else { None })).await;
    assert_eq!(got, bytes);
    until("the sender to hear it arrived", 10_000, || run.sends.lock().unwrap().contains(&SendEvent::Sent).then_some(())).await;
    let log = run.gets.lock().unwrap();
    assert_eq!(log.first(), Some(&ReceiveEvent::Starting));
    assert!(log.contains(&ReceiveEvent::Looking) && log.contains(&ReceiveEvent::Checking));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_wrong_secret_over_the_real_network_is_refused_and_gets_nothing() {
    let other = make_code();
    let (run, _) = share(Network::Public, Direct::new(), Some(other)).await;
    until("a refusal", 40_000, || run.gets.lock().unwrap().iter().any(|e| matches!(e, ReceiveEvent::Refused)).then_some(())).await;
    assert!(!run.gets.lock().unwrap().iter().any(|e| matches!(e, ReceiveEvent::Received { .. })));
    until("the code to burn", 10_000, || run.sends.lock().unwrap().contains(&SendEvent::Burned).then_some(())).await;
    let _ = format_code;
}

/// The relay path: nothing is told by hand. The sender publishes where it is to the address service, the receiver finds it from the code's
/// first two words alone, and the two meet through the relay or directly, whichever opens. Needs the internet, so it only runs when asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn over_the_public_relays_with_nothing_but_the_code() {
    if std::env::var("FL_SHARE_ONLINE").ok().as_deref() != Some("1") {
        eprintln!("skipped: set FL_SHARE_ONLINE=1 to run over the public relays");
        return;
    }
    let (run, bytes) = share(Network::Public, Direct::default(), None).await;
    let got = until("the drawing over the relays", 60_000, || run.gets.lock().unwrap().iter().find_map(|e| if let ReceiveEvent::Received { bytes } = e { Some(bytes.clone()) } else { None })).await;
    assert_eq!(got, bytes);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_review_over_real_endpoints() {
    use fl_share::job::{start_guest, start_host};
    use fl_share::live::{GuestEvent, HostEvent};
    let rt = tokio::runtime::Handle::current();
    let direct = Direct::new();
    let hlog: Arc<Mutex<Vec<HostEvent>>> = Default::default();
    let h2 = hlog.clone();
    let (host, job) = start_host(&rt, Network::Public, direct.clone(), None, move |e| h2.lock().unwrap().push(e));
    let code = until("the code", 20_000, || hlog.lock().unwrap().iter().find_map(|e| if let HostEvent::Ready { code } = e { Some(code.clone()) } else { None })).await;
    let glog: Arc<Mutex<Vec<GuestEvent>>> = Default::default();
    let g2 = glog.clone();
    let guest = start_guest(&rt, Network::Public, direct, parse_code(&code).unwrap(), "Sam", "gid-sam", move |e| g2.lock().unwrap().push(e));
    let conn = until("a knock", 20_000, || hlog.lock().unwrap().iter().find_map(|e| if let HostEvent::Knock { conn, .. } = e { Some(*conn) } else { None })).await;
    host.admit(conn);
    until("the request for the drawing", 10_000, || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::NeedDoc { .. })).then_some(())).await;
    host.send_doc(None, &drawing());
    let got = until("the drawing", 10_000, || glog.lock().unwrap().iter().find_map(|e| if let GuestEvent::Doc { bytes, .. } = e { Some(bytes.clone()) } else { None })).await;
    assert_eq!(got, drawing());
    guest.item(serde_json::json!({"t": "note", "id": "n1", "x": 1, "y": 2, "text": "over iroh"}));
    until("the note", 10_000, || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Item { .. })).then_some(())).await;
    host.stop();
    job.cancel();
    until("the end", 10_000, || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Bye(_))).then_some(())).await;
}
