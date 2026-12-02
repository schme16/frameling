//! Stream control, in a window of its own (`src/streamboard/page.tsx`, `sideView.tsx`, `main/streamboardWindow.ts`): the private side of
//! the stream, for a second screen. Big buttons to start a vote, pull a prompt, switch audience participation on or off and stop
//! everything, plus the vote being written, the secret word, the guesses and every waiting prompt. It works while you keep drawing.
//!
//! Whether it is private is one answer, the one Frameling already asks ("What can your viewers see?"): while the board might be seen,
//! covered words are left out of what it is handed at all, not hidden afterwards.

use super::ui::Skin;
use super::{Stream, now};
use crate::app::prefs::widgets::cr;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::with_alpha;
use egui::{Align2, Color32, Context, Frame, Margin, RichText, Sense, Stroke, StrokeKind, Ui, ViewportBuilder, ViewportId, vec2};
use fl_stream::board::{self, CommandInfo, Layout, PressPlan, Tone};
use fl_stream::votes;
use std::collections::HashSet;

impl Stream {
    fn layout(&self) -> Layout {
        board::read_layout(&self.st.borrow().saved.board_layout)
    }

    fn set_layout(&self, l: &Layout) {
        let mut st = self.st.borrow_mut();
        st.saved.board_layout = l.to_json();
        st.saved.save();
    }

    fn privacy_facts(&self, apart: bool) -> board::PrivacyFacts {
        board::PrivacyFacts { answer: self.choices.current_choice("audience.view"), on_stream: self.choices.current_choice("streamboard.onstream").as_deref() == Some("onstream"), apart }
    }

    /// Draws Stream control as a window of its own while it is open. `info` says what a command can do now.
    pub fn show_board(&self, ctx: &Context, sk: &Skin) {
        if !self.st.borrow().ui.board.open {
            return;
        }
        let on_top = self.choices.current_choice("streamboard.top").as_deref() == Some("top");
        let mut b = ViewportBuilder::default().with_title("Stream control").with_inner_size([700.0, 760.0]).with_min_inner_size([420.0, 360.0]).with_app_id("frameling");
        if on_top {
            b = b.with_always_on_top();
        }
        // For pictures: beside the drawing window, as the Electron board is.
        if std::env::var_os("FRAMELING_STREAM_DEMO").is_some() {
            b = b.with_position([640.0, 0.0]).with_inner_size([960.0, 800.0]);
        }
        let sk = *sk;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("stream-control-board"), b, |ui, _class| {
            if ui.input(|i| i.viewport().close_requested()) {
                self.st.borrow_mut().ui.board.open = false;
                return;
            }
            Frame::new().fill(sk.pal.bg).inner_margin(Margin::same(14)).show(ui, |ui| {
                let room = (ui.available_height() - 64.0).max(80.0);
                egui::ScrollArea::vertical().max_height(room).auto_shrink([false, false]).show(ui, |ui| self.board_page(ui, &sk));
                ui.add_space(8.0);
                self.board_stop(ui, &sk);
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn board_page(&self, ui: &mut Ui, sk: &Skin) {
        let layout = self.layout();
        let sit = self.situation();
        let (arranging, lifted) = {
            let st = self.st.borrow();
            (st.ui.board.arranging, st.ui.board.lifted.clone())
        };
        let info = |cmd: &str| -> Option<CommandInfo> { self.hub_command_info(cmd) };
        let facts = self.privacy_facts(false);
        let privacy = board::privacy_of(&facts);
        let covers = !privacy.private;
        // The top: the audience pill (pressing it switches participation on or off) and the way to arrange the buttons.
        ui.horizontal(|ui| {
            let on = sit.audience_on;
            let label = if on { "Audience participation: on" } else { "Audience participation: off" };
            let g = ui.painter().layout_no_wrap(label.into(), font(sk.look, 800, 13.0), if on { Color32::from_rgb(0x2a, 0x20, 0x00) } else { sk.pal.muted });
            let size = g.size() + vec2(32.0, 14.0);
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            ui.painter().rect_filled(r, cr(size.y / 2.0), if on { sk.pal.sunny } else { sk.pal.raised });
            ui.painter().rect_stroke(r, cr(size.y / 2.0), Stroke::new(1.0, if on { sk.pal.sunny_deep } else { sk.pal.line }), StrokeKind::Inside);
            ui.painter().galley(r.min + vec2(16.0, 7.0), g, Color32::PLACEHOLDER);
            if resp.clicked() {
                self.hub.run_command("audience.toggle");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if sk.button(ui, if arranging { "Done" } else { "Arrange" }, arranging, true) {
                    let mut st = self.st.borrow_mut();
                    st.ui.board.arranging = !arranging;
                    st.ui.board.lifted = None;
                }
            });
        });
        // The prompt in your hand, big: covered until you press to read it while the board might be seen.
        let hand = self.st.borrow().core.jar.hand.clone();
        if let Some(h) = &hand {
            let readp = self.st.borrow().ui.board.read_prompt == Some(h.id);
            let p = board::prompt_view(Some((h.id, &h.text)), covers, if readp { Some(h.id) } else { None }, &|t| t.to_string());
            ui.add_space(8.0);
            if let Some(p) = p {
                Frame::new().fill(sk.pal.panel).stroke(Stroke::new(1.0, sk.pal.line)).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        match &p.text {
                            Some(t) => ui.label(sk.text(t, 800, 22.0, sk.pal.text)),
                            None => ui.label(sk.text("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}", 800, 22.0, sk.pal.muted)),
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if p.covered {
                                if sk.button(ui, "Read it", false, true) {
                                    self.st.borrow_mut().ui.board.read_prompt = Some(h.id);
                                }
                            } else if covers && sk.button(ui, "Cover it", false, true) {
                                self.st.borrow_mut().ui.board.read_prompt = None;
                            }
                        });
                    });
                });
            }
        }
        if let Some(said) = self.st.borrow().ui.board.said.clone() {
            ui.label(sk.text(said, 700, 12.5, sk.pal.danger));
        }
        ui.add_space(8.0);
        if arranging {
            ui.horizontal(|ui| {
                ui.label(sk.small("Press a button to pick it up, then the spot you want it in. The arrows do the same."));
                if sk.button(ui, "Smaller", false, layout.size > 0) {
                    self.set_layout(&board::resize(&layout, -1));
                }
                if sk.button(ui, "Bigger", false, layout.size + 1 < board::SIZE_STEPS.len()) {
                    self.set_layout(&board::resize(&layout, 1));
                }
                if !board::same_layout(&layout, &board::default_layout()) && sk.button(ui, "Back to the usual", false, true) {
                    self.set_layout(&board::default_layout());
                }
            });
            ui.label(sk.small(format!("Button size: {}", board::SIZE_STEPS[layout.size])));
        }
        let mut act: Option<(String, bool)> = None;
        let mut moved: Option<Layout> = None;
        let wide = ui.available_width() >= 760.0;
        let total = ui.available_width();
        let gap_c = 14.0;
        let left_w = if wide { ((total - gap_c) * 0.52).floor() } else { total };
        let right_w = if wide { total - gap_c - left_w } else { total };
        let mut left = |ui: &mut Ui| {
        // The buttons.
        let tiles = board::tile_views(&sit, &layout, &info);
        let min = board::MIN_TILE_PX[layout.size];
        let avail = ui.available_width();
        let gap = 10.0;
        let cols = (((avail + gap) / (min + gap)).floor() as usize).max(1);
        let w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
        let h = 100.0 + layout.size as f32 * 26.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for (i, t) in tiles.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                let hover = resp.hovered() && t.enabled;
                let is_lifted = lifted.as_deref() == Some(t.id.as_str());
                let (fill, fg) = match (t.tone, t.on) {
                    (Tone::Audience, Some(true)) => (sk.pal.sunny, Color32::from_rgb(0x2a, 0x20, 0x00)),
                    (Tone::Switch, Some(true)) => (sk.pal.chosen_bg, sk.pal.chosen_fg),
                    _ => (sk.pal.raised, sk.pal.text),
                };
                let fade = if t.enabled || arranging { 1.0 } else { 0.55 };
                ui.painter().rect_filled(r, crate::app::shell::theme::card_radius(), with_alpha(if hover { sk.pal.hover_bg } else { fill }, fade));
                ui.painter().rect_stroke(r, crate::app::shell::theme::card_radius(), Stroke::new(if is_lifted { 3.0 } else { 1.0 }, if is_lifted { sk.pal.accent } else { sk.pal.line }), StrokeKind::Inside);
                let label = ui.painter().layout(t.label.clone(), font(sk.look, 800, 20.0 + layout.size as f32 * 2.0), with_alpha(if hover { sk.pal.text } else { fg }, fade), w - 28.0);
                let below = label.size().y;
                ui.painter().galley(r.min + vec2(14.0, 12.0), label, Color32::PLACEHOLDER);
                if !t.caption.is_empty() {
                    let cap = ui.painter().layout(t.caption.clone(), font(sk.look, 600, 14.0 + layout.size as f32), with_alpha(if fill == sk.pal.raised { sk.pal.muted } else { fg }, fade), w - 24.0);
                    ui.painter().galley(r.min + vec2(14.0, 18.0 + below), cap, Color32::PLACEHOLDER);
                }
                if arranging {
                    ui.painter().text(r.right_top() + vec2(-10.0, 8.0), Align2::RIGHT_TOP, "\u{2630}", font(sk.look, 700, 14.0), sk.pal.muted);
                }
                if resp.clicked() {
                    if arranging {
                        match &lifted {
                            Some(l) if *l != t.id => moved = Some(board::move_onto(&layout, l, &t.id)),
                            Some(_) => self.st.borrow_mut().ui.board.lifted = None,
                            None => self.st.borrow_mut().ui.board.lifted = Some(t.id.clone()),
                        }
                        if moved.is_some() {
                            self.st.borrow_mut().ui.board.lifted = None;
                        }
                    } else {
                        act = Some((t.id.clone(), t.enabled));
                    }
                }
                let _ = i;
                if !t.enabled && !arranging {
                    resp.on_hover_text(&t.why);
                }
            }
        });
        if arranging {
            if let Some(l) = &lifted {
                ui.horizontal(|ui| {
                    ui.label(sk.small(format!("Picked up: {}.", board::tile_by_id(l).map(|d| d.name).unwrap_or(""))));
                    if sk.button(ui, "Earlier", false, true) {
                        moved = Some(board::nudge(&layout, l, -1));
                    }
                    if sk.button(ui, "Later", false, true) {
                        moved = Some(board::nudge(&layout, l, 1));
                    }
                    if sk.button(ui, "Put it away", false, true) {
                        moved = Some(board::put_away(&layout, l));
                        self.st.borrow_mut().ui.board.lifted = None;
                    }
                });
            }
            if !layout.hidden.is_empty() {
                ui.add_space(6.0);
                ui.label(sk.text("Put away", 800, 13.0, sk.pal.text));
                for id in &layout.hidden {
                    if let Some(d) = board::tile_by_id(id) {
                        ui.horizontal(|ui| {
                            ui.label(sk.body(d.name));
                            ui.label(sk.small(d.about));
                            if sk.button(ui, "Bring back", false, true) {
                                moved = Some(board::bring_back(&layout, id));
                            }
                        });
                    }
                }
            }
        }
        };
        let right = |ui: &mut Ui| {
            // Is it private, and why, in the words the streamer reads.
            let line = board::privacy_line(&privacy);
            Frame::new().fill(sk.pal.panel).stroke(Stroke::new(1.5, if privacy.private { sk.pal.ok } else { sk.pal.line })).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(sk.text(line, 700, 12.5, sk.pal.text));
                if self.choices.current_choice("streamboard.onstream").as_deref() != Some("onstream") && sk.button(ui, "This board is on my stream", false, true) {
                    // Whoever puts the board on stream on purpose says so once with a switch, and never as a question.
                    self.choices.set_choice("streamboard.onstream", Some("onstream"));
                }
                if sk.button(ui, "What can my viewers see?", false, true) {
                    self.hub.run_command("audience.view");
                }
            });
            ui.add_space(8.0);
            self.board_private_side(ui, sk, covers);
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    left(ui);
                });
                ui.add_space(gap_c);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    right(ui);
                });
            });
        } else {
            left(ui);
            ui.add_space(10.0);
            right(ui);
        }
        if let Some(l) = moved {
            self.set_layout(&l);
        }
        if let Some((id, enabled)) = act {
            self.press_tile(&id, enabled, &sit);
        }
    }

    /// The red button: the same place every time, under everything.
    fn board_stop(&self, ui: &mut Ui, sk: &Skin) {
        let stop_ok = self.hub_command_info(board::STOP_COMMAND).is_none_or(|i| i.enabled);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
        ui.painter().rect_filled(r, cr(14.0), if resp.hovered() { Color32::from_rgb(0xc0, 0x25, 0x25) } else { Color32::from_rgb(0xa8, 0x1e, 0x1e) });
        ui.painter().text(r.center(), Align2::CENTER_CENTER, board::STOP_LABEL, font(sk.look, 800, 16.0), Color32::WHITE);
        if resp.clicked() && stop_ok {
            self.stop_audience();
        }
    }


    fn press_tile(&self, id: &str, _enabled: bool, sit: &board::Situation) {
        let tile = board::tile_by_id(id);
        let Some(def) = tile else { return };
        let face = (def.face)(sit);
        let info = self.hub_command_info(face.command);
        let front = self.choices.remembered_choice("streamboard.front");
        match board::press_plan(id, sit, info.as_ref(), front.as_deref()) {
            PressPlan::Say(s) => self.st.borrow_mut().ui.board.said = Some(s),
            PressPlan::Run { raise, ask } => {
                self.st.borrow_mut().ui.board.said = None;
                if ask {
                    // The first time a button opens a setup box, ask whether the drawing window comes forward.
                    let me = self.weak();
                    let cmd = face.command.to_string();
                    let _ = self.choices.with_choice("streamboard.front", move |_| if let Some(s) = me.upgrade() { s.hub.run_command(&cmd) }, &fl_doc::choices::AskOpts::default());
                } else {
                    self.hub.run_command(face.command);
                }
                if raise {
                    self.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
            }
        }
    }

    /// Whether a command exists, can run now and why not: read from the table the shell keeps.
    fn hub_command_info(&self, id: &str) -> Option<CommandInfo> {
        // The commands this part owns say for themselves; the others (view.streamSafe, capture.toggle, stream.obsLook) are other parts' and may not be there.
        let mine = self.owned_command_state(id)?;
        Some(mine)
    }

    fn owned_command_state(&self, id: &str) -> Option<CommandInfo> {
        let st = self.st.borrow();
        let c = &st.core;
        let on = |f: &str| c.feature_on(f);
        let (enabled, reason): (bool, &str) = match id {
            "votes.start" => (on("stream-votes") && c.vote.is_none(), if c.vote_open() { "A vote is already going. End it first." } else if c.vote.is_some() { "Close the last result first." } else { "Chat votes are switched off. Turn them on in Preferences > Streaming." }),
            "votes.end" => (c.vote_open(), "No vote is going right now."),
            "votes.close" => (c.vote.is_some(), "There is no vote on screen."),
            "guess.start" => (on("stream-guess") && c.round.is_none(), if c.round_open() { "A round is already going. Reveal it first." } else if c.round.is_some() { "Close the last result first." } else { "The guessing game is switched off. Turn it on in Preferences > Streaming." }),
            "guess.end" => (c.round_open(), "No round is going right now."),
            "guess.close" => (c.round.is_some(), "There is no round on screen."),
            "guess.hint" => (c.round.as_ref().is_some_and(|r| r.is_open() && r.view().hints_left > 0), "No round is going, or every hint is given."),
            "promptjar.pull" => (on("prompt-jar") && !c.jar.slips.is_empty(), "The jar is empty."),
            "promptjar.pass" | "promptjar.putBack" => (c.jar.hand.is_some(), "No prompt is in your hand."),
            "audience.toggle" => (saved_any(&st), "The streaming tools are switched off."),
            "audience.drawing" => (saved_any(&st), "The streaming tools are switched off."),
            "audience.clearQueue" => (st.gate.queue_len() > 0, "Nothing is waiting."),
            "audience.kill" => (true, ""),
            "dares.stop" => (c.dare_going(), "No dare is going."),
            "penmods.stop" => (c.claims.contains_key(&super::core::Resource::Pen), "No pen modifier is on."),
            // Other parts' commands: Stream-safe, the capture view and OBS are not here yet.
            _ => return Some(CommandInfo { exists: false, enabled: false, reason: None }),
        };
        Some(CommandInfo { exists: true, enabled, reason: (!reason.is_empty()).then(|| reason.to_string()) })
    }

    fn board_private_side(&self, ui: &mut Ui, sk: &Skin, covers: bool) {
        let n = now();
        // The vote being written and counted.
        let (vote, round, jar, hand) = {
            let st = self.st.borrow();
            let c = &st.core;
            (c.vote.as_ref().map(|v| (v.view(), c.vote_open())), c.round.as_ref().map(|r| (r.view(), r.secret().to_string(), r.recent().iter().map(|g| (g.text.clone(), g.right)).collect::<Vec<_>>())), c.jar.slips.iter().map(|s| (s.id, s.text.clone())).collect::<Vec<_>>(), c.jar.hand.as_ref().map(|h| (h.id, h.text.clone())))
        };
        if let Some((v, open)) = vote {
            let side = board::vote_side(if open { board::Phase::Open } else { board::Phase::Result }, Some(&v));
            section(ui, sk, "Vote", |ui| {
                ui.label(sk.text(&side.question, 800, 15.0, sk.pal.text));
                for (i, o) in side.options.iter().enumerate() {
                    let colour = super::ui::OPTION_COLOURS[i % super::ui::OPTION_COLOURS.len()];
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), sk.pal.panel);
                    let mut fill = r;
                    fill.set_width(r.width() * (o.percent as f32 / 100.0));
                    ui.painter().rect_filled(fill, cr(8.0), with_alpha(colour, 0.55));
                    let (n, _) = (r.left_center() + vec2(10.0, 0.0), 0);
                    ui.painter().circle_filled(n + vec2(9.0, 0.0), 9.0, colour);
                    ui.painter().text(n + vec2(9.0, 0.0), Align2::CENTER_CENTER, (i + 1).to_string(), font(sk.look, 800, 11.0), Color32::WHITE);
                    ui.painter().text(n + vec2(26.0, 0.0), Align2::LEFT_CENTER, &o.text, font(sk.look, 800, 14.0), sk.pal.text);
                    ui.painter().text(r.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, format!("{} ({}%)", o.count, o.percent), font(sk.look, 800, 12.0), sk.pal.text);
                    ui.add_space(4.0);
                }
                ui.label(sk.small(if open { format!("{} in. {}", side.total, side.ends_at.map(|e| format!("{} left.", votes::clock(votes::seconds_left(e, n)))).unwrap_or_default()) } else { side.outcome.clone() }));
            });
        }
        if let Some((v, secret, recent)) = round {
            let side = board::guess_side(if v.open { board::Phase::Open } else { board::Phase::Result }, Some(&v), Some(&secret), &recent, covers, self.st.borrow().ui.board.read_guesses, &|t| t.to_string());
            section(ui, sk, "Guessing game", |ui| {
                match (&side.word, &side.answer) {
                    (Some(w), _) => ui.label(sk.text(format!("The word is {w}"), 800, 16.0, sk.pal.text)),
                    (None, Some(a)) => ui.label(sk.text(format!("The word was {a}"), 800, 16.0, sk.pal.text)),
                    _ => ui.label(sk.small("The word stays covered here while your viewers might see this board.")),
                };
                ui.label(sk.small(format!("{} guessing, {} guesses, {} got it. Closest: {}.", side.players, side.guesses, side.solvers, side.warmth)));
                if side.rows_covered {
                    ui.label(sk.small("The guesses are covered until you read them."));
                    if sk.button(ui, "Read the guesses", false, true) {
                        self.st.borrow_mut().ui.board.read_guesses = true;
                    }
                }
                for r in side.rows.iter().take(12) {
                    ui.label(sk.small(match (&r.text, r.right) { (Some(t), false) => t.clone(), (_, true) => "Got it".into(), (None, false) => String::new() }));
                }
            });
        }
        // The prompt jar: every waiting prompt, covered until read.
        if !jar.is_empty() || hand.is_some() {
            let read: HashSet<u64> = self.st.borrow().ui.board.read_slips.clone();
            let side = board::jar_side(&jar, fl_stream::jar::JAR_MAX, covers, &read, &|t| t.to_string());
            section(ui, sk, "Prompt jar", |ui| {
                ui.label(sk.small(format!("{} of {} waiting.", side.count, side.max)));
                let mut pulled = None;
                for s in side.slips.iter().take(30) {
                    ui.horizontal(|ui| {
                        match &s.text {
                            Some(t) => ui.label(sk.body(t)),
                            None => ui.label(sk.small("Covered")),
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if sk.quiet(ui, "Pull this one") {
                                pulled = Some(s.id);
                            }
                            if s.covered && sk.quiet(ui, "Read") {
                                self.st.borrow_mut().ui.board.read_slips.insert(s.id);
                            }
                        });
                    });
                }
                if let Some(id) = pulled {
                    self.with(|st, _| st.core.jar.pull_slip(id).map(|_| ()));
                    self.remember_jar_pub();
                }
                if side.any_covered && sk.button(ui, "Read them all", false, true) {
                    let ids: Vec<u64> = jar.iter().map(|j| j.0).collect();
                    self.st.borrow_mut().ui.board.read_slips.extend(ids);
                }
                if side.any_read && sk.quiet(ui, "Cover them again") {
                    self.st.borrow_mut().ui.board.read_slips.clear();
                }
            });
        }
    }
}

fn saved_any(st: &super::St) -> bool {
    super::saved::STREAM_FEATURES.iter().any(|f| st.core.feature_on(f))
}

fn section(ui: &mut Ui, sk: &Skin, title: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(sk.pal.raised).stroke(Stroke::new(1.0, sk.pal.line)).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title.to_uppercase()).font(font(sk.look, 800, 11.0)).color(sk.pal.muted));
        add(ui);
    });
    ui.add_space(8.0);
}
