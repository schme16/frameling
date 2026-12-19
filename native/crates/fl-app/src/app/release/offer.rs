//! Quill after a crash (`CrashOffer.tsx`): a dazed Quill with swirly eyes meets you on the first start after Frameling fell over,
//! says what happened in two bubbles and, in a build that can send, asks whether to send the crash notes. He asks, you decide: nothing
//! goes unless you press **Send the notes**, and **Read what would go** shows the report word for word first (the report window).
//! With Quill switched off the plain corner card does this job instead (`Release::crash_spec`).

use std::sync::mpsc::{Receiver, channel};

use egui::{Context, Id, Key, Modifiers, Rect, vec2};

use super::crash::CrashNotes;
use super::report::{self, IngestReport, Outcome};
use crate::app::files::quill::{self, Qx};
use crate::app::files::ui;
use crate::app::mascot::lines;
use crate::app::mascot::stage;
use crate::app::mascot::timing::{Beat, to_beats_named};
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;

/// What he says, by what this copy can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    /// Asks whether to send the notes (`crash.offer`).
    Ask,
    /// This copy has no way to send: only says what happened (`crash.told`).
    Told,
    /// It could send, but reports are switched off: only says what happened (`crash.off`).
    Off,
}

/// Which of his lines fits: a build that can send with reports on asks; a build that can't, or has it switched off, only says.
pub fn words_for(can_send: bool, reports_on: bool) -> Words {
    match (can_send, reports_on) {
        (true, true) => Words::Ask,
        (true, false) => Words::Off,
        (false, _) => Words::Told,
    }
}

/// Who tells the person about a crash: Quill, or the plain card when he is switched off (Show Quill in Preferences).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Quill,
    Card,
}

pub fn face_for(show_quill: bool) -> Face {
    if show_quill { Face::Quill } else { Face::Card }
}

/// What "No thanks" remembers: with the box ticked, the choice `beta.crashOffer` becomes "no" and he stays away after a crash.
pub fn remembered_for(remember: bool) -> Option<&'static str> {
    remember.then_some("no")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Asking,
    Sending,
    Sent,
    /// The notes did not go: why, in plain words. Asking again is one press.
    Failed(String),
}

/// What the person pressed this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Nothing,
    Send,
    Read,
    /// "No thanks" (or Escape), with whether the box was ticked.
    No { remember: bool },
    /// OK or Close.
    Close,
    Learn,
}

pub struct Offer {
    pub notes: CrashNotes,
    pub words: Words,
    pub phase: Phase,
    /// The box under the buttons.
    pub remember: bool,
    rx: Option<Receiver<Outcome>>,
}

impl Offer {
    pub fn new(notes: CrashNotes, words: Words) -> Offer {
        Offer { notes, words, phase: Phase::Asking, remember: false, rx: None }
    }

    /// His words now: the offer (or what happened), and once the notes have gone his thanks.
    pub fn lines(&self) -> Vec<String> {
        let id = match (&self.phase, self.words) {
            (Phase::Sent, _) => "crash.sent",
            (_, Words::Ask) => "crash.offer",
            (_, Words::Told) => "crash.told",
            (_, Words::Off) => "crash.off",
        };
        lines::lines(id, &[])
    }

    /// Dazed until the notes go, then he cheers and settles.
    pub fn clip(&self) -> Vec<Beat> {
        if self.phase == Phase::Sent { to_beats_named("cheer", Some("idle")) } else { vec![Beat::new("dazed")] }
    }

    /// The offer is still a question: the box and the three buttons show.
    pub fn asks(&self) -> bool {
        self.words == Words::Ask && self.phase != Phase::Sent
    }

    /// The buttons, last (the one Enter presses) at the end.
    pub fn buttons(&self) -> Vec<&'static str> {
        match (&self.phase, self.asks()) {
            (Phase::Sent, _) => vec!["Close"],
            (_, false) => vec!["OK"],
            (Phase::Sending, true) => vec!["Read what would go", "No thanks", "Sending..."],
            (Phase::Failed(_), true) => vec!["Read what would go", "No thanks", "Try again"],
            (_, true) => vec!["Read what would go", "No thanks", "Send the notes"],
        }
    }

    /// Sends this report on its own thread. Only the report that was built from these notes.
    pub fn start_send(&mut self, report: IngestReport, ctx: &Context) {
        if self.phase == Phase::Sending {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("send crash notes".into())
            .spawn(move || {
                let _ = tx.send(report::send_report(&report));
                ctx.request_repaint();
            })
            .ok();
        self.rx = Some(rx);
        self.phase = Phase::Sending;
    }

    /// What the worker said, if it has.
    pub fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.rx = None;
                self.finished(result);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Err(_) => {
                self.rx = None;
                self.phase = Phase::Failed("The notes didn't go. Try again in a moment.".into());
            }
        }
    }

    pub fn finished(&mut self, result: Outcome) {
        self.phase = match result {
            Ok(()) => Phase::Sent,
            Err(f) => Phase::Failed(report::say_failure(&f)),
        };
    }
}

/// The note about a drawing that was saved as the app fell over, if one was: it waits on the start screen.
pub fn rescue_words(found: &Option<(String, f64)>, now_ms: f64) -> Option<String> {
    let (name, saved) = found.as_ref()?;
    Some(format!("Your drawing \"{name}\" was copied {} before it stopped. It is waiting on the start screen, so you can pick it up where you left off.", super::ago(now_ms - saved)))
}

const WIDTH: f32 = 560.0;

fn up_key() -> Id {
    Id::unique("crash-quill-up")
}

/// Is the dazed Quill on screen? The start screen's own Quill steps aside while he is, so there is only one of him.
pub fn is_up(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(up_key())).is_some_and(|f| f + 2 >= ctx.cumulative_pass_nr())
}

/// Draws him and his words, and says what was pressed. Nothing is sent from here.
pub fn show(ctx: &Context, shell: &mut Shell, o: &mut Offer, found: &Option<(String, f64)>) -> Answer {
    let (pal, look) = (shell.palette().clone(), shell.look());
    let m = look.metrics();
    ui::raise(ctx, "crash-quill");
    // The window is measured unseen on its first frame, so it asks for the next one itself.
    if ui::last_window_rect(ctx, "crash-quill").is_none() {
        ctx.request_repaint();
    }
    let (icons, q, on) = shell.icons_and_quill(ctx);
    let here = on && {
        stage::want(ctx, "dialog", "crash-quill");
        stage::holds(ctx, "dialog", "crash-quill")
    };
    if here {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(up_key(), pass));
    }
    let qx = Qx { on, here, q };
    let mut cx = Cx { pal: &pal, look, icons };
    let width = (ctx.content_rect().width() - 48.0).clamp(360.0, WIDTH);
    let inner = width - 44.0;
    let buttons = o.buttons();
    let sending = o.phase == Phase::Sending;
    let enter = ctx.input(|i| i.key_pressed(Key::Enter));
    let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let mut answer = Answer::Nothing;
    let texts = o.lines();
    let clip = o.clip();
    let rescue = rescue_words(found, super::crash::now_ms() as f64).filter(|_| o.phase != Phase::Sent);
    let failure = if let Phase::Failed(t) = &o.phase { Some(t.clone()) } else { None };
    let asks = o.asks();
    let mut remember = o.remember;
    ui::window(ctx, &mut cx, "crash-quill", width, true, |ui, cx| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 8 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::words(ui, "Frameling fell over", 800, 17.0, cx.pal.text, cx.look, inner);
            ui::gap(ui, 10.0);
            quill::says_many(ui, cx, &qx, inner, &texts, &clip, 96.0);
            if let Some(r) = &rescue {
                ui::gap(ui, 10.0);
                ui::words(ui, r, 400, m.fs_small, cx.pal.muted, cx.look, inner);
            }
            if let Some(f) = &failure {
                ui::gap(ui, 10.0);
                ui::words(ui, f, 400, m.fs_small, cx.pal.danger, cx.look, inner);
            }
        });
        ui::line(ui, cx.pal, width);
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
            ui.set_width(inner);
            let (row, _) = ui.allocate_exact_size(vec2(inner, m.control_h), egui::Sense::hover());
            let learn = ui::io_btn_size(ui, cx, "Learn more");
            if ui::io_button(ui, cx, Id::unique("crash-quill-learn"), Rect::from_min_size(row.min, learn), "Learn more", false, false) {
                answer = Answer::Learn;
            }
            // The last button is the main one, at the right edge; the others come to its left.
            let mut right = row.right();
            for (i, label) in buttons.iter().enumerate().rev() {
                let size = ui::io_btn_size(ui, cx, label);
                let r = Rect::from_min_size(egui::pos2(right - size.x, row.center().y - size.y / 2.0), size);
                right = r.left() - 8.0;
                let main = i + 1 == buttons.len();
                let pressed = ui::io_button(ui, cx, Id::unique(("crash-quill-button", i)), r, label, main, false) || (main && enter);
                if pressed && !(main && sending) {
                    answer = match (asks, i) {
                        (false, _) => Answer::Close,
                        (true, 0) => Answer::Read,
                        (true, 1) => Answer::No { remember },
                        (true, _) => Answer::Send,
                    };
                }
            }
            if asks {
                ui::gap(ui, 10.0);
                ui::tick(ui, cx, Id::unique("crash-quill-remember"), &mut remember, "Don't ask again after a crash. You can change this any time in Preferences, Behaviour.", 400, cx.pal.muted, m.fs_small);
            }
        });
    });
    o.remember = remember;
    if answer == Answer::Nothing && escape {
        answer = if asks { Answer::No { remember: false } } else { Answer::Close };
    }
    answer
}
