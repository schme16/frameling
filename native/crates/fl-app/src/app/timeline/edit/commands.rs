//! The timeline's and the layers' commands (`commands.ts`, `keyCommands.ts`, `offsetCommands.ts`, `frameClipCommands.ts`,
//! `clipSightCommands.ts`, `range.ts`, `effects/commands.ts`, the pair commands), registered in the shell's table with today's ids.
//! Their keys, labels and words come from the registry as they always did; this is what each one does.
//!
//! A handler runs between frames, so it may borrow the store and the panel. Whatever an answer to a question leaves to do goes
//! through the hub's jobs, which never touch the panel directly (see `Hub`).

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{f, has, list, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::edit::{Clash, Repeat};
use fl_doc::tl::convert::{say_converted, KeyConverter};
use fl_doc::tl::effects_edit::Node;
use fl_doc::tl::frame_clip::{self, frames_words, keys_words, FrameClip};
use fl_doc::tl::ops::{is_solo, Ops};
use fl_doc::tl::refs::cel_ref;
use fl_doc::tl::{clean_repeat_count, clip_direction_word, id_of};
use serde_json::Value;

use super::Hub;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::timeline::matters::{frame_scope_matters, hold_longer_matters, new_key_matters};
use crate::app::timeline::state::{EditKind, Editing};
use crate::app::timeline::TimelinePanel;

type Sto = Rc<RefCell<Store>>;
type Pan = Rc<RefCell<TimelinePanel>>;

fn clash_for(choice: &str) -> Clash {
    if choice == "cover" { Clash::Trim } else { Clash::Push }
}

/// The layer an edit goes to when none is named, as the commands see it (`active(s)`).
fn active(store: &Store) -> Option<&Value> {
    find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(store.doc()).last())
}

fn on(c: &Sto, f: impl Fn(&Store) -> bool + 'static) -> impl Fn() -> bool + 'static {
    let c = c.clone();
    move || c.try_borrow().map(|s| f(&s)).unwrap_or(true)
}

/// Registers every command here. `register` is the shell's table.
pub fn register(table: &mut CommandTable, store: &Sto, panel: &Pan, hubp: &Rc<Hub>) {
    super::motions::register(table, store, hubp);
    // A command with a plain run, an optional rule for when it is on and an optional tick.
    let mut add = |id: &str, h: Handler| table.register(id, h);
    let run_say = {
        let (st, hub) = (store.clone(), hubp.clone());
        move |f: Box<dyn Fn(&mut Ops) -> fl_doc::tl::ops::Outcome>| {
            if let Ok(mut s) = st.try_borrow_mut() {
                hub.run_say(&mut s, |ops| f(ops));
            }
        }
    };
    let run_say = Rc::new(run_say);

    // ---- keys and frames
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("timeline.newKey", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let layer_id = hub.ops(&mut s).current_layer_id();
            let (doc, ui) = (s.doc(), s.ui());
            // On an empty frame or a drawing with nothing in it, a copy is a blank page: nothing is asked.
            let matters = layer_id.as_deref().is_none_or(|id| new_key_matters(doc, id, ui.frame, &s.blobs));
            hub.ask("timeline.newKey", Some(matters), true, |store, hub, c| {
                hub.run_say(store, |ops| ops.new_blank_key(None, None, c == "copy"));
            });
            hub.run_pending(&mut s);
        }));
    }
    {
        let rs = run_say.clone();
        add("timeline.duplicateKey", Handler::new(move || rs(Box::new(|o| o.duplicate_key(None, None)))).enabled(on(store, |s| s.ui().selection.is_empty())));
    }
    {
        let rs = run_say.clone();
        add(
            "timeline.makeOwnDrawing",
            Handler::new(move || rs(Box::new(|o| o.make_own_drawing(None, None)))).enabled(on(store, |s| {
                let Some(l) = active(s) else { return false };
                cel_at(l, s.ui().frame).is_some_and(|i| fl_doc::shared_drawings::places_of(s.doc(), s_or_empty(&fl_doc::tl::cels_of(l)[i], "drawingId")) > 1)
            })),
        );
    }
    {
        let rs = run_say.clone();
        add("timeline.clearKey", Handler::new(move || rs(Box::new(|o| o.clear_key(None, None)))));
        let rs = run_say.clone();
        add("timeline.emptyFrame", Handler::new(move || rs(Box::new(|o| o.delete_key(None, None)))));
    }
    for (id, insert, other) in [("timeline.insertFrame", true, false), ("timeline.insertFrameOther", true, true), ("timeline.removeFrame", false, false), ("timeline.removeFrameOther", false, true)] {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        add(id, Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            // Two or more drawings picked on the timeline: a frame goes on (or comes off) each of them, nothing asked.
            let picked: Vec<String> = pan.try_borrow().map(|p| p.tl.keys.iter().filter(|r| r.starts_with("c:")).cloned().collect()).unwrap_or_default();
            if picked.len() > 1 {
                hub.run_say(&mut s, |ops| if insert { ops.insert_frame_picked(&picked) } else { ops.remove_frame_picked(&picked) });
                return;
            }
            // With one layer both answers do the same. Adding a frame is undone in a click, so it just happens and says so;
            // taking one off every layer can remove drawings from the others, so that one still stops and asks.
            let matters = frame_scope_matters(s.doc());
            hub.ask("timeline.frameScope", Some(matters), insert && !other, move |store, hub, scope| {
                let all = (scope == "all") != other;
                hub.run_say(store, |ops| match (insert, all) {
                    (true, true) => ops.insert_frame_all(None),
                    (true, false) => ops.insert_frame(None, None),
                    (false, true) => ops.remove_frame_all(None),
                    (false, false) => ops.remove_frame(None, None),
                });
            });
            hub.run_pending(&mut s);
        }));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("timeline.tidyEnd", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let o = hub.run(&mut s, |ops| ops.tidy_end());
            if !o.ok {
                hub.say("The end is already tidy: nothing empty to take off.");
            }
        }));
    }
    for n in 1..=4u32 {
        let (st, hub) = (store.clone(), hubp.clone());
        add(&format!("timeline.hold{n}"), Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let (layer_id, frame) = (hub.ops(&mut s).current_layer_id(), s.ui().frame);
            let doc = s.doc();
            let cel = layer_id.as_deref().and_then(|id| find_layer(doc, Some(id))).and_then(|l| cel_at(l, frame).map(|i| (l, i)));
            // Nothing after the drawing to run into: both answers give the same animation, so nothing is asked.
            let matters = cel.is_some_and(|(l, i)| {
                let c = &fl_doc::tl::cels_of(l)[i];
                hold_longer_matters(fl_doc::tl::cels_of(l), id_of(c), f(c, "start"), n as f64)
            });
            hub.ask("timeline.holdLonger", Some(matters), true, move |store, hub, c| {
                let clash = clash_for(c);
                hub.run_say(store, |ops| ops.set_exposure(n as f64, None, None, clash));
            });
            hub.run_pending(&mut s);
        }));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("timeline.addMarker", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let o = hub.run_say(&mut s, |ops| ops.add_marker(None, None));
            if let Some(id) = o.id {
                hub.open_name_box(Editing { kind: EditKind::Marker, id });
            }
        }));
    }
    for (id, dir) in [("timeline.clipForward", "forward"), ("timeline.clipBackward", "reverse"), ("timeline.clipBackAndForth", "pingpong"), ("timeline.clipBackAndForthEnd", "pingpong-reverse")] {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let (st2, pan2) = (store.clone(), panel.clone());
        add(id, Handler::new(move || {
            let Some(cid) = pan.try_borrow().ok().and_then(|p| p.tl.clip_id.clone()) else { return };
            if let Ok(mut s) = st.try_borrow_mut() {
                hub.run_say(&mut s, |ops| ops.set_clip_direction(&cid, dir));
            }
        })
        .enabled(move || picked_clip(&st2, &pan2).is_some())
        .checked({
            let (st3, pan3) = (store.clone(), panel.clone());
            move || picked_clip(&st3, &pan3).is_some_and(|c| clip_direction_word(&c) == dir)
        }));
    }
    for (id, repeat) in [("timeline.clipForever", None), ("timeline.clipOnce", Some(1.0))] {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let (st2, pan2) = (store.clone(), panel.clone());
        add(id, Handler::new(move || {
            let Some(cid) = pan.try_borrow().ok().and_then(|p| p.tl.clip_id.clone()) else { return };
            if let Ok(mut s) = st.try_borrow_mut() {
                hub.run_say(&mut s, |ops| ops.set_clip_repeat(&cid, repeat.map_or(Repeat::Forever, Repeat::Times)));
            }
        })
        .enabled(move || picked_clip(&st2, &pan2).is_some())
        .checked({
            let (st3, pan3) = (store.clone(), panel.clone());
            move || {
                picked_clip(&st3, &pan3).is_some_and(|c| {
                    let plays = if has(&c, "loop") { f64::INFINITY } else { c.get("repeat").and_then(Value::as_f64).and_then(clean_repeat_count).unwrap_or(1.0) };
                    plays == repeat.unwrap_or(f64::INFINITY)
                })
            }
        }));
    }
    {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let (st2, pan2) = (store.clone(), panel.clone());
        add("timeline.clipDuplicate", Handler::new(move || {
            let Some(cid) = pan.try_borrow().ok().and_then(|p| p.tl.clip_id.clone()) else { return };
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let before = list(s.doc(), "clips").iter().find(|c| id_of(c) == cid).map(|c| s_or_empty(c, "name").to_string());
            let o = hub.run_say(&mut s, |ops| ops.duplicate_clip(&cid));
            if let Some(made_id) = o.id.filter(|_| o.ok) {
                hub.pick_clip(Some(made_id.clone()));
                let made = list(s.doc(), "clips").iter().find(|c| id_of(c) == made_id).map(|c| s_or_empty(c, "name").to_string());
                if let Some(made) = made {
                    hub.say(&format!("Copied {} as {made}, after the last frame.", before.as_deref().unwrap_or("the clip")));
                }
            }
        })
        .enabled(move || picked_clip(&st2, &pan2).is_some()));
    }

    // ---- the play range
    for (id, is_in) in [("timeline.setIn", true), ("timeline.setOut", false)] {
        let (st, hub) = (store.clone(), hubp.clone());
        add(id, Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            hub.run(&mut s, |ops| if is_in { ops.set_in(None) } else { ops.set_out(None) });
            // A chosen clip would take over from the range, so picking a range lets go of it.
            if has(s.doc(), "inOut") {
                hub.pick_clip(None);
            }
        }));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("timeline.clearInOut", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if !hub.run(&mut s, |ops| ops.clear_in_out()) {
                hub.say("There is no play range to clear. Everything plays.");
            }
        })
        .enabled(on(store, |s| has(s.doc(), "inOut"))));
    }

    // ---- copy, cut and paste
    {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let (st2, pan2) = (store.clone(), panel.clone());
        add("timeline.copyKeys", Handler::new(move || {
            let refs = picked_refs(&pan);
            if let Ok(mut s) = st.try_borrow_mut() {
                copy_keys(&mut s, &hub, &refs);
            }
        })
        .enabled(move || can_copy(&st2, &pan2)));
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let (st2, pan2) = (store.clone(), panel.clone());
        add("timeline.cutKeys", Handler::new(move || {
            let refs = picked_refs(&pan);
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(made) = copy_keys(&mut s, &hub, &refs) else { return };
            let refs = fl_doc::tl::ops::cut_refs(s.doc(), &made);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            let out = hub.run(&mut s, |ops| ops.delete_keys(&r));
            match out {
                Ok(_) => hub.clear_picked_keys(),
                Err(why) if !why.is_empty() => hub.warn(&why),
                Err(_) => {}
            }
        })
        .enabled(move || can_copy(&st2, &pan2)));
    }
    for (id, in_place, at_end) in [("timeline.pasteKeys", false, false), ("timeline.pasteKeysAtEnd", false, true), ("timeline.pasteKeysInPlace", true, false)] {
        let (st, hub) = (store.clone(), hubp.clone());
        let hub2 = hubp.clone();
        add(id, Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                paste_keys(&mut s, &hub, in_place, at_end);
            }
        })
        .enabled(move || hub2.clip.borrow().is_some()));
    }

    // ---- picked keys
    {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let pan2 = panel.clone();
        add("timeline.deleteKeys", Handler::new(move || {
            let refs = picked_refs(&pan);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            let Ok(mut s) = st.try_borrow_mut() else { return };
            match hub.run(&mut s, |ops| ops.delete_keys(&r)) {
                Ok(_) => hub.clear_picked_keys(),
                Err(why) if !why.is_empty() => hub.say(&why),
                Err(_) => {}
            }
        })
        .enabled(move || !picked_refs(&pan2).is_empty()));
    }
    for (id, by) in [("timeline.keysLater", 1.0), ("timeline.keysEarlier", -1.0)] {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let pan2 = panel.clone();
        add(id, Handler::new(move || {
            let refs = picked_refs(&pan);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            let Ok(mut s) = st.try_borrow_mut() else { return };
            after_keys(&hub, hub.run(&mut s, |ops| ops.move_keys(&r, by, None)));
        })
        .enabled(move || !picked_refs(&pan2).is_empty()));
    }
    for (id, factor) in [("timeline.keysSpread", 2.0), ("timeline.keysSqueeze", 0.5)] {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let pan2 = panel.clone();
        add(id, Handler::new(move || {
            let refs = picked_refs(&pan);
            let r: Vec<&str> = refs.iter().map(String::as_str).collect();
            let Ok(mut s) = st.try_borrow_mut() else { return };
            after_keys(&hub, hub.run(&mut s, |ops| ops.scale_keys(&r, factor, None)));
        })
        .enabled(move || picked_refs(&pan2).len() > 1));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        let st2 = store.clone();
        add("timeline.soloLayer", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(id) = hub.ops(&mut s).current_layer_id() else { return };
            let mut mem = hub.solo.borrow_mut();
            hub.ops(&mut s).toggle_solo(&id, &mut mem);
        })
        .checked(move || st2.try_borrow().ok().is_some_and(|s| s.ui().active_layer_id.as_deref().is_some_and(|id| is_solo(s.doc(), id)))));
    }

    // ---- moving a drawing without redrawing it
    for (id, dx, dy) in [("timeline.offsetLeft", -1.0, 0.0), ("timeline.offsetRight", 1.0, 0.0), ("timeline.offsetUp", 0.0, -1.0), ("timeline.offsetDown", 0.0, 1.0)] {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        add(id, Handler::new(move || {
            let folder = pan.try_borrow().map(|p| p.tl.move_folder).unwrap_or(false);
            let Ok(mut s) = st.try_borrow_mut() else { return };
            hub.run_say(&mut s, |ops| if folder { ops.nudge_folder(dx, dy, None) } else { ops.nudge_picked(dx, dy) });
        }).repeats());
    }
    {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        let pan2 = panel.clone();
        add("timeline.offsetFolder", Handler::new(move || {
            let Ok(mut p) = pan.try_borrow_mut() else { return };
            let now = !p.tl.move_folder;
            if now {
                if let Ok(mut s) = st.try_borrow_mut() {
                    if hub.ops(&mut s).picked_folder_id().is_none() {
                        hub.say("This layer isn't in a folder yet, so there is no group to move. Put it in a folder first.");
                    }
                }
            }
            p.tl.move_folder = now;
        })
        .checked(move || pan2.try_borrow().map(|p| p.tl.move_folder).unwrap_or(false)));
    }
    {
        let (st, hub, pan) = (store.clone(), hubp.clone(), panel.clone());
        add("timeline.offsetReset", Handler::new(move || {
            let folder = pan.try_borrow().map(|p| p.tl.move_folder).unwrap_or(false);
            let Ok(mut s) = st.try_borrow_mut() else { return };
            hub.run_say(&mut s, |ops| if folder { ops.reset_folder_offset(None) } else { ops.reset_picked_offsets() });
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| fl_doc::pose::cel_offset_at(l, s.ui().frame).is_some()))));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        let st2 = store.clone();
        add("timeline.nameKey", Handler::new(move || {
            let Ok(s) = st.try_borrow() else { return };
            let here = active(&s).and_then(|l| cel_at(l, s.ui().frame).map(|i| id_of(&fl_doc::tl::cels_of(l)[i]).to_string()));
            match here {
                Some(id) => hub.open_name_box(Editing { kind: EditKind::Cel, id }),
                None => hub.say("There is no drawing on this frame. Press N to start one, then name it."),
            }
        })
        .enabled(move || st2.try_borrow().map(|s| active(&s).is_some_and(|l| cel_at(l, s.ui().frame).is_some())).unwrap_or(true)));
    }
    {
        let st = store.clone();
        add("timeline.onionBoards", Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui_with(|ui| {
                    let now = ui.onion.boards == Some(true);
                    ui.onion.boards = Some(!now);
                    if !now {
                        ui.onion.enabled = true;
                    }
                });
            }
        })
        .enabled(on(store, |s| !list(s.doc(), "artboards").is_empty()))
        .checked(on(store, |s| s.ui().onion.boards == Some(true))));
    }

    // ---- layers
    {
        let hub2 = hubp.clone();
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.addVector", Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                hub.run(&mut s, |ops| ops.add_vector_layer(None));
            }
        }));
        let st = store.clone();
        add("layers.addPixel", Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                hub2.run(&mut s, |ops| ops.add_raster_layer(None));
            }
        }));
    }
    {
        let rs = run_say.clone();
        add("layers.delete", Handler::new(move || rs(Box::new(|o| o.delete_picked()))).enabled(on(store, |s| fl_doc::doc::layers(s.doc()).len() > 1)));
        let rs = run_say.clone();
        add("layers.duplicate", Handler::new(move || rs(Box::new(|o| o.duplicate_picked()))));
        for (id, moving) in [("layers.copyToArtboard", false), ("layers.moveToArtboard", true)] {
            let (st, hub, st2) = (store.clone(), hubp.clone(), store.clone());
            add(id, Handler::new(move || super::to_board::send(&st, &hub, moving))
                .enabled(move || st2.try_borrow().map(|s| super::to_board::can(s.doc(), s.ui().active_layer_id.as_deref())).unwrap_or(true)));
        }
        let rs = run_say.clone();
        add("layers.up", Handler::new(move || rs(Box::new(|o| o.step_picked(true)))));
        let rs = run_say.clone();
        add("layers.down", Handler::new(move || rs(Box::new(|o| o.step_picked(false)))));
        let rs = run_say.clone();
        add("layers.toggleVisible", Handler::new(move || rs(Box::new(|o| o.toggle_picked_visible()))).checked(on(store, |s| active(s).is_some_and(|l| has(l, "visible")))));
        let rs = run_say.clone();
        add("layers.toggleLocked", Handler::new(move || rs(Box::new(|o| o.toggle_picked_locked()))).checked(on(store, |s| active(s).is_some_and(|l| has(l, "locked")))));
        let rs = run_say.clone();
        add("layers.toggleReference", Handler::new(move || rs(Box::new(|o| o.toggle_layer_reference(None)))).checked(on(store, |s| active(s).is_some_and(|l| has(l, "reference")))));
        let rs = run_say.clone();
        add(
            "layers.unpair",
            Handler::new(move || rs(Box::new(|o| o.unpair_layers(None)))).enabled(on(store, |s| active(s).is_some_and(|l| fl_doc::settle::pairs::pair_of(fl_doc::doc::layers(s.doc()), l).is_some()))),
        );
        // The other half of a layer, and going to the other kind.
        {
            let (st, hub) = (store.clone(), hubp.clone());
            add("layers.addHalf", Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { super::anywhere::add_half(&mut s, &hub) }).enabled(on(store, super::anywhere::can_add_half)));
            for word in ["pixel", "vector"] {
                let (st, hub) = (store.clone(), hubp.clone());
                add(&format!("layers.go.{word}"), Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { super::anywhere::go_to_side(&mut s, &hub, super::anywhere::side_of(word)) }));
            }
            let (st, hub) = (store.clone(), hubp.clone());
            add("layers.go.other", Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { super::anywhere::go_to_other(&mut s, &hub) }));
            // In-betweens.
            let (st, hub) = (store.clone(), hubp.clone());
            add("tween.make", Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { super::anywhere::make_tween_asking(&mut s, &hub, None, None) }).enabled(on(store, super::anywhere::can_make_tween)));
            let (st, hub) = (store.clone(), hubp.clone());
            add("tween.morph", Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { if super::anywhere::tween_here(&s) { super::anywhere::switch_to_morph(&mut s, &hub) } else { super::anywhere::make_tween(&mut s, &hub, None, None, fl_doc::tl::symbols_make::TweenKind::Shape); } }).enabled(on(store, super::anywhere::can_morph)));
        }
        let rs = run_say.clone();
        add(
            "layers.deletePair",
            Handler::new(move || rs(Box::new(|o| o.delete_pair(None))))
                .enabled(on(store, |s| active(s).is_some_and(|l| fl_doc::settle::pairs::pair_of(fl_doc::doc::layers(s.doc()), l).is_some()) && fl_doc::doc::layers(s.doc()).len() > 2)),
        );
    }

    // ---- the Layer window: name, see-through, blend and effects of the layer you are on
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.settings", Handler::new(move || {
            let Ok(s) = st.try_borrow() else { return };
            if let Some(id) = active(&s).map(|l| id_of(l).to_string()) {
                hub.open_layer_window(&id);
            }
        })
        .enabled(on(store, |s| active(s).is_some())));
    }

    // ---- clipping, masks and folders
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.clipToBelow", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some((id, clipped)) = active(&s).map(|l| (id_of(l).to_string(), has(l, "clipToBelow"))) else { return };
            if !clipped && fl_doc::doc::layers(s.doc()).first().is_some_and(|l| id_of(l) == id) {
                hub.say("This layer is at the bottom, so there is nothing under it to clip to.");
                return;
            }
            hub.run(&mut s, |ops| ops.set_clip(&id, !clipped));
        })
        .checked(on(store, |s| active(s).is_some_and(|l| has(l, "clipToBelow")))));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.useAsMask", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(l) = active(&s).cloned() else { return };
            let id = id_of(&l).to_string();
            if has(&l, "mask") {
                hub.run(&mut s, |ops| ops.set_mask(&id, None));
            } else if s_or_empty(&l, "folder").is_empty() && fl_doc::doc::layers(s.doc()).first().is_some_and(|x| id_of(x) == id) {
                hub.say("A mask shows the layers under it, and this one is at the bottom. Put a layer under it first.");
            } else if !s_or_empty(&l, "folder").is_empty() {
                hub.run(&mut s, |ops| ops.set_mask(&id, Some("show")));
            } else {
                hub.ask("effects.maskScope", None, false, move |store, hub, scope| {
                    hub.run(store, |ops| ops.use_as_mask(&id, scope == "all", "show"));
                });
                hub.run_pending(&mut s);
            }
        })
        .checked(on(store, |s| active(s).is_some_and(|l| has(l, "mask")))));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.addMask", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(l) = active(&s).cloned() else { return };
            let id = id_of(&l).to_string();
            if s_or_empty(&l, "kind") == "camera" {
                hub.say("The camera has nothing to mask. Pick a drawing layer.");
            } else if has(&l, "mask") {
                hub.say("This layer is a mask already. Paint on it, or pick the layer you want to mask.");
            } else {
                hub.ask("effects.maskStart", None, false, move |store, hub, mode| {
                    hub.run(store, |ops| ops.add_mask(&id, mode));
                });
                hub.run_pending(&mut s);
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| s_or_empty(l, "kind") != "camera" && !has(l, "mask")))));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.maskSwitch", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(l) = active(&s).cloned() else { return };
            match crate::app::timeline::layer_marks::mask_partner(s.doc(), id_of(&l)) {
                Some(other) => s.set_ui(UiPatch { active_layer_id: Some(Some(other)), ..Default::default() }),
                None => hub.say(if has(&l, "mask") { "This mask has no layer under it to switch to." } else { "No mask on this layer yet. Add one first." }),
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| crate::app::timeline::layer_marks::mask_partner(s.doc(), id_of(l)).is_some()))));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.maskOnOff", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some((id, vis, mask)) = active(&s).map(|l| (id_of(l).to_string(), has(l, "visible"), has(l, "mask"))) else { return };
            if mask {
                hub.run(&mut s, |ops| ops.set_mask_on(&id, !vis));
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| has(l, "mask"))))
        .checked(on(store, |s| active(s).is_some_and(|l| has(l, "mask") && has(l, "visible")))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.flipMask", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(id) = active(&s).filter(|l| has(l, "mask")).map(|l| id_of(l).to_string()) {
                hub.run(&mut s, |ops| ops.flip_mask(&id));
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| has(l, "mask")))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.removeMask", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(id) = active(&s).filter(|l| has(l, "mask")).map(|l| id_of(l).to_string()) {
                hub.run(&mut s, |ops| ops.set_mask(&id, None));
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| has(l, "mask")))));
    }
    {
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.newFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let picked = fl_doc::layer_picks::picked(s.doc(), s.ui());
            if !picked.is_empty() {
                hub.run(&mut s, |ops| ops.make_folder(&picked));
            }
        })
        .enabled(on(store, |s| active(s).is_some())));
        // Merging: Merge down takes the layer you draw on into the one below (or merges the picked layers, when several are), and Merge picked
        // layers merges the picked ones. Each says what it did, or why it can't.
        for (id, down) in [("layers.mergeDown", true), ("layers.merge", false)] {
            let (st, hub) = (store.clone(), hubp.clone());
            add(id, Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let picked = fl_doc::layer_picks::picked(s.doc(), s.ui());
                let (ids, down) = if picked.len() > 1 {
                    (picked, false)
                } else {
                    let Some(top) = active(&s).map(|l| id_of(l).to_string()) else { return };
                    match crate::app::layers::merge::below(s.doc(), &top) {
                        Some(under) if down => (vec![under, top], true),
                        _ => {
                            hub.say(if down { "There is no layer below this one to merge into." } else { "Pick two or more layers first: Ctrl or Shift and a click in the layer list." });
                            return;
                        }
                    }
                };
                match crate::app::layers::merge::plan(s.doc(), &ids, down) {
                    Ok(p) => {
                        let label = if down { "Merge down".to_string() } else { format!("Merge {} layers", p.layers.len()) };
                        if crate::app::layers::merge::merge(&mut s, &p, &label).is_some() {
                            hub.say(&crate::app::layers::merge::done_words(&p));
                        }
                    }
                    Err(why) => hub.say(&why),
                }
            })
            .enabled(on(store, move |s| {
                if fl_doc::layer_picks::several(s.doc(), s.ui()) {
                    return true;
                }
                down && active(s).is_some_and(|l| crate::app::layers::merge::below(s.doc(), id_of(l)).is_some())
            })));
        }
        let st = store.clone();
        add("layers.pickAll", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let all: Vec<String> = fl_doc::doc::layers(s.doc()).iter().map(|l| id_of(l).to_string()).collect();
            if all.len() > 1 {
                s.set_ui(fl_doc::store::UiPatch { layer_picks: Some(all), ..Default::default() });
            }
        }));
        let st = store.clone();
        add("layers.moveTogether", Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(fl_doc::store::UiPatch { tool: Some("transform".into()), selection: Some(Vec::new()), ..Default::default() });
            }
        })
        .enabled(on(store, |s| fl_doc::layer_picks::several(s.doc(), s.ui()))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.ungroupFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(f) = active(&s).and_then(|l| s_or_empty(l, "folder").to_string().into()).filter(|f: &String| !f.is_empty()) {
                hub.run(&mut s, |ops| ops.ungroup_folder(&f));
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| !s_or_empty(l, "folder").is_empty()))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.intoFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(id) = active(&s).map(|l| id_of(l).to_string()) {
                if !hub.run(&mut s, |ops| ops.nest_node(&Node::Layer(id))) {
                    hub.say("There is no folder next to this layer to put it in.");
                }
            }
        })
        .enabled(on(store, |s| active(s).is_some())));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.outOfFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(id) = active(&s).map(|l| id_of(l).to_string()) {
                hub.run(&mut s, |ops| ops.outdent_node(&Node::Layer(id)));
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| !s_or_empty(l, "folder").is_empty()))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.folderIntoFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(f) = active(&s).map(|l| s_or_empty(l, "folder").to_string()).filter(|f| !f.is_empty()) {
                if !hub.run(&mut s, |ops| ops.nest_node(&Node::Folder(f))) {
                    hub.say("There is no folder next to this one to put it in, or that would go too deep.");
                }
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| !s_or_empty(l, "folder").is_empty()))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.wrapFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(f) = active(&s).map(|l| s_or_empty(l, "folder").to_string()).filter(|f| !f.is_empty()) {
                hub.run(&mut s, |ops| ops.wrap_folder(&f));
            }
        })
        .enabled(on(store, |s| active(s).is_some_and(|l| !s_or_empty(l, "folder").is_empty()))));
        let (st, hub) = (store.clone(), hubp.clone());
        add("layers.folderOutOfFolder", Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            if let Some(f) = active(&s).map(|l| s_or_empty(l, "folder").to_string()).filter(|f| !f.is_empty()) {
                hub.run(&mut s, |ops| ops.outdent_node(&Node::Folder(f)));
            }
        })
        .enabled(on(store, |s| {
            active(s).and_then(|l| l.get("folder").and_then(Value::as_str)).is_some_and(|f| s.doc().get("folders").and_then(|fs| fs.get(f)).is_some_and(|x| !s_or_empty(x, "parent").is_empty()))
        })));
    }
}

fn picked_clip(st: &Sto, pan: &Pan) -> Option<Value> {
    let id = pan.try_borrow().ok()?.tl.clip_id.clone()?;
    list(st.try_borrow().ok()?.doc(), "clips").iter().find(|c| id_of(c) == id).cloned()
}

fn picked_refs(pan: &Pan) -> Vec<String> {
    pan.try_borrow().map(|p| p.tl.keys.iter().cloned().collect()).unwrap_or_default()
}

fn after_keys(hub: &Rc<Hub>, o: fl_doc::tl::ops::KeysOutcome) {
    match o {
        Ok(refs) => hub.pick_keys(refs, false),
        Err(why) if !why.is_empty() => hub.say(&why),
        Err(_) => {}
    }
}

fn can_copy(st: &Sto, pan: &Pan) -> bool {
    if !picked_refs(pan).is_empty() {
        return true;
    }
    st.try_borrow().map(|s| active(&s).is_some_and(|l| cel_at(l, s.ui().frame).is_some())).unwrap_or(true)
}

/// `copyKeys`: copies the keys (the picked ones, or the drawing at the playhead when none are picked).
pub fn copy_keys(store: &mut Store, hub: &Rc<Hub>, refs: &[String]) -> Option<FrameClip> {
    let mut cx = fl_doc::tl::Cx::default();
    let layer = active(store).map(|l| id_of(l).to_string());
    let (made, skipped) = match fl_doc::tl::ops::plan_copy(store.doc(), refs, layer.as_deref(), store.ui().frame, &mut cx) {
        Ok(r) => r,
        Err(why) => {
            hub.warn(&why);
            return None;
        }
    };
    // The copy of a pixel drawing holds its own bytes, so a paste still has them when the drawing is changed or cut away.
    for c in cx.copies.drain(..) {
        c.apply(&mut store.blobs);
    }
    *hub.clip.borrow_mut() = Some(made.clone());
    let (n, lay) = (made.items.len(), made.layers.len());
    let left_out = if skipped == 0 { String::new() } else { format!(" {} left out: only drawing keys are copied.", if skipped == 1 { "One picked key was".to_string() } else { format!("{skipped} picked keys were") }) };
    hub.say(&format!("Copied {}{} ({}). Click a frame and paste with Ctrl+V.{left_out}", keys_words(n), if lay > 1 { format!(" from {lay} layers") } else { String::new() }, frames_words(made.first, made.span)));
    Some(made)
}

/// `pasteKeys`: pastes with the first key on the playhead's frame of the active layer, or in place, where the keys were.
pub fn paste_keys(store: &mut Store, hub: &Rc<Hub>, in_place: bool, at_end: bool) {
    let Some(c) = hub.clip.borrow().clone() else {
        return hub.warn("There are no keys to paste yet. Copy some first: pick them and press Ctrl+C.");
    };
    let doc = store.doc().clone();
    let cur = hub.ops(store).current_layer_id();
    let (layers, at) = match fl_doc::tl::ops::plan_paste(&doc, &c, cur.as_deref(), store.ui().frame, in_place, at_end) {
        Ok(r) => r,
        Err(why) => return hub.warn(&why),
    };
    let go = {
        let (c, layers) = (c.clone(), layers.clone());
        move |store: &mut Store, hub: &Rc<Hub>, clash: Clash| {
            // Drawings go between vector and pixel layers, and between pixel sizes, as they are pasted.
            let (before, kinds, raster) = (store.doc().clone(), crate::app::draw::kinds::kinds(), super::convert::CpuRaster::new(&store.blobs));
            let mut conv = KeyConverter::new(&before, &kinds, &raster);
            let mut convert = |clip: &FrameClip, di: usize, from: &frame_clip::ClipLayer, to: &Value, block: &fl_doc::tl::pixels::Block| conv.convert(clip, di, from, to, block);
            let result = hub.run(store, |ops| ops.paste_keys_carrying(&c, &layers, at, clash, &mut convert));
            let notes = conv.notes;
            let Some(r) = result else { return };
            if r.made.is_empty() {
                return hub.warn("Nothing could be pasted there.");
            }
            store.set_ui(UiPatch { frame: Some(at), active_layer_id: Some(layers.first().cloned()), ..Default::default() });
            hub.pick_keys(r.made.iter().map(|(l, c)| cel_ref(l, c)).collect(), false);
            let left = if r.left == 0 { String::new() } else { format!(" {} couldn't be converted and was left out.", if r.left == 1 { "One key".to_string() } else { format!("{} keys", r.left) }) };
            let turned = say_converted(&r.converted, &notes);
            let words = format!("Pasted {} on {}.{}{left}", keys_words(r.made.len()), frames_words(at, c.span), if turned.is_empty() { String::new() } else { format!(" {turned}") });
            if r.left > 0 { hub.warn(&words) } else { hub.say(&words) }
        }
    };
    // In place means exactly there, over whatever is there now, so it never asks. After the last drawing there is nothing to land on.
    if in_place || at_end {
        go(store, hub, Clash::Trim);
        return;
    }
    let matters = frame_clip::lands_on_keys(&doc, &c, &layers, at);
    hub.ask("timeline.pasteOver", Some(matters), true, move |store, hub, v| go(store, hub, clash_for(v)));
    hub.run_pending(store);
}
