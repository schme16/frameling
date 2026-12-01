//! A small command line for trying sharing between two processes on one machine (and for the tests that do): the app's own code,
//! with its events printed one to a line.
//!
//!   share-cli send <file>            prints `CODE <code>`, then what happens
//!   share-cli receive <code> <out>   writes the drawing to <out>
//!   share-cli host <file>            a live review: prints `CODE <code>`, lets everybody in, sends <file> as the drawing
//!   share-cli join <code> <name>     joins it, leaves a note, prints what arrives
//!
//! `FRAMELING_SHARE_DIRECT=<folder>` shares by the loopback with no servers; `FRAMELING_SHARE_NETWORK=public|local` picks the network.

use fl_share::code::parse_code;
use fl_share::events::{ReceiveEvent, SendEvent};
use fl_share::job::{ReceiveJobOptions, SendJobOptions, start_guest, start_host, start_receive, start_send};
use fl_share::live::{GuestEvent, HostEvent};
use fl_share::net::{Direct, Network};
use std::sync::mpsc::channel;
use std::time::Duration;

fn network() -> Network {
    Network::from_setting(&std::env::var("FRAMELING_SHARE_NETWORK").unwrap_or_else(|_| "public".into()))
}

fn main() {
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
            while let Ok(e) = rx.recv_timeout(Duration::from_secs(600)) {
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
            while let Ok(e) = rx.recv_timeout(Duration::from_secs(600)) {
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
            let deadline = std::time::Instant::now() + Duration::from_secs(600);
            while let Ok(e) = rx.recv_timeout(Duration::from_secs(1)).or_else(|_| if std::time::Instant::now() < deadline { Ok(HostEvent::Starting) } else { Err(()) }) {
                match &e {
                    HostEvent::Ready { code } => println!("CODE {code}"),
                    HostEvent::Knock { conn, name } => {
                        println!("KNOCK {name}");
                        host.admit(*conn);
                    }
                    HostEvent::NeedDoc { seat } => host.send_doc(*seat, &drawing),
                    HostEvent::Item { name, item, .. } => {
                        println!("ITEM {name} {}", item.to_json());
                        host.ack(0, &[item.id().to_string()]);
                        if matches!(item, fl_share::review::wire::ReviewItem::Note(_)) {
                            host.stop();
                        }
                    }
                    HostEvent::Starting => {}
                    other => println!("HOST {other:?}"),
                }
                if matches!(e, HostEvent::Stopped | HostEvent::Offline) {
                    break;
                }
            }
        }
        "join" => {
            let code = parse_code(&arg(2)).expect("a code");
            let (tx, rx) = channel();
            let guest = start_guest(&h, network(), direct, code, &arg(3), &format!("gid-{}", std::process::id()), move |e| {
                let _ = tx.send(e);
            });
            while let Ok(e) = rx.recv_timeout(Duration::from_secs(600)) {
                match &e {
                    GuestEvent::Doc { bytes, .. } => {
                        println!("DOC {}", bytes.len());
                        guest.item(serde_json::json!({"t": "note", "id": "n1", "x": 10, "y": 20, "text": "A note from the other process", "frame": 0}));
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
