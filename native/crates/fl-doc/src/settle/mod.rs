//! The store's settlers: after a change they bring the document back in step, in the same undo step.
//!
//! Today's Frameling registers them as its modules load, and the order they run in is the order the modules are first
//! imported by the page (read off a build of the renderer): variations, pairs, animation, text on a path.
//! [`add_app_settlers`] adds them in that order. Anything that takes an earlier answer from another settler's fix
//! depends on it, so keep it.

pub mod animation;
pub mod pairs;
pub mod path_text;

use crate::store::Store;

/// Adds every settler the app has, in the order today's app runs them, and the variations guard.
pub fn add_app_settlers(store: &mut Store) {
    // 1. Variations (src/artboards/variations.ts, settleVariations), with its guard.
    crate::variations::install(store);
    // 2. Pairs (src/timeline/pairs.ts).
    store.add_settler(Box::new(pairs::settle_pairs));
    // 3. A still that gains frames turns animation on (src/animation/settle.ts).
    store.add_settler(Box::new(animation::settle_animation));
    // 4. Text on a path follows its source line (src/text/onPathSettle.ts).
    store.add_settler(Box::new(path_text::settle_path_text));
}
