//! Bitmaps drawn every frame stay in the caches even when together they are more than the budget (a map of several big layers),
//! and go again once a frame no longer draws them. Its own file so its small budget does not touch the other cache tests.

use fl_render::cache::{self, Fresh};
use fl_render::pixels::Bitmap;
use std::sync::Arc;

#[test]
fn what_the_last_frame_drew_is_kept_past_the_budget() {
    cache::clear();
    cache::set_budget(1 << 20);
    // Three bitmaps of 600 KB: 1.8 MB, over the 1 MB budget.
    let side = 388;
    let keys = [11u128, 12, 13];
    let mut fresh = Fresh::default();
    for k in keys {
        fresh.bitmap(k, Arc::new(Bitmap::new(side, side, vec![0; (side * side * 4) as usize])));
    }
    cache::frame(|_| ((), fresh));
    // The next frames find all three, and keep finding them.
    for _ in 0..3 {
        let hits = cache::frame(|r| (keys.iter().filter(|k| r.bitmap(**k).is_some()).count(), Fresh::default()));
        assert_eq!(hits, 3);
    }
    // A frame that draws none of them lets them go.
    cache::frame(|_| ((), Fresh::default()));
    assert!(cache::stats().bytes <= 1 << 20, "{} bytes left", cache::stats().bytes);
    cache::clear();
}
