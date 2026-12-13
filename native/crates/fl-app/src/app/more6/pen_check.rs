//! Check my pen with Quill (`src/tablet/check/`): a window that asks for one thing at a time (hover, press, lean, twist, flip, the buttons, a
//! fast scribble), ticks each off as it sees it, then saves a small report file for whoever is fixing pen support. The decisions about
//! when a step is done are plain functions of what the pen said during it (`step_done`), the same as today's; the window only feeds them.
//! The express keys step waits for the keys to be read (the pen path reads the barrel buttons only).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};

use egui::{pos2, vec2, Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke};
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

    pub fn label(self) -> &'static str {
        match self {
            Step::Hover => "Hover",
            Step::Pressure => "Press",
            Step::Tilt => "Lean",
            Step::Twist => "Twist",
            Step::Eraser => "Eraser end",
            Step::Barrel1 => "Button nearest the tip",
            Step::Barrel2 => "Other button",
            Step::Scribble => "Fast scribble",
            Step::Keys => "Express keys and ring",
        }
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
    Save,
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
    step: usize,
    stats: Vec<Stats>,
    done: Vec<Step>,
    skipped: Vec<Step>,
    trail: Vec<(egui::Pos2, f32)>,
    clock: f64,
    saving: Option<Receiver<Result<(), String>>>,
    problem: Option<&'static str>,
    ever_pen: bool,
    /// The live readout: the pen as it is now, the buttons, the keys and dials.
    live: Live,
    /// When the step in hand began, on the window's clock, for the "I can't hear a pen" hint.
    step_began: f64,
    /// The pen's tip was down at the last reading, to see a fresh press.
    tip_down: bool,
}

/// Set by Preferences > Diagnostics (and any other button) to open the check; the window picks it up on its next frame.
pub static CHECK_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl PenCheck {
    pub fn new() -> PenCheck {
        PenCheck { open: Rc::default(), memory: Memory::default(), offered: false, offer_due: None, tip_now: false, offer_now: false, eraser_help: false, lead: None, reasons: vec![], was_open: false, phase: Phase::Run, step: 0, stats: vec![Stats::default(); STEPS.len()], done: vec![], skipped: vec![], trail: vec![], clock: 0.0, saving: None, problem: None, ever_pen: false, live: Live::default(), step_began: 0.0, tip_down: false }
    }

    /// For pictures (`--show pencheck:offer` or `pencheck:eraser`): the window on Quill's offer, or on the eraser step after it has gone quiet.
    pub fn show_named(&mut self, name: &str) {
        self.offered = true;
        self.open.set(true);
        self.was_open = false;
        match name {
            "eraser" => {
                self.reset();
                let at = STEPS.iter().position(|s| *s == Step::Eraser).unwrap_or(0);
                for s in &STEPS[..at] {
                    self.done.push(*s);
                }
                self.step = at;
                self.ever_pen = true;
                self.eraser_help = true;
                self.stats[at].pen = 8;
            }
            _ => self.offer_now = true,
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

    fn reset(&mut self) {
        let phase = if std::mem::take(&mut self.offer_now) { Phase::Offer } else { Phase::Run };
        *self = PenCheck { open: self.open.clone(), memory: self.memory, offered: self.offered, phase, was_open: true, ..PenCheck::new() };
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
            if self.phase != Phase::Run {
                break;
            }
            if s.in_range && s.source.is_pen() {
                self.ever_pen = true;
                // A step that is done waits for Next, but a fresh press of the pen means you have moved on: the next step starts and this
                // press counts for it (never mid-stroke, so nothing moves under your hand).
                let down = s.touching && !self.tip_down;
                self.tip_down = s.touching;
                if down && self.done.contains(&STEPS[self.step]) {
                    self.advance();
                    if self.phase != Phase::Run {
                        break;
                    }
                }
            } else if !s.in_range {
                self.tip_down = false;
            }
            self.stats[self.step].take(s, if s.t != 0.0 { s.t } else { s.arrived });
            if let (Some(p), true) = (s.pos, s.touching) {
                self.trail.push((pos2(p[0], p[1]), s.pressure));
                if self.trail.len() > 4000 {
                    self.trail.drain(..1000);
                }
            }
        }
        let id = STEPS[self.step];
        let before = if id == Step::Barrel2 { self.stats.get(self.step - 1).cloned() } else { None };
        if step_done(id, &self.stats[self.step], before.as_ref()) && !self.done.contains(&id) {
            self.done.push(id);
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

    fn advance(&mut self) {
        self.eraser_help = false;
        self.lead = None;
        self.step_began = 0.0;
        if self.step + 1 >= STEPS.len() {
            self.phase = Phase::Save;
        } else {
            self.step += 1;
            self.trail.clear();
        }
    }

    /// The window is put away. Left half way it says it will ask again next time (not after the offer, or once the report is saved).
    fn leave(&mut self, shell: &mut Shell) {
        if !matches!(self.phase, Phase::Offer | Phase::Saved) {
            shell.asks.toast(&line("pen.check.later", &[]), ToastOpts::default());
        }
        self.open.set(false);
    }

    /// Whether the check is on screen (the window then takes the tablet's keys and dials for itself, and the shortcuts keep still).
    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// The keys, dial turns, mouse buttons and tablet buttons that arrived this frame (`pad` are the tablet's own buttons). Every one is
    /// listed; the ones that count for the express keys step are counted in it.
    pub fn note_events(&mut self, events: &[egui::Event], pad: &[u8]) {
        if !self.open.get() {
            return;
        }
        let mut got = pen_live::pressed_in(events);
        got.extend(pad.iter().map(|n| Trigger::Pad(*n)));
        self.note_triggers(&got);
    }

    /// Keys, dials and tablet buttons already read as triggers (the scripted hand for pictures gives them this way).
    pub fn note_triggers(&mut self, got: &[Trigger]) {
        if !self.open.get() {
            return;
        }
        for t in got {
            self.live.trigger(t);
            if self.phase == Phase::Run && pen_live::counts_for_keys(t) {
                self.stats[self.step].keys += 1;
            }
        }
        if self.phase == Phase::Run {
            let id = STEPS[self.step];
            if id == Step::Keys && self.stats[self.step].keys >= 1 && !self.done.contains(&id) {
                self.done.push(id);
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
                let status = if self.done.contains(id) { "done" } else if self.skipped.contains(id) { "skipped" } else { "not-reached" };
                json!({"id": id.id(), "status": status, "reason": self.reasons.iter().find(|r| r.0 == *id).map(|r| r.1), "pen": s.pen, "hover": s.hover, "contact": s.contact, "pressure": {"min": s.pressure.min, "max": s.pressure.max}, "tiltX": {"min": s.tilt_x.min, "max": s.tilt_x.max}, "tiltY": {"min": s.tilt_y.min, "max": s.tilt_y.max}, "twist": {"min": s.twist.min, "max": s.twist.max}, "eraser": s.eraser, "bit2": s.bit2, "bit4": s.bit4, "keys": s.keys, "readingsPerSecond": rate_of(s)})
            })
            .collect();
        let keys: Vec<Value> = self.live.keys.iter().map(|(k, n)| json!({"key": k, "times": n})).collect();
        json!({"app": app, "native": true, "savedAt": now, "steps": steps, "buttonsSeen": self.live.buttons_seen, "keys": {"count": self.live.keys_total, "wheelEvents": self.live.wheels, "seen": keys}})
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
        let (mut skip, mut skip_eraser, mut next, mut close, mut save, mut go, mut never) = (false, false, false, false, false, false, false);
        let id = STEPS[self.step];
        // The eraser end on X11 often comes as a normal pen: after a while with nothing seen, say so kindly and offer to move on.
        if self.phase == Phase::Run && id == Step::Eraser && !self.eraser_help && !self.done.contains(&id) && self.stats[self.step].pen > 0 && self.step_began > 0.0 && self.clock - self.step_began > ERASER_HELP_AFTER && eraser_may_hide() {
            self.eraser_help = true;
        }
        let eraser_help = self.eraser_help && id == Step::Eraser;
        let step_done_now = self.done.contains(&id);
        // Only a mouse or a finger for a while: say so kindly.
        let no_pen = self.phase == Phase::Run && !self.ever_pen && self.stats[self.step].other > 3 && self.clock - self.step_began > 8.0;
        let lead = self.lead.map(|l| format!("{} ", line(l, &[]))).unwrap_or_default();
        let says = match self.phase {
            Phase::Offer => line("pen.check.offer", &[]),
            Phase::Run if no_pen => line("pen.check.nopen", &[]),
            Phase::Run if !self.ever_pen && self.step == 0 && self.lead.is_none() => format!("{} {}", line("pen.check.hello", &[]), line("pen.check.step.hover", &[])),
            Phase::Run if step_done_now => line("pen.check.got", &[]),
            Phase::Run if eraser_help => line("pen.check.eraser.hidden", &[]),
            Phase::Run => format!("{lead}{}", line(&format!("pen.check.step.{}", id.id()), &[])),
            Phase::Save => self.problem.map(|p| line(p, &[])).unwrap_or_else(|| line("pen.check.save", &[])),
            Phase::Saved => line("pen.check.saved", &[]),
        };
        let mood = match self.phase {
            Phase::Offer => "talk",
            Phase::Run if no_pen => "oops",
            Phase::Run if step_done_now => "cheer",
            Phase::Run => "think",
            Phase::Save if self.problem.is_some() => "oops",
            Phase::Save => "cheer",
            Phase::Saved => "cheer",
        };
        let (done, skipped, step, phase, trail) = (self.done.clone(), self.skipped.clone(), self.step, self.phase, self.trail.clone());
        let live = self.live.clone();
        let now = ctx.input(|i| i.time);
        // Quill is in the window while he holds the "check" claim and is turned on (`QuillSays surface="check"`).
        let (icons, quill, on) = shell.icons_and_quill(ctx);
        let here = on && {
            stage::want(ctx, "check", "");
            stage::holds(ctx, "check", "")
        };
        let qx = Qx { on, here, q: quill };
        let mut cx = Cx { pal: &pal, look, icons };
        let width = (ctx.content_rect().width() - 48.0).clamp(420.0, MAX_WIDTH);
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
            egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 14, bottom: 16 }).show(u, |u| {
                u.set_width(inner);
                // Quill, with what he says in a bubble beside him.
                if qx.on {
                    quill::says(u, cx, &qx, inner, &says, &scripts::held_then_idle(mood, 2400.0), 96.0, 400);
                } else {
                    ui::words(u, &says, 400, m.fs, pal.text, look, inner);
                }
                if phase != Phase::Offer {
                    ui::gap(u, 12.0);
                    // The nine steps in a grid, the one in hand as a gold pill, ticked off as they are seen (`.tb-check-steps`).
                    let gap = 12.0;
                    let cols = (((inner + gap) / (170.0 + gap)).floor() as usize).max(1);
                    let cw = (inner - gap * (cols as f32 - 1.0)) / cols as f32;
                    let rows = STEPS.len().div_ceil(cols);
                    let lh = m.fs_small * 1.4 + 6.0;
                    let (area, _) = u.allocate_exact_size(vec2(inner, rows as f32 * lh + 4.0 * (rows as f32 - 1.0)), Sense::hover());
                    for (i, s) in STEPS.iter().enumerate() {
                        let (rw, cl) = (i / cols, i % cols);
                        let r = Rect::from_min_size(area.min + vec2(cl as f32 * (cw + gap), rw as f32 * (lh + 4.0)), vec2(cw, lh));
                        let (status, now) = if done.contains(s) { ("Done", false) } else if skipped.contains(s) { ("Skipped", false) } else if i == step && phase == Phase::Run { ("Now", true) } else { ("", false) };
                        let (ink, bg) = if now { (pal.chosen_fg, Some(pal.chosen_bg)) } else if status == "Done" { (pal.text, None) } else { (pal.muted, None) };
                        if let Some(bg) = bg {
                            u.painter().rect_filled(r, cr(m.radius_small), bg);
                        }
                        let f = font(look, 400, m.fs_small);
                        let g = u.painter().layout_no_wrap(s.label().to_string(), f.clone(), ink);
                        u.painter().galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                        let st = u.painter().layout_no_wrap(status.to_string(), font(look, 600, m.fs_small), ink);
                        u.painter().galley(pos2(r.right() - 8.0 - st.size().x, r.center().y - st.size().y / 2.0), st, Color32::PLACEHOLDER);
                    }
                    ui::gap(u, 12.0);
                    // The pad: a grey box with a dashed edge for the pen's marks (`.tb-pad`).
                    let (pad, _) = u.allocate_exact_size(vec2(inner, 180.0), Sense::hover());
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
                    if trail.is_empty() {
                        u.painter().text(pad.center(), egui::Align2::CENTER_CENTER, "Use your pen here", font(look, 600, m.fs), pal.faint);
                    }
                    ui::gap(u, 12.0);
                    pen_live::panel(u, &pal, look, inner, &live, now);
                    ui::gap(u, 12.0);
                }
                // The buttons, side by side (`.tb-check-buttons`): the next thing to do first, then a way out.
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
                            if step_done_now {
                                if ui::btn(u, cx, Id::unique("pen-next"), "Next", ui::Kind::Primary, true) {
                                    next = true;
                                }
                            } else if ui::btn(u, cx, Id::unique("pen-skip"), "Skip this one", ui::Kind::Plain, true) {
                                skip = true;
                            }
                            if eraser_help && ui::btn(u, cx, Id::unique("pen-no-eraser"), "My pen's eraser end doesn't show up here", ui::Kind::Plain, true) {
                                skip_eraser = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-close"), "Stop for now", ui::Kind::Plain, true) {
                                close = true;
                            }
                        }
                        Phase::Save => {
                            if ui::btn(u, cx, Id::unique("pen-save"), "Save the report", ui::Kind::Primary, true) {
                                save = true;
                            }
                            if ui::btn(u, cx, Id::unique("pen-close2"), "Not yet", ui::Kind::Plain, true) {
                                close = true;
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
        if next {
            self.advance();
        }
        if skip || skip_eraser {
            let step = STEPS[self.step];
            self.skipped.push(step);
            if skip_eraser {
                self.reasons.push((step, "no-eraser-end"));
            }
            self.advance();
            self.lead = Some(if skip_eraser { "pen.check.eraser.noted" } else { "pen.check.skipped" });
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
        c.done.push(Step::Hover);
        c.skipped.push(Step::Pressure);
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
        assert!(c.done.is_empty(), "forty mouse moves are not a pen hovering");
        assert_eq!(c.stats[0].other, 40);
        c.feed(&vec![pen(false, 0.0); 6], 2.0);
        assert_eq!(c.done, [Step::Hover]);
    }

    #[test]
    fn a_fresh_press_moves_on_and_counts_for_the_next_step() {
        let mut c = open_check();
        c.feed(&vec![pen(false, 0.0); 6], 1.0);
        assert_eq!((c.step, c.done.len()), (0, 1), "done, and waiting for Next");
        // Pressing again: the next step begins with this very press.
        c.feed(&[pen(true, 0.2)], 1.1);
        assert_eq!(c.step, 1);
        assert_eq!(c.stats[1].contact, 1);
        // Still pressing is the same stroke: nothing moves under the hand.
        c.feed(&vec![pen(true, 0.9); 10], 1.2);
        assert_eq!(c.step, 1);
    }

    #[test]
    fn keys_dials_and_tablet_buttons_tick_the_last_step_and_are_listed() {
        let mut c = open_check();
        c.step = STEPS.len() - 1;
        c.note_triggers(&[Trigger::Key("Enter".into())]);
        assert!(c.done.is_empty(), "a key that moves round the window is not an express key");
        c.note_triggers(&[Trigger::Pad(2), Trigger::Key("Ctrl+Shift+B".into())]);
        assert_eq!(c.done, [Step::Keys]);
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
        c.skipped.push(Step::Eraser);
        c.reasons.push((Step::Eraser, "no-eraser-end"));
        let r = c.report("0.1.0", "2026-12-03T00:00:00.000Z");
        let eraser = r["steps"].as_array().unwrap().iter().find(|s| s["id"] == "eraser").unwrap();
        assert_eq!((eraser["status"].as_str(), eraser["reason"].as_str()), (Some("skipped"), Some("no-eraser-end")));
        assert!(r["steps"][0]["reason"].is_null());
    }
}
