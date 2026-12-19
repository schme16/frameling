//! What the placing commands and their Properties sections share: what Align lines up to (kept between sessions, as today's does in
//! localStorage), how far Grow, shrink and feather went last, and the dialogs the commands ask the window to open.

use crate::app::shell::prefs::{config_dir, write_atomic};
use fl_doc::edit_ops::AlignTo;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

/// The most a selection's edge goes out or in, in pixels (`MAX_REACH` in `select/mask.ts`).
pub const MAX_REACH: f64 = 100.0;

/// A window a command asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Canvas size and speed, with the field to be ready to type in.
    PageSettings(Option<PageField>),
    /// Grow, shrink or feather, with the card.
    Edge,
    /// Turn the pixel drawing by any angle, with the card.
    Rotate,
    /// Curves (true) or Levels (false), with the card.
    Tone(bool),
    /// Saved selections.
    Saved,
    /// Name and keep the selection.
    SaveSelection,
    /// Copy a bit bigger or smaller, with the card.
    Offset,
    /// Turn a brush line into one with a few smooth points, with the card.
    StrokeLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageField {
    Size,
    Fps,
}

pub struct EditState {
    align_to: Cell<AlignTo>,
    pub reach: Cell<f64>,
    /// The Position and size section should take the keyboard on its first box next frame.
    pub focus_numbers: Cell<bool>,
    pub asks: RefCell<Vec<Ask>>,
    /// What is picked and the box round it, told by the drawing tools once a frame.
    pub picked: RefCell<super::numbers::Picked>,
    /// A number box has the keyboard, so the drawing tools say exactly what is picked (`who`), and what the number is for (`held`).
    pub typing: Cell<bool>,
    pub who: RefCell<Option<super::numbers::Who>>,
    pub held: RefCell<Option<super::numbers::Who>>,
    pub held_box: RefCell<super::numbers::Picked>,
    pub typing_in: Cell<Option<egui::Id>>,
    /// Keep proportions: typing a width sets the height too. The section and the tool bar share it.
    pub keep: Cell<bool>,
    file: Option<PathBuf>,
}

impl Default for EditState {
    fn default() -> EditState {
        EditState::load_from(config_dir().map(|d| d.join("edit.json")))
    }
}

impl EditState {
    pub fn load_from(file: Option<PathBuf>) -> EditState {
        let page = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| v["alignTo"] == "page");
        EditState { align_to: Cell::new(if page { AlignTo::Page } else { AlignTo::Selection }), reach: Cell::new(4.0), focus_numbers: Cell::new(false), asks: RefCell::new(Vec::new()), picked: Default::default(), typing: Cell::new(false), who: Default::default(), held: Default::default(), held_box: Default::default(), typing_in: Cell::new(None), keep: Cell::new(true), file }
    }

    pub fn align_to(&self) -> AlignTo {
        self.align_to.get()
    }

    pub fn set_align_to(&self, to: AlignTo) {
        if to == self.align_to.get() {
            return;
        }
        self.align_to.set(to);
        if let Some(f) = &self.file {
            write_atomic(f, serde_json::json!({"alignTo": if to == AlignTo::Page { "page" } else { "selection" }}).to_string().as_bytes());
        }
    }

    /// The last amount used, kept to whole pixels from 1 up (`rememberReach`).
    pub fn remember_reach(&self, px: f64) -> f64 {
        let v = if px.is_finite() { fl_doc::edit_ops::js_round(px).clamp(1.0, MAX_REACH) } else { self.reach.get() };
        self.reach.set(v);
        v
    }

    pub fn ask(&self, a: Ask) {
        self.asks.borrow_mut().push(a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_align_lines_up_to_is_kept() {
        let dir = std::env::temp_dir().join(format!("fl-edit-state-{}", std::process::id()));
        let file = dir.join("edit.json");
        let _ = std::fs::remove_dir_all(&dir);
        let a = EditState::load_from(Some(file.clone()));
        assert_eq!(a.align_to(), AlignTo::Selection);
        a.set_align_to(AlignTo::Page);
        assert_eq!(EditState::load_from(Some(file)).align_to(), AlignTo::Page);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_reach_stays_between_one_and_the_most() {
        let s = EditState::load_from(None);
        assert_eq!(s.remember_reach(0.2), 1.0);
        assert_eq!(s.remember_reach(500.0), MAX_REACH);
        assert_eq!(s.remember_reach(f64::NAN), MAX_REACH);
        assert_eq!(s.remember_reach(7.4), 7.0);
    }
}
