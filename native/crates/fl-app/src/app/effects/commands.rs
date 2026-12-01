//! The effect commands (`src/effects/commands.ts`): one to add each effect, one for every blend mode, Reset blend and effects, and Take the
//! effects off the picked shapes. They go on the active layer (or, with shapes picked, on them: asked the first time, then remembered as
//! `effects.addTarget`) and bring the Effects panel forward. Their labels, keys and words come from the registry; this is what each one does.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::choices::{AskOpts, Gently};
use fl_doc::doc::find_layer;
use fl_doc::effects::EFFECTS;
use fl_doc::jv::{list, s, s_or_empty};
use fl_doc::store::Store;
use fl_doc::tl::blend::{Target, BLEND_MODES};
use serde_json::Value;

use super::shapes::{self, ShapeEdit};
use crate::app::ask::ToastOpts;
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
                // With shapes picked the effect could go on them or on the layer: asked the first time, then remembered.
                let (id, has_picked) = {
                    let Ok(s) = st.try_borrow() else { return };
                    let Some(id) = active(&s).map(|l| s_or_empty(l, "id").to_string()) else { return };
                    (id, !shapes::picked(&s).is_empty())
                };
                let go = {
                    let (st, hub, id) = (st.clone(), hub.clone(), id.clone());
                    move |on_layer: bool| {
                        let Ok(mut s) = st.try_borrow_mut() else { return };
                        if on_layer {
                            hub.run(&mut s, |o| o.add_effect(Target::Layer(&id), kind));
                        } else if let Err(why) = shapes::run(&mut s, &hub.choices, &ShapeEdit::Add(kind.to_string())) {
                            hub.asks.toast(why, ToastOpts::default());
                        }
                    }
                };
                if has_picked {
                    let _ = hub.choices.with_choice("effects.addTarget", move |v| go(v == "layer"), &AskOpts { matters: Some(true), gently: Some(Gently::Yes) });
                } else {
                    go(true);
                }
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
    let (st, hub2) = (store.clone(), hub.clone());
    table.register(
        "effects.reset",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(id) = active(&s).map(|l| s_or_empty(l, "id").to_string()) else { return };
            hub2.run(&mut s, |o| o.reset_look(Target::Layer(&id)));
        })
        .enabled(on(store, |st| active(st).is_some_and(|l| !list(l, "effects").is_empty() || s_or_empty_blend(l) != "normal"))),
    );
    let (st, hub, store2) = (store.clone(), hub.clone(), store.clone());
    table.register(
        "effects.shapesReset",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Err(why) = shapes::run(&mut s, &hub.choices, &ShapeEdit::Clear) {
                hub.asks.toast(why, ToastOpts::default());
            }
        })
        .enabled(on(&store2, shapes::picked_have_fx))
        .reason(|| Some("Pick a shape that has an effect first.".to_string())),
    );
}

fn s_or_empty_blend(l: &Value) -> &str {
    match s(l, "blend") {
        Some(b) if !b.is_empty() => b,
        _ => "normal",
    }
}
