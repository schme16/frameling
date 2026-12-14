//! Everything that happens around a release, kept apart from the drawing:
//!
//! - `update.rs`: looking for a newer Frameling, downloading it, checking it and swapping it in (check, download, verify, ask, restart).
//!   Off unless the build says `FRAMELING_UPDATES=1`.
//! - `report.rs` and `window.rs`: telling the makers what happened, with the same rules as today's: opt-in, read before it goes, the key only
//!   from the build environment (`FRAMELING_INGEST_KEY`).
//! - `crash.rs`: spotting that last time ended badly, noting what went wrong, and saving the drawing as the app stops.
//! - `card.rs`: the small card in the corner that asks about an update and says what a crash left.
//!
//! `Release` is the one thing the window holds. It registers `help.checkUpdates`, `help.sendReport` and `help.sendCrashNotes`, and
//! `frame` is called once a frame.

pub mod card;
pub mod crash;
pub mod offer;
pub mod report;
pub mod update;
pub mod window;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use egui::Context;
use serde_json::Value;

use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::prefs::widgets::Btn;
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;
use crate::app::shell::prefs::config_dir;
use card::{Pressed, Spec};
use crash::CrashNotes;
use window::{Facts, Mode, ReportWindow};

/// The choice that remembers a "No thanks" to the crash note (`beta.crashOffer`).
pub const CRASH_CHOICE: &str = "beta.crashOffer";

/// A little after start-up (so it never competes with opening a drawing), then twice a day.
const FIRST_LOOK_SECS: f64 = 20.0;
const EVERY_SECS: f64 = 12.0 * 3600.0;
/// Nobody is drawing: no button is down, and the last key or movement was a few seconds ago.
const QUIET_SECS: f64 = 5.0;
/// "Restart now" and then answering Cancel to the unsaved-changes question: the restart only still counts for this long.
const RESTART_WINDOW: Duration = Duration::from_secs(180);

/// The Preferences page asks for the report window by setting this (it has no way to reach the window itself).
pub static REPORT_REQUESTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug)]
enum Cmd {
    CheckUpdates,
    SendReport,
    SendCrashNotes,
    UndoSkip,
}

enum Phase {
    Idle,
    Checking { rx: Receiver<Result<update::Verdict, update::CheckError>>, manual: bool },
    /// A newer one was found by itself and waits for a calm moment.
    Waiting(Box<update::Release>),
    Asking(Box<update::Release>),
    Getting { release: Box<update::Release>, rx: Receiver<anyhow::Result<()>>, shared: Arc<update::Shared> },
    Ready { release: Box<update::Release> },
    Failed { release: Box<update::Release>, text: String },
}

pub struct Release {
    cmds: Rc<RefCell<Vec<Cmd>>>,
    dir: PathBuf,
    pid: u32,
    /// Everything here is off: a picture or measuring run, which must not leave a crash marker or put cards over what it shoots.
    quiet: bool,
    /// A card put up for a picture shows at once.
    quiet_demo: bool,
    phase: Phase,
    /// Put off for this run only ("Not right now").
    later: String,
    next_check: f64,
    last_beat: f64,
    last_input: f64,
    /// The crash note waiting to be shown, once the start screen has had a moment.
    crash_note: Option<CrashNotes>,
    crash_card: Option<CrashNotes>,
    /// Quill's offer after a crash (the card is for when he is switched off).
    offer: Option<offer::Offer>,
    win: ReportWindow,
    /// Quill's offer is waiting while the report window shows what would go.
    reading: bool,
    graphics: Option<String>,
    /// Set by "Restart now": the new copy is started when this one has closed.
    restart: Option<(update::Target, Instant)>,
}

/// What the window tells the release each frame.
pub struct Inputs<'a> {
    /// Egui's clock, in seconds.
    pub now: f64,
    /// The work the last run left, if the file side found some: its name and when it was copied (ms).
    pub found: Option<(String, f64)>,
    /// The open drawing's shape, built only when a report is.
    pub shape: &'a dyn Fn() -> Option<Value>,
    /// Nothing else is asking the person something.
    pub calm: bool,
}

impl Release {
    /// `quiet` is a harness run: no marker, no cards, no looking for updates.
    pub fn new(shell: &mut Shell, graphics: Option<String>, quiet: bool) -> Release {
        // `FRAMELING_RELEASE_DEMO=update|getting|ready|crash|report` puts one of the cards up for a picture. It leaves no marker.
        let demo = std::env::var("FRAMELING_RELEASE_DEMO").ok().filter(|d| !d.is_empty());
        let quiet = (quiet && demo.is_none()) || std::env::var_os("FRAMELING_NO_RELEASE_UI").is_some();
        let dir = config_dir().unwrap_or_else(|| std::env::temp_dir().join("frameling"));
        let pid = std::process::id();
        let cmds: Rc<RefCell<Vec<Cmd>>> = Rc::default();
        for (id, cmd) in [("help.checkUpdates", Cmd::CheckUpdates), ("help.sendReport", Cmd::SendReport), ("help.sendCrashNotes", Cmd::SendCrashNotes)] {
            let cmds = cmds.clone();
            shell.commands.register(id, Handler::new(move || cmds.borrow_mut().push(cmd)));
        }
        let mut crash_note = None;
        if !quiet && demo.is_none() {
            update::tidy_after_update();
            let verdict = crash::start_run(&dir, pid, env!("CARGO_PKG_VERSION"), &format!("{} {}", std::env::consts::OS, std::env::consts::ARCH), crash::now_ms(), &crash::pid_alive, crash::booted_at());
            crash::install_panic_hook(dir.clone(), pid);
            if let crash::Verdict::Crash(notes) = verdict {
                let said_no = shell.prefs_win.choices.remembered_choice(CRASH_CHOICE).as_deref() == Some("no");
                if notes.is_fresh(crash::now_ms()) && !said_no {
                    crash_note = Some(notes);
                }
            }
        }
        let mut release = Release {
            cmds,
            dir,
            pid,
            quiet,
            quiet_demo: demo.is_some(),
            phase: Phase::Idle,
            later: String::new(),
            next_check: FIRST_LOOK_SECS,
            last_beat: 0.0,
            last_input: 0.0,
            crash_note,
            crash_card: None,
            offer: None,
            win: ReportWindow::default(),
            reading: false,
            graphics,
            restart: None,
        };
        if let Some(d) = demo {
            release.demo(&d);
        }
        release
    }

    /// A card put up on purpose, for a picture (see `FRAMELING_RELEASE_DEMO`).
    fn demo(&mut self, which: &str) {
        let target = update::Target { kind: update::Kind::AppImage, path: "Frameling.AppImage".into(), restart: "Frameling.AppImage".into() };
        let asset = |name: &str| update::ApiAsset { name: name.into(), size: 80_000_000, browser_download_url: format!("https://github.com/x/y/releases/download/t/{name}") };
        let release = update::Release {
            version: update::Version::parse("0.2.0").expect("a version"),
            page: update::releases_page(),
            notes: "## What's new\n- Soft paint brushes now blend like wet paint\n- The timeline keeps up with long drawings\n- Lip sync reads Japanese\n- Fixed a blank canvas on some graphics cards\n".into(),
            plan: Some(update::Plan { asset: asset("frameling-0.2.0-linux-x86_64.AppImage"), sums: asset("frameling-0.2.0-SHA256SUMS.txt"), target }),
            why: String::new(),
        };
        let notes = CrashNotes { how: "killed".into(), started_at: crash::now_ms() - 600_000, version: env!("CARGO_PKG_VERSION").into(), platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH), events: vec![], facts: Some(crash::RunFacts { ran_minutes: Some(42), peak_mb: Some(1400), lowest_free_mb: Some(2100), restarted: false }) };
        match which {
            "update" => self.phase = Phase::Asking(Box::new(release)),
            "getting" => {
                let shared = Arc::new(update::Shared::default());
                shared.total.store(80_000_000, Ordering::Relaxed);
                shared.done.store(32_000_000, Ordering::Relaxed);
                let (tx, rx) = channel();
                // The sender is kept so the card stays on the download.
                std::mem::forget(tx);
                self.phase = Phase::Getting { release: Box::new(release), rx, shared };
            }
            "ready" => self.phase = Phase::Ready { release: Box::new(release) },
            "crash" => self.crash_note = Some(notes),
            "report" => self.win.open(Mode::Note),
            "crash-report" => self.win.open(Mode::Crash(notes)),
            _ => {}
        }
    }

    /// Hands over the drawing's emergency save (`Files::rescuer`), for the moment the app falls over.
    pub fn set_rescue(&self, f: Rc<dyn Fn() -> bool>) {
        if !self.quiet {
            crash::set_rescue(f);
        }
    }

    /// The window is closing properly: the run leaves no crash behind, and a pending restart starts the new copy.
    pub fn on_exit(&mut self) {
        if self.quiet {
            return;
        }
        crash::end_run(&self.dir, self.pid);
        if let Some((target, at)) = self.restart.take() {
            if at.elapsed() < RESTART_WINDOW {
                if let Err(e) = update::restart(&target) {
                    log::warn!("couldn't start the new copy: {e:#}");
                }
            }
        }
    }

    fn toast(shell: &Shell, good: Option<bool>, msg: &str) {
        let kind = match good {
            Some(true) => Kind::Success,
            Some(false) => Kind::Warn,
            None => Kind::Info,
        };
        shell.asks.toast(msg, ToastOpts { kind: Some(kind), ..Default::default() });
    }

    fn save_prefs(shell: &Shell) {
        crate::app::shell::prefs::save(&shell.prefs);
    }

    /// Once a frame.
    pub fn frame(&mut self, ctx: &Context, shell: &mut Shell, inp: &Inputs) {
        if self.quiet {
            return;
        }
        let touched = ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving() || i.pointer.any_down());
        if touched {
            self.last_input = inp.now;
        }
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if REPORT_REQUESTED.swap(false, Ordering::Relaxed) {
            self.win.open(Mode::Note);
        }
        let waiting = std::mem::take(&mut *self.cmds.borrow_mut());
        for c in waiting {
            self.run(c, ctx, shell);
        }
        if inp.now - self.last_beat >= crash::BEAT_SECS {
            self.last_beat = inp.now;
            crash::beat(&self.dir, self.pid, crash::sample_now());
            ctx.request_repaint_after(Duration::from_secs_f64(crash::BEAT_SECS));
        }
        self.update_frame(ctx, shell, inp, pointer_down);
        self.crash_frame(ctx, shell, inp);
        self.draw(ctx, shell, inp);
    }

    fn run(&mut self, c: Cmd, ctx: &Context, shell: &mut Shell) {
        match c {
            Cmd::CheckUpdates => self.check_by_hand(ctx, shell),
            // With the reports switched off the window says so and offers the switch.
            Cmd::SendReport => self.win.open(Mode::Note),
            Cmd::SendCrashNotes => match crash::read_last(&self.dir) {
                None => Self::toast(shell, None, "Nothing to send: Frameling closed properly the last time it was used."),
                Some(_) if !shell.prefs.beta_reports && report::can_send() => {
                    Self::toast(shell, None, "Reports to the makers are switched off. You can turn them on in Preferences, Diagnostics.");
                }
                // Quill comes back with the same notes, whatever was said before.
                Some(last) if report::can_send() && offer::face_for(shell.prefs.show_quill) == offer::Face::Quill => {
                    self.crash_card = None;
                    self.offer = Some(offer::Offer::new(last.notes, offer::Words::Ask));
                }
                Some(last) => self.win.open(Mode::Crash(last.notes)),
            },
            Cmd::UndoSkip => {
                shell.prefs.update_skipped.clear();
                Self::save_prefs(shell);
            }
        }
    }

    // ---------------------------------------------------------------- updates

    fn check_by_hand(&mut self, ctx: &Context, shell: &Shell) {
        if !update::enabled() {
            Self::toast(shell, None, "Updates are switched off in this copy of Frameling. Get a newer one from the releases page when you want it.");
            return;
        }
        if matches!(self.phase, Phase::Asking(_) | Phase::Getting { .. } | Phase::Ready { .. } | Phase::Failed { .. }) {
            return;
        }
        self.start_check(ctx, shell, true);
    }

    fn start_check(&mut self, ctx: &Context, shell: &Shell, manual: bool) {
        let (tx, rx) = channel();
        let (skipped, later) = (shell.prefs.update_skipped.clone(), self.later.clone());
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("update check".into())
            .spawn(move || {
                let _ = tx.send(update::check(&update::Env::from_process(), &skipped, &later, manual));
                ctx.request_repaint();
            })
            .ok();
        self.phase = Phase::Checking { rx, manual };
    }

    fn update_frame(&mut self, ctx: &Context, shell: &mut Shell, inp: &Inputs, pointer_down: bool) {
        // The quiet looking: only when this build can, and the person hasn't switched it off.
        if matches!(self.phase, Phase::Idle) && update::enabled() && shell.prefs.update_check && inp.now >= self.next_check {
            self.next_check = inp.now + EVERY_SECS;
            self.start_check(ctx, shell, false);
        }
        if matches!(self.phase, Phase::Idle) && update::enabled() && shell.prefs.update_check {
            ctx.request_repaint_after(Duration::from_secs_f64((self.next_check - inp.now).clamp(1.0, 3600.0)));
        }
        match &mut self.phase {
            Phase::Checking { rx, manual } => {
                let manual = *manual;
                match rx.try_recv() {
                    Ok(Ok(update::Verdict::Offer(r))) => self.phase = if manual { Phase::Asking(Box::new(r)) } else { Phase::Waiting(Box::new(r)) },
                    Ok(Ok(update::Verdict::Newest)) => {
                        if manual {
                            Self::toast(shell, Some(true), &format!("You're on the newest version ({}).", env!("CARGO_PKG_VERSION")));
                        }
                        self.phase = Phase::Idle;
                    }
                    Ok(Ok(update::Verdict::Skipped(r) | update::Verdict::Later(r))) => {
                        log::debug!("{} is out, and you said not yet", r.version.text());
                        self.phase = Phase::Idle;
                    }
                    Ok(Err(e)) => {
                        log::info!("update check: {}", e.detail());
                        if manual {
                            Self::toast(shell, Some(false), &format!("Couldn't check for updates. {e}"));
                        }
                        self.phase = Phase::Idle;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(_) => self.phase = Phase::Idle,
                }
            }
            Phase::Waiting(_) => {
                // At the first moment nobody is drawing and nothing else is asking something.
                let calm = inp.calm && !pointer_down && inp.now - self.last_input >= QUIET_SECS && !shell.asks.has_sheet();
                if calm {
                    if let Phase::Waiting(r) = std::mem::replace(&mut self.phase, Phase::Idle) {
                        self.phase = Phase::Asking(r);
                    }
                } else {
                    ctx.request_repaint_after(Duration::from_secs(2));
                }
            }
            Phase::Getting { rx, shared, release } => {
                ctx.request_repaint_after(Duration::from_millis(100));
                let _ = shared;
                match rx.try_recv() {
                    Ok(Ok(())) => {
                        let r = std::mem::replace(release, Box::new(placeholder()));
                        self.phase = Phase::Ready { release: r };
                    }
                    Ok(Err(e)) if e.downcast_ref::<update::Cancelled>().is_some() => self.phase = Phase::Idle,
                    Ok(Err(e)) => {
                        let r = std::mem::replace(release, Box::new(placeholder()));
                        log::warn!("the update failed: {e:#}");
                        self.phase = Phase::Failed { release: r, text: format!("Something went wrong while getting the update. {e}. Try again, or get it from the page.") };
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(_) => self.phase = Phase::Idle,
                }
            }
            _ => {}
        }
    }

    fn update_spec(&self) -> Option<(Spec, Vec<u8>)> {
        let current = env!("CARGO_PKG_VERSION");
        let mut s = Spec { id: "update".into(), icon: "info", ..Default::default() };
        match &self.phase {
            Phase::Asking(r) => {
                let (lines, more) = update::notes_lines(&r.notes, 12);
                s.title = format!("Frameling {} is out", r.version.text());
                s.paras = vec![format!("You have {current}. {}", if r.plan.is_some() { "Nothing is downloaded until you press Update now." } else { r.why.as_str() })];
                s.notes = lines;
                s.more_notes = more;
                s.buttons = vec![Btn::new("Skip this one").quiet(), Btn::new("Not right now"), Btn { primary: true, ..Btn::new(if r.plan.is_some() { "Update now" } else { "Open the page" }) }];
                s.escape = Some(1);
                Some((s, vec![]))
            }
            Phase::Getting { release, shared, .. } => {
                s.title = format!("Getting {}", release.version.text());
                s.paras = vec![match shared.stage() {
                    update::Stage::Downloading => "Keep drawing, nothing here stops you.".to_string(),
                    update::Stage::Checking => "Checking that it came through whole.".to_string(),
                    update::Stage::Installing => "Putting it in place.".to_string(),
                }];
                s.bar = Some(shared.percent());
                s.buttons = vec![Btn { enabled: shared.stage() != update::Stage::Installing, ..Btn::new("Cancel") }];
                Some((s, vec![]))
            }
            Phase::Ready { release } => {
                s.title = "Updated".into();
                s.icon = "check";
                s.paras = vec![format!("{} is in place. Restart to start using it. Your drawing comes back as it is, and Frameling asks about unsaved changes first.", release.version.text())];
                s.buttons = vec![Btn::new("Later"), Btn { primary: true, ..Btn::new("Restart now") }];
                Some((s, vec![]))
            }
            Phase::Failed { text, .. } => {
                s.title = "The update didn't go in".into();
                s.icon = "warning";
                s.paras = vec![text.clone()];
                s.buttons = vec![Btn::new("Close"), Btn { primary: true, ..Btn::new("Open the page") }];
                Some((s, vec![]))
            }
            _ => None,
        }
    }

    fn answer_update(&mut self, i: usize, ctx: &Context, shell: &mut Shell) {
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        match (phase, i) {
            (Phase::Asking(r), 0) => {
                shell.prefs.update_skipped = r.version.text().to_string();
                Self::save_prefs(shell);
                let cmds = self.cmds.clone();
                let action = Action::new("Undo", move || cmds.borrow_mut().push(Cmd::UndoSkip));
                shell.asks.toast(&format!("Skipped {}. A newer one will still be offered.", r.version.text()), ToastOpts { kind: Some(Kind::Info), action: Some(action), ..Default::default() });
            }
            (Phase::Asking(r), 1) => self.later = r.version.text().to_string(),
            (Phase::Asking(r), _) => match &r.plan {
                Some(_) => {
                    let (tx, rx) = channel();
                    let shared = Arc::new(update::Shared::default());
                    let (worker, ctx2, rel) = (shared.clone(), ctx.clone(), (*r).clone());
                    std::thread::Builder::new()
                        .name("update".into())
                        .spawn(move || {
                            let _ = tx.send(update::install(&update::Env::from_process(), &rel, &worker));
                            ctx2.request_repaint();
                        })
                        .ok();
                    self.phase = Phase::Getting { release: r, rx, shared };
                }
                None => {
                    open_url(&r.page);
                    self.later = r.version.text().to_string();
                }
            },
            (Phase::Getting { release, rx, shared }, _) => {
                // Cancel: the worker stops at its next read, and the card goes when it has.
                shared.cancel.store(true, Ordering::Relaxed);
                self.phase = Phase::Getting { release, rx, shared };
            }
            (Phase::Ready { release }, 1) => {
                if let Some(plan) = &release.plan {
                    self.restart = Some((plan.target.clone(), Instant::now()));
                    // The same way out as closing the window, so unsaved work is asked about first.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            (Phase::Ready { .. }, _) => {}
            (Phase::Failed { release, .. }, 1) => {
                open_url(&release.page);
                self.later = release.version.text().to_string();
            }
            (Phase::Failed { .. }, _) => {}
            (other, _) => self.phase = other,
        }
    }

    // ---------------------------------------------------------------- the crash note

    fn crash_frame(&mut self, ctx: &Context, shell: &Shell, inp: &Inputs) {
        // A moment after the start screen has found any work the last run left. It is a corner card, so it can sit beside the start screen.
        // Nothing else asks for a frame while the window is still, so the wait asks for one.
        if self.crash_note.is_some() && inp.now < 2.0 {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.crash_note.is_some() && self.crash_card.is_none() && (inp.now >= 2.0 || self.quiet_demo) {
            let notes = self.crash_note.take();
            // Quill tells you, or the plain card when he is switched off.
            match (offer::face_for(shell.prefs.show_quill), notes) {
                (offer::Face::Quill, Some(n)) => self.offer = Some(offer::Offer::new(n, offer::words_for(report::can_send(), shell.prefs.beta_reports))),
                (_, n) => self.crash_card = n,
            }
            crash::mark_offered(&self.dir);
        }
    }

    fn crash_spec(&self, shell: &Shell, found: &Option<(String, f64)>) -> Option<Spec> {
        let notes = self.crash_card.as_ref()?;
        let mut s = Spec { id: "crash".into(), icon: "warning", title: "Frameling stopped last time".into(), ..Default::default() };
        let mut paras = vec![format!("{} Sorry about that.", report::say_how(notes))];
        match found {
            Some((name, saved)) => paras.push(format!("Your drawing \"{name}\" was copied {} before it stopped. It is waiting on the start screen, so you can pick it up where you left off.", ago(crash::now_ms() as f64 - saved))),
            None => paras.push("There was no unsaved work to rescue.".to_string()),
        }
        let sends = report::can_send() && shell.prefs.beta_reports;
        if sends {
            paras.push("You decide whether to tell the makers. Nothing goes unless you press Send, and you read every word first.".to_string());
            s.buttons = vec![Btn::new("Don't offer again").quiet(), Btn::new("No thanks"), Btn { primary: true, ..Btn::new("Read the notes") }];
        } else {
            paras.push("This copy can't send reports, so the notes stay on this computer.".to_string());
            s.buttons = vec![Btn { primary: true, ..Btn::new("OK") }];
        }
        s.paras = paras;
        s.escape = Some(s.buttons.len().saturating_sub(if sends { 2 } else { 1 }));
        Some(s)
    }

    // ---------------------------------------------------------------- drawing

    fn draw(&mut self, ctx: &Context, shell: &mut Shell, inp: &Inputs) {
        let pal = shell.palette().clone();
        let look = shell.look();
        // One card at a time: an update that is being asked about or got first, then the crash note.
        if let Some((spec, _)) = self.update_spec() {
            if let Some(Pressed::Button(i)) = card::show(ctx, &pal, look, shell.icons_mut(), &spec) {
                self.answer_update(i, ctx, shell);
            }
        } else if let Some(spec) = self.crash_spec(shell, &inp.found) {
            if let Some(Pressed::Button(i)) = card::show(ctx, &pal, look, shell.icons_mut(), &spec) {
                let sends = report::can_send() && shell.prefs.beta_reports;
                let notes = self.crash_card.take();
                match (sends, i) {
                    (true, 0) => shell.prefs_win.choices.set_choice(CRASH_CHOICE, Some("no")),
                    (true, 2) => {
                        if let Some(n) = notes {
                            self.win.open(Mode::Crash(n));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.offer_frame(ctx, shell, inp);
        if self.win.open {
            let facts = Facts { shape: inp.shape, graphics: self.graphics.clone(), problems: crash_problems(&self.dir, self.pid) };
            let out = self.win.show(ctx, &pal, look, &mut shell.prefs, &facts);
            if out.prefs_changed {
                Self::save_prefs(shell);
            }
            if let Some((good, msg)) = out.toast {
                Self::toast(shell, Some(good), &msg);
            }
            // Sent from the report window: Quill is back to say thanks.
            if out.crash_sent {
                if let Some(o) = &mut self.offer {
                    o.phase = offer::Phase::Sent;
                    self.reading = false;
                }
            }
        }
        if self.reading && !self.win.open {
            self.reading = false;
        }
    }

    /// Quill's offer, while there is one. It steps aside while the report window is open, so what would go is all you see.
    fn offer_frame(&mut self, ctx: &Context, shell: &mut Shell, inp: &Inputs) {
        let Some(o) = &mut self.offer else { return };
        if self.reading {
            return;
        }
        o.poll(ctx);
        match offer::show(ctx, shell, o, &inp.found) {
            offer::Answer::Nothing => {}
            offer::Answer::Send => {
                let report = window::crash_report_for(&o.notes, &shell.prefs, self.graphics.clone());
                o.start_send(report, ctx);
            }
            offer::Answer::Read => {
                self.win.open(Mode::Crash(o.notes.clone()));
                self.reading = true;
            }
            offer::Answer::Learn => shell.open_help(Some("crash-notes"), None, None),
            offer::Answer::No { remember } => {
                if let Some(v) = offer::remembered_for(remember) {
                    shell.prefs_win.choices.set_choice(CRASH_CHOICE, Some(v));
                }
                self.offer = None;
            }
            offer::Answer::Close => self.offer = None,
        }
    }
}

/// What went wrong so far in this run, from its own marker (already made safe).
fn crash_problems(dir: &std::path::Path, pid: u32) -> Vec<String> {
    std::fs::read_to_string(dir.join(crash::MARKER_FILE)).ok().and_then(|t| crash::parse_marker(&t)).filter(|m| m.pid == pid).map(|m| m.events).unwrap_or_default()
}

fn placeholder() -> update::Release {
    update::Release { version: update::Version::current(), page: update::releases_page(), notes: String::new(), plan: None, why: String::new() }
}

/// "a few minutes", "2 hours", "3 days": how long ago, in words.
pub fn ago(ms: f64) -> String {
    let mins = (ms / 60_000.0).max(0.0) as u64;
    match mins {
        0 => "a moment".into(),
        1 => "a minute".into(),
        2..=59 => format!("{mins} minutes"),
        60..=119 => "an hour".into(),
        120..=2879 => format!("{} hours", mins / 60),
        _ => format!("{} days", mins / 1440),
    }
}

/// Opens an address in the person's browser. Only ever called with an address that came from this project's own releases.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let result = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = result {
        log::warn!("couldn't open {url}: {e}");
    }
}

#[cfg(test)]
mod tests;
