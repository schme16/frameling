use super::model::*;
use super::*;

fn st() -> State {
    State::new()
}

#[test]
fn time_moves_on_by_the_clock_it_is_given_and_not_before_the_first_look() {
    let mut s = st();
    s.pomo.running = true;
    assert!(s.advance(100.0, false).is_empty());
    assert_eq!(s.pomo.remaining_ms, 25.0 * 60_000.0, "the first look only notes the time");
    s.advance(160.0, false);
    assert_eq!(s.pomo.remaining_ms, 24.0 * 60_000.0);
}

#[test]
fn pausing_and_starting_again_does_not_count_the_time_in_between() {
    let mut s = st();
    s.tab = Tab::Stopwatch;
    s.toggle();
    s.advance(0.0, false);
    s.advance(10.0, false);
    s.toggle();
    s.advance(500.0, false);
    s.toggle();
    s.advance(501.0, false);
    s.advance(502.0, false);
    assert_eq!(s.watch.elapsed_ms, 11_000.0);
}

#[test]
fn the_settings_survive_a_save_and_a_load() {
    let mut s = st();
    s.settings.work_min = 40.0;
    s.tab = Tab::Stopwatch;
    s.on_overlay = true;
    s.chime = false;
    s.set_names("Sketch\nLines");
    s.records = Records { best_run: vec![1.0, 2.0], best_laps: vec![1.0, 1.0] };
    let mut t = st();
    t.load(&s.to_json());
    assert_eq!((t.settings.work_min, t.tab, t.on_overlay, t.chime), (40.0, Tab::Stopwatch, true, false));
    assert_eq!(t.watch.names, ["Sketch", "Lines"]);
    assert_eq!(t.records, s.records);
    assert_eq!(t.pomo.remaining_ms, 40.0 * 60_000.0, "a loaded pomodoro starts at the saved length");
}

#[test]
fn a_new_length_reaches_a_timer_that_has_not_started_and_leaves_one_that_has() {
    let mut s = st();
    s.settings.work_min = 30.0;
    s.settings_changed();
    assert_eq!(s.pomo.remaining_ms, 30.0 * 60_000.0);
    s.pomo.running = true;
    s.advance(0.0, false);
    s.advance(60.0, false);
    s.settings.work_min = 10.0;
    s.settings_changed();
    assert_eq!(s.pomo.remaining_ms, 29.0 * 60_000.0);
}

#[test]
fn the_overlay_shows_only_the_timer_on_show_and_only_when_it_means_something() {
    let mut s = st();
    assert!(s.overlay_fact().is_none(), "off by default");
    s.on_overlay = true;
    assert!(s.overlay_fact().is_none(), "a stopped timer is not worth a corner of the stream");
    s.pomo.running = true;
    let f = s.overlay_fact().unwrap();
    assert_eq!((f["kind"].as_str(), f["text"].as_str(), f["label"].as_str()), (Some("pomodoro"), Some("25:00"), Some("Focus 1 of 4")));
    s.tab = Tab::Stopwatch;
    s.watch.names = vec!["Sketch".into(), "Lines".into()];
    s.watch.running = true;
    s.watch.tick(5000.0);
    s.split();
    let f = s.overlay_fact().unwrap();
    assert_eq!(f["kind"], "stopwatch");
    assert_eq!(f["splits"][0]["name"], "Sketch");
    assert_eq!(f["splits"][0]["time"], "00:05.0");
}

#[test]
fn finishing_a_named_run_keeps_it_as_the_best() {
    let mut s = st();
    s.tab = Tab::Stopwatch;
    s.set_names("A\nB");
    s.watch.running = true;
    s.watch.tick(3000.0);
    assert_eq!(s.split(), Some(Event::Split));
    s.watch.tick(4000.0);
    assert_eq!(s.split(), Some(Event::RunDone));
    assert_eq!(s.records.best_run, vec![3000.0, 7000.0]);
}

#[test]
fn quill_and_the_chime_fit_what_ended() {
    let mut s = st();
    s.pomo.done = 1;
    let (words, anim) = say_for(Event::PhaseDone { was: Phase::Focus, then: Phase::ShortBreak }, &s).unwrap();
    assert!(!words.is_empty() && !words.contains('\u{2014}'));
    assert_eq!(anim, "cheer");
    let (words, _) = say_for(Event::PhaseDone { was: Phase::Focus, then: Phase::LongBreak }, &s).unwrap();
    assert!(words.contains("long break"));
    assert!(say_for(Event::Split, &s).is_none(), "a split only ticks");
    assert_eq!(chime_for(Event::PhaseDone { was: Phase::Focus, then: Phase::ShortBreak }), Chime::RoundDone);
    assert_eq!(chime_for(Event::PhaseDone { was: Phase::ShortBreak, then: Phase::Focus }), Chime::BreakDone);
    assert_eq!(chime_for(Event::TimeUp), Chime::TimeUp);
    for line in CHEERS {
        assert!(!line.contains('\u{2014}'));
    }
}

#[test]
fn the_remembered_answer_is_wait_or_go() {
    let d = next_choice();
    assert_eq!(d.default, "wait");
    assert_eq!(d.options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(), ["wait", "go"]);
}

#[test]
fn a_finished_run_is_measured_against_the_best_before_it_and_start_after_it_begins_again() {
    let mut s = st();
    s.tab = Tab::Stopwatch;
    s.set_names("A\nB");
    s.records = Records { best_run: vec![4000.0, 9000.0], best_laps: vec![4000.0, 5000.0] };
    s.toggle();
    s.watch.tick(3000.0);
    s.split();
    s.watch.tick(5000.0);
    s.split();
    assert!(s.watch.finished());
    // Beat the best: kept for next time, but this run's gaps still say how it did against the old one.
    assert_eq!(s.records.best_run, vec![3000.0, 8000.0]);
    assert_eq!(s.watch.delta(&s.race, 0), Some(-1000.0));
    assert_eq!(s.watch.delta(&s.race, 1), Some(-1000.0));
    s.toggle();
    assert!(s.watch.running && s.watch.splits.is_empty() && s.watch.elapsed_ms == 0.0, "a new run");
    assert_eq!(s.race.best_run, vec![3000.0, 8000.0], "now raced against the new best");
}
