//! A shaky hand, as pure maths. The pen's position is nudged sideways by a slow tremor that depends on how far the pen has
//! travelled, not on time or on how many samples came in. So a fast stroke and a slow one tremble the same way along their
//! length, and a pen held still does not twitch. From `src/penmods/wobble.ts`.

use crate::hypot;

/// Screen pixels over which the tremor fades in at the start of a stroke.
pub const RAMP: f64 = 14.0;
/// How far (screen pixels) the strongest tremor pulls the line off.
pub const MAX_PULL: f64 = 7.0;
/// The two tremor periods, in screen pixels of travel. One slow, one quick, so it never looks like a regular zigzag.
const PERIODS: [f64; 2] = [64.0, 23.0];

#[derive(Clone, Debug)]
pub struct Wobble {
    amount: f64,
    zoom: f64,
    phases: [f64; 4],
    travelled: f64,
    last: Option<(f64, f64)>,
}

impl Wobble {
    /// `amount` is 0 to 1. `zoom` is screen pixels per document pixel. `phases` are four numbers in 0 to 1 that decide where in
    /// the tremor this stroke starts (random per stroke).
    pub fn new(amount: f64, zoom: f64, phases: [f64; 4]) -> Wobble {
        Wobble { amount, zoom, phases, travelled: 0.0, last: None }
    }

    /// The pen's place with the tremor added, for the next sample of the stroke.
    pub fn push(&mut self, x: f64, y: f64) -> (f64, f64) {
        if let Some((lx, ly)) = self.last {
            self.travelled += hypot(x - lx, y - ly);
        }
        self.last = Some((x, y));
        self.at(x, y)
    }

    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let z = self.zoom.max(1e-6);
        let s = self.travelled * z;
        let ease = 1f64.min(s / RAMP);
        let pull = (1f64.min(0f64.max(self.amount)) * MAX_PULL * ease) / z;
        let tau = std::f64::consts::PI * 2.0;
        let wave = |k: usize| {
            let a = libm::sin(((s / PERIODS[0]) + self.phases[k]) * tau) * 0.65;
            let b = libm::sin(((s / PERIODS[1]) + self.phases[(k + 1) % 4]) * tau) * 0.35;
            a + b
        };
        // x and y use different mixes of the two periods, so the pull goes in every direction, not just one.
        (x + pull * wave(0), y + pull * wave(2))
    }
}

/// Four phases for a new stroke, from any source of numbers in 0 to 1.
pub fn phases_from(mut rng: impl FnMut() -> f64) -> [f64; 4] {
    [rng(), rng(), rng(), rng()]
}
