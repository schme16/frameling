//! Fingers and palms: ignoring them while a pen is near the screen. Pure. From `src/tablet/touch.ts` (the pinch maths is the
//! canvas's own, in `app/canvas/view.rs`).

/// How long after the pen was last seen a touch is still taken for a resting palm, in milliseconds.
pub const PALM_GRACE_MS: f64 = 400.0;
/// A pen that stops reporting without saying it left (some drivers) is taken as gone after this long, in milliseconds.
pub const PEN_RANGE_TIMEOUT_MS: f64 = 10000.0;

/// Tracks whether a pen is near the screen or touching it, so fingers and palms can be ignored meanwhile.
#[derive(Clone, Debug)]
pub struct PenTracker {
    last_seen: f64,
    in_range: bool,
    touching: bool,
}

impl Default for PenTracker {
    fn default() -> PenTracker {
        PenTracker { last_seen: f64::NEG_INFINITY, in_range: false, touching: false }
    }
}

impl PenTracker {
    /// A pen event of any kind (hovering or drawing).
    pub fn seen(&mut self, now: f64) {
        self.last_seen = now;
        self.in_range = true;
    }
    pub fn down(&mut self, now: f64) {
        self.seen(now);
        self.touching = true;
    }
    pub fn up(&mut self, now: f64) {
        self.last_seen = now;
        self.touching = false;
    }
    /// The pen left the screen's range.
    pub fn left(&mut self, now: f64) {
        self.last_seen = now;
        self.in_range = false;
        self.touching = false;
    }
    /// True while the pen is touching, or near the screen, or only just lifted away.
    pub fn active(&self, now: f64) -> bool {
        if self.touching {
            return true;
        }
        if self.in_range && now - self.last_seen < PEN_RANGE_TIMEOUT_MS {
            return true;
        }
        now - self.last_seen < PALM_GRACE_MS
    }
    /// Should a finger on the screen be ignored right now? `palm_rejection` is the Pen and tablet setting.
    pub fn rejects_touch(&self, palm_rejection: bool, now: f64) -> bool {
        palm_rejection && self.active(now)
    }
}
