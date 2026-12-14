//! Check my pen with Quill (`src/tablet/check/`): a window that walks through one thing at a time (hover, press, lean, twist, flip, the
//! buttons, a fast scribble, the tablet's keys), says plainly what to do, ticks each off when it hears it, and only moves on when the
//! person presses Next (or skips a step the pen doesn't have). The end is a summary of what each button does, with a way to change it, and
//! a small report file for whoever is fixing pen support. The decisions about when a step is done are plain functions of what the pen
//! said during it (`step_done`) and of the walk (`pen_walk.rs`); the window only feeds them.
//!
//! A pen button may reach Frameling as a key, a key combination, a mouse button or a tablet button instead of the pen's own button.
//! The button steps listen for all of these, ask "is that this button?" before keeping one, and put what they learned in the pen
//! settings (`LearnedButtons`), where the pen path treats it as the pen's button (`app/pen/learned.rs`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};

use egui::{pos2, vec2, Context, Id, Key, Modifiers, Sense, Stroke};
use fl_pen::buttons::BarrelAction;
use fl_pen::settings::PenSettings;
use serde_json::{json, Value};

use crate::app::ask::{Kind, ToastOpts};
use crate::app::files::quill::{self, Qx};
use crate::app::files::ui;
use crate::app::mascot::{scripts, stage};
use crate::app::shell::theme::font;
use crate::app::mascot::lines::line;
use crate::app::pen::sample::{bits, RawPen};
use crate::app::tablet::trigger::Trigger;
use super::pen_live::{self, Live};
use super::pen_walk::{button_slot, Heard, Moved, Reply, Sent, Walk};
use crate::app::pen::learned::{modifier_trigger, ModSet};
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::Shell;

const MAX_WIDTH: f32 = 900.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Hover,
    Pressure,
    Tilt,
    Twist,
    Eraser,
    Barrel1,
    Barrel2,
    Scribble,
    Keys,
}

pub const STEPS: [Step; 9] = [Step::Hover, Step::Pressure, Step::Tilt, Step::Twist, Step::Eraser, Step::Barrel1, Step::Barrel2, Step::Scribble, Step::Keys];

impl Step {
    pub fn id(self) -> &'static str {
        match self {
            Step::Hover => "hover",
            Step::Pressure => "pressure",
            Step::Tilt => "tilt",
            Step::Twist => "twist",
            Step::Eraser => "eraser",
            Step::Barrel1 => "barrel1",
            Step::Barrel2 => "barrel2",
            Step::Scribble => "scribble",
            Step::Keys => "keys",
        }
    }

    /// What to do right now, said plainly, big on the screen.
    pub fn instruction(self) -> &'static str {
        match self {
            Step::Hover => "Hold your pen just above the pad",
            Step::Pressure => "Touch the pen to the pad and draw one line, pressing harder as you go",
            Step::Tilt => "Draw with the pen leaning over to the left, then to the right",
            Step::Twist => "Draw while you twist the pen in your fingers",
            Step::Eraser => "Flip the pen over and touch the pad with the eraser end",
            Step::Barrel1 => "Press the button nearest the tip",
            Step::Barrel2 => "Now press the button further up",
            Step::Scribble => "Scribble fast on the pad for a couple of seconds",
            Step::Keys => "Press a key on your tablet, or turn its ring or dial",
        }
    }

    /// A little more, in smaller words.
    pub fn hint(self) -> &'static str {
        match self {
            Step::Hover => "Keep it off the pad and wiggle it about a little.",
            Step::Pressure => "Start with the lightest touch you can, and finish pressing as hard as you can.",
            Step::Tilt => "Tip it right over, as if you were shading with the side of a pencil.",
            Step::Twist => "Most pens can't do this, so skip it if yours can't.",
            Step::Eraser => "Drag it along the pad a little.",
            Step::Barrel1 => "Press it and let go. You don't need to draw.",
            Step::Barrel2 => "Press it and let go. If your pen only has one button, skip this one.",
            Step::Scribble => "This tells Quill how many dots a second your pen sends.",
            Step::Keys => "Any one will do. Only tablets with keys or a ring have these.",
        }
    }

    /// The words on the skip button. A pen always has a tip, so the first, second and last steps say it plainly; the rest are things a pen
    /// may not have.
    pub fn skip_label(self) -> &'static str {
        match self {
            Step::Hover | Step::Pressure | Step::Scribble => "Skip this step",
            Step::Keys => "My tablet doesn't have this",
            _ => "My pen doesn't have this",
        }
    }

    /// The grey pad is wanted for this step (the button steps listen without it).
    pub fn wants_pad(self) -> bool {
        !matches!(self, Step::Barrel1 | Step::Barrel2 | Step::Keys)
    }

    /// A button step, which listens for keys and mouse buttons as well as the pen's own button.
    pub fn is_button(self) -> bool {
        button_slot(self).is_some()
    }
}

/// The smallest and largest of something seen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Range {
    fn add(&mut self, v: f64) {
        self.min = Some(self.min.map_or(v, |m| m.min(v)));
        self.max = Some(self.max.map_or(v, |m| m.max(v)));
    }
}

/// What the pen said during a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Samples from a pen, hovering, touching.
    pub pen: u32,
    pub hover: u32,
    pub contact: u32,
    pub pressure: Range,
    pub pressure_values: Vec<f64>,
    pub tilt_x: Range,
    pub tilt_y: Range,
    pub twist: Range,
    pub twist_values: Vec<f64>,
    pub eraser: u32,
    pub bit2: u32,
    pub bit4: u32,
    pub first_contact: Option<f64>,
    pub last_contact: Option<f64>,
    /// Keys, dial turns and tablet buttons seen (a key that only moves around a window does not count).
    pub keys: u32,
    /// Readings from a mouse or finger, which a pen should not be sending.
    pub other: u32,
}

impl Stats {
    /// Takes one reading in (`t` in seconds).
    pub fn take(&mut self, s: &RawPen, t: f64) {
        if !s.in_range {
            return;
        }
        if !s.source.is_pen() {
            self.other += 1;
            return;
        }
        self.pen += 1;
        if s.touching {
            self.contact += 1;
            self.first_contact.get_or_insert(t);
            self.last_contact = Some(t);
            self.pressure.add(s.pressure as f64);
            let r = (s.pressure as f64 * 20.0).round() as i64;
            if !self.pressure_values.iter().any(|v| (*v * 20.0).round() as i64 == r) {
                self.pressure_values.push(s.pressure as f64);
            }
            if let Some(w) = s.twist {
                self.twist.add(w as f64);
                if !self.twist_values.contains(&(w as f64)) && self.twist_values.len() < 64 {
                    self.twist_values.push(w as f64);
                }
            }
        } else {
            self.hover += 1;
        }
        if let Some([x, y]) = s.tilt {
            self.tilt_x.add(x as f64);
            self.tilt_y.add(y as f64);
        }
        if s.eraser || s.buttons & bits::ERASER != 0 {
            self.eraser += 1;
        }
        if s.buttons & bits::BARREL1 != 0 {
            self.bit2 += 1;
        }
        if s.buttons & bits::BARREL2 != 0 {
            self.bit4 += 1;
        }
    }
}

/// True when the step's own job has been done, from what was seen during it. `before` is what the barrel step before this one saw, so the
/// second button has to be a different bit from the first.
pub fn step_done(id: Step, s: &Stats, before: Option<&Stats>) -> bool {
    match id {
        Step::Hover => s.hover >= 6,
        Step::Pressure => {
            let (Some(lo), Some(hi)) = (s.pressure.min, s.pressure.max) else { return false };
            s.contact >= 6 && lo <= 0.35 && hi >= 0.65 && s.pressure_values.len() >= 4
        }
        Step::Tilt => matches!((s.tilt_x.min, s.tilt_x.max), (Some(lo), Some(hi)) if s.pen >= 4 && lo <= -15.0 && hi >= 15.0),
        Step::Twist => matches!((s.twist.min, s.twist.max), (Some(lo), Some(hi)) if s.contact >= 4 && hi - lo >= 45.0 && s.twist_values.len() >= 4),
        Step::Eraser => s.eraser >= 1,
        // Either bit will do: Linux sends the button nearest the tip as bit 4, the standard says bit 2.
        Step::Barrel1 => s.bit2 + s.bit4 >= 1,
        // The second button is the bit the first did not use (when the first was done, so a held button is not counted twice).
        Step::Barrel2 => match before {
            Some(b) if !(b.bit2 > 0 && b.bit4 > 0) => {
                if b.bit2 > 0 {
                    s.bit4 >= 1
                } else {
                    s.bit2 >= 1
                }
            }
            _ => s.bit2 + s.bit4 >= 1,
        },
        Step::Scribble => matches!((s.first_contact, s.last_contact), (Some(a), Some(b)) if s.contact >= 30 && b - a >= 0.4),
        Step::Keys => s.keys >= 1,
    }
}

/// How many readings a second the pen gave during the scribble.
pub fn rate_of(s: &Stats) -> Option<f64> {
    match (s.first_contact, s.last_contact) {
        (Some(a), Some(b)) if b > a => Some(s.contact as f64 / (b - a)),
        _ => None,
    }
}

/// The report's file name.
pub fn report_file_name(date: &str) -> String {
    format!("frameling-tablet-report-{date}.json")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Quill asks first (the first time a pen is seen): Let's go, Not now or Don't ask again.
    Offer,
    Run,
    /// The walk is over: what each button does, with a way to change it, then saving the report.
    Summary,
    Saved,
}

/// What is remembered about the check between runs (`checkMemory`): a saved report means it is never offered by itself again, and
/// "Don't ask again" means the same. It is still there in Preferences, Diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub done: bool,
    pub declined: bool,
}

impl Memory {
    fn file() -> Option<std::path::PathBuf> {
        crate::app::shell::prefs::config_dir().map(|d| d.join("pen-check.json"))
    }

    /// What was kept in the settings folder.
    pub fn load() -> Memory {
        let v: Value = Memory::file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Memory { done: v["done"] == true, declined: v["declined"] == true }
    }

    fn save(&self) {
        let Some(p) = Memory::file() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, json!({"done": self.done, "declined": self.declined}).to_string());
    }
}

/// How long Quill waits after a pen shows up before he asks (so it never lands mid line).
pub const OFFER_DELAY: f64 = 0.9;
/// How long the eraser step waits before Quill offers "it doesn't show up here".
pub const ERASER_HELP_AFTER: f64 = 6.0;

/// Linux with the pen coming in through X11 (or not known): the eraser end may not show up as one. Wayland marks it properly.
pub fn eraser_may_hide() -> bool {
    cfg!(target_os = "linux") && !(std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") && std::env::var_os("WAYLAND_DISPLAY").is_some())
}

/// A hint for something heard that the step was not asking for: the pen touching when it should hover, or hovering when it should press.
/// None when what was heard is just what is wanted, or nothing yet.
pub fn wrong_hint(step: Step, s: &Stats) -> Option<&'static str> {
    match step {
        Step::Hover if s.contact > 0 && s.hover < 6 => Some("That was the pen touching. For this one, hold it just above the pad."),
        Step::Pressure | Step::Tilt | Step::Twist | Step::Scribble if s.contact == 0 && s.hover >= 30 => Some("I can hear the pen above the pad. Touch it down and draw."),
        _ => None,
    }
}

/// How long modifier keys pressed on their own wait before they are put forward as a button, so Ctrl and then Z, pressed a moment apart,
/// are heard as Ctrl+Z and not as Ctrl.
pub const MODIFIER_SETTLE: f64 = 0.25;

pub struct PenCheck {
    pub open: Rc<Cell<bool>>,
    memory: Memory,
    /// Offered once per run of the app: "Not now", or closing it half way, waits for the next time the app is started.
    offered: bool,
    /// When a pen was seen: the time Quill's offer is due.
    offer_due: Option<f64>,
    /// The pen's tip is down right now (an offer waits for the stroke to end).
    tip_now: bool,
    /// The window about to open is Quill's offer, not the steps.
    offer_now: bool,
    /// The eraser step has gone quiet: Quill says so and offers "My pen's eraser end doesn't show up here".
    eraser_help: bool,
    /// What Quill said first after a skip, ahead of the next step's words.
    lead: Option<&'static str>,
    /// A step skipped for a reason worth putting in the report.
    reasons: Vec<(Step, &'static str)>,
    was_open: bool,
    phase: Phase,
    /// Where the walk is, what is done or skipped, and what the button steps heard.
    pub walk: Walk,
    stats: Vec<Stats>,
    trail: Vec<(egui::Pos2, f32)>,
    clock: f64,
    saving: Option<Receiver<Result<(), String>>>,
    problem: Option<&'static str>,
    ever_pen: bool,
    /// The live readout: the pen as it is now, the buttons, the keys and dials.
    live: Live,
    /// When the step in hand began, on the window's clock, for the "I can't hear a pen" hint.
    step_began: f64,
    /// The pen's own button bits (2 and 4) down at the last reading, to see a fresh press.
    prev_bits: u32,
    /// The modifier keys down at the last frame, to see one go down on its own.
    prev_mods: ModSet,
    /// Modifier keys that went down on their own, and when: heard as a button once nothing else comes with them.
    pending_mods: Option<(ModSet, f64)>,
    /// The pen settings as the app has them (the check changes the buttons in them), and what it changed, for the app to take.
    pub settings: PenSettings,
    pub changed: Option<PenSettings>,
    /// The check has changed the settings this run, so the app's copy is not read over them.
    touched: bool,
}

/// Set by Preferences > Diagnostics (and any other button) to open the check; the window picks it up on its next frame.
pub static CHECK_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl PenCheck {
    pub fn new() -> PenCheck {
        PenCheck {
            open: Rc::default(),
            memory: Memory::default(),
            offered: false,
            offer_due: None,
            tip_now: false,
            offer_now: false,
            eraser_help: false,
            lead: None,
            reasons: vec![],
            was_open: false,
            phase: Phase::Run,
            walk: Walk::new(),
            stats: vec![Stats::default(); STEPS.len()],
            trail: vec![],
            clock: 0.0,
            saving: None,
            problem: None,
            ever_pen: false,
            live: Live::default(),
            step_began: 0.0,
            prev_bits: 0,
            prev_mods: ModSet::default(),
            pending_mods: None,
            settings: PenSettings::default(),
            changed: None,
            touched: false,
        }
    }

    /// For pictures (`--show pencheck:offer`, `pencheck:eraser`, `pencheck:barrel2`, `pencheck:heard`, `pencheck:summary`...): the window on
    /// Quill's offer, on a step with the ones before it done, on a button step that has heard a key and is asking, or on the summary.
    pub fn show_named(&mut self, name: &str) {
        self.offered = true;
        self.open.set(true);
        self.was_open = false;
        if name == "offer" {
            self.offer_now = true;
            return;
        }
        self.reset();
        let (step, summary) = match name {
            "summary" => (STEPS.len() - 1, true),
            "heard" => (STEPS.iter().position(|s| *s == Step::Barrel2).unwrap_or(0), false),
            id => (STEPS.iter().position(|s| s.id() == id).unwrap_or(0), false),
        };
        for s in &STEPS[..step] {
            self.walk.finish_step(*s);
        }
        self.walk.step = step;
        self.ever_pen = true;
        if name == "eraser" {
            self.eraser_help = true;
            self.stats[step].pen = 8;
        }
        // The buttons found on the way there, as a tablet that sends its second button as a key would give them.
        let has = |s: Step| STEPS[..step].contains(&s);
        if has(Step::Barrel1) {
            self.walk.sent[0] = Some(Sent::Pen(bits::BARREL1));
        }
        if has(Step::Barrel2) {
            self.walk.sent[1] = Some(Sent::Other(Trigger::Key("Ctrl+Alt+Z".into())));
        }
        if name == "heard" {
            self.walk.candidate = Some(Trigger::Key("Ctrl+Alt+Z".into()));
        }
        if summary {
            self.walk.finish_step(Step::Keys);
            self.finish_walk();
        }
    }

    /// The memory in the settings folder, for the app (a test starts with none).
    pub fn with_memory(mut self) -> PenCheck {
        self.memory = Memory::load();
        self
    }

    pub fn register(&self, table: &mut CommandTable) {
        table.register("pen.check", Handler::new(|| CHECK_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed)));
    }

    /// The app's pen settings, each frame while the check is open. Once the check has changed them they are its own until it closes.
    pub fn sync_settings(&mut self, s: &PenSettings) {
        if !self.touched && self.settings != *s {
            self.settings = s.clone();
        }
    }

    fn reset(&mut self) {
        let phase = if std::mem::take(&mut self.offer_now) { Phase::Offer } else { Phase::Run };
        *self = PenCheck { open: self.open.clone(), memory: self.memory, offered: self.offered, phase, was_open: true, settings: self.settings.clone(), ..PenCheck::new() };
    }

    /// The step in hand heard a press: a button step takes it, or asks about it.
    fn hear(&mut self, h: Heard) -> Reply {
        if self.phase != Phase::Run {
            return Reply::Ignored;
        }
        self.walk.hear(h)
    }

    /// The pen's readings since the last frame, taken in for the step that is on.
    pub fn feed(&mut self, raw: &[RawPen], time: f64) {
        if !self.open.get() {
            self.notice(raw, time);
            return;
        }
        // The live readout follows the pen whatever the step, and after the last one too.
        for s in raw {
            self.live.take(s, time);
        }
        if self.phase != Phase::Run {
            return;
        }
        self.clock = time;
        if self.step_began == 0.0 {
            self.step_began = time;
        }
        for s in raw {
            if s.in_range && s.source.is_pen() {
                self.ever_pen = true;
                // One of the pen's own buttons going down is a press for a button step, which takes it as it is.
                let now_bits = s.buttons & (bits::BARREL1 | bits::BARREL2);
                let fresh = now_bits & !self.prev_bits;
                self.prev_bits = now_bits;
                for bit in [bits::BARREL1, bits::BARREL2] {
                    if fresh & bit != 0 {
                        self.hear(Heard::Pen(bit));
                    }
                }
            } else if !s.in_range {
                self.prev_bits = 0;
            }
            let step = self.walk.step;
            self.stats[step].take(s, if s.t != 0.0 { s.t } else { s.arrived });
            if let (Some(p), true) = (s.pos, s.touching) {
                self.trail.push((pos2(p[0], p[1]), s.pressure));
                if self.trail.len() > 4000 {
                    self.trail.drain(..1000);
                }
            }
        }
        // A step is ticked when it has heard what it asked for. It then waits for Next: nothing moves on its own.
        let id = self.walk.current();
        if !matches!(id, Step::Barrel1 | Step::Barrel2 | Step::Keys) && step_done(id, &self.stats[self.walk.step], None) {
            self.walk.finish_step(id);
        }
    }

    /// A pen has been seen: if the check was never finished or turned down, Quill offers it, once this run, a moment later.
    fn notice(&mut self, raw: &[RawPen], time: f64) {
        let pens = raw.iter().filter(|s| s.in_range && s.source.is_pen());
        if let Some(last) = pens.clone().last() {
            self.tip_now = last.touching;
        }
        if !self.offered && self.offer_due.is_none() && !self.memory.done && !self.memory.declined && pens.count() > 0 {
            self.offer_due = Some(time + OFFER_DELAY);
        }
    }

    /// Quill's offer is due and nothing is in the way: the window opens on it. If something is open or a stroke is on, it asks again with the
    /// next pen reading.
    fn offer_if_due(&mut self, now: f64, busy: bool) {
        let Some(due) = self.offer_due else { return };
        if now < due {
            return;
        }
        self.offer_due = None;
        if busy || self.tip_now || self.offered || self.memory.done || self.memory.declined {
            return;
        }
        self.offered = true;
        self.offer_now = true;
        self.open.set(true);
    }

    /// Sets up for a new step after a move.
    fn moved(&mut self, m: Moved) {
        self.eraser_help = false;
        self.step_began = 0.0;
        self.pending_mods = None;
        match m {
            Moved::On => self.trail.clear(),
            Moved::Finished => self.finish_walk(),
            Moved::Stayed => {}
        }
    }

    /// The walk is over: what it found goes into the pen settings, and the summary shows it.
    fn finish_walk(&mut self) {
        self.phase = Phase::Summary;
        self.lead = None;
        self.walk.apply(&mut self.settings);
        self.touched = true;
        self.changed = Some(self.settings.clone());
    }

    /// The window is put away. Left half way it says it will ask again next time (not after the offer, or once the report is saved).
    fn leave(&mut self, shell: &mut Shell) {
        if !matches!(self.phase, Phase::Offer | Phase::Saved | Phase::Summary) {
            shell.asks.toast(&line("pen.check.later", &[]), ToastOpts::default());
        }
        self.open.set(false);
    }

    /// Whether the check is on screen (the window then takes the tablet's keys and dials for itself, and the shortcuts keep still).
    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// The keys, dial turns, mouse buttons and tablet buttons that arrived this frame (`pad` are the tablet's own buttons), with the
    /// modifier keys as they are now and the time. Every one is listed; a button step hears them as a button it is asking about, and the
    /// express keys step counts them. On a button step the keys and mouse buttons are taken out of the frame, so a key a tablet sends
    /// can't press one of the window's own buttons (Space on a focused Next) while it is being listened to.
    pub fn note_events(&mut self, events: &mut Vec<egui::Event>, pad: &[u8], now: f64) {
        if !self.open.get() {
            return;
        }
        let seen = crate::app::tablet::trigger::seen_in(events);
        let listening = self.phase == Phase::Run && self.walk.current().is_button() && !self.walk.is_done(self.walk.current());
        let mut got = pen_live::pressed_in(events);
        if listening {
            let mut gone: Vec<usize> = Vec::new();
            for s in &seen {
                if crate::app::tablet::trigger::Trigger::learnable(&s.trigger) && super::pen_walk::can_be_button(&s.trigger) && !matches!(s.trigger, Trigger::Scroll(_)) {
                    gone.extend(s.owns.iter().copied());
                    gone.push(s.index);
                }
            }
            gone.sort_unstable();
            gone.dedup();
            let mut n = 0;
            events.retain(|_| {
                let keep = gone.binary_search(&n).is_err();
                n += 1;
                keep
            });
        }
        got.extend(pad.iter().map(|n| Trigger::Pad(*n)));
        // Modifier keys on their own (Alt, Ctrl) make no key event, so they are watched for. A key that comes with them settles it.
        // egui hears of the modifier keys through these events.
        let m = events.iter().rev().find_map(|e| if let egui::Event::ModifiersChanged(m) = e { Some(ModSet::of(m)) } else { None }).unwrap_or(self.prev_mods);
        let rise = ModSet::rising(self.prev_mods, m);
        self.prev_mods = m;
        if got.iter().any(|t| matches!(t, Trigger::Key(_))) {
            self.pending_mods = None;
        } else if !rise.is_empty() {
            self.pending_mods = Some((self.pending_mods.map_or(rise, |(p, _)| p.union(rise)), self.pending_mods.map_or(now, |(_, t)| t)));
        }
        if let Some((set, since)) = self.pending_mods {
            if now - since >= MODIFIER_SETTLE {
                self.pending_mods = None;
                if listening {
                    got.extend(modifier_trigger(set));
                }
            }
        }
        self.note_triggers(&got);
    }

    /// Keys, dials and tablet buttons already read as triggers (the scripted hand for pictures gives them this way).
    pub fn note_triggers(&mut self, got: &[Trigger]) {
        if !self.open.get() {
            return;
        }
        for t in got {
            self.live.trigger(t);
            if self.phase != Phase::Run {
                continue;
            }
            let id = self.walk.current();
            if id.is_button() {
                self.hear(Heard::Other(t));
                continue;
            }
            if pen_live::counts_for_keys(t) {
                self.stats[self.walk.step].keys += 1;
                if id == Step::Keys {
                    self.walk.finish_step(id);
                }
            }
        }
    }

    /// What goes in the report: what the pen said in each step, and which steps were done or skipped.
    pub fn report(&self, app: &str, now: &str) -> Value {
        let steps: Vec<Value> = STEPS
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let s = &self.stats[i];
                let status = if self.walk.done.contains(id) { "done" } else if self.walk.skipped.contains(id) { "skipped" } else { "not-reached" };
                json!({"id": id.id(), "status": status, "reason": self.reasons.iter().find(|r| r.0 == *id).map(|r| r.1), "pen": s.pen, "hover": s.hover, "contact": s.contact, "pressure": {"min": s.pressure.min, "max": s.pressure.max}, "tiltX": {"min": s.tilt_x.min, "max": s.tilt_x.max}, "tiltY": {"min": s.tilt_y.min, "max": s.tilt_y.max}, "twist": {"min": s.twist.min, "max": s.twist.max}, "eraser": s.eraser, "bit2": s.bit2, "bit4": s.bit4, "keys": s.keys, "readingsPerSecond": rate_of(s)})
            })
            .collect();
        let keys: Vec<Value> = self.live.keys.iter().map(|(k, n)| json!({"key": k, "times": n})).collect();
        // How each button reached Frameling: the pen's own, or the key, mouse button or tablet button the person said it was.
        let sent = |i: usize| match &self.walk.sent[i] {
            Some(Sent::Pen(b)) => json!({"as": "pen", "bit": b}),
            Some(Sent::Other(t)) => json!({"as": "other", "is": t.to_text()}),
            None => Value::Null,
        };
        json!({"app": app, "native": true, "savedAt": now, "steps": steps, "buttonsSeen": self.live.buttons_seen, "buttons": {"first": sent(0), "second": sent(1)}, "keys": {"count": self.live.keys_total, "wheelEvents": self.live.wheels, "seen": keys}})
    }

    /// The row of dots under Quill: one for each step, filled when done, a dash when skipped, bigger for the one in hand.
    fn dots(&self, u: &mut egui::Ui, pal: &crate::app::shell::theme::Palette, width: f32) {
        let (r, _) = u.allocate_exact_size(vec2(width, 18.0), Sense::hover());
        let n = STEPS.len();
        let gap = ((width - 24.0) / (n as f32 - 1.0)).min(40.0);
        let p = u.painter();
        for (i, s) in STEPS.iter().enumerate() {
            let c = pos2(r.left() + 12.0 + gap * i as f32, r.center().y);
            let now = self.phase == Phase::Run && i == self.walk.step;
            if now {
                p.circle_filled(c, 8.0, pal.chosen_bg);
                p.circle_stroke(c, 8.0, Stroke::new(1.0, pal.chosen_fg));
            } else if self.walk.is_done(*s) {
                p.circle_filled(c, 5.0, pal.ok);
            } else if self.walk.is_skipped(*s) {
                p.circle_stroke(c, 5.0, Stroke::new(1.5, pal.faint));
                p.line_segment([c - vec2(2.5, 0.0), c + vec2(2.5, 0.0)], Stroke::new(1.5, pal.faint));
            } else {
                p.circle_filled(c, 4.0, pal.line);
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell) {
        // A button somewhere asked for the check: it opens, and Preferences gets out of its way (as today's does).
        if CHECK_REQUESTED.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.offered = true;
            self.offer_now = false;
            self.open.set(true);
            shell.prefs_win.close();
        }
        if !self.open.get() {
            self.was_open = false;
            let busy = shell.overlay_up();
            self.offer_if_due(ctx.input(|i| i.time), busy);
            if !self.open.get() {
                return;
            }
        }
        if !self.was_open {
            self.reset();
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "pen-check");
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.leave(shell);
            return;
        }
        // The save dialog that finished.
        if let Some(rx) = &self.saving {
            if let Ok(r) = rx.try_recv() {
                self.saving = None;
                match r {
                    Ok(()) => self.phase = Phase::Saved,
                    Err(e) if e.is_empty() => self.problem = Some("pen.check.cancelled"),
                    Err(_) => self.problem = Some("pen.check.failed"),
                }
            }
        }
        let (mut skip, mut skip_eraser, mut next, mut back, mut close, mut save, mut go, mut never, mut finish) = (false, false, false, false, false, false, false, false, false);
        let (mut use_it, mut try_again) = (false, false);
        let mut set_action: Option<(usize, BarrelAction)> = None;
        let mut set_eraser_end: Option<bool> = None;
        let id = self.walk.current();
        // The eraser end on X11 often comes as a normal pen: after a while with nothing seen, say so kindly and offer to move on.
        if self.phase == Phase::Run && id == Step::Eraser && !self.eraser_help && !self.walk.is_done(id) && self.stats[self.walk.step].pen > 0 && self.step_began > 0.0 && self.clock - self.step_began > ERASER_HELP_AFTER && eraser_may_hide() {
            self.eraser_help = true;
        }
        let eraser_help = self.eraser_help && id == Step::Eraser;
        let settled = self.walk.can_next();
        let step_done_now = self.walk.is_done(id);
        let candidate = self.walk.candidate.clone();
        let same_again = self.walk.same_again;
        let hint = wrong_hint(id, &self.stats[self.walk.step]).filter(|_| !step_done_now);
        // Only a mouse or a finger for a while: say so kindly.
        let no_pen = self.phase == Phase::Run && !self.ever_pen && self.stats[self.walk.step].other > 3 && self.clock - self.step_began > 8.0;
        let lead = self.lead.map(|l| format!("{} ", line(l, &[]))).unwrap_or_default();
        let says = match self.phase {
            Phase::Offer => line("pen.check.offer", &[]),
            Phase::Run if no_pen => line("pen.check.nopen", &[]),
            Phase::Run if !self.ever_pen && self.walk.step == 0 && self.lead.is_none() => format!("{} {}", line("pen.check.hello", &[]), line("pen.check.step.hover", &[])),
            Phase::Run if candidate.is_some() => line("pen.check.heard", &[]),
            Phase::Run if same_again => line("pen.check.same", &[]),
            Phase::Run if step_done_now => format!("{} {}", line("pen.check.got", &[]), line("pen.check.ready", &[])),
            Phase::Run if eraser_help => line("pen.check.eraser.hidden", &[]),
            Phase::Run => format!("{lead}{}", line(&format!("pen.check.step.{}", id.id()), &[])),
            Phase::Summary => self.problem.map(|p| line(p, &[])).unwrap_or_else(|| line("pen.check.summary", &[])),
            Phase::Saved => line("pen.check.saved", &[]),
        };
        let mood = match self.phase {
            Phase::Offer => "talk",
            Phase::Run if no_pen => "oops",
            Phase::Run if step_done_now => "cheer",
            Phase::Run => "think",
            Phase::Summary if self.problem.is_some() => "oops",
            Phase::Summary => "cheer",
            Phase::Saved => "cheer",
        };
        let (phase, trail) = (self.phase, self.trail.clone());
        let live = self.live.clone();
        let now = ctx.input(|i| i.time);
        let settings = self.settings.clone();
        // Quill is in the window while he holds the "check" claim and is turned on (`QuillSays surface="check"`).
        let (icons, quill, on) = shell.icons_and_quill(ctx);
        let here = on && {
            stage::want(ctx, "check", "");
            stage::holds(ctx, "check", "")
        };
        let qx = Qx { on, here, q: quill };
        let mut cx = Cx { pal: &pal, look, icons };
        let width = (ctx.content_rect().width() - 48.0).clamp(420.0, MAX_WIDTH);
        // The body scrolls on a short screen; the title and the buttons stay where they are.
        let body_max = (ctx.content_rect().height() - 48.0 - 60.0 - 76.0).max(220.0);
        let walk = self.walk.clone();
        let canvas_note = trail.is_empty();
        ui::window(ctx, &mut cx, "pen-check", width, true, |u, cx| {
            let (pal, look) = (cx.pal.clone(), cx.look);
            let m = look.metrics();
            let inner = width - 32.0;
            // The title, with a line under it like every sheet's.
            egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 12 }).show(u, |u| {
                u.set_width(width - 40.0);
                ui::words(u, "Pen check with Quill", 800, 17.0, pal.text, look, width - 40.0);
            });
            ui::line(u, &pal, width);
            egui::ScrollArea::vertical().max_height(body_max).auto_shrink([false, true]).show(u, |u| {
                egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 14, bottom: 12 }).show(u, |u| {
                    u.set_width(inner);
                    // Quill, with what he says in a bubble beside him.
                    if qx.on {
                        quill::says(u, cx, &qx, inner, &says, &scripts::held_then_idle(mood, 2400.0), 96.0, 400);
                    } else {
                        ui::words(u, &says, 400, m.fs, pal.text, look, inner);
                    }
                    match phase {
                        Phase::Run => {
                            ui::gap(u, 10.0);
                            self.dots(u, &pal, inner);
                            ui::gap(u, 8.0);
                            // The one thing to do now, as big and plain as it can be.
                            egui::Frame::new().fill(pal.panel_2).corner_radius(cr(m.radius)).inner_margin(egui::Margin { left: 16, right: 16, top: 14, bottom: 14 }).show(u, |u| {
                                u.set_width(inner - 32.0);
                                let w = inner - 32.0;
                                ui::words(u, &format!("Step {} of {}", walk.step + 1, STEPS.len()), 700, m.fs_small, pal.muted, look, w);
                                ui::gap(u, 4.0);
                                ui::words(u, id.instruction(), 800, m.fs * 1.55, pal.text, look, w);
                                ui::gap(u, 4.0);
                                ui::words(u, id.hint(), 400, m.fs, pal.muted, look, w);
                                ui::gap(u, 10.0);
                                // What was heard, and what to do about it.
                                if let Some(t) = &candidate {
                                    ui::words(u, &format!("Heard {}. Is that this button?", t.words()), 700, m.fs, pal.text, look, w);
                                    ui::gap(u, 8.0);
                                    u.horizontal(|u| {
                                        u.spacing_mut().item_spacing.x = 8.0;
                                        use_it = ui::btn(u, cx, Id::unique("pen-useit"), "Use it", ui::Kind::Primary, true);
                                        try_again = ui::btn(u, cx, Id::unique("pen-tryagain"), "Try again", ui::Kind::Plain, true);
                                    });
                                } else if same_again {
                                    ui::words(u, "That's the same button as the one before. Press the other one.", 700, m.fs, pal.danger, look, w);
                                } else if step_done_now {
                                    let what = match id {
                                        Step::Barrel1 | Step::Barrel2 => match button_slot(id).and_then(|i| walk.sent.get(i).cloned().flatten()) {
                                            Some(Sent::Other(t)) => format!("Got it: {}. Frameling will treat it as this button. Press Next to carry on.", t.words()),
                                            _ => "Got it: the pen's own button. Press Next to carry on.".to_string(),
                                        },
                                        _ => "Got it! Press Next to carry on.".to_string(),
                                    };
                                    ui::words(u, &what, 700, m.fs, pal.ok, look, w);
                                    if id.is_button() {
                                        ui::gap(u, 8.0);
                                        if ui::btn(u, cx, Id::unique("pen-again"), "That's not it, try again", ui::Kind::Quiet, true) {
                                            try_again = true;
                                        }
                                    }
                                } else if walk.is_skipped(id) {
                                    ui::words(u, "You skipped this one. Press Next to carry on, or do it now and it will tick.", 700, m.fs, pal.muted, look, w);
                                } else if let Some(h) = hint {
                                    ui::words(u, h, 700, m.fs, pal.text, look, w);
                                } else {
                                    ui::words(u, if id.is_button() { "Listening for it..." } else { "Waiting for you..." }, 600, m.fs, pal.faint, look, w);
                                }
                            });
                            ui::gap(u, 12.0);
                            if id.wants_pad() {
                                // The pad: a grey box with a dashed edge for the pen's marks (`.tb-pad`).
                                let (pad, _) = u.allocate_exact_size(vec2(inner, 150.0), Sense::hover());
                                u.painter().rect_filled(pad, cr(m.radius_small), pal.panel_2);
                                let clip = u.painter().with_clip_rect(pad);
                                for (p, pr) in &trail {
                                    if pad.contains(*p) {
                                        clip.circle_filled(*p, 1.0 + 6.0 * pr, pal.accent);
                                    }
                                }
                                let b = pad.shrink(0.5);
                                let outline = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
                                u.painter().extend(egui::Shape::dashed_line(&outline, Stroke::new(1.0, pal.line), 4.0, 3.0));
                                if canvas_note {
                                    u.painter().text(pad.center(), egui::Align2::CENTER_CENTER, "Use your pen here", font(look, 600, m.fs), pal.faint);
                                }
                                ui::gap(u, 12.0);
                            }
                            pen_live::panel(u, &pal, look, inner, &live, now);
                        }
                        Phase::Summary | Phase::Saved => {
                            ui::gap(u, 12.0);
                            let w = inner - 32.0;
                            egui::Frame::new().fill(pal.panel_2).corner_radius(cr(m.radius)).inner_margin(egui::Margin { left: 16, right: 16, top: 14, bottom: 14 }).show(u, |u| {
                                u.set_width(w);
                                ui::words(u, "What your pen does", 800, m.fs * 1.4, pal.text, look, w);
                                ui::gap(u, 4.0);
                                ui::words(u, "Hold a button and press the pen on the page to try it. Change what a button does here, any time, in Preferences, Pen and tablet.", 400, m.fs, pal.muted, look, w);
                                for (i, (title, what)) in [("Button nearest the tip", settings.pen.barrel1), ("The other button", settings.pen.barrel2)].into_iter().enumerate() {
                                    ui::gap(u, 12.0);
                                    ui::line(u, &pal, w);
                                    ui::gap(u, 10.0);
                                    ui::words(u, title, 700, m.fs, pal.text, look, w);
                                    match walk.sent_words(i) {
                                        Some(sent) => {
                                            let how = if matches!(walk.sent.get(i), Some(Some(Sent::Other(_)))) { format!("Your tablet sends it as {sent}. Frameling treats it as this button.") } else { "It comes through as the pen's own button.".to_string() };
                                            ui::words(u, &how, 400, m.fs_small, pal.muted, look, w);
                                            ui::gap(u, 6.0);
                                            ui::words(u, "While you hold it:", 600, m.fs_small, pal.muted, look, w);
                                            ui::gap(u, 4.0);
                                            u.horizontal_wrapped(|u| {
                                                u.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                                for a in BarrelAction::ALL {
                                                    let kind = if a == what { ui::Kind::Primary } else { ui::Kind::Plain };
                                                    if ui::btn(u, cx, Id::unique(("pen-act", i, a.id())), a.label(), kind, true) {
                                                        set_action = Some((i, a));
                                                    }
                                                }
                                            });
                                        }
                                        None => {
                                            let why = if walk.is_skipped(if i == 0 { Step::Barrel1 } else { Step::Barrel2 }) { "Skipped: this pen doesn't have one." } else { "Not checked." };
                                            ui::words(u, why, 400, m.fs_small, pal.muted, look, w);
                                        }
                                    }
                                }
                                if walk.is_done(Step::Eraser) {
                                    ui::gap(u, 12.0);
                                    ui::line(u, &pal, w);
                                    ui::gap(u, 10.0);
                                    ui::words(u, "Eraser end", 700, m.fs, pal.text, look, w);
                                    ui::gap(u, 6.0);
                                    u.horizontal(|u| {
                                        u.spacing_mut().item_spacing.x = 6.0;
                                        for (label, on) in [("Erases", true), ("Does nothing", false)] {
                                            let kind = if settings.pen.eraser_end == on { ui::Kind::Primary } else { ui::Kind::Plain };
                                            if ui::btn(u, cx, Id::unique(("pen-eraser-end", on)), label, kind, true) {
                                                set_eraser_end = Some(on);
                                            }
                                        }
                                    });
                                }
                                if walk.is_done(Step::Keys) {
                                    ui::gap(u, 12.0);
                                    ui::line(u, &pal, w);
                                    ui::gap(u, 10.0);
                                    ui::words(u, "Your tablet's keys and dials", 700, m.fs, pal.text, look, w);
                                    ui::words(u, "Choose what each one does in Preferences, Pen and tablet.", 400, m.fs_small, pal.muted, look, w);
                                }
                            });
                        }
                        Phase::Offer => {}
                    }
                });
            });
            ui::line(u, &pal, width);
            // The buttons, side by side (`.tb-check-buttons`): the next thing to do first, then a way out.
            egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 12, bottom: 14 }).show(u, |u| {
                u.set_width(inner);
                u.horizontal(|u| {
                    u.spacing_mut().item_spacing.x = 8.0;
                    match phase {
                        Phase::Offer => {
                            if ui::btn(u, cx, Id::unique("pen-go"), "Let's go", ui::Kind::Primary, true) {
                                go = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-notnow"), "Not now", ui::Kind::Plain, true) {
                                close = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-never"), "Don't ask again", ui::Kind::Plain, true) {
                                never = true;
                            }
                        }
                        Phase::Run => {
                            if ui::btn(u, cx, Id::unique("pen-back"), "Back", ui::Kind::Plain, walk.step > 0) {
                                back = true;
                            }
                            if !step_done_now && !walk.is_skipped(id) && ui::btn(u, cx, Id::unique("pen-skip"), id.skip_label(), ui::Kind::Plain, true) {
                                skip = true;
                            }
                            if eraser_help && ui::btn(u, cx, Id::unique("pen-no-eraser"), "My pen's eraser end doesn't show up here", ui::Kind::Plain, true) {
                                skip_eraser = true;
                            }
                            let last = walk.step + 1 == STEPS.len();
                            if ui::btn(u, cx, Id::unique("pen-next"), if last { "Finish" } else { "Next" }, if settled { ui::Kind::Primary } else { ui::Kind::Plain }, settled) {
                                next = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-close"), "Stop for now", ui::Kind::Quiet, true) {
                                close = true;
                            }
                        }
                        Phase::Summary => {
                            if ui::btn(u, cx, Id::unique("pen-sum-back"), "Back", ui::Kind::Plain, true) {
                                back = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-finish"), "Finish", ui::Kind::Primary, true) {
                                finish = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-save"), "Save the report", ui::Kind::Plain, true) {
                                save = true;
                            }
                        }
                        Phase::Saved => {
                            if ui::btn(u, cx, Id::unique("pen-done"), "Done", ui::Kind::Primary, true) {
                                close = true;
                            }
                        }
                    }
                });
            });
        });
        if close {
            self.leave(shell);
        }
        if go {
            self.phase = Phase::Run;
            self.step_began = 0.0;
        }
        if never {
            self.memory.declined = true;
            self.memory.save();
            shell.asks.toast(&line("pen.check.never", &[]), ToastOpts::default());
            self.open.set(false);
        }
        if use_it {
            self.walk.use_candidate();
        }
        if try_again {
            self.walk.try_again();
        }
        if next {
            let m = self.walk.next();
            self.moved(m);
        }
        if back {
            if self.phase == Phase::Summary {
                self.phase = Phase::Run;
            } else {
                let m = self.walk.back();
                self.moved(m);
            }
        }
        if skip || skip_eraser {
            let step = self.walk.current();
            if skip_eraser {
                self.reasons.push((step, "no-eraser-end"));
            }
            let m = self.walk.skip();
            self.moved(m);
            self.lead = Some(if skip_eraser { "pen.check.eraser.noted" } else { "pen.check.skipped" });
        }
        if let Some((i, a)) = set_action {
            if i == 0 {
                self.settings.pen.barrel1 = a;
            } else {
                self.settings.pen.barrel2 = a;
            }
            self.touched = true;
            self.changed = Some(self.settings.clone());
        }
        if let Some(on) = set_eraser_end {
            self.settings.pen.eraser_end = on;
            self.touched = true;
            self.changed = Some(self.settings.clone());
        }
        if finish {
            if !self.memory.done {
                self.memory.done = true;
                self.memory.save();
            }
            shell.asks.toast("Your pen is set up. You can change it any time in Preferences, Pen and tablet.", ToastOpts { kind: Some(Kind::Success), ..Default::default() });
            self.open.set(false);
        }
        if save && self.saving.is_none() {
            let now = jiff::Zoned::now();
            let date = format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day());
            let report = self.report(env!("CARGO_PKG_VERSION"), &crate::app::files::saver::iso_now());
            let (tx, rx) = channel();
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let r = match crate::app::files::picker::Picker::new().set_title("Save the pen report").set_file_name(report_file_name(&date)).add_filter("Report", &["json"]).save_file() {
                    Some(p) => std::fs::write(&p, serde_json::to_string_pretty(&report).unwrap_or_default()).map_err(|e| e.to_string()),
                    None => Err(String::new()),
                };
                let _ = tx.send(r);
                wake.request_repaint();
            });
            self.saving = Some(rx);
            self.problem = None;
        }
        // A saved report is the end of the offers (Preferences, Diagnostics still has the check).
        if self.phase == Phase::Saved && !self.memory.done {
            self.memory.done = true;
            self.memory.save();
        }
        // Quill's thanks, once it is saved.
        if self.phase == Phase::Saved && self.was_open {
            shell.asks.toast("The pen report is saved. Thank you!", ToastOpts { kind: Some(Kind::Success), ..Default::default() });
            self.was_open = false;
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pen(touching: bool, pressure: f32) -> RawPen {
        RawPen { pressure, touching, in_range: true, ..RawPen::default() }
    }

    fn feed(s: &mut Stats, list: &[RawPen]) {
        for (i, p) in list.iter().enumerate() {
            s.take(p, i as f64 * 0.01);
        }
    }

    #[test]
    fn hovering_needs_six_readings_in_the_air() {
        let mut s = Stats::default();
        feed(&mut s, &vec![pen(false, 0.0); 5]);
        assert!(!step_done(Step::Hover, &s, None));
        feed(&mut s, &[pen(false, 0.0)]);
        assert!(step_done(Step::Hover, &s, None));
    }

    #[test]
    fn a_press_has_to_go_from_light_to_hard() {
        let mut s = Stats::default();
        feed(&mut s, &(0..8).map(|i| pen(true, 0.1 + 0.1 * i as f32)).collect::<Vec<_>>());
        assert!(step_done(Step::Pressure, &s, None));
        let mut flat = Stats::default();
        feed(&mut flat, &vec![pen(true, 0.5); 20]);
        assert!(!step_done(Step::Pressure, &flat, None));
    }

    #[test]
    fn a_lean_both_ways_and_a_twist_of_a_quarter_turn() {
        let mut s = Stats::default();
        for x in [-20.0f32, -10.0, 10.0, 20.0] {
            let mut p = pen(true, 0.5);
            p.tilt = Some([x, 0.0]);
            s.take(&p, 0.0);
        }
        assert!(step_done(Step::Tilt, &s, None));
        let mut t = Stats::default();
        for w in [0.0f32, 20.0, 40.0, 60.0] {
            let mut p = pen(true, 0.5);
            p.twist = Some(w);
            t.take(&p, 0.0);
        }
        assert!(step_done(Step::Twist, &t, None));
    }

    #[test]
    fn the_second_button_has_to_be_the_other_bit() {
        let mut first = Stats::default();
        let mut p = pen(true, 0.5);
        p.buttons = bits::BARREL1;
        first.take(&p, 0.0);
        assert!(step_done(Step::Barrel1, &first, None));
        // The same button again is not the other one.
        let mut again = Stats::default();
        again.take(&p, 0.0);
        assert!(!step_done(Step::Barrel2, &again, Some(&first)));
        let mut other = Stats::default();
        p.buttons = bits::BARREL2;
        other.take(&p, 0.0);
        assert!(step_done(Step::Barrel2, &other, Some(&first)));
    }

    #[test]
    fn a_scribble_has_to_last_and_gives_its_rate() {
        let mut s = Stats::default();
        for i in 0..60 {
            s.take(&pen(true, 0.5), i as f64 * 0.01);
        }
        assert!(step_done(Step::Scribble, &s, None));
        assert!((rate_of(&s).unwrap() - 60.0 / 0.59).abs() < 1e-6);
        let mut quick = Stats::default();
        for i in 0..40 {
            quick.take(&pen(true, 0.5), i as f64 * 0.001);
        }
        assert!(!step_done(Step::Scribble, &quick, None), "forty readings in under half a second is not a scribble yet");
    }

    #[test]
    fn the_report_names_every_step_and_the_file_has_a_date() {
        let mut c = PenCheck::new();
        c.walk.done.push(Step::Hover);
        c.walk.skipped.push(Step::Pressure);
        c.live.trigger(&Trigger::Key("Ctrl+B".into()));
        let r = c.report("0.1.0", "2026-12-02T00:00:00.000Z");
        assert_eq!(r["keys"]["seen"][0]["key"], "Ctrl+B");
        assert_eq!(r["keys"]["count"], 1);
        let steps = r["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 9);
        assert_eq!((steps[0]["status"].as_str(), steps[1]["status"].as_str(), steps[2]["status"].as_str()), (Some("done"), Some("skipped"), Some("not-reached")));
        assert_eq!(report_file_name("2026-12-02"), "frameling-tablet-report-2026-12-02.json");
    }

    fn open_check() -> PenCheck {
        let mut c = PenCheck::new();
        c.open.set(true);
        c
    }

    #[test]
    fn a_mouse_never_ticks_a_step_off() {
        let mut c = open_check();
        let mouse = RawPen { source: crate::app::pen::sample::Source::Mouse, ..RawPen::default() };
        c.feed(&vec![mouse; 40], 1.0);
        assert!(c.walk.done.is_empty(), "forty mouse moves are not a pen hovering");
        assert_eq!(c.stats[0].other, 40);
        c.feed(&vec![pen(false, 0.0); 6], 2.0);
        assert_eq!(c.walk.done, [Step::Hover]);
    }

    #[test]
    fn keys_dials_and_tablet_buttons_tick_the_last_step_and_are_listed() {
        let mut c = open_check();
        c.walk.step = STEPS.len() - 1;
        c.note_triggers(&[Trigger::Key("Enter".into())]);
        assert!(c.walk.done.is_empty(), "a key that moves round the window is not an express key");
        c.note_triggers(&[Trigger::Pad(2), Trigger::Key("Ctrl+Shift+B".into())]);
        assert_eq!(c.walk.done, [Step::Keys]);
        assert_eq!(c.live.keys.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["Enter", "Tablet button 2", "Ctrl+Shift+B"]);
        // Closed, it listens to nothing.
        let mut closed = PenCheck::new();
        closed.note_triggers(&[Trigger::Pad(1)]);
        assert!(closed.live.keys.is_empty());
    }

    #[test]
    fn a_pen_makes_quill_offer_the_check_once_and_a_mouse_does_not() {
        let mut c = PenCheck::new();
        let mouse = RawPen { source: crate::app::pen::sample::Source::Mouse, ..RawPen::default() };
        c.feed(&[mouse], 1.0);
        assert_eq!(c.offer_due, None, "a mouse is not a pen");
        c.feed(&[pen(false, 0.0)], 2.0);
        assert_eq!(c.offer_due, Some(2.0 + OFFER_DELAY));
        c.offer_if_due(2.5, false);
        assert!(!c.is_open(), "not yet: he waits a moment");
        c.offer_if_due(3.0, false);
        assert!(c.is_open() && c.offer_now);
        // Once this run, however it ends.
        c.open.set(false);
        c.feed(&[pen(false, 0.0)], 9.0);
        assert_eq!(c.offer_due, None);
    }

    #[test]
    fn the_offer_waits_for_a_stroke_to_end_and_for_other_windows_to_close() {
        let mut c = PenCheck::new();
        c.feed(&[pen(true, 0.5)], 1.0);
        c.offer_if_due(2.0, false);
        assert!(!c.is_open(), "never in the middle of a line");
        assert_eq!(c.offer_due, None, "the next pen reading asks again");
        c.feed(&[pen(false, 0.0)], 3.0);
        c.offer_if_due(4.0, true);
        assert!(!c.is_open(), "something else is open");
        c.feed(&[pen(false, 0.0)], 5.0);
        c.offer_if_due(6.0, false);
        assert!(c.is_open());
    }

    #[test]
    fn saying_no_or_finishing_ends_the_offers() {
        for memory in [Memory { done: true, declined: false }, Memory { done: false, declined: true }] {
            let mut c = PenCheck::new();
            c.memory = memory;
            c.feed(&[pen(false, 0.0)], 1.0);
            assert_eq!(c.offer_due, None);
        }
    }

    #[test]
    fn a_skip_with_a_reason_is_in_the_report() {
        let mut c = PenCheck::new();
        c.walk.skipped.push(Step::Eraser);
        c.reasons.push((Step::Eraser, "no-eraser-end"));
        let r = c.report("0.1.0", "2026-12-03T00:00:00.000Z");
        let eraser = r["steps"].as_array().unwrap().iter().find(|s| s["id"] == "eraser").unwrap();
        assert_eq!((eraser["status"].as_str(), eraser["reason"].as_str()), (Some("skipped"), Some("no-eraser-end")));
        assert!(r["steps"][0]["reason"].is_null());
    }

    fn at_step(step: Step) -> PenCheck {
        let mut c = open_check();
        c.walk.step = STEPS.iter().position(|s| *s == step).unwrap();
        c
    }

    fn key_press(key: egui::Key, m: Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: m }
    }

    #[test]
    fn a_step_waits_for_next_even_when_the_pen_presses_again() {
        let mut c = open_check();
        c.feed(&vec![pen(false, 0.0); 6], 1.0);
        assert_eq!((c.walk.step, c.walk.done.len()), (0, 1), "done, and waiting for Next");
        // A fresh press of the tip is not "Next": nothing moves under the hand, and nothing is skipped.
        c.feed(&[pen(false, 0.0), pen(true, 0.2), pen(true, 0.9)], 1.1);
        assert_eq!(c.walk.step, 0);
        assert!(c.walk.can_next());
        assert_eq!(c.walk.next(), Moved::On);
        assert_eq!(c.walk.current(), Step::Pressure);
    }

    #[test]
    fn the_button_steps_take_the_pens_own_button_and_ask_about_a_key() {
        let mut c = at_step(Step::Barrel1);
        let mut p = pen(false, 0.0);
        p.buttons = bits::BARREL1;
        c.feed(&[pen(false, 0.0), p], 1.0);
        assert!(c.walk.is_done(Step::Barrel1), "the pen's own button is taken as it is");
        c.walk.next();
        // The second button comes as a key: it is asked about, and not ticked until the person says so.
        c.note_triggers(&[Trigger::Key("Ctrl+Alt+Z".into())]);
        assert_eq!(c.walk.candidate, Some(Trigger::Key("Ctrl+Alt+Z".into())));
        assert!(!c.walk.is_done(Step::Barrel2));
        assert!(c.walk.use_candidate());
        c.walk.next();
        c.finish_walk();
        let s = c.changed.clone().expect("the settings go out");
        assert_eq!((s.learned.button1.as_deref(), s.learned.button2.as_deref()), (None, Some("key:Ctrl+Alt+Z")));
    }

    #[test]
    fn a_button_held_down_is_one_press_not_many() {
        let mut c = at_step(Step::Barrel2);
        c.walk.sent[0] = Some(Sent::Pen(bits::BARREL1));
        let mut held = pen(false, 0.0);
        held.buttons = bits::BARREL1;
        // The first button held through several readings is the first button, not the second.
        c.feed(&[held, held, held], 1.0);
        assert!(!c.walk.is_done(Step::Barrel2) && c.walk.same_again);
        let mut other = pen(false, 0.0);
        other.buttons = bits::BARREL2;
        c.feed(&[pen(false, 0.0), other], 2.0);
        assert!(c.walk.is_done(Step::Barrel2) && !c.walk.same_again);
    }

    #[test]
    fn a_key_with_its_modifiers_is_heard_as_the_combination_and_taken_out_of_the_frame() {
        let mut c = at_step(Step::Barrel1);
        let mut ev = vec![egui::Event::ModifiersChanged(Modifiers::CTRL), key_press(egui::Key::Z, Modifiers::CTRL)];
        c.note_events(&mut ev, &[], 1.0);
        assert_eq!(c.walk.candidate, Some(Trigger::Key("Ctrl+Z".into())));
        assert!(!ev.iter().any(|e| matches!(e, egui::Event::Key { .. })), "a key can't press one of the window's own buttons while it is listened to");
        c.note_events(&mut Vec::new(), &[], 2.0);
        assert_eq!(c.walk.candidate, Some(Trigger::Key("Ctrl+Z".into())), "Ctrl on its own does not replace it");
    }

    #[test]
    fn a_modifier_pressed_on_its_own_is_heard_once_it_settles() {
        let mut c = at_step(Step::Barrel1);
        let alt = Modifiers { alt: true, ..Default::default() };
        c.note_events(&mut vec![egui::Event::ModifiersChanged(alt)], &[], 1.0);
        assert!(c.walk.candidate.is_none(), "it might be the start of Alt+something");
        c.note_events(&mut Vec::new(), &[], 1.1);
        assert!(c.walk.candidate.is_none());
        c.note_events(&mut Vec::new(), &[], 1.3);
        assert_eq!(c.walk.candidate, Some(Trigger::Key("Alt".into())));
        // Ctrl and Alt together make one chord.
        let mut c = at_step(Step::Barrel1);
        let both = Modifiers { alt: true, ctrl: true, command: true, ..Default::default() };
        c.note_events(&mut vec![egui::Event::ModifiersChanged(Modifiers::CTRL)], &[], 1.0);
        c.note_events(&mut vec![egui::Event::ModifiersChanged(both)], &[], 1.1);
        c.note_events(&mut Vec::new(), &[], 1.4);
        assert_eq!(c.walk.candidate, Some(Trigger::Key("Ctrl+Alt".into())));
    }

    #[test]
    fn a_modifier_on_its_own_is_not_an_express_key() {
        let mut c = at_step(Step::Keys);
        let alt = Modifiers { alt: true, ..Default::default() };
        c.note_events(&mut vec![egui::Event::ModifiersChanged(alt)], &[], 1.0);
        c.note_events(&mut Vec::new(), &[], 2.0);
        assert!(c.walk.done.is_empty());
    }

    #[test]
    fn a_step_hears_what_was_wrong_in_plain_words() {
        let mut s = Stats::default();
        for _ in 0..3 {
            s.take(&pen(true, 0.5), 0.0);
        }
        assert!(wrong_hint(Step::Hover, &s).is_some(), "the tip touching is not a hover");
        let mut air = Stats::default();
        for _ in 0..40 {
            air.take(&pen(false, 0.0), 0.0);
        }
        assert!(wrong_hint(Step::Pressure, &air).is_some(), "hovering is not pressing");
        assert!(wrong_hint(Step::Hover, &air).is_none());
        assert!(wrong_hint(Step::Barrel1, &air).is_none());
    }

    #[test]
    fn the_summary_lets_a_button_be_changed_and_keeps_what_was_learned() {
        let mut c = at_step(Step::Keys);
        c.walk.sent[1] = Some(Sent::Other(Trigger::Mouse(crate::app::tablet::trigger::MouseKey::Right)));
        c.walk.finish_step(Step::Barrel2);
        c.walk.finish_step(Step::Keys);
        assert_eq!(c.walk.next(), Moved::Finished);
        c.finish_walk();
        assert_eq!(c.phase, Phase::Summary);
        assert_eq!(c.changed.as_ref().unwrap().learned.button2.as_deref(), Some("mouse:right"));
        // The app's own copy of the settings is not read over what the check has set.
        let mut theirs = PenSettings::default();
        theirs.pen.barrel2 = BarrelAction::Eraser;
        c.sync_settings(&theirs);
        assert_eq!(c.settings.learned.button2.as_deref(), Some("mouse:right"));
    }
}
