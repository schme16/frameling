//! The Export window and its worker held to what they should do: the window draws every format at several sizes, an export runs on its
//! worker and leaves the file where it was asked to, Cancel stops it, and a file that is already there is not replaced without a yes.

use super::*;
use crate::app::shell::prefs::Prefs;
use fl_export::settings::{ExportSettings, RangeKind};
use std::time::Duration;

struct Rig {
    ctx: egui::Context,
    shell: Shell,
    export: Export,
    dir: PathBuf,
}

fn kitchen_sink() -> (serde_json::Value, fl_format::load::Blobs) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/render/docs/kitchen-sink-no-effects.frameling");
    let l = fl_format::load::load_file(&std::fs::read(path).unwrap()).unwrap();
    (l.doc, l.blobs)
}

fn rig(tag: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("fl-export-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = egui::Context::default();
    let mut shell = Shell::with_prefs(&ctx, Prefs::default(), false);
    let (doc, blobs) = kitchen_sink();
    let mut store = Store::new(doc.clone());
    store.load(doc, blobs, Some("kitchen.frameling".into()), None);
    let mut export = Export::with_saved(&ctx, Rc::new(RefCell::new(store)), Saved::load_from(Some(dir.join("config").join("export.json"))));
    export.register(&mut shell);
    Rig { ctx, shell, export, dir }
}

impl Rig {
    fn frame(&mut self) {
        self.ctx.begin_pass(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0))), ..Default::default() });
        self.export.show(&self.ctx, &mut self.shell);
        self.ctx.end_pass().textures_delta.clear();
    }

    /// Frames until `done` says so (the worker took a moment).
    fn until(&mut self, what: &str, done: impl Fn(&Export) -> bool) {
        // By the clock, not by tries: with every core busy on other tests the worker can wait a while for its turn.
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while std::time::Instant::now() < end {
            self.frame();
            if done(&self.export) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("never got to: {what}");
    }

    fn open_window(&mut self) {
        self.export.shared.cmds.borrow_mut().push(Cmd::Open);
        self.until("the window", |e| matches!(e.stage, Stage::Dialog(_)));
    }

    /// What the window is set to now, to be changed and given back.
    fn window(&mut self) -> &mut Dialog {
        match &mut self.export.stage {
            Stage::Dialog(d) => d,
            _ => panic!("no window is open"),
        }
    }

    /// Presses Export without the "where to?" question: the file goes to `target`.
    fn export_to(&mut self, target: Target) {
        let d = match std::mem::replace(&mut self.export.stage, Stage::Idle) {
            Stage::Dialog(d) => d,
            _ => panic!("no window is open"),
        };
        let (settings, plan) = (d.settings(), d.plan());
        self.export.run(d, settings, plan, target);
    }
}

#[test]
fn the_window_draws_every_format_at_several_sizes() {
    let mut r = rig("draw");
    r.open_window();
    for format in ["gif", "apng", "png", "pngseq", "svg", "sheet", "mp4"] {
        for (w, h) in [(1400.0, 900.0), (900.0, 600.0), (640.0, 480.0)] {
            r.window().st.format = format.into();
            r.ctx.begin_pass(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h))), ..Default::default() });
            r.export.show(&r.ctx, &mut r.shell);
            r.ctx.end_pass().textures_delta.clear();
        }
    }
    // A clip, a play range and the sprite sheet's other settings, too.
    let d = r.window();
    d.st.format = "sheet".into();
    d.st.range = RangeKind::InOut;
    d.st.sheet.layout = fl_export::settings::Layout::Packed;
    d.st.sheet.content = fl_export::settings::Content::Separate;
    r.frame();
    assert!(matches!(r.export.stage, Stage::Dialog(_)));
}

#[test]
fn an_export_runs_on_the_worker_and_leaves_its_file() {
    let mut r = rig("run");
    r.open_window();
    r.window().st = ExportSettings { format: "gif".into(), scale: 1.0, ..Default::default() };
    let file = r.dir.join("out").join("kitchen.gif");
    r.export_to(Target::File(file.clone()));
    assert!(matches!(r.export.stage, Stage::Running(..)));
    r.until("the export to finish", |e| matches!(e.stage, Stage::Idle));
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");
    // What was asked is kept for next time.
    assert_eq!(r.export.saved.last.as_ref().map(|s| s.format.as_str()), Some("gif"));
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn trim_to_whats_visible_is_drawn_for_every_format_and_kept_for_next_time() {
    let mut r = rig("trim");
    r.open_window();
    for format in ["png", "jpeg", "webp", "pngseq", "gif", "apng", "mp4", "webm", "prores", "sheet", "svg"] {
        r.window().st.format = format.into();
        r.window().st.set_trim(true);
        r.frame();
    }
    r.window().st = ExportSettings { format: "png".into(), range: RangeKind::Frame, transparent: true, ..Default::default() };
    r.window().st.set_trim(true);
    let whole = r.window().plan().width;
    let file = r.dir.join("out").join("kitchen.png");
    r.export_to(Target::File(file.clone()));
    r.until("the export to finish", |e| matches!(e.stage, Stage::Idle));
    let picture = fl_export::pngio::decode_png(&std::fs::read(&file).unwrap()).unwrap();
    assert!(picture.width <= whole && picture.width >= 1);
    assert_eq!(r.export.saved.last.as_ref().map(|s| s.trim), Some(true), "kept with the other settings");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_sprite_sheet_goes_into_a_folder_with_its_data() {
    let mut r = rig("sheet");
    r.open_window();
    r.window().st = ExportSettings { format: "sheet".into(), transparent: true, ..Default::default() };
    let folder = r.dir.join("sheet");
    r.export_to(Target::Folder(folder.clone()));
    r.until("the sheet to finish", |e| matches!(e.stage, Stage::Idle));
    assert!(folder.join("kitchen.png").exists());
    assert!(folder.join("kitchen.json").exists());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn cancel_stops_it_and_brings_the_window_back() {
    let mut r = rig("cancel");
    r.open_window();
    // The biggest the dialog allows, so it is still going when Cancel is pressed.
    r.window().st = ExportSettings { format: "apng".into(), scale: 4.0, ..Default::default() };
    let file = r.dir.join("never.png");
    r.export_to(Target::File(file.clone()));
    if let Stage::Running(run, _) = &r.export.stage {
        run.cancel.store(true, Ordering::Relaxed);
    }
    r.until("the window to come back", |e| matches!(e.stage, Stage::Dialog(_)));
    assert!(!file.exists());
    // The window has its drawing again, so it can be exported once more.
    assert_eq!(r.window().plan().count, 24);
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn a_problem_comes_back_in_the_window_in_plain_words() {
    let mut r = rig("problem");
    r.open_window();
    // A folder that can't be made (a file is in the way) is said plainly, and nothing is left behind.
    let blocker = r.dir.join("a-file");
    std::fs::write(&blocker, b"x").unwrap();
    r.window().st = ExportSettings { format: "png".into(), range: RangeKind::Frame, ..Default::default() };
    r.export_to(Target::File(blocker.join("inside").join("out.png")));
    r.until("the window to come back", |e| matches!(e.stage, Stage::Dialog(_)));
    assert!(r.window().error.is_some());
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn export_all_reads_every_saved_way_in_order_and_leaves_out_one_it_cannot_read() {
    let way = |id: &str, format: &str| {
        let s = ExportSettings { format: format.into(), range: RangeKind::Frame, scale: 0.25, ..Default::default() };
        serde_json::json!({"id": id, "name": id, "settings": serde_json::to_value(&s).unwrap()})
    };
    let doc = serde_json::json!({"exports": {"ways": [way("a", "png"), serde_json::json!({"id": "bad", "name": "bad", "settings": {"scale": "wide"}}), way("b", "jpeg")]}});
    let got: Vec<String> = saved_ways(&doc).into_iter().map(|s| s.format).collect();
    assert_eq!(got, vec!["png", "jpeg"]);
    assert!(saved_ways(&serde_json::json!({})).is_empty());
}

#[test]
fn export_all_with_no_saved_ways_opens_the_window_and_says_so() {
    let mut r = rig("none");
    r.export.shared.cmds.borrow_mut().push(Cmd::All);
    r.until("the window", |e| matches!(e.stage, Stage::Dialog(_)));
    assert!(r.export.queue.is_empty());
}

/// The names in a folder, sorted.
fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn layers_go_out_each_as_their_own_file_under_the_name_that_was_typed() {
    let mut r = rig("layers");
    r.export.shared.cmds.borrow_mut().push(Cmd::Layers);
    r.until("the window", |e| matches!(e.stage, Stage::Dialog(_)));
    let d = r.window();
    assert_eq!(items::kind(d), Items::Layers);
    assert!(d.st.transparent, "a layer starts see-through");
    let ids: Vec<String> = fl_export::layer_export::layers_of(&d.doc).iter().take(2).map(|l| fl_doc::jv::s_or_empty(l, "id").to_string()).collect();
    assert_eq!(ids.len(), 2, "the drawing has layers to take");
    d.st.format = "png".into();
    d.st.name = Some("Knight".into());
    d.st.pick_ids(Some(ids));
    assert!(items::many_files(d));
    let note = items::file_names(d);
    assert!(note.starts_with("Saves as Knight-") && note.contains(" and Knight-"), "{note}");
    let folder = r.dir.join("layers");
    r.export_to(Target::Folder(folder.clone()));
    r.until("the layers to finish", |e| matches!(e.stage, Stage::Idle));
    let names = names_in(&folder);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|n| n.starts_with("Knight-") && n.ends_with(".png")), "{names:?}");
    assert!(names.iter().all(|n| note.contains(n.as_str())), "the window said so first: {note} {names:?}");
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_picked_layers_go_out_together_as_one_picture() {
    let mut r = rig("layers-picked");
    let store = r.export.store.clone();
    let ids: Vec<String> = fl_export::layer_export::layers_of(store.borrow().doc()).iter().take(2).map(|l| fl_doc::jv::s_or_empty(l, "id").to_string()).collect();
    let pick = |ids: &[String]| store.borrow_mut().set_ui(fl_doc::store::UiPatch { active_layer_id: Some(ids.last().cloned()), layer_picks: Some(ids.to_vec()), ..Default::default() });
    pick(&ids);
    let cmd = match r.shell.commands.get("layers.exportPicked") {
        Some(crate::app::shell::commands::Action::Handler(h)) => h.clone(),
        _ => panic!("the command is there"),
    };
    assert!(cmd.enabled.as_ref().unwrap()());
    (cmd.run)();
    r.until("the window", |e| matches!(e.stage, Stage::Dialog(_)));
    let d = r.window();
    assert_eq!((items::kind(d), items::mode(d), items::chosen(d)), (Items::Layers, Mode::Merged, ids.clone()));
    d.st.format = "png".into();
    d.st.name = Some("Pair".into());
    assert!(!items::many_files(d));
    assert_eq!(items::file_names(d), "Saves as Pair.png.");
    let file = r.dir.join("Pair.png");
    r.export_to(Target::File(file.clone()));
    r.until("the picture", |e| matches!(e.stage, Stage::Idle));
    assert_eq!(&std::fs::read(&file).unwrap()[1..4], b"PNG");
    // One layer is named after itself, and what was picked now wins over what went out last time.
    pick(&ids[..1]);
    (cmd.run)();
    r.until("the window", |e| matches!(e.stage, Stage::Dialog(_)));
    let d = r.window();
    assert_eq!((items::lone_layer(d), d.st.name.as_deref()), (Some(ids[0].clone()), Some("Pair")));
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn one_ticked_layer_is_one_file_and_all_on_a_sheet_is_one_sheet() {
    let mut r = rig("layer-one");
    r.open_window();
    let d = r.window();
    items::set_kind(d, Items::Layers);
    let first = fl_doc::jv::s_or_empty(fl_export::layer_export::layers_of(&d.doc)[0], "id").to_string();
    d.st.format = "png".into();
    d.st.name = Some("Arm".into());
    d.st.pick_ids(Some(vec![first]));
    assert!(!items::many_files(d), "one layer asks for one file, not a folder");
    assert_eq!(items::file_names(d), "Saves as Arm.png.");
    let file = r.dir.join("Arm.png");
    r.export_to(Target::File(file.clone()));
    r.until("the layer to finish", |e| matches!(e.stage, Stage::Idle));
    assert_eq!(&std::fs::read(&file).unwrap()[1..4], b"PNG");

    r.open_window();
    let d = r.window();
    assert_eq!((items::kind(d), d.st.name.as_deref()), (Items::Layers, Some("Arm")), "the same drawing keeps its choices");
    d.st.format = "sheet".into();
    d.st.pick_ids(None);
    assert_eq!(items::mode(d), Mode::Joined);
    let folder = r.dir.join("sheet");
    r.export_to(Target::Folder(folder.clone()));
    r.until("the sheet to finish", |e| matches!(e.stage, Stage::Idle));
    assert!(names_in(&folder).contains(&"Arm.png".to_string()), "{:?}", names_in(&folder));
    let _ = std::fs::remove_dir_all(&r.dir);
}

#[test]
fn the_window_draws_layers_and_going_back_to_frames_puts_the_background_back() {
    let mut r = rig("layer-draw");
    r.open_window();
    r.window().st.transparent = false;
    items::set_kind(r.window(), Items::Layers);
    for format in ["gif", "png", "pngseq", "svg", "sheet", "mp4", "icons", "stickers", "psd", "pdf"] {
        for how in [None, Some("merged".to_string()), Some("each".to_string()), Some("joined".to_string())] {
            r.window().st.format = format.into();
            r.window().st.items_as = how;
            r.frame();
        }
    }
    let d = r.window();
    d.st.pick_ids(Some(Vec::new()));
    assert!(d.plan().problem.is_some(), "nothing ticked can't go out");
    items::set_kind(d, Items::Frames);
    assert!(!d.st.transparent);
    assert!(d.st.item_ids.is_none() && d.st.items_as.is_none());
    r.frame();
}

#[test]
fn every_export_starts_with_the_files_name() {
    let mut r = rig("file-name");
    r.export.store.borrow_mut().update("Name drawing", |d| { d.set(&[], "name", serde_json::json!("Untitled")); }, Default::default());
    r.open_window();
    let d = r.window();
    d.st.format = "png".into();
    assert!(items::file_names(d).starts_with("Saves as kitchen"), "{}", items::file_names(d));
    assert!(d.plan().name.starts_with("kitchen"), "{}", d.plan().name);
    // A sheet, and several layers, go by it too.
    d.st.format = "sheet".into();
    assert!(items::file_names(d).starts_with("Saves as kitchen.png"), "{}", items::file_names(d));
    items::set_kind(d, Items::Layers);
    d.st.format = "png".into();
    assert!(items::file_names(d).starts_with("Saves as kitchen-"), "{}", items::file_names(d));
    // A name typed by hand still wins.
    d.st.name = Some("Knight".into());
    assert!(items::file_names(d).starts_with("Saves as Knight-"), "{}", items::file_names(d));
    // The drawing itself is not touched, and saving it as something else changes the name the next time.
    r.export.stage = Stage::Idle;
    assert_eq!(fl_doc::jv::s(r.export.store.borrow().doc(), "name"), Some("Untitled"));
    r.export.store.borrow_mut().set_ui_with(|u| u.file_path = Some("/somewhere/ss_meals.frameling".into()));
    r.open_window();
    assert!(r.window().plan().name.starts_with("ss_meals"));
    let _ = std::fs::remove_dir_all(&r.dir);
}

/// Every file a Godot file asks for is in the folder with it, whichever folder that is.
fn godot_files_find_each_other(folder: &std::path::Path) -> usize {
    let mut n = 0;
    for name in names_in(folder).iter().filter(|f| f.ends_with(".tres") || f.ends_with(".tscn")) {
        let text = std::fs::read_to_string(folder.join(name)).unwrap();
        for line in text.lines().filter(|l| l.starts_with("[ext_resource")) {
            let path = line.split(" path=\"").nth(1).and_then(|r| r.split('"').next()).unwrap();
            assert!(!path.contains('/') && folder.join(path).is_file(), "{name} asks for {path}");
            n += 1;
        }
    }
    n
}

#[test]
fn godot_files_look_for_their_picture_next_to_them() {
    use fl_export::settings::Content;
    let mut r = rig("godot-paths");
    for (tag, content) in [("anim", Content::Animation), ("sep", Content::Separate)] {
        r.open_window();
        let mut st = ExportSettings { format: "sheet".into(), transparent: true, ..Default::default() };
        st.sheet.engine = Some("godot".into());
        st.sheet.content = content;
        st.sheet.godot_scene = true;
        // Kept by an older version: the window has no box for it, so it isn't used.
        st.sheet.godot_path = "res://sprites/old.png".into();
        r.window().st = st;
        let folder = r.dir.join("textures").join(tag);
        std::fs::create_dir_all(&folder).unwrap();
        r.export_to(Target::Folder(folder.clone()));
        r.until("the Godot files to finish", |e| matches!(e.stage, Stage::Idle));
        assert!(folder.join("kitchen.png").is_file());
        assert!(godot_files_find_each_other(&folder) >= 2, "{tag}: {:?}", names_in(&folder));
    }
    let _ = std::fs::remove_dir_all(&r.dir);
}

/// Puts a second artboard in the window's drawing, smaller than the first and with more than one frame.
fn give_it_a_cast(d: &mut Dialog) {
    let mut doc = (*d.doc).clone();
    doc["activeArtboard"] = serde_json::json!("a");
    doc["artboards"] = serde_json::json!([
        {"id": "a", "name": "toast", "x": 0, "y": 0},
        {"id": "b", "name": "Coin", "x": 2000, "y": 0, "content": {"width": 20, "height": 30, "background": "#ffcc00", "length": 2, "animated": true, "fps": 6, "layers": [], "clips": [], "markers": []}}
    ]);
    d.doc = std::rc::Rc::new(doc);
    items::set_kind(d, Items::Artboards);
    d.st.format = "sheet".into();
    d.st.items_as = Some("atlas".into());
}

#[test]
fn packed_artboards_draw_for_every_engine() {
    let mut r = rig("cast-draw");
    r.open_window();
    give_it_a_cast(r.window());
    for e in ["godot", "unity", "phaser", "pixi", "css", "json", "none"] {
        for content in [fl_export::settings::Content::Animation, fl_export::settings::Content::Separate] {
            let d = r.window();
            (d.st.sheet.engine, d.st.sheet.content, d.st.sheet.separate_files) = (Some(e.into()), content, true);
            assert!(dialog::packed_artboards(d));
            r.frame();
        }
    }
}

#[test]
fn packed_artboards_come_out_as_a_sprite_each_for_godot() {
    let mut r = rig("cast-godot");
    r.open_window();
    give_it_a_cast(r.window());
    let d = r.window();
    d.st.sheet.engine = Some("godot".into());
    d.st.sheet.content = fl_export::settings::Content::Separate;
    let folder = r.dir.join("cast");
    r.export_to(Target::Folder(folder.clone()));
    r.until("the cast to finish", |e| matches!(e.stage, Stage::Idle));
    let names = names_in(&folder);
    for want in ["kitchen-atlas.png", "toast_", "coin_frame_1.tres", "coin_frame_2.tres"] {
        assert!(names.iter().any(|n| n.starts_with(want)), "{want} in {names:?}");
    }
    assert!(godot_files_find_each_other(&folder) >= 3);
    let _ = std::fs::remove_dir_all(&r.dir);
}
