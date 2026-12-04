//! A small command line for trying sharing between two processes on one machine (and for the tests that do): the app's own code,
//! with its events printed one to a line.
//!
//!   share-cli send <file>            prints `CODE <code>`, then what happens
//!   share-cli receive <code> <out>   writes the drawing to <out>
//!   share-cli host <file>            a live review: prints `CODE <code>`, lets everybody in, sends <file> as the drawing
//!   share-cli join <code> <name>     joins it, leaves a note, prints what arrives
//!
//! With `FL_SHARE_INK=1` the host also draws two strokes for a second and a half each once somebody is in (a line that grows, then a
//! pixel brush), through the same `InkPace` the app uses, and the guest prints each one as it arrives with the time it came (`INK` lines).
//!
//! `FL_SHARE_PATIENT=1` lifts every waiting limit (see `patience.rs`), so a busy machine cannot run a clock out.
//!
//! `FRAMELING_SHARE_DIRECT=<folder>` shares by the loopback with no servers; `FRAMELING_SHARE_NETWORK=public|local` picks the network.

use fl_share::code::parse_code;
use fl_share::events::{ReceiveEvent, SendEvent};
use fl_share::job::{ReceiveJobOptions, SendJobOptions, start_guest, start_host, start_receive, start_send};
use fl_share::ink::{InkPace, PixHead, Rect, pack_rects, unpack_rects};
use fl_share::live::{GuestEvent, HostEvent};
use fl_share::net::{Direct, Network};
use std::sync::mpsc::channel;
use std::time::Duration;

fn network() -> Network {
    Network::from_setting(&std::env::var("FRAMELING_SHARE_NETWORK").unwrap_or_else(|_| "public".into()))
}

/// A line that grows for a while, and then a pixel stroke, sent the way the app sends a pen that is down. Prints what went.
fn draw_strokes(host: fl_share::live::LiveHost) {
    let clock = std::time::Instant::now();
    let now = || clock.elapsed().as_secs_f64() * 1000.0;
    // 1. A line: the whole shape so far, every few milliseconds offered, as often as the pace allows.
    let mut pace = InkPace::new();
    let mut sent = 0;
    for n in 1..=300u32 {
        if pace.ready(now()) {
            let pts: Vec<f64> = (0..n).flat_map(|i| [i as f64, (i as f64 / 7.0).sin() * 20.0]).collect();
            let m = serde_json::json!({"t": "ink", "g": 1, "shapes": [{"n": n, "pts": pts}]});
            if let Some(size) = host.ink(&m) {
                pace.sent(now(), size);
                sent += 1;
                println!("HOSTINK {n}");
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    host.ink_end(1);
    println!("HOSTINK end {sent}");
    // 2. A pixel stroke: a block more each time, then its end.
    let head = PixHead { g: 2, f: 0.0, ps: 2.0, w: 512, h: 256, hide: None };
    let mut pace = InkPace::new();
    let mut at = 0u32;
    while at < 300 {
        if pace.ready(now()) {
            let rect = Rect { x: at, y: 10, w: 8, h: 8, rgba: vec![200; 8 * 8 * 4] };
            let bytes = pack_rects(&head, &[rect]);
            if host.ink_pixels(&bytes) {
                pace.sent(now(), bytes.len());
                println!("HOSTPIX {at}");
                at += 8;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    host.ink_end(2);
    std::thread::sleep(Duration::from_millis(600));
    host.stop();
}

fn main() {
    // The tests start these programs several at a time on whatever machine they are on: no clock of ours should end a conversation there.
    if std::env::var_os("FL_SHARE_PATIENT").is_some() {
        fl_share::patience::set(true);
    }
    let args: Vec<String> = std::env::args().collect();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let h = rt.handle().clone();
    let direct = Direct::from_env();
    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
    match arg(1).as_str() {
        "send" => {
            let bytes = std::fs::read(arg(2)).expect("the file");
            let (tx, rx) = channel();
            let mut o = SendJobOptions::new(network(), bytes);
            o.direct = direct;
            let _job = start_send(&h, o, move |e| {
                let _ = tx.send(e);
            });
            while let Ok(e) = rx.recv_timeout(fl_share::patience::duration(Duration::from_secs(600))) {
                match &e {
                    SendEvent::Ready { code, .. } => println!("CODE {code}"),
                    SendEvent::Progress { .. } => {}
                    other => println!("SEND {other:?}"),
                }
                if matches!(e, SendEvent::Sent | SendEvent::Burned | SendEvent::Stopped | SendEvent::Expired | SendEvent::Offline) {
                    break;
                }
            }
        }
        "receive" => {
            let code = parse_code(&arg(2)).expect("a code");
            let (tx, rx) = channel();
            let mut o = ReceiveJobOptions::new(network(), code);
            o.direct = direct;
            let _job = start_receive(&h, o, move |e| {
                let _ = tx.send(e);
            });
            while let Ok(e) = rx.recv_timeout(fl_share::patience::duration(Duration::from_secs(600))) {
                match e {
                    ReceiveEvent::Received { bytes } => {
                        std::fs::write(arg(3), &bytes).expect("write");
                        println!("RECEIVED {}", bytes.len());
                        break;
                    }
                    ReceiveEvent::Progress { .. } => {}
                    other => {
                        println!("RECEIVE {other:?}");
                        if matches!(other, ReceiveEvent::Refused | ReceiveEvent::NoOne | ReceiveEvent::Offline | ReceiveEvent::Stopped) {
                            break;
                        }
                    }
                }
            }
        }
        "host" => {
            let drawing = std::fs::read(arg(2)).expect("the file");
            let (tx, rx) = channel();
            let (host, _job) = start_host(&h, network(), direct, None, move |e| {
                let _ = tx.send(e);
            });
            let deadline = std::time::Instant::now() + fl_share::patience::duration(Duration::from_secs(600));
            let mut drawn = false;
            while let Ok(e) = rx.recv_timeout(Duration::from_secs(1)).or_else(|_| if std::time::Instant::now() < deadline { Ok(HostEvent::Starting) } else { Err(()) }) {
                match &e {
                    HostEvent::Ready { code } => println!("CODE {code}"),
                    HostEvent::Knock { conn, name } => {
                        println!("KNOCK {name}");
                        host.admit(*conn);
                    }
                    HostEvent::NeedDoc { seat } => {
                        host.send_doc(*seat, &drawing);
                        if std::env::var_os("FL_SHARE_INK").is_some() && !drawn {
                            drawn = true;
                            let h2 = host.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(800));
                                draw_strokes(h2);
                            });
                        }
                    }
                    HostEvent::Item { name, item, .. } => {
                        println!("ITEM {name} {}", item.to_json());
                        host.ack(0, &[item.id().to_string()]);
                        if matches!(item, fl_share::review::wire::ReviewItem::Note(_)) && std::env::var_os("FL_SHARE_INK").is_none() {
                            host.stop();
                        }
                    }
                    HostEvent::Starting => {}
                    other => println!("HOST {other:?}"),
                }
                if matches!(e, HostEvent::Stopped | HostEvent::Offline) {
                    // Stay until every reviewer has read the goodbye and hung up: quitting now could take the goodbye with it.
                    while host.links() > 0 {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    break;
                }
            }
        }
        "join" => {
            let code = parse_code(&arg(2)).expect("a code");
            let (tx, rx) = channel();
            let clock = std::time::Instant::now();
            let guest = start_guest(&h, network(), direct, code, &arg(3), &format!("gid-{}", std::process::id()), move |e| {
                let _ = tx.send(e);
            });
            while let Ok(e) = rx.recv_timeout(fl_share::patience::duration(Duration::from_secs(600))) {
                match &e {
                    GuestEvent::Doc { bytes, .. } => {
                        println!("DOC {}", bytes.len());
                        guest.item(serde_json::json!({"t": "note", "id": "n1", "x": 10, "y": 20, "text": "A note from the other process", "frame": 0}));
                    }
                    GuestEvent::Ink(m) => println!("INK {:.0} {}", clock.elapsed().as_secs_f64() * 1000.0, if m["end"] == serde_json::json!(true) { "end".to_string() } else { format!("{} {}", m["g"], m["shapes"][0]["n"]) }),
                    GuestEvent::InkPixels(b) => {
                        if let Some((head, rects)) = unpack_rects(b) {
                            println!("PIX {:.0} {} {}", clock.elapsed().as_secs_f64() * 1000.0, head.g, rects[0].x);
                        }
                    }
                    GuestEvent::Pointer { .. } | GuestEvent::Look(_) | GuestEvent::Patch { .. } => {}
                    other => println!("GUEST {other:?}"),
                }
                if matches!(e, GuestEvent::Bye(_) | GuestEvent::Refused | GuestEvent::NoOne | GuestEvent::Stopped) {
                    break;
                }
            }
        }
        _ => eprintln!("usage: share-cli send <file> | receive <code> <out> | host <file> | join <code> <name>"),
    }
    drop(rt);
}
