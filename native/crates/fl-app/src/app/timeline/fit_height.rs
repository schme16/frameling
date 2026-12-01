//! Giving the Timeline the height its layers need (`src/timeline/fitHeight.ts`). The panel docks at the bottom with a fixed
//! height; opening a file grows it to fit its layers, within reason, and "Fit layers" does the same on request. It only ever
//! grows: a height you chose yourself is never taken back.

/// How much of the window's height the timeline may take when it grows by itself.
pub const MAX_SHARE: f64 = 0.5;

/// The dock's smallest and largest bottom zone (`MIN_SIZE.bottom` and `MAX_SIZE.bottom` in `src/ui/dockModel.ts`).
pub const MIN_BOTTOM: f64 = 110.0;
pub const MAX_BOTTOM: f64 = 640.0;

/// The height the zone should have: the current one plus what is hidden (`overflow` px of layers below the fold), kept
/// within the window's share and the zone's own largest size. Never smaller than it is now.
pub fn fitted_size(current: f64, overflow: f64, window_h: f64) -> f64 {
    if !(overflow > 0.0) {
        return current;
    }
    let cap = MIN_BOTTOM.max(MAX_BOTTOM.min((window_h * MAX_SHARE).floor()));
    current.max((current + overflow.ceil()).min(cap))
}

/// How many px of layers are out of sight, from the scroller's content and visible heights.
pub fn hidden_height(scroll_height: f64, client_height: f64) -> f64 {
    if client_height <= 0.0 { 0.0 } else { (scroll_height - client_height).max(0.0) }
}
