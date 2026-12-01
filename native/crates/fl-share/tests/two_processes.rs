//! Two separate processes sharing a drawing and running a live review, the way two copies of the app do: over the loopback with no
//! servers (always), and over the public relays with nothing but the code (when `FL_SHARE_ONLINE=1`).

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

const CLI: &str = env!("CARGO_BIN_EXE_share_cli");

fn spawn(args: &[&str], direct: Option<&std::path::Path>) -> (Child, Receiver<String>) {
    let mut c = Command::new(CLI);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::null());
    match direct {
        Some(d) => c.env("FRAMELING_SHARE_DIRECT", d),
        None => c.env_remove("FRAMELING_SHARE_DIRECT"),
    };
    let mut child = c.spawn().unwrap();
    let out = child.stdout.take().unwrap();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(l);
        }
    });
    (child, rx)
}

fn wait_for(rx: &Receiver<String>, starts: &str) -> String {
    wait_for_any(rx, &[starts])
}

fn wait_for_any(rx: &Receiver<String>, starts: &[&str]) -> String {
    // Only a stuck run reaches this. Each wait ends the moment its line arrives, but a machine under heavy load (other builds, a busy test run) can
    // take minutes over what takes half a second alone, so the allowance is generous and grows with the load.
    let load = std::fs::read_to_string("/proc/loadavg").ok().and_then(|t| t.split_whitespace().next().and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0);
    let cpus = std::thread::available_parallelism().map(|n| n.get() as f64).unwrap_or(4.0);
    let end = std::time::Instant::now() + Duration::from_secs_f64((120.0 * (1.0 + load / cpus)).clamp(120.0, 900.0));
    while std::time::Instant::now() < end {
        if let Ok(l) = rx.recv_timeout(Duration::from_millis(200)) {
            if starts.iter().any(|s| l.starts_with(s)) {
                return l;
            }
        }
    }
    panic!("no line starting {starts:?}");
}

fn drawing(dir: &std::path::Path) -> (std::path::PathBuf, Vec<u8>) {
    let bytes: Vec<u8> = (0..250_000u32).map(|i| (i.wrapping_mul(97) % 241) as u8).collect();
    let p = dir.join("drawing.bin");
    std::fs::write(&p, &bytes).unwrap();
    (p, bytes)
}

fn run(direct: bool) {
    let dir = std::env::temp_dir().join(format!("fl-two-{}-{direct}", std::process::id()));
    let book = dir.join("book");
    std::fs::create_dir_all(&dir).unwrap();
    let d = direct.then_some(book.as_path());
    let (file, bytes) = drawing(&dir);

    // Send with a code, in one process, and receive in another.
    let (mut sender, srx) = spawn(&["send", file.to_str().unwrap()], d);
    let code = wait_for(&srx, "CODE ")["CODE ".len()..].to_string();
    let out = dir.join("got.bin");
    let (mut receiver, rrx) = spawn(&["receive", &code, out.to_str().unwrap()], d);
    wait_for(&rrx, "RECEIVED");
    assert_eq!(std::fs::read(&out).unwrap(), bytes);
    wait_for(&srx, "SEND Sent");

    // A live review, in two more.
    let (mut host, hrx) = spawn(&["host", file.to_str().unwrap()], d);
    let code = wait_for(&hrx, "CODE ")["CODE ".len()..].to_string();
    let (mut guest, grx) = spawn(&["join", &code, "Sam"], d);
    wait_for(&hrx, "KNOCK Sam");
    wait_for(&grx, "DOC 250000");
    let item = wait_for(&hrx, "ITEM Sam");
    assert!(item.contains("A note from the other process"), "{item}");
    // The host stopping ends the guest's side. On a machine so busy that the link closes before the goodbye is read, the guest reports that
    // nobody is there any more instead: the same ending, told another way.
    wait_for_any(&grx, &["GUEST Bye", "GUEST NoOne"]);
    for c in [&mut sender, &mut receiver, &mut host, &mut guest] {
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_processes_share_and_review_over_the_loopback() {
    run(true);
}

#[test]
fn two_processes_share_and_review_over_the_public_relays() {
    if std::env::var("FL_SHARE_ONLINE").ok().as_deref() != Some("1") {
        eprintln!("skipped: set FL_SHARE_ONLINE=1 to run over the public relays");
        return;
    }
    run(false);
}
