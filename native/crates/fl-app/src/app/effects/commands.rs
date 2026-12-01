//! The effect commands (`src/effects/commands.ts`): one to add each effect, one for every blend mode, and Reset blend and effects. They go on
//! the active layer and bring the Effects panel forward. Their labels, keys and words come from the registry; this is what each one does.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::doc::find_layer;
use fl_doc::effects::EFFECTS;
use fl_doc::jv::{list, s, s_or_empty};
use fl_doc::store::Store;
use fl_doc::tl::blend::{Target, BLEND_MODES};
use serde_json::Value;

use crate::app::dock::state::DockModel;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::timeline::edit::Hub;

type Sto = Rc<RefCell<Store>>;

/// The layer an effect command goes to: the active one, else the top one.
fn active(store: &Store) -> Option<&Value> {
    find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(store.doc()).last())
}

fn on(c: &Sto, f: impl Fn(&Store) -> bool + 'static) -> impl Fn() -> bool + 'static {
    let c = c.clone();
    move || c.try_borrow().map(|s| f(&s)).unwrap_or(true)
}

pub fn register(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>, dock: &Rc<RefCell<DockModel>>) {
    for e in EFFECTS {
        let (st, hub, dock, kind) = (store.clone(), hub.clone(), dock.clone(), e.kind);
        table.register(
            &format!("effects.add.{}", e.kind),
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let Some(id) = active(&s).map(|l| s_or_empty(l, "id").to_string()) else { return };
                hub.run(&mut s, |o| o.add_effect(Target::Layer(&id), kind));
                drop(s);
                if let Ok(mut d) = dock.try_borrow_mut() {
                    d.show_panel("effects");
                }
            })
            .enabled(on(store, |st| active(st).is_some())),
        );
    }
    for b in BLEND_MODES {
        let (st, hub, mode) = (store.clone(), hub.clone(), b.0);
        table.register(
            &format!("effects.blend.{}", b.0),
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let Some(id) = active(&s).map(|l| s_or_empty(l, "id").to_string()) else { return };
                hub.run(&mut s, |o| o.set_blend(Target::Layer(&id), mode));
            })
            .checked(on(store, move |st| active(st).is_some_and(|l| s_or_empty_blend(l) == mode))),
        );
    }
    let (st, hub) = (store.clone(), hub.clone());
    table.register(
        "effects.reset",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(id) = active(&s).map(|l| s_or_empty(l, "id").to_string()) else { return };
            hub.run(&mut s, |o| o.reset_look(Target::Layer(&id)));
        })
        .enabled(on(store, |st| active(st).is_some_and(|l| !list(l, "effects").is_empty() || s_or_empty_blend(l) != "normal"))),
    );
}

fn s_or_empty_blend(l: &Value) -> &str {
    match s(l, "blend") {
        Some(b) if !b.is_empty() => b,
        _ => "normal",
    }
}
