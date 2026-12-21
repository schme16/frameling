//! The window for telling the makers what happened (`BetaPanel.tsx` and `CrashOffer.tsx`), in one of two ways: you write a note, or you
//! read the notes of the last crash. Either way **nothing goes until you have read it**: the Send button stays shut until the whole
//! report is on the screen, word for word, and it is exactly that text that is sent. If you change a word afterwards the text is taken
//! down and has to be read again, so what went is always what you saw.

use egui::{Align2, Color32, Context, Frame, Id, Margin, RichText, ScrollArea, TextEdit, Ui, vec2};
use serde_json::Value;
use std::sync::mpsc::{Receiver, channel};

use super::crash::CrashNotes;
use super::report::{self, IngestReport, Outcome, Parts, can_send, say_failure};
use crate::app::prefs::widgets::cr;
use crate::app::shell::prefs::Prefs;
use crate::app::shell::theme::{Look, Palette};

/// What the window is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    /// You write what happened.
    Note,
    /// The notes of a crash, to read and send or not.
    Crash(CrashNotes),
}

/// The report for a crash, built the same way the window builds it for you to read: the same words, whichever button sent it.
pub fn crash_report_for(notes: &CrashNotes, prefs: &Prefs, graphics: Option<String>) -> IngestReport {
    let machine = prefs.beta_machine.then(|| report::machine_facts(graphics));
    report::crash_report(notes, report::env_facts(&[]), &prefs.beta_contact, machine)
}

/// What the window needs from the app to build a report, asked only when a report is built.
pub struct Facts<'a> {
    /// The open drawing's shape (never what is in it).
    pub shape: &'a dyn Fn() -> Option<Value>,
    /// The graphics card, as wgpu names it.
    pub graphics: Option<String>,
    /// The last few things that went wrong in this run.
    pub problems: Vec<String>,
}

/// What happened in the window this frame.
#[derive(Default)]
pub struct Out {
    /// A preference changed (the switch, the contact, the computer's details), so the settings file is written.
    pub prefs_changed: bool,
    /// A report was sent for a crash: the note has done its job.
    pub crash_sent: bool,
    /// A line for a toast.
    pub toast: Option<(bool, String)>,
}

#[derive(Default)]
pub struct ReportWindow {
    pub open: bool,
    mode: Option<Mode>,
    note: String,
    place: String,
    editing_contact: bool,
    /// The report on the screen, and what it was made from.
    preview: Option<(IngestReport, String)>,
    said: Option<(bool, String)>,
    sending: Option<Receiver<Outcome>>,
    checking: Option<Receiver<Result<(), (report::Failure, &'static str)>>>,
}

impl ReportWindow {
    pub fn open(&mut self, mode: Mode) {
        if self.mode.as_ref() != Some(&mode) {
            self.preview = None;
            self.said = None;
        }
        self.mode = Some(mode);
        self.open = true;
    }

    fn inputs(&self, prefs: &Prefs) -> String {
        format!("{:?}|{}|{}|{}|{}", self.mode.as_ref().map(|m| matches!(m, Mode::Crash(_))), self.note, self.place, prefs.beta_contact, prefs.beta_machine)
    }

    fn build(&self, prefs: &Prefs, facts: &Facts) -> IngestReport {
        let machine = prefs.beta_machine.then(|| report::machine_facts(facts.graphics.clone()));
        match &self.mode {
            Some(Mode::Crash(notes)) => crash_report_for(notes, prefs, facts.graphics.clone()),
            _ => report::build_report(&Parts { note: self.note.clone(), contact: prefs.beta_contact.clone(), place: self.place.clone(), env: report::env_facts(&[]), shape: (facts.shape)(), machine, problems: facts.problems.clone() }),
        }
    }

    /// Draws the window while it is open.
    pub fn show(&mut self, ctx: &Context, pal: &Palette, look: Look, prefs: &mut Prefs, facts: &Facts) -> Out {
        let mut out = Out::default();
        if !self.open {
            return out;
        }
        // What the worker said.
        if let Some(rx) = &self.sending {
            if let Ok(result) = rx.try_recv() {
                self.sending = None;
                match result {
                    Ok(()) => {
                        out.toast = Some((true, "Sent. Thank you, that really does help.".into()));
                        let keeps = !prefs.beta_contact.trim().is_empty();
                        self.said = Some((true, format!("Sent. Thank you, that really does help. Your note is cleared.{}", if keeps { " Your contact details are still saved for next time, so you don't have to type them again." } else { "" })));
                        if matches!(self.mode, Some(Mode::Crash(_))) {
                            out.crash_sent = true;
                            self.open = false;
                        }
                        self.note.clear();
                        self.place.clear();
                        self.preview = None;
                    }
                    Err(f) => {
                        let words = say_failure(&f);
                        out.toast = Some((false, words.clone()));
                        self.said = Some((false, words));
                    }
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if let Some(rx) = &self.checking {
            if let Ok(result) = rx.try_recv() {
                self.checking = None;
                self.said = Some(match result {
                    Ok(()) => (true, "The board is there and it accepts this copy of Frameling. If a report still fails, it is something else.".into()),
                    Err((f, _)) => (false, say_failure(&f)),
                });
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // The text on the screen is thrown away whenever the words change, so what you read is never out of date.
        let key = self.inputs(prefs);
        if self.preview.as_ref().is_some_and(|(_, k)| *k != key) {
            self.preview = None;
        }

        let m = look.metrics();
        let frame = Frame::new().fill(pal.panel).stroke(egui::Stroke::new(1.0, pal.line)).corner_radius(cr(m.radius + 2.0)).inner_margin(Margin::same(16)).shadow(egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(70) });
        let crash = matches!(self.mode, Some(Mode::Crash(_)));
        let title = if crash { "Frameling stopped last time" } else { "Tell the makers what happened" };
        let mut close = false;
        egui::Window::new(title).id(Id::unique("release-report-window")).order(egui::Order::Foreground).collapsible(false).resizable(true).default_size(vec2(580.0, 560.0)).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).frame(frame).show(ctx, |ui| {
            ui.visuals_mut().override_text_color = Some(pal.text);
            ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                self.body(ui, pal, prefs, facts, &mut out, &mut close, crash);
            });
        });
        if close {
            self.open = false;
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, ui: &mut Ui, pal: &Palette, prefs: &mut Prefs, facts: &Facts, out: &mut Out, close: &mut bool, crash: bool) {
        let muted = |t: &str| RichText::new(t).color(pal.muted).size(12.5);
        // Boxes stop short of the scroll bar.
        let fit = (ui.available_width() - 16.0).max(120.0);
        ui.label(RichText::new(if crash { "Nothing goes unless you press Send, and you read every word first." } else { "Send a bug report, and read every word of it first. Nothing is ever sent on its own." }).color(pal.muted));
        ui.add_space(4.0);
        ui.hyperlink_to("The testing page says what is most useful to send and exactly what we see.", report::BETA_PAGE);
        ui.add_space(8.0);

        let mut on = prefs.beta_reports;
        if ui.checkbox(&mut on, "Let me send reports to the makers").changed() {
            prefs.beta_reports = on;
            out.prefs_changed = true;
        }
        if !prefs.beta_reports {
            ui.label(muted("Off. Nothing is being sent: no crash reports, no counting of what you do, no ping when it starts, and nothing at all leaves this computer."));
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                *close = true;
            }
            return;
        }
        ui.add_space(6.0);

        if let Some(Mode::Crash(notes)) = &self.mode {
            ui.label(report::say_how(notes));
            let f = report::say_facts(notes.facts.as_ref());
            if !f.is_empty() {
                ui.label(muted(&f));
            }
        } else {
            ui.label("What happened?");
            let hint = "It froze when I pressed Export, with the timeline open.";
            ui.add(TextEdit::multiline(&mut self.note).desired_rows(4).desired_width(fit).hint_text(hint));
            ui.add_space(4.0);
            ui.label("Where were you? (optional)");
            ui.add(TextEdit::singleline(&mut self.place).desired_width(fit).hint_text("Export"));
        }
        ui.add_space(8.0);
        self.contact_row(ui, pal, prefs, out);
        ui.add_space(6.0);
        let mut machine = prefs.beta_machine;
        if ui.checkbox(&mut machine, "Include details of this computer: the processor, how much memory it has and the graphics card. You read them before anything goes.").changed() {
            prefs.beta_machine = machine;
            out.prefs_changed = true;
        }
        ui.add_space(6.0);
        ui.label(muted("It takes what Frameling and this computer are, the shape of your drawing (how big, how many frames and layers) and what went wrong. Never your drawing, never what you called it, never where it lives, never anything you typed anywhere else."));
        ui.add_space(10.0);

        let can = can_send();
        let ready = crash || !self.note.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(ready, egui::Button::new(if crash { "Read what would go" } else { "Show me what you would send" })).clicked() {
                let r = self.build(prefs, facts);
                self.preview = Some((r, self.inputs(prefs)));
                self.said = None;
            }
            let sending = self.sending.is_some();
            let send = ui.add_enabled(ready && can && self.preview.is_some() && !sending, egui::Button::new(if sending { "Sending..." } else { "Send it" }));
            if send.clicked() {
                // Only what was shown is sent: there is no way to send a report that has not been put in front of you.
                if let Some((r, _)) = self.preview.clone() {
                    let (tx, rx) = channel();
                    let ctx = ui.ctx().clone();
                    std::thread::Builder::new()
                        .name("send report".into())
                        .spawn(move || {
                            let _ = tx.send(report::send_report(&r));
                            ctx.request_repaint();
                        })
                        .ok();
                    self.sending = Some(rx);
                    self.said = None;
                }
            }
            if ui.add_enabled(can && self.checking.is_none(), egui::Button::new(if self.checking.is_some() { "Checking..." } else { "Check the connection" })).clicked() {
                let (tx, rx) = channel();
                let ctx = ui.ctx().clone();
                std::thread::Builder::new()
                    .name("check board".into())
                    .spawn(move || {
                        let _ = tx.send(report::check_board(None));
                        ctx.request_repaint();
                    })
                    .ok();
                self.checking = Some(rx);
            }
            if ui.add_enabled(self.preview.is_some(), egui::Button::new("Save it as a file")).clicked() {
                if let Some((r, _)) = self.preview.clone() {
                    std::thread::Builder::new()
                        .name("save report".into())
                        .spawn(move || {
                            if let Some(path) = crate::app::files::picker::Picker::new().set_title("Save the report").set_file_name("frameling-report.json").add_filter("Report", &["json"]).save_file() {
                                let _ = std::fs::write(path, report::report_text(&r));
                            }
                        })
                        .ok();
                }
            }
            if ui.button("Close").clicked() {
                *close = true;
            }
        });
        if let Some((good, text)) = &self.said {
            ui.add_space(4.0);
            ui.label(RichText::new(text).color(if *good { pal.ok } else { pal.danger }));
        }
        if !can {
            ui.add_space(4.0);
            ui.label(muted("This copy can't send (it was made without a way to send, so it isn't your internet). Show the report, save it as a file and send that however you like."));
        }
        if ready && self.preview.is_none() {
            ui.add_space(4.0);
            ui.label(muted(if crash { "Press Read what would go first. Send it opens up once you have read it." } else { "Press Show me what you would send first. Send it opens up once you have read it." }));
        }
        if let Some((r, _)) = &self.preview {
            ui.add_space(6.0);
            ui.label(muted("This, word for word, is what goes. Nothing else."));
            ScrollArea::vertical().id_salt("release-preview").max_height(240.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(report::report_text(r)).monospace().size(12.0)).selectable(true));
            });
        }
    }

    /// How we can reach you is about you, not this report, so it is kept on this computer and shown as a saved detail with Change and
    /// Forget it, rather than a box that looks as if it failed to clear after a send.
    fn contact_row(&mut self, ui: &mut Ui, pal: &Palette, prefs: &mut Prefs, out: &mut Out) {
        let fit = (ui.available_width() - 16.0).max(120.0);
        let saved = !prefs.beta_contact.trim().is_empty() && !self.editing_contact;
        if saved {
            ui.horizontal(|ui| {
                ui.label("How we can reach you:");
                ui.label(RichText::new(mask(&prefs.beta_contact)).strong());
                ui.label(RichText::new("Remembered on this computer").color(pal.muted).size(12.0));
            });
            ui.horizontal(|ui| {
                if ui.small_button("Change").clicked() {
                    self.editing_contact = true;
                }
                if ui.small_button("Forget it").clicked() {
                    prefs.beta_contact.clear();
                    out.prefs_changed = true;
                    self.editing_contact = true;
                }
            });
        } else {
            ui.label("How can we reach you? (optional)");
            let before = prefs.beta_contact.clone();
            let r = ui.add(TextEdit::singleline(&mut prefs.beta_contact).desired_width(fit).hint_text("Left empty is fine"));
            if prefs.beta_contact != before {
                prefs.beta_contact = prefs.beta_contact.chars().take(200).collect();
                out.prefs_changed = true;
            }
            if r.lost_focus() && !prefs.beta_contact.trim().is_empty() {
                self.editing_contact = false;
            }
            ui.label(RichText::new("Only sent if you fill it in. It is kept on this computer so you never retype it, and a report you send does not clear it.").color(pal.muted).size(12.5));
        }
    }
}

/// The contact as it shows once saved: enough to know which one it is, not all of it for anyone looking over your shoulder.
pub fn mask(s: &str) -> String {
    let t = s.trim();
    let n = t.chars().count();
    if n <= 4 {
        return "\u{2022}".repeat(n);
    }
    let head: String = t.chars().take(2).collect();
    let tail: String = t.chars().skip(n - 2).collect();
    format!("{head}{}{tail}", "\u{2022}".repeat(n - 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_contact_is_masked_but_still_recognisable() {
        assert_eq!(mask("me@example.com"), "me\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}om");
        assert_eq!(mask("abc"), "\u{2022}\u{2022}\u{2022}");
        assert_eq!(mask("  "), "");
    }

    #[test]
    fn changing_a_word_takes_the_text_down_so_it_is_read_again() {
        let mut w = ReportWindow::default();
        let prefs = Prefs::default();
        w.open(Mode::Note);
        w.note = "It froze".into();
        let before = w.inputs(&prefs);
        w.preview = Some((report::build_report(&Parts::default()), before.clone()));
        w.note.push('!');
        assert_ne!(w.inputs(&prefs), before);
        let mut p2 = Prefs::default();
        p2.beta_contact = "me".into();
        assert_ne!(w.inputs(&p2), w.inputs(&prefs), "the contact is part of what was read");
        p2.beta_contact.clear();
        p2.beta_machine = !prefs.beta_machine;
        assert_ne!(w.inputs(&p2), w.inputs(&prefs), "and so is the computer's details switch");
    }

    #[test]
    fn opening_for_another_reason_forgets_what_was_on_show() {
        let mut w = ReportWindow::default();
        w.open(Mode::Note);
        w.preview = Some((report::build_report(&Parts::default()), "k".into()));
        w.open(Mode::Note);
        assert!(w.preview.is_some(), "the same window again keeps what you were reading");
        w.open(Mode::Crash(CrashNotes { how: "killed".into(), started_at: 1, version: String::new(), platform: String::new(), events: vec![], facts: None }));
        assert!(w.preview.is_none());
    }
}
