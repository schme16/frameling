//! Room for the sound rows (`timelineRoomFor` in `SoundRows.tsx`): the rows sit pinned under the layers, so when a sound comes in (or a
//! drawing with sound opens) and the timeline is too short to show every sound row and a couple of layers, it grows to fit.

use std::cell::RefCell;
use std::rc::Rc;

use super::rows::SOUND_H;
use crate::app::dock::model::{locate, Place, Zone};
use crate::app::dock::state::DockModel;
use crate::app::timeline::fit_height::fitted_size;

/// The ruler, the markers, the clips and the scroll bar: what the timeline's body holds besides rows.
pub const CHROME_H: f32 = 26.0 + 20.0 + 22.0 + 14.0;

/// How much taller the panel needs to be so every sound row and at least two layer rows show, or None when it already is. `body_h` is the
/// scrolling area's height now.
pub fn room_for(sounds: usize, layers: usize, body_h: f32, layer_row_h: f32) -> Option<f32> {
    let want = CHROME_H + sounds as f32 * SOUND_H + layers.clamp(1, 2) as f32 * layer_row_h;
    (body_h < want).then_some(want - body_h)
}

/// Makes the timeline `extra` taller, as far as the window allows, when it is along the bottom and not folded away.
pub fn grow(model: &Rc<RefCell<DockModel>>, extra: f32, window_h: f32) {
    let l = model.borrow().layout().clone();
    if !matches!(locate(&l, "timeline"), Some(Place::Zone { zone: Zone::Bottom, .. })) || l[Zone::Bottom].collapsed {
        return;
    }
    let now = l[Zone::Bottom].size;
    let next = fitted_size(now, extra as f64, window_h as f64);
    if next > now {
        model.borrow_mut().resize_zone(Zone::Bottom, next, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_only_when_the_sounds_and_two_layers_do_not_fit() {
        // One sound and two layers of 36: 82 + 36 + 72 = 190.
        assert_eq!(room_for(1, 5, 300.0, 36.0), None);
        assert_eq!(room_for(1, 5, 150.0, 36.0), Some(40.0));
        // No layers still wants one row, one layer is one row.
        assert_eq!(room_for(2, 0, 100.0, 28.0), Some(82.0 + 72.0 + 28.0 - 100.0));
        assert_eq!(room_for(2, 1, 100.0, 28.0), Some(82.0 + 72.0 + 28.0 - 100.0));
    }
}
