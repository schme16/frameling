use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

fn parts(note: &str) -> Parts {
    Parts { note: note.into(), env: env_facts(&[]), ..Default::default() }
}

#[test]
fn paths_and_addresses_are_taken_out_of_free_text() {
    let t = scrub(r"It broke opening C:\Users\Me\art\cat.frameling and /home/me/art/dog.frameling, mail me@example.com or file:///tmp/x.png");
    assert!(!t.contains("Users") && !t.contains("home") && !t.contains("example.com") && !t.contains("tmp/x"), "{t}");
    assert_eq!(t.matches("<a path>").count(), 3);
    assert!(t.contains("<an address>"));
    assert_eq!(scrub("It froze at 3/4 speed"), "It froze at 3/4 speed", "a fraction is not a path");
}

#[test]
fn the_report_is_the_note_the_env_and_nothing_else() {
    let mut p = parts("It froze when I pressed Export.\nMore words.");
    p.place = "Export".into();
    p.contact = "  me@example.com ".into();
    p.shape = Some(doc_shape(&json!({"name": "Secret cat", "width": 800, "height": 600, "length": 24, "fps": 12, "layers": [{"kind": "vector", "name": "private"}, {"kind": "pixel"}, {"kind": "vector"}], "clips": [1], "audio": []})));
    let r = build_report(&p);
    let text = report_text(&r);
    assert_eq!(r.title, "It froze when I pressed Export.");
    assert_eq!(r.kind, "beta");
    assert_eq!(r.contact.as_deref(), Some("me@example.com"), "the contact goes as typed, apart from the spaces round it");
    assert_eq!(r.data["doc"]["layers"], 3);
    assert_eq!(r.data["doc"]["kinds"]["vector"], 2);
    assert_eq!(r.data["doc"]["clips"], 1);
    assert_eq!(r.data["doc"]["hasAudio"], false);
    assert!(!text.contains("Secret cat") && !text.contains("private"), "no names from the drawing");
    assert_eq!(r.version, env!("CARGO_PKG_VERSION"));
    assert!(report_fits(&r));
}

#[test]
fn a_report_without_a_contact_has_none_and_without_a_note_has_a_plain_title() {
    let r = build_report(&parts(""));
    assert!(r.contact.is_none());
    assert!(!report_text(&r).contains("contact"));
    assert_eq!((r.title.as_str(), r.summary.as_str()), ("A note from a beta tester", "No note"));
}

#[test]
fn the_computer_goes_in_only_when_it_is_handed_over() {
    let mut p = parts("x");
    assert!(build_report(&p).data.get("machine").is_none());
    p.machine = Some(MachineFacts { os: "linux x86_64".into(), cpus: 8, memory_mb: Some(16000), graphics: Some("Some GPU".into()) });
    assert_eq!(build_report(&p).data["machine"]["graphics"], "Some GPU");
}

#[test]
fn an_enormous_note_is_cut_and_a_huge_problem_list_does_not_fit() {
    let r = build_report(&parts(&"a".repeat(10_000)));
    assert_eq!(r.text.len(), MAX_NOTE);
    let mut p = parts("x");
    p.problems = (0..30).map(|i| format!("{i}")).collect();
    assert_eq!(build_report(&p).data["problems"].as_array().unwrap().len(), 20, "the last twenty");
    let mut r = build_report(&parts("x"));
    r.text = "a".repeat(MAX_BYTES + 1);
    assert!(!report_fits(&r));
    assert_eq!(send_to(&r, Some(("http://127.0.0.1:1", "k"))), Err(Failure { why: Why::TooBig, detail: None }));
}

#[test]
fn a_build_without_a_key_cannot_send() {
    // The test build is made without the key; a build made with one would see it here, which is the point.
    if option_env!("FRAMELING_INGEST_KEY").is_none() {
        assert!(!can_send());
        assert_eq!(send_report(&build_report(&parts("x"))), Err(Failure { why: Why::NoKey, detail: None }));
        assert!(check_board(None).is_err());
    }
}

#[test]
fn a_crash_report_is_the_notes_and_the_computer() {
    let notes = CrashNotes { how: "killed".into(), started_at: 1_700_000_000_000, version: "0.1.0".into(), platform: "linux x86_64".into(), events: vec!["The app hit a bug: x (host.rs:1).".into()], facts: Some(RunFacts { ran_minutes: Some(1), peak_mb: Some(900), lowest_free_mb: Some(250), restarted: false }) };
    let r = crash_report(&notes, env_facts(&[]), "", None);
    assert_eq!(r.kind, "crash");
    // The title is the first 120 characters of the headline, as today's is; the summary and the data carry the rest.
    assert_eq!(r.title, "Frameling stopped without closing properly last time. The computer was nearly out of memory, so the system may have stop");
    assert!(say_how(&notes).ends_with("so the system may have stopped it."));
    assert_eq!(r.text, "It had been open about 1 minute. At its biggest Frameling used about 900 MB. The computer had as little as 250 MB free.");
    assert_eq!(r.platform, "linux x86_64");
    assert_eq!(r.data["crash"]["how"], "killed");
    assert_eq!(r.data["problems"][0], "The app hit a bug: x (host.rs:1).");
    let mut restarted = notes.clone();
    restarted.facts = Some(RunFacts { restarted: true, ..Default::default() });
    assert!(say_how(&restarted).contains("lost power"));
    assert!(say_how(&CrashNotes { how: "window".into(), ..notes }).contains("hit a bug"));
}

#[test]
fn each_way_it_can_go_wrong_is_told_apart() {
    let out = |status, json_ok| outcome_of(&Reply::Answer { status, json_ok }, true);
    assert!(out(200, Some(true)).is_ok());
    assert_eq!(out(200, None).unwrap_err().why, Why::Intercepted, "HTML with a 200 is a sign-in page, not the board");
    assert_eq!(out(200, Some(false)).unwrap_err().why, Why::Intercepted);
    assert_eq!(out(429, None).unwrap_err().why, Why::TooOften);
    assert_eq!(out(413, None).unwrap_err().why, Why::TooBig);
    assert_eq!(out(407, None).unwrap_err().why, Why::Proxy);
    assert_eq!(out(503, None).unwrap_err().why, Why::Server);
    assert_eq!(out(401, Some(true)).unwrap_err().why, Why::Refused, "only the board answers a refused key in JSON");
    assert_eq!(out(403, None).unwrap_err().why, Why::Intercepted, "HTML with a 403 is a filter in the way");
    assert_eq!(out(404, Some(true)).unwrap_err().why, Why::Failed);
    assert_eq!(why_from_error("Connection Failed: timed out reading response", true), Why::Timeout);
    assert_eq!(why_from_error("Host not found", true), Why::Dns);
    assert_eq!(why_from_error("invalid peer certificate: UnknownIssuer", true), Why::Certificate);
    assert_eq!(why_from_error("proxy said no", true), Why::Proxy);
    assert_eq!(why_from_error("Permission denied (os error 13)", true), Why::Blocked);
    assert_eq!(why_from_error("Connection refused (os error 111)", true), Why::Cutoff);
    assert_eq!(why_from_error("something odd", true), Why::Unreachable);
    assert_eq!(why_from_error("something odd", false), Why::Offline);
    for why in [Why::NoKey, Why::TooBig, Why::TooOften, Why::Refused, Why::Server, Why::Intercepted, Why::Offline, Why::Dns, Why::Certificate, Why::Proxy, Why::Timeout, Why::Blocked, Why::Cutoff, Why::Unreachable, Why::Failed] {
        assert!(!send_words(why).is_empty() && !send_words(why).contains('\u{2014}'), "{why:?}");
    }
    assert!(say_failure(&Failure { why: Why::Server, detail: Some("HTTP 503".into()) }).ends_with("(HTTP 503)"));
}

/// A board on this computer: answers one request with `status` and `body`, and sends back what it was asked.
fn board(status: &str, content_type: &str, body: &str) -> (String, mpsc::Receiver<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    let (status, content_type, body) = (status.to_string(), content_type.to_string(), body.to_string());
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut head = String::new();
        let mut len = 0usize;
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) <= 2 {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap_or(0);
            }
            head.push_str(&line);
        }
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf).ok();
        let _ = tx.send((head, String::from_utf8_lossy(&buf).into_owned()));
        let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    });
    (base, rx)
}

#[test]
fn a_report_goes_to_the_board_with_the_key_and_exactly_the_text_that_was_shown() {
    let (base, rx) = board("200 OK", "application/json", r#"{"ok":true}"#);
    let r = build_report(&parts("It froze."));
    send_to(&r, Some((&base, "secret-key"))).expect("sent");
    let (head, body) = rx.recv().unwrap();
    assert!(head.starts_with("POST /api/ingest"), "{head}");
    assert!(head.to_ascii_lowercase().contains("authorization: bearer secret-key"));
    assert_eq!(body, report_text(&r), "what was read is what went");
}

#[test]
fn a_sign_in_page_is_not_taken_for_the_board() {
    let (base, _rx) = board("200 OK", "text/html", "<html>sign in</html>");
    let err = send_to(&build_report(&parts("x")), Some((&base, "k"))).unwrap_err();
    assert_eq!(err.why, Why::Intercepted);
    let (base, _rx) = board("401 Unauthorized", "application/json", r#"{"ok":false}"#);
    assert_eq!(send_to(&build_report(&parts("x")), Some((&base, "k"))).unwrap_err().why, Why::Refused);
}

#[test]
fn a_board_that_is_not_there_is_a_plain_failure() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    drop(l);
    let err = send_to(&build_report(&parts("x")), Some((&base, "k"))).unwrap_err();
    assert!(matches!(err.why, Why::Cutoff | Why::Unreachable | Why::Offline), "{err:?}");
}
