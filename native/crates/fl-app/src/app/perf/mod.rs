//! Performance (`src/gpu/`): how much memory the app keeps drawings ready in, how rough it gets while you drag along the timeline,
//! a cap on the frames a second playback shows, and what the app found out about how it draws. The settings are `performance.json`
//! beside the other settings, in the JSON the Electron app keeps under `frameling.performance.v1`; the page is
//! `prefs/perf_page.rs`. The numbers and words here are held to today's (`goldens/perf`, `test/native/perf.gen.test.ts`).

pub mod report;
pub mod settings;
pub mod vram;

pub use settings::{PerfHandle, PerfSettings};

use crate::app::shell::commands::{CommandTable, Handler};
use std::cell::Cell;
use std::rc::Rc;

/// The settings as saved, shared with their commands (Quick scrubbing is one), and the cache's size set from them.
pub fn register(table: &mut CommandTable) -> PerfHandle {
    let set: PerfHandle = Rc::new(Cell::new(settings::load()));
    fl_render::cache::set_budget(set.get().cache_bytes());
    set.get().apply_grain_side();
    let (get, put) = (set.clone(), set.clone());
    table.register(
        "perf.quickScrub",
        Handler::new(move || {
            let mut p = put.get();
            p.quick_scrub = !p.quick_scrub;
            put.set(p);
            settings::save(&p);
        })
        .checked(move || get.get().quick_scrub),
    );
    set
}

/// Copy my drawing report: raises the flag, the app copies it with what it found at start.
pub fn register_report(table: &mut CommandTable, flag: &Rc<Cell<bool>>) {
    let f = flag.clone();
    table.register("perf.copyReport", Handler::new(move || f.set(true)));
}

#[cfg(test)]
mod tests;
