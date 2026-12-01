//! The pen modifier that is on right now. There is only one, and the pen's stroke code and the brush's size read it each frame
//! (`fl_pen::effect`): it lies over the person's own settings, so taking it away leaves them exactly as they were.

use fl_pen::effect::PenEffect;
use std::cell::RefCell;

thread_local! {
    static ACTIVE: RefCell<Option<PenEffect>> = const { RefCell::new(None) };
}

/// The modifier on the pen now, if any.
pub fn active() -> Option<PenEffect> {
    ACTIVE.with(|a| *a.borrow())
}

pub fn set(e: Option<PenEffect>) {
    ACTIVE.with(|a| *a.borrow_mut() = e);
}

/// What every tool size is multiplied by: 1 when nothing is on.
pub fn size_factor() -> f64 {
    fl_pen::effect::pen_size_factor(active().as_ref())
}
