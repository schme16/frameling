//! The colours used lately, newest first, kept between launches (`src/tools/recent.ts`: the last eight, in `frameling.recentColors`; here in
//! `recent-colours.json` beside the other settings, a list of strings). The tools note a colour when it lands in the drawing and the Colours
//! panel notes the ones picked from it.

use crate::app::shell::prefs::{config_dir, write_atomic};
use fl_doc::colour::{note_colour_used, recent_from_json};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Default)]
pub struct Recent {
    list: Vec<String>,
    /// Where it is kept; None for a list that is not saved (tests, pictures).
    file: Option<PathBuf>,
}

impl Recent {
    /// Loads the saved list (a missing or damaged file is an empty list).
    pub fn load() -> Recent {
        let file = config_dir().map(|d| d.join("recent-colours.json"));
        let list = file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| recent_from_json(&v)).unwrap_or_default();
        Recent { list, file }
    }

    #[cfg(test)]
    pub fn unsaved(list: Vec<String>) -> Recent {
        Recent { list, file: None }
    }

    pub fn list(&self) -> &[String] {
        &self.list
    }

    /// A colour was used: it goes to the front, once, in lower case.
    pub fn note(&mut self, colour: &str) {
        let next = note_colour_used(&self.list, colour);
        if next == self.list {
            return;
        }
        self.list = next;
        if let Some(f) = &self.file {
            write_atomic(f, serde_json::to_string(&self.list).unwrap_or_default().as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_noted_twice_is_kept_once_at_the_front() {
        let mut r = Recent::unsaved(vec!["#111111".into()]);
        r.note("#FF0000");
        r.note("#111111");
        r.note("#ff0000");
        assert_eq!(r.list(), ["#ff0000", "#111111"]);
    }
}
