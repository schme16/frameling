//! Timelapse of a drawing session (`src/timelapse/`): while it is on, a small picture of the drawing is kept now and then, written to a
//! folder as it goes. It only READS the drawing (it draws a copy and never touches the document or the history); nothing is saved in
//! the .frameling file. A red badge shows the whole time, and `timelapse.export` turns the pictures into a video.
//!
//! - `fl_export::timelapse` is the maths (when to take one, how big, how many are kept, which make the video), held to today's.
//! - `take.rs` takes one picture on a worker thread; `library.rs` is the folder; `video.rs` makes the file; `ui.rs` is the badge and the
//!   "Make a timelapse video" window.

mod library;
mod take;
mod ui;
mod video;

#[cfg(test)]
mod tests;

use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use crate::app::files::saver::show_in_folder;
use crate::app::files::snapshot::{Progress as Copy, SLICE, SnapJob, Snapshot};
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use fl_doc::choices::{AskOpts, Choices, Gently};
use fl_doc::store::Store;
use fl_export::timelapse::{in_order, latest_session, limits_for, over_bound, parse_picture_id, picture_id, session_name, stale_ids, thin, when_to_take, words, Kept, When, WhenFacts, START_GAP_MS};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Recording,
    Paused,
}

#[derive(Clone, Debug)]
enum Cmd {
    Toggle,
    Pause,
    Export,
    Clear,
    /// Start for real, carrying on with the pictures from last time or not.
    Begin(bool),
    /// Stop, with a first line for the toast (None for the usual one).
    Stop(Option<String>),
    /// Throw the pictures away without saying so (after a video, when that is what was chosen).
    Quiet,
}

#[derive(Default)]
struct Shared {
    cmds: RefCell<Vec<Cmd>>,
    recording: Cell<bool>,
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// A picture on its way: the drawing is being copied, then drawn on a worker thread.
enum Step {
    Idle,
    Copying(SnapJob),
    Drawing { rx: Receiver<Result<take::Taken, String>>, version: u64 },
}

pub struct Timelapse {
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    choices: Option<Choices>,
    ctx: egui::Context,
    status: Status,
    kept: Vec<Kept>,
    session: String,
    seq: u64,
    size: Option<(u32, u32)>,
    gap_ms: f64,
    /// The store's version when the last picture was started, so only a change after it counts.
    last_version: Option<u64>,
    last_hash: Option<u32>,
    last_taken_at: Option<f64>,
    started_at: f64,
    doc_id: String,
    doc_name: String,
    step: Step,
    /// Stopping: the line to say first. The last picture is taken before it ends.
    stopping: Option<Option<String>>,
    final_done: bool,
    stopped_paused: bool,
    /// Pictures from an earlier run, found when the app started (so the menu can offer them).
    waiting: usize,
    window: Option<ui::Window>,
}

impl Timelapse {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>) -> Timelapse {
        let mut t = Timelapse {
            shared: Rc::new(Shared::default()),
            store,
            choices: None,
            ctx: ctx.clone(),
            status: Status::Off,
            kept: vec![],
            session: String::new(),
            seq: 0,
            size: None,
            gap_ms: START_GAP_MS,
            last_version: None,
            last_hash: None,
            last_taken_at: None,
            started_at: 0.0,
            doc_id: String::new(),
            doc_name: String::new(),
            step: Step::Idle,
            stopping: None,
            final_done: false,
            stopped_paused: false,
            waiting: 0,
            window: None,
        };
        t.look_for_waiting();
        t
    }

    /// The four palette commands, with today's ids (`src/timelapse/commands.ts`).
    pub fn register(&mut self, shell: &mut Shell) {
        self.choices = Some(shell.prefs_win.choices.clone());
        for (id, cmd) in [("timelapse.record", Cmd::Toggle), ("timelapse.pause", Cmd::Pause), ("timelapse.export", Cmd::Export), ("timelapse.clear", Cmd::Clear)] {
            let shared = self.shared.clone();
            let mut h = Handler::new(move || shared.cmds.borrow_mut().push(cmd.clone()));
            if id == "timelapse.record" {
                let on = self.shared.clone();
                h = h.checked(move || on.recording.get());
            }
            shell.commands.register(id, h);
        }
    }

    /// For pictures of the window (`--show timelapse`, `--show timelapse:controls`, `--show timelapse:video`).
    pub fn show_named(&mut self, name: &str) {
        let what = name.split_once(':').map(|(_, w)| w).unwrap_or("video");
        if what == "controls" {
            self.shared.cmds.borrow_mut().push(Cmd::Begin(false));
        } else {
            self.shared.cmds.borrow_mut().push(Cmd::Export);
        }
    }

    // ---------------------------------------------------------------- what is on disk

    fn look_for_waiting(&mut self) {
        let found = latest_session(&library::list());
        if self.status == Status::Off {
            self.kept = found.map(|f| f.pictures).unwrap_or_default();
            self.waiting = self.kept.len();
        }
    }

    fn clear_all(&mut self) {
        library::clear(None);
        self.kept.clear();
        self.waiting = 0;
    }

    fn doc_now(&self) -> (String, String) {
        let st = self.store.borrow();
        (fl_doc::jv::s_or_empty(st.doc(), "id").to_string(), crate::app::files::names::document_title(st.ui().file_path.as_deref(), fl_doc::jv::s_or_empty(st.doc(), "name")))
    }

    fn version(&self) -> u64 {
        self.store.borrow().doc_version
    }

    fn changed(&self) -> bool {
        self.last_version != Some(self.version())
    }

    fn busy(&self) -> bool {
        !matches!(self.step, Step::Idle)
    }

    // ---------------------------------------------------------------- start, pause, stop

    fn begin(&mut self, carry_on: bool, shell: &mut Shell) {
        if self.status != Status::Off {
            return;
        }
        let entries = library::list();
        let found = latest_session(&entries);
        if let Some(f) = &found {
            // Older sessions always go, and so do pictures past their time.
            library::clear(Some(&f.others));
            if !carry_on {
                library::clear(Some(&f.pictures.iter().map(|k| k.id.clone()).collect::<Vec<_>>()));
            }
        }
        library::clear(Some(&stale_ids(&library::list(), now_ms())));
        let now = now_ms();
        self.kept = vec![];
        self.size = None;
        // `FRAMELING_TIMELAPSE_GAP_MS` shortens the gap, for clips and checks.
        self.gap_ms = std::env::var("FRAMELING_TIMELAPSE_GAP_MS").ok().and_then(|v| v.parse::<f64>().ok()).filter(|g| *g > 0.0).unwrap_or(START_GAP_MS);
        self.last_hash = None;
        self.last_version = None;
        self.last_taken_at = None;
        self.session = session_name(now);
        self.seq = 0;
        if let (true, Some(f)) = (carry_on, found.filter(|f| !f.pictures.is_empty())) {
            self.session = f.session;
            self.kept = in_order(&f.pictures);
            self.seq = self.kept.iter().filter_map(|k| parse_picture_id(&k.id)).map(|(_, n)| n).max().map_or(0, |n| n + 1);
            self.size = library::read(&self.kept[0].id).and_then(|b| fl_export::stills::decode_webp(&b)).map(|i| (i.width, i.height));
        }
        let (id, name) = self.doc_now();
        (self.doc_id, self.doc_name) = (id, name);
        self.started_at = now;
        self.status = Status::Recording;
        self.shared.recording.set(true);
        self.stopping = None;
        self.final_done = false;
        self.waiting = 0;
        let _ = shell;
        self.ctx.request_repaint();
    }

    fn pause(&mut self, shell: &mut Shell) {
        match self.status {
            Status::Off => {
                shell.asks.toast("No timelapse is recording. Press Record a timelapse to start one.", ToastOpts { kind: Some(AskKind::Info), ..Default::default() });
            }
            Status::Recording => self.status = Status::Paused,
            Status::Paused => {
                // What was drawn while paused is not shown until the next change, so the video skips it.
                self.last_version = Some(self.version());
                self.status = Status::Recording;
            }
        }
    }

    fn toggle(&mut self, shell: &mut Shell) {
        if self.status != Status::Off {
            self.shared.cmds.borrow_mut().push(Cmd::Stop(None));
            return;
        }
        let found = latest_session(&library::list()).filter(|f| !f.pictures.is_empty());
        if found.is_some() {
            // Pictures from an earlier timelapse are waiting: carry on with them or start new. Nothing is lost unless they say so.
            let shared = self.shared.clone();
            let ctx = self.ctx.clone();
            let asked = match &self.choices {
                Some(c) => c.choose("timelapse.startAgain", move |v| {
                    shared.cmds.borrow_mut().push(Cmd::Begin(v == "continue"));
                    ctx.request_repaint();
                }),
                None => Err(String::new()),
            };
            if asked.is_err() {
                self.shared.cmds.borrow_mut().push(Cmd::Begin(false));
            }
        } else {
            self.begin(false, shell);
        }
    }

    // ---------------------------------------------------------------- taking pictures

    fn tick(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        if self.status == Status::Off {
            return;
        }
        // Another drawing opened: this timelapse is of the one before, so it stops (the pictures stay for exporting).
        if self.stopping.is_none() && self.doc_now().0 != self.doc_id {
            self.final_done = true;
            self.stopping = Some(Some("You opened another drawing, so the timelapse stopped.".into()));
        }
        // A picture in the works.
        match std::mem::replace(&mut self.step, Step::Idle) {
            Step::Idle => {}
            Step::Copying(mut job) => {
                let got = job.step(&self.store.borrow(), SLICE);
                match got {
                    Copy::More | Copy::Restarted => {
                        self.step = Step::Copying(job);
                        ctx.request_repaint();
                    }
                    Copy::Done(snap) => self.draw(*snap),
                }
            }
            Step::Drawing { rx, version } => match rx.try_recv() {
                Ok(r) => self.taken(r),
                Err(TryRecvError::Empty) => {
                    self.step = Step::Drawing { rx, version };
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
                Err(TryRecvError::Disconnected) => {}
            },
        }
        if self.busy() {
            return;
        }
        if let Some(why) = self.stopping.clone() {
            // The ending matters most in a timelapse, so a change still waiting out the gap is taken now.
            if !self.final_done && !self.stopped_paused && self.changed() {
                self.final_done = true;
                self.start_copy();
            } else {
                self.finish(why, shell);
            }
            return;
        }
        let facts = WhenFacts { changed: self.changed(), last_at: self.last_taken_at, now: now_ms(), gap_ms: self.gap_ms, busy: false, paused: self.status == Status::Paused };
        match when_to_take(&facts) {
            When::Take => self.start_copy(),
            When::Wait(Some(ms)) => ctx.request_repaint_after(std::time::Duration::from_millis(ms.max(30.0) as u64)),
            When::Wait(None) => {}
        }
    }

    fn start_copy(&mut self) {
        let job = SnapJob::begin(&self.store.borrow(), false, 0);
        self.step = Step::Copying(job);
        self.ctx.request_repaint();
    }

    fn draw(&mut self, snap: Snapshot) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (size, hash, ctx, version) = (self.size, self.last_hash, self.ctx.clone(), snap.version);
        std::thread::Builder::new()
            .name("timelapse".into())
            .spawn(move || {
                let _ = tx.send(take::take(&snap, size, hash));
                ctx.request_repaint();
            })
            .expect("a thread to draw on");
        self.last_version = Some(version);
        self.step = Step::Drawing { rx, version };
    }

    fn taken(&mut self, r: Result<take::Taken, String>) {
        // A picture that could not be made is just a gap; recording carries on.
        let Ok(t) = r else {
            self.last_taken_at = Some(now_ms());
            return;
        };
        self.size = Some(t.size);
        self.last_taken_at = Some(now_ms());
        // Something changed that does not show (a layer's name): no picture, but the clock still counts.
        let Some(bytes) = t.webp else { return };
        self.last_hash = Some(t.hash);
        let id = picture_id(&self.session, self.seq);
        self.seq += 1;
        if library::write(&id, &bytes).is_ok() {
            self.kept.push(Kept { id, at: now_ms(), bytes: bytes.len() as u64 });
        }
        let limits = limits_for();
        if over_bound(&self.kept, &limits) {
            let (drop, gap) = thin(&self.kept, &limits, self.gap_ms);
            self.gap_ms = gap;
            for d in &drop {
                library::remove(d);
            }
            self.kept.retain(|k| !drop.contains(&k.id));
        }
    }

    fn finish(&mut self, why: Option<String>, shell: &mut Shell) {
        self.status = Status::Off;
        self.shared.recording.set(false);
        self.stopping = None;
        self.waiting = self.kept.len();
        let n = self.kept.len();
        let info = ToastOpts { kind: Some(AskKind::Info), ..Default::default() };
        if n == 0 {
            let msg = match why {
                Some(w) => format!("{w} Nothing was recorded."),
                None => "The timelapse stopped. Nothing was recorded.".into(),
            };
            shell.asks.toast(&msg, info);
            return;
        }
        let span = (self.kept[n - 1].at - self.kept[0].at) / 1000.0;
        let msg = format!("{}{n} {} over {}.", why.map(|w| format!("{w} ")).unwrap_or_else(|| "The timelapse stopped. ".into()), if n == 1 { "picture" } else { "pictures" }, words(span));
        let shared = self.shared.clone();
        shell.asks.toast(&msg, ToastOpts { kind: Some(AskKind::Success), action: Some(Action::new("Make the video", move || shared.cmds.borrow_mut().push(Cmd::Export))), duration_ms: Some(9000), ..Default::default() });
    }

    // ---------------------------------------------------------------- every frame

    /// Once a frame: the commands, the picture in the works, then the badge and the window.
    pub fn show(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        let cmds: Vec<Cmd> = std::mem::take(&mut *self.shared.cmds.borrow_mut());
        for c in cmds {
            match c {
                Cmd::Toggle => self.toggle(shell),
                Cmd::Pause => self.pause(shell),
                Cmd::Begin(carry) => self.begin(carry, shell),
                Cmd::Stop(why) => {
                    if self.status != Status::Off && self.stopping.is_none() {
                        self.stopped_paused = self.status == Status::Paused;
                        self.stopping = Some(why);
                    }
                }
                Cmd::Clear => {
                    if self.status != Status::Off {
                        shell.asks.toast("Stop the timelapse first.", ToastOpts { kind: Some(AskKind::Info), ..Default::default() });
                    } else {
                        let n = self.kept.len().max(latest_session(&library::list()).map_or(0, |f| f.pictures.len()));
                        self.clear_all();
                        let msg = if n > 0 { "Threw away the timelapse pictures." } else { "There were no timelapse pictures to throw away." };
                        shell.asks.toast(msg, ToastOpts { kind: Some(AskKind::Info), ..Default::default() });
                    }
                }
                Cmd::Quiet => self.clear_all(),
                Cmd::Export => {
                    if self.window.is_none() {
                        self.look_for_waiting();
                        self.window = Some(ui::Window::new());
                    }
                }
            }
        }
        self.tick(ctx, shell);
        ui::show(self, ctx, shell);
    }

    /// The pictures the window makes the video from: the ones being kept, else the newest session on disk.
    fn pictures(&self) -> Vec<Kept> {
        if self.status != Status::Off {
            return self.kept.clone();
        }
        latest_session(&library::list()).map(|f| f.pictures).unwrap_or_default()
    }

    /// After the video: keep the pictures or clear them, asked once and then remembered (Preferences > Behaviour).
    fn after_video(&self) {
        let shared = self.shared.clone();
        let Some(choices) = &self.choices else { return };
        let _ = choices.with_choice(
            "timelapse.afterExport",
            move |v| {
                if v == "clear" {
                    shared.cmds.borrow_mut().push(Cmd::Quiet);
                }
            },
            &AskOpts { gently: Some(Gently::Yes), ..Default::default() },
        );
    }

    fn exported(&self, shell: &mut Shell, target: std::path::PathBuf) {
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        shell.asks.toast(&format!("Exported {name}."), ToastOpts { kind: Some(AskKind::Success), action: Some(Action::new("Show in folder", move || show_in_folder(&target))), duration_ms: Some(9000), ..Default::default() });
        self.after_video();
    }
}
