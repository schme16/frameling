//! The `audio.*` commands (`src/audio/commands.ts`). Their keys, labels and words come from the registry; this is what each one does.

use std::rc::Rc;

use fl_audio::ops;
use fl_doc::store::Store;
use serde_json::Value;

use super::Sound;
use crate::app::shell::commands::{CommandTable, Handler};

fn has_sound(store: &Store) -> bool {
    store.doc().get("audio").and_then(Value::as_array).is_some_and(|a| !a.is_empty())
}

/// The sound the commands act on: the one picked in the timeline, else the first.
pub fn picked(sound: &Sound) -> Option<(String, String)> {
    let st = sound.store.try_borrow().ok()?;
    let p = sound.picked.borrow().clone();
    ops::picked_clip(st.doc(), p.as_deref()).map(|c| (c["id"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or("Sound").to_string()))
}

pub fn register(table: &mut CommandTable, sound: &Rc<Sound>) {
    let s = sound.clone();
    table.register("audio.import", Handler::new(move || s.import()));

    let on = |sound: &Rc<Sound>| {
        let st = sound.store.clone();
        move || st.try_borrow().map(|s| has_sound(&s)).unwrap_or(false)
    };

    let s = sound.clone();
    table.register(
        "audio.startHere",
        Handler::new(move || {
            let Some((id, _)) = picked(&s) else { return };
            if let Ok(mut st) = s.store.try_borrow_mut() {
                let at = st.ui().frame;
                ops::move_clip(&mut st, &id, at);
            }
        })
        .enabled(on(sound)),
    );

    let s = sound.clone();
    table.register(
        "audio.mute",
        Handler::new(move || {
            let Some((id, _)) = picked(&s) else { return };
            if let Ok(mut st) = s.store.try_borrow_mut() {
                let muted = ops::find_clip(st.doc(), &id).is_some_and(|(_, c)| c.get("muted").and_then(Value::as_bool) == Some(true));
                ops::set_muted(&mut st, &id, !muted);
            }
        })
        .enabled(on(sound)),
    );

    let s = sound.clone();
    table.register(
        "audio.remove",
        Handler::new(move || {
            let Some((id, name)) = picked(&s) else { return };
            if let Ok(mut st) = s.store.try_borrow_mut() {
                ops::remove_clip(&mut st, &id);
            }
            s.hub.say(&format!("Removed \"{name}\". Undo brings it back."));
        })
        .enabled(on(sound)),
    );

    let (s, s2) = (sound.clone(), sound.clone());
    table.register(
        "audio.scrub",
        Handler::new(move || {
            let now = s.hub.choices.current_choice("audio.scrub");
            s.hub.choices.set_choice("audio.scrub", Some(if now.as_deref() == Some("off") { "on" } else { "off" }));
        })
        .checked(move || s2.hub.choices.current_choice("audio.scrub").as_deref() != Some("off")),
    );
}
