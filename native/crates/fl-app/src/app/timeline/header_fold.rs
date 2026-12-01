//! How the timeline header folds into its "more" menu (`src/timeline/headerFold.ts`): which buttons go first, and when to
//! fold or unfold.

/// In the order they fold as the header gets narrower: the rarely used ones first.
pub const FOLD_STEPS: [&str; 8] = ["pingpong", "sound", "clean", "fit", "edit", "hold", "onion", "zoom"];

/// The words beside icons, in the order they drop as the header gets narrower (before anything folds away).
pub const WORD_STEPS: [&str; 4] = ["onion", "frame", "copy", "new"];

/// The words dropped at a level: levels 0 to 3 drop one more word each.
pub fn dropped_at(level: i32) -> &'static [&'static str] {
    &WORD_STEPS[..level.clamp(0, WORD_STEPS.len() as i32) as usize]
}

/// How many levels there are in all: every word drops, then every step folds.
pub const LEVELS: i32 = (WORD_STEPS.len() + FOLD_STEPS.len()) as i32;

/// The steps folded away at a level (0 folds nothing).
pub fn folded_at(level: i32) -> &'static [&'static str] {
    &FOLD_STEPS[..level.clamp(0, FOLD_STEPS.len() as i32) as usize]
}

/// The folded steps for a whole-header level, which counts the word levels first.
pub fn folded_at_level(level: i32) -> &'static [&'static str] {
    folded_at(level - WORD_STEPS.len() as i32)
}

/// Spare room (px) needed before a folded button comes back.
pub const FOLD_SLACK: f64 = 28.0;

/// Picks the fold level. Folds further as soon as the current level doesn't fit; unfolds only to a level that fits with
/// `slack` to spare. `width_at(level)` is the width that level needs; `probe_down` says whether room may have appeared.
pub fn choose_fold(current: i32, max: i32, width_at: &dyn Fn(i32) -> f64, available: f64, slack: f64, probe_down: bool) -> i32 {
    if width_at(current) > available {
        for l in (current + 1)..max {
            if width_at(l) <= available {
                return l;
            }
        }
        return max;
    }
    if probe_down {
        for l in 0..current {
            if width_at(l) + slack <= available {
                return l;
            }
        }
    }
    current
}

/// The accessible name of the "more" button: says when a switch folded inside it is on.
pub fn switch_label(on: usize) -> String {
    if on > 0 { format!("More, {on} switch{} on", if on == 1 { "" } else { "es" }) } else { "More timeline buttons".to_string() }
}

/// What a batch of changes inside the header means for its folding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderChange {
    /// A button or chip came or went.
    Structure,
    /// Only text changed, and it got longer.
    Grow,
    None,
}

/// A change record: its type, and the node types added and removed (1 is an element).
pub struct Mutation<'a> {
    pub kind: &'a str,
    pub added: &'a [u8],
    pub removed: &'a [u8],
}

pub fn header_change(records: &[Mutation], text_grew: bool) -> HeaderChange {
    for r in records {
        if r.kind != "childList" {
            continue;
        }
        if r.added.contains(&1) || r.removed.contains(&1) {
            return HeaderChange::Structure;
        }
    }
    if text_grew { HeaderChange::Grow } else { HeaderChange::None }
}
