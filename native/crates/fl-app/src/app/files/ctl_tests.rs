//! The file side's brain held to what it should do: saving, the question, putting work aside, finding it again.

use super::*;
use crate::app::files::new_doc::PRESETS;
use crate::app::files::templates;
use crate::app::shell::prefs::Prefs;
use serde_json::json;

/// A window-less app: an egui context, a shell, a store with a drawing, and the file side on its own folders.
struct Rig {
    ctx: egui::Context,
    shell: Shell,
    store: Rc<RefCell<Store>>,
    files: Files,
    dir: PathBuf,
}

fn rig(tag: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("fl-files-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = egui::Context::default();
    let mut shell = Shell::with_prefs(&ctx, Prefs::default(), false);
    let store = Rc::new(RefCell::new(Store::new(new_doc::new_doc(&NewDoc::default()))));
    let files = Files::with_dirs(&ctx, store.clone(), shell.prefs_win.choices.clone(), dir.join("config"), None, dir.join("Documents"));
    files.register(&mut shell);
    Rig { ctx, shell, store, files, dir }
}

impl Rig {
    /// One frame of the file side, the way the window runs it.
    fn frame(&mut self) -> Vec<HostAction> {
        self.ctx.begin_pass(egui::RawInput::default());
        let acts = self.files.frame(&mut self.shell);
        let mut more = self.files.show(&self.ctx, &mut self.shell);
        self.ctx.end_pass().textures_delta.clear();
        let mut all = acts;
        all.append(&mut more);
        all
    }

    /// Frames until nothing is in flight (the worker took a moment).
    fn settle(&mut self) -> Vec<HostAction> {
        let mut all = Vec::new();
        for _ in 0..2000 {
            all.extend(self.frame());
            // The question about undo steps in the file is answered the way the dialog's OK would.
            if let Some(a) = self.files.ask.take() {
                a.reply(Some(fl_doc::choices::Answer { value: "keep".into(), remember: false }));
            }
            if self.files.idle() && self.files.unsaved.is_none() && self.files.ask.is_none() {
                all.extend(self.frame());
                return all;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("the file side never settled");
    }

    fn edit(&self) {
        self.store.borrow_mut().update("Rename", |d| { d.set(&[], "name", json!("Cat walk")); }, Default::default());
        assert!(self.store.borrow().ui().dirty);
    }

    fn open_file(&mut self, name: &str) -> PathBuf {
        let path = self.dir.join(name);
        let (doc, blobs) = templates::all().iter().find(|t| t.id == "bouncing-ball").unwrap().make();
        let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let loaded = load_file(&std::fs::read(&path).unwrap()).unwrap();
        self.store.borrow_mut().load(loaded.doc, loaded.blobs, Some(path.to_string_lossy().into_owned()), loaded.history);
        path
    }
}

#[test]
fn save_writes_the_file_clears_the_dot_and_lists_it() {
    let mut r = rig("save");
    let path = r.open_file("walk.frameling");
    r.edit();
    let before = std::fs::read(&path).unwrap();
    r.files.push(Cmd::Save);
    r.settle();
    let after = std::fs::read(&path).unwrap();
    assert_ne!(before, after, "the file was written");
    assert!(!r.store.borrow().ui().dirty, "the unsaved mark is gone");
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), path.to_str());
    assert!(fl_format::load::load_file(&after).unwrap().doc["name"] == "Cat walk");
    assert_eq!(r.files.recent.list()[0].path, path.to_string_lossy());
    assert_eq!(r.files.title(), "walk - Frameling");
    assert!(!super::super::disk::temp_name(&path).exists());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_title_has_a_dot_while_there_is_unsaved_work() {
    let mut r = rig("title");
    r.frame();
    assert_eq!(r.files.title(), "Untitled - Frameling");
    r.edit();
    r.frame();
    assert_eq!(r.files.title(), "\u{25cf} Cat walk - Frameling");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn closing_with_unsaved_work_asks_and_cancel_keeps_everything() {
    let mut r = rig("cancel");
    r.edit();
    r.files.push(Cmd::Close);
    r.frame();
    assert!(r.files.unsaved.is_some(), "the question is up");
    let after = r.files.unsaved.take().unwrap().after.unwrap();
    let mut acts = Vec::new();
    r.files.answered(SaveChoice::Cancel, after, &mut r.shell, &mut acts);
    r.settle();
    assert!(r.store.borrow().ui().dirty, "nothing was thrown away");
    assert_eq!(r.store.borrow().doc()["name"], "Cat walk");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn dont_save_puts_the_work_aside_for_a_week_then_closes() {
    let mut r = rig("discard");
    r.edit();
    r.files.push(Cmd::Close);
    r.frame();
    let after = r.files.unsaved.take().unwrap().after.unwrap();
    let mut acts = Vec::new();
    r.files.answered(SaveChoice::Discard, after, &mut r.shell, &mut acts);
    r.settle();
    assert!(!r.store.borrow().ui().dirty, "the drawing was closed");
    assert_eq!(r.store.borrow().doc()["name"], "Untitled");
    assert!(matches!(r.files.modal, Modal::Sheet(_)), "back to the start screen");
    let kept = r.files.kept_copies();
    assert_eq!(kept.len(), 1, "the work waits in Recover unsaved work");
    assert_eq!(kept[0].k.name, "Cat walk");
    // And it opens again, as unsaved work with no file.
    let loaded = r.files.open_kept(&kept[0]).unwrap();
    assert_eq!(loaded.doc["name"], "Cat walk");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn closing_a_drawing_with_nothing_unsaved_just_closes() {
    let mut r = rig("clean");
    let path = r.open_file("a.frameling");
    r.files.push(Cmd::Close);
    r.settle();
    assert!(r.files.unsaved.is_none());
    assert_eq!(r.store.borrow().ui().file_path, None);
    assert_eq!(r.files.recent.list()[0].path, path.to_string_lossy(), "it waits in Open recent");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_new_drawing_from_a_card_asks_first_and_then_replaces_the_drawing() {
    let mut r = rig("new");
    r.edit();
    let (doc, blobs) = (new_doc::doc_from_preset(&PRESETS[1]), Blobs::new());
    let mut acts = Vec::new();
    r.files.guard(After::Make { doc, blobs, label: "square".into() }, &mut r.shell, &mut acts);
    assert!(r.files.unsaved.is_some() && r.store.borrow().doc()["name"] == "Cat walk");
    let after = r.files.unsaved.take().unwrap().after.unwrap();
    r.files.answered(SaveChoice::Discard, after, &mut r.shell, &mut acts);
    r.settle();
    assert_eq!(r.store.borrow().doc()["width"], 1080);
    assert!(!r.store.borrow().ui().dirty);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn work_left_by_a_crash_is_found_and_restores_as_unsaved() {
    let mut r = rig("crash");
    // A copy the last run left behind.
    let (doc, blobs) = templates::all().iter().find(|t| t.id == "blink").unwrap().make();
    let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
    let saves = Autosaves::new(r.dir.join("config").join("autosave"));
    saves.write(&bytes, &AutosaveMeta { name: "Blink".into(), file_path: None, doc_id: "d_blink".into() }, now_ms()).unwrap();
    let files = Files::with_dirs(&r.ctx, r.store.clone(), r.shell.prefs_win.choices.clone(), r.dir.join("config"), None, r.dir.join("Documents"));
    files.register(&mut r.shell);
    r.files = files;
    for _ in 0..500 {
        r.frame();
        if r.files.found.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(r.files.found.is_some(), "the copy was found");
    assert!(matches!(r.files.modal, Modal::Sheet(_)), "the start screen offers it");
    let mut acts = Vec::new();
    r.files.restore_found(&mut acts);
    assert_eq!(r.store.borrow().doc()["name"], "Blink");
    assert!(r.store.borrow().ui().dirty, "it comes back unsaved");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_autosave_copies_unsaved_work_on_its_interval() {
    let mut r = rig("auto");
    r.edit();
    // Time moves on past the interval, with the drawing still.
    for step in 0..3 {
        r.ctx.begin_pass(egui::RawInput { time: Some(100.0 + step as f64 * 61.0), ..Default::default() });
        let _ = r.files.frame(&mut r.shell);
        r.ctx.end_pass().textures_delta.clear();
        std::thread::sleep(Duration::from_millis(50));
    }
    r.settle();
    let saves = Autosaves::new(r.dir.join("config").join("autosave"));
    let found = saves.read().expect("a copy was kept aside");
    assert_eq!(found.meta.name, "Cat walk");
    assert!(load_file(&found.bytes).is_ok());
    // Saving the drawing for real clears the copy.
    r.open_file("x.frameling");
    r.edit();
    r.files.push(Cmd::Save);
    r.settle();
    assert!(saves.read().is_none());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_copy_with_steps_asks_with_the_real_sizes_and_says_what_history_would_have_added() {
    let mut r = rig("copy");
    r.open_file("walk.frameling");
    r.edit();
    let out = r.dir.join("sent");
    // SAFETY: the only test that answers the Save dialog through this folder.
    unsafe { std::env::set_var("FRAMELING_AUTOMATION_DIR", &out) };
    r.files.push(Cmd::SendCopy);
    let mut seen = None;
    for _ in 0..3000 {
        r.frame();
        if let Some(a) = r.files.ask.take() {
            seen = Some(a.def.clone());
            a.reply(Some(fl_doc::choices::Answer { value: "plain".into(), remember: false }));
        }
        if seen.is_some() && r.files.idle() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    r.frame();
    let def = seen.expect("the question was asked");
    let plain = def.options.iter().find(|o| o.value == "plain").unwrap().detail.clone().unwrap();
    let keep = def.options.iter().find(|o| o.value == "keep").unwrap().detail.clone().unwrap();
    assert!(plain.starts_with("The smallest file, ") && plain.contains(" KB") || plain.contains(" MB"), "{plain}");
    assert!(keep.contains(" instead of "), "{keep}");
    // The copy went where the dialog answered, without the steps, and the drawing's own file was left alone.
    let copy = std::fs::read_dir(&out).unwrap().next().expect("a copy was written").unwrap().path();
    let loaded = load_file(&std::fs::read(&copy).unwrap()).unwrap();
    assert!(loaded.history.is_none(), "a plain copy carries no steps");
    unsafe { std::env::remove_var("FRAMELING_AUTOMATION_DIR") };
    let _ = std::fs::remove_dir_all(&r.dir);
}

/// How soon the window looks again, by what is going on.
#[test]
fn the_window_looks_again_at_once_while_working_and_slowly_while_a_question_waits() {
    let wait = Duration::from_millis(100);
    // Nothing going on: only when something else wakes it. A save or copy under way: the next frame.
    assert_eq!(wake_for(true, false, false), Wake::Never);
    assert_eq!(wake_for(false, false, false), Wake::Now);
    // A question up with nobody having answered: a slow look.
    assert_eq!(wake_for(false, true, false), Wake::After(wait));
    // The search for lost work is still under way: every frame, question or not.
    assert_eq!(wake_for(true, false, true), Wake::Now);
    assert_eq!(wake_for(false, true, true), Wake::Now);
}

/// With the undo steps question up, the window is not asked to redraw every frame, and the answer wakes it and is taken up.
#[test]
fn a_waiting_question_does_not_keep_the_window_redrawing_and_its_answer_wakes_it() {
    let mut r = rig("waiting");
    r.open_file("steps.frameling");
    // Steps to ask about: an edit and another.
    r.edit();
    r.store.borrow_mut().update("Rename again", |d| { d.set(&[], "name", json!("Cat run")); }, Default::default());
    let asked: std::sync::Arc<std::sync::Mutex<Vec<Duration>>> = Default::default();
    let log = asked.clone();
    r.ctx.set_request_repaint_callback(move |i| log.lock().unwrap().push(i.delay));
    r.files.push(Cmd::Save);
    for _ in 0..50 {
        r.frame();
        if r.files.ask.is_some() {
            break;
        }
    }
    assert!(r.files.ask.is_some(), "the question is up");
    // Frames while it waits: the file side asks to be woken after 100 ms, never at once (the sheet's own fading in is its own business).
    for _ in 0..5 {
        r.frame();
        std::thread::sleep(Duration::from_millis(120));
    }
    asked.lock().unwrap().clear();
    for _ in 0..8 {
        r.ctx.begin_pass(egui::RawInput::default());
        r.files.frame(&mut r.shell);
        r.ctx.end_pass().textures_delta.clear();
    }
    let seen = asked.lock().unwrap().clone();
    // (A periodic check of the file's folder may ask once for a frame of its own; the question itself never does.)
    let at_once = seen.iter().filter(|d| **d < Duration::from_millis(100)).count();
    assert!(seen.len() >= 8 && at_once <= 1, "wake-ups while it waits: {seen:?}");
    // The answer wakes the window straight away.
    asked.lock().unwrap().clear();
    let a = r.files.ask.take().unwrap();
    a.reply(Some(fl_doc::choices::Answer { value: "keep".into(), remember: false }));
    assert!(asked.lock().unwrap().iter().any(|d| d.is_zero()), "the answer asked for a frame at once");
    // And the next frames take it up and the file is written with the steps.
    r.settle();
    let loaded = load_file(&std::fs::read(r.dir.join("steps.frameling")).unwrap()).unwrap();
    assert!(loaded.history.is_some(), "the answer was taken up: the file carries the steps");
    let _ = std::fs::remove_dir_all(&r.dir);
}
