//! Undo, Redo and Go back or forward 10 steps (`src/core/commands.ts`, `src/history/index.ts`). The steps live in `fl_doc::store`, which also
//! puts the selection and the view back the way they were (`undo_ui`, `redo_ui`, and the selected shapes that are still there), so
//! these only hand the keys, the menu and the palette to it.
//!
//! Half-made shapes come first, as today's: a tool that holds points not yet a shape (a polygon, a lasso) plugs in an [`UndoFirst`], and
//! Undo takes its last point back before it reaches the drawing. Until a tool plugs one in there is nothing to wait for.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::store::Store;

use crate::app::history::model::{build_rows, target_by_offset, BIG_JUMP};
use crate::app::shell::commands::{CommandTable, Handler};

/// Something that has to be taken back before the drawing is: a shape still being placed, lifted pixels.
pub trait UndoFirst {
    /// Is there something to take back?
    fn pending(&self) -> bool;
    /// Takes the last bit back. False when there was nothing.
    fn take_back(&self) -> bool;
}

/// The tools' half-made things, in the order they were plugged in.
#[derive(Default)]
pub struct UndoHooks {
    list: RefCell<Vec<Rc<dyn UndoFirst>>>,
    /// A point was just taken back and the shape may now be empty.
    took: std::cell::Cell<bool>,
    /// The last point is gone: a held Undo stops there instead of running on into the drawing (`swallowUndoRepeat`).
    emptied: std::cell::Cell<bool>,
}

impl UndoHooks {
    pub fn plug(&self, h: Rc<dyn UndoFirst>) {
        self.list.borrow_mut().push(h);
    }

    pub fn pending(&self) -> bool {
        self.list.borrow().iter().any(|h| h.pending())
    }

    /// Takes one half-made thing back. False when none was waiting, so the drawing's own last step is next.
    pub fn take_back(&self) -> bool {
        let hooks: Vec<Rc<dyn UndoFirst>> = self.list.borrow().clone();
        let did = hooks.iter().any(|h| h.pending() && h.take_back());
        if did {
            self.took.set(true);
        }
        did
    }

    /// A new press of Undo (not a repeat of a held one) lets Undo reach the drawing again.
    fn note_press(&self) {
        self.took.set(false);
        self.emptied.set(false);
    }

    /// Once a frame, after the tools have settled: did the last take-back empty the shape?
    pub fn after_frame(&self) {
        if self.took.get() && !self.pending() {
            self.took.set(false);
            self.emptied.set(true);
        }
    }

    /// Asked for each press of Undo. A new press lets it reach the drawing again; the repeats of a held one right after it took the last
    /// point are dropped, not sent on to the drawing (`noteKeyPress`, `swallowUndoRepeat`).
    pub fn swallow(&self, repeat: bool) -> bool {
        if repeat {
            return self.emptied.get();
        }
        self.note_press();
        false
    }
}

/// An open lasso or polygon (the Lasso and Polygon selection tools between clicks): Undo takes its last corner back. The tools'
/// state lives in the drawing tools, so `open` is updated each frame from there and the take-back goes in as the command that
/// Backspace is (`ToolCmd::Delete` takes the last corner back from an open lasso, and deletes only when none is open).
pub struct OpenLasso {
    pub open: Rc<std::cell::Cell<bool>>,
    pub cmds: Rc<RefCell<Vec<crate::app::draw::clip::ToolCmd>>>,
}

impl UndoFirst for OpenLasso {
    fn pending(&self) -> bool {
        self.open.get()
    }
    fn take_back(&self) -> bool {
        self.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::Delete);
        true
    }
}

/// Undo in the middle of a press (a stroke, a drag, a marquee) calls the press off before it reaches anything else.
pub struct PressInHand {
    pub pressing: Rc<std::cell::Cell<bool>>,
    pub cmds: Rc<RefCell<Vec<crate::app::draw::clip::ToolCmd>>>,
}

impl UndoFirst for PressInHand {
    fn pending(&self) -> bool {
        self.pressing.get()
    }
    fn take_back(&self) -> bool {
        self.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::CancelPress);
        self.pressing.set(false);
        true
    }
}

/// Undo puts floating pixels back (a paste not yet put down, or a selection being moved) before it reaches the drawing's own steps.
pub struct FloatingPixels {
    pub open: Rc<std::cell::Cell<bool>>,
    pub cmds: Rc<RefCell<Vec<crate::app::draw::clip::ToolCmd>>>,
}

impl UndoFirst for FloatingPixels {
    fn pending(&self) -> bool {
        self.open.get()
    }
    fn take_back(&self) -> bool {
        self.open.set(false);
        self.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::PutBackPixels);
        true
    }
}

/// "Undo Draw stroke": the command's words and the step it would take back.
pub fn undo_words(store: &Store) -> String {
    match store.undo_label() {
        Some(l) if !l.is_empty() => format!("Undo {l}"),
        _ => "Undo".into(),
    }
}

/// "Redo Draw stroke".
pub fn redo_words(store: &Store) -> String {
    match store.redo_label() {
        Some(l) if !l.is_empty() => format!("Redo {l}"),
        _ => "Redo".into(),
    }
}

/// Goes `by` steps from where you are (negative is back), in one go.
pub fn jump_by(store: &mut Store, by: i64) {
    let (done, undone) = store.history_list();
    if let Some(target) = target_by_offset(&build_rows(&done, &undone), by) {
        store.jump_to_step(target);
    }
}

pub const NOTHING_TO_UNDO: &str = "Nothing to undo yet. Make a change first.";
pub const NOTHING_TO_REDO: &str = "Nothing to redo yet. Undo something first.";
pub const FINISH_SHAPE_FIRST: &str = "Finish the shape you are drawing first, then Redo works again.";

/// Hands the four history commands to the shell's table.
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, hooks: &Rc<UndoHooks>) {
    // A key held down goes back again and again, one step each, so letting go stops where you want.
    let (run_st, run_hk, can_st, can_hk, label_st, label_hk, swallow_hk) = (store.clone(), hooks.clone(), store.clone(), hooks.clone(), store.clone(), hooks.clone(), hooks.clone());
    table.register(
        "edit.undo",
        Handler::new(move || {
            if run_hk.take_back() {
                return;
            }
            if let Ok(mut s) = run_st.try_borrow_mut() {
                s.undo();
            }
        })
        .enabled(move || can_hk.pending() || can_st.try_borrow().map(|s| s.can_undo()).unwrap_or(false))
        .reason(|| Some(NOTHING_TO_UNDO.to_string()))
        .label(move || if label_hk.pending() { None } else { label_st.try_borrow().ok().map(|s| undo_words(&s)) })
        .swallows_repeat(move |repeat| swallow_hk.swallow(repeat))
        .repeats(),
    );
    let (run_st, can_st, can_hk, label_st, reason_hk) = (store.clone(), store.clone(), hooks.clone(), store.clone(), hooks.clone());
    table.register(
        "edit.redo",
        Handler::new(move || {
            if let Ok(mut s) = run_st.try_borrow_mut() {
                s.redo();
            }
        })
        // Points taken back are not kept, so mid-shape Redo waits rather than putting a drawing step back under them.
        .enabled(move || !can_hk.pending() && can_st.try_borrow().map(|s| s.can_redo()).unwrap_or(false))
        .reason(move || Some(if reason_hk.pending() { FINISH_SHAPE_FIRST } else { NOTHING_TO_REDO }.to_string()))
        .label(move || label_st.try_borrow().ok().map(|s| redo_words(&s)))
        .repeats(),
    );
    for (id, by) in [("history.back", -BIG_JUMP), ("history.forward", BIG_JUMP)] {
        let (run_st, can_st) = (store.clone(), store.clone());
        table.register(
            id,
            Handler::new(move || {
                if let Ok(mut s) = run_st.try_borrow_mut() {
                    jump_by(&mut s, by);
                }
            })
            .enabled(move || can_st.try_borrow().map(|s| if by < 0 { s.can_undo() } else { s.can_redo() }).unwrap_or(false))
            .reason(move || Some(if by < 0 { NOTHING_TO_UNDO } else { NOTHING_TO_REDO }.to_string())),
        );
    }
}

pub mod animation_cmds;
pub mod audit;
pub mod curve_editor;
pub mod symbol_panel;
pub mod cmds;
pub mod numbers;
pub mod commands;
pub mod cue;
pub mod edge_card;
pub mod rotate_card;
pub mod tone_card;
pub mod offset_card;
pub mod stroke_line_card;
pub mod offset_path;
pub mod page_settings;
pub mod panels;
pub mod widgets;
pub mod state;
pub mod trim_panel;
pub mod repeat_ops;
pub mod repeat_panel;
pub mod repeat_tool;
pub mod saved;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_scenes;
#[cfg(test)]
mod tests_offset;
