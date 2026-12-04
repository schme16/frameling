//! What a pen's pressure and tilt do to a mark, per tool, as the person chose in Pen and tablet and in the tool's options. Every
//! drawing tool asks here, so they all agree. From `src/tablet/dynamics.ts`.

use crate::clamp01;
use crate::settings::ToolPen;
use crate::tilt::lean_of;

/// The smallest a mark gets at the lightest touch, as a share of its set size.
pub const LIGHTEST_SIZE: f64 = 0.15;
/// The faintest a line gets at the lightest touch.
pub const LIGHTEST_OPACITY: f64 = 0.15;
/// The most leaning can do: a mark at twice the size you set.
pub const MAX_TILT_SIZE: f64 = 2.0;
/// How quickly leaning gets there, with the tilt amount at 100.
pub const MAX_TILT_GROWTH: f64 = 2.0;

/// The parts of a tool pointer the dynamics read.
#[derive(Clone, Copy, Debug)]
pub struct PenReading {
    pub pressure: f64,
    pub has_pressure: bool,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
}

/// How big a mark is for the press, 0.15 to 1 of the set size. 1 when pressure is off or the device has none.
pub fn pressure_size(tp: &ToolPen, e: &PenReading) -> f64 {
    if tp.size && e.has_pressure { LIGHTEST_SIZE + (1.0 - LIGHTEST_SIZE) * clamp01(e.pressure) } else { 1.0 }
}

/// How much bigger leaning makes a mark: 1 upright, up to double when it lies over. 1 when tilt is off or the device has none.
/// `tilt_amount` is the Pen and tablet setting, 0 to 100.
pub fn tilt_size(tp: &ToolPen, tilt_amount: f64, e: &PenReading) -> f64 {
    let (Some(x), Some(y)) = (e.tilt_x, e.tilt_y) else { return 1.0 };
    if !tp.tilt {
        return 1.0;
    }
    MAX_TILT_SIZE.min(1.0 + lean_of(x, y) * (tilt_amount / 100.0) * MAX_TILT_GROWTH)
}

/// Both together: the multiplier for a tool's size.
pub fn size_factor(tp: &ToolPen, tilt_amount: f64, e: &PenReading) -> f64 {
    pressure_size(tp, e) * tilt_size(tp, tilt_amount, e)
}

/// How solid a line is for the press, 0.15 to 1. 1 when pressure-opacity is off or the device has none.
pub fn opacity_factor(tp: &ToolPen, e: &PenReading) -> f64 {
    if tp.opacity && e.has_pressure { LIGHTEST_OPACITY + (1.0 - LIGHTEST_OPACITY) * clamp01(e.pressure) } else { 1.0 }
}

/// How much paint goes down, 0.25 to 1.75 times the usual. 1 when pressure-flow is off or the device has none.
pub fn flow_factor(tp: &ToolPen, e: &PenReading) -> f64 {
    if tp.flow && e.has_pressure { 0.25 + 1.5 * clamp01(e.pressure) } else { 1.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorTool {
    Brush,
    Pencil,
}

/// How a vector brush or pencil stroke turns pen samples into widths and opacity.
#[derive(Clone, Copy, Debug)]
pub struct VectorDynamics {
    /// The brush's thinning to draw with: pressure or tilt can need a livelier one than the one set.
    pub thinning: f64,
    tp: ToolPen,
    tilt_amount: f64,
    tilt: bool,
    by_pressure: bool,
    press_thinning: f64,
}

impl VectorDynamics {
    /// `first` is the stroke's first sample: leaning only matters for a pen that reports it, so a mouse stroke stays as it was.
    pub fn new(id: VectorTool, tp: &ToolPen, tilt_amount: f64, brush_thinning: f64, first: Option<&PenReading>) -> VectorDynamics {
        let mut tilt = tp.tilt;
        if let Some(f) = first {
            if f.tilt_x.is_none() {
                tilt = false;
            }
        }
        // The brush's own "pressure changes thickness" switch decides its width; the pencil's is in Pen and tablet.
        let by_pressure = if id == VectorTool::Brush { brush_thinning != 0.0 } else { tp.size };
        // The pencil's own thinning is gentle, so pressure gets a livelier one when its switch is on.
        let thinning = if id == VectorTool::Pencil && tp.size && brush_thinning < 0.5 { 0.6 } else { brush_thinning };
        VectorDynamics { thinning: if tilt { 1.0 } else { thinning }, tp: *tp, tilt_amount, tilt, by_pressure, press_thinning: thinning }
    }

    /// The point's pressure value for the line's width (0.5 is the middle).
    pub fn width(&self, e: &PenReading) -> f64 {
        if self.tilt {
            // Leaning has to change how big the mark is. At full thinning the 0 to 1 value *is* the width: 0.5 draws the size you
            // set, 1 draws double. So the size multiplier goes straight in, and pressure still does what it did, on top of it.
            let press = if self.by_pressure && e.has_pressure { (0.5 - self.press_thinning * (0.5 - clamp01(e.pressure))) / 0.5 } else { 1.0 };
            clamp01(0.5 * press * tilt_size(&self.tp, self.tilt_amount, e))
        } else {
            clamp01(if self.by_pressure && e.has_pressure { e.pressure } else { 0.5 })
        }
    }

    /// The share of full strength for this sample, when opacity follows pressure; otherwise none.
    pub fn opacity(&self, e: &PenReading) -> Option<f64> {
        self.tp.opacity.then(|| opacity_factor(&self.tp, e))
    }
}
