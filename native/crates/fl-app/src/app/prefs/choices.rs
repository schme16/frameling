//! The remembered answers (ask once, then remember: `src/core/choices.ts`), kept in `choices.json` in the settings folder, in the
//! same shape the Electron app keeps them (`{ "choice.id": "answer" }`). Every definition comes from the registry's catalogue.
//! Nothing asks yet (the question sheet is not in the native app): a choice with no answer uses its usual one, and the
//! Behaviour page shows it as "(default)" until you pick.

use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::choices::{ChoiceDef, Choices};
use fl_doc::owners::Owners;

use crate::app::shell::prefs::{config_dir, write_atomic};

pub fn choices_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("choices.json"))
}

/// The store with every definition in it, the saved answers read, and each change written back (`persist`).
pub fn load(defs: &[ChoiceDef], persist: bool) -> Choices {
    let saved = if persist { choices_path().and_then(|p| std::fs::read_to_string(p).ok()) } else { None };
    let store = Choices::new(Owners::new(), saved.as_deref());
    for d in defs {
        store.register_choice(d.clone());
    }
    if persist {
        if let Some(path) = choices_path() {
            store.set_save_hook(Some(Rc::new(move |json: &str| write_atomic(&path, json.as_bytes()))));
        }
    }
    store
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::data;

    #[test]
    fn a_choice_with_no_answer_uses_its_usual_one_and_an_answer_sticks() {
        let (_, defs) = data::load_catalogue();
        let c = load(&defs, false);
        assert_eq!(c.current_choice("canvas.wheel").as_deref(), Some("zoom"));
        assert_eq!(c.remembered_choice("canvas.wheel"), None);
        c.set_choice("canvas.wheel", Some("scroll"));
        assert_eq!(c.current_choice("canvas.wheel").as_deref(), Some("scroll"));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&c.to_json()).unwrap()["canvas.wheel"], "scroll");
        c.set_choice("canvas.wheel", None);
        assert_eq!(c.current_choice("canvas.wheel").as_deref(), Some("zoom"));
    }

    #[test]
    fn the_button_counts_the_same_questions_as_todays() {
        let (_, defs) = data::load_catalogue();
        assert_eq!(defs.len(), 147);
        assert_eq!(load(&defs, false).usual_answer_ids().len(), 82);
    }
}
