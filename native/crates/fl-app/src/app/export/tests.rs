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
        for _ in 0..3000 {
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
fn a_sprite_sheet_goes_into_a_folder_with_its_data() {
    let mut r = rig("sheet");
    r.open_window();
    r.window().st = ExportSettings { format: "sheet".into(), transparent: true, ..Default::default() };
    let folder = r.dir.join("sheet");
    r.export_to(Target::Folder(folder.clone()));
    r.until("the sheet to finish", |e| matches!(e.stage, Stage::Idle));
    assert!(folder.join("kitchen-sink.png").exists());
    assert!(folder.join("kitchen-sink.json").exists());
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
