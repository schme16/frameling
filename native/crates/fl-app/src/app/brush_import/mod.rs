//! Bringing brush files from other programs in (`src/brushes/import/run.ts`, `presets.ts`): Photoshop (.abr), GIMP (.gbr, .gih, .vbr),
//! Krita (.kpp, .bundle) and Procreate (.brush, .brushset). The reading is `fl-import`'s `brushes`, held to today's through the goldens
//! in `native/goldens/brushes`; this folder is the command, the file chooser, the drop on the window, the window that shows what a file
//! holds before any of it is kept, and where the kept brushes land (`library.rs`, listed by the pixel brush picker).
//!
//! - `mod.rs`: the command, the worker that reads a file off the window's thread, and what lands.
//! - `window.rs`: "Add brushes from ..." with a picture and a verdict for each brush.
//! - `library.rs`: your own brushes, kept between launches.
//! - `sample.rs`: the two little pictures of each brush.

pub mod library;
pub mod sample;
pub mod window;

use crate::app::ask::{Kind as AskKind, ToastOpts};
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;
use fl_import::brushes::{IMPORT_EXTS, ImportResult, MAX_FILE_BYTES, plural, read_brush_file};
use serde_json::Value;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use window::{ImportWin, Out, Verdict, verdict};

#[derive(Default)]
struct Shared {
    asked: RefCell<bool>,
}

/// What a worker found.
struct Done {
    name: String,
    result: Result<ImportResult, String>,
}

enum Stage {
    Idle,
    /// The file chooser is open (on its own thread, so the window still turns).
    Picking(Receiver<Vec<PathBuf>>),
    /// A worker is reading.
    Reading(Receiver<Done>),
    /// What the file holds, for you to choose from.
    Window(Box<ImportWin>),
}

pub struct BrushImport {
    shared: Rc<Shared>,
    ctx: egui::Context,
    stage: Stage,
    start_dir: Option<PathBuf>,
    /// Files dropped while another is being looked at: they come next.
    waiting: Vec<PathBuf>,
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Whether a file's ending is one a brush file has.
pub fn handles(path: &Path) -> bool {
    let n = name_of(path).to_lowercase();
    IMPORT_EXTS.iter().any(|e| n.ends_with(e))
}

impl BrushImport {
    pub fn new(ctx: &egui::Context) -> BrushImport {
        BrushImport { shared: Rc::new(Shared::default()), ctx: ctx.clone(), stage: Stage::Idle, start_dir: None, waiting: Vec::new() }
    }

    /// `brush.addFile`, under Tools > Saved brushes and in the palette.
    pub fn register(&self, shell: &mut Shell) {
        let shared = self.shared.clone();
        shell.commands.register("brush.addFile", Handler::new(move || *shared.asked.borrow_mut() = true));
    }

    /// Files dropped on the window. Returns false when none is a brush file.
    pub fn drop_files(&mut self, paths: &[PathBuf]) -> bool {
        let ours: Vec<PathBuf> = paths.iter().filter(|p| handles(p)).cloned().collect();
        if ours.is_empty() {
            return false;
        }
        let mut it = ours.into_iter();
        if matches!(self.stage, Stage::Idle) {
            if let Some(first) = it.next() {
                self.read(first);
            }
        }
        self.waiting.extend(it);
        true
    }

    /// A file is being read, or its window has not drawn its pictures yet (what a picture of the window waits for).
    pub fn busy(&self) -> bool {
        match &self.stage {
            Stage::Idle => false,
            Stage::Window(w) => !w.drawn(),
            _ => true,
        }
    }

    fn pick(&mut self) {
        let (tx, rx) = channel();
        let (start, ctx) = (self.start_dir.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut d = crate::app::files::picker::Picker::new().set_title("Add brushes from a file").add_filter("Brush files", &IMPORT_EXTS.iter().map(|e| e.trim_start_matches('.')).collect::<Vec<_>>());
            if let Some(s) = start {
                d = d.set_directory(s);
            }
            let _ = tx.send(d.pick_file().into_iter().collect());
            ctx.request_repaint();
        });
        self.stage = Stage::Picking(rx);
    }

    /// Reads a file off the window's thread.
    fn read(&mut self, path: PathBuf) {
        self.start_dir = path.parent().map(PathBuf::from);
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let name = name_of(&path);
            let result = match std::fs::metadata(&path) {
                Ok(m) if m.len() as usize > MAX_FILE_BYTES => Err("That file is too big to be a brush file.".to_string()),
                Ok(_) => std::fs::read(&path).map(|b| read_brush_file(&b, &name)).map_err(|_| "That file could not be opened.".to_string()),
                Err(_) => Err("That file could not be opened.".to_string()),
            };
            let _ = tx.send(Done { name, result });
            ctx.request_repaint();
        });
        self.stage = Stage::Reading(rx);
    }

    fn warn(&self, shell: &mut Shell, msg: &str) {
        shell.asks.toast(msg, ToastOpts { kind: Some(AskKind::Warn), duration_ms: Some(9000), ..Default::default() });
    }

    /// Called every frame: starts what was asked, and draws the window while there is one.
    pub fn show(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        if std::mem::take(&mut *self.shared.asked.borrow_mut()) && matches!(self.stage, Stage::Idle) {
            self.pick();
        }
        match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Idle => {}
            Stage::Picking(rx) => match rx.try_recv() {
                Ok(paths) => {
                    if let Some(first) = paths.into_iter().next() {
                        self.read(first);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.stage = Stage::Picking(rx),
                Err(_) => {}
            },
            Stage::Reading(rx) => match rx.try_recv() {
                Ok(done) => match done.result {
                    Ok(ImportResult::Ok { format, set_name, brushes, notes }) => self.stage = Stage::Window(Box::new(ImportWin::new(&done.name, format, &set_name, brushes, notes))),
                    Ok(ImportResult::Err { error, .. }) | Err(error) => {
                        self.warn(shell, &error);
                        self.next_waiting();
                    }
                },
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    window_busy(ctx, shell);
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    self.stage = Stage::Reading(rx);
                }
                Err(_) => {}
            },
            Stage::Window(mut w) => match window::show(ctx, shell, &mut w) {
                Out::Open => self.stage = Stage::Window(w),
                Out::Close => self.next_waiting(),
                Out::Add(picked, group) => {
                    self.land(shell, &w, &picked, &group);
                    self.next_waiting();
                }
            },
        }
    }

    fn next_waiting(&mut self) {
        if !self.waiting.is_empty() {
            let next = self.waiting.remove(0);
            self.read(next);
        }
    }

    /// Adds the brushes you kept to your own, in the group, and says how many went in.
    fn land(&mut self, shell: &mut Shell, w: &ImportWin, picked: &[usize], group: &str) {
        let items: Vec<(String, Value)> = picked.iter().map(|i| (w.brushes[*i].name.clone(), w.brushes[*i].dab.clone())).collect();
        let taken: Vec<String> = crate::app::draw::dab::starters::all().list.iter().map(|s| s.name.clone()).collect();
        let n = library::lib().add_imported(&items, group, &taken);
        if n == 0 {
            self.warn(shell, &format!("You have {} saved brushes already. Delete some to make room.", library::MAX_PRESETS));
            return;
        }
        if n < items.len() {
            self.warn(shell, &format!("Only {n} of {} fitted: you can keep {} brushes.", items.len(), library::MAX_PRESETS));
        }
        let whole = picked.iter().filter(|i| verdict(&w.brushes[**i]) == Verdict::Whole).count();
        let rest = n.saturating_sub(whole);
        let msg = format!("Added {}{}.", plural(n, "brush", "brushes"), if n > 1 && rest > 0 { format!("; {whole} came in whole and {rest} with something left out or changed") } else { String::new() });
        shell.asks.toast(&msg, ToastOpts { kind: Some(AskKind::Success), ..Default::default() });
    }
}

/// A small window that says the file is being read.
fn window_busy(ctx: &egui::Context, shell: &mut Shell) {
    use crate::app::files::ui;
    use crate::app::prefs::widgets::Cx;
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::raise(ctx, "brush-busy");
    let _ = ui::backdrop_press(ctx, cx.pal, "brush-busy");
    ui::window(ctx, &mut cx, "brush-busy", 360.0, false, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin::same(20)).show(ui, |ui| {
            ui.set_width(320.0);
            ui::words(ui, "Reading the brush file...", 400, cx.look.metrics().fs, cx.pal.text, cx.look, 320.0);
        });
    });
}
