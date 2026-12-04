//! From a pointer sample to what a tool is told: pressure through the pen's curve, tilt and twist. Pure. From `src/tablet/input.ts`.

use crate::buttons::PointerType;
use crate::curve::map_pressure;
use crate::settings::PenDevice;

/// What a press that says 0 counts as: the lightest touch, since a tip goes down the moment it first feels anything.
pub const TOUCH_DOWN_PRESSURE: f64 = 0.02;

/// A pointer sample as the browser describes it (the native listeners fill the same fields: see `app/pen/convert.rs`).
#[derive(Clone, Copy, Debug)]
pub struct PointerLike {
    /// True for the press itself (`pointerdown`).
    pub is_down: bool,
    pub pointer_type: PointerType,
    pub pressure: f64,
    pub buttons: u32,
    /// Degrees from upright, left to right and top to bottom (-90 to 90).
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    /// Degrees about the barrel (0 to 359).
    pub twist: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenFields {
    pub pressure: f64,
    pub has_pressure: bool,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    pub twist: Option<f64>,
}

/// The pen-related fields of a pointer sample. A mouse, or a finger, has no pressure and reports a steady 0.5.
pub fn pen_fields(e: &PointerLike, pen: &PenDevice) -> PenFields {
    if e.pointer_type != PointerType::Pen {
        return PenFields { pressure: 0.5, has_pressure: false, tilt_x: None, tilt_y: None, twist: None };
    }
    let mut raw = e.pressure;
    // Under X11 the press itself carries no pressure, so it says 0 and the real reading comes a few ms later (seen on a Huion
    // Kamvas 13 Gen 3: 0, then 0.04). That press is the lightest touch. A pen still saying 0 after that has no pressure at all,
    // so it counts as a medium touch.
    if raw == 0.0 && e.buttons != 0 {
        raw = if e.is_down { TOUCH_DOWN_PRESSURE } else { 0.5 };
    }
    let mut out = PenFields { pressure: map_pressure(raw, &pen.shape()), has_pressure: true, tilt_x: None, tilt_y: None, twist: None };
    if let (Some(x), Some(y)) = (e.tilt_x, e.tilt_y) {
        out.tilt_x = Some(x);
        out.tilt_y = Some(y);
    }
    out.twist = e.twist;
    out
}
