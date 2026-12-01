//! The timers' rules, with no clock and no screen in them: a pomodoro (focus rounds and breaks), a stopwatch with speedrun-style
//! splits, and a countdown. Each is moved on by `tick(ms)`, so tests play whole afternoons in a blink and the panel just feeds it
//! the time that passed. Held by `tests` below.

use serde_json::{json, Value};

const MIN: f64 = 60_000.0;

/// How long things are. Minutes for the pomodoro, seconds for the countdown.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub work_min: f64,
    pub short_min: f64,
    pub long_min: f64,
    /// Focus rounds before the long break.
    pub rounds: u32,
    pub countdown_secs: f64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { work_min: 25.0, short_min: 5.0, long_min: 15.0, rounds: 4, countdown_secs: 300.0 }
    }
}

impl Settings {
    /// Settings with every number kept inside what makes sense (a minute or more, a day at most).
    pub fn clean(self) -> Settings {
        let d = Settings::default();
        let fix = |v: f64, lo: f64, hi: f64, def: f64| if v.is_finite() { v.clamp(lo, hi) } else { def };
        Settings {
            work_min: fix(self.work_min, 1.0, 180.0, d.work_min),
            short_min: fix(self.short_min, 1.0, 60.0, d.short_min),
            long_min: fix(self.long_min, 1.0, 120.0, d.long_min),
            rounds: self.rounds.clamp(1, 12),
            countdown_secs: fix(self.countdown_secs, 5.0, 86_400.0, d.countdown_secs),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"workMin": self.work_min, "shortMin": self.short_min, "longMin": self.long_min, "rounds": self.rounds, "countdownSecs": self.countdown_secs})
    }

    pub fn from_json(v: &Value) -> Settings {
        let d = Settings::default();
        let n = |k: &str, def: f64| v.get(k).and_then(Value::as_f64).unwrap_or(def);
        Settings { work_min: n("workMin", d.work_min), short_min: n("shortMin", d.short_min), long_min: n("longMin", d.long_min), rounds: n("rounds", d.rounds as f64) as u32, countdown_secs: n("countdownSecs", d.countdown_secs) }.clean()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn word(self) -> &'static str {
        match self {
            Phase::Focus => "Focus",
            Phase::ShortBreak => "Short break",
            Phase::LongBreak => "Long break",
        }
    }
    pub fn is_break(self) -> bool {
        self != Phase::Focus
    }
}

/// Something worth a chime and a cheer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A phase ended. `then` is the one that follows.
    PhaseDone { was: Phase, then: Phase },
    TimeUp,
    /// A split was taken (the stopwatch).
    Split,
    /// The last split of a run with named splits was taken.
    RunDone,
}

// ---------------------------------------------------------------- the pomodoro

#[derive(Clone, Debug, PartialEq)]
pub struct Pomodoro {
    pub phase: Phase,
    /// Which focus round of the cycle this is (1 to `rounds`).
    pub round: u32,
    pub remaining_ms: f64,
    pub running: bool,
    /// Focus rounds finished since the last reset.
    pub done: u32,
}

impl Pomodoro {
    pub fn new(s: &Settings) -> Pomodoro {
        Pomodoro { phase: Phase::Focus, round: 1, remaining_ms: s.work_min * MIN, running: false, done: 0 }
    }

    pub fn length_of(s: &Settings, p: Phase) -> f64 {
        match p {
            Phase::Focus => s.work_min * MIN,
            Phase::ShortBreak => s.short_min * MIN,
            Phase::LongBreak => s.long_min * MIN,
        }
    }

    /// What follows the phase that is on, and which round that is.
    fn after(&self, s: &Settings) -> (Phase, u32) {
        match self.phase {
            Phase::Focus if self.round >= s.rounds => (Phase::LongBreak, self.round),
            Phase::Focus => (Phase::ShortBreak, self.round),
            Phase::ShortBreak => (Phase::Focus, self.round + 1),
            Phase::LongBreak => (Phase::Focus, 1),
        }
    }

    fn enter(&mut self, s: &Settings, phase: Phase, round: u32) {
        self.phase = phase;
        self.round = round;
        self.remaining_ms = Pomodoro::length_of(s, phase);
    }

    /// Moves on to the next phase without waiting for the time (Skip). A skipped focus round does not count as done.
    pub fn skip(&mut self, s: &Settings) {
        let (p, r) = self.after(s);
        self.enter(s, p, r);
    }

    pub fn reset(&mut self, s: &Settings) {
        *self = Pomodoro::new(s);
    }

    /// Time went by. With `auto`, the next phase starts by itself; without, it is ready and waits for Start.
    pub fn tick(&mut self, s: &Settings, ms: f64, auto: bool) -> Vec<Event> {
        let mut out = Vec::new();
        if !self.running || ms <= 0.0 {
            return out;
        }
        let mut left = ms;
        // A long gap (the computer slept) may cross several phases when they start by themselves.
        for _ in 0..64 {
            if left < self.remaining_ms {
                self.remaining_ms -= left;
                break;
            }
            left -= self.remaining_ms;
            let was = self.phase;
            if was == Phase::Focus {
                self.done += 1;
            }
            let (p, r) = self.after(s);
            self.enter(s, p, r);
            out.push(Event::PhaseDone { was, then: p });
            if !auto {
                self.running = false;
                break;
            }
        }
        out
    }

    /// 0 to 1: how much of this phase is gone.
    pub fn progress(&self, s: &Settings) -> f64 {
        let whole = Pomodoro::length_of(s, self.phase);
        if whole <= 0.0 { 0.0 } else { (1.0 - self.remaining_ms / whole).clamp(0.0, 1.0) }
    }

    /// "Focus 2 of 4" or "Long break".
    pub fn label(&self, s: &Settings) -> String {
        match self.phase {
            Phase::Focus => format!("Focus {} of {}", self.round, s.rounds),
            p => p.word().to_string(),
        }
    }
}

// ---------------------------------------------------------------- the stopwatch and its splits

#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub name: String,
    /// Time on the stopwatch when it was taken.
    pub at_ms: f64,
    /// Time since the split before it.
    pub lap_ms: f64,
}

/// What is kept between runs: the best finished run, and the best time each split has ever taken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Records {
    /// The best finished run's time at each split.
    pub best_run: Vec<f64>,
    /// The shortest each lap has been, in any run.
    pub best_laps: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stopwatch {
    pub elapsed_ms: f64,
    pub running: bool,
    pub splits: Vec<Split>,
    /// The names to give the splits in order, from the Splits box (one a line). Empty means "Split 1", "Split 2"...
    pub names: Vec<String>,
}

impl Default for Stopwatch {
    fn default() -> Stopwatch {
        Stopwatch { elapsed_ms: 0.0, running: false, splits: Vec::new(), names: Vec::new() }
    }
}

impl Stopwatch {
    pub fn tick(&mut self, ms: f64) {
        if self.running && ms > 0.0 {
            self.elapsed_ms += ms;
        }
    }

    pub fn reset(&mut self) {
        self.elapsed_ms = 0.0;
        self.running = false;
        self.splits.clear();
    }

    /// Every named split has been taken (false when there are no names: a free run never finishes by itself).
    pub fn finished(&self) -> bool {
        !self.names.is_empty() && self.splits.len() >= self.names.len()
    }

    /// The name the next split will get.
    pub fn next_name(&self) -> String {
        self.names.get(self.splits.len()).cloned().unwrap_or_else(|| format!("Split {}", self.splits.len() + 1))
    }

    /// Takes a split. A run with names stops on its last one, and says so; its records are updated by `keep`.
    pub fn split(&mut self) -> Option<Event> {
        if !self.running || self.finished() {
            return None;
        }
        let last = self.splits.last().map(|s| s.at_ms).unwrap_or(0.0);
        let name = self.next_name();
        self.splits.push(Split { name, at_ms: self.elapsed_ms, lap_ms: self.elapsed_ms - last });
        if self.finished() {
            self.running = false;
            return Some(Event::RunDone);
        }
        Some(Event::Split)
    }

    /// How far ahead (negative) or behind the best run split `i` is, when there is a best run with that split.
    pub fn delta(&self, rec: &Records, i: usize) -> Option<f64> {
        Some(self.splits.get(i)?.at_ms - rec.best_run.get(i)?)
    }

    /// Is lap `i` the shortest that split has ever had (a gold one)?
    pub fn gold(&self, rec: &Records, i: usize) -> bool {
        match (self.splits.get(i), rec.best_laps.get(i)) {
            (Some(s), Some(b)) => s.lap_ms < *b,
            (Some(_), None) => true,
            _ => false,
        }
    }

    /// Folds a finished run into the records: any lap that beat the best lap, and the whole run when it is the best (or the first).
    /// Only runs that took every named split count. Returns true when the best run changed.
    pub fn keep(&self, rec: &mut Records) -> bool {
        if !self.finished() {
            return false;
        }
        for (i, s) in self.splits.iter().enumerate() {
            match rec.best_laps.get_mut(i) {
                Some(b) if s.lap_ms < *b => *b = s.lap_ms,
                Some(_) => {}
                None => rec.best_laps.push(s.lap_ms),
            }
        }
        let total = self.splits.last().map(|s| s.at_ms).unwrap_or(f64::MAX);
        let beats = rec.best_run.last().is_none_or(|b| total < *b) || rec.best_run.len() != self.splits.len();
        if beats {
            rec.best_run = self.splits.iter().map(|s| s.at_ms).collect();
        }
        beats
    }
}

// ---------------------------------------------------------------- the countdown

#[derive(Clone, Debug, PartialEq)]
pub struct Countdown {
    pub remaining_ms: f64,
    pub running: bool,
}

impl Countdown {
    pub fn new(s: &Settings) -> Countdown {
        Countdown { remaining_ms: s.countdown_secs * 1000.0, running: false }
    }

    pub fn reset(&mut self, s: &Settings) {
        *self = Countdown::new(s);
    }

    pub fn tick(&mut self, s: &Settings, ms: f64) -> Option<Event> {
        if !self.running || ms <= 0.0 {
            return None;
        }
        if ms >= self.remaining_ms {
            self.remaining_ms = s.countdown_secs * 1000.0;
            self.running = false;
            return Some(Event::TimeUp);
        }
        self.remaining_ms -= ms;
        None
    }
}

// ---------------------------------------------------------------- how a time is said

/// A time on a clock: "24:13", or "1:02:03" past an hour. With `tenths` a stopwatch shows "01:23.4".
pub fn clock(ms: f64, tenths: bool, round_up: bool) -> String {
    let ms = ms.max(0.0);
    // A countdown shows the second it is still in ("0:01" until it ends), a stopwatch the one it has finished.
    let total = if round_up { (ms / 1000.0).ceil() } else { (ms / 1000.0).floor() } as u64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    let base = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") };
    if tenths { format!("{base}.{}", ((ms % 1000.0) / 100.0).floor() as u32) } else { base }
}

/// A gap to the best run: "+0:04.2" behind, "-0:01.0" ahead.
pub fn delta_words(ms: f64) -> String {
    let sign = if ms < 0.0 { '-' } else { '+' };
    let a = ms.abs();
    let (m, s, t) = ((a / 60_000.0).floor() as u64, ((a / 1000.0).floor() as u64) % 60, ((a % 1000.0) / 100.0).floor() as u32);
    format!("{sign}{m}:{s:02}.{t}")
}

/// Splits as one name a line, back to a list (empty lines dropped, names cut to something that fits a panel).
pub fn names_from_text(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim().chars().take(40).collect::<String>()).filter(|l| !l.is_empty()).take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Settings {
        Settings { work_min: 25.0, short_min: 5.0, long_min: 15.0, rounds: 4, countdown_secs: 60.0 }
    }

    fn run(p: &mut Pomodoro, mins: f64, auto: bool) -> Vec<Event> {
        p.tick(&s(), mins * MIN, auto)
    }

    #[test]
    fn a_focus_round_ends_in_a_break_that_waits_for_you() {
        let mut p = Pomodoro::new(&s());
        p.running = true;
        assert!(run(&mut p, 24.0, false).is_empty());
        let ev = run(&mut p, 1.0, false);
        assert_eq!(ev, vec![Event::PhaseDone { was: Phase::Focus, then: Phase::ShortBreak }]);
        assert!(!p.running, "waits for Start");
        assert_eq!((p.phase, p.remaining_ms, p.done), (Phase::ShortBreak, 5.0 * MIN, 1));
    }

    #[test]
    fn the_fourth_round_earns_the_long_break_and_then_it_starts_over() {
        let mut p = Pomodoro::new(&s());
        p.running = true;
        let mut seen = Vec::new();
        for _ in 0..8 {
            seen.extend(run(&mut p, 30.0, true));
        }
        let phases: Vec<Phase> = seen.iter().map(|e| if let Event::PhaseDone { was, .. } = e { *was } else { unreachable!() }).collect();
        assert_eq!(&phases[..7], &[Phase::Focus, Phase::ShortBreak, Phase::Focus, Phase::ShortBreak, Phase::Focus, Phase::ShortBreak, Phase::Focus]);
        assert!(seen.contains(&Event::PhaseDone { was: Phase::Focus, then: Phase::LongBreak }));
    }

    #[test]
    fn after_the_long_break_it_is_round_one_again() {
        let mut p = Pomodoro::new(&s());
        p.running = true;
        // Four focus rounds and three short breaks, then the long one: 4 x 25 + 3 x 5 + 15 minutes.
        let ev = run(&mut p, 4.0 * 25.0 + 3.0 * 5.0 + 15.0, true);
        assert_eq!(ev.len(), 8);
        assert_eq!((p.phase, p.round), (Phase::Focus, 1));
        assert_eq!(p.done, 4);
    }

    #[test]
    fn a_long_sleep_crosses_several_phases_only_when_they_start_by_themselves() {
        let mut a = Pomodoro::new(&s());
        a.running = true;
        assert_eq!(run(&mut a, 59.0, true).len(), 3);
        let mut b = Pomodoro::new(&s());
        b.running = true;
        assert_eq!(run(&mut b, 59.0, false).len(), 1);
    }

    #[test]
    fn paused_means_no_time_passes_and_skip_moves_on_without_counting_a_round() {
        let mut p = Pomodoro::new(&s());
        assert!(run(&mut p, 100.0, true).is_empty());
        assert_eq!(p.remaining_ms, 25.0 * MIN);
        p.skip(&s());
        assert_eq!((p.phase, p.done), (Phase::ShortBreak, 0));
        p.reset(&s());
        assert_eq!((p.phase, p.round), (Phase::Focus, 1));
    }

    #[test]
    fn the_label_and_the_ring_follow_the_round() {
        let mut p = Pomodoro::new(&s());
        assert_eq!(p.label(&s()), "Focus 1 of 4");
        p.running = true;
        run(&mut p, 12.5, true);
        assert!((p.progress(&s()) - 0.5).abs() < 1e-9);
        p.skip(&s());
        assert_eq!(p.label(&s()), "Short break");
    }

    #[test]
    fn settings_are_kept_sensible_and_survive_a_round_trip() {
        let wild = Settings { work_min: -3.0, short_min: f64::NAN, long_min: 9999.0, rounds: 0, countdown_secs: 1.0 }.clean();
        assert_eq!((wild.work_min, wild.short_min, wild.long_min, wild.rounds, wild.countdown_secs), (1.0, 5.0, 120.0, 1, 5.0));
        let a = Settings { work_min: 50.0, short_min: 10.0, long_min: 30.0, rounds: 3, countdown_secs: 90.0 };
        assert_eq!(Settings::from_json(&a.to_json()), a);
        assert_eq!(Settings::from_json(&json!({})), Settings::default());
    }

    fn started(names: &[&str]) -> Stopwatch {
        let mut w = Stopwatch { names: names.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        w.running = true;
        w
    }

    #[test]
    fn splits_record_the_time_and_the_lap_and_take_their_names_in_order() {
        let mut w = started(&["Sketch", "Lines", "Colour"]);
        w.tick(65_000.0);
        assert_eq!(w.split(), Some(Event::Split));
        w.tick(30_000.0);
        w.split();
        assert_eq!(w.splits[0], Split { name: "Sketch".into(), at_ms: 65_000.0, lap_ms: 65_000.0 });
        assert_eq!(w.splits[1], Split { name: "Lines".into(), at_ms: 95_000.0, lap_ms: 30_000.0 });
        assert_eq!(w.next_name(), "Colour");
        w.tick(5_000.0);
        assert_eq!(w.split(), Some(Event::RunDone));
        assert!(!w.running && w.finished());
        assert_eq!(w.split(), None, "nothing left to take");
    }

    #[test]
    fn a_free_run_names_its_own_splits_and_never_finishes() {
        let mut w = started(&[]);
        w.tick(1000.0);
        w.split();
        w.tick(1000.0);
        w.split();
        assert_eq!(w.splits.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Split 1", "Split 2"]);
        assert!(w.running && !w.finished());
    }

    #[test]
    fn a_stopped_watch_takes_no_splits_and_reset_clears_the_run_but_keeps_the_names() {
        let mut w = started(&["A"]);
        w.running = false;
        assert_eq!(w.split(), None);
        w.running = true;
        w.tick(500.0);
        w.split();
        w.reset();
        assert_eq!((w.elapsed_ms, w.splits.len(), w.names.len()), (0.0, 0, 1));
    }

    #[test]
    fn the_best_run_is_kept_and_later_runs_are_measured_against_it() {
        let mut rec = Records::default();
        let mut first = started(&["A", "B"]);
        first.tick(10_000.0);
        first.split();
        first.tick(20_000.0);
        first.split();
        assert!(first.keep(&mut rec), "the first run is the best so far");
        assert_eq!((rec.best_run.clone(), rec.best_laps.clone()), (vec![10_000.0, 30_000.0], vec![10_000.0, 20_000.0]));
        let mut second = started(&["A", "B"]);
        second.tick(9_000.0);
        second.split();
        second.tick(25_000.0);
        second.split();
        assert_eq!(second.delta(&rec, 0), Some(-1000.0));
        assert_eq!(second.delta(&rec, 1), Some(4000.0));
        assert!(second.gold(&rec, 0) && !second.gold(&rec, 1));
        assert!(!second.keep(&mut rec), "slower overall, so not the best run");
        assert_eq!(rec.best_run, vec![10_000.0, 30_000.0]);
        assert_eq!(rec.best_laps, vec![9_000.0, 20_000.0], "but its quick first lap is remembered");
    }

    #[test]
    fn a_run_that_was_not_finished_is_not_kept() {
        let mut rec = Records::default();
        let mut w = started(&["A", "B"]);
        w.tick(1000.0);
        w.split();
        assert!(!w.keep(&mut rec));
        assert_eq!(rec, Records::default());
    }

    #[test]
    fn a_countdown_rings_once_and_is_ready_to_go_again() {
        let mut c = Countdown::new(&s());
        c.running = true;
        assert_eq!(c.tick(&s(), 59_000.0), None);
        assert_eq!(c.tick(&s(), 1_000.0), Some(Event::TimeUp));
        assert!(!c.running);
        assert_eq!(c.remaining_ms, 60_000.0);
        assert_eq!(c.tick(&s(), 5_000.0), None, "stopped");
    }

    #[test]
    fn times_read_the_way_a_clock_does() {
        assert_eq!(clock(25.0 * MIN, false, true), "25:00");
        assert_eq!(clock(1.0, false, true), "00:01");
        assert_eq!(clock(1.0, false, false), "00:00");
        assert_eq!(clock(3_723_400.0, false, false), "1:02:03");
        assert_eq!(clock(83_400.0, true, false), "01:23.4");
        assert_eq!(clock(-5.0, false, true), "00:00");
        assert_eq!(delta_words(4200.0), "+0:04.2");
        assert_eq!(delta_words(-1000.0), "-0:01.0");
    }

    #[test]
    fn split_names_come_one_a_line() {
        assert_eq!(names_from_text("  Sketch \n\nLines\n   \nColour"), ["Sketch", "Lines", "Colour"]);
        assert!(names_from_text(&"x\n".repeat(100)).len() <= 40);
    }
}
