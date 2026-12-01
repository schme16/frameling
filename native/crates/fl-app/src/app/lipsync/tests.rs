//! Lip sync in the app, headless: the sound is read and listened to on its threads, the mouths go on the layer as one undo step, the
//! question comes up when there is a choice, and the panel's button changes one frame.

use std::cell::RefCell;
use std::io::Read;
use std::rc::Rc;

use fl_doc::store::UiPatch;
use serde_json::Value;

use super::dialogs::{clean_labels, Dialog};
use super::{samples_for, sound_frames, LipSync};
use crate::app::sound::tests::{pump, rig};

fn dock_model() -> Rc<RefCell<crate::app::dock::state::DockModel>> {
    use crate::app::dock::state::{DockModel, PanelMeta};
    let reg = crate::app::shell::data::load_registry();
    let metas: Vec<PanelMeta> = reg.all_panels().iter().map(|p| PanelMeta::from_def(p)).collect();
    let mut m = DockModel::from_saved(None, metas, crate::app::dock::model::IdGen::fixed(0));
    m.sync_panels();
    Rc::new(RefCell::new(m))
}

fn mouth_doc() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/audio/apply.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let g: Value = serde_json::from_str(&text).unwrap();
    g[0]["start"].clone()
}

fn fixture() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../test/lipsync/fixtures/moon-slt.wav")
}

fn setup() -> (Rc<RefCell<fl_doc::store::Store>>, Rc<crate::app::timeline::edit::Hub>, Rc<crate::app::sound::Sound>, Rc<LipSync>) {
    let (store, hub, sound) = rig(mouth_doc());
    let dock = dock_model();
    let lip = LipSync::new(&egui::Context::default(), store.clone(), hub.clone(), sound.clone(), dock);
    sound.import_path(&fixture(), 0.0);
    pump(&sound, &hub, &store, || store.borrow().doc().get("audio").is_some());
    let key = crate::app::sound::Sound::key_of(&store.borrow().doc()["audio"][0]).unwrap();
    pump(&sound, &hub, &store, || sound.bank.ready(&key).is_some());
    (store, hub, sound, lip)
}

#[test]
fn the_frames_a_sound_covers_and_the_samples_under_them() {
    assert_eq!(sound_frames(0.0, 2.0, 24.0, 48.0), (0.0, 48.0));
    assert_eq!(sound_frames(10.0, 2.0, 24.0, 48.0), (10.0, 38.0));
    assert_eq!(sound_frames(-12.0, 2.0, 24.0, 48.0), (0.0, 36.0));
    assert_eq!(sound_frames(60.0, 1.0, 24.0, 48.0), (60.0, 0.0));
    let mono: Vec<f32> = (0..1000).map(|i| i as f32).collect();
    assert_eq!(samples_for(&mono, 1000.0, -0.5, 1.0).len(), 500);
    assert_eq!(samples_for(&mono, 1000.0, 3.0, 24.0).len(), 1000);
}

#[test]
fn names_are_kept_without_trailing_blanks() {
    assert_eq!(clean_labels(&[" a ".into(), "b".into(), "".into(), "".into()]), Some(vec!["a".into(), "b".into()]));
    assert_eq!(clean_labels(&["".into(), "  ".into()]), None);
}

#[test]
fn auto_lip_sync_puts_mouths_on_the_layer_as_one_undo_step() {
    let (store, hub, sound, lip) = setup();
    lip.start(false);
    assert!(lip.dialog.borrow().is_none(), "one sound and one mouth: it does not ask");
    let before = store.borrow().doc()["layers"][1]["cels"].as_array().unwrap().len();
    let ctx = egui::Context::default();
    for _ in 0..500 {
        lip.frame();
        sound.frame(&ctx);
        if !lip.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let st = store.borrow();
    assert_eq!(st.undo_label(), Some("Lip sync \"moon-slt\""));
    let cels = st.doc()["layers"][1]["cels"].as_array().unwrap();
    assert!(cels.len() > before + 3, "{} keys", cels.len());
    let mut end = 0.0;
    for c in cels {
        assert!(c["start"].as_f64().unwrap() >= end, "keys stay in order");
        end = c["start"].as_f64().unwrap() + c["length"].as_f64().unwrap();
    }
    assert_eq!(st.ui().frame, 0.0);
    assert!(hub.asks.toasts().iter().any(|t| t.msg.starts_with("Lip sync done:") && t.action.is_some()));
    drop(st);
    store.borrow_mut().undo();
    assert_eq!(store.borrow().doc()["layers"][1]["cels"].as_array().unwrap().len(), before);
}

#[test]
fn the_question_comes_up_when_there_is_more_than_one_sound() {
    let (store, hub, sound, lip) = setup();
    sound.import_path(&fixture(), 0.0);
    pump(&sound, &hub, &store, || store.borrow().doc()["audio"].as_array().map_or(0, Vec::len) == 2);
    lip.start(false);
    match &*lip.dialog.borrow() {
        Some(Dialog::Picker(p)) => {
            assert_eq!(p.layer_id, "mouth");
            assert!(p.clip_id.starts_with("au"));
        }
        _ => panic!("it should ask"),
    }
}

#[test]
fn it_says_what_is_missing_instead_of_doing_nothing() {
    let (store, hub, _sound, lip) = {
        let (store, hub, sound) = rig(super::super::sound::tests::blank(12.0));
        let dock = dock_model();
        let lip = LipSync::new(&egui::Context::default(), store.clone(), hub.clone(), sound.clone(), dock);
        (store, hub, sound, lip)
    };
    lip.start(false);
    assert!(hub.asks.toasts().iter().any(|t| t.msg == "Add a sound first, then Frameling can match a mouth to it." && t.action.is_some()));
    // A sound but no mouth.
    let _ = store.borrow_mut().set_ui(UiPatch::default());
}
