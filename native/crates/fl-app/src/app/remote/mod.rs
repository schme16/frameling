//! The remote door (`src/remotedoor/`, `src/main/remoteDoor.ts`): let another program on this computer drive Frameling, for testing and
//! automation. Off until you switch it on, and off again every time Frameling starts. A small web server on 127.0.0.1 only, a key every
//! request must bring, and the same list of commands a script may press. The rules are `rules.rs` and `handler.rs`, held to today's
//! (`goldens/remote`, `test/native/remote.gen.test.ts`).

pub mod door;
pub mod handler;
pub mod rules;
pub mod prefs_link;
pub mod script;
pub mod server;
pub mod ui;

#[cfg(test)]
mod tests;

use crate::app::shell::commands::{CommandTable, Handler};
use std::cell::Cell;
use std::rc::Rc;

/// Registers the remote door's commands. `running` is what the checked one asks.
pub fn register(table: &mut CommandTable, wants: &door::WantsHandle, running: &Rc<Cell<bool>>) {
    let (w, r) = (wants.clone(), running.clone());
    table.register("remote.toggle", Handler::new(move || w.borrow_mut().toggle = Some(!r.get())).checked({
        let r = running.clone();
        move || r.get()
    }));
    let w = wants.clone();
    table.register("remote.log", Handler::new(move || w.borrow_mut().window = true));
    let w = wants.clone();
    table.register("remote.settings", Handler::new(move || w.borrow_mut().window = true));
    let w = wants.clone();
    table.register("remote.copyKey", Handler::new(move || w.borrow_mut().copy_key = true));
    let (w, r) = (wants.clone(), running.clone());
    table.register("remote.copyAddress", Handler::new(move || w.borrow_mut().copy_address = true).enabled(move || r.get()).reason(|| Some("Switch the remote door on first (Edit > Scripts > Remote door).".to_string())));
    let w = wants.clone();
    table.register("remote.roll", Handler::new(move || w.borrow_mut().roll = true));
}
