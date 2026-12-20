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

    /// A file on disk made from an example, not opened.
    fn make_file(&self, name: &str, template: &str) -> PathBuf {
        let path = self.dir.join(name);
        let (doc, blobs) = templates::all().iter().find(|t| t.id == template).unwrap().make();
        let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// What opening a file does (the window reads it, then hands it over): a tab of its own.
    fn open_in_tab(&mut self, path: &std::path::Path) {
        let loaded = Box::new(load_file(&std::fs::read(path).unwrap()).unwrap());
        let mut acts = Vec::new();
        self.files.guard(After::Load { path: Some(path.to_string_lossy().into_owned()), loaded, dirty: false, recent: true, hint: None }, &mut self.shell, &mut acts);
        self.settle();
    }

    /// Like `open_in_tab` without waiting for the file side to settle (the caller is running the frames).
    fn open_in_tab_no_settle(&mut self, path: &std::path::Path) {
        let loaded = Box::new(load_file(&std::fs::read(path).unwrap()).unwrap());
        let mut acts = Vec::new();
        self.files.guard(After::Load { path: Some(path.to_string_lossy().into_owned()), loaded, dirty: false, recent: false, hint: None }, &mut self.shell, &mut acts);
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
fn a_new_drawing_from_a_card_gets_a_tab_and_asks_nothing() {
    let mut r = rig("new");
    r.edit();
    let (doc, blobs) = (new_doc::doc_from_preset(&PRESETS[1]), Blobs::new());
    let mut acts = Vec::new();
    r.files.guard(After::Make { doc, blobs, label: "square".into() }, &mut r.shell, &mut acts);
    assert!(r.files.unsaved.is_none(), "nothing is asked: the work stays in its own tab");
    r.settle();
    assert_eq!(r.store.borrow().doc()["width"], 1080);
    assert!(!r.store.borrow().ui().dirty);
    assert_eq!(r.files.tabs.len(), 2);
    let behind = &r.files.tabs.tabs[0];
    assert_eq!((behind.info.name.as_str(), behind.info.dirty), ("Cat walk", true));
    assert!(behind.parked.as_ref().is_some_and(|p| p.can_undo()), "its Undo went with it");
    assert_eq!(r.files.tabs.active, 1);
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

/// The folder holding the copy kept aside for the drawing in front.
fn slot_of(r: &Rig) -> Autosaves {
    let id = r.store.borrow().doc()["id"].as_str().unwrap().to_string();
    Autosaves::new(r.dir.join("config").join("autosave").join("tabs").join(super::super::recovery::kept_id(&id)))
}

fn tick_autosave(r: &mut Rig) {
    // Time moves on past the interval, with the drawing still.
    for step in 0..3 {
        r.ctx.begin_pass(egui::RawInput { time: Some(100.0 + step as f64 * 61.0 + r.files.last_tick), ..Default::default() });
        let _ = r.files.frame(&mut r.shell);
        r.ctx.end_pass().textures_delta.clear();
        std::thread::sleep(Duration::from_millis(50));
    }
    r.settle();
}

#[test]
fn the_autosave_copies_unsaved_work_on_its_interval() {
    let mut r = rig("auto");
    r.edit();
    tick_autosave(&mut r);
    let saves = slot_of(&r);
    let found = saves.read().expect("a copy was kept aside");
    assert_eq!(found.meta.name, "Cat walk");
    assert!(load_file(&found.bytes).is_ok());
    // Saving the drawing for real clears the copy.
    r.open_file("x.frameling");
    r.edit();
    tick_autosave(&mut r);
    let saves = slot_of(&r);
    assert!(saves.read().is_some());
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

// ---------------------------------------------------------------- tabs

#[test]
fn opening_a_file_gives_it_a_tab_and_the_drawing_you_were_on_stays_as_it_was() {
    let mut r = rig("tab-open");
    let a = r.make_file("a.frameling", "bouncing-ball");
    let b = r.make_file("b.frameling", "blink");
    r.open_in_tab(&a);
    assert_eq!(r.files.tabs.len(), 1, "the untouched blank page was reused, not kept as a tab");
    r.edit();
    r.edit();
    r.store.borrow_mut().set_ui(UiPatch { zoom: Some(2.5), frame: Some(3.0), ..Default::default() });
    r.open_in_tab(&b);
    assert_eq!(r.files.tabs.len(), 2);
    assert_eq!(r.files.tabs.active, 1);
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), b.to_str());
    assert!(r.files.unsaved.is_none(), "nothing was asked");
    // Back to the first: as it was left, with its unsaved changes and its Undo.
    r.files.push(Cmd::PrevTab);
    r.settle();
    let s = r.store.borrow();
    assert_eq!(s.ui().file_path.as_deref(), a.to_str());
    assert!(s.ui().dirty && s.can_undo());
    assert_eq!((s.ui().zoom, s.ui().frame), (2.5, 3.0));
    drop(s);
    assert_eq!(r.files.tabs.active, 0);
    assert!(r.files.tabs.tabs[1].parked.is_some());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_blank_untouched_page_is_replaced_but_a_touched_one_is_not() {
    let mut r = rig("tab-reuse");
    let a = r.make_file("a.frameling", "blink");
    r.open_in_tab(&a);
    assert_eq!(r.files.tabs.len(), 1);
    let mut r2 = rig("tab-reuse2");
    r2.edit();
    let a2 = r2.make_file("a.frameling", "blink");
    r2.open_in_tab(&a2);
    assert_eq!(r2.files.tabs.len(), 2);
    let _ = std::fs::remove_dir_all(&r.dir);
    let _ = std::fs::remove_dir_all(&r2.dir);
}

#[test]
fn a_file_that_is_already_open_is_switched_to_not_opened_twice() {
    let mut r = rig("tab-twice");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    r.open_in_tab(&b);
    assert_eq!(r.files.tabs.len(), 2);
    r.open_in_tab(&a);
    assert_eq!(r.files.tabs.len(), 2, "no third tab");
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), a.to_str());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn leaving_a_drawing_with_unsaved_work_keeps_a_copy_of_it_aside() {
    let mut r = rig("tab-copy");
    let a = r.make_file("a.frameling", "blink");
    r.open_in_tab(&a);
    r.edit();
    let slot = slot_of(&r);
    assert!(slot.read().is_none());
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.open_in_tab(&b);
    let kept = slot.read().expect("the copy was made when the drawing went behind");
    assert_eq!(kept.meta.name, "Cat walk");
    assert_eq!(kept.meta.file_path.as_deref(), a.to_str());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn ctrl_tab_goes_round_the_tabs() {
    let mut r = rig("tab-step");
    let names = ["a", "b", "c"].map(|n| r.make_file(&format!("{n}.frameling"), "blink"));
    // Make each its own drawing so each tab is a different one.
    for p in &names {
        r.open_in_tab(p);
    }
    assert_eq!((r.files.tabs.len(), r.files.tabs.active), (3, 2));
    r.files.push(Cmd::NextTab);
    r.settle();
    assert_eq!(r.files.tabs.active, 0, "after the last, the first");
    r.files.push(Cmd::PrevTab);
    r.settle();
    assert_eq!(r.files.tabs.active, 2, "back from the first, the last");
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), names[2].to_str());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn closing_a_tab_with_nothing_unsaved_brings_the_next_one_forward() {
    let mut r = rig("tab-close");
    let paths = ["a", "b", "c"].map(|n| r.make_file(&format!("{n}.frameling"), "blink"));
    for p in &paths {
        r.open_in_tab(p);
    }
    r.files.push(Cmd::PrevTab);
    r.settle();
    assert_eq!(r.files.tabs.active, 1);
    r.files.push(Cmd::Close);
    r.settle();
    assert_eq!(r.files.tabs.len(), 2);
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), paths[2].to_str(), "the one on its right came forward");
    assert!(matches!(r.files.modal, Modal::None), "and the start screen stays away");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn closing_the_last_tab_goes_back_to_the_start_screen() {
    let mut r = rig("tab-last");
    let a = r.make_file("a.frameling", "blink");
    r.open_in_tab(&a);
    r.files.push(Cmd::Close);
    r.settle();
    assert_eq!(r.files.tabs.len(), 1);
    assert_eq!(r.store.borrow().ui().file_path, None);
    assert!(matches!(r.files.modal, Modal::Sheet(_)));
    let _ = std::fs::remove_dir_all(&r.dir);
}

/// Two files open, the first changed (so it is unsaved and behind), the second in front.
fn two_tabs_first_unsaved(tag: &str) -> (Rig, PathBuf, PathBuf) {
    let mut r = rig(tag);
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    r.edit();
    r.open_in_tab(&b);
    (r, a, b)
}

#[test]
fn closing_a_tab_that_is_behind_and_unsaved_asks_about_that_one_and_cancel_keeps_it() {
    let (mut r, a, _b) = two_tabs_first_unsaved("tab-cancel");
    let id = r.files.tabs.tabs[0].id;
    r.files.tab_ops.push(super::tabs_impl::TabOp::Close(id));
    for _ in 0..20 {
        r.frame();
    }
    let q = r.files.unsaved.take().expect("the question is up, about the drawing that came forward");
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), a.to_str());
    let after = q.after.unwrap();
    let mut acts = Vec::new();
    r.files.answered(SaveChoice::Cancel, after, &mut r.shell, &mut acts);
    r.settle();
    assert_eq!(r.files.tabs.len(), 2, "nothing was closed");
    assert!(r.store.borrow().ui().dirty);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn closing_an_unsaved_tab_with_dont_save_puts_the_work_aside_and_closes_only_it() {
    let (mut r, _a, b) = two_tabs_first_unsaved("tab-discard");
    r.files.push(Cmd::PrevTab);
    r.settle();
    r.files.push(Cmd::Close);
    r.frame();
    let after = r.files.unsaved.take().expect("asked").after.unwrap();
    let mut acts = Vec::new();
    r.files.answered(SaveChoice::Discard, after, &mut r.shell, &mut acts);
    r.settle();
    assert_eq!(r.files.tabs.len(), 1);
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), b.to_str(), "the other drawing is in front, untouched");
    assert_eq!(r.files.kept_copies().len(), 1, "the work waits a week in Recover unsaved work");
    assert!(!r.dir.join("config/autosave/tabs").read_dir().map(|mut d| d.next().is_some()).unwrap_or(false), "and its own copy is gone");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn closing_an_unsaved_tab_with_save_writes_its_file_and_closes_it() {
    let (mut r, a, _b) = two_tabs_first_unsaved("tab-save");
    r.files.push(Cmd::PrevTab);
    r.settle();
    let before = std::fs::read(&a).unwrap();
    r.files.push(Cmd::Close);
    r.frame();
    let after = r.files.unsaved.take().expect("asked").after.unwrap();
    let mut acts = Vec::new();
    r.files.answered(SaveChoice::Save, after, &mut r.shell, &mut acts);
    r.settle();
    assert_ne!(std::fs::read(&a).unwrap(), before, "the file was written");
    assert_eq!(r.files.tabs.len(), 1);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_save_that_finishes_while_another_tab_is_in_front_marks_the_right_tab_saved() {
    let (mut r, a, _b) = two_tabs_first_unsaved("tab-late");
    r.files.push(Cmd::PrevTab);
    r.settle();
    r.files.push(Cmd::Save);
    for _ in 0..2000 {
        r.frame();
        if matches!(r.files.busy, Busy::Writing { .. }) {
            break;
        }
    }
    r.files.push(Cmd::NextTab);
    r.settle();
    assert_eq!(r.files.tabs.active, 1, "the other tab came forward while the file was written");
    let t = &r.files.tabs.tabs[0];
    assert_eq!(t.info.path.as_deref(), a.to_str());
    assert!(!t.info.dirty && !t.parked.as_ref().unwrap().dirty(), "and the one behind is marked saved");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn quitting_with_two_unsaved_drawings_asks_once_in_one_sheet() {
    let (mut r, a, b) = two_tabs_first_unsaved("tab-quit");
    r.edit();
    r.files.push(Cmd::Quit);
    r.frame();
    assert!(r.files.unsaved.is_none());
    let sheet = r.files.quit_sheet.as_mut().expect("one sheet for both");
    assert_eq!(sheet.rows.len(), 2);
    // Save the first, leave the second.
    sheet.rows[1].save = false;
    let list: Vec<(u64, bool)> = sheet.rows.iter().map(|x| (x.id, x.save)).collect();
    r.files.quit_sheet = None;
    r.files.quit_run = Some(list);
    let before = std::fs::read(&a).unwrap();
    let mut quit = false;
    for _ in 0..4000 {
        quit |= r.frame().iter().any(|a| matches!(a, HostAction::Quit));
        // The question about undo steps in the file is answered the way the dialog's OK would.
        if let Some(a) = r.files.ask.take() {
            a.reply(Some(fl_doc::choices::Answer { value: "keep".into(), remember: false }));
        }
        if quit {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(quit, "the window was told to close once both were dealt with");
    assert_ne!(std::fs::read(&a).unwrap(), before, "the first was saved");
    assert_eq!(r.files.kept_copies().len(), 1, "the second waits a week in Recover unsaved work");
    let _ = (b,);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn quitting_with_one_unsaved_drawing_in_front_asks_the_usual_question() {
    let mut r = rig("tab-quit1");
    r.edit();
    r.files.push(Cmd::Quit);
    r.frame();
    assert!(r.files.unsaved.is_some() && r.files.quit_sheet.is_none());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn quitting_with_nothing_unsaved_just_quits() {
    let mut r = rig("tab-quit0");
    let a = r.make_file("a.frameling", "blink");
    r.open_in_tab(&a);
    r.files.push(Cmd::Quit);
    let acts = r.frame();
    assert!(acts.iter().any(|a| matches!(a, HostAction::Quit)));
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn work_found_for_two_drawings_comes_back_each_in_its_own_tab() {
    let mut r = rig("tab-found");
    // The rig's own look for lost work clears slots it can't read yet, so let it finish before writing any.
    for _ in 0..500 {
        r.frame();
        if r.files.found_rx.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let auto = r.dir.join("config").join("autosave");
    for (i, id) in ["blink", "bouncing-ball"].iter().enumerate() {
        let (doc, blobs) = templates::all().iter().find(|t| t.id == *id).unwrap().make();
        let bytes = fl_format::save::save_file(&doc, &blobs, "t", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
        let slot = Autosaves::new(auto.join("tabs").join(format!("d_{i}")));
        slot.write(&bytes, &AutosaveMeta { name: format!("Copy {i}"), file_path: None, doc_id: format!("d_{i}") }, now_ms() - (i as f64) * 1000.0).unwrap();
    }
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
    assert_eq!(r.files.found_count(), 2, "a copy for each drawing was found");
    let mut acts = Vec::new();
    r.files.restore_found(&mut acts);
    assert_eq!(r.files.tabs.len(), 2);
    assert!(r.store.borrow().ui().dirty, "they come back unsaved");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_tabs_open_last_time_come_back_when_the_answer_is_to_reopen_them() {
    let mut r = rig("tab-reopen");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    let dir = r.dir.join("config").join("autosave");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("session.json"), session_json_for(&[&a, &b], Some(&a))).unwrap();
    r.shell.prefs_win.choices.set_choice("tabs.reopen", Some("reopen"));
    let files = Files::with_dirs(&r.ctx, r.store.clone(), r.shell.prefs_win.choices.clone(), r.dir.join("config"), None, r.dir.join("Documents"));
    files.register(&mut r.shell);
    r.files = files;
    r.files.start_reopen();
    for _ in 0..400 {
        for act in r.frame() {
            // The window reads the file it is asked for and hands it over.
            if let HostAction::Open(p) = act {
                r.open_in_tab_no_settle(&p);
            }
        }
        if r.files.tabs.len() == 2 && !r.files.reopen.active() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    r.settle();
    assert_eq!(r.files.tabs.len(), 2);
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), a.to_str(), "the one that was in front is in front again");
    let _ = std::fs::remove_dir_all(&r.dir);
}

/// Runs frames, handing over each file the window is asked for; the ones named in `bad` would not open. Returns the order asked and what was told.
fn run_queue(r: &mut Rig, bad: &[&PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    let (mut asked, mut told) = (Vec::new(), Vec::new());
    let t0 = std::time::Instant::now();
    while r.files.reopen.active() {
        assert!(t0.elapsed().as_secs() < 10, "the queue never finished");
        for act in r.frame() {
            match act {
                HostAction::Open(p) if bad.contains(&&p) => {
                    asked.push(p.clone());
                    assert!(r.files.would_not_open(&p, "It is not a drawing."));
                }
                HostAction::Open(p) => {
                    asked.push(p.clone());
                    r.open_in_tab_no_settle(&p);
                }
                HostAction::Tell(t) => told.push(t),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    r.settle();
    (asked, told)
}

#[test]
fn one_of_several_dropped_files_that_will_not_open_does_not_hold_up_the_next() {
    let mut r = rig("drop-several-bad");
    let a = r.make_file("a.frameling", "blink");
    let bad = r.dir.join("broken.frameling");
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.files.open_several([&a, &bad, &b].iter().map(|p| p.to_string_lossy().into_owned()).collect());
    let (asked, told) = run_queue(&mut r, &[&bad]);
    assert_eq!(asked, [a, bad, b.clone()]);
    assert_eq!(r.files.tabs.len(), 2);
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), b.to_str(), "the last one is in front");
    assert_eq!(told, ["broken.frameling did not open. It is not a drawing."]);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_next_file_waits_while_one_is_still_being_read() {
    let mut r = rig("drop-several-slow");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.files.open_several([&a, &b].iter().map(|p| p.to_string_lossy().into_owned()).collect());
    let asks = |acts: Vec<HostAction>| acts.into_iter().filter(|a| matches!(a, HostAction::Open(_))).count();
    assert_eq!(asks(r.frame()), 1);
    r.files.reading = true;
    let at = |r: &mut Rig, time: f64| {
        r.ctx.begin_pass(egui::RawInput { time: Some(time), ..Default::default() });
        let acts = r.files.frame(&mut r.shell);
        r.ctx.end_pass().textures_delta.clear();
        acts
    };
    // Two minutes of reading: nothing else is asked for, and the wait for its tab starts only when the reading is over.
    for t in [30.0, 60.0, 120.0] {
        assert_eq!(asks(at(&mut r, t)), 0);
    }
    r.files.reading = false;
    assert_eq!(asks(at(&mut r, 121.0)), 0);
    assert!(!r.files.would_not_open(&b, "x"), "only the file being waited for counts");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn files_dropped_while_the_reopen_question_is_up_open_even_when_the_answer_is_start_fresh() {
    let mut r = rig("drop-fresh");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    let c = r.make_file("c.frameling", "blink");
    let dir = r.dir.join("config").join("autosave");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("session.json"), session_json_for(&[&a, &b], Some(&a))).unwrap();
    r.shell.prefs_win.choices.set_choice("tabs.reopen", Some("fresh"));
    r.files.start_reopen();
    r.files.open_several(vec![c.to_string_lossy().into_owned()]);
    let (asked, told) = run_queue(&mut r, &[]);
    assert_eq!(asked, [c]);
    assert!(told.is_empty());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn several_that_would_not_open_are_named_together() {
    let f = |n: &[&str]| super::tabs_impl::failed_words(&n.iter().map(|n| (n.to_string(), "Why.".to_string())).collect::<Vec<_>>());
    assert_eq!(f(&[]), None);
    assert_eq!(f(&["a"]).unwrap(), "a did not open. Why.");
    assert_eq!(f(&["a", "b", "c"]).unwrap(), "a, b and c did not open.");
    assert_eq!(f(&["a", "b", "c", "d"]).unwrap(), "a and 3 others did not open.");
}

#[test]
fn the_answer_to_start_fresh_leaves_the_start_screen_alone() {
    let mut r = rig("tab-fresh");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    let dir = r.dir.join("config").join("autosave");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("session.json"), session_json_for(&[&a, &b], None)).unwrap();
    r.shell.prefs_win.choices.set_choice("tabs.reopen", Some("fresh"));
    let files = Files::with_dirs(&r.ctx, r.store.clone(), r.shell.prefs_win.choices.clone(), r.dir.join("config"), None, r.dir.join("Documents"));
    files.register(&mut r.shell);
    r.files = files;
    r.files.start_reopen();
    for _ in 0..20 {
        assert!(!r.frame().iter().any(|a| matches!(a, HostAction::Open(_))));
    }
    assert_eq!(r.files.tabs.len(), 1);
    let _ = std::fs::remove_dir_all(&r.dir);
}

fn session_json_for(paths: &[&PathBuf], front: Option<&PathBuf>) -> String {
    let list: Vec<(Option<String>, String)> = paths.iter().map(|p| (Some(p.to_string_lossy().into_owned()), String::new())).collect();
    super::tabs_impl::session_json(&list, front.and_then(|p| p.to_str()))
}

#[test]
fn the_session_note_follows_the_tabs() {
    let mut r = rig("tab-session");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    r.open_in_tab(&b);
    r.frame();
    let note = super::tabs_impl::read_session(&r.dir.join("config/autosave/session.json")).unwrap();
    assert_eq!(note.0, vec![a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()]);
    assert_eq!(note.1.as_deref(), b.to_str());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn many_tabs_say_so_once() {
    let mut r = rig("tab-many");
    let mut said = 0;
    for i in 0..11 {
        let p = r.make_file(&format!("f{i}.frameling"), "blink");
        let loaded = Box::new(load_file(&std::fs::read(&p).unwrap()).unwrap());
        let mut acts = Vec::new();
        // Each is told apart by its own path.
        r.files.guard(After::Load { path: Some(p.to_string_lossy().into_owned()), loaded, dirty: false, recent: false, hint: None }, &mut r.shell, &mut acts);
        for a in r.settle() {
            if matches!(a, HostAction::Hint(h) if h.starts_with("Lots of drawings")) {
                said += 1;
            }
        }
    }
    assert_eq!(r.files.tabs.len(), 11);
    assert_eq!(said, 1);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_layer_sent_to_the_other_drawing_lands_there_and_you_go_with_it_or_stay() {
    let mut r = rig("tab-send");
    let a = r.make_file("a.frameling", "blink");
    let b = r.make_file("b.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    r.open_in_tab(&b);
    let names = |r: &Rig| fl_doc::doc::layers(r.store.borrow().doc()).iter().map(|l| fl_doc::jv::s_or_empty(l, "name").to_string()).collect::<Vec<_>>();
    let (from, before) = {
        let s = r.store.borrow();
        let l = fl_doc::doc::layers(s.doc()).last().unwrap().clone();
        (fl_doc::jv::s_or_empty(&l, "name").to_string(), ())
    };
    let _ = before;
    let in_a = {
        r.files.push(Cmd::PrevTab);
        r.settle();
        names(&r)
    };
    r.files.push(Cmd::NextTab);
    r.settle();
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), b.to_str());
    r.files.push(Cmd::SendLayers);
    let said = r.settle();
    // There is one other drawing, so it went there without asking which, and you went with it.
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), a.to_str());
    let now = names(&r);
    assert_eq!(now.len(), in_a.len() + 1);
    assert!(now.contains(&from), "{now:?} has {from}");
    assert!(said.iter().any(|h| matches!(h, HostAction::Hint(w) if w.starts_with("Brought in the layer"))), "{:?}", hints(&said));
    // Asked to stay: it goes in, and you're back where you were.
    r.shell.prefs_win.choices.set_choice("tabs.afterSend", Some("stay"));
    r.files.push(Cmd::NextTab);
    r.settle();
    r.files.push(Cmd::SendLayers);
    r.settle();
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), b.to_str());
    r.files.push(Cmd::PrevTab);
    r.settle();
    assert_eq!(names(&r).len(), in_a.len() + 2);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn with_no_other_drawing_open_sending_says_so() {
    let mut r = rig("tab-send-none");
    r.files.push(Cmd::SendLayers);
    let said = r.settle();
    assert!(said.iter().any(|h| matches!(h, HostAction::Hint(w) if w.starts_with("There's no other drawing open"))), "{:?}", hints(&said));
}

fn hints(acts: &[HostAction]) -> Vec<String> {
    acts.iter().filter_map(|a| if let HostAction::Hint(w) = a { Some(w.clone()) } else { None }).collect()
}

#[test]
fn a_layer_let_go_on_the_plus_asks_and_then_starts_a_new_drawing_with_it() {
    let mut r = rig("tab-start");
    let a = r.make_file("a.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    let (layer, width, fps) = {
        let s = r.store.borrow();
        let l = fl_doc::doc::layers(s.doc()).last().unwrap().clone();
        (l, s.doc()["width"].clone(), s.doc()["fps"].clone())
    };
    let pick = || send_impl::Pick::Layers(vec![fl_doc::jv::s_or_empty(&layer, "id").to_string()]);
    let tabs = r.files.tabs.len();

    // Never mind: nothing happens.
    send_impl::drop_on_tab(&r.files.ctx, send_impl::NEW_TAB, pick());
    r.files.choices.set_choice("tabs.dropNew", Some("cancel"));
    r.settle();
    assert_eq!(r.files.tabs.len(), tabs);
    assert_eq!(r.store.borrow().ui().file_path.as_deref(), a.to_str());

    send_impl::drop_on_tab(&r.files.ctx, send_impl::NEW_TAB, pick());
    r.files.choices.set_choice("tabs.dropNew", Some("make"));
    r.settle();
    assert_eq!(r.files.tabs.len(), tabs + 1);
    let s = r.store.borrow();
    let ls = fl_doc::doc::layers(s.doc());
    assert_eq!(ls.len(), 1);
    assert_eq!(ls[0]["name"], layer["name"]);
    assert_eq!((&s.doc()["width"], &s.doc()["fps"]), (&width, &fps));
    assert!(s.ui().dirty && s.ui().file_path.is_none(), "unsaved, so closing it asks");
    drop(s);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn an_artboard_or_shapes_let_go_on_the_plus_start_a_new_drawing_too() {
    let mut r = rig("tab-start-more");
    let a = r.make_file("a.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    r.files.choices.set_choice("tabs.dropNew", Some("make"));
    let all = fl_doc::doc::layers(r.store.borrow().doc()).len();
    let tabs = r.files.tabs.len();
    send_impl::drop_on_tab(&r.files.ctx, send_impl::NEW_TAB, send_impl::Pick::Board(String::new()));
    r.settle();
    assert_eq!(r.files.tabs.len(), tabs + 1);
    assert_eq!(fl_doc::doc::layers(r.store.borrow().doc()).len(), all, "the whole artboard");

    let shape = {
        let s = r.store.borrow();
        let d = s.doc();
        fl_doc::doc::layers(d).iter().find_map(|l| {
            let dr = fl_format::packed::drawing_cloned(d, l["cels"][0]["drawingId"].as_str()?)?;
            Some((l["id"].as_str()?.to_string(), dr["shapes"][0]["id"].as_str()?.to_string()))
        }).expect("a shape on the first frame")
    };
    r.store.borrow_mut().set_ui(UiPatch { active_layer_id: Some(Some(shape.0)), frame: Some(0.0), selection: Some(vec![shape.1]), ..Default::default() });
    send_impl::drop_on_tab(&r.files.ctx, send_impl::NEW_TAB, send_impl::Pick::Shapes);
    r.settle();
    assert_eq!(r.files.tabs.len(), tabs + 2);
    assert_eq!(fl_doc::doc::layers(r.store.borrow().doc()).len(), 1, "a layer holding the shape");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_drop_on_the_plus_waits_for_the_answer() {
    let mut r = rig("tab-start-ask");
    let a = r.make_file("a.frameling", "bouncing-ball");
    r.open_in_tab(&a);
    let tabs = r.files.tabs.len();
    send_impl::drop_on_tab(&r.files.ctx, send_impl::NEW_TAB, send_impl::Pick::Layers(Vec::new()));
    r.settle();
    assert_eq!(r.files.tabs.len(), tabs, "nothing opens before a yes");
    let _ = std::fs::remove_dir_all(&r.dir);
}

/// Pixel art from before every starter was 1:1 opens at 1:1 (a locked layer and all), as one step that Undo takes back.
#[test]
fn old_big_pixel_art_opens_at_one_to_one() {
    let mut r = rig("one-to-one");
    let path = r.make_file("hero.frameling", "hero-sprites");
    let mut old = load_file(&std::fs::read(&path).unwrap()).unwrap();
    (old.doc["width"], old.doc["height"]) = (json!(256), json!(256));
    for l in old.doc["layers"].as_array_mut().unwrap() {
        l["pixelSize"] = json!(8);
        l["locked"] = json!(true);
    }
    let bytes = fl_format::save::save_file(&old.doc, &old.blobs, "t", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    r.open_in_tab(&path);
    {
        let s = r.store.borrow();
        assert_eq!((s.doc()["width"].as_f64(), s.doc()["layers"][1]["pixelSize"].as_f64()), (Some(32.0), Some(1.0)));
        assert_eq!(s.doc()["drawings"], old.doc["drawings"], "the pixels are the same");
        assert!(s.ui().dirty, "nothing is written until you save");
    }
    r.store.borrow_mut().undo();
    assert_eq!(r.store.borrow().doc()["width"].as_f64(), Some(256.0));
    let _ = std::fs::remove_dir_all(&r.dir);
}
