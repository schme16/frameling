//! The palette and menu commands for dashes, arrow heads and widths (`src/tools/lineStyle.ts`: `stroke.dash.*`, `stroke.arrow.*`,
//! `stroke.width.*`). They do what choosing the same thing in the shape options does: kept for the next shapes, and put on the picked ones.

use super::ToolState;
use crate::app::draw::clip::selected_shapes;
use crate::app::draw::restyle::StyleReq;
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::jv::s;
use fl_doc::store::Store;
use fl_geom::line_style::{DASH_KINDS, WIDTH_KINDS};
use std::cell::RefCell;
use std::rc::Rc;

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, state: &Rc<RefCell<ToolState>>) {
    for k in DASH_KINDS {
        let (st, st2) = (state.clone(), state.clone());
        let h = Handler::new(move || st.borrow_mut().choose_style(StyleReq::Dash(k.key().into()))).checked(move || st2.borrow().settings.line_dash == k.key());
        table.register(&format!("stroke.dash.{}", k.key()), h);
    }
    for k in WIDTH_KINDS {
        let (st, st2) = (state.clone(), state.clone());
        let h = Handler::new(move || st.borrow_mut().choose_style(StyleReq::Width(k.key().into()))).checked(move || st2.borrow().settings.line_width == k.key());
        table.register(&format!("stroke.width.{}", k.key()), h);
    }
    // An arrow head on the end or start of the picked lines, or off again when every one already has it.
    for (start, id) in [(false, "stroke.arrow.end"), (true, "stroke.arrow.start")] {
        let (st, store, st2) = (state.clone(), store.clone(), state.clone());
        let h = Handler::new(move || {
            let now = if start { st.borrow().settings.arrow_start.clone() } else { st.borrow().settings.arrow_end.clone() };
            let picked = store.try_borrow().map(|s| selected_shapes(&s)).unwrap_or_default();
            let key = if start { "arrowStart" } else { "arrowEnd" };
            let all_have = picked.iter().all(|v| s(v, "type") != Some("path") || v.get("stroke").is_none_or(|x| !fl_doc::jv::truthy(Some(x))) || x_has(v, key));
            let on = if picked.is_empty() { now == "none" } else { !all_have };
            st.borrow_mut().choose_style(StyleReq::Arrow { start, head: if on { "triangle".into() } else { "none".into() } });
        })
        .checked(move || {
            let b = st2.borrow();
            (if start { &b.settings.arrow_start } else { &b.settings.arrow_end }) != "none"
        });
        table.register(id, h);
    }
}

fn x_has(v: &serde_json::Value, key: &str) -> bool {
    v.get("stroke").and_then(|st| st.get(key)).is_some_and(|h| fl_doc::jv::truthy(Some(h)))
}
