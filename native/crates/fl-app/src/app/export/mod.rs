//! Export (phase 7, `src/export/`): File > Export (Ctrl+E) opens the window (`dialog.rs`), asks where to put it, and draws the frames on
//! the CPU with `fl-export` on a worker thread, with progress and Cancel, so the window keeps turning while it works. PNG, a PNG
//! sequence, GIF, animated PNG, SVG and sprite sheets are made here; the other formats on the cards are greyed with a note.
//!
//! - `job.rs`: where the file goes, writing it, and the settings that are remembered (`export.json`).
//! - `dialog.rs`: the window and the progress window.
//! - `cli.rs`: `frameling drawing.frameling --export out.png`, for scripts.

pub mod cli;
pub mod dialog;
pub mod job;
mod artboards;
mod items;
mod more;
mod player;
mod third;
pub mod tileset;

#[cfg(test)]
mod tests;

use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use crate::app::files::saver::show_in_folder;
use crate::app::files::names::name_after_file;
use crate::app::files::snapshot::{Progress as Copy, SLICE, SnapJob, Snapshot};
use crate::app::prefs::widgets::Cx;
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use dialog::{Dialog, Out};
use fl_doc::store::Store;
use fl_export::artboard_export::Mode;
use fl_export::plan::{plan_export, with_real_size, Plan};
use fl_export::run::{run_export, Made, Output, Progress, RunCtx, Stop};
use fl_export::settings::{format_info, ExportSettings, Items};
use job::{pick_each_target, pick_target, starting_settings, write_made, Saved, Target, Written};
use serde_json::Value;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy)]
enum Cmd {
    Open,
    Again,
    /// File > Export a JPEG picture... and the like: the window opens with that format picked.
    Format(&'static str),
    /// File > Export all saved ways: every way this drawing keeps, one after another.
    All,
    /// Pack artboards into one sprite sheet: the window opens on Sprite sheet with "Packed onto one sheet" picked.
    Atlas,
    /// File > Export > Layers...: the window opens with Layers picked.
    Layers,
    /// Export picked layers...: the window opens with just the layers picked in the layer list ticked.
    PickedLayers,
    /// Play all artboards in order: the shots player.
    Play,
}

/// The menu and palette lines that open the window with one format picked (`src/export/commands.ts`).
const FORMAT_COMMANDS: &[(&str, &str)] = &[("file.exportJpeg", "jpeg"), ("file.exportWebp", "webp"), ("file.exportContactSheet", "contact"), ("file.exportIcons", "icons"), ("file.exportFavicon", "favicon"), ("file.exportLottie", "lottie"), ("file.exportSvgAnimated", "svganim"), ("file.exportStickers", "stickers"), ("file.exportPdf", "pdf"), ("file.exportIllustrator", "ai"), ("file.exportPsd", "psd"), ("file.exportProres", "prores")];

#[derive(Default)]
struct Shared {
    cmds: RefCell<Vec<Cmd>>,
    /// A document to export in place of the open one (an artboard, or the artboards joined into a film).
    other: RefCell<Option<Value>>,
}

/// What the worker found.
enum Outcome {
    Written { w: Written, notes: Vec<String>, ms: f64 },
    Cancelled,
    /// The person said no to replacing files.
    Declined,
    Failed(String),
}

struct Done {
    snap: Snapshot,
    outcome: Outcome,
}

/// A running export: what the worker says it is doing, and the switch that stops it.
struct Run {
    rx: Receiver<Done>,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    title: String,
    summary: String,
    settings: ExportSettings,
    plan: Plan,
    target: Target,
    /// Several layers or artboards: what they are, how they go out and how many. None for one plain export.
    many: Option<(Items, Mode, usize)>,
    /// How the shots fit, as the window had it (so Cancel puts it back).
    atlas: artboards::Atlas,
}

enum Stage {
    Idle,
    /// The drawing is being copied a slice at a time, so the window can plan against it.
    Copying { job: SnapJob, again: bool },
    Dialog(Box<Dialog>),
    /// The question "where to?" is open (on its own thread, so the window still turns).
    Asking { rx: Receiver<Option<Target>>, d: Box<Dialog>, settings: ExportSettings, plan: Plan },
    /// Each artboard as its own file: the question "into a folder, or one zip?" is open.
    AskingAs { rx: Receiver<String>, d: Box<Dialog>, settings: ExportSettings, plan: Plan },
    Running(Run, Option<Box<Dialog>>),
}

pub struct Export {
    /// How many exports have worked, so Quill can be proud of the next one.
    pub done: u64,
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    stage: Stage,
    saved: Saved,
    ctx: egui::Context,
    /// The format a picture of the window asks for.
    demo: Option<String>,
    /// Frames to wait before a picture's window opens, so the drawing named on the command line is in.
    demo_wait: u32,
    /// How the window's frames went while the worker ran: the most one took (ms), and how many there were and how many took over 20 ms.
    worst_ms: f64,
    frames: u32,
    slow: u32,
    /// Quill, standing still beside the bar while the worker runs (his moving comes with the dialogue phase).
    quill: crate::app::files::quill::Quill,
    /// File > Export tileset...
    tileset: tileset::TilesetExport,
    /// Export all saved ways: the ways still to send out (settings of each), and how many there were to begin with.
    queue: std::collections::VecDeque<ExportSettings>,
    all_total: usize,
    /// Asked for, and waiting for the copy of the drawing to be ready to read the ways from.
    all_pending: bool,
    /// Exporting several artboards was asked for: how, and which ones (none given means all). The next window opens on it.
    boards_next: Option<(Mode, Vec<String>)>,
    /// The next window opens with Layers picked.
    /// Which of them start ticked (none given means the ones that show).
    layers_next: Option<Vec<String>>,
    /// The shots player, while its window is up.
    player: Option<player::Player>,
    /// Timelapse of a session (`timelapse/`): its commands, badge and window ride on this one's turn each frame.
    pub timelapse: crate::app::timelapse::Timelapse,
}

impl Export {
    /// The format card the window is on while it is open, for the quests to notice (`probe.exportFormat`).
    pub fn open_format(&self) -> Option<String> {
        match &self.stage {
            Stage::Dialog(d) | Stage::Running(_, Some(d)) => Some(d.st.format.clone()),
            Stage::Asking { d, .. } => Some(d.st.format.clone()),
            _ => None,
        }
    }

    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>) -> Export {
        Export::with_saved(ctx, store, Saved::load())
    }

    pub fn with_saved(ctx: &egui::Context, store: Rc<RefCell<Store>>, saved: Saved) -> Export {
        let tileset = tileset::TilesetExport::new(ctx, store.clone());
        Export { done: 0, shared: Rc::new(Shared::default()), store: store.clone(), stage: Stage::Idle, saved, ctx: ctx.clone(), demo: None, demo_wait: 0, worst_ms: 0.0, frames: 0, slow: 0, quill: Default::default(), tileset, queue: Default::default(), all_total: 0, all_pending: false, boards_next: None, layers_next: None, player: None, timelapse: crate::app::timelapse::Timelapse::new(ctx, store.clone()) }
    }

    /// File > Export and Export again, with the keys the catalogue gives them. The formats this version does not make have no command,
    /// so their menu entries and palette lines stay greyed.
    pub fn register(&mut self, shell: &mut Shell) {
        self.timelapse.register(shell);
        for (id, cmd) in [("file.export", Cmd::Open), ("file.exportAgain", Cmd::Again), ("file.exportLayers", Cmd::Layers)] {
            let shared = self.shared.clone();
            shell.commands.register(id, Handler::new(move || shared.cmds.borrow_mut().push(cmd)));
        }
        // Several artboards, and nothing being edited inside (a symbol or a tile).
        let many = |st: Rc<RefCell<Store>>| move || st.try_borrow().map(|s| fl_doc::jv::list(s.doc(), "editing").is_empty() && s.nested_tag().is_none() && fl_doc::boards::has_artboards(s.doc())).unwrap_or(true);
        for (id, cmd) in [("artboards.exportAtlas", Cmd::Atlas), ("artboards.playAll", Cmd::Play)] {
            let shared = self.shared.clone();
            shell.commands.register(id, Handler::new(move || shared.cmds.borrow_mut().push(cmd)).enabled(many(self.store.clone())));
        }
        // Nothing being edited inside, where the layers are a symbol's or a tile's own.
        let (shared, st) = (self.shared.clone(), self.store.clone());
        shell.commands.register("layers.exportPicked", Handler::new(move || shared.cmds.borrow_mut().push(Cmd::PickedLayers)).enabled(move || st.try_borrow().map(|s| !picked_layers(&s).is_empty()).unwrap_or(true)));
        let shared = self.shared.clone();
        shell.commands.register("file.exportAll", Handler::new(move || shared.cmds.borrow_mut().push(Cmd::All)));
        for (id, format) in FORMAT_COMMANDS {
            let shared = self.shared.clone();
            let cmd = Cmd::Format(format);
            shell.commands.register(id, Handler::new(move || shared.cmds.borrow_mut().push(cmd)));
        }
        self.tileset.register(shell);
    }

    /// Opens the window on a document of its own, such as one artboard or every artboard joined into one film.
    pub fn open_doc(&mut self, doc: Value) {
        *self.shared.other.borrow_mut() = Some(doc);
        self.ctx.request_repaint();
    }

    /// The artboard commands: the window opens on each artboard as its own file, for these artboards (none given means all of them).
    pub fn open_boards(&mut self, ids: Vec<String>) {
        self.boards_next = Some((Mode::Each, ids));
        self.shared.cmds.borrow_mut().push(Cmd::Open);
        self.ctx.request_repaint();
    }

    /// Notes how long a frame of the window took while the worker is running (the window must keep turning).
    pub fn note_frame(&mut self, ms: f64) {
        if matches!(self.stage, Stage::Running(..)) {
            self.worst_ms = self.worst_ms.max(ms);
            self.frames += 1;
            self.slow += u32::from(ms > 20.0);
        }
    }

    /// For pictures of the window (`--show export` or `--show export:gif`): opens it, with that format picked.
    pub fn show_named(&mut self, name: &str) {
        if name.starts_with("timelapse") {
            return self.timelapse.show_named(name);
        }
        if name.starts_with("exporttileset") {
            self.tileset.show_named();
            return;
        }
        // `exportboards:each:png`: the window on a way of exporting several artboards, with that format picked.
        if let Some(rest) = name.strip_prefix("exportboards:") {
            let (how, format) = rest.split_once(':').map_or((rest, None), |(h, f)| (h, Some(f.to_string())));
            let mode = match how {
                "joined" => Mode::Joined,
                "atlas" => Mode::Atlas,
                _ => Mode::Each,
            };
            self.boards_next = Some((mode, Vec::new()));
            self.demo = format;
            self.demo_wait = 20;
            self.shared.cmds.borrow_mut().push(Cmd::Open);
            return;
        }
        // `exportlayers:sheet`: the window with Layers picked.
        self.layers_next = name.starts_with("exportlayers").then(Vec::new);
        self.demo = name.split_once(':').map(|(_, f)| f.to_string());
        self.demo_wait = 20;
        self.shared.cmds.borrow_mut().push(Cmd::Open);
    }

    /// Puts a change to the saved ways into the drawing (one step in the history, like today's).
    fn apply_way(&mut self, d: &mut Dialog, cmd: dialog::WayCmd) {
        use fl_export::ways::{plain_settings, with_way, without_way};
        let cur = self.store.borrow().doc().get("exports").cloned();
        let (label, next) = match cmd {
            dialog::WayCmd::Save(name) => {
                let id = format!("w{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_millis() as u64).unwrap_or(0) % 1_000_000_000);
                let settings = plain_settings(&serde_json::to_value(d.settings()).unwrap_or_default());
                ("Save export choices", with_way(cur.as_ref(), &name, &settings, &id))
            }
            dialog::WayCmd::Forget(id) => ("Remove saved export", without_way(cur.as_ref(), &id)),
        };
        d.ways = fl_export::ways::ways_of(next.as_ref());
        if next == cur {
            return;
        }
        self.store.borrow_mut().update(label, |dr| {
            dr.put_key(&[], "exports", next.clone());
        }, Default::default());
    }

    fn start_copy(&mut self, again: bool) {
        if !matches!(self.stage, Stage::Idle) {
            return;
        }
        let job = SnapJob::begin(&self.store.borrow(), false, 0);
        self.stage = Stage::Copying { job, again };
        self.ctx.request_repaint();
    }

    fn open_dialog(&mut self, snap: Snapshot, error: Option<String>, again: bool, shell: &mut Shell) {
        // Export all saved ways: read this drawing's ways once, then send each out the way "Export again" does.
        if std::mem::take(&mut self.all_pending) {
            self.queue = saved_ways(&snap.doc);
            self.all_total = self.queue.len();
            if self.queue.is_empty() {
                shell.asks.toast("This drawing has no saved ways yet. Pick your choices in Export, then Save these choices as...", ToastOpts { kind: Some(AskKind::Info), ..Default::default() });
            }
        }
        if let Some(mut way) = self.queue.pop_front() {
            way.loop_touched = false;
            let st = job::repaired(&way, &snap.doc);
            let d = Box::new(Dialog::new(snap, st, error));
            self.ask_where(d, shell);
            return;
        }
        let boards = self.boards_next.take();
        let layers = self.layers_next.take();
        let mut st = starting_settings(&self.saved, &snap.doc);
        if let Some(f) = self.demo.take() {
            // `sheet:css` is a sprite sheet with that engine picked.
            let (f, engine) = match f.split_once(':') {
                Some((f, e)) => (f.to_string(), Some(e.to_string())),
                None => (f, None),
            };
            if let Some(e) = engine.filter(|e| fl_export::settings::ENGINES.iter().any(|x| x.0 == e)) {
                st.sheet.engine = Some(e);
            }
            if fl_export::settings::has_format(&f) {
                // Picked from the cards: a sprite sheet starts see-through, as today's does.
                st.transparent |= f == "sheet";
                st.format = f;
            }
        }
        // Export again: the same as last time, without asking the questions again. A drawing never exported goes to the window.
        if again && self.saved.last.is_some() {
            let d = Box::new(Dialog::new(snap, st, error));
            self.ask_where(d, shell);
        } else {
            let mut d = Box::new(Dialog::new(snap, st, error));
            if let Some((mode, ids)) = boards {
                items::set_kind(&mut d, Items::Artboards);
                d.st.items_as = mode.word().map(str::to_string);
                d.st.pick_ids((!ids.is_empty()).then_some(ids));
            }
            if let Some(ids) = layers {
                items::set_kind(&mut d, Items::Layers);
                // Several picked layers start as the one picture they make; a pill away they are a file each.
                if !ids.is_empty() {
                    d.st.items_as = if ids.len() > 1 { Mode::Merged } else { Mode::Each }.word().map(str::to_string);
                    d.st.pick_ids(Some(ids));
                }
            }
            self.stage = Stage::Dialog(d);
        }
    }

    /// The drawing is settled: ask where to put it, then run.
    fn ask_where(&mut self, d: Box<Dialog>, shell: &mut Shell) {
        let settings = d.settings();
        let plan = d.plan();
        if let Some(p) = &plan.problem {
            let mut d = d;
            d.error = Some(p.clone());
            self.stage = Stage::Dialog(d);
            return;
        }
        // Each layer or artboard as its own file: into a folder, or one zip, asked once and then remembered (`artboards.exportAs`).
        if items::many_files(&d) {
            let (tx, rx) = channel();
            let ctx = self.ctx.clone();
            let asked = shell.prefs_win.choices.choose("artboards.exportAs", move |v| {
                let _ = tx.send(v);
                ctx.request_repaint();
            });
            if asked.is_err() {
                self.stage = Stage::Dialog(d);
                return;
            }
            self.stage = Stage::AskingAs { rx, d, settings, plan };
            return;
        }
        self.pick_where(d, settings, plan, None);
    }

    /// Asks where the file goes, on a thread of its own so the window still turns. `zip` is the answer for several layers or artboards, one file each.
    fn pick_where(&mut self, d: Box<Dialog>, settings: ExportSettings, plan: Plan, zip: Option<bool>) {
        let (tx, rx) = channel();
        let (picked, name, dir) = (settings.clone(), plan.clone(), self.saved.dir());
        let what = if items::kind(&d) == Items::Layers { "layers" } else { "artboards" };
        let set = fl_export::layer_export::set_file_name(&d.doc, &settings, what);
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("export-where".into())
            .spawn(move || {
                let target = match zip {
                    Some(zip) => pick_each_target(zip, &set, what, &dir),
                    None => pick_target(&picked, &name, &dir),
                };
                let _ = tx.send(target);
                ctx.request_repaint();
            })
            .expect("a thread to ask on");
        self.stage = Stage::Asking { rx, d, settings, plan };
    }

    fn run(&mut self, d: Box<Dialog>, settings: ExportSettings, plan: Plan, target: Target) {
        let frame = d.frame();
        let (kind, how, ids) = (items::kind(&d), items::mode(&d), items::chosen(&d));
        let lone = items::lone_layer(&d);
        let many = (!matches!(how, Mode::One | Mode::Merged) && lone.is_none()).then_some((kind, how, ids.len()));
        let atlas = d.atlas.clone();
        // What the worker makes: the open drawing, one layer of it, some layers stacked, the artboards joined into a film, or (below) several things.
        let other = match (&lone, artboards::film(&d)) {
            _ if how == Mode::Merged => Some((fl_export::layer_export::merged_doc(&d.doc, &ids), settings.clone())),
            (Some(id), _) => Some(fl_export::layer_export::one_layer(&d.doc, id, &fl_export::layer_export::layer_names(&d.doc, &ids)[0], &settings, true)),
            (None, Some(Ok(f))) => Some((f.doc.clone(), fl_export::artboard_export::film_settings(&settings))),
            _ => None,
        };
        let frames: std::collections::HashMap<String, usize> = if kind == Items::Artboards && how == Mode::Each {
            ids.iter().map(|id| (id.clone(), crate::app::boards::underlay::remembered_frame(id, fl_export::plan::doc_length(&fl_doc::boards::artboard_doc(&d.doc, id))))).collect()
        } else {
            Default::default()
        };
        let zip_each = matches!(target, Target::File(_));
        let title = format!("Exporting {}", format_info(&settings.format).title);
        let summary = items::summary(&d).unwrap_or_else(|| format!("{} frame{}, {} \u{d7} {} px", plan.count, if plan.count == 1 { "" } else { "s" }, plan.width, plan.height));
        let snap = d.into_snapshot();
        let (tx, rx) = channel();
        let progress = Arc::new(Mutex::new(Progress { done: 0, total: plan.count, label: "Getting ready".into() }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p2, c2, ctx, st2, target2) = (progress.clone(), cancel.clone(), self.ctx.clone(), settings.clone(), target.clone());
        // The window keeps turning on the first cores; the drawing gets a few of the rest.
        let threads = std::thread::available_parallelism().map(|n| (n.get() / 2).clamp(1, 4) as u16).unwrap_or(1);
        std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let wake = ctx.clone();
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let report = |p: Progress| {
                        *p2.lock().unwrap() = p;
                        wake.request_repaint();
                    };
                    let started = Instant::now();
                    let layers = || fl_export::layer_export::LayersJob { root: &snap.doc, ids: &ids, blobs: &snap.blobs, settings: &st2, frame, cancel: &c2, progress: &report, threads };
                    let in_one = |(files, notes): (Vec<(String, Vec<u8>)>, Vec<String>)| {
                        // The zip's own name is the one that was asked for, so what it is called here is not used.
                        fl_export::artboard_export::made_of(files, notes, zip_each.then_some("set.zip")).map_err(Stop::Problem)
                    };
                    let made = match many.map(|m| (m.0, m.1)) {
                        Some((Items::Layers, Mode::Joined)) => fl_export::layer_export::layers_together(&layers()),
                        Some((Items::Layers, _)) => fl_export::layer_export::each_layer(&layers()).and_then(in_one),
                        Some((_, Mode::Atlas)) => fl_export::artboard_atlas::atlas_files(&fl_export::artboard_atlas::AtlasJob { root: &snap.doc, ids: &ids, blobs: &snap.blobs, scale: st2.scale, transparent: st2.transparent, sheet: &st2.sheet, trim: st2.trims(), name: fl_export::plan::typed_name(&st2), cancel: &c2, progress: &report, threads })
                            .map(|(files, main)| Made { output: Output::Files { folder: String::new(), files, main }, notes: vec![] }),
                        Some((_, Mode::Each)) => {
                            let of = |id: &str, _len: usize| frames.get(id).copied().unwrap_or(0);
                            fl_export::artboard_export::each_files(&fl_export::artboard_export::EachJob { root: &snap.doc, ids: &ids, blobs: &snap.blobs, settings: &st2, frame_of: &of, cancel: &c2, progress: &report, threads }).and_then(in_one)
                        }
                        _ => match &other {
                            Some((doc, fst)) => run_export(&RunCtx { doc, blobs: &snap.blobs, settings: fst, current_frame: frame, cancel: &c2, progress: &report, threads }),
                            None => run_export(&RunCtx { doc: &snap.doc, blobs: &snap.blobs, settings: &st2, current_frame: frame, cancel: &c2, progress: &report, threads }),
                        },
                    };
                    match made {
                        Ok(made) => {
                            report(Progress { done: 0, total: 1, label: "Saving".into() });
                            let asked = std::env::var_os("FRAMELING_AUTOMATION_DIR").is_none();
                            let replace = |there: &[String]| !asked || confirm_replace(there);
                            match write_made(&made, &target2, &replace) {
                                Ok(Some(w)) => Outcome::Written { w, notes: made.notes, ms: started.elapsed().as_secs_f64() * 1000.0 },
                                Ok(None) => Outcome::Declined,
                                Err(e) => Outcome::Failed(e),
                            }
                        }
                        Err(Stop::Cancelled) => Outcome::Cancelled,
                        Err(Stop::Problem(p)) => Outcome::Failed(p),
                    }
                }))
                .unwrap_or_else(|_| Outcome::Failed("Something went wrong while exporting, so nothing was saved. Please try again.".into()));
                let _ = tx.send(Done { snap, outcome });
                ctx.request_repaint();
            })
            .expect("a thread to export on");
        self.stage = Stage::Running(Run { rx, progress, cancel, title, summary, settings, plan, target, many, atlas }, None);
    }

    /// Once a frame: takes the commands, copies a slice, draws the window that is up, and moves to the next step when the person has
    /// answered.
    pub fn show(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        self.timelapse.show(ctx, shell);
        if self.demo_wait > 0 {
            self.demo_wait -= 1;
            ctx.request_repaint();
            return;
        }
        let other = self.shared.other.borrow_mut().take();
        if let Some(doc) = other {
            if matches!(self.stage, Stage::Idle) {
                let st = self.store.borrow();
                // One artboard's copy carries the drawing's own name, so it goes by the file's name too; one with a name of its own keeps it.
                let mut doc = doc;
                if fl_doc::jv::s(&doc, "name") == fl_doc::jv::s(&st.root_doc(), "name") {
                    name_after_file(&mut doc, st.ui().file_path.as_deref());
                }
                let snap = Snapshot { doc, blobs: st.blobs.clone(), steps: None, version: st.doc_version, frame: 0.0, slices: 0, worst_slice_ms: 0.0, restarts: 0 };
                drop(st);
                self.open_dialog(snap, None, false, shell);
            }
        }
        let cmds: Vec<Cmd> = std::mem::take(&mut *self.shared.cmds.borrow_mut());
        for c in cmds {
            if matches!(c, Cmd::Play) {
                // Playing the preview is off while the window is up, and a tile being edited is left first (`leaveTileEdit`).
                self.store.borrow_mut().set_ui_with(|u| u.playing = false);
                match player::Player::open(&self.store, &shell.prefs_win.choices, ctx.input(|i| i.time)) {
                    Ok(p) => self.player = Some(p),
                    Err(why) => {
                        shell.asks.toast(&why, ToastOpts { kind: Some(AskKind::Warn), ..Default::default() });
                    }
                }
                continue;
            }
            if matches!(c, Cmd::All) {
                if matches!(self.stage, Stage::Idle) {
                    self.all_pending = true;
                    self.start_copy(false);
                }
                continue;
            }
            // Anything else asked for ends a run of saved ways.
            self.queue.clear();
            match c {
                Cmd::Layers => self.layers_next = Some(Vec::new()),
                Cmd::PickedLayers => self.layers_next = Some(picked_layers(&self.store.borrow())),
                _ => {}
            }
            if matches!(c, Cmd::Atlas) {
                self.boards_next = Some((Mode::Atlas, Vec::new()));
                self.demo = Some("sheet".to_string());
            }
            if let Cmd::Format(f) = c {
                self.demo = Some(f.to_string());
            }
            self.start_copy(matches!(c, Cmd::Again));
        }
        self.tileset.show(ctx, shell);
        if let Some(mut p) = self.player.take() {
            let choices = shell.prefs_win.choices.clone();
            if p.show(ctx, shell, &self.store, &choices) {
                self.player = Some(p);
            }
        }
        let pal = shell.palette().clone();
        let look = shell.look();
        match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Idle => {}
            Stage::Copying { mut job, again } => {
                let step = job.step(&self.store.borrow(), SLICE);
                match step {
                    Copy::More | Copy::Restarted => {
                        self.stage = Stage::Copying { job, again };
                        ctx.request_repaint();
                    }
                    Copy::Done(mut snap) => {
                        name_after_file(&mut snap.doc, self.store.borrow().ui().file_path.as_deref());
                        self.open_dialog(*snap, None, again, shell);
                    }
                }
            }
            Stage::Dialog(mut d) => {
                // How shots of other sizes are joined is remembered (`artboards.fit`, `artboards.pictureSize`, `artboards.barColor`).
                let choices = shell.prefs_win.choices.clone();
                let words = |id: &str| choices.current_choice(id).unwrap_or_default();
                (d.atlas.fit, d.atlas.picture, d.atlas.bar) = (words("artboards.fit"), words("artboards.pictureSize"), words("artboards.barColor"));
                d.hide_name = shell.prefs.stream_safe && self.store.borrow().ui().file_path.is_some();
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                let out = dialog::show(ctx, &mut cx, &mut d, true);
                for (id, now) in [("artboards.fit", &d.atlas.fit), ("artboards.pictureSize", &d.atlas.picture)] {
                    if *now != words(id) {
                        choices.set_choice(id, Some(now));
                    }
                }
                if let Some(cmd) = d.way_cmd.take() {
                    self.apply_way(&mut d, cmd);
                }
                match out {
                    Out::Open => self.stage = Stage::Dialog(d),
                    Out::Close => {}
                    Out::Help => {
                        crate::app::help::ask(ctx, "exporting", None);
                        self.stage = Stage::Dialog(d);
                    }
                    Out::Export => self.ask_where(d, shell),
                }
            }
            Stage::AskingAs { rx, d, settings, plan } => match rx.try_recv() {
                Ok(answer) => self.pick_where(d, settings, plan, Some(answer == "zip")),
                Err(TryRecvError::Disconnected) => {
                    self.queue.clear();
                    self.all_total = 0;
                    self.stage = Stage::Dialog(d);
                }
                Err(TryRecvError::Empty) => {
                    self.stage = Stage::AskingAs { rx, d, settings, plan };
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            },
            Stage::Asking { rx, d, settings, plan } => match rx.try_recv() {
                Ok(Some(target)) => self.run(d, settings, plan, target),
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.queue.clear();
                    self.all_total = 0;
                    self.stage = Stage::Dialog(d);
                }
                Err(TryRecvError::Empty) => {
                    self.stage = Stage::Asking { rx, d, settings, plan };
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            },
            Stage::Running(run, keep) => {
                let p = run.progress.lock().unwrap().clone();
                let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
                self.quill.ensure(ctx);
                if dialog::progress(ctx, &mut cx, &run.title, p.done, p.total, &p.label, &run.summary, Some(&self.quill)) {
                    run.cancel.store(true, Ordering::Relaxed);
                }
                match run.rx.try_recv() {
                    Ok(done) => self.finished(run, done, shell),
                    Err(TryRecvError::Empty) => {
                        self.stage = Stage::Running(run, keep);
                        ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    }
                    Err(TryRecvError::Disconnected) => {}
                }
            }
        }
    }

    fn finished(&mut self, run: Run, done: Done, shell: &mut Shell) {
        let Done { snap, outcome } = done;
        let doc_id = fl_doc::jv::s(&snap.doc, "id").map(str::to_string);
        let back = |this: &mut Export, error: Option<String>| {
            let mut d = Box::new(Dialog::new(snap, run.settings.clone(), error));
            d.error = d.error.take();
            d.atlas = run.atlas.clone();
            this.stage = Stage::Dialog(d);
        };
        match outcome {
            Outcome::Written { w, notes, ms } => {
                log::info!("exported {} ({} frames, {} bytes) in {ms:.0} ms; the window drew {} frames meanwhile, the slowest {:.1} ms, {} over 20 ms", w.shown.display(), run.plan.count, w.bytes, self.frames, self.worst_ms, self.slow);
                (self.worst_ms, self.frames, self.slow) = (0.0, 0, 0);
                self.done += 1;
                self.saved.last = Some(run.settings.clone());
                self.saved.last_doc = doc_id;
                self.saved.last_dir = w.shown.parent().map(|p| p.to_string_lossy().into_owned());
                self.saved.save();
                let name = w.shown.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let shown: PathBuf = w.shown.clone();
                let more = if w.paths.len() > 1 { format!(" and {} more file{}", w.paths.len() - 1, if w.paths.len() == 2 { "" } else { "s" }) } else { String::new() };
                let said = match run.many {
                    Some((Items::Artboards, Mode::Atlas, n)) => format!("Exported {n} artboards onto {name}."),
                    Some((kind, Mode::Each, n)) => {
                        let what = items::said(kind, n, &run.settings.format);
                        if matches!(run.target, Target::File(_)) { format!("Exported {what} in {name}.") } else { format!("Exported {what}.") }
                    }
                    _ => format!("Exported {name}{more}."),
                };
                shell.asks.toast(&said, ToastOpts { kind: Some(AskKind::Success), action: Some(Action::new("Show in folder", move || show_in_folder(&shown))), duration_ms: Some(9000), ..Default::default() });
                if !notes.is_empty() {
                    shell.asks.toast(&notes.join(" "), ToastOpts { kind: Some(AskKind::Warn), duration_ms: Some(12_000), ..Default::default() });
                }
                self.stage = Stage::Idle;
                if !self.queue.is_empty() {
                    self.start_copy(false);
                } else if self.all_total > 1 {
                    let n = std::mem::take(&mut self.all_total);
                    shell.asks.toast(&format!("Sent out all {n} ways."), ToastOpts { kind: Some(AskKind::Success), ..Default::default() });
                }
            }
            Outcome::Cancelled | Outcome::Declined => {
                self.queue.clear();
                self.all_total = 0;
                back(self, None)
            }
            Outcome::Failed(e) => {
                self.queue.clear();
                self.all_total = 0;
                back(self, Some(e))
            }
        }
        let _ = (run.target, with_real_size, plan_export);
    }
}

/// The layers picked in the layer list that have a picture to export. None inside a symbol or a tile, whose layers aren't the drawing's.
fn picked_layers(s: &Store) -> Vec<String> {
    if s.nested_tag().is_some() || !fl_doc::jv::list(s.doc(), "editing").is_empty() {
        return Vec::new();
    }
    let can: Vec<&str> = fl_export::layer_export::layers_of(s.doc()).into_iter().map(|l| fl_doc::jv::s_or_empty(l, "id")).collect();
    fl_doc::layer_picks::picked(s.doc(), s.ui()).into_iter().filter(|id| can.contains(&id.as_str())).collect()
}

/// The settings of each way this drawing keeps, in the order they were saved (one that can't be read is left out).
fn saved_ways(doc: &Value) -> std::collections::VecDeque<ExportSettings> {
    fl_export::ways::ways_of(doc.get("exports")).iter().filter_map(|w| w.get("settings").cloned()).filter_map(|v| serde_json::from_value::<ExportSettings>(v).ok()).collect()
}

/// Asked on the worker's thread, when files that are already in the folder would be replaced (`files:writeMany`).
pub(in crate::app) fn confirm_replace(there: &[String]) -> bool {
    let message = if there.len() == 1 { format!("There's already a file called \"{}\" in that folder.", there[0]) } else { format!("{} of these files are already in that folder.", there.len()) };
    crate::app::files::picker::message().set_level(rfd::MessageLevel::Warning).set_title("Replace it?").set_description(format!("{message}\n\nReplace it with the new one?")).set_buttons(rfd::MessageButtons::YesNo).show() == rfd::MessageDialogResult::Yes
}
