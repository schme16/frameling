//! Where a frame's time goes, for `--stats` runs: named stretches add up here and the host prints them with each gesture's summary
//! (`move-measure.sh` reads them). A stretch costs two clock reads, so they are left in.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

static LAUNCH: OnceLock<Instant> = OnceLock::new();

/// Notes the moment the program started (first thing in `main`).
pub fn mark_launch() {
    LAUNCH.get_or_init(Instant::now);
}

/// Milliseconds since `mark_launch`.
pub fn since_launch_ms() -> f64 {
    LAUNCH.get().map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0)
}

/// Set when a document has just come in, so the next picture drawn is the document's: `--stats` says when that was (see `picture_after_open`).
static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A document has come in (`--stats` only).
pub fn note_opened() {
    OPENED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The first picture drawn since a document came in: says how long after launch it was (`--stats` only).
pub fn picture_after_open() {
    if OPENED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        eprintln!("document's first picture {:.0} ms after launch", since_launch_ms());
    }
}

thread_local! {
    static TOTALS: RefCell<BTreeMap<&'static str, (f64, u32, f64)>> = const { RefCell::new(BTreeMap::new()) };
}

/// Times from here to the end of the scope under `name`.
pub struct Span(&'static str, Instant);

pub fn span(name: &'static str) -> Span {
    Span(name, Instant::now())
}

impl Drop for Span {
    fn drop(&mut self) {
        let ms = self.1.elapsed().as_secs_f64() * 1000.0;
        TOTALS.with(|t| {
            let mut t = t.borrow_mut();
            let e = t.entry(self.0).or_insert((0.0, 0, 0.0));
            e.0 += ms;
            e.1 += 1;
            e.2 = e.2.max(ms);
        });
    }
}

/// The stretches so far as "name total/count/worst" and starts them over.
pub fn take_line() -> String {
    TOTALS.with(|t| {
        let s = t.borrow().iter().map(|(k, (sum, n, worst))| format!("{k} {sum:.0}ms/{n}/{worst:.1}")).collect::<Vec<_>>().join("  ");
        t.borrow_mut().clear();
        s
    })
}
