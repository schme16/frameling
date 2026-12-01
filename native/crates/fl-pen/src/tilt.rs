//! Pen tilt and barrel rotation, from what the system reports. Pure maths. From `src/tablet/tilt.ts`.

use std::f64::consts::PI;

const RAD: f64 = PI / 180.0;

fn tan_of(deg: f64) -> f64 {
    libm::tan(deg.clamp(-89.9, 89.9) * RAD)
}

/// The angle between the pen and the tablet, in radians: PI/2 when it stands upright, 0 when it lies flat.
pub fn altitude_of(tilt_x: f64, tilt_y: f64) -> f64 {
    if tilt_x == 0.0 && tilt_y == 0.0 {
        return PI / 2.0;
    }
    libm::atan(1.0 / crate::hypot(tan_of(tilt_x), tan_of(tilt_y)))
}

/// The direction the pen leans towards, in radians: 0 points right, PI/2 points down the screen.
pub fn azimuth_of(tilt_x: f64, tilt_y: f64) -> f64 {
    if tilt_x == 0.0 && tilt_y == 0.0 {
        return 0.0;
    }
    libm::atan2(tan_of(tilt_y), tan_of(tilt_x))
}

/// How far the pen leans: 0 standing upright, 1 lying flat.
pub fn lean_of(tilt_x: f64, tilt_y: f64) -> f64 {
    (1.0 - altitude_of(tilt_x, tilt_y) / (PI / 2.0)).clamp(0.0, 1.0)
}
