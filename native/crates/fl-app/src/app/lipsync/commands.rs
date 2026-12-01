//! The `lipsync.*` commands (`src/lipsync/commands.tsx`). Their keys, labels and words come from the registry; this is what each one does.

use std::rc::Rc;

use super::LipSync;
use crate::app::shell::commands::{CommandTable, Handler};

pub fn register(table: &mut CommandTable, lip: &Rc<LipSync>) {
    let l = lip.clone();
    table.register("lipsync.auto", Handler::new(move || l.start(false)));
    let l = lip.clone();
    table.register("lipsync.autoWords", Handler::new(move || l.start(true)));
    let l = lip.clone();
    table.register("lipsync.nameFrames", Handler::new(move || super::dialogs::open_name_frames(&l)));
}
