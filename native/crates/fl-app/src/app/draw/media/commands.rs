//! The chalk and charcoal tool's commands (`src/dry/commands.ts`): one for each medium and each paper, so "vine" or "rough" finds them in
//! the palette. The registry already lists them; this says the native app does them. Picking a medium picks the tool too.

use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::tool_options::ToolState;
use fl_doc::store::{Store, UiPatch};
use fl_media::dry::{MEDIA, PAPERS};
use std::cell::RefCell;
use std::rc::Rc;

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, state: &Rc<RefCell<ToolState>>) {
    for m in MEDIA.iter() {
        let (st, ts, id) = (store.clone(), state.clone(), m.id);
        let (st2, ts2) = (store.clone(), state.clone());
        let h = Handler::new(move || {
            ts.borrow_mut().set_dry(|d| d.medium = id);
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(super::DRY_TOOL.to_string()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == super::DRY_TOOL).unwrap_or(false) && ts2.borrow().dry.medium == id);
        table.register(&format!("charcoal.medium.{}", m.name), h);
    }
    for p in PAPERS.iter() {
        let (ts, id) = (state.clone(), p.id);
        let ts2 = state.clone();
        let h = Handler::new(move || ts.borrow_mut().set_dry(|d| d.paper = id)).checked(move || ts2.borrow().dry.paper == id);
        table.register(&format!("charcoal.paper.{}", p.id.name()), h);
    }
}
