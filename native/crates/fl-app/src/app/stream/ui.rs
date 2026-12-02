//! What the streaming parts put on the screen: the vote and the guessing game laid over the window (`VoteLayer.tsx`, `GuessLayer.tsx`),
//! the prompt jar's card (`JarCard.tsx`), the dares' banner, countdown and chips, the pen modifier's chip, Quill's words, the questions
//! about somebody else's words (covered until you press Read it), the audience pill and its card (`LivePill.tsx`), and the boxes where a
//! vote or a round is written. Stream control is `board_ui.rs`.

use super::core::{Resource, Then};
use super::{Stream, now};
use crate::app::prefs::widgets::cr;
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::with_alpha;
use crate::app::shell::Shell;
use egui::{Align2, Color32, Context, Frame, Id, Margin, Order, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use fl_stream::guess::{self, Warmth};
use fl_stream::votes::{self, MAX_OPTIONS, MIN_OPTIONS, OPTION_MAX, QUESTION_MAX};
use std::collections::HashSet;

/// The colour each option keeps, so people can tell them apart at a glance. Each takes white text.
pub const OPTION_COLOURS: [Color32; 6] = [Color32::from_rgb(0xd9, 0x3a, 0x3f), Color32::from_rgb(0x2f, 0x6f, 0xe0), Color32::from_rgb(0x1f, 0x9a, 0x58), Color32::from_rgb(0xb8, 0x6d, 0x00), Color32::from_rgb(0x7a, 0x4b, 0xe0), Color32::from_rgb(0x0e, 0x8f, 0x99)];

#[derive(Default, Clone)]
pub struct VoteForm {
    pub question: String,
    pub options: Vec<String>,
    pub seconds: u32,
}

#[derive(Default, Clone)]
pub struct GuessForm {
    pub word: String,
    pub seconds: u32,
    pub timer_ends: bool,
    pub shown_until: f64,
    pub note: String,
}

#[derive(Default)]
pub struct BoardUi {
    pub open: bool,
    pub arranging: bool,
    pub lifted: Option<String>,
    pub read_prompt: Option<u64>,
    pub read_slips: HashSet<u64>,
    pub read_guesses: bool,
    pub said: Option<String>,
}

#[derive(Default)]
pub struct UiSt {
    pub vote_setup: Option<VoteForm>,
    pub guess_setup: Option<GuessForm>,
    pub jar_open: bool,
    pub jar_focus_add: bool,
    pub jar_text: String,
    pub jar_note: String,
    pub audience_card: bool,
    pub board: BoardUi,
    pub own_id: String,
    /// "Choose one by one" on the Streaming page: open or shut, or None for as it comes (open while audience features are on).
    pub more_open: Option<bool>,
    pub key_shown_until: f64,
    pub overlay_shown_until: f64,
    pub port_text: String,
    /// Things done on the Streaming page this session, for the Go live checks (`walk.rs`).
    pub marks: std::collections::HashSet<&'static str>,
    /// The Firebot setup file's "where to save" question, while it is open (Some(true) once saved).
    pub firebot: Option<std::sync::mpsc::Receiver<Option<bool>>>,
}

/// The colours and the look, together, for a frame.
#[derive(Clone, Copy)]
pub struct Skin<'a> {
    pub pal: &'a Palette,
    pub look: Look,
}

impl Skin<'_> {
    pub fn text(&self, s: impl Into<String>, weight: u16, size: f32, c: Color32) -> RichText {
        RichText::new(s).font(font(self.look, weight, size)).color(c)
    }

    pub fn body(&self, s: impl Into<String>) -> RichText {
        self.text(s, 600, 13.0, self.pal.text)
    }

    pub fn small(&self, s: impl Into<String>) -> RichText {
        self.text(s, 600, 12.0, self.pal.muted)
    }

    /// A button in the app's way: round, the primary one filled in the chosen colour.
    pub fn button(&self, ui: &mut Ui, label: &str, primary: bool, enabled: bool) -> bool {
        let (fill, fg) = if primary { (self.pal.chosen_bg, self.pal.chosen_fg) } else { (self.pal.panel_2, self.pal.text) };
        let b = egui::Button::new(self.text(label, 700, 13.0, if enabled { fg } else { self.pal.faint })).fill(if enabled { fill } else { with_alpha(fill, 0.6) }).stroke(Stroke::new(1.0, if primary { fill } else { self.pal.line })).corner_radius(cr(14.0)).min_size(vec2(0.0, 28.0));
        ui.add_enabled(enabled, b).clicked()
    }

    pub fn quiet(&self, ui: &mut Ui, label: &str) -> bool {
        ui.add(egui::Button::new(self.text(label, 600, 13.0, self.pal.muted)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).corner_radius(cr(14.0)).min_size(vec2(0.0, 28.0))).clicked()
    }

    pub fn tag(&self, ui: &mut Ui, label: &str, dot: bool) {
        let g = ui.painter().layout_no_wrap(label.to_uppercase(), font(self.look, 800, 11.0), self.pal.chosen_fg);
        let size = g.size() + vec2(20.0 + if dot { 12.0 } else { 0.0 }, 6.0);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_filled(r, cr(size.y / 2.0), self.pal.chosen_bg);
        let mut x = r.left() + 10.0;
        if dot {
            let pulse = 0.6 + 0.4 * ((ui.input(|i| i.time) * 4.5).sin() as f32 * 0.5 + 0.5);
            ui.painter().circle_filled(egui::pos2(x + 3.5, r.center().y), 3.5, with_alpha(self.pal.chosen_fg, pulse));
            x += 12.0;
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
        }
        ui.painter().galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, self.pal.chosen_fg);
    }

    /// A card laid over the window, at a corner.
    pub fn card<R>(&self, ctx: &Context, id: &str, anchor: Align2, offset: egui::Vec2, width: f32, accent: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
        let m = self.look.metrics();
        egui::Area::new(Id::unique(("stream-card", id))).anchor(anchor, offset).order(Order::Foreground).show(ctx, |ui| {
            let frame = Frame::new().fill(self.pal.raised).stroke(Stroke::new(1.0, if accent { self.pal.accent } else { self.pal.line })).corner_radius(cr(m.radius * 1.5)).inner_margin(Margin::symmetric(16, 14)).shadow(self.pal.shadow.egui());
            frame
                .show(ui, |ui| {
                    ui.set_width(width);
                    add(ui)
                })
                .inner
        })
        .inner
    }
}

fn plural(n: i64, one: &str, many: Option<&str>) -> String {
    format!("{n} {}", if n == 1 { one.to_string() } else { many.map(String::from).unwrap_or_else(|| format!("{one}s")) })
}

/// A bar that fills as a share of one.
fn bar(ui: &mut Ui, share: f32, colour: Color32, track: Color32, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().rect_filled(r, cr(h / 2.0), track);
    let mut f = r;
    f.set_width((r.width() * share.clamp(0.0, 1.0)).max(if share > 0.0 { h } else { 0.0 }));
    ui.painter().rect_filled(f, cr(h / 2.0), colour);
}

impl Stream {
    // ---------------------------------------------------------------- what the commands open

    pub fn open_vote_setup(&self) {
        let secs = self.st.borrow().saved.vote_seconds;
        self.st.borrow_mut().ui.vote_setup = Some(VoteForm { question: String::new(), options: vec![String::new(), String::new()], seconds: secs });
    }

    pub fn open_guess_setup(&self) {
        let (secs, timer) = {
            let st = self.st.borrow();
            (st.saved.guess_seconds, self.choices.current_choice("guess.ending").as_deref() == Some("timer"))
        };
        self.st.borrow_mut().ui.guess_setup = Some(GuessForm { word: String::new(), seconds: secs, timer_ends: timer, shown_until: 0.0, note: String::new() });
    }

    /// Turns audience features on if they are off (asking how careful the first time), then runs `then`. A vote nobody can reach is no use.
    fn with_audience_on(&self, then: impl FnOnce() + 'static) {
        if self.audience_on() {
            return then();
        }
        self.set_audience_on(true);
        if self.audience_on() {
            then();
        }
    }

    pub fn toggle_board(&self) {
        let open = self.st.borrow().ui.board.open;
        self.st.borrow_mut().ui.board.open = !open;
        self.ctx.request_repaint();
    }

    pub fn remember_jar_pub(&self) {
        let keep = self.choices.current_choice("promptjar.keep").as_deref() == Some("keep");
        let st = self.st.borrow();
        if keep {
            super::saved::save_jar(&st.core.jar.stored());
        }
    }

    pub fn pull_prompt(&self) {
        let picked = self.with(|st, _| {
            let r = st.core.rand();
            st.core.jar_shown = None;
            st.core.jar.pull_one(r).map(|s| s.text.clone())
        });
        if picked.is_none() {
            self.toast("The jar is empty.");
        }
        self.remember_jar_pub();
    }

    /// The streamer fires a dare at themselves, to see it. It does not go through the gate (no queue, no cooldown, nothing counted).
    pub fn try_dare(&self, id: &str) {
        let payload = match id {
            "dare.challenge" | "dare.countdown" => serde_json::Value::Null,
            _ => serde_json::Value::Null,
        };
        self.with(|st, _| {
            let _ = st.core.run_dare(id, &payload, None);
        });
    }

    /// A pretend request through the gate, like the Try commands that go the whole way (Quill's sign and welcomes).
    pub fn submit_try(&self, id: &str, raw: &serde_json::Value) -> fl_stream::gate::Verdict {
        let mut st = self.st.borrow_mut();
        let st = &mut *st;
        // The streamer's own hand: the same cleaning and the same actions, with no queue and no cooldown.
        match fl_stream::gate::Host::parse(&mut st.core, id, raw) {
            fl_stream::gate::Parsed::Payload(p) => {
                let _ = fl_stream::gate::Host::run(&mut st.core, id, &p, 0, false);
                fl_stream::gate::Verdict::Ran
            }
            _ => fl_stream::gate::Verdict::Refused { reason: fl_stream::gate::RejectReason::Invalid, retry_in_ms: None, detail: None },
        }
    }

    pub fn twitch_connect(&self) {
        let kinds = self.st.borrow().saved.twitch_kinds.clone();
        if kinds.is_empty() {
            return self.toast_warn("Tick at least one thing to hear about first.");
        }
        self.st.borrow().twitch.send(super::twitch::Cmd::SignIn(kinds));
    }

    // ---------------------------------------------------------------- drawing

    /// Once a frame, over the window.
    pub fn show(&self, ctx: &Context, shell: &Shell) {
        let pal = shell.palette();
        let look = shell.look();
        let skin = Skin { pal, look };
        {
            let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
            self.st.borrow_mut().theme = Some(super::OverlayTheme { dark: pal.mode == crate::app::shell::theme::Mode::Dark, text: hex(pal.text), raised: hex(pal.raised), accent: hex(pal.accent), line: hex(pal.line) });
        }
        {
            let st = self.st.borrow();
            let c = &st.core;
            if !(c.vote.is_some() || c.round.is_some() || st.ui.jar_open || st.ui.audience_card || st.ui.vote_setup.is_some() || st.ui.guess_setup.is_some() || c.moment.is_some() || c.question.is_some() || c.dare_going() || st.gate.is_on() || st.ui.board.open) {
                return;
            }
        }
        self.show_dares(ctx, &skin);
        self.show_vote(ctx, &skin);
        self.show_guess(ctx, &skin);
        self.show_jar(ctx, &skin);
        self.show_quill(ctx, &skin);
        self.show_pill(ctx, &skin);
        self.show_setups(ctx, &skin);
        self.show_board(ctx, &skin);
    }

    fn show_dares(&self, ctx: &Context, sk: &Skin) {
        let (banner, countdown, chips, pen) = {
            let st = self.st.borrow();
            let c = &st.core;
            let n = now();
            (
                c.dare.banner.clone().zip(c.claims.get(&Resource::Banner).map(|b| (b.started, b.ends))),
                c.dare.countdown.clone().map(|(t, over)| (t, over, c.claims.get(&Resource::Countdown).map(|cl| cl.ends))),
                c.claims.values().filter(|cl| matches!(cl.resource, Resource::View | Resource::Colour)).map(|cl| (cl.label.clone(), ((cl.ends - n) / 1000.0).ceil().max(0.0) as i64)).collect::<Vec<_>>(),
                c.claims.get(&Resource::Pen).map(|cl| (cl.label.clone(), cl.id.clone(), ((cl.ends - n) / 1000.0).ceil().max(0.0) as i64)),
            )
        };
        let n = now();
        if let Some((text, (from, to))) = banner {
            sk.card(ctx, "banner", Align2::CENTER_TOP, vec2(0.0, 64.0), 460.0, true, |ui| {
                ui.horizontal(|ui| {
                    sk.tag(ui, "Challenge", false);
                    ui.label(sk.text(&text, 700, 16.0, sk.pal.text));
                });
                bar(ui, ((to - n) / (to - from)) as f32, sk.pal.accent, sk.pal.line_soft, 4.0);
            });
        }
        if let Some((text, over, ends)) = countdown {
            sk.card(ctx, "countdown", Align2::CENTER_TOP, vec2(0.0, 130.0), 300.0, true, |ui| {
                ui.vertical_centered(|ui| {
                    let big = if over { "Time!".to_string() } else { votes::clock(((ends.unwrap_or(n) - n) / 1000.0).ceil().max(0.0) as i64) };
                    ui.label(sk.text(big, 800, 44.0, sk.pal.text));
                    ui.label(sk.small(&text));
                });
            });
        }
        if !chips.is_empty() || pen.is_some() {
            sk.card(ctx, "chips", Align2::RIGHT_TOP, vec2(-18.0, 56.0), 300.0, false, |ui| {
                for (label, secs) in &chips {
                    ui.horizontal(|ui| {
                        ui.label(sk.text(label, 700, 13.0, sk.pal.text));
                        ui.label(sk.small(format!("{secs}s")));
                    });
                }
                if let Some((label, id, secs)) = &pen {
                    let feel = fl_stream::penmods::pen_mod_by_id(id).map(|m| m.feel).unwrap_or("");
                    ui.label(sk.text(format!("{label} ({secs}s)"), 700, 13.0, sk.pal.text));
                    ui.label(sk.small(feel));
                    if sk.button(ui, "Put my pen back", false, true) {
                        self.with(|st, _| st.core.release(Resource::Pen));
                    }
                }
            });
        }
    }

    fn show_vote(&self, ctx: &Context, sk: &Skin) {
        let Some(view) = self.st.borrow().core.vote.as_ref().map(|v| v.view()) else { return };
        let result = !view.open;
        let n = now();
        let pct = votes::percents(&view.counts);
        let top = view.counts.iter().copied().max().unwrap_or(0);
        sk.card(ctx, "vote", Align2::RIGHT_TOP, vec2(-18.0, 124.0), 328.0, result, |ui| {
            ui.horizontal(|ui| {
                sk.tag(ui, if result { "Result" } else { "Vote" }, !result);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let (Some(e), false) = (view.ends_at, result) {
                        ui.label(sk.text(votes::clock(votes::seconds_left(e, n)), 800, 13.0, sk.pal.text));
                    }
                    ui.label(sk.small(plural(view.total, "vote", None)));
                });
            });
            if let (Some(e), false) = (view.ends_at, result) {
                bar(ui, ((e - n) / (e - view.started_at)) as f32, sk.pal.accent, sk.pal.line_soft, 3.0);
            }
            ui.add_space(6.0);
            ui.label(sk.text(&view.question, 800, 18.0, sk.pal.text));
            ui.add_space(6.0);
            for (i, label) in view.options.iter().enumerate() {
                let lead = view.counts[i] == top && top > 0;
                let colour = OPTION_COLOURS[i % OPTION_COLOURS.len()];
                let dim = result && !lead;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    ui.painter().rect_filled(r, cr(11.0), if dim { with_alpha(colour, 0.5) } else { colour });
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, (i + 1).to_string(), font(sk.look, 800, 12.0), Color32::WHITE);
                    ui.label(sk.text(label, 700, 14.0, if dim { sk.pal.muted } else { sk.pal.text }));
                    if result && lead {
                        ui.label(sk.text(if matches!(view.outcome, votes::Outcome::Tie(_)) { "Tied" } else { "Winner" }, 800, 11.0, sk.pal.accent));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(sk.small(format!("{}%", pct[i])));
                        ui.label(sk.text(view.counts[i].to_string(), 800, 14.0, sk.pal.text));
                    });
                });
                bar(ui, if view.total > 0 { view.counts[i] as f32 / view.total as f32 } else { 0.0 }, if dim { with_alpha(colour, 0.5) } else { colour }, sk.pal.line_soft, 5.0);
                ui.add_space(3.0);
            }
            if result {
                ui.label(sk.text(votes::result_line(&view), 700, 13.0, sk.pal.text));
                ui.label(sk.small("Frameling only counts. What you do about it is up to you."));
            } else if view.turned_away.get(&votes::Turned::NoVoter).copied().unwrap_or(0) > 0 {
                let t = view.turned_away[&votes::Turned::NoVoter];
                ui.label(sk.small(format!("{} no voter id and {} turned away.", if t == 1 { "1 vote had".to_string() } else { format!("{t} votes had") }, if t == 1 { "was" } else { "were" })));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if result {
                    if sk.button(ui, "Close", true, true) {
                        self.with(|st, _| st.core.close_vote());
                    }
                } else {
                    if sk.button(ui, "End the vote", true, true) {
                        self.with(|st, _| st.core.end_vote());
                    }
                    if sk.quiet(ui, "Throw it away") {
                        self.with(|st, _| st.core.close_vote());
                    }
                }
            });
        });
    }

    fn show_guess(&self, ctx: &Context, sk: &Skin) {
        let (view, peek_word, can_peek) = {
            let st = self.st.borrow();
            let Some(r) = st.core.round.as_ref() else { return };
            let showing = st.core.peek_until > now();
            (r.view(), if showing { Some(r.secret().to_string()) } else { None }, st.core.peek_why().is_none())
        };
        let result = !view.open;
        let n = now();
        let offset = if self.st.borrow().core.vote.is_some() { -396.0 } else { -18.0 };
        sk.card(ctx, "guess", Align2::RIGHT_TOP, vec2(offset, 124.0), 328.0, result, |ui| {
            ui.horizontal(|ui| {
                sk.tag(ui, if result { "Reveal" } else { "Guess" }, !result);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let (Some(e), false) = (view.ends_at, result) {
                        ui.label(sk.text(votes::clock(votes::seconds_left(e, n)), 800, 13.0, sk.pal.text));
                    }
                    ui.label(sk.small(format!("{} guessing", plural(view.players as i64, "person", Some("people")))));
                });
            });
            ui.add_space(6.0);
            if result {
                ui.label(sk.small("The word was"));
                ui.label(sk.text(view.answer.clone().unwrap_or_default(), 800, 26.0, sk.pal.text));
                let line = match &view.winner {
                    Some(w) => format!("{} got it in {}.{}", w.name.clone().unwrap_or_else(|| "Someone".into()), guess::took(w.after_ms), if view.solvers > 1 { format!(" {} more got it too.", view.solvers - 1) } else { String::new() }),
                    None => if view.players == 0 { "Nobody guessed.".into() } else { "Nobody got it.".into() },
                };
                ui.label(sk.text(line, 700, 13.0, sk.pal.text));
                ui.label(sk.small(format!("{} from {}.", plural(view.guesses as i64, "guess", Some("guesses")), plural(view.players as i64, "person", Some("people")))));
            } else {
                // The blanks: a line for each letter, the ones given away filled in.
                ui.horizontal_wrapped(|ui| {
                    for (wi, word) in view.shown.iter().enumerate() {
                        for l in word {
                            let (r, _) = ui.allocate_exact_size(vec2(24.0, 32.0), Sense::hover());
                            ui.painter().line_segment([egui::pos2(r.left() + 2.0, r.bottom() - 2.0), egui::pos2(r.right() - 2.0, r.bottom() - 2.0)], Stroke::new(3.0, sk.pal.text));
                            if let Some(c) = l {
                                ui.painter().text(r.center_top() + vec2(0.0, 2.0), Align2::CENTER_TOP, c.to_uppercase(), font(sk.look, 800, 22.0), sk.pal.text);
                            }
                        }
                        if wi + 1 < view.shown.len() {
                            ui.add_space(14.0);
                        }
                    }
                });
                let (word, colour) = match view.warmth {
                    Warmth::None => ("Waiting for a guess", sk.pal.muted),
                    Warmth::Cold => ("Cold", sk.pal.sky),
                    Warmth::Cool => ("Cool", sk.pal.mint),
                    Warmth::Warm => ("Warm", sk.pal.peach),
                    Warmth::Hot => ("Hot", sk.pal.danger),
                };
                ui.label(sk.text(word, 800, 13.0, colour));
                ui.label(sk.small(format!("{} so far.{}", plural(view.guesses as i64, "guess", Some("guesses")), view.winner.as_ref().map(|w| format!(" {} got it.", w.name.clone().unwrap_or_else(|| "Someone".into()))).unwrap_or_default())));
                if let Some(w) = &peek_word {
                    ui.label(sk.text(format!("The word is {w}"), 800, 14.0, sk.pal.text));
                } else {
                    ui.label(sk.small("The word stays hidden while the round runs."));
                }
                let t = view.turned_away.get(&guess::Turned::NoPlayer).copied().unwrap_or(0);
                if t > 0 {
                    ui.label(sk.small(format!("{} no player id and {} turned away.", if t == 1 { "1 guess had".to_string() } else { format!("{t} guesses had") }, if t == 1 { "was" } else { "were" })));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if result {
                    if sk.button(ui, "Close", true, true) {
                        self.with(|st, _| st.core.close_round());
                    }
                    if sk.button(ui, "Another round", false, true) {
                        self.with(|st, _| st.core.close_round());
                        self.open_guess_setup();
                    }
                } else {
                    if sk.button(ui, &format!("Hint ({})", view.hints_left), false, view.hints_left > 0) {
                        self.with(|st, _| st.core.give_hint());
                    }
                    if can_peek && sk.button(ui, "Peek", false, true) {
                        self.with(|st, _| st.core.peek());
                    }
                    if sk.button(ui, "Reveal", true, true) {
                        self.with(|st, _| st.core.end_round(guess::Reason::Revealed));
                    }
                    if sk.quiet(ui, "Throw it away") {
                        self.with(|st, _| st.core.close_round());
                    }
                }
            });
        });
    }

    fn show_jar(&self, ctx: &Context, sk: &Skin) {
        if !self.st.borrow().ui.jar_open {
            return;
        }
        let (n, hand, covers, shown, keep) = {
            let st = self.st.borrow();
            (st.core.jar.count(), st.core.jar.hand.clone(), st.core.covering(), st.core.jar_shown, self.choices.current_choice("promptjar.keep").as_deref() == Some("keep"))
        };
        let mut close = false;
        sk.card(ctx, "jar", Align2::RIGHT_TOP, vec2(-18.0, 56.0), 320.0, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(sk.text("Prompt jar", 800, 17.0, sk.pal.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if sk.quiet(ui, "Close") {
                        close = true;
                    }
                });
            });
            ui.label(sk.small(if covers { "Your audience drops ideas in here. A prompt you pull stays covered until you press to read it." } else { "Your audience drops ideas in here. They only show in this window, which your viewers do not see." }));
            ui.add_space(4.0);
            ui.label(sk.text(match n { 0 => "The jar is empty.".to_string(), 1 => "1 prompt waiting.".into(), n => format!("{n} prompts waiting.") }, 700, 13.0, sk.pal.text));
            if let Some(h) = &hand {
                ui.add_space(4.0);
                let read = self.st.borrow().ui.board.read_prompt == Some(h.id);
                let hidden = covers && !read;
                Frame::new().fill(sk.pal.panel_2).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if hidden {
                        ui.label(sk.text("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}", 800, 18.0, sk.pal.muted));
                        ui.label(sk.small("Covered in case your viewers can see this window. Reading it puts it on screen."));
                        if sk.button(ui, "Read it", false, true) {
                            self.st.borrow_mut().ui.board.read_prompt = Some(h.id);
                        }
                    } else {
                        ui.label(sk.text(&h.text, 800, 17.0, sk.pal.text));
                        let on = shown == Some(h.id);
                        if self.feature_on("stream-overlay") && sk.button(ui, if on { "Take it off the overlay" } else { "Send to the overlay" }, false, true) {
                            self.with(|st, _| st.core.jar_shown = if on { None } else { Some(h.id) });
                        }
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if sk.button(ui, if hand.is_some() { "Pull another" } else { "Pull one out" }, true, n > 0) {
                    self.pull_prompt();
                }
                if hand.is_some() && sk.button(ui, "Pass on it", false, true) {
                    self.with(|st, _| {
                        st.core.jar.pass_on();
                        st.core.jar_shown = None;
                    });
                    self.remember_jar_pub();
                }
                if hand.is_some() && sk.button(ui, "Put it back", false, true) {
                    self.with(|st, _| {
                        st.core.jar.put_back();
                        st.core.jar_shown = None;
                    });
                    self.remember_jar_pub();
                }
            });
            ui.add_space(6.0);
            let mut text = std::mem::take(&mut self.st.borrow_mut().ui.jar_text);
            let focus = std::mem::take(&mut self.st.borrow_mut().ui.jar_focus_add);
            let r = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(2).desired_width(f32::INFINITY).hint_text("Add a prompt of your own, one on each line"));
            if focus {
                r.request_focus();
            }
            ui.horizontal(|ui| {
                if sk.button(ui, "Add", false, !text.trim().is_empty()) {
                    let words = fl_stream::jar::prompts_from_text(&text);
                    if words.is_empty() {
                        self.st.borrow_mut().ui.jar_note = "That needs a few words with letters in them.".into();
                    } else {
                        let added = self.with(|st, _| words.iter().filter(|w| st.core.jar.add(w) == fl_stream::jar::AddResult::Added).count());
                        self.remember_jar_pub();
                        text.clear();
                        self.st.borrow_mut().ui.jar_note = if added == words.len() { if added == 1 { "Added to the jar.".into() } else { format!("Added {added} to the jar.") } } else if added > 0 { format!("Added {added}. The rest were repeats or the jar is full.") } else { "Those were repeats, or the jar is full.".into() };
                    }
                }
                if n > 0 && sk.quiet(ui, "Empty the jar") {
                    self.hub.run_command("promptjar.empty");
                }
            });
            self.st.borrow_mut().ui.jar_text = text;
            let note = self.st.borrow().ui.jar_note.clone();
            if !note.is_empty() {
                ui.label(sk.small(note));
            }
            ui.label(sk.small(if keep { "Kept on this computer for next time: just the words, no names. Empty the jar wipes them." } else { "Kept in memory only. Closing Frameling empties the jar." }));
        });
        if close {
            self.st.borrow_mut().ui.jar_open = false;
        }
    }

    /// Quill's words, and the questions that have somebody else's words in them.
    fn show_quill(&self, ctx: &Context, sk: &Skin) {
        let (moment, question, covers) = {
            let st = self.st.borrow();
            (st.core.moment.clone(), st.core.question.clone(), st.core.covering())
        };
        if let Some(q) = question {
            let hide = covers && q.covered.is_some() && !q.read;
            let mut answer: Option<Option<bool>> = None;
            sk.card(ctx, "question", Align2::CENTER_BOTTOM, vec2(0.0, -64.0), 460.0, true, |ui| {
                ui.horizontal(|ui| {
                    {
                        let mut st = self.st.borrow_mut();
                        let r = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover()).0;
                        st.quill.ensure(ui.ctx());
                        st.quill.paint(ui.painter(), r.min, &[crate::app::mascot::timing::Beat::new("think")], 48.0);
                    }
                    ui.vertical(|ui| {
                        if hide {
                            ui.label(sk.text(q.covered.clone().unwrap_or_default(), 700, 14.0, sk.pal.text));
                        } else {
                            ui.label(sk.text(&q.text, 700, 14.0, sk.pal.text));
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if hide {
                        if sk.button(ui, "Read it", true, true) {
                            if let Some(qq) = self.st.borrow_mut().core.question.as_mut() {
                                qq.read = true;
                            }
                        }
                    } else {
                        if sk.button(ui, &q.yes, true, true) {
                            answer = Some(Some(true));
                        }
                        if !q.no.is_empty() && sk.button(ui, &q.no, false, true) {
                            answer = Some(Some(false));
                        }
                    }
                });
            });
            if let Some(a) = answer {
                // A message with nothing to decide just goes away.
                let a = if matches!(q.then, Then::Read) { None } else { a };
                self.with(|st, _| st.core.answer(a));
            }
            return;
        }
        let Some(m) = moment else { return };
        sk.card(ctx, "quill", Align2::LEFT_BOTTOM, vec2(18.0, -48.0), 300.0, false, |ui| {
            ui.horizontal(|ui| {
                {
                    let mut st = self.st.borrow_mut();
                    let r = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover()).0;
                    st.quill.ensure(ui.ctx());
                    let clip = match m.anim.as_str() { "eat" => "eat", "holding" => "think", a => a };
                    st.quill.paint(ui.painter(), r.min, &[crate::app::mascot::timing::Beat::new(clip)], 56.0);
                }
                ui.label(sk.text(if m.sign { format!("\u{201c}{}\u{201d}", m.words) } else { m.words.clone() }, 700, 14.0, sk.pal.text));
            });
        });
    }

    /// The pill that says audience participation is on, and the card that hangs from it (`LivePill.tsx`).
    fn show_pill(&self, ctx: &Context, sk: &Skin) {
        let (on, snap_waiting, counts, queue, strict, drawing) = {
            let st = self.st.borrow();
            let s = st.gate.snapshot(&st.core);
            (s.on, s.queue.len(), s.counts.clone(), s.queue.clone(), self.choices.current_choice("audience.strictness").unwrap_or_default(), s.drawing_allowed)
        };
        // OBS has a part of its own (green when ready, red while it is really streaming or recording), beside the audience one.
        let obs_state = self.st.borrow().obs.state;
        let obs_part = fl_stream::obs::pill(on, snap_waiting as u64, &obs_state);
        if !on && obs_part.is_none() {
            return;
        }
        let card_open = on && self.st.borrow().ui.audience_card;
        egui::Area::new(Id::unique("stream-pill")).anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -44.0)).order(Order::Foreground).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(o) = obs_part.as_ref().and_then(|p| p.obs.as_ref()) {
                    let (fill, stroke, ink) = match o.colour {
                        fl_stream::obs::Colour::Green => (sk.pal.ok, sk.pal.ok, Color32::WHITE),
                        fl_stream::obs::Colour::Red => (sk.pal.danger, sk.pal.danger, Color32::WHITE),
                        fl_stream::obs::Colour::Fix => (sk.pal.panel_2, sk.pal.danger, sk.pal.danger),
                        fl_stream::obs::Colour::Plain => (sk.pal.panel_2, sk.pal.line, sk.pal.text),
                    };
                    let g = ui.painter().layout_no_wrap(o.word.to_string(), font(sk.look, 800, 12.0), ink);
                    let size = g.size() + vec2(28.0, 10.0);
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    ui.painter().rect_filled(r, cr(size.y / 2.0), fill);
                    ui.painter().rect_stroke(r, cr(size.y / 2.0), Stroke::new(1.0, stroke), StrokeKind::Inside);
                    ui.painter().circle_filled(egui::pos2(r.left() + 12.0, r.center().y), 4.0, ink);
                    ui.painter().galley(egui::pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                    let tip = obs_part.as_ref().map(|p| format!("{} {}", p.label, p.detail)).unwrap_or_default();
                    if resp.on_hover_text(tip).clicked() {
                        self.hub.asks.request(crate::app::ask::Request::OpenPrefs("streaming@Going live with OBS".into()));
                    }
                }
                if !on {
                    return;
                }
                let label = if snap_waiting > 0 { format!("Audience participation: on ({snap_waiting} waiting)") } else { "Audience participation: on".to_string() };
                let g = ui.painter().layout_no_wrap(label, font(sk.look, 800, 12.0), Color32::from_rgb(0x2a, 0x20, 0x00));
                let size = g.size() + vec2(28.0, 10.0);
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                ui.painter().rect_filled(r, cr(size.y / 2.0), sk.pal.sunny);
                ui.painter().rect_stroke(r, cr(size.y / 2.0), Stroke::new(1.0, sk.pal.sunny_deep), StrokeKind::Inside);
                ui.painter().circle_filled(egui::pos2(r.left() + 12.0, r.center().y), 4.0, Color32::from_rgb(0x2a, 0x20, 0x00));
                ui.painter().galley(egui::pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if resp.on_hover_text("Press to open the queue and counts").clicked() {
                    self.st.borrow_mut().ui.audience_card = !card_open;
                }
            });
        });
        if !card_open {
            return;
        }
        let n = now();
        sk.card(ctx, "audience", Align2::RIGHT_BOTTOM, vec2(-18.0, -84.0), 340.0, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(sk.text("Audience participation", 800, 15.0, sk.pal.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if sk.quiet(ui, "Close") {
                        self.st.borrow_mut().ui.audience_card = false;
                    }
                });
            });
            ui.label(sk.small(format!("How careful: {}. Interrupting your drawing is {}.", match strict.as_str() { "relaxed" => "relaxed", "strict" => "strict", _ => "balanced" }, if drawing { "allowed" } else { "off" })));
            ui.add_space(4.0);
            ui.label(sk.text(fl_stream::summary::counts_line(&counts), 700, 13.0, sk.pal.text));
            ui.add_space(4.0);
            if queue.is_empty() {
                ui.label(sk.small("Nothing is waiting."));
            }
            for q in queue.iter().take(10) {
                ui.horizontal(|ui| {
                    ui.label(sk.body(&q.label));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(sk.small(fl_stream::summary::waited(n - q.at))));
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if sk.button(ui, "Stop everything", true, true) {
                    self.stop_audience();
                }
                if sk.button(ui, "Empty the queue", false, !queue.is_empty()) {
                    self.empty_queue();
                }
            });
        });
    }

    fn show_setups(&self, ctx: &Context, sk: &Skin) {
        // The vote box.
        let form = self.st.borrow().ui.vote_setup.clone();
        if let Some(mut f) = form {
            let mut go = false;
            let mut cancel = false;
            let cleaned = votes::clean_setup(&serde_json::json!({"question": f.question, "options": f.options, "seconds": if f.seconds == 0 { serde_json::Value::Null } else { serde_json::json!(f.seconds) }}));
            egui::Window::new(RichText::new("Start a vote").font(font(sk.look, 800, 16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).order(Order::Foreground).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(sk.small("Chat votes, Frameling counts, and you decide. Nothing changes in your drawing by itself."));
                ui.add_space(6.0);
                ui.label(sk.body("What is the vote about?"));
                ui.add(egui::TextEdit::singleline(&mut f.question).char_limit(QUESTION_MAX).hint_text("Which colour next?").desired_width(f32::INFINITY));
                ui.add_space(4.0);
                let mut remove = None;
                let n = f.options.len();
                for (i, o) in f.options.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                        ui.painter().rect_filled(r, cr(11.0), OPTION_COLOURS[i % 6]);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, (i + 1).to_string(), font(sk.look, 800, 12.0), Color32::WHITE);
                        ui.add(egui::TextEdit::singleline(o).char_limit(OPTION_MAX).hint_text(match i { 0 => "Red", 1 => "Blue", _ => "Another option" }).desired_width(ui.available_width() - 30.0));
                        if n > MIN_OPTIONS && sk.quiet(ui, "\u{2715}") {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    f.options.remove(i);
                }
                if f.options.len() < MAX_OPTIONS && sk.quiet(ui, "+ Add an option") {
                    f.options.push(String::new());
                }
                ui.add_space(6.0);
                ui.label(sk.body("How long?"));
                ui.horizontal(|ui| {
                    for (secs, label) in votes::LENGTHS {
                        ui.selectable_value(&mut f.seconds, secs, label);
                    }
                });
                ui.label(sk.small("Your stream tool sends each vote to the actions door as vote.cast, with the option and a voter id."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Err(why) = &cleaned {
                        ui.label(sk.text(why, 700, 12.0, sk.pal.danger));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if sk.button(ui, "Start the vote", true, cleaned.is_ok()) {
                            go = true;
                        }
                        if sk.button(ui, "Cancel", false, true) {
                            cancel = true;
                        }
                    });
                });
            });
            if cancel {
                self.st.borrow_mut().ui.vote_setup = None;
            } else if go {
                if let Ok(setup) = cleaned {
                    let raw = serde_json::json!({"question": setup.question, "options": setup.options, "seconds": setup.seconds});
                    let secs = f.seconds;
                    {
                        let mut st = self.st.borrow_mut();
                        st.saved.vote_seconds = secs;
                        st.saved.save();
                    }
                    let me = self.weak();
                    self.with_audience_on(move || {
                        if let Some(s) = me.upgrade() {
                            match s.with(|st, _| st.core.start_vote(&raw)) {
                                Ok(()) => s.st.borrow_mut().ui.vote_setup = None,
                                Err(why) => s.toast_warn(&why),
                            }
                        }
                    });
                }
            } else {
                self.st.borrow_mut().ui.vote_setup = Some(f);
            }
        }
        // The guessing round's box.
        let form = self.st.borrow().ui.guess_setup.clone();
        if let Some(mut f) = form {
            let covered = self.st.borrow().core.covering();
            let n = now();
            let mut go = false;
            let mut cancel = false;
            let show = !covered || f.shown_until > n;
            let cleaned = guess::clean_setup(&serde_json::json!({"word": f.word, "seconds": if f.seconds == 0 { serde_json::Value::Null } else { serde_json::json!(f.seconds) }, "ending": if f.timer_ends { "timer" } else { "first" }}));
            egui::Window::new(RichText::new("Start a guessing game").font(font(sk.look, 800, 16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).order(Order::Foreground).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(sk.small(if covered { "Pick a secret word and draw it. Chat guesses, Frameling checks. While you type, the word shows as dots in case your viewers can see this window. Press the eye to check it." } else { "Pick a secret word and draw it. Chat guesses, Frameling checks. Your viewers only see the capture window, so the word shows plainly here and stays hidden from them until the reveal." }));
                ui.add_space(6.0);
                ui.label(sk.body("What will you draw?"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.word).password(!show).char_limit(guess::WORD_MAX).desired_width(ui.available_width() - 70.0));
                    if covered && sk.button(ui, if show { "Hide" } else { "Show" }, false, true) {
                        f.shown_until = if show { 0.0 } else { n + 6000.0 };
                    }
                });
                ui.horizontal(|ui| {
                    if sk.button(ui, "Pick one for me", false, true) {
                        let r = self.with(|st, _| st.core.rand());
                        f.word = guess::pick_word(r, &[f.word.clone()]);
                        f.note = "Picked one for you.".into();
                    }
                    let has_jar = self.st.borrow().core.jar.count() > 0;
                    if has_jar && sk.button(ui, "Pull from the jar", false, true) {
                        let t = self.with(|st, _| { let r = st.core.rand(); st.core.jar.pull_one(r).map(|s| s.text.clone()) });
                        if let Some(t) = t {
                            f.word = t;
                            f.note = "Pulled from the jar.".into();
                            self.remember_jar_pub();
                        }
                    }
                });
                if !f.note.is_empty() {
                    ui.label(sk.small(&f.note));
                }
                ui.add_space(6.0);
                ui.label(sk.body("How long?"));
                ui.horizontal(|ui| {
                    for (secs, label) in [(60u32, "1 minute"), (120, "2 minutes"), (180, "3 minutes"), (0, "Until I end it")] {
                        ui.selectable_value(&mut f.seconds, secs, label);
                    }
                });
                ui.label(sk.body("The round ends"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut f.timer_ends, false, "When someone gets it");
                    ui.selectable_value(&mut f.timer_ends, true, "When the time is up");
                });
                ui.label(sk.small("Your stream tool sends each guess to the actions door as guess.send, with the guess and a player id."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Err(why) = &cleaned {
                        ui.label(sk.text(why, 700, 12.0, sk.pal.danger));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if sk.button(ui, "Start the round", true, cleaned.is_ok()) {
                            go = true;
                        }
                        if sk.button(ui, "Cancel", false, true) {
                            cancel = true;
                        }
                    });
                });
            });
            if cancel {
                self.st.borrow_mut().ui.guess_setup = None;
            } else if go {
                if let Ok(setup) = cleaned {
                    let raw = serde_json::json!({"word": setup.word, "seconds": setup.seconds, "ending": if setup.ending == guess::Ending::Timer { "timer" } else { "first" }});
                    {
                        let mut st = self.st.borrow_mut();
                        st.saved.guess_seconds = f.seconds;
                        st.saved.save();
                    }
                    let me = self.weak();
                    self.with_audience_on(move || {
                        if let Some(s) = me.upgrade() {
                            match s.with(|st, _| st.core.start_round(&raw)) {
                                Ok(()) => s.st.borrow_mut().ui.guess_setup = None,
                                Err(why) => s.toast_warn(&why),
                            }
                        }
                    });
                }
            } else {
                self.st.borrow_mut().ui.guess_setup = Some(f);
            }
        }
    }
}
