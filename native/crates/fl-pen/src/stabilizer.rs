//! The stabilizer steadies a shaky hand. Two ways, one amount (0 to 100):
//!  - Pull string ("lazy mouse"): the brush hangs on a rope and trails behind the pointer. The pointer can wander inside the
//!    rope's length without moving the brush at all, so lines come out smooth. A longer rope is a steadier line.
//!  - Average: the brush sits at the average of the last few pointer positions.
//!
//! Pure maths on points; the canvas runs every pointer sample through one while a stroke is drawn. From `src/tablet/stabilizer.ts`.

use crate::hypot;
use crate::js_round;
use crate::settings::StabMode;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
}

/// The longest rope, in screen pixels, at an amount of 100.
pub const MAX_ROPE: f64 = 56.0;
/// The most pointer samples averaged, at an amount of 100.
pub const MAX_WINDOW: f64 = 16.0;
/// Steps the brush takes to catch up with the pointer when the pen lifts.
pub const CATCH_UP_STEPS: usize = 6;

pub fn rope_length(amount: f64, zoom: f64) -> f64 {
    (100f64.min(0f64.max(amount)) / 100.0) * (MAX_ROPE / zoom.max(1e-6))
}

pub fn window_size(amount: f64) -> usize {
    (1.0 + js_round((100f64.min(0f64.max(amount)) / 100.0) * (MAX_WINDOW - 1.0))) as usize
}

#[derive(Clone, Debug)]
pub struct Stabilizer {
    mode: StabMode,
    amount: f64,
    zoom: f64,
    at: Option<Sample>,
    recent: Vec<Sample>,
}

impl Stabilizer {
    pub fn new(mode: StabMode, amount: f64, zoom: f64) -> Stabilizer {
        Stabilizer { mode, amount, zoom, at: None, recent: Vec::new() }
    }

    /// True when this stabilizer would change anything.
    pub fn active(&self) -> bool {
        self.amount > 0.0
    }

    /// The brush where the stroke starts: right at the pointer.
    pub fn start(&mut self, p: Sample) -> Sample {
        self.at = Some(p);
        self.recent = vec![p];
        p
    }

    /// The brush's place for a new pointer sample.
    pub fn push(&mut self, p: Sample) -> Sample {
        let Some(at) = self.at else { return self.start(p) };
        if !self.active() {
            self.at = Some(p);
            return p;
        }
        if self.mode == StabMode::String {
            let len = rope_length(self.amount, self.zoom);
            let d = hypot(p.x - at.x, p.y - at.y);
            let next = if d > len && d > 0.0 {
                let k = (d - len) / d;
                Sample { x: at.x + (p.x - at.x) * k, y: at.y + (p.y - at.y) * k, pressure: p.pressure }
            } else {
                Sample { pressure: p.pressure, ..at }
            };
            self.at = Some(next);
            return next;
        }
        self.recent.push(p);
        let n = window_size(self.amount);
        if self.recent.len() > n {
            let cut = self.recent.len() - n;
            self.recent.drain(..cut);
        }
        let (mut x, mut y) = (0.0, 0.0);
        for r in &self.recent {
            x += r.x;
            y += r.y;
        }
        let len = self.recent.len() as f64;
        let next = Sample { x: x / len, y: y / len, pressure: p.pressure };
        self.at = Some(next);
        next
    }

    /// The last steps of a stroke: the brush walks the rest of the way to where the pen lifted, so the line ends there.
    pub fn finish(&mut self, p: Sample) -> Vec<Sample> {
        let from = self.at.unwrap_or(p);
        let steps = if self.active() { CATCH_UP_STEPS } else { 1 };
        let out = (1..=steps)
            .map(|i| {
                let t = i as f64 / steps as f64;
                Sample { x: from.x + (p.x - from.x) * t, y: from.y + (p.y - from.y) * t, pressure: p.pressure }
            })
            .collect();
        self.at = Some(p);
        out
    }

    /// Where the brush is now (for drawing the string).
    pub fn position(&self) -> Option<Sample> {
        self.at
    }
}
