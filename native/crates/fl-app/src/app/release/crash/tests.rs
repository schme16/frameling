use super::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fl-crash-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

const NOBODY: &dyn Fn(u32) -> bool = &|_| false;

#[test]
fn a_first_run_is_clean_and_leaves_a_marker() {
    let d = dir("first");
    assert_eq!(start_run(&d, 100, "0.1.0", "linux", 1_000, NOBODY, None), Verdict::Clean);
    let m = read_marker(&d).unwrap();
    assert_eq!((m.pid, m.state.as_str()), (100, "running"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_clean_quit_leaves_nothing_so_the_next_start_is_clean() {
    let d = dir("clean");
    start_run(&d, 100, "0.1.0", "linux", 1_000, NOBODY, None);
    end_run(&d, 100);
    assert!(!marker_path(&d).exists());
    assert_eq!(start_run(&d, 101, "0.1.0", "linux", 2_000, NOBODY, None), Verdict::Clean);
    assert!(read_last(&d).is_none());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_run_that_never_quit_is_a_crash_with_notes() {
    let d = dir("killed");
    start_run(&d, 100, "0.1.0", "linux x86_64", 1_000_000, NOBODY, None);
    beat(&d, 100, Sample { now: 1_000_000 + 12 * 60_000, app_mb: Some(900), free_mb: Some(1230) });
    beat(&d, 100, Sample { now: 1_000_000 + 13 * 60_000, app_mb: Some(700), free_mb: Some(3000) });
    let Verdict::Crash(n) = start_run(&d, 101, "0.1.1", "linux x86_64", 9_000_000, NOBODY, None) else { panic!("a crash") };
    assert_eq!(n.how, "killed");
    assert_eq!((n.version.as_str(), n.started_at), ("0.1.0", 1_000_000));
    let f = n.facts.unwrap();
    // The most it used and the least the computer had, rounded so they are not exact.
    assert_eq!((f.ran_minutes, f.peak_mb, f.lowest_free_mb, f.restarted), (Some(13), Some(900), Some(1250), false));
    let last = read_last(&d).unwrap();
    assert!(!last.offered);
    mark_offered(&d);
    assert!(read_last(&d).unwrap().offered);
    // The new run has its own marker now.
    assert_eq!(read_marker(&d).unwrap().pid, 101);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn another_copy_still_running_is_nobodys_crash() {
    let d = dir("other");
    start_run(&d, 100, "0.1.0", "linux", 1_000, NOBODY, None);
    let alive: &dyn Fn(u32) -> bool = &|p| p == 100;
    assert_eq!(start_run(&d, 101, "0.1.0", "linux", 2_000, alive, None), Verdict::OtherRunning);
    assert_eq!(read_marker(&d).unwrap().pid, 100, "its marker is left as it was");
    assert!(read_last(&d).is_none());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_bug_noted_in_a_run_that_then_closed_properly_is_still_a_crash() {
    let d = dir("window");
    start_run(&d, 100, "0.1.0", "linux", 1_000, NOBODY, None);
    note_event(&d, 100, "The app hit a bug: x");
    end_run(&d, 100);
    assert_eq!(read_marker(&d).unwrap().state, "closed");
    let Verdict::Crash(n) = start_run(&d, 101, "0.1.0", "linux", 2_000, NOBODY, None) else { panic!("a crash") };
    assert_eq!((n.how.as_str(), n.events.len()), ("window", 1));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_restart_of_the_computer_since_the_last_sign_of_life_is_told_apart() {
    let d = dir("boot");
    start_run(&d, 100, "0.1.0", "linux", 1_000_000, NOBODY, None);
    beat(&d, 100, Sample { now: 1_060_000, ..Default::default() });
    let Verdict::Crash(n) = start_run(&d, 101, "0.1.0", "linux", 9_000_000, NOBODY, Some(5_000_000)) else { panic!("a crash") };
    assert!(n.facts.unwrap().restarted);
    // Booted before the last sign of life (or within the slack): Frameling alone was stopped.
    start_run(&d, 102, "0.1.0", "linux", 9_100_000, NOBODY, None);
    beat(&d, 102, Sample { now: 9_160_000, ..Default::default() });
    let Verdict::Crash(n) = start_run(&d, 103, "0.1.0", "linux", 9_900_000, NOBODY, Some(9_200_000)) else { panic!("a crash") };
    assert!(!n.facts.unwrap().restarted);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn files_that_are_not_ours_count_as_no_crash() {
    let d = dir("junk");
    std::fs::create_dir_all(&d).unwrap();
    for junk in ["", "{", "[]", r#"{"v":2,"state":"running","pid":5,"startedAt":1}"#, r#"{"v":1,"state":"sleeping","pid":5,"startedAt":1}"#, r#"{"v":1,"state":"running","pid":0,"startedAt":1}"#] {
        std::fs::write(marker_path(&d), junk).unwrap();
        assert_eq!(start_run(&d, 9, "0.1.0", "linux", 1, NOBODY, None), Verdict::Clean, "{junk:?}");
    }
    std::fs::write(last_path(&d), r#"{"notes":{"how":"nonsense","startedAt":1},"offered":false}"#).unwrap();
    assert!(read_last(&d).is_none());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn only_this_runs_own_marker_is_touched() {
    let d = dir("own");
    start_run(&d, 100, "0.1.0", "linux", 1_000, NOBODY, None);
    note_event(&d, 999, "not mine");
    beat(&d, 999, Sample { now: 5, ..Default::default() });
    end_run(&d, 999);
    let m = read_marker(&d).unwrap();
    assert!(m.events.is_empty() && m.alive.is_none());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_notes_keep_the_last_ten_short_lines() {
    let d = dir("events");
    start_run(&d, 100, "0.1.0", "linux", 1_000, NOBODY, None);
    for i in 0..15 {
        note_event(&d, 100, &format!("{i} {}", "x".repeat(400)));
    }
    let m = read_marker(&d).unwrap();
    assert_eq!(m.events.len(), 10);
    assert!(m.events[0].starts_with("5 "));
    assert!(m.events.iter().all(|e| e.chars().count() <= MAX_LINE));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_old_crash_is_not_met_on_its_own() {
    let n = CrashNotes { how: "killed".into(), started_at: 1_000, version: String::new(), platform: String::new(), events: vec![], facts: None };
    assert!(n.is_fresh(1_000 + 6 * 86_400_000));
    assert!(!n.is_fresh(1_000 + 8 * 86_400_000));
}

#[test]
fn a_panic_line_has_no_paths_and_says_whether_the_drawing_was_saved() {
    let line = panic_line("could not open /home/someone/art/cat.frameling: nope", Some(("/build/src/app/host.rs", 42)), Some(true));
    assert!(!line.contains("someone") && !line.contains("/home"), "{line}");
    assert!(line.contains("host.rs:42") && !line.contains("/build/"), "{line}");
    assert!(line.contains("saved as it stopped"));
    assert!(panic_line("x", None, Some(false)).contains("could not be copied"));
}

#[test]
fn a_panic_on_the_window_thread_saves_the_drawing_and_leaves_a_note() {
    // The hook is process wide, so this test does its own thread named like the window's and puts the old hook back.
    let d = dir("hook");
    start_run(&d, 4242, "0.1.0", "linux", 1_000, NOBODY, None);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let dd = d.clone();
    let handle = std::thread::Builder::new().name("main".into()).spawn(move || {
        install_panic_hook(dd, 4242);
        set_rescue(Rc::new(|| {
            std::fs::write(std::env::temp_dir().join(format!("fl-rescued-{}", std::process::id())), b"saved").is_ok()
        }));
        let _ = std::panic::catch_unwind(|| panic!("boom at /home/me/secret/thing"));
    });
    handle.unwrap().join().unwrap();
    std::panic::set_hook(before);
    let m = read_marker(&d).unwrap();
    assert_eq!(m.events.len(), 1);
    assert!(m.events[0].contains("boom") && !m.events[0].contains("secret"), "{:?}", m.events);
    assert!(m.events[0].contains("saved as it stopped"));
    let _ = std::fs::remove_file(std::env::temp_dir().join(format!("fl-rescued-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&d);
}
