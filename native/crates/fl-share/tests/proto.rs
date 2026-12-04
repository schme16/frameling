//! The conversation of Send with a code and Receive with a code, run over in-memory pairs: the right code, the wrong one, a man in the
//! middle, and a stranger who is not speaking our protocol.

use fl_share::events::{ReceiveEvent, SendEvent};
use fl_share::proto::{Channel, ReceiverOptions, SenderOptions, ShareReceiver, ShareSender};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncWriteExt, duplex, split};

fn w(n: u8) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[31] = n;
    b
}

type Log<T> = Arc<Mutex<Vec<T>>>;

fn sender(bytes: Vec<u8>, pw: u8) -> (ShareSender, Log<SendEvent>) {
    let log: Log<SendEvent> = Default::default();
    let l = log.clone();
    let mut o = SenderOptions::new(bytes, w(pw));
    o.handshake_ms = 3000;
    (ShareSender::new(o, move |e| l.lock().unwrap().push(e)), log)
}

fn receiver(pw: u8) -> (ShareReceiver, Log<ReceiveEvent>) {
    let log: Log<ReceiveEvent> = Default::default();
    let l = log.clone();
    let mut o = ReceiverOptions::new(w(pw));
    o.handshake_ms = 3000;
    (ShareReceiver::new(o, move |e| l.lock().unwrap().push(e)), log)
}

/// A connected pair: what one writes the other reads. `bind_a` and `bind_b` are the two ends' view of the channel.
fn pair(bind_a: &[u8], bind_b: &[u8]) -> (Channel, Channel) {
    let (a, b) = duplex(64 * 1024);
    let ((ar, aw), (br, bw)) = (split(a), split(b));
    (Channel::new(ar, aw, bind_a.to_vec()), Channel::new(br, bw, bind_b.to_vec()))
}

fn drawing() -> Vec<u8> {
    (0..200_000u32).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
}

#[tokio::test]
async fn the_right_code_gets_the_whole_drawing() {
    let bytes = drawing();
    let (s, slog) = sender(bytes.clone(), 7);
    let (r, rlog) = receiver(7);
    let (ca, cb) = pair(b"same", b"same");
    let (s2, r2) = (s.clone(), r.clone());
    let ts = tokio::spawn(async move { s2.accept(cb).await });
    let tr = tokio::spawn(async move { r2.attach(ca).await });
    ts.await.unwrap();
    tr.await.unwrap();
    let got = rlog.lock().unwrap().iter().find_map(|e| if let ReceiveEvent::Received { bytes } = e { Some(bytes.clone()) } else { None });
    assert_eq!(got.as_deref(), Some(bytes.as_slice()));
    let sl = slog.lock().unwrap();
    assert!(sl.contains(&SendEvent::Connected) && sl.contains(&SendEvent::Sent), "{sl:?}");
    assert!(s.finished() && r.finished());
}

#[tokio::test]
async fn a_wrong_code_gets_nothing_and_three_wrong_tries_retire_it() {
    let (s, slog) = sender(drawing(), 7);
    let (r, rlog) = receiver(8);
    for _ in 0..3 {
        let (ca, cb) = pair(b"same", b"same");
        let s2 = s.clone();
        let ts = tokio::spawn(async move { s2.accept(cb).await });
        // Each receiver here is new, as each try is a new person.
        let (r1, _) = receiver(8);
        r1.attach(ca).await;
        ts.await.unwrap();
    }
    let sl = slog.lock().unwrap();
    assert_eq!(*sl, vec![SendEvent::Wrong { tries: 1, left: 2 }, SendEvent::Wrong { tries: 2, left: 1 }, SendEvent::Burned]);
    drop(sl);
    assert!(s.finished());
    // A burned code does not even answer, and the receiver sees no drawing.
    let (ca, cb) = pair(b"same", b"same");
    let s2 = s.clone();
    tokio::spawn(async move { s2.accept(cb).await });
    r.attach(ca).await;
    assert!(!rlog.lock().unwrap().iter().any(|e| matches!(e, ReceiveEvent::Received { .. })));
}

#[tokio::test]
async fn the_receiver_stops_asking_after_three_wrong_answers() {
    let (r, rlog) = receiver(8);
    for _ in 0..3 {
        let (s, _) = sender(drawing(), 7);
        let (ca, cb) = pair(b"same", b"same");
        let ts = tokio::spawn(async move { s.accept(cb).await });
        r.attach(ca).await;
        ts.await.unwrap();
    }
    assert!(r.finished());
    let log = rlog.lock().unwrap();
    assert_eq!(log.iter().filter(|e| matches!(e, ReceiveEvent::Wrong { .. })).count(), 2);
    assert!(log.contains(&ReceiveEvent::Refused), "{log:?}");
}

#[tokio::test]
async fn somebody_in_the_middle_who_relays_gets_two_channels_and_neither_confirmation_matches() {
    // Same password on both ends, but the two ends see different channel bytes, as they would through a relaying stranger.
    let (s, slog) = sender(drawing(), 7);
    let (r, rlog) = receiver(7);
    let (ca, cb) = pair(b"one leg", b"the other leg");
    let s2 = s.clone();
    let ts = tokio::spawn(async move { s2.accept(cb).await });
    r.attach(ca).await;
    ts.await.unwrap();
    assert!(!rlog.lock().unwrap().iter().any(|e| matches!(e, ReceiveEvent::Received { .. })));
    assert_eq!(slog.lock().unwrap().first(), Some(&SendEvent::Wrong { tries: 1, left: 2 }));
}

#[tokio::test]
async fn a_stranger_who_does_not_speak_our_protocol_is_dropped_without_using_a_try() {
    let (s, slog) = sender(drawing(), 7);
    let (mut ca, cb) = pair(b"same", b"same");
    let s2 = s.clone();
    let ts = tokio::spawn(async move { s2.accept(cb).await });
    // A frame far bigger than a hello may be.
    ca.writer.write_all(&[1, 0, 0, 255, 255]).await.unwrap();
    ts.await.unwrap();
    assert!(slog.lock().unwrap().is_empty());
    assert_eq!(s.wrong_tries(), 0);
    assert!(!s.finished());
}

#[tokio::test]
async fn stopping_tells_the_app_once() {
    let (s, slog) = sender(drawing(), 7);
    s.stop();
    s.stop();
    assert_eq!(*slog.lock().unwrap(), vec![SendEvent::Stopped]);
}
