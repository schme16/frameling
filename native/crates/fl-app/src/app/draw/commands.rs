//! The drawing tools' commands, handed to the shell's table so the palette, the menus and the keys (B, P and E) run them one way
//! (`tools.brush`, `tools.pencil` and `tools.eraser` from `src/ui/dynamic.ts`, and `eraser.bit` from `src/tools/eraser.ts`). The
//! registry already lists them; this says the native app does them. Picking a tool sets the one field the tool rail sets too
//! (`ui.tool`), so the two agree.

use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::choices::Choices;
use fl_doc::store::{Store, UiPatch};
use std::cell::RefCell;
use std::rc::Rc;

/// The tools this wave draws with, as the registry knows them.
pub const TOOLS: &[&str] = &["brush", "pencil", "eraser"];

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, choices: &Choices) {
    for id in TOOLS {
        let (st, tool) = (store.clone(), id.to_string());
        let (st2, tool2) = (store.clone(), id.to_string());
        let h = Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(tool.clone()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == tool2).unwrap_or(false));
        table.register(&format!("tools.{id}"), h);
    }
    // "Eraser rubs out just the bit": on, the eraser cuts lines; off, it removes whole lines.
    let (c1, c2) = (choices.clone(), choices.clone());
    let h = Handler::new(move || {
        let next = if c1.current_choice("eraser.vectorWay").as_deref() == Some("whole") { "bit" } else { "whole" };
        c1.set_choice("eraser.vectorWay", Some(next));
    })
    .checked(move || c2.current_choice("eraser.vectorWay").as_deref() != Some("whole"));
    table.register("eraser.bit", h);
}
