//! The Timers panel: a pomodoro, a stopwatch with speedrun-style splits, and a countdown, in one place (`pomodoro-timer`,
//! `stopwatch-splits`). When a round ends or the time is up it rings a gentle chime (`fl_audio::chime`) and Quill cheers in a
//! toast; the one you are watching can sit on the stream overlay too. The rules are `model.rs`; this keeps the time, rings
//! and saves what you set (`timers.json`, beside the other settings).

pub mod model;
mod panel;

pub use panel::TimersPanel;

use crate::app::ask::{Queue, ToastOpts};
use crate::app::mascot::timing::Beat;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::prefs::{config_dir, write_atomic};
use crate::app::sound::Sound;
use fl_audio::chime::Chime;
use fl_doc::choices::{AskOpts, ChoiceDef, ChoiceOption, Choices};
use model::{Countdown, Event, Phase, Pomodoro, Records, Settings, Stopwatch};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Pomodoro,
    Stopwatch,
    Countdown,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Pomodoro, Tab::Stopwatch, Tab::Countdown];
    pub fn word(self) -> &'static str {
        match self {
            Tab::Pomodoro => "Pomodoro",
            Tab::Stopwatch => "Stopwatch",
            Tab::Countdown => "Countdown",
        }
    }
    fn id(self) -> &'static str {
        match self {
            Tab::Pomodoro => "pomodoro",
            Tab::Stopwatch => "stopwatch",
            Tab::Countdown => "countdown",
        }
    }
    fn of(id: &str) -> Tab {
        Tab::ALL.into_iter().find(|t| t.id() == id).unwrap_or(Tab::Pomodoro)
    }
}

/// Everything the panel shows and the commands change.
pub struct State {
    pub settings: Settings,
    pub pomo: Pomodoro,
    pub watch: Stopwatch,
    pub count: Countdown,
    pub records: Records,
    /// What this run is raced against: the records as they were when it began, so a finished run is not measured against itself.
    pub race: Records,
    pub tab: Tab,
    /// Ring a chime when something ends.
    pub chime: bool,
    /// Quill cheers in a toast when something ends.
    pub cheer: bool,
    /// Show the timer you are on the stream overlay.
    pub on_overlay: bool,
    /// The Splits box as typed (one name a line).
    pub names_text: String,
    /// Events from buttons and commands, rung at the next frame with the ones time brings.
    outbox: Vec<Event>,
    last: Option<f64>,
    dirty: bool,
}

impl State {
    pub fn new() -> State {
        let settings = Settings::default();
        State { pomo: Pomodoro::new(&settings), count: Countdown::new(&settings), watch: Stopwatch::default(), records: Records::default(), race: Records::default(), settings, tab: Tab::Pomodoro, chime: true, cheer: true, on_overlay: false, names_text: String::new(), outbox: Vec::new(), last: None, dirty: false }
    }

    pub fn changed(&mut self) {
        self.dirty = true;
    }

    /// Is any of the three going?
    pub fn any_running(&self) -> bool {
        self.pomo.running || self.watch.running || self.count.running
    }

    /// Start or pause the one on show.
    pub fn toggle(&mut self) {
        match self.tab {
            Tab::Pomodoro => self.pomo.running = !self.pomo.running,
            Tab::Stopwatch => {
                // Start after a finished run is a new run; a fresh one is raced against the best so far.
                if self.watch.finished() {
                    self.watch.reset();
                }
                if self.watch.elapsed_ms == 0.0 {
                    self.race = self.records.clone();
                }
                self.watch.running = !self.watch.running;
            }
            Tab::Countdown => self.count.running = !self.count.running,
        }
        self.last = None;
    }

    pub fn running_here(&self) -> bool {
        match self.tab {
            Tab::Pomodoro => self.pomo.running,
            Tab::Stopwatch => self.watch.running,
            Tab::Countdown => self.count.running,
        }
    }

    pub fn reset_here(&mut self) {
        match self.tab {
            Tab::Pomodoro => self.pomo.reset(&self.settings),
            Tab::Stopwatch => {
                self.watch.reset();
                self.race = self.records.clone();
            }
            Tab::Countdown => self.count.reset(&self.settings),
        }
    }

    /// The settings changed: a timer that has not started takes the new length at once.
    pub fn settings_changed(&mut self) {
        self.settings = self.settings.clone().clean();
        if !self.pomo.running {
            self.pomo.remaining_ms = Pomodoro::length_of(&self.settings, self.pomo.phase);
        }
        if !self.count.running {
            self.count = Countdown::new(&self.settings);
        }
        self.pomo.round = self.pomo.round.min(self.settings.rounds);
        self.dirty = true;
    }

    /// Takes a split on the stopwatch. Says what happened.
    pub fn split(&mut self) -> Option<Event> {
        let e = self.watch.split();
        if e == Some(Event::RunDone) {
            self.watch.keep(&mut self.records);
        }
        if let Some(e) = e {
            self.dirty = true;
            self.outbox.push(e);
        }
        e
    }

    /// The names box was edited.
    pub fn set_names(&mut self, text: &str) {
        self.names_text = text.to_string();
        self.watch.names = model::names_from_text(text);
        self.dirty = true;
    }

    /// Time moves on to `now` (seconds on the app's clock). `auto`: the next round starts by itself.
    pub fn advance(&mut self, now: f64, auto: bool) -> Vec<Event> {
        let dt = self.last.map(|l| ((now - l) * 1000.0).max(0.0)).unwrap_or(0.0);
        self.last = Some(now);
        let mut out = self.pomo.tick(&self.settings, dt, auto);
        self.watch.tick(dt);
        out.extend(self.count.tick(&self.settings, dt));
        out
    }

    pub fn to_json(&self) -> Value {
        json!({
            "settings": self.settings.to_json(),
            "tab": self.tab.id(), "chime": self.chime, "cheer": self.cheer, "onOverlay": self.on_overlay,
            "names": self.watch.names,
            "bestRun": self.records.best_run, "bestLaps": self.records.best_laps,
        })
    }

    pub fn load(&mut self, v: &Value) {
        self.settings = Settings::from_json(v.get("settings").unwrap_or(&Value::Null));
        self.tab = Tab::of(v.get("tab").and_then(Value::as_str).unwrap_or(""));
        self.chime = v.get("chime").and_then(Value::as_bool).unwrap_or(true);
        self.cheer = v.get("cheer").and_then(Value::as_bool).unwrap_or(true);
        self.on_overlay = v.get("onOverlay").and_then(Value::as_bool).unwrap_or(false);
        let names: Vec<String> = v.get("names").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        self.names_text = names.join("\n");
        self.watch.names = names;
        let nums = |k: &str| -> Vec<f64> { v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default() };
        self.records = Records { best_run: nums("bestRun"), best_laps: nums("bestLaps") };
        self.race = self.records.clone();
        self.pomo = Pomodoro::new(&self.settings);
        self.count = Countdown::new(&self.settings);
    }

    /// What the stream overlay may show of the timer on show: plain facts only (see `fl_stream::overlay`).
    pub fn overlay_fact(&self) -> Option<Value> {
        if !self.on_overlay {
            return None;
        }
        let s = &self.settings;
        let (kind, label, text, running) = match self.tab {
            Tab::Pomodoro => ("pomodoro", self.pomo.label(s), model::clock(self.pomo.remaining_ms, false, true), self.pomo.running),
            Tab::Stopwatch => ("stopwatch", if self.watch.finished() { "Done".to_string() } else { self.watch.next_name() }, model::clock(self.watch.elapsed_ms, true, false), self.watch.running),
            Tab::Countdown => ("countdown", "Countdown".to_string(), model::clock(self.count.remaining_ms, false, true), self.count.running),
        };
        // Only a timer that is going, or has something to show, goes up: a stopped zero is not worth a corner of the stream.
        let busy = running || (self.tab == Tab::Stopwatch && self.watch.elapsed_ms > 0.0);
        if !busy {
            return None;
        }
        let splits: Vec<Value> = if self.tab == Tab::Stopwatch {
            let from = self.watch.splits.len().saturating_sub(4);
            self.watch.splits.iter().enumerate().skip(from).map(|(i, sp)| json!({"name": sp.name, "time": model::clock(sp.at_ms, true, false), "delta": self.watch.delta(&self.race, i).map(model::delta_words), "gold": self.watch.gold(&self.race, i)})).collect()
        } else {
            Vec::new()
        };
        Some(json!({"kind": kind, "label": label, "text": text, "running": running, "splits": splits}))
    }
}

impl Default for State {
    fn default() -> State {
        State::new()
    }
}

fn path() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("timers.json"))
}

/// The remembered answer for how a round ends.
pub fn next_choice() -> ChoiceDef {
    let wait = ChoiceOption { value: "wait".into(), label: "Wait for me".into(), detail: Some("The next round or break is ready and waits. You press Start when you are.".into()), once: None, did: Some("Waited for you.".into()) };
    let go = ChoiceOption { value: "go".into(), label: "Start by itself".into(), detail: Some("A break starts as soon as a round ends, and the next round as soon as the break does.".into()), once: None, did: Some("Started the next one.".into()) };
    let mut d = ChoiceDef::new("timers.next", "When a timer round ends", "A round just ended. Should the next one start by itself?", vec![wait, go], "wait", "Timers");
    d.help = Some("Whether the pomodoro goes straight on to the next round or break, or waits for you to press Start.".into());
    d
}

/// The lines Quill says, going round in turn.
const CHEERS: [&str; 4] = ["Round done! Stretch your hands.", "That's a round! Water time?", "Nicely done. Rest your eyes a bit.", "Ding! You earned that break."];

fn say_for(e: Event, st: &State) -> Option<(String, &'static str)> {
    let s = &st.settings;
    Some(match e {
        Event::PhaseDone { was: Phase::Focus, then } => {
            let line = if then == Phase::LongBreak { format!("{} rounds done! Have a proper long break.", s.rounds) } else { CHEERS[(st.pomo.done as usize + 3) % CHEERS.len()].to_string() };
            (line, "cheer")
        }
        Event::PhaseDone { was: _, then } => (format!("Break's over. Ready for focus round {}?", if then == Phase::Focus { st.pomo.round } else { 1 }), "hop"),
        Event::TimeUp => ("Time's up!".to_string(), "cheer"),
        Event::RunDone => {
            let total = st.watch.splits.last().map(|x| model::clock(x.at_ms, true, false)).unwrap_or_default();
            (format!("Run finished in {total}!"), "cheer")
        }
        Event::Split => return None,
    })
}

fn chime_for(e: Event) -> Chime {
    match e {
        Event::PhaseDone { was: Phase::Focus, .. } => Chime::RoundDone,
        Event::PhaseDone { .. } => Chime::BreakDone,
        Event::TimeUp | Event::RunDone => Chime::TimeUp,
        Event::Split => Chime::Split,
    }
}

pub struct Timers {
    pub st: Rc<RefCell<State>>,
    choices: Choices,
    asks: Queue,
    sound: Rc<Sound>,
    /// Where the stream overlay looks for the timer (set each frame).
    overlay: Rc<RefCell<Option<Value>>>,
}

impl Timers {
    pub fn new(choices: Choices, asks: Queue, sound: Rc<Sound>, overlay: Rc<RefCell<Option<Value>>>) -> Timers {
        let mut st = State::new();
        if let Some(v) = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            st.load(&v);
        }
        Timers { st: Rc::new(RefCell::new(st)), choices, asks, sound, overlay }
    }

    /// The commands: the palette, the menus and keys all run these.
    pub fn register(&self, table: &mut CommandTable) {
        let st = &self.st;
        let on_tab = |tab: Tab| {
            let st = st.clone();
            Handler::new(move || {
                let mut s = st.borrow_mut();
                s.tab = tab;
                s.changed();
            })
        };
        table.register("timers.pomodoro", on_tab(Tab::Pomodoro));
        table.register("timers.stopwatch", on_tab(Tab::Stopwatch));
        table.register("timers.countdown", on_tab(Tab::Countdown));
        let s1 = st.clone();
        table.register("timers.startPause", Handler::new(move || s1.borrow_mut().toggle()).label({
            let s = st.clone();
            move || s.try_borrow().ok().map(|s| format!("{} the {}", if s.running_here() { "Pause" } else { "Start" }, s.tab.word().to_lowercase()))
        }));
        let s2 = st.clone();
        table.register("timers.reset", Handler::new(move || s2.borrow_mut().reset_here()));
        let s3 = st.clone();
        table.register("timers.skip", Handler::new(move || {
            let mut s = s3.borrow_mut();
            let set = s.settings.clone();
            s.pomo.skip(&set);
        }));
        let s4 = st.clone();
        table.register("timers.split", Handler::new(move || {
            s4.borrow_mut().split();
        }).enabled({
            let s = st.clone();
            move || s.try_borrow().map(|s| s.watch.running && !s.watch.finished()).unwrap_or(true)
        }).reason({
            let s = st.clone();
            move || s.try_borrow().ok().and_then(|s| (!s.watch.running).then(|| "Start the stopwatch first.".to_string()))
        }));
        let s5 = st.clone();
        table.register("timers.onOverlay", Handler::new(move || {
            let mut s = s5.borrow_mut();
            s.on_overlay = !s.on_overlay;
            s.changed();
        }).checked({
            let s = st.clone();
            move || s.try_borrow().map(|s| s.on_overlay).unwrap_or(false)
        }));
    }

    fn weak(&self) -> WeakTimers {
        WeakTimers { st: Rc::downgrade(&self.st), choices: self.choices.clone(), asks: self.asks.clone(), sound: self.sound.clone() }
    }

    /// Once a frame: time moves on, the chime rings and Quill cheers when something ends, and the settings are kept.
    pub fn frame(&self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let remembered = self.choices.remembered_choice("timers.next");
        let events = {
            let mut st = self.st.borrow_mut();
            let mut events = std::mem::take(&mut st.outbox);
            events.extend(st.advance(now, remembered.as_deref() == Some("go")));
            if st.any_running() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            events
        };
        for e in events {
            self.rang(e);
            // The first time a round ends, ask how the next one should begin; after that it is whatever was said.
            if matches!(e, Event::PhaseDone { .. }) && remembered.is_none() {
                let st = self.st.clone();
                let _ = self.choices.with_choice("timers.next", move |v| if v == "go" { st.borrow_mut().pomo.running = true }, &AskOpts::default());
            }
        }
        let (fact, save) = {
            let st = self.st.borrow_mut();
            (st.overlay_fact(), st.dirty.then(|| st.to_json()))
        };
        *self.overlay.borrow_mut() = fact;
        if let Some(j) = save {
            self.st.borrow_mut().dirty = false;
            if let Some(p) = path() {
                write_atomic(&p, &serde_json::to_vec_pretty(&j).unwrap_or_default());
            }
        }
    }

    fn rang(&self, e: Event) {
        self.weak().rang(e);
    }
}

/// What a command's closure holds, so it never keeps the timers alive.
#[derive(Clone)]
struct WeakTimers {
    st: std::rc::Weak<RefCell<State>>,
    choices: Choices,
    asks: Queue,
    sound: Rc<Sound>,
}

impl WeakTimers {
    /// The chime, and Quill's cheer.
    fn rang(&self, e: Event) {
        let Some(st) = self.st.upgrade() else { return };
        let (chime, cheer, say) = {
            let s = st.borrow();
            (s.chime, s.cheer, say_for(e, &s))
        };
        if chime {
            self.sound.ring(chime_for(e), 0.8);
        }
        if let (true, Some((words, anim))) = (cheer, say) {
            let _ = &self.choices;
            self.asks.toast(&words, ToastOpts { quill: Some(Some(vec![Beat::new(anim), Beat::new("idle")])), duration_ms: Some(6000), ..Default::default() });
        }
    }
}

#[cfg(test)]
mod tests;
