//! What the pen and hand are doing at a pointer event, in the form the brush dynamics take (`src/dab/sense.ts`).

use crate::dynamics::{Sense, speed_value};
use fl_pen::tilt::lean_of;

/// How fast the hand is moving, smoothed over the last few moves so one jumpy event does not whip the brush about.
#[derive(Clone, Debug, Default)]
pub struct SpeedMeter {
    x: f64,
    y: f64,
    t: f64,
    started: bool,
    v: f64,
}

impl SpeedMeter {
    pub fn new() -> SpeedMeter {
        SpeedMeter::default()
    }

    /// The speed after this point, 0 (still) to 1 (flying). The first point of a stroke is 0.
    pub fn push(&mut self, x: f64, y: f64, t: f64) -> f64 {
        if self.started {
            let dt = t - self.t;
            // Events in the same millisecond tell nothing new about speed.
            if dt > 0.0 {
                self.v += (crate::hypot(x - self.x, y - self.y) / dt - self.v) * 0.35;
            } else {
                return speed_value(self.v);
            }
        }
        self.started = true;
        self.x = x;
        self.y = y;
        self.t = t;
        speed_value(self.v)
    }
}

/// The pen fields of a pointer event the brush reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct PenFields {
    pub has_pressure: bool,
    pub pressure: f64,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    pub twist: Option<f64>,
}

/// The sense for one event: pressure, tilt and twist only when the device really gives them, plus the speed worked out so far.
pub fn sense_of(e: &PenFields, speed: f64) -> Sense {
    let mut s = Sense { speed: Some(speed), ..Sense::default() };
    if e.has_pressure {
        s.pressure = Some(e.pressure);
    }
    if let (Some(x), Some(y)) = (e.tilt_x, e.tilt_y) {
        s.tilt = Some(lean_of(x, y));
    }
    if let Some(t) = e.twist {
        s.twist = Some(t);
    }
    s
}
