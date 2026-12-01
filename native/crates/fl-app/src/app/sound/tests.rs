//! Sound in the app, with no speakers and no window: a sound comes in from a file, goes in the drawing as one undo step, is read for its
//! waveform, plays with the playhead on a clock that throws the sound away, and the commands act on the picked one.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use fl_audio::engine::{Running, SinkKind};
use fl_doc::store::{Store, UiPatch};
use serde_json::{json, Value};

use super::rows::{height, SOUND_H};
use super::Sound;
use crate::app::timeline::edit::Hub;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../test/lipsync/fixtures/moon-slt.wav")
}

pub(crate) fn blank(length: f64) -> Value {
    json!({"format": "frameling", "version": 5, "id": "d_t", "name": "T", "width": 320, "height": 200, "fps": 12, "length": length, "background": "#ffffff", "animated": true,
        "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []})
}

pub(crate) fn rig(doc: Value) -> (Rc<RefCell<Store>>, Rc<Hub>, Rc<Sound>) {
    let choices = fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None);
    for d in crate::app::shell::data::load_catalogue().1 {
        choices.register_choice(d);
    }
    let hub = Hub::new(choices, crate::app::ask::Queue::new(false));
    let store = Rc::new(RefCell::new(Store::new(doc)));
    let sound = Sound::with_sink(&egui::Context::default(), store.clone(), hub.clone(), SinkKind::Null);
    (store, hub, sound)
}

/// Runs frames until `done` says so (or a few seconds have gone).
pub(crate) fn pump(sound: &Sound, hub: &Rc<Hub>, store: &Rc<RefCell<Store>>, done: impl Fn() -> bool) {
    let ctx = egui::Context::default();
    for _ in 0..600 {
        sound.frame(&ctx);
        hub.run_pending(&mut store.borrow_mut());
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it did not finish");
}

#[test]
fn a_sound_file_comes_in_as_one_undo_step_and_is_read_for_its_waveform() {
    let (store, hub, sound) = rig(blank(12.0));
    hub.choices.set_choice("audio.longSound", Some("extend"));
    sound.import_path(&fixture(), 2.0);
    pump(&sound, &hub, &store, || store.borrow().doc().get("audio").is_some());
    let st = store.borrow();
    let clip = &st.doc()["audio"][0];
    assert_eq!(clip["name"], "moon-slt");
    assert_eq!(clip["start"], 2);
    assert_eq!(clip["mime"], "audio/wav");
    assert!((clip["duration"].as_f64().unwrap() - 1.93).abs() < 0.01);
    assert_eq!(st.undo_label(), Some("Add sound \"moon-slt\""));
    // 2 frames in, 1.93 s at 12 fps is 24 frames more: the animation grew to hold it.
    assert_eq!(st.doc()["length"], 26);
    let key = Sound::key_of(clip).unwrap();
    assert!(st.blobs.get(&key).is_some_and(|b| b.len() > 1000));
    assert!(sound.bank.ready(&key).is_some(), "the sound that was read is known by its clip too");
    assert_eq!(sound.picked.borrow().as_deref(), clip["id"].as_str());
    assert_eq!(height(st.doc()), SOUND_H);
}

#[test]
fn a_long_sound_can_leave_the_animation_as_it_is() {
    let (store, hub, sound) = rig(blank(12.0));
    hub.choices.set_choice("audio.longSound", Some("keep"));
    sound.import_path(&fixture(), 0.0);
    pump(&sound, &hub, &store, || store.borrow().doc().get("audio").is_some());
    assert_eq!(store.borrow().doc()["length"].as_f64(), Some(12.0));
}

#[test]
fn a_file_that_is_not_a_sound_says_so_and_changes_nothing() {
    let (store, hub, sound) = rig(blank(12.0));
    let bad = std::env::temp_dir().join(format!("not-a-sound-{}.wav", std::process::id()));
    std::fs::write(&bad, b"definitely not sound").unwrap();
    sound.import_path(&bad, 0.0);
    let ctx = egui::Context::default();
    for _ in 0..100 {
        sound.frame(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(store.borrow().doc().get("audio").is_none());
    assert!(hub.asks.toasts().iter().any(|t| t.msg.contains("couldn't be read as a sound")), "{:?}", hub.asks.toasts().iter().map(|t| t.msg.clone()).collect::<Vec<_>>());
    let _ = std::fs::remove_file(bad);
}

fn with_sound(start: f64) -> (Rc<RefCell<Store>>, Rc<Hub>, Rc<Sound>) {
    let (store, hub, sound) = rig(blank(40.0));
    sound.import_path(&fixture(), start);
    pump(&sound, &hub, &store, || store.borrow().doc().get("audio").is_some());
    let st = store.borrow();
    let key = Sound::key_of(&st.doc()["audio"][0]).unwrap();
    drop(st);
    pump(&sound, &hub, &store, || sound.bank.ready(&key).is_some());
    (store, hub, sound)
}

#[test]
fn playing_starts_the_sound_and_stopping_ends_it() {
    let (store, hub, sound) = with_sound(0.0);
    store.borrow_mut().set_ui(UiPatch { frame: Some(0.0), ..Default::default() });
    sound.frame(&egui::Context::default());
    assert_eq!(sound.voices(), 0, "nothing plays while paused and still");
    store.borrow_mut().set_ui(UiPatch { playing: Some(true), ..Default::default() });
    sound.frame(&egui::Context::default());
    assert_eq!(sound.voices(), 1);
    assert_eq!(sound.output(), Some(Running::Null));
    store.borrow_mut().set_ui(UiPatch { playing: Some(false), ..Default::default() });
    pump(&sound, &hub, &store, || sound.voices() == 0);
}

#[test]
fn scrubbing_plays_a_snippet_unless_it_is_turned_off() {
    let (store, hub, sound) = with_sound(0.0);
    let ctx = egui::Context::default();
    sound.frame(&ctx);
    store.borrow_mut().set_ui(UiPatch { frame: Some(6.0), ..Default::default() });
    sound.frame(&ctx);
    assert_eq!(sound.voices(), 1, "a short snippet at the playhead");
    pump(&sound, &hub, &store, || sound.voices() == 0);
    hub.choices.set_choice("audio.scrub", Some("off"));
    store.borrow_mut().set_ui(UiPatch { frame: Some(9.0), ..Default::default() });
    sound.frame(&ctx);
    assert_eq!(sound.voices(), 0);
}

#[test]
fn the_commands_act_on_the_picked_sound() {
    use crate::app::shell::commands::CommandTable;
    let (store, hub, sound) = with_sound(3.0);
    let mut table = CommandTable::with_builtins();
    super::commands::register(&mut table, &sound);
    let run = |id: &str| match table.get(id).unwrap_or_else(|| panic!("{id} is registered")) {
        crate::app::shell::commands::Action::Handler(h) => (h.run)(),
        _ => panic!("{id} is the shell's own"),
    };
    store.borrow_mut().set_ui(UiPatch { frame: Some(8.0), ..Default::default() });
    run("audio.startHere");
    assert_eq!(store.borrow().doc()["audio"][0]["start"], 8);
    run("audio.mute");
    assert_eq!(store.borrow().doc()["audio"][0]["muted"], true);
    run("audio.mute");
    assert!(store.borrow().doc()["audio"][0].get("muted").is_none());
    assert!(table.get("audio.scrub").is_some());
    run("audio.remove");
    assert!(store.borrow().doc().get("audio").is_none());
    assert!(hub.asks.toasts().iter().any(|t| t.msg.starts_with("Removed \"moon-slt\"")));
    store.borrow_mut().undo();
    assert!(store.borrow().doc().get("audio").is_some());
}
