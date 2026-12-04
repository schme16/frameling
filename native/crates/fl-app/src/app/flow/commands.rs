//! The `flow.*` commands (`src/flow/commands.ts`), in the shell's table with today's ids.

use std::rc::Rc;

use fl_doc::flow::FLOW_ANY;
use fl_doc::jv::{list, s_or_empty};

use super::Flow;
use crate::app::shell::commands::{CommandTable, Handler};

/// Registers the clip flow's commands. `show` opens the Clip flow panel.
pub fn register(table: &mut CommandTable, flow: &Rc<Flow>, show: Rc<dyn Fn()>) {
    let has_clips = {
        let fl = flow.clone();
        move || fl.ops.store.try_borrow().map(|s| !list(s.doc(), "clips").is_empty()).unwrap_or(true)
    };
    let (fl, sh) = (flow.clone(), show.clone());
    let _ = &fl;
    table.register("flow.open", Handler::new(move || sh()));
    let (fl, sh) = (flow.clone(), show.clone());
    let (fl2, hc) = (flow.clone(), has_clips);
    table.register(
        "flow.try",
        Handler::new(move || {
            if fl.trying().is_some() {
                fl.stop();
            } else if let Err(why) = fl.start() {
                fl.tried.borrow_mut().says.push(why);
            }
            let _ = &sh;
        })
        .enabled(hc)
        .checked(move || fl2.trying().is_some()),
    );
    for (id, kind) in [("flow.addToggle", "toggle"), ("flow.addNumber", "number")] {
        let (fl, sh) = (flow.clone(), show.clone());
        table.register(id, Handler::new(move || {
            fl.ops.add_input(kind);
            sh();
        }));
    }
    let (fl, sh) = (flow.clone(), show.clone());
    let fl2 = flow.clone();
    table.register(
        "flow.fromAny",
        Handler::new(move || {
            let id = fl.tl.borrow().tl.clip_id.clone();
            if let Some(id) = id {
                fl.ops.connect_clips(FLOW_ANY, &id);
            }
            sh();
        })
        .enabled(move || {
            let Some(id) = fl2.tl.try_borrow().ok().and_then(|t| t.tl.clip_id.clone()) else { return false };
            fl2.ops.store.try_borrow().map(|s| list(s.doc(), "clips").iter().any(|c| s_or_empty(c, "id") == id)).unwrap_or(false)
        }),
    );
}
