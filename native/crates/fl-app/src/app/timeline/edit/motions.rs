//! One-click motions from the menus and the palette (`src/symbols/motion-ops.ts`): Make it bounce, wobble, float, pop in, shake and fade
//! in. The edit is `fl_doc::tl::motions`, held to today's; this is the saying and the one question: when the motion would run into the
//! next drawing on the layer, the first time it asks (`motion.room`) whether to make it quicker to fit or push the later drawings along.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::motions::{where_of, motion_fits, motion_problem, MotionId, Room, MOTION_IDS};
use serde_json::Value;

use super::Hub;
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};

type Sto = Rc<RefCell<Store>>;

/// Can a motion go on the active layer at the playhead (`canMotion`), for greying out the commands?
pub fn can_motion(store: &Store) -> bool {
    where_of(store, None, None).is_some_and(|w| motion_problem(store.doc(), &w).is_none())
}

/// A number as a person reads it: `2`, not `2.0`.
fn say_num(x: f64) -> String {
    if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x}") }
}

/// The toast after a motion went on (`run`).
pub fn made_words(id: MotionId, frames: f64, fps: f64, wrapped: bool) -> String {
    let secs = (frames / fps * 10.0).round() / 10.0;
    format!("{} \"{}\" ({} frames, {} s). Press play to see it. Every key is yours to change.", if wrapped { "Made it a symbol and added" } else { "Added" }, id.label().to_lowercase(), say_num(frames), say_num(secs))
}

fn run(store: &mut Store, hub: &Rc<Hub>, sto: &Sto, id: MotionId, room: Room) {
    let kinds = crate::app::draw::kinds::kinds();
    match hub.run(store, |ops| ops.make_motion(&kinds, id, None, None, room)) {
        Ok(made) => {
            let st = sto.clone();
            let action = Action::new("Play", move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui(UiPatch { playing: Some(true), ..Default::default() });
                }
            });
            let fps = store.doc().get("fps").and_then(Value::as_f64).unwrap_or(12.0);
            hub.asks.toast(&made_words(id, made.frames, fps, made.wrapped), ToastOpts { kind: Some(Kind::Success), action: Some(action), ..Default::default() });
        }
        Err(why) => {
            if !why.is_empty() {
                hub.warn(&why);
            }
        }
    }
}

/// `makeMotion`: adds a motion at the playhead. Asks once what to do if it runs into the next drawing.
pub fn make_motion(store: &mut Store, hub: &Rc<Hub>, sto: &Sto, id: MotionId) {
    let w = where_of(store, None, None);
    let Some(w) = w else { return hub.warn("Add a layer first, then draw something to move.") };
    if let Some(why) = motion_problem(store.doc(), &w) {
        return hub.warn(why);
    }
    if motion_fits(store.doc(), &w, id) {
        return run(store, hub, sto, id, Room::Squeeze);
    }
    let st = sto.clone();
    hub.ask("motion.room", None, false, move |store, hub, v| run(store, hub, &st, id, if v == "push" { Room::Push } else { Room::Squeeze }));
    hub.run_pending(store);
}

/// The six `motion.*` commands.
pub fn register(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>) {
    for id in MOTION_IDS {
        let (st, hub) = (store.clone(), hub.clone());
        let st2 = store.clone();
        table.register(
            &format!("motion.{}", id.id()),
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    make_motion(&mut s, &hub, &st, id)
                }
            })
            .enabled(move || st2.try_borrow().map(|s| can_motion(&s)).unwrap_or(true)),
        );
    }
}

/// `tween.remove` and the eight `tween.ease.*` (`src/symbols/commands.ts`): take in-betweens off, or pick how they speed up and slow down.
/// A change on a key with no in-betweens yet makes them first, the way the person likes for a plain drawing (`tween.plainDrawing`).
pub fn register_tween(table: &mut CommandTable, store: &Sto, hub: &Rc<Hub>) {
    let (st, hb, st2) = (store.clone(), hub.clone(), store.clone());
    table.register(
        "tween.remove",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                if let Err(why) = hb.run(&mut s, |ops| ops.remove_tween(None, None)) {
                    hb.warn(&why);
                }
            }
        })
        .enabled(move || st2.try_borrow().map(|s| super::anywhere::tween_here(&s)).unwrap_or(true)),
    );
    for p in fl_doc::ease::PRESETS.iter() {
        let (st, hb, st2) = (store.clone(), hub.clone(), store.clone());
        let id = p.id;
        table.register(
            &format!("tween.ease.{id}"),
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    let morph = hb.choices.current_choice("tween.plainDrawing").as_deref() == Some("morph");
                    let kinds = crate::app::draw::kinds::kinds();
                    if let Err(why) = hb.run(&mut s, |ops| ops.set_ease(&kinds, Value::String(id.to_string()), morph, None)) {
                        hb.warn(&why);
                    }
                }
            })
            .enabled(move || st2.try_borrow().map(|s| super::anywhere::tween_here(&s)).unwrap_or(true)),
        );
    }
}
