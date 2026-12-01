//! The Particles commands (`src/particles/commands.ts`): one to add each preset, and Shuffle. Their labels, words and help come from the
//! registry; this is what each one does. Adding brings the Particles panel forward.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::choices::{AskOpts, Choices};
use fl_doc::store::Store;
use fl_particles::model::PARTICLE_PRESETS;

use super::ops::{self, Where};
use crate::app::ask::{Queue, ToastOpts};
use crate::app::dock::state::DockModel;
use crate::app::shell::commands::{CommandTable, Handler};

type Sto = Rc<RefCell<Store>>;

/// Adds an emitter from a preset: asks the first time where it goes when you are on a vector layer (its own layer is the usual answer).
pub fn add(store: &Sto, choices: &Choices, asks: &Queue, preset: &'static str) {
    let ask = store.try_borrow().map(|s| ops::asks_where(&s)).unwrap_or(false);
    let go = {
        let (store, choices, asks) = (store.clone(), choices.clone(), asks.clone());
        move |place: Where| {
            let Ok(mut s) = store.try_borrow_mut() else { return };
            if let Err(why) = ops::add_particles(&mut s, &choices, preset, None, ops::fresh_seed(99999.0), place) {
                asks.toast(why, ToastOpts::default());
            }
        }
    };
    if !ask {
        return go(Where::NewLayer);
    }
    let _ = choices.with_choice("particles.where", move |v| go(Where::of(&v)), &AskOpts::default());
}

pub fn register(table: &mut CommandTable, store: &Sto, choices: &Choices, asks: &Queue, dock: &Rc<RefCell<DockModel>>) {
    for p in PARTICLE_PRESETS.iter() {
        let (st, ch, q, dock, id) = (store.clone(), choices.clone(), asks.clone(), dock.clone(), p.id);
        table.register(
            &format!("particles.add.{id}"),
            Handler::new(move || {
                add(&st, &ch, &q, id);
                if let Ok(mut d) = dock.try_borrow_mut() {
                    d.show_panel("particles");
                }
            }),
        );
    }
    let (st, q) = (store.clone(), asks.clone());
    let st2 = store.clone();
    table.register(
        "particles.shuffle",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Err(why) = ops::shuffle_seed(&mut s, ops::fresh_seed(999999.0)) {
                q.toast(why, ToastOpts::default());
            }
        })
        .enabled(move || st2.try_borrow().map(|s| !ops::selected_particles(&s).is_empty()).unwrap_or(true)),
    );
}
