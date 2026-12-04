//! The store's settlers: after a change they bring the document back in step, in the same undo step.
//!
//! Today's Frameling runs them in this order: pairs, animation, text on a path, and variations last of all (registered
//! with `last`), with the earlier settlers' patches in what it is shown, so a closed variation's copy sees what pairs
//! did to its original in the same change. [`add_app_settlers`] adds them in that order. Anything that takes an
//! earlier answer from another settler's fix depends on it, so keep it.

pub mod animation;
pub mod pairs;
pub mod path_text;

use crate::store::Store;

/// Adds every settler the app has, in the order today's app runs them, and the variations guard.
pub fn add_app_settlers(store: &mut Store) {
    // Variations (src/artboards/variations.ts, settleVariations) and its guard: the settler runs last of all.
    crate::variations::install(store);
    // 1. Pairs (src/timeline/pairs.ts).
    store.add_settler(Box::new(pairs::settle_pairs));
    // 2. A still that gains frames turns animation on (src/animation/settle.ts).
    store.add_settler(Box::new(animation::settle_animation));
    // 3. Text on a path follows its source line (src/text/onPathSettle.ts).
    store.add_settler(Box::new(path_text::settle_path_text));
}
