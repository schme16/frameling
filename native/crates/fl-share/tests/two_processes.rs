//! Two separate processes sharing a drawing and running a live review, the way two copies of the app do: over the loopback with no
//! servers (always), and over the public relays with nothing but the code (when `FL_SHARE_ONLINE=1`).

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

const CLI: &str = env!("CARGO_BIN_EXE_share_cli");

fn spawn(args: &[&str], direct: Option<&std::path::Path>) -> (Child, Receiver<String>) {
    spawn_with(args, direct, &[])
}

fn spawn_with(args: &[&str], direct: Option<&std::path::Path>, env: &[(&str, &str)]) -> (Child, Receiver<String>) {
    let mut c = Command::new(CLI);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::null());
    for (k, v) in env {
        c.env(k, v);
    }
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

/// Two real processes over the loopback: the host draws a line for a second and a half and then a pixel stroke, and the guest must see
/// the line grow while it is being drawn (not all at once at the end), at a rate that cannot flood the link.
#[test]
fn two_processes_see_a_stroke_grow_as_it_is_drawn() {
    let dir = std::env::temp_dir().join(format!("fl-two-ink-{}", std::process::id()));
    let book = dir.join("book");
    std::fs::create_dir_all(&dir).unwrap();
    let (file, _) = drawing(&dir);
    let (mut host, hrx) = spawn_with(&["host", file.to_str().unwrap()], Some(&book), &[("FL_SHARE_INK", "1")]);
    let code = wait_for(&hrx, "CODE ")["CODE ".len()..].to_string();
    let (mut guest, grx) = spawn(&["join", &code, "Sam"], Some(&book));
    // Everything the guest printed, until the review ends.
    let mut lines = Vec::new();
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while std::time::Instant::now() < end {
        match grx.recv_timeout(Duration::from_millis(200)) {
            Ok(l) => {
                let over = l.starts_with("GUEST Bye");
                lines.push(l);
                if over {
                    break;
                }
            }
            Err(_) => {}
        }
    }
    for c in [&mut host, &mut guest] {
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_dir_all(&dir);

    // The line: (when it came in ms, how many points it had so far).
    let ink: Vec<(f64, u32)> = lines.iter().filter_map(|l| l.strip_prefix("INK ")).filter(|r| !r.ends_with("end")).map(|r| {
        let p: Vec<&str> = r.split(' ').collect();
        (p[0].parse().unwrap(), p[2].parse().unwrap())
    }).collect();
    let ended = lines.iter().position(|l| l.starts_with("INK ") && l.ends_with(" end")).expect("the end of the line");
    let n_before_end = lines[..ended].iter().filter(|l| l.starts_with("INK ")).count();
    assert!(n_before_end >= 15, "only {n_before_end} updates arrived while the line was being drawn: {lines:?}");
    assert!(ink.windows(2).all(|w| w[0].1 <= w[1].1 && w[0].0 <= w[1].0), "the line grows and time goes on: {ink:?}");
    let (first, last) = (ink.first().unwrap(), ink.last().unwrap());
    assert!(last.0 - first.0 > 1000.0, "the updates were spread over the stroke, not bunched at the end: {} ms", last.0 - first.0);
    assert!(last.1 > first.1 + 100, "it grew from {} to {} points", first.1, last.1);
    // A second and a half of stroke at 25 a second is about 38 messages; a flood would be hundreds.
    assert!(ink.len() <= 45, "{} messages is too many for a second and a half", ink.len());
    // The pixel stroke came block by block too, and in order.
    let pix: Vec<u32> = lines.iter().filter_map(|l| l.strip_prefix("PIX ")).map(|r| r.split(' ').nth(2).unwrap().parse().unwrap()).collect();
    assert!(pix.len() >= 30 && pix.windows(2).all(|w| w[0] < w[1]), "pixel blocks: {pix:?}");
}
