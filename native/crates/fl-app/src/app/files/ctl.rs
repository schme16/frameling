//! The file side's brain: what File > New, Open, Save, Save as, Send a copy, Close and Quit do, and the questions in between.
//!
//! Commands only push a request (they run between frames); `frame` takes the requests and does what a frame can: ask the
//! unsaved-changes question, copy the drawing a slice at a time, start the worker that writes, put the result where it goes (the
//! title's dot, the recent list, the autosave). The heavy part (squeezing and writing the file) is the worker's (`saver.rs`).
//! The windows that ask things are drawn by `dialogs.rs` and `sheet.rs` from the state kept here.

use super::dialogs::{self, ChoiceAsk, RecentList, RecoverList, Unsaved};
use super::disk::{electron_dir, now_ms};
use super::favourites;
use super::quill::Qx;
use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use super::names::{document_title, window_title};
use super::new_doc::{self, NewDoc};
use super::recent::RecentStore;
use super::recovery::{Autosaves, AutosaveMeta};
use super::saver::{Job, Outcome, Purpose, Worker, show_in_folder};
use super::pixel_chooser::{self, PixelChooser, PixelOut};
use super::sheet::{self, Sheet, SheetMode, SheetOut};
use super::snapshot::{Progress, SnapJob, slice_for};
use super::words::{SaveChoice, size_words};
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;
use crate::app::shell::prefs::config_dir;
use fl_doc::choices::Choices;
use fl_doc::registry::Command;
use fl_doc::store::{Store, UiPatch};
use fl_format::load::{Blobs, Loaded, load_file};
use serde_json::Value;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// How often unsaved work is copied aside (`AUTOSAVE_EVERY_MS`), and how long the drawing must have been still first.
pub const AUTOSAVE_EVERY: f64 = 60.0;
const STILL_FOR: f64 = 0.3;
/// A copy that keeps being started over because the drawing keeps changing is made whole after this many tries.
const GIVE_UP_AFTER: u32 = 6;

/// What a command asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    NewSheet { custom: bool },
    Examples,
    PixelChooser,
    Open,
    OpenRecent,
    Recover,
    Save,
    SaveAs,
    SendCopy,
    Close,
    Quit,
    /// Help > Show the welcome screen.
    Welcome,
}

/// What waits for the unsaved-changes question, and runs once it is answered.
pub enum After {
    /// A file that was read: put it in. `path` None is unsaved work with no file of its own.
    Load { path: Option<String>, loaded: Box<Loaded>, dirty: bool, recent: bool, hint: Option<String> },
    /// A new drawing from a card.
    Make { doc: Value, blobs: Blobs, label: String },
    /// Put the drawing away and go back to the start screen.
    CloseDrawing,
    Quit,
}

/// What the window itself has to do (Files cannot reach it).
pub enum HostAction {
    OpenDialog,
    Open(PathBuf),
    Hint(String),
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Save,
    Copy,
    /// A copy to send whose question about undo steps is still to ask: both sizes are made first.
    Measure,
    Autosave,
    Keep,
}

enum Busy {
    Idle,
    /// Asking the "undo steps in the file?" question before the copy is made.
    Asking { what: What, ask_where: bool, after: Option<After>, answer: Rc<RefCell<Option<String>>> },
    /// The question is up with the real sizes; the copy waits for its answer.
    Choosing { answer: Rc<RefCell<Option<String>>>, plain: Vec<u8>, full: Vec<u8>, snap: super::saver::SnapBox, suggested: String, start_dir: PathBuf, avoid: Option<String>, after: Option<After> },
    Copying { job: SnapJob, what: What, ask_where: bool, plain: bool, after: Option<After>, copy_doc: Option<Value>, tries: u32 },
    Writing { worker: Worker, what: What, after: Option<After>, doc_id: String },
}

/// When the window must look at the file side again after a frame.
#[derive(Debug, PartialEq, Eq)]
enum Wake {
    /// On the next frame (something is being made, or about to move on).
    Now,
    /// Not before this long (a question is up: the answer wakes the window itself, this is the safety net).
    After(std::time::Duration),
    /// Only when something else wakes it.
    Never,
}

/// How soon to look again: at once while a save, copy or search is under way, every 100 ms while only a question waits, and not at
/// all when nothing is going on.
fn wake_for(idle: bool, waiting_for_answer: bool, search_running: bool) -> Wake {
    if search_running || (!idle && !waiting_for_answer) {
        Wake::Now
    } else if waiting_for_answer {
        Wake::After(std::time::Duration::from_millis(100))
    } else {
        Wake::Never
    }
}

/// What the commands and the choices share with the window's frame.
#[derive(Default)]
struct Shared {
    cmds: RefCell<Vec<Cmd>>,
    ask: RefCell<Option<ChoiceAsk>>,
    /// The two sizes of the copy being sent (without and with the steps), while its question is up, so the answers can say them.
    sizes: std::cell::Cell<Option<(usize, usize)>>,
}

/// Work found after the app was closed the hard way.
pub struct Found {
    pub name: String,
    pub saved_at: f64,
    pub path: Option<String>,
    pub loaded: Box<Loaded>,
}

pub struct Files {
    store: Rc<RefCell<Store>>,
    ctx: egui::Context,
    shared: Rc<Shared>,
    choices: Choices,
    pub recent: RecentStore,
    autosaves: Autosaves,
    electron_autosaves: Option<Autosaves>,
    busy: Busy,
    queued: Option<(What, bool, Option<After>)>,
    /// A drawing went in while a window was being drawn: it closes.
    modal_closed: bool,
    /// A path to save to without asking (the save test).
    forced_path: Option<PathBuf>,
    pub unsaved: Option<Unsaved>,
    pub ask: Option<ChoiceAsk>,
    /// Removing one of Yours is being asked (`removeTemplate`).
    pub remove_template: Option<dialogs::RemoveTemplate>,
    pub modal: Modal,
    tz: jiff::tz::TimeZone,
    pub found: Option<Found>,
    found_rx: Option<Receiver<Option<Found>>>,
    /// Which version of the drawing the autosave copy has, and when it was last looked at.
    autosaved: Option<u64>,
    last_tick: f64,
    seen_version: u64,
    changed_at: f64,
    /// When the window last saw a key, a click or the pointer move (egui's clock), so a copy for a save can take longer slices while it is left alone.
    last_input: f64,
    title: String,
    /// The window may close now (it was asked, and answered, or there was nothing to ask).
    allow_close: bool,
    /// Wait for the worker, then close.
    quit_after_write: bool,
    /// The most a frame has been held by this file side, in milliseconds (for the timing report).
    pub worst_frame_ms: f64,
    saving_worst_ms: f64,
    saving_frames: u32,
    saving_over_20: u32,
    save_test: Option<PathBuf>,
    save_test_started: Option<std::time::Instant>,
    /// What the last save took.
    pub last_save: Option<SaveTiming>,
    pub app_version: String,
    /// Quill's picture and words, for the screens he is on.
    pub quill: super::quill::Quill,
    /// A save has just worked, and Quill hasn't been told yet. The window takes it each frame.
    pub saved_now: Option<SavedNow>,
}

/// What a save that worked tells Quill: the little picture for his room, when the drawing isn't empty.
pub struct SavedNow {
    pub made: Option<crate::app::more6::pet::made::MadePic>,
}

/// What a save cost, for `--save-timing` and the report.
#[derive(Clone, Debug)]
pub struct SaveTiming {
    pub bytes: usize,
    pub worker_ms: f64,
    pub slices: u32,
    pub worst_slice_ms: f64,
    pub restarts: u32,
}

pub enum Modal {
    None,
    Sheet(Box<Sheet>),
    Pixel(Box<PixelChooser>),
    Recent(Box<RecentList>),
    Recover(Box<RecoverList>),
}

fn docs_dir() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let d = home.join("Documents");
    if d.is_dir() { d } else { home }
}

impl Files {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, choices: Choices) -> Files {
        Files::with_dirs(ctx, store, choices, config_dir().unwrap_or_else(|| PathBuf::from(".")), electron_dir(), docs_dir())
    }

    /// With the folders given: this app's own, Electron's if it has one, and where the dialogs start.
    pub fn with_dirs(ctx: &egui::Context, store: Rc<RefCell<Store>>, choices: Choices, dir: PathBuf, electron: Option<PathBuf>, docs: PathBuf) -> Files {
        let recent = RecentStore::new(&dir, docs.clone());
        // First run: carry over what Electron's Frameling kept.
        if let Some(e) = &electron {
            recent.seed_from(e);
        }
        let mut f = Files {
            store,
            ctx: ctx.clone(),
            shared: Rc::new(Shared::default()),
            choices,
            recent,
            autosaves: Autosaves::new(dir.join("autosave")),
            electron_autosaves: electron.map(|e| Autosaves::new(e.join("autosave"))),
            busy: Busy::Idle,
            queued: None,
            modal_closed: false,
            forced_path: None,
            unsaved: None,
            ask: None,
            remove_template: None,
            modal: Modal::None,
            tz: jiff::tz::TimeZone::system(),
            found: None,
            found_rx: None,
            autosaved: None,
            last_tick: 0.0,
            seen_version: 0,
            changed_at: 0.0,
            last_input: 0.0,
            title: String::new(),
            allow_close: false,
            quit_after_write: false,
            worst_frame_ms: 0.0,
            saving_worst_ms: 0.0,
            saving_frames: 0,
            saving_over_20: 0,
            save_test: None,
            save_test_started: None,
            last_save: None,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            quill: super::quill::Quill::new(),
            saved_now: None,
        };
        f.look_for_lost_work();
        f
    }

    // ---------------------------------------------------------------- commands

    /// Hands the file commands to the shell, and the question for a choice that needs the person to answer.
    pub fn register(&self, shell: &mut Shell) {
        let table: [(&str, Cmd); 12] = [
            ("file.new", Cmd::NewSheet { custom: false }),
            ("file.newCustom", Cmd::NewSheet { custom: true }),
            ("file.openExample", Cmd::Examples),
            ("pixel.new", Cmd::PixelChooser),
            ("file.open", Cmd::Open),
            ("file.openRecent", Cmd::OpenRecent),
            ("file.recover", Cmd::Recover),
            ("file.save", Cmd::Save),
            ("file.saveAs", Cmd::SaveAs),
            ("file.sendCopy", Cmd::SendCopy),
            ("file.close", Cmd::Close),
            ("help.welcome", Cmd::Welcome),
        ];
        for (id, cmd) in table {
            let shared = self.shared.clone();
            shell.commands.register(id, Handler::new(move || shared.cmds.borrow_mut().push(cmd)));
        }
        // Quit lives in the File menu on Windows and Linux (the Mac has its own app menu). Today's catalogue is made where there is
        // no desktop, so it does not list it.
        if !cfg!(target_os = "macos") && shell.registry.get_command("file.quit").is_none() {
            let mut c = Command::new("file.quit", "Quit Frameling", "File");
            c.keys = Some(vec!["Mod+Q".into()]);
            c.description = Some("Close Frameling. It asks about anything unsaved first.".into());
            c.help = Some("saving-and-opening".into());
            c.keywords = Some(["exit", "close", "leave"].iter().map(|s| s.to_string()).collect());
            c.global = Some(true);
            shell.registry.register_command(c);
        }
        let shared = self.shared.clone();
        shell.commands.register("file.quit", Handler::new(move || shared.cmds.borrow_mut().push(Cmd::Quit)));
        // The asker: a question is shown as a sheet by `dialogs.rs`, and answers through the reply it was handed.
        let shared = self.shared.clone();
        self.choices.set_asker(Some(Rc::new(move |def, reply| {
            let mut def = def.clone();
            if let (true, Some((plain, full))) = (def.id == "send.history", shared.sizes.get()) {
                super::words::sized_history_details(&mut def, plain, full);
            }
            *shared.ask.borrow_mut() = Some(ChoiceAsk::new(def, reply));
        })));
    }

    pub fn context(&self) -> egui::Context {
        self.ctx.clone()
    }

    /// A question, a sheet or a list is up and waiting for an answer.
    pub fn dialog_up(&self) -> bool {
        self.ask.is_some() || self.shared.ask.borrow().is_some() || self.unsaved.is_some() || self.remove_template.is_some() || !matches!(self.modal, Modal::None)
    }

    /// Opens a window by name, for pictures (`--show`).
    pub fn show_named(&mut self, name: &str) {
        match name {
            "new" => self.push(Cmd::NewSheet { custom: false }),
            "custom" => self.push(Cmd::NewSheet { custom: true }),
            "welcome" => self.open_welcome(),
            "examples" => self.push(Cmd::Examples),
            "pixel" => self.push(Cmd::PixelChooser),
            "recent" => self.push(Cmd::OpenRecent),
            "recover" => self.push(Cmd::Recover),
            "copy" => {
                // For a picture of the question Send a copy asks: one undoable step first, so there is history to ask about.
                self.store.borrow_mut().update("Rename", |d| { d.set(&[], "name", serde_json::json!("Cat walk")); }, Default::default());
                self.push(Cmd::SendCopy);
            }
            "unsaved" => {
                let (name, never) = {
                    let s = self.store.borrow();
                    (document_title(s.ui().file_path.as_deref(), s.doc().get("name").and_then(Value::as_str).unwrap_or("")), s.ui().file_path.is_none())
                };
                self.unsaved = Some(Unsaved::new(name, never, After::CloseDrawing));
            }
            _ => {}
        }
    }

    /// Notes how long a whole frame took while something is being saved (the most it held the window).
    pub fn note_frame(&mut self, ms: f64) {
        if !matches!(self.busy, Busy::Idle) {
            self.saving_worst_ms = self.saving_worst_ms.max(ms);
            self.saving_frames += 1;
            if ms > 20.0 {
                self.saving_over_20 += 1;
            }
        }
    }

    /// Saves the open drawing to `path` once it is in, says what it cost, and quits (`--save-test`).
    pub fn start_save_test(&mut self, path: PathBuf) {
        self.save_test = Some(path);
    }

    pub fn push(&self, c: Cmd) {
        self.shared.cmds.borrow_mut().push(c);
    }

    /// The start screen, as Close drawing and a first start show it.
    pub fn open_welcome(&mut self) {
        self.modal = Modal::Sheet(Box::new(Sheet::new(SheetMode::Welcome, false, &self.recent_for_cards())));
    }

    fn recent_for_cards(&self) -> Vec<super::recent::RecentFile> {
        self.recent.list().into_iter().filter(|f| !f.missing).take(4).collect()
    }

    // ---------------------------------------------------------------- the frame

    /// Takes what was asked and moves what is in flight. Returns what the window has to do.
    pub fn frame(&mut self, shell: &mut Shell) -> Vec<HostAction> {
        let t0 = std::time::Instant::now();
        let mut acts = Vec::new();
        let (now, touched) = self.ctx.input(|i| (i.time, !i.events.is_empty() || i.pointer.is_moving() || i.pointer.any_down() || i.smooth_scroll_delta != egui::Vec2::ZERO));
        if touched {
            self.last_input = now;
        }
        self.watch_version(now);
        self.take_found(shell);
        // A choice asked from the file side (undo steps in the file?) is put up as a sheet.
        let waiting: Vec<Cmd> = std::mem::take(&mut *self.shared.cmds.borrow_mut());
        for c in waiting {
            // One thing at a time: a save in the middle of being made waits its turn.
            if matches!(c, Cmd::Save | Cmd::SaveAs | Cmd::SendCopy) && !matches!(self.busy, Busy::Idle) {
                if !matches!(self.busy, Busy::Writing { what: What::Autosave, .. } | Busy::Copying { what: What::Autosave, .. }) {
                    continue;
                }
                self.shared.cmds.borrow_mut().push(c);
                continue;
            }
            self.run_cmd(c, shell, &mut acts);
        }
        self.step_busy(shell, &mut acts);
        if matches!(self.busy, Busy::Idle) {
            if let Some((what, ask_where, after)) = self.queued.take() {
                self.begin(what, ask_where, after);
            }
        }
        self.save_test_frame(shell, &mut acts);
        self.autosave_tick(now);
        self.close_requested(&mut acts);
        self.sync_title();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.worst_frame_ms = self.worst_frame_ms.max(ms);
        match wake_for(matches!(self.busy, Busy::Idle), self.waiting_for_answer(), self.found_rx.is_some()) {
            Wake::Now => self.ctx.request_repaint(),
            Wake::After(d) => self.ctx.request_repaint_after(d),
            Wake::Never => {}
        }
        acts
    }

    /// `--save-test`: once a drawing is open, save it to the given file as Save would, report, and quit.
    fn save_test_frame(&mut self, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        let Some(path) = self.save_test.clone() else { return };
        let opened = self.store.borrow().ui().file_path.is_some();
        match (&self.save_test_started, matches!(self.busy, Busy::Idle)) {
            (None, true) if opened => {
                self.save_test_started = Some(std::time::Instant::now());
                self.saving_worst_ms = 0.0;
                self.forced_path = Some(path);
                self.begin(What::Save, false, None);
            }
            (Some(t0), true) => {
                let t = self.last_save.clone();
                let done = self.store.borrow().ui().file_path.as_deref().is_some_and(|p| Some(std::path::Path::new(p)) == self.save_test.as_deref());
                if done {
                    let total = t0.elapsed().as_secs_f64() * 1000.0;
                    let size = t.as_ref().map_or(0, |t| t.bytes);
                    eprintln!(
                        "save-test: {} bytes in {:.0} ms end to end; the copy took {} slices on the window thread, the longest {:.2} ms ({} restarts); the worker took {:.0} ms; frames while saving: {}, the longest {:.2} ms, {} over 20 ms",
                        size, total, t.as_ref().map_or(0, |t| t.slices), t.as_ref().map_or(0.0, |t| t.worst_slice_ms), t.as_ref().map_or(0, |t| t.restarts), t.as_ref().map_or(0.0, |t| t.worker_ms), self.saving_frames, self.saving_worst_ms, self.saving_over_20
                    );
                    self.save_test = None;
                    acts.push(HostAction::Quit);
                } else if !self.ctx.input(|i| i.viewport().close_requested()) {
                    // The save failed: say so and stop.
                    eprintln!("save-test: the save did not finish");
                    self.save_test = None;
                    acts.push(HostAction::Quit);
                }
                let _ = shell;
            }
            _ => {}
        }
    }

    fn watch_version(&mut self, now: f64) {
        let v = self.store.borrow().doc_version;
        if v != self.seen_version {
            self.seen_version = v;
            self.changed_at = now;
        }
    }

    fn run_cmd(&mut self, c: Cmd, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        match c {
            Cmd::NewSheet { custom } => self.modal = Modal::Sheet(Box::new(Sheet::new(SheetMode::New, custom, &self.recent_for_cards()))),
            Cmd::Examples => self.modal = Modal::Sheet(Box::new(Sheet::examples(&self.recent_for_cards()))),
            Cmd::PixelChooser => self.modal = Modal::Pixel(Box::new(PixelChooser::new())),
            Cmd::Open => acts.push(HostAction::OpenDialog),
            Cmd::OpenRecent => self.modal = Modal::Recent(Box::new(RecentList::new(&self.ctx, self.recent.list()))),
            Cmd::Recover => self.modal = Modal::Recover(Box::new(RecoverList::new(self.kept_copies()))),
            Cmd::Save => {
                let ask = self.store.borrow().ui().file_path.is_none();
                self.begin(What::Save, ask, None);
            }
            Cmd::SaveAs => self.begin(What::Save, true, None),
            Cmd::SendCopy => self.begin(What::Copy, true, None),
            Cmd::Close => self.guard(After::CloseDrawing, shell, acts),
            Cmd::Quit => self.guard(After::Quit, shell, acts),
            Cmd::Welcome => self.open_welcome(),
        }
    }

    // ---------------------------------------------------------------- saving

    /// Starts a save, a copy or an autosave: the question about undo steps first when there are some and nobody said what to do.
    fn begin(&mut self, what: What, ask_where: bool, after: Option<After>) {
        if !matches!(self.busy, Busy::Idle) {
            // One thing at a time: this goes when the one in the middle is done.
            self.queued = Some((what, ask_where, after));
            return;
        }
        let (has_steps, fits) = {
            let s = self.store.borrow();
            (s.nested_tag().is_none() && (s.can_undo() || s.can_redo()), fl_format::history::history_fits_file(s.doc()))
        };
        let id = match what {
            What::Save => Some("save.history"),
            What::Copy => Some("send.history"),
            _ => None,
        };
        // A copy with steps, asked for the first time: both sizes are made first, so the question can say them.
        if what == What::Copy && has_steps && fits && self.choices.remembered_choice("send.history").is_none() {
            let (job, copy_doc) = {
                let s = self.store.borrow();
                (SnapJob::begin(&s, true, 0), Some(self.copy_doc(&s)))
            };
            self.busy = Busy::Copying { job, what: What::Measure, ask_where, plain: false, after, copy_doc, tries: 0 };
            return;
        }
        let answer = Rc::new(RefCell::new(None));
        match id.filter(|_| has_steps && fits) {
            Some(id) => {
                let a = answer.clone();
                let ctx = self.ctx.clone();
                // An answer wakes the window, so it is picked up at once even though the window was resting while the question was up.
                let _ = self.choices.choose(id, move |v| {
                    *a.borrow_mut() = Some(v);
                    ctx.request_repaint();
                });
            }
            None => *answer.borrow_mut() = Some("plain".into()),
        }
        self.busy = Busy::Asking { what, ask_where, after, answer };
    }

    /// The drawing a copy is made of: the notes in it carry no names, unless the person asked to keep them.
    fn copy_doc(&self, s: &Store) -> Value {
        if self.choices.current_choice("send.names").as_deref() == Some("keep") { s.root_doc().into_owned() } else { super::words::with_names_off(&s.root_doc()) }
    }

    /// A question about the file is up and nobody has answered yet: nothing to do until a person does.
    fn waiting_for_answer(&self) -> bool {
        match &self.busy {
            Busy::Asking { answer, .. } | Busy::Choosing { answer, .. } => answer.borrow().is_none(),
            _ => false,
        }
    }

    fn step_busy(&mut self, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        match std::mem::replace(&mut self.busy, Busy::Idle) {
            Busy::Idle => {}
            Busy::Asking { what, ask_where, after, answer } => {
                let got = answer.borrow().clone();
                match got {
                    None => self.busy = Busy::Asking { what, ask_where, after, answer },
                    Some(v) => {
                        let steps = self.store.borrow().can_undo() || self.store.borrow().can_redo();
                        // Autosave and putting work aside always carry the steps; a save carries them when the person said so.
                        let plain = match what {
                            What::Autosave | What::Keep => false,
                            _ => !(steps && v == "keep"),
                        };
                        let keep_steps = !plain;
                        let (job, copy_doc) = {
                            let s = self.store.borrow();
                            // A copy to send leaves the names off its notes, unless the person asked to keep them.
                            let copy_doc = (what == What::Copy).then(|| self.copy_doc(&s));
                            (SnapJob::begin(&s, keep_steps, 0), copy_doc)
                        };
                        self.busy = Busy::Copying { job, what, ask_where, plain, after, copy_doc, tries: 0 };
                    }
                }
            }
            Busy::Choosing { answer, plain, full, snap, suggested, start_dir, avoid, after } => {
                let got = answer.borrow().clone();
                match got {
                    None => self.busy = Busy::Choosing { answer, plain, full, snap, suggested, start_dir, avoid, after },
                    Some(v) => {
                        self.shared.sizes.set(None);
                        let (bytes, left_out) = if v == "keep" { (full, None) } else { (plain.clone(), Some(full.len())) };
                        let _ = plain;
                        let ctx = self.ctx.clone();
                        let job = Job { purpose: Purpose::CopyBytes { suggested, start_dir, avoid, bytes, full: left_out }, snap: *snap.0, plain: true, app: self.app_version.clone() };
                        self.busy = Busy::Writing { worker: Worker::start(job, move || ctx.request_repaint()), what: What::Copy, after, doc_id: String::new() };
                    }
                }
            }
            Busy::Copying { mut job, what, ask_where, plain, after, copy_doc, tries } => {
                let budget = if tries >= GIVE_UP_AFTER || job.restarts() >= GIVE_UP_AFTER { Duration::from_secs(60) } else { slice_for(self.ctx.input(|i| i.time) - self.last_input) };
                let progress = job.step(&self.store.borrow(), budget);
                match progress {
                    Progress::More => self.busy = Busy::Copying { job, what, ask_where, plain, after, copy_doc, tries },
                    Progress::Restarted => {
                        // A drawing that keeps changing is not copied for an autosave; it is tried again a minute on.
                        if what == What::Autosave && job.restarts() > 2 {
                            return;
                        }
                        self.busy = Busy::Copying { job, what, ask_where, plain, after, copy_doc, tries: tries + 1 };
                    }
                    Progress::Done(snap) => self.start_worker(*snap, what, ask_where, plain, after, copy_doc, shell, acts),
                }
            }
            Busy::Writing { worker, what, after, doc_id } => match worker.poll() {
                None => self.busy = Busy::Writing { worker, what, after, doc_id },
                Some(out) => self.finished(out, what, after, doc_id, shell, acts),
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_worker(&mut self, snap: super::snapshot::Snapshot, what: What, ask_where: bool, plain: bool, after: Option<After>, copy_doc: Option<Value>, _shell: &mut Shell, acts: &mut Vec<HostAction>) {
        let (file_path, name, doc_id) = {
            let s = self.store.borrow();
            (s.ui().file_path.clone(), s.doc().get("name").and_then(Value::as_str).unwrap_or("Untitled").to_string(), s.doc().get("id").and_then(Value::as_str).unwrap_or("").to_string())
        };
        let start_dir = file_path.as_deref().and_then(|p| std::path::Path::new(p).parent().map(PathBuf::from)).unwrap_or_else(|| self.recent.last_dir());
        let meta = AutosaveMeta { name: name.clone(), file_path: file_path.clone(), doc_id: doc_id.clone() };
        let purpose = match what {
            What::Save => Purpose::Save { path: if let Some(p) = self.forced_path.take() { Some(p) } else if ask_where { None } else { file_path.clone().map(PathBuf::from) }, suggested: file_path.as_deref().map(|p| super::names::strip_ext(super::names::base_name(p))).unwrap_or(name.clone()), start_dir, old_path: file_path },
            What::Measure => Purpose::Measure { suggested: if name.is_empty() { "Untitled".into() } else { name }, start_dir, avoid: file_path, doc: copy_doc.unwrap_or_else(|| snap.doc.clone()) },
            What::Copy => Purpose::Copy { suggested: if name.is_empty() { "Untitled".into() } else { name }, start_dir, avoid: file_path, doc: copy_doc.unwrap_or_else(|| snap.doc.clone()) },
            What::Autosave => Purpose::Autosave { meta, dir: self.autosaves.dir().to_path_buf() },
            What::Keep => Purpose::Keep { meta, dir: self.autosaves.dir().to_path_buf() },
        };
        self.last_save = Some(SaveTiming { bytes: 0, worker_ms: 0.0, slices: snap.slices, worst_slice_ms: snap.worst_slice_ms, restarts: snap.restarts });
        if what == What::Keep {
            // The drawing is copied; what comes after can go ahead while the copy is written.
            if let Some(a) = after {
                self.run_after(a, acts);
            }
            let ctx = self.ctx.clone();
            self.busy = Busy::Writing { worker: Worker::start(Job { purpose, snap, plain, app: self.app_version.clone() }, move || ctx.request_repaint()), what, after: None, doc_id };
            return;
        }
        let ctx = self.ctx.clone();
        self.busy = Busy::Writing { worker: Worker::start(Job { purpose, snap, plain, app: self.app_version.clone() }, move || ctx.request_repaint()), what, after, doc_id };
    }

    fn finished(&mut self, out: Outcome, what: What, after: Option<After>, doc_id: String, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        match out {
            Outcome::Saved { path, bytes, ms, copy_id, version, note, made } => {
                let p = path.to_string_lossy().into_owned();
                {
                    let mut s = self.store.borrow_mut();
                    // If they kept drawing while the file was being written, the newest changes are not in it yet.
                    let unchanged = s.doc_version == version;
                    if let Some(id) = &copy_id {
                        s.set_doc_id(id);
                    }
                    if unchanged {
                        s.mark_saved(&p);
                    } else {
                        s.set_ui(UiPatch { file_path: Some(Some(p.clone())), ..Default::default() });
                    }
                }
                self.autosaves.clear();
                self.autosaved = None;
                // Whatever was set aside for this drawing is in the file now.
                self.autosaves.remove_kept(&doc_id);
                self.recent.add(&p);
                self.recent.remember_dir(&p);
                if let Some(t) = &mut self.last_save {
                    t.bytes = bytes;
                    t.worker_ms = ms;
                }
                shell.say(note.unwrap_or_else(|| "Saved.".to_string()));
                // Quill hears about it (`more6/pet`): the window hands it on.
                self.saved_now = Some(SavedNow { made });
                if let Some(a) = after {
                    self.run_after(a, acts);
                }
            }
            Outcome::Measured { plain, full, snap, suggested, start_dir, avoid } => {
                // Ask with the real sizes in the answers.
                self.shared.sizes.set(Some((plain.len(), full.len())));
                let answer = Rc::new(RefCell::new(None));
                let a = answer.clone();
                let ctx = self.ctx.clone();
                let _ = self.choices.choose("send.history", move |v| {
                    *a.borrow_mut() = Some(v);
                    ctx.request_repaint();
                });
                self.busy = Busy::Choosing { answer, plain, full, snap, suggested, start_dir, avoid, after };
            }
            Outcome::Copied { path, bytes, full } => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let more = full.map(|f| super::words::history_more(bytes, f)).unwrap_or_default();
                shell.say(format!("Saved a copy as {name} ({}), showing in your file manager now.{more}", size_words(bytes as f64)));
                show_in_folder(&path);
            }
            Outcome::Autosaved { version, .. } => self.autosaved = Some(version),
            Outcome::Kept => {}
            Outcome::Cancelled => {}
            Outcome::Failed(m) => {
                if what != What::Autosave {
                    shell.say(m);
                }
                self.quit_after_write = false;
            }
        }
        if self.quit_after_write && matches!(self.busy, Busy::Idle) {
            self.quit_after_write = false;
            acts.push(HostAction::Quit);
        }
    }

    // ---------------------------------------------------------------- the unsaved-changes question

    /// Makes it safe to replace the open drawing: when there is unsaved work it asks "Save changes?" first, and `after` runs once
    /// the answer is Save (and the save worked) or Don't save. Cancel drops it.
    pub fn guard(&mut self, after: After, _shell: &mut Shell, acts: &mut Vec<HostAction>) {
        let dirty = self.store.borrow().ui().dirty;
        if !dirty {
            return self.run_after(after, acts);
        }
        let (name, never) = {
            let s = self.store.borrow();
            (document_title(s.ui().file_path.as_deref(), s.doc().get("name").and_then(Value::as_str).unwrap_or("")), s.ui().file_path.is_none())
        };
        self.unsaved = Some(Unsaved::new(name, never, after));
    }

    /// The answer to the question.
    pub fn answered(&mut self, choice: SaveChoice, after: After, shell: &mut Shell, _acts: &mut Vec<HostAction>) {
        match choice {
            SaveChoice::Cancel => {}
            SaveChoice::Save => {
                let ask = self.store.borrow().ui().file_path.is_none();
                self.begin(What::Save, ask, Some(after));
            }
            SaveChoice::Discard => {
                // They chose to let the changes go. The work waits a week in Recover unsaved work, then the copy itself goes.
                if matches!(after, After::Quit) {
                    self.quit_after_write = true;
                    self.begin(What::Keep, false, None);
                } else {
                    self.begin(What::Keep, false, Some(after));
                }
            }
        }
        let _ = shell;
    }

    pub fn run_after(&mut self, after: After, acts: &mut Vec<HostAction>) {
        match after {
            After::Load { path, loaded, dirty, recent, hint } => {
                let l = *loaded;
                self.store.borrow_mut().load(l.doc, l.blobs, path.clone(), l.history);
                if dirty {
                    self.store.borrow_mut().set_ui(UiPatch { dirty: Some(true), ..Default::default() });
                }
                if let (Some(p), true) = (&path, recent) {
                    self.recent.add(p);
                    self.recent.remember_dir(p);
                }
                if let Some(h) = hint {
                    acts.push(HostAction::Hint(h));
                }
                self.modal = Modal::None;
                self.modal_closed = true;
            }
            After::Make { doc, blobs, label } => {
                self.store.borrow_mut().load(doc, blobs, None, None);
                self.modal = Modal::None;
                self.modal_closed = true;
                acts.push(HostAction::Hint(format!("A fresh {label} is ready. Have fun!")));
            }
            After::CloseDrawing => {
                // The drawing waits in Open recent. A save or an open already put it there; this moves it to the top.
                let path = self.store.borrow().ui().file_path.clone();
                if let Some(p) = path {
                    self.recent.add(&p);
                }
                let blank = new_doc::new_doc(&NewDoc { animated: Some(false), ..Default::default() });
                self.store.borrow_mut().load(blank, Blobs::new(), None, None);
                self.autosaves.clear();
                self.autosaved = None;
                self.open_welcome();
            }
            After::Quit => {
                if matches!(self.busy, Busy::Writing { .. }) {
                    self.quit_after_write = true;
                } else {
                    acts.push(HostAction::Quit);
                }
            }
        }
    }

    /// The window was asked to close (the button, Alt+F4): hold it and ask first when there is unsaved work.
    fn close_requested(&mut self, acts: &mut Vec<HostAction>) {
        if self.allow_close || !self.ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        let dirty = self.store.borrow().ui().dirty;
        if dirty || !matches!(self.busy, Busy::Idle) {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if dirty {
                if self.unsaved.is_none() {
                    let (name, never) = {
                        let s = self.store.borrow();
                        (document_title(s.ui().file_path.as_deref(), s.doc().get("name").and_then(Value::as_str).unwrap_or("")), s.ui().file_path.is_none())
                    };
                    self.unsaved = Some(Unsaved::new(name, never, After::Quit));
                }
            } else {
                // Something is still being written: it closes when that is done.
                self.quit_after_write = true;
            }
        }
        let _ = acts;
    }

    /// Whether a quit is waiting on something: the question about unsaved work, or a save that the quit follows.
    pub fn quit_waiting(&self) -> bool {
        let quit = |a: &Option<After>| matches!(a, Some(After::Quit));
        let busy = match &self.busy {
            Busy::Idle => false,
            Busy::Asking { after, .. } | Busy::Choosing { after, .. } | Busy::Copying { after, .. } | Busy::Writing { after, .. } => quit(after),
        };
        self.quit_after_write || busy || self.unsaved.as_ref().is_some_and(|u| quit(&u.after)) || self.queued.as_ref().is_some_and(|(_, _, a)| quit(a))
    }

    /// A picture or measuring run closes the window itself, with nothing to ask.
    pub fn never_ask_on_close(&mut self) {
        self.allow_close = true;
    }

    /// The window is going now: tell the close handling not to ask again.
    pub fn allow_close_now(&mut self) {
        self.allow_close = true;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    // ---------------------------------------------------------------- the autosave and what it leaves

    fn autosave_tick(&mut self, now: f64) {
        if now - self.last_tick < AUTOSAVE_EVERY {
            return;
        }
        if !matches!(self.busy, Busy::Idle) {
            return;
        }
        self.last_tick = now;
        let (dirty, version) = {
            let s = self.store.borrow();
            (s.ui().dirty, s.doc_version)
        };
        if !dirty || self.autosaved == Some(version) || now - self.changed_at < STILL_FOR {
            return;
        }
        self.begin(What::Autosave, false, None);
    }

    /// Looks for work the last run left, on a worker (the copy is read and checked as a file).
    fn look_for_lost_work(&mut self) {
        let dir = self.autosaves.dir().to_path_buf();
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("lost work".into())
            .spawn(move || {
                let saves = Autosaves::new(dir);
                let found = saves.read().and_then(|f| {
                    // The saved file was changed after the copy was made, so the copy is old news.
                    if f.file_modified_at.is_some_and(|m| m >= f.saved_at) {
                        saves.clear();
                        return None;
                    }
                    match load_file(&f.bytes) {
                        Ok(loaded) => Some(Found { name: if f.meta.name.is_empty() { "Untitled".into() } else { f.meta.name }, saved_at: f.saved_at, path: f.meta.file_path, loaded: Box::new(loaded) }),
                        Err(_) => {
                            saves.clear();
                            None
                        }
                    }
                });
                let _ = tx.send(found);
                ctx.request_repaint();
            })
            .ok();
        self.found_rx = Some(rx);
    }

    fn take_found(&mut self, _shell: &mut Shell) {
        let Some(rx) = &self.found_rx else { return };
        match rx.try_recv() {
            Ok(Some(f)) => {
                self.found = Some(f);
                self.found_rx = None;
                // The start screen shows it as its first card.
                if matches!(self.modal, Modal::None) {
                    self.open_welcome();
                }
            }
            Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.found_rx = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Brings the found work back, as unsaved work (Restore).
    pub fn restore_found(&mut self, acts: &mut Vec<HostAction>) {
        if let Some(f) = self.found.take() {
            self.run_after(After::Load { path: f.path, loaded: f.loaded, dirty: true, recent: false, hint: Some("Your work is back. It is still unsaved.".into()) }, acts);
        }
    }

    /// Leaves it in Recover unsaved work and stops offering it.
    pub fn dismiss_found(&mut self) {
        if let Some(f) = self.found.take() {
            // The copy stays where it is until it is put aside, which happens when the app starts again or the work is saved.
            let _ = f;
            self.autosaves.keep(None, now_ms());
            self.autosaves.clear();
        }
    }

    /// Everything put aside, from this app and from Electron's, newest first.
    pub fn kept_copies(&self) -> Vec<KeptRow> {
        let now = now_ms();
        let mut rows: Vec<KeptRow> = self.autosaves.list_kept(now).into_iter().map(|k| KeptRow { k, native: true }).collect();
        if let Some(e) = &self.electron_autosaves {
            // Only the ones this app has no copy of: the same drawing put aside by both keeps the newer.
            for k in e.list_kept(now) {
                match rows.iter_mut().find(|r| r.k.id == k.id) {
                    Some(r) if r.k.kept_at >= k.kept_at => {}
                    Some(r) => *r = KeptRow { k, native: false },
                    None => rows.push(KeptRow { k, native: false }),
                }
            }
        }
        rows.sort_by(|a, b| b.k.kept_at.total_cmp(&a.k.kept_at));
        rows
    }

    pub fn read_kept(&self, row: &KeptRow) -> Option<(Vec<u8>, AutosaveMeta)> {
        if row.native { self.autosaves.read_kept(&row.k.id) } else { self.electron_autosaves.as_ref()?.read_kept(&row.k.id) }
    }

    pub fn remove_kept(&self, row: &KeptRow) {
        if row.native {
            self.autosaves.remove_kept(&row.k.id);
        } else if let Some(e) = &self.electron_autosaves {
            e.remove_kept(&row.k.id);
        }
    }

    /// Opens a kept copy: it comes back as unsaved work with no file, so Save asks where to put it.
    pub fn open_kept(&mut self, row: &KeptRow) -> Result<Box<Loaded>, String> {
        let (bytes, _) = self.read_kept(row).ok_or("Frameling could not find that copy any more.")?;
        fl_format::load::load_file_packed(&bytes).map(Box::new).map_err(|e| e.message)
    }

    // ---------------------------------------------------------------- the title

    fn sync_title(&mut self) {
        let t = {
            let s = self.store.borrow();
            window_title(s.ui().dirty, &document_title(s.ui().file_path.as_deref(), s.doc().get("name").and_then(Value::as_str).unwrap_or("")))
        };
        if t != self.title {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.clone()));
            self.title = t;
        }
    }

#[cfg_attr(not(test), allow(dead_code))]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Whether anything is being copied or written, for a harness to wait on.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn idle(&self) -> bool {
        matches!(self.busy, Busy::Idle)
    }
}

/// One copy put aside, and whose folder it is in.
#[derive(Clone, Debug)]
pub struct KeptRow {
    pub k: super::recovery::Kept,
    pub native: bool,
}

#[cfg(test)]
#[path = "ctl_tests.rs"]
mod tests;

#[path = "ctl_show.rs"]
mod show_ui;

#[path = "ctl_rescue.rs"]
mod rescue;
