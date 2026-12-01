//! A whole live review in memory: a sharer, up to four reviewers, the knock, the drawing and its patches going out, pointers and
//! notes coming back, the link dropping and coming back as the same person, and a stranger with the wrong code.

use fl_share::live::{GuestCore, GuestEvent, HostEvent, HostOptions, LiveHost, run_guest};
use fl_share::proto::Channel;
use fl_share::review::wire::{ByeWhy, ReviewItem};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{duplex, split};

fn w(n: u8) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[31] = n;
    b
}

type Log<T> = Arc<Mutex<Vec<T>>>;

async fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    // Only a stuck test ever reaches this; a machine under heavy load needs far longer than a quiet one does.
    let end = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(std::time::Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn pair() -> (Channel, Channel) {
    let (a, b) = duplex(256 * 1024);
    let ((ar, aw), (br, bw)) = (split(a), split(b));
    (Channel::new(ar, aw, b"link".to_vec()), Channel::new(br, bw, b"link".to_vec()))
}

fn host(pw: u8) -> (LiveHost, Log<HostEvent>) {
    let log: Log<HostEvent> = Default::default();
    let l = log.clone();
    (LiveHost::new(HostOptions::new(w(pw)), move |e| l.lock().unwrap().push(e)), log)
}

/// A guest whose every dial is a new connection to `host`.
fn guest(host: &LiveHost, pw: u8, name: &str, gid: &str) -> (fl_share::live::GuestHandle, Log<GuestEvent>) {
    let log: Log<GuestEvent> = Default::default();
    let l = log.clone();
    let h = host.clone();
    let rt = tokio::runtime::Handle::current();
    let handle = run_guest(
        &rt,
        GuestCore::new(name, gid, w(pw)),
        move || {
            let h = h.clone();
            async move {
                let (mine, theirs) = pair();
                tokio::spawn(async move { h.accept(theirs).await });
                Some(mine)
            }
        },
        move |e| l.lock().unwrap().push(e),
        5_000,
    );
    (handle, log)
}

fn knock(log: &Log<HostEvent>, n: usize) -> u64 {
    let _ = n;
    log.lock().unwrap().iter().rev().find_map(|e| if let HostEvent::Knock { conn, .. } = e { Some(*conn) } else { None }).unwrap_or(0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reviewer_knocks_is_let_in_gets_the_drawing_and_patches_and_leaves_notes() {
    let (h, hlog) = host(7);
    let (g, glog) = guest(&h, 7, "Sam", "gid-sam");
    let conn = until("a knock", || (knock(&hlog, 0) != 0).then(|| knock(&hlog, 0))).await;
    assert!(hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Knock { name, .. } if name == "Sam")));
    h.admit(conn);
    until("seated", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Seated { seat: 0, returning: false, .. })).then_some(())).await;
    until("a request for the drawing", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::NeedDoc { seat: Some(0) })).then_some(())).await;
    // A drawing big enough to come in several pieces, then a patch.
    let doc: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    h.send_doc(Some(0), &doc);
    h.send_patches(json!([{"op": "replace", "path": ["name"], "value": "Hero"}]));
    h.pointer(1, 10.0, 20.0, false);
    let got = until("the drawing", || glog.lock().unwrap().iter().find_map(|e| if let GuestEvent::Doc { bytes, .. } = e { Some(bytes.clone()) } else { None })).await;
    assert_eq!(got, doc);
    until("the patch", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Patch { seq: 1, .. })).then_some(())).await;
    until("the pointer", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Pointer { x, .. } if *x == 10.0)).then_some(())).await;
    assert!(glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Admitted { seat: 0, .. })));

    // A note from the reviewer reaches the sharer's side as an event, cleaned, with the sharer's own clock.
    g.item(json!({"t": "note", "id": "n1", "x": 5, "y": 6, "text": "Fix the\u{200b} eye", "frame": 2, "at": 1}));
    g.point(1, 3.0, 4.0, false);
    let item = until("the note", || hlog.lock().unwrap().iter().find_map(|e| if let HostEvent::Item { item, .. } = e { Some(item.clone()) } else { None })).await;
    let ReviewItem::Note(n) = item else { panic!("a note") };
    assert_eq!((n.text.as_str(), n.frame), ("Fix the eye", Some(2)));
    h.ack(0, &["n1".to_string()]);
    until("the pointer back", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Pointer { seat: 0, x, .. } if *x == 3.0)).then_some(())).await;

    // The window stops a review from its own thread, with no runtime in hand.
    let h2 = h.clone();
    std::thread::spawn(move || h2.stop()).join().unwrap();
    until("the goodbye", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Bye(ByeWhy::Ended))).then_some(())).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_knock_is_told_plainly_and_a_fifth_reviewer_finds_it_full() {
    let (h, hlog) = host(7);
    let (_g, glog) = guest(&h, 7, "Nope", "gid-nope");
    let conn = until("a knock", || (knock(&hlog, 0) != 0).then(|| knock(&hlog, 0))).await;
    h.refuse(conn);
    until("refused", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Bye(ByeWhy::Refused))).then_some(())).await;
    let mut keep = Vec::new();
    for i in 0..4 {
        // Count the knocks first: on a busy machine the new reviewer can knock before the line after it runs, and a count taken then would wait forever.
        let before = hlog.lock().unwrap().iter().filter(|e| matches!(e, HostEvent::Knock { .. })).count();
        let (g, l) = guest(&h, 7, &format!("Rev{i}"), &format!("gid-{i}"));
        until("a knock", || (hlog.lock().unwrap().iter().filter(|e| matches!(e, HostEvent::Knock { .. })).count() > before).then_some(())).await;
        h.admit(knock(&hlog, 0));
        until("a seat", || l.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Admitted { .. })).then_some(())).await;
        keep.push(g);
    }
    let (_g, full) = guest(&h, 7, "Fifth", "gid-5");
    until("full", || full.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Bye(ByeWhy::Full))).then_some(())).await;
    assert_eq!(h.present().len(), 4);
    h.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dropped_link_comes_back_as_the_same_person_with_no_knock_and_unacknowledged_notes_go_again() {
    let (h, hlog) = host(7);
    let (g, glog) = guest(&h, 7, "Sam", "gid-sam");
    h.admit(until("a knock", || (knock(&hlog, 0) != 0).then(|| knock(&hlog, 0))).await);
    until("seated", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Seated { .. })).then_some(())).await;
    h.drop_links();
    until("left", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Left { seat: 0, .. })).then_some(())).await;
    // The guest tries again, and the host knows the gid: same seat, no knock.
    until("back", || glog.lock().unwrap().iter().filter(|e| matches!(e, GuestEvent::Admitted { .. })).count().ge(&1).then_some(())).await;
    g.item(json!({"t": "note", "id": "n7", "x": 1, "y": 2, "text": "after the drop"}));
    until("the note", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Item { .. })).then_some(())).await;
    let knocks = hlog.lock().unwrap().iter().filter(|e| matches!(e, HostEvent::Knock { .. })).count();
    assert_eq!(knocks, 1);
    h.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_wrong_code_gets_nothing_and_three_wrong_tries_close_the_door() {
    let (h, hlog) = host(7);
    let (_g, glog) = guest(&h, 8, "Stranger", "gid-x");
    until("refused", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Refused)).then_some(())).await;
    assert!(!hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::Knock { .. })));
    assert!(hlog.lock().unwrap().contains(&HostEvent::Burned));
    // A guest with the right code is no longer let in at all.
    let (_g2, glog2) = guest(&h, 7, "Late", "gid-late");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!glog2.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Admitted { .. })));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stroke_in_progress_reaches_the_reviewer_newest_first_and_its_end_comes_before_the_patch() {
    use fl_share::ink::{PixHead, Rect, pack_rects};
    let (h, hlog) = host(7);
    let (_g, glog) = guest(&h, 7, "Sam", "gid-sam");
    h.admit(until("a knock", || (knock(&hlog, 0) != 0).then(|| knock(&hlog, 0))).await);
    until("a request for the drawing", || hlog.lock().unwrap().iter().any(|e| matches!(e, HostEvent::NeedDoc { seat: Some(0) })).then_some(())).await;
    h.send_doc(Some(0), &[1, 2, 3]);
    until("the drawing", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Doc { .. })).then_some(())).await;

    // A line that grows: each message is the whole line so far, and the newest is the one that counts.
    for n in 1..=5 {
        assert!(h.ink(&json!({"t": "ink", "g": 1, "shapes": [{"n": n}]})).is_some());
    }
    // Blocks of a pixel stroke arrive in order, every one.
    let head = PixHead { g: 2, f: 0.0, ps: 1.0, w: 64, h: 64, hide: None };
    for x in 0..4u32 {
        assert!(h.ink_pixels(&pack_rects(&head, &[Rect { x: x * 4, y: 0, w: 4, h: 4, rgba: vec![9; 64] }])));
    }
    // Whatever the link has room for arrives (the newest line, every block); then the stroke lands.
    until("the newest line and the blocks", || {
        let log = glog.lock().unwrap();
        let newest = log.iter().any(|e| matches!(e, GuestEvent::Ink(m) if m["shapes"][0]["n"] == json!(5)));
        let blocks = log.iter().filter(|e| matches!(e, GuestEvent::InkPixels(_))).count();
        (newest && blocks == 4).then_some(())
    })
    .await;
    // Its end goes ahead of the patch, so the picture is never drawn twice.
    h.ink_end(1);
    h.send_patches(json!([{"op": "replace", "path": ["name"], "value": "Hero"}]));
    until("the patch", || glog.lock().unwrap().iter().any(|e| matches!(e, GuestEvent::Patch { .. })).then_some(())).await;
    let log = glog.lock().unwrap().clone();
    let last_line = log.iter().rev().find_map(|e| if let GuestEvent::Ink(m) = e { m["shapes"][0]["n"].as_u64() } else { None }).expect("a line");
    assert_eq!(last_line, 5, "the newest is never lost behind an older one");
    let pix: Vec<u32> = log.iter().filter_map(|e| if let GuestEvent::InkPixels(b) = e { fl_share::ink::unpack_rects(b).map(|(_, r)| r[0].x) } else { None }).collect();
    assert_eq!(pix, [0, 4, 8, 12]);
    let at = |f: &dyn Fn(&GuestEvent) -> bool| log.iter().position(f).unwrap();
    assert!(at(&|e| matches!(e, GuestEvent::Ink(m) if m["end"] == json!(true))) < at(&|e| matches!(e, GuestEvent::Patch { .. })));
    h.stop();
}

#[test]
fn a_reviewer_far_behind_on_a_pixel_stroke_is_asked_to_be_told_again() {
    let l = fl_share::live::Lanes::new();
    // Nothing is queued for somebody who has not been given the drawing.
    assert!(l.ink_pixels(vec![0; 10]));
    l.doc(&[1], 0);
    for _ in 0..fl_share::live::MAX_INK_QUEUE {
        assert!(l.ink_pixels(vec![0; 10]));
    }
    assert!(!l.ink_pixels(vec![0; 10]), "the queue is cleared and the sender is told to say the stroke again");
    assert!(l.ink_pixels(vec![0; 10]));
    // Too big for a frame: not sent.
    assert!(!l.ink_pixels(vec![0; fl_share::live::LIVE_MAX + 1]));
    assert!(l.ink(&json!({"t": "ink", "g": 1, "shapes": []})).is_some());
    let huge: Vec<u32> = (0..60_000).collect();
    assert!(l.ink(&json!({"t": "ink", "g": 1, "shapes": [{"pts": huge}]})).is_none(), "a message too big to send is left for the patch");
}
