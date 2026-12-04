//! A zoom over lines with paper tooth. The canvas draws on a card, so it lets the card draw each chalk line at the view it is at
//! (`fl_render::tooth_gpu`): sharp at every step of a zoom, with no picture made, and the same picture at rest. What follows is the
//! way it was, still used when the card is not asked (`FRAMELING_TOOTH_GPU=0`): one smooth overview while the view moves, one swap to
//! the sharp pictures when they are all ready (what the Electron canvas does in `zoomProxy.ts`).
//!
//! Each line wants a new picture for a new zoom (`fl_render::tooth`). Showing the ones that are ready beside stretched copies of the
//! rest makes lines pop in and out, so while this holds, every line with an overview keeps showing it. Nothing new is made while the
//! zoom is still moving (it would be thrown away by the next step). Once it has been still a moment the pictures are made a few
//! milliseconds a frame, and the frame that finds nothing left to make lets go: the next frame swaps every line at once.

/// Frames the zoom must have been still, and the time too, before sharp pictures are worked out.
const STILL_FRAMES: u32 = 3;
const STILL_MS: f64 = 80.0;
/// A slice so short that every picture still to make is put off.
const NONE_MS: f64 = 1e-9;

#[derive(Default)]
pub struct ZoomHold {
    /// The canvas draws on a real card, so it may let the card draw chalk lines (not so on software Vulkan, where pictures are cheaper).
    pub card: bool,
    /// The slice the host set for new pictures (0: no limit, and then nothing here applies).
    base_ms: f64,
    zoom: f64,
    turn: (u64, bool),
    seen: bool,
    still_frames: u32,
    changed_ms: f64,
    /// Showing the overview until every sharp picture is ready.
    holding: bool,
}

impl ZoomHold {
    /// Before a frame is built: says what the builder on this thread should do.
    pub fn begin(&mut self, zoom: f64, turn: (u64, bool), now_ms: f64) {
        fl_render::tooth::set_gpu(self.card && fl_render::tooth::gpu_allowed());
        if !self.seen {
            self.base_ms = fl_render::tooth::slice_ms();
        }
        let changed = self.seen && (zoom != self.zoom || turn != self.turn);
        self.seen = true;
        self.zoom = zoom;
        self.turn = turn;
        if changed {
            self.still_frames = 0;
            self.changed_ms = now_ms;
            self.holding = true;
        } else {
            self.still_frames = self.still_frames.saturating_add(1);
        }
        if self.base_ms <= 0.0 {
            return;
        }
        let moving = self.still_frames < STILL_FRAMES || now_ms - self.changed_ms < STILL_MS;
        fl_render::tooth::set_slice_ms(if moving { NONE_MS } else { self.base_ms });
        fl_render::tooth::set_hold(self.holding);
    }

    /// After the frame is built: puts the thread back as the host set it.
    pub fn end(&self) {
        fl_render::tooth::set_gpu(false);
        if self.base_ms > 0.0 {
            fl_render::tooth::set_slice_ms(self.base_ms);
        }
        fl_render::tooth::set_hold(false);
    }

    /// Given the lines put off and the lines held on their overview in the frame just built: whether to draw another frame.
    pub fn after(&mut self, pending: usize, held: usize) -> bool {
        step(&mut self.holding, pending, held)
    }
}

/// The hold's one rule: while lines are still being put off, keep holding and draw again; the frame that puts none off lets go, and
/// draws once more if it held any line back, so they all swap together.
fn step(holding: &mut bool, pending: usize, held: usize) -> bool {
    if *holding {
        if pending > 0 {
            return true;
        }
        *holding = false;
        return held > 0;
    }
    pending > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overview_holds_until_nothing_is_left_then_swaps_in_one_frame() {
        let mut h = true;
        assert!(step(&mut h, 40, 0), "pictures still to make: hold, draw again");
        assert!(h);
        assert!(step(&mut h, 12, 20));
        assert!(h);
        // Everything was ready this frame, but some lines were held back: one more frame lets them all show.
        assert!(step(&mut h, 0, 52));
        assert!(!h);
        // That frame is sharp everywhere and nothing is put off: done.
        assert!(!step(&mut h, 0, 0));
    }

    #[test]
    fn a_doc_with_nothing_to_stretch_asks_for_no_extra_frames() {
        let mut h = true;
        assert!(!step(&mut h, 0, 0));
        assert!(!h);
    }

    #[test]
    fn without_a_hold_the_old_catching_up_stays() {
        let mut h = false;
        assert!(step(&mut h, 3, 0));
        assert!(!step(&mut h, 0, 0));
    }

    #[test]
    fn a_still_zoom_is_not_moving_and_a_changed_one_is() {
        fl_render::tooth::set_slice_ms(8.0);
        let mut z = ZoomHold::default();
        let t = (0u64, false);
        z.begin(1.0, t, 0.0);
        assert_eq!(fl_render::tooth::slice_ms(), NONE_MS, "just opened: not still yet");
        for f in 1..5 {
            z.begin(1.0, t, 100.0 + f as f64 * 33.0);
        }
        assert_eq!(fl_render::tooth::slice_ms(), 8.0);
        z.begin(1.25, t, 400.0);
        assert_eq!(fl_render::tooth::slice_ms(), NONE_MS);
        assert!(fl_render::tooth::hold());
        z.end();
        assert!(!fl_render::tooth::hold());
        assert_eq!(fl_render::tooth::slice_ms(), 8.0);
        fl_render::tooth::set_slice_ms(0.0);
    }
}
