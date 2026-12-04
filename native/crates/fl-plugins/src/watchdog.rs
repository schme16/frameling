//! Keeps an eye on one running plugin: a heartbeat to notice code stuck in a loop, and a look at how much memory it holds (`src/plugins/watchdog.ts`).
//! It is a safety net for careless plugins, not a security boundary. The clock is passed in, so the rules can be tested without waiting.

/// Limits, in one place so tests can shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How often the host asks "still there?".
    pub ping_every_ms: f64,
    /// A ping unanswered for this long means the plugin is stuck. Each progress report (`frameling.progress`) starts the count again.
    pub stuck_ms: f64,
    /// A script from the Scripts panel is stopped after this long without an answer, running or not.
    pub script_stuck_ms: f64,
    /// The same, while a command or an export is running (they may legitimately think for a while).
    pub busy_stuck_ms: f64,
    /// How often memory is looked at.
    pub memory_every_ms: f64,
    /// A plugin may hold this much before it is turned off.
    pub memory_cap_bytes: u64,
}

pub const WATCHDOG: Limits = Limits { ping_every_ms: 1000.0, stuck_ms: 10_000.0, script_stuck_ms: 5000.0, busy_stuck_ms: 60_000.0, memory_every_ms: 4000.0, memory_cap_bytes: 1024 * 1024 * 1024 };

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trip {
    Stuck { seconds: f64 },
    Memory { bytes: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Send this ping.
    Ping(u64),
    /// Something is wrong; the watchdog is finished.
    Trip(Trip),
}

/// What the watchdog needs to know on each look.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// A long, honest job is running (the stuck limit is longer then).
    pub busy: bool,
    /// A limit of its own, in milliseconds, instead of the usual ones (a script's).
    pub limit: Option<f64>,
    /// The plugin's memory in bytes, or None where it can't be seen (then there is no cap).
    pub memory: Option<u64>,
}

#[derive(Debug)]
pub struct Watchdog {
    pub limits: Limits,
    n: u64,
    out: Option<(u64, f64, f64)>,
    last_tick: f64,
    last_memory: f64,
    done: bool,
    started: bool,
}

impl Watchdog {
    pub fn new(limits: Limits) -> Watchdog {
        Watchdog { limits, n: 0, out: None, last_tick: 0.0, last_memory: 0.0, done: false, started: false }
    }

    pub fn start(&mut self, now: f64) {
        if self.started || self.done {
            return;
        }
        self.started = true;
        self.last_tick = now;
        self.last_memory = now;
    }

    /// How often to look.
    pub fn every(&self) -> f64 {
        self.limits.ping_every_ms
    }

    /// The plugin reported honest progress: the silence it is allowed starts again from now.
    pub fn progress(&mut self, now: f64) {
        if let Some(o) = &mut self.out {
            o.1 = now;
        }
    }

    /// The plugin answered ping `n`. Gives how long it took, when that is the one asked.
    pub fn pong(&mut self, n: u64, now: f64) -> Option<f64> {
        match self.out {
            Some((m, _, sent)) if m == n => {
                self.out = None;
                Some((now - sent).max(0.0))
            }
            _ => None,
        }
    }

    pub fn stop(&mut self) {
        self.done = true;
    }

    pub fn finished(&self) -> bool {
        self.done
    }

    /// One look. Returns what to do.
    pub fn tick(&mut self, now: f64, look: Look) -> Vec<Act> {
        let mut acts = Vec::new();
        if self.done || !self.started {
            return acts;
        }
        // A tick that came very late means the computer was asleep (or the window frozen), not that the plugin is stuck.
        let gap = now - self.last_tick;
        self.last_tick = now;
        if gap > self.limits.ping_every_ms * 5.0 {
            self.out = None;
            self.last_memory = now;
        }
        if let Some((_, at, _)) = self.out {
            let limit = look.limit.unwrap_or(if look.busy { self.limits.busy_stuck_ms } else { self.limits.stuck_ms });
            if now - at >= limit {
                self.done = true;
                acts.push(Act::Trip(Trip::Stuck { seconds: ((now - at) / 1000.0).round() }));
                return acts;
            }
        } else {
            self.n += 1;
            self.out = Some((self.n, now, now));
            acts.push(Act::Ping(self.n));
        }
        if let Some(bytes) = look.memory {
            if now - self.last_memory >= self.limits.memory_every_ms {
                self.last_memory = now;
                if bytes > self.limits.memory_cap_bytes {
                    self.done = true;
                    acts.push(Act::Trip(Trip::Memory { bytes }));
                }
            }
        }
        acts
    }
}

/// The plain sentence for the toast.
pub fn trip_message(name: &str, t: Trip) -> String {
    match t {
        Trip::Memory { bytes } => {
            let gb = bytes as f64 / (1u64 << 30) as f64;
            let size = if gb >= 1.0 { format!("{} GB", crate::js::num_string((gb * 10.0).round() / 10.0)) } else { format!("{} MB", (bytes as f64 / (1u64 << 20) as f64).round()) };
            format!("\"{name}\" was using a lot of memory (about {size}), so Frameling turned it off.")
        }
        Trip::Stuck { .. } => format!("\"{name}\" stopped responding, so Frameling turned it off."),
    }
}
