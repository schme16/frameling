//! What to do when moved, pasted or sent tiles would land on other tiles: replace them, keep what is there, or ask. The person's
//! answer is remembered in Preferences (the choice `tiles.overwrite`), and a drawing can carry its own (`tileOverwrite` in the file),
//! so one level can replace while another keeps. A drawing with none uses the preference.

use super::pick::Overwrite;
use crate::jv::s;
use crate::store::Store;
use crate::tiles::ops::Tiles;
use serde_json::Value;

/// The remembered-answer id (`choices.json`).
pub const CHOICE: &str = "tiles.overwrite";

/// The optional document field that overrides the preference for this drawing.
pub const KEY: &str = "tileOverwrite";

/// What happens to tiles in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Replace,
    Keep,
    /// Put the question every time.
    Ask,
}

impl Cover {
    pub fn id(self) -> &'static str {
        match self {
            Cover::Replace => "replace",
            Cover::Keep => "keep",
            Cover::Ask => "ask",
        }
    }

    pub fn of(id: &str) -> Option<Cover> {
        match id {
            "replace" => Some(Cover::Replace),
            "keep" => Some(Cover::Keep),
            "ask" => Some(Cover::Ask),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Cover::Replace => "Replace them",
            Cover::Keep => "Keep what's there",
            Cover::Ask => "Ask me each time",
        }
    }

    /// The way tiles are put down, when it is not left to a question.
    pub fn mode(self) -> Option<Overwrite> {
        match self {
            Cover::Replace => Some(Overwrite::Replace),
            Cover::Keep => Some(Overwrite::Keep),
            Cover::Ask => None,
        }
    }
}

/// What this drawing says, if it says anything. An answer nobody knows is the same as none.
pub fn drawing_cover(root: &Value) -> Option<Cover> {
    s(root, KEY).and_then(Cover::of)
}

/// What to do: the drawing's own answer first, else the remembered one from Preferences, else ask.
pub fn pick(drawing: Option<Cover>, remembered: Option<&str>) -> Cover {
    drawing.or_else(|| remembered.and_then(Cover::of)).unwrap_or(Cover::Ask)
}

/// The words for what a drawing says: "Use my preference" when it says nothing.
pub fn drawing_label(c: Option<Cover>) -> &'static str {
    c.map_or("Use my preference", Cover::label)
}

impl Tiles {
    /// Sets what this drawing does about tiles in the way (None goes back to the preference). One undo step. False when nothing changed.
    pub fn set_cover(&mut self, store: &mut Store, to: Option<Cover>) -> bool {
        self.leave_edit(store);
        if drawing_cover(&store.root_doc()) == to {
            return false;
        }
        let label = format!("Tiles in the way: {}", drawing_label(to).to_lowercase());
        store.update(
            &label,
            |d| {
                d.put_key(&[], KEY, to.map(|c| Value::String(c.id().into())));
            },
            crate::store::UpdateOpts::default(),
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_drawings_own_answer_beats_the_preference() {
        assert_eq!(pick(Some(Cover::Keep), Some("replace")), Cover::Keep);
        assert_eq!(pick(Some(Cover::Ask), Some("replace")), Cover::Ask);
        assert_eq!(pick(Some(Cover::Replace), None), Cover::Replace);
    }

    #[test]
    fn with_nothing_said_it_follows_the_preference_and_then_asks() {
        assert_eq!(pick(None, Some("replace")), Cover::Replace);
        assert_eq!(pick(None, Some("keep")), Cover::Keep);
        assert_eq!(pick(None, None), Cover::Ask);
        assert_eq!(pick(None, Some("cancel")), Cover::Ask, "an answer that is only for one time is not a preference");
        assert_eq!(pick(None, Some("what")), Cover::Ask);
    }

    #[test]
    fn the_file_field_is_read_and_an_odd_one_is_ignored() {
        assert_eq!(drawing_cover(&json!({})), None);
        assert_eq!(drawing_cover(&json!({"tileOverwrite": "keep"})), Some(Cover::Keep));
        assert_eq!(drawing_cover(&json!({"tileOverwrite": "ask"})), Some(Cover::Ask));
        assert_eq!(drawing_cover(&json!({"tileOverwrite": "sometimes"})), None);
        assert_eq!(drawing_cover(&json!({"tileOverwrite": 3})), None);
    }

    #[test]
    fn each_answer_names_its_way_to_put_tiles_down() {
        assert_eq!(Cover::Replace.mode(), Some(Overwrite::Replace));
        assert_eq!(Cover::Keep.mode(), Some(Overwrite::Keep));
        assert_eq!(Cover::Ask.mode(), None);
        for c in [Cover::Replace, Cover::Keep, Cover::Ask] {
            assert_eq!(Cover::of(c.id()), Some(c));
        }
        assert_eq!(drawing_label(None), "Use my preference");
    }
}
