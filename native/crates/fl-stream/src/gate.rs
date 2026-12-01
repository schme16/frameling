//! THE GATE (`src/audience/gate.ts`). Everything an audience can do to Frameling goes through here, and nowhere else: the master
//! switch, the allowlist, a cooldown for each kind, the global rate limit, the short queue, bulk actions (a vote) that skip the queue,
//! the kill button, and the second switch for anything that reaches the drawing.
//!
//! The gate keeps COUNTS only (how many ran, how many were refused and why). Never who asked. It does not read a payload, and a queued
//! item is shown by its label alone.
//!
//! Where today's gate holds closures, this one asks a `Host` (parse, ready, run, abort), so it holds no app state and a test can play
//! the whole of it with a fake clock. Time comes in as `now` (milliseconds) on every call that needs it.

use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RejectReason {
    Off,
    Unknown,
    Unavailable,
    Invalid,
    Cooldown,
    QueueFull,
}

impl RejectReason {
    pub const ALL: [RejectReason; 6] = [RejectReason::Off, RejectReason::Unknown, RejectReason::Unavailable, RejectReason::Invalid, RejectReason::Cooldown, RejectReason::QueueFull];
    pub fn word(self) -> &'static str {
        match self {
            RejectReason::Off => "off",
            RejectReason::Unknown => "unknown",
            RejectReason::Unavailable => "unavailable",
            RejectReason::Invalid => "invalid",
            RejectReason::Cooldown => "cooldown",
            RejectReason::QueueFull => "queue-full",
        }
    }
    pub fn from_word(w: &str) -> Option<RejectReason> {
        RejectReason::ALL.into_iter().find(|r| r.word() == w)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Ran,
    Queued { position: usize },
    Refused { reason: RejectReason, retry_in_ms: Option<u64>, detail: Option<String> },
}

impl Verdict {
    pub fn ok(&self) -> bool {
        !matches!(self, Verdict::Refused { .. })
    }
}

/// What `parse` hands back to say no AND say why.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub detail: String,
    /// `Invalid` or `Cooldown`.
    pub reason: RejectReason,
    pub retry_in_ms: Option<u64>,
}

/// A short lower-case word, so nothing a viewer wrote can ride along in a detail.
pub fn detail_ok(d: &str) -> bool {
    let b = d.as_bytes();
    !b.is_empty() && b.len() <= 24 && b[0].is_ascii_lowercase() && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// Makes a refusal for `parse` to return: `cooldown_ms` says it is a cooldown, and how long to wait.
pub fn refusal(detail: &str, cooldown_ms: Option<f64>) -> Refusal {
    refusal_with(detail, cooldown_ms.is_some(), cooldown_ms)
}

/// The same, with the reason said outright: a cooldown may not know how long, and a plain refusal never carries a wait.
pub fn refusal_with(detail: &str, cooldown: bool, retry_ms: Option<f64>) -> Refusal {
    let retry = retry_ms.filter(|m| m.is_finite()).map(|m| m.round().max(0.0) as u64);
    Refusal { detail: if detail_ok(detail) { detail.to_string() } else { "refused".to_string() }, reason: if cooldown { RejectReason::Cooldown } else { RejectReason::Invalid }, retry_in_ms: if cooldown { retry } else { None } }
}

pub enum Parsed {
    Payload(Value),
    Refused(Refusal),
    /// A plain null: invalid, with no reason.
    Invalid,
}

/// What `run` did.
pub enum Run {
    Done,
    Failed,
    /// An effect that lasts: it counts as running until `effect_settled`, and kill aborts it.
    Lasting,
}

/// The app's side of the allowlist: what each action does.
pub trait Host {
    /// Checks what came from outside and returns the cleaned payload, or why not. Only called for an action that has a `parse`.
    fn parse(&mut self, id: &str, raw: &Value) -> Parsed;
    /// Whether it would be taken right now, apart from the switches and the pace.
    fn ready(&self, _id: &str) -> bool {
        true
    }
    /// Does the thing. `ctl` names this run for `abort` and `effect_settled`; `can_edit` is true for an action that reaches the drawing.
    fn run(&mut self, id: &str, payload: &Value, ctl: u64, can_edit: bool) -> Run;
    /// Stops a lasting run (kill, the switch off, the dare switched off).
    fn abort(&mut self, _ctl: u64) {}
    /// A door opens or closes.
    fn door(&mut self, _id: &str, _open: bool) {}
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionDef {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub cooldown: Option<f64>,
    pub touches_drawing: bool,
    pub bulk: bool,
    pub has_parse: bool,
}

impl ActionDef {
    pub fn new(id: &str, label: &str, kind: &str) -> ActionDef {
        ActionDef { id: id.into(), label: label.into(), kind: kind.into(), cooldown: None, touches_drawing: false, bulk: false, has_parse: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateLimits {
    pub min_gap_ms: f64,
    pub max_per_minute: f64,
    pub max_queue: usize,
    pub cooldown_scale: f64,
    pub max_wait_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strictness {
    Relaxed,
    Balanced,
    Strict,
}

pub fn strictness_limits(s: Strictness) -> GateLimits {
    match s {
        Strictness::Relaxed => GateLimits { min_gap_ms: 1500.0, max_per_minute: 20.0, max_queue: 20, cooldown_scale: 0.5, max_wait_ms: 60_000.0 },
        Strictness::Balanced => GateLimits { min_gap_ms: 3000.0, max_per_minute: 10.0, max_queue: 10, cooldown_scale: 1.0, max_wait_ms: 45_000.0 },
        Strictness::Strict => GateLimits { min_gap_ms: 6000.0, max_per_minute: 4.0, max_queue: 5, cooldown_scale: 2.0, max_wait_ms: 30_000.0 },
    }
}

/// Reads a strictness by a name that may be anything: unknown names get balanced.
pub fn limits_for(name: Option<&str>) -> GateLimits {
    strictness_limits(match name {
        Some("relaxed") => Strictness::Relaxed,
        Some("strict") => Strictness::Strict,
        _ => Strictness::Balanced,
    })
}

pub const DEFAULT_COOLDOWN_MS: f64 = 10_000.0;
/// The most `bulk` requests taken in any one second.
pub const BULK_PER_SECOND: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub received: u64,
    pub ran: u64,
    pub queued: u64,
    pub rejected: BTreeMap<RejectReason, u64>,
    pub expired: u64,
    pub cleared: u64,
    pub failed: u64,
    pub kills: u64,
    pub by_kind: BTreeMap<String, u64>,
}

impl Counts {
    pub fn new() -> Counts {
        Counts { rejected: RejectReason::ALL.into_iter().map(|r| (r, 0)).collect(), ..Default::default() }
    }
    pub fn turned_away(&self) -> u64 {
        self.rejected.values().sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueuedView {
    pub ticket: u64,
    pub label: String,
    pub kind: String,
    pub at: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionView {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub cooldown: f64,
    pub touches_drawing: bool,
    pub available: bool,
    pub enabled: bool,
    pub takes_details: bool,
    pub bulk: bool,
    pub ready: bool,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub on: bool,
    pub drawing_allowed: bool,
    pub queue: Vec<QueuedView>,
    pub running: usize,
    pub counts: Counts,
    pub limits: GateLimits,
    pub doors: Vec<(String, String)>,
    pub actions: Vec<ActionView>,
}

/// Pure: when may the next action start? `last_run_at` is when the latest one started, `runs` are the start times in the last minute,
/// oldest first. Returns the gate-clock time, which is `now` or earlier when it may go now.
pub fn next_run_at(now: f64, last_run_at: Option<f64>, runs: &[f64], limits: &GateLimits) -> f64 {
    let mut at = last_run_at.map_or(f64::NEG_INFINITY, |l| l + limits.min_gap_ms);
    let cap = limits.max_per_minute.floor().max(1.0) as usize;
    let recent: Vec<f64> = runs.iter().copied().filter(|t| *t > now - 60_000.0).collect();
    if recent.len() >= cap {
        at = at.max(recent[recent.len() - cap] + 60_000.0);
    }
    at
}

/// Pure: is this kind still cooling down? The milliseconds left, or 0.
pub fn cooldown_left(now: f64, last_of_kind: Option<f64>, cooldown_ms: f64) -> f64 {
    match last_of_kind {
        None => 0.0,
        Some(l) => (l + cooldown_ms - now).max(0.0),
    }
}

struct Waiting {
    ticket: u64,
    def_id: String,
    generation: u64,
    payload: Value,
    at: f64,
}

struct Registered {
    def: ActionDef,
    generation: u64,
}

#[derive(Default)]
pub struct Gate {
    actions: Vec<Registered>,
    doors: Vec<(String, String)>,
    last_by_kind: BTreeMap<String, f64>,
    running: HashSet<u64>,
    running_drawing: HashSet<u64>,
    queue: Vec<Waiting>,
    runs: Vec<f64>,
    last_run_at: Option<f64>,
    bulk_times: Vec<f64>,
    on: bool,
    drawing_ok: bool,
    switched_off: HashSet<String>,
    ticket: u64,
    ctl: u64,
    generation: u64,
    counts: Counts,
    limits: Option<GateLimits>,
    /// When the queue next needs a look (what today's gate schedules with `later`).
    scheduled: Option<f64>,
    /// Counts up each time something changed, so a screen knows to look again.
    pub version: u64,
}

impl Gate {
    pub fn new() -> Gate {
        Gate { counts: Counts::new(), limits: Some(strictness_limits(Strictness::Balanced)), ..Default::default() }
    }

    fn changed(&mut self) {
        self.version += 1;
    }

    pub fn limits(&self) -> GateLimits {
        self.limits.unwrap_or_else(|| strictness_limits(Strictness::Balanced))
    }

    /// The limits in force now. A new strictness acts at once.
    pub fn set_limits(&mut self, l: GateLimits) {
        if self.limits != Some(l) {
            self.limits = Some(l);
            self.changed();
        }
    }

    fn find(&self, id: &str) -> Option<&Registered> {
        self.actions.iter().find(|a| a.def.id == id)
    }

    /// Adds one thing the audience may do. Errs with the plain reason when the definition is not allowed.
    pub fn register_action(&mut self, def: ActionDef) -> Result<(), String> {
        let id_ok = {
            let parts: Vec<&str> = def.id.split('.').collect();
            let seg = |p: &str, first: bool| {
                let b = p.as_bytes();
                !b.is_empty() && (if first { b[0].is_ascii_lowercase() } else { b[0].is_ascii_lowercase() || b[0].is_ascii_digit() }) && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
            };
            parts.len() >= 2 && seg(parts[0], true) && parts[1..].iter().all(|p| seg(p, false))
        };
        if !id_ok {
            return Err(format!("Audience action id \"{}\" must be like \"area.name\", in lower case.", def.id));
        }
        let kind_ok = !def.kind.is_empty() && def.kind.as_bytes()[0].is_ascii_lowercase() && def.kind.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
        if !kind_ok {
            return Err(format!("Audience action \"{}\" needs a kind in lower case, like \"quill\" or \"dare\".", def.id));
        }
        if def.label.trim().is_empty() {
            return Err(format!("Audience action \"{}\" needs a label in plain words.", def.id));
        }
        if def.bulk && def.touches_drawing {
            return Err(format!("Audience action \"{}\" is bulk, so it cannot touch the drawing.", def.id));
        }
        if let Some(c) = def.cooldown {
            if !(c.is_finite() && c >= 0.0) {
                return Err(format!("Audience action \"{}\" has a cooldown that is not a number of milliseconds.", def.id));
            }
        }
        if self.find(&def.id).is_some() {
            return Err(format!("Audience action \"{}\" is already registered.", def.id));
        }
        self.generation += 1;
        self.actions.push(Registered { def, generation: self.generation });
        self.changed();
        Ok(())
    }

    /// Takes one thing back off the allowlist, with anything of it still waiting.
    pub fn unregister_action(&mut self, id: &str, now: f64, host: &mut dyn Host) {
        let Some(pos) = self.actions.iter().position(|a| a.def.id == id) else { return };
        let r = self.actions.remove(pos);
        let before = self.queue.len();
        self.queue.retain(|w| !(w.def_id == id && w.generation == r.generation));
        self.counts.cleared += (before - self.queue.len()) as u64;
        let _ = host;
        self.wake(now);
        self.changed();
    }

    /// A way in from outside. The switch opens it and closes it.
    pub fn register_door(&mut self, id: &str, label: &str, host: &mut dyn Host) -> Result<(), String> {
        if id.is_empty() {
            return Err("An audience door needs an id, open and close.".into());
        }
        if self.doors.iter().any(|d| d.0 == id) {
            return Err(format!("Audience door \"{id}\" is already registered."));
        }
        self.doors.push((id.to_string(), label.to_string()));
        if self.on {
            host.door(id, true);
        }
        self.changed();
        Ok(())
    }

    pub fn unregister_door(&mut self, id: &str, host: &mut dyn Host) {
        if let Some(p) = self.doors.iter().position(|d| d.0 == id) {
            host.door(id, false);
            self.doors.remove(p);
            self.changed();
        }
    }

    fn start(&mut self, w: &Waiting, now: f64, paced: bool, host: &mut dyn Host) {
        let def = self.find(&w.def_id).map(|r| r.def.clone());
        let Some(def) = def else { return };
        if paced {
            self.last_run_at = Some(now);
            self.runs.retain(|t| *t > now - 60_000.0);
            self.runs.push(now);
        }
        self.counts.ran += 1;
        *self.counts.by_kind.entry(def.kind.clone()).or_insert(0) += 1;
        self.ctl += 1;
        let ctl = self.ctl;
        let can_edit = def.touches_drawing;
        if def.touches_drawing {
            self.running_drawing.insert(ctl);
        }
        match host.run(&def.id, &w.payload, ctl, can_edit) {
            Run::Lasting => {
                self.running.insert(ctl);
            }
            Run::Done => {
                self.running_drawing.remove(&ctl);
            }
            Run::Failed => {
                self.running_drawing.remove(&ctl);
                self.counts.failed += 1;
            }
        }
    }

    /// A lasting run has finished (or failed).
    pub fn effect_settled(&mut self, ctl: u64, ok: bool) {
        let had = self.running.remove(&ctl);
        self.running_drawing.remove(&ctl);
        if had && !ok {
            self.counts.failed += 1;
        }
        self.changed();
    }

    /// Starts whatever may start now. The frame calls it.
    pub fn pump(&mut self, now: f64, host: &mut dyn Host) {
        if !self.on {
            return;
        }
        let lim = self.limits();
        let mut moved = false;
        let before = self.queue.len();
        self.queue.retain(|w| now - w.at < lim.max_wait_ms);
        if self.queue.len() != before {
            self.counts.expired += (before - self.queue.len()) as u64;
            moved = true;
        }
        while !self.queue.is_empty() && next_run_at(now, self.last_run_at, &self.runs, &lim) <= now {
            let w = self.queue.remove(0);
            moved = true;
            let live = self.find(&w.def_id).filter(|r| r.generation == w.generation).map(|r| (r.def.touches_drawing, r.def.id.clone()));
            let gone = match &live {
                None => true,
                Some((touches, id)) => (*touches && !self.drawing_ok) || self.switched_off.contains(id),
            };
            if gone {
                self.counts.cleared += 1;
                continue;
            }
            self.start(&w, now, true, host);
        }
        self.wake(now);
        if moved {
            self.changed();
        }
    }

    /// Plans when the queue next needs a look: the oldest may go, or may expire.
    fn wake(&mut self, now: f64) {
        self.scheduled = None;
        if !self.on || self.queue.is_empty() {
            return;
        }
        let lim = self.limits();
        let at = next_run_at(now, self.last_run_at, &self.runs, &lim).max(now);
        let expire = self.queue[0].at + lim.max_wait_ms;
        self.scheduled = Some(at.min(expire.max(now)));
    }

    /// When `pump` next wants to be called, or None when nothing waits.
    pub fn wake_at(&self) -> Option<f64> {
        self.scheduled
    }

    /// What a door calls with what it heard. Never panics. `raw` is untrusted and only reaches the action through its `parse`.
    pub fn submit(&mut self, id: &str, raw: &Value, now: f64, host: &mut dyn Host) -> Verdict {
        self.counts.received += 1;
        if !self.on {
            return self.reject(RejectReason::Off, None, None);
        }
        let Some(def) = self.find(id).map(|r| (r.def.clone(), r.generation)) else { return self.reject(RejectReason::Unknown, None, None) };
        let (def, generation) = def;
        if (def.touches_drawing && !self.drawing_ok) || self.switched_off.contains(&def.id) {
            return self.reject(RejectReason::Unavailable, None, None);
        }
        let mut payload = Value::Null;
        if def.has_parse {
            match host.parse(&def.id, raw) {
                Parsed::Invalid => return self.reject(RejectReason::Invalid, None, None),
                Parsed::Refused(r) => return self.reject(r.reason, r.retry_in_ms, Some(r.detail)),
                Parsed::Payload(p) => payload = p,
            }
        }
        if def.bulk {
            self.bulk_times.retain(|t| *t > now - 1000.0);
            if self.bulk_times.len() >= BULK_PER_SECOND {
                let wait = self.bulk_times[0] + 1000.0 - now;
                return self.reject(RejectReason::Cooldown, Some(wait.max(0.0).round() as u64), None);
            }
            self.bulk_times.push(now);
            self.ticket += 1;
            let w = Waiting { ticket: self.ticket, def_id: def.id.clone(), generation, payload, at: now };
            self.start(&w, now, false, host);
            self.changed();
            return Verdict::Ran;
        }
        let lim = self.limits();
        let left = cooldown_left(now, self.last_by_kind.get(&def.kind).copied(), def.cooldown.unwrap_or(DEFAULT_COOLDOWN_MS) * lim.cooldown_scale);
        if left > 0.0 {
            return self.reject(RejectReason::Cooldown, Some(left.round() as u64), None);
        }
        self.ticket += 1;
        let w = Waiting { ticket: self.ticket, def_id: def.id.clone(), generation, payload, at: now };
        // Order is kept: nothing jumps a queue.
        if self.queue.is_empty() && next_run_at(now, self.last_run_at, &self.runs, &lim) <= now {
            self.last_by_kind.insert(def.kind.clone(), now);
            self.start(&w, now, true, host);
            self.changed();
            return Verdict::Ran;
        }
        if self.queue.len() >= lim.max_queue {
            return self.reject(RejectReason::QueueFull, None, None);
        }
        self.last_by_kind.insert(def.kind.clone(), now);
        self.queue.push(w);
        self.counts.queued += 1;
        self.wake(now);
        self.changed();
        Verdict::Queued { position: self.queue.len() }
    }

    fn reject(&mut self, reason: RejectReason, retry_in_ms: Option<u64>, detail: Option<String>) -> Verdict {
        *self.counts.rejected.entry(reason).or_insert(0) += 1;
        self.changed();
        Verdict::Refused { reason, retry_in_ms, detail }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    fn shut_down(&mut self, host: &mut dyn Host) {
        self.on = false;
        self.scheduled = None;
        self.counts.cleared += self.queue.len() as u64;
        self.queue.clear();
        let mut running: Vec<u64> = self.running.iter().copied().collect();
        running.sort_unstable();
        for c in running {
            host.abort(c);
        }
        self.running.clear();
        self.running_drawing.clear();
        for d in self.doors.clone() {
            host.door(&d.0, false);
        }
    }

    /// Switching off is the same as kill, without the count.
    pub fn set_on(&mut self, on: bool, host: &mut dyn Host) {
        if on == self.on {
            return;
        }
        if on {
            self.on = true;
            for d in self.doors.clone() {
                host.door(&d.0, true);
            }
        } else {
            self.shut_down(host);
        }
        self.changed();
    }

    /// Switches one action off or on by hand.
    pub fn set_action_enabled(&mut self, id: &str, enabled: bool, now: f64) {
        if enabled == !self.switched_off.contains(id) {
            return;
        }
        if enabled {
            self.switched_off.remove(id);
        } else {
            self.switched_off.insert(id.to_string());
            let before = self.queue.len();
            self.queue.retain(|w| w.def_id != id);
            self.counts.cleared += (before - self.queue.len()) as u64;
            self.wake(now);
        }
        self.changed();
    }

    pub fn is_action_enabled(&self, id: &str) -> bool {
        !self.switched_off.contains(id)
    }

    /// Allows or forbids actions that reach the drawing. Forbidding drops the waiting ones and stops the running ones.
    pub fn set_drawing_allowed(&mut self, allowed: bool, now: f64, host: &mut dyn Host) {
        if allowed == self.drawing_ok {
            return;
        }
        self.drawing_ok = allowed;
        if !allowed {
            let touches: HashSet<String> = self.actions.iter().filter(|a| a.def.touches_drawing).map(|a| a.def.id.clone()).collect();
            let before = self.queue.len();
            self.queue.retain(|w| !touches.contains(&w.def_id));
            self.counts.cleared += (before - self.queue.len()) as u64;
            let mut ctls: Vec<u64> = self.running_drawing.iter().copied().collect();
            ctls.sort_unstable();
            for c in ctls {
                host.abort(c);
                self.running.remove(&c);
            }
            self.running_drawing.clear();
            self.wake(now);
        }
        self.changed();
    }

    pub fn drawing_allowed(&self) -> bool {
        self.drawing_ok
    }

    /// The big red button.
    pub fn kill(&mut self, host: &mut dyn Host) {
        self.counts.kills += 1;
        self.shut_down(host);
        self.changed();
    }

    /// Empties the queue only. Returns how many were waiting.
    pub fn clear_queue(&mut self, now: f64) -> usize {
        let n = self.queue.len();
        if n == 0 {
            return 0;
        }
        self.counts.cleared += n as u64;
        self.queue.clear();
        self.wake(now);
        self.changed();
        n
    }

    pub fn reset_counts(&mut self) {
        self.counts = Counts::new();
        self.changed();
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn snapshot(&self, host: &dyn Host) -> Snapshot {
        Snapshot {
            on: self.on,
            drawing_allowed: self.drawing_ok,
            queue: self.queue.iter().map(|w| QueuedView { ticket: w.ticket, label: self.find(&w.def_id).map(|r| r.def.label.clone()).unwrap_or_default(), kind: self.find(&w.def_id).map(|r| r.def.kind.clone()).unwrap_or_default(), at: w.at }).collect(),
            running: self.running.len(),
            counts: self.counts.clone(),
            limits: self.limits(),
            doors: self.doors.clone(),
            actions: self
                .actions
                .iter()
                .map(|r| {
                    let a = &r.def;
                    ActionView { id: a.id.clone(), label: a.label.clone(), kind: a.kind.clone(), cooldown: a.cooldown.unwrap_or(DEFAULT_COOLDOWN_MS), touches_drawing: a.touches_drawing, available: (!a.touches_drawing || self.drawing_ok) && !self.switched_off.contains(&a.id), enabled: !self.switched_off.contains(&a.id), takes_details: a.has_parse, bulk: a.bulk, ready: host.ready(&a.id) }
                })
                .collect(),
        }
    }
}
