//! What Quill remembers about the two of you, as a short list of moments: the first drawing you saved, a big export, your best game of
//! fetch, the colour he fell for, a late night at the canvas. Each is kept with the day it happened and talked about by that date ("on 3
//! March", never "three weeks ago"), the same way he talks about the things you gave him.
//!
//! Pure functions over plain data. The list holds 24 at most and the oldest drop off the front; nothing here is ever taken away as a
//! punishment, and a moment is only ever a good one.

use jiff::tz::TimeZone;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::away::when_given;
use super::model::day_key;

/// How many moments he keeps.
pub const MAX_MEMORIES: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MemoryKind {
    /// The first drawing of yours that you saved. Kept once.
    FirstDrawing,
    /// An export you finished. The latest is kept.
    BigExport,
    /// A new best game of fetch. The latest is kept.
    BestRally,
    /// The colour he fell for. The latest is kept.
    FavouriteColour,
    /// A late night spent drawing. The latest is kept.
    LateNight,
    /// Something drawn together, for the part that lets him doodle along. Every one is kept.
    #[allow(dead_code)]
    DoodleTogether,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub kind: MemoryKind,
    /// A word or two that goes with it: the colour's name, how many hits long the game was. Empty when there is nothing to add.
    #[serde(default)]
    pub label: String,
    /// When it happened, ms since 1970.
    #[serde(rename = "dateMs")]
    pub date_ms: f64,
}

/// Puts a moment on his list. Most kinds keep only the latest of their kind (a better game of fetch takes the place of the old one),
/// the first drawing is kept as the first, and when the list is full the oldest drops off the front.
pub fn remember(list: &[MemoryEntry], e: MemoryEntry) -> Vec<MemoryEntry> {
    let mut out: Vec<MemoryEntry> = list.to_vec();
    match e.kind {
        MemoryKind::FirstDrawing => {
            if out.iter().any(|m| m.kind == MemoryKind::FirstDrawing) {
                return out;
            }
        }
        MemoryKind::DoodleTogether => {}
        k => out.retain(|m| m.kind != k),
    }
    out.push(e);
    let skip = out.len().saturating_sub(MAX_MEMORIES);
    out.drain(..skip);
    out
}

/// A moment as a phrase that fits after "Remember": "the first drawing you saved".
pub fn phrase(e: &MemoryEntry) -> String {
    match e.kind {
        MemoryKind::FirstDrawing => "the first drawing you saved".into(),
        MemoryKind::BigExport => "that export you finished".into(),
        MemoryKind::BestRally if !e.label.is_empty() => format!("our best game of fetch, {} in a row", e.label),
        MemoryKind::BestRally => "our best game of fetch".into(),
        MemoryKind::FavouriteColour if !e.label.is_empty() => format!("when I fell for {}", e.label),
        MemoryKind::FavouriteColour => "when I found my favourite colour".into(),
        MemoryKind::LateNight => "that late night we spent drawing".into(),
        MemoryKind::DoodleTogether => "the doodle we made together".into(),
    }
}

/// The date of a moment, as he says it.
pub fn when(e: &MemoryEntry, now: f64, tz: &TimeZone) -> String {
    when_given(e.date_ms, now, tz)
}

/// A moment he could bring up now: not one from today (there is nothing to remember about today yet), picked by the roll from 0 to 1.
pub fn recallable<'a>(list: &'a [MemoryEntry], now: f64, tz: &TimeZone, roll: f64) -> Option<&'a MemoryEntry> {
    let today = day_key(now, tz);
    let old: Vec<&MemoryEntry> = list.iter().filter(|m| m.date_ms > 0.0 && day_key(m.date_ms, tz) != today).collect();
    if old.is_empty() {
        return None;
    }
    Some(old[((roll.clamp(0.0, 1.0) * old.len() as f64) as usize).min(old.len() - 1)])
}

/// Reads the saved list, forgiving: a moment that makes no sense is left out and the rest are kept.
pub fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MemoryEntry>, D::Error> {
    let v = Value::deserialize(d)?;
    let mut out: Vec<MemoryEntry> = match v {
        Value::Array(a) => a.into_iter().filter_map(|x| serde_json::from_value::<MemoryEntry>(x).ok()).filter(|m| m.date_ms.is_finite()).collect(),
        _ => Vec::new(),
    };
    let skip = out.len().saturating_sub(MAX_MEMORIES);
    out.drain(..skip);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: i64) -> f64 {
        // Noon UTC on a day in March 2026, so the date is the same in any time zone.
        1_772_366_400_000.0 + day as f64 * 86_400_000.0
    }

    fn entry(kind: MemoryKind, label: &str, day: i64) -> MemoryEntry {
        MemoryEntry { kind, label: label.into(), date_ms: at(day) }
    }

    #[test]
    fn the_list_holds_twenty_four_and_the_oldest_drops_off_the_front() {
        let mut list = Vec::new();
        for i in 0..60 {
            list = remember(&list, entry(MemoryKind::DoodleTogether, &format!("d{i}"), i));
        }
        assert_eq!(list.len(), MAX_MEMORIES);
        assert_eq!(list[0].label, "d36");
        assert_eq!(list.last().unwrap().label, "d59");
    }

    #[test]
    fn a_better_game_takes_the_place_of_the_old_one_and_the_first_drawing_stays_the_first() {
        let mut list = remember(&[], entry(MemoryKind::BestRally, "4", 1));
        list = remember(&list, entry(MemoryKind::BestRally, "9", 5));
        list = remember(&list, entry(MemoryKind::FirstDrawing, "", 2));
        list = remember(&list, entry(MemoryKind::FirstDrawing, "", 7));
        assert_eq!(list.len(), 2);
        assert_eq!(list.iter().find(|m| m.kind == MemoryKind::BestRally).unwrap().label, "9");
        assert_eq!(list.iter().find(|m| m.kind == MemoryKind::FirstDrawing).unwrap().date_ms, at(2));
    }

    #[test]
    fn he_talks_about_a_moment_by_its_date_and_never_by_how_long_ago() {
        let tz = TimeZone::UTC;
        let m = entry(MemoryKind::BestRally, "12", 0);
        assert_eq!(phrase(&m), "our best game of fetch, 12 in a row");
        assert_eq!(when(&m, at(0), &tz), "today");
        assert_eq!(when(&m, at(1), &tz), "yesterday");
        let later = when(&m, at(40), &tz);
        assert!(later.starts_with("on ") && !later.contains("ago") && !later.contains("days"), "{later}");
        for kind in [MemoryKind::FirstDrawing, MemoryKind::BigExport, MemoryKind::BestRally, MemoryKind::FavouriteColour, MemoryKind::LateNight, MemoryKind::DoodleTogether] {
            for label in ["", "teal"] {
                let p = phrase(&entry(kind, label, 0));
                assert!(!p.is_empty() && !p.contains('—') && !p.contains("ago"), "{p}");
            }
        }
    }

    #[test]
    fn nothing_from_today_is_brought_up() {
        let tz = TimeZone::UTC;
        let list = vec![entry(MemoryKind::FirstDrawing, "", 3), entry(MemoryKind::BigExport, "", 0)];
        assert_eq!(recallable(&list, at(3), &tz, 0.5).map(|m| m.kind), Some(MemoryKind::BigExport));
        assert!(recallable(&list[..1], at(3), &tz, 0.0).is_none());
        assert!(recallable(&[], at(3), &tz, 0.0).is_none());
        // Whatever the roll, there is an answer.
        assert!(recallable(&list, at(9), &tz, 1.0).is_some());
        assert!(recallable(&list, at(9), &tz, f64::NAN).is_some());
    }

    #[test]
    fn a_damaged_list_keeps_what_makes_sense() {
        #[derive(Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "lenient")]
            m: Vec<MemoryEntry>,
        }
        let h: Holder = serde_json::from_str(r#"{"m": [{"kind": "bestRally", "label": "5", "dateMs": 5}, {"kind": "spaceship", "dateMs": 1}, 7, {"kind": "lateNight", "dateMs": 9}]}"#).unwrap();
        assert_eq!(h.m.len(), 2);
        let h: Holder = serde_json::from_str(r#"{"m": "nope"}"#).unwrap();
        assert!(h.m.is_empty());
    }
}
