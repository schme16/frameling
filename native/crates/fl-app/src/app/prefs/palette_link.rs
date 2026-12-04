//! Settings in the command palette (`withSettings` in `src/ui/palette.ts`): a word that names a setting ("smoothing", "dark mode")
//! finds it from the palette as well, as a few "Preferences, ..." rows let in after the best matches, so they never crowd out the
//! commands. Pressing one opens Preferences at that row.

use super::index::{Kind, PrefRow};
use super::search::Index;

/// One place in the palette's list: a ranked hit (by its place in the ranking), or a row of Preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    Hit(usize),
    Setting { row: usize, score: f64 },
}

/// The rows the palette looks through: the settings, the remembered choices and the features. The Keyboard page's commands are the
/// palette's own.
pub fn palette_rows(all: &[PrefRow]) -> Vec<PrefRow> {
    all.iter().filter(|r| r.kind != Kind::Command).cloned().collect()
}

/// The palette's list with a few settings let in: the first `after` hits, then up to `max` settings, then the rest.
pub fn with_settings(index: &Index, hits: usize, query: &str, after: usize, max: usize) -> Vec<Slot> {
    let plain = (0..hits).map(Slot::Hit);
    if super::fields::js_trim(query).is_empty() {
        return plain.collect();
    }
    let mut found = index.search(query, 40);
    found.sort_by(|a, b| {
        let d = b.score - a.score;
        if d < 0.0 { std::cmp::Ordering::Less } else if d > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal }
    });
    let settings: Vec<Slot> = found.into_iter().take(max).map(|h| Slot::Setting { row: h.row, score: h.score }).collect();
    let cut = after.min(hits);
    let mut out: Vec<Slot> = (0..cut).map(Slot::Hit).collect();
    out.extend(settings);
    out.extend((cut..hits).map(Slot::Hit));
    out
}
