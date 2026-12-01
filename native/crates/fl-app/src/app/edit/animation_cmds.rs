//! Add animation and Turn animation off (`src/animation/index.ts`): give a still picture frames, a timeline and playback, or tuck them away
//! again. Nothing is deleted when it goes off: the frames stay in the file. The edits are `fl_doc::animation`, held to today's; this is the
//! saying, with a way back.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::animation::{added_words, hidden_words, is_animated, ALREADY_ANIMATION, NO_ANIMATION_TO_TURN_OFF};
use fl_doc::store::Store;

use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::timeline::edit::Hub;

type Sto = Rc<RefCell<Store>>;

fn undo_action(sto: &Sto) -> Action {
    let st = sto.clone();
    Action::new("Undo", move || {
        if let Ok(mut s) = st.try_borrow_mut() {
            s.undo();
        }
    })
}

/// `animation.add` and `animation.remove`.
pub fn register(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>) {
    let (st, hb) = (store.clone(), hub.clone());
    let st2 = store.clone();
    table.register(
        "animation.add",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(added) = hb.run(&mut s, |ops| ops.add_animation()) {
                hb.asks.toast(&added_words(&added), ToastOpts { kind: Some(Kind::Success), action: Some(undo_action(&st)), ..Default::default() });
            }
        })
        .enabled(move || st2.try_borrow().map(|s| !is_animated(s.doc()) && s.nested_tag().is_none()).unwrap_or(true))
        .reason({
            let st = store.clone();
            move || {
                let s = st.try_borrow().ok()?;
                if is_animated(s.doc()) { Some(ALREADY_ANIMATION.to_string()) } else { s.nested_tag().map(|_| fl_doc::animation::FINISH_THE_TILE.to_string()) }
            }
        }),
    );
    let (st, hb) = (store.clone(), hub.clone());
    let st2 = store.clone();
    table.register(
        "animation.remove",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(hidden) = hb.run(&mut s, |ops| ops.hide_animation()) {
                hb.asks.toast(&hidden_words(&hidden), ToastOpts { action: Some(undo_action(&st)), ..Default::default() });
            }
        })
        .enabled(move || st2.try_borrow().map(|s| is_animated(s.doc()) && s.nested_tag().is_none()).unwrap_or(true))
        .reason({
            let st = store.clone();
            move || {
                let s = st.try_borrow().ok()?;
                if !is_animated(s.doc()) { Some(NO_ANIMATION_TO_TURN_OFF.to_string()) } else { s.nested_tag().map(|_| fl_doc::animation::FINISH_THE_TILE.to_string()) }
            }
        }),
    );
}
