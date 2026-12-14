use super::*;

#[test]
fn how_long_ago_is_said_in_words() {
    let min = 60_000.0;
    assert_eq!(ago(0.0), "a moment");
    assert_eq!(ago(-5.0), "a moment");
    assert_eq!(ago(min), "a minute");
    assert_eq!(ago(5.0 * min), "5 minutes");
    assert_eq!(ago(75.0 * min), "an hour");
    assert_eq!(ago(5.0 * 60.0 * min), "5 hours");
    assert_eq!(ago(3.0 * 24.0 * 60.0 * min), "3 days");
}

#[test]
fn only_this_projects_https_addresses_are_opened() {
    // Anything else is ignored rather than handed to the system.
    open_url("file:///etc/passwd");
    open_url("javascript:alert(1)");
    open_url("http://example.com");
}

#[test]
fn the_updater_and_the_key_are_off_in_a_build_made_without_them() {
    if option_env!("FRAMELING_UPDATES").is_none() && option_env!("FRAMELING_INGEST_KEY").is_none() && std::env::var_os("FRAMELING_UPDATE_URL").is_none() {
        assert!(!update::enabled());
        assert!(!report::can_send());
    }
}

// ---------------------------------------------------------------- Quill after a crash

fn some_notes() -> CrashNotes {
    CrashNotes { how: "killed".into(), started_at: 1, version: "0.1.0".into(), platform: "linux".into(), events: vec![], facts: None }
}

#[test]
fn he_asks_only_when_this_copy_can_send_and_reports_are_on() {
    use offer::{Words, words_for};
    assert_eq!(words_for(true, true), Words::Ask);
    assert_eq!(words_for(true, false), Words::Off, "reports switched off: he offers nothing");
    assert_eq!(words_for(false, true), Words::Told, "no way to send: he only says what happened");
    assert_eq!(words_for(false, false), Words::Told);
}

#[test]
fn his_words_and_buttons_follow_what_he_can_do() {
    use offer::{Offer, Phase, Words};
    let ask = Offer::new(some_notes(), Words::Ask);
    assert_eq!(ask.lines(), crate::app::mascot::lines::lines("crash.offer", &[]));
    assert_eq!(ask.lines().len(), 2, "two bubbles");
    assert_eq!(ask.buttons(), ["Read what would go", "No thanks", "Send the notes"]);
    assert!(ask.asks());
    assert_eq!(ask.clip()[0].anim, "dazed");
    for (words, id) in [(Words::Told, "crash.told"), (Words::Off, "crash.off")] {
        let o = Offer::new(some_notes(), words);
        assert_eq!(o.lines(), crate::app::mascot::lines::lines(id, &[]));
        assert_eq!(o.lines().len(), 2);
        assert_eq!(o.buttons(), ["OK"]);
        assert!(!o.asks(), "he says what happened and leaves it there");
    }
    let mut sent = Offer::new(some_notes(), Words::Ask);
    sent.phase = Phase::Sent;
    assert_eq!(sent.lines(), crate::app::mascot::lines::lines("crash.sent", &[]));
    assert_eq!(sent.buttons(), ["Close"]);
    assert_eq!(sent.clip()[0].anim, "cheer", "he cheers up once the notes have gone");
}

#[test]
fn sending_goes_through_sending_to_sent_or_to_a_reason_and_another_go() {
    use offer::{Offer, Phase, Words};
    let mut o = Offer::new(some_notes(), Words::Ask);
    o.phase = Phase::Sending;
    assert_eq!(o.buttons()[2], "Sending...");
    o.finished(Err(report::Failure { why: report::Why::NoKey, detail: None }));
    let Phase::Failed(why) = &o.phase else { panic!("a reason") };
    assert!(!why.is_empty());
    assert_eq!(o.buttons()[2], "Try again");
    assert!(o.asks(), "still a question, so the person can try again or say no");
    o.finished(Ok(()));
    assert_eq!(o.phase, Phase::Sent);
}

#[test]
fn only_a_ticked_box_makes_no_thanks_stick() {
    assert_eq!(offer::remembered_for(true), Some("no"));
    assert_eq!(offer::remembered_for(false), None);
    // The box starts empty: one crash must not turn the offer off for good.
    assert!(!offer::Offer::new(some_notes(), offer::Words::Ask).remember);
}

#[test]
fn with_quill_switched_off_the_plain_card_tells_you_instead() {
    assert_eq!(offer::face_for(true), offer::Face::Quill);
    assert_eq!(offer::face_for(false), offer::Face::Card);
}

#[test]
fn the_rescued_drawing_is_still_told_to_you() {
    assert_eq!(offer::rescue_words(&None, 1_000_000.0), None);
    let said = offer::rescue_words(&Some(("Sunset".into(), 1_000_000.0 - 300_000.0)), 1_000_000.0).unwrap();
    assert!(said.contains("\"Sunset\"") && said.contains("5 minutes") && said.contains("start screen"), "{said}");
}

#[test]
fn he_turns_up_once_per_crash_and_the_command_can_bring_him_back() {
    let d = std::env::temp_dir().join(format!("fl-crash-quill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let nobody: &dyn Fn(u32) -> bool = &|_| false;
    crash::start_run(&d, 100, "0.1.0", "linux", 1_000_000, nobody, None);
    // The next start finds the crash, and shows him.
    let crash::Verdict::Crash(notes) = crash::start_run(&d, 101, "0.1.0", "linux", 2_000_000, nobody, None) else { panic!("a crash") };
    crash::mark_offered(&d);
    // That run closes properly: the start after it is clean, so he is not met again for the same crash...
    crash::end_run(&d, 101);
    assert_eq!(crash::start_run(&d, 102, "0.1.0", "linux", 3_000_000, nobody, None), crash::Verdict::Clean);
    // ...but the command still finds the same notes whatever was said before.
    let last = crash::read_last(&d).expect("the notes are kept");
    assert!(last.offered);
    assert_eq!(last.notes, notes);
    let _ = std::fs::remove_dir_all(&d);
}
