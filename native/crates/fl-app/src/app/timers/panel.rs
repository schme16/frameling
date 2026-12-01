//! The Timers panel's body: the three timers as tabs, the big time, Start and the rest, the splits, and what you can set.

use super::model::{self, delta_words};
use super::{State, Tab};
use crate::app::controls::{self, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, themed_scroll, with_alpha};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Sense, Stroke, StrokeKind, Ui};
use std::cell::RefCell;
use std::rc::Rc;

pub struct TimersPanel {
    st: Rc<RefCell<State>>,
}

impl TimersPanel {
    pub fn new(st: Rc<RefCell<State>>) -> TimersPanel {
        TimersPanel { st }
    }
}

/// What the buttons asked for this frame, done after the drawing (the state is not changed while it is being read).
enum Act {
    Tab(Tab),
    Toggle,
    Reset,
    Skip,
    Split,
    Changed,
}

impl Panel for TimersPanel {
    fn id(&self) -> &str {
        "timers"
    }
    fn title(&self) -> &str {
        "Timers"
    }
    fn icon(&self) -> &str {
        "timer"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let sk = Skin::new(&pal, cx.look);
        let m = cx.look.metrics();
        let mut acts: Vec<Act> = Vec::new();
        let mut names: Option<String> = None;
        let full = ui.max_rect();
        ui.allocate_rect(full, Sense::hover());
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(full.shrink(10.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let mut st = self.st.borrow_mut();
        let w = ui.available_width();

        // The three timers, as chips.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for t in Tab::ALL {
                if chip(ui, sk, ("timers-tab", t.word()), t.word(), st.tab == t) {
                    acts.push(Act::Tab(t));
                }
            }
        });
        ui.add_space(14.0);

        // The big time, and what it is.
        let (text, label, progress, running) = shown(&st);
        let g = layout(ui.painter(), &text, font(cx.look, 800, 44.0), pal.text);
        let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 2.0), Sense::hover());
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, Color32::PLACEHOLDER);
        let g = layout(ui.painter(), &label, font(cx.look, 600, m.fs), pal.muted);
        let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 6.0), Sense::hover());
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, Color32::PLACEHOLDER);
        if let Some(p) = progress {
            let (bar, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
            let rad = CornerRadius::same(3);
            ui.painter().rect_filled(bar, rad, pal.line_soft);
            ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * p as f32, 6.0)), rad, if st.pomo.phase.is_break() && st.tab == Tab::Pomodoro { pal.accent } else { pal.chosen_bg });
        }
        ui.add_space(12.0);

        // Start, and the rest.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if controls::button(ui, sk, "timers-go", if running { "Pause" } else { "Start" }, false, true).clicked() {
                acts.push(Act::Toggle);
            }
            if st.tab == Tab::Stopwatch && controls::button(ui, sk, "timers-split", "Split", false, st.watch.running && !st.watch.finished()).clicked() {
                acts.push(Act::Split);
            }
            if st.tab == Tab::Pomodoro && controls::button(ui, sk, "timers-skip", "Skip", false, true).clicked() {
                acts.push(Act::Skip);
            }
            if controls::button(ui, sk, "timers-reset", "Reset", false, true).clicked() {
                acts.push(Act::Reset);
            }
        });
        ui.add_space(6.0);
        controls::tip(ui, sk, match st.tab {
            Tab::Pomodoro => "Work in focused rounds with a break after each. Skip moves on without counting the round.",
            Tab::Stopwatch => "Press Split at each step. Name the steps below and Frameling keeps your best run to race next time.",
            Tab::Countdown => "Counts down and rings when the time is up.",
        });
        ui.add_space(8.0);

        let list_h = ui.available_height().max(60.0);
        themed_scroll(ui, &pal, "timers-body", |ui| {
            ui.set_min_height(list_h.min(40.0));
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            match st.tab {
                Tab::Pomodoro => {
                    let done = st.pomo.done;
                    controls::head(ui, sk, "Rounds finished", Some(&done.to_string()));
                    ui.add_space(10.0);
                    let mut ch = false;
                    for (id, label, v, lo, hi) in [("work", "Focus round", st.settings.work_min, 5.0, 90.0), ("short", "Short break", st.settings.short_min, 1.0, 30.0), ("long", "Long break", st.settings.long_min, 5.0, 60.0)] {
                        let o = controls::slider(ui, sk, ("timers-len", id), label, v, &SliderSpec::new(lo, hi).step(1.0).curved(180.0), &format!("{} min", v.round()), true);
                        if let Some(n) = o.value {
                            match id {
                                "work" => st.settings.work_min = n.round(),
                                "short" => st.settings.short_min = n.round(),
                                _ => st.settings.long_min = n.round(),
                            }
                            ch = true;
                        }
                        ui.add_space(8.0);
                    }
                    let r = st.settings.rounds as f64;
                    let o = controls::slider(ui, sk, "timers-rounds", "Rounds before the long break", r, &SliderSpec::new(2.0, 8.0), &format!("{}", r as u32), true);
                    if let Some(n) = o.value {
                        st.settings.rounds = n.round() as u32;
                        ch = true;
                    }
                    if ch {
                        acts.push(Act::Changed);
                    }
                }
                Tab::Countdown => {
                    let secs = st.settings.countdown_secs;
                    let o = controls::slider(ui, sk, "timers-count", "Length", secs / 60.0, &SliderSpec::new(1.0, 120.0).step(1.0).curved(1440.0), &format!("{} min", (secs / 60.0).round()), !st.count.running);
                    if let Some(n) = o.value {
                        st.settings.countdown_secs = n.round() * 60.0;
                        acts.push(Act::Changed);
                    }
                }
                Tab::Stopwatch => {
                    splits_table(ui, sk, cx.look, &st);
                    ui.add_space(10.0);
                    controls::head(ui, sk, "Names for the splits", Some("one a line"));
                    ui.add_space(4.0);
                    let mut text = st.names_text.clone();
                    let r = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).desired_width(ui.available_width()).font(font(cx.look, 400, m.fs_small)).hint_text("Sketch\nLines\nColour"));
                    if r.changed() {
                        names = Some(text);
                    }
                    ui.add_space(4.0);
                    controls::tip(ui, sk, "With names, a run ends on the last one, and the fastest finished run is kept to race against.");
                }
            }
            ui.add_space(14.0);
            if controls::toggle(ui, sk, "timers-chime", "Ring a chime", st.chime, true) {
                st.chime = !st.chime;
                acts.push(Act::Changed);
            }
            ui.add_space(6.0);
            if controls::toggle(ui, sk, "timers-cheer", "Quill cheers", st.cheer, true) {
                st.cheer = !st.cheer;
                acts.push(Act::Changed);
            }
            ui.add_space(6.0);
            if controls::toggle(ui, sk, "timers-overlay", "Show on the stream overlay", st.on_overlay, true) {
                st.on_overlay = !st.on_overlay;
                acts.push(Act::Changed);
            }
        });

        for a in acts {
            match a {
                Act::Tab(t) => {
                    st.tab = t;
                    st.changed();
                }
                Act::Toggle => st.toggle(),
                Act::Reset => st.reset_here(),
                Act::Skip => {
                    let s = st.settings.clone();
                    st.pomo.skip(&s);
                }
                Act::Split => {
                    st.split();
                }
                Act::Changed => st.settings_changed(),
            }
        }
        if let Some(t) = names {
            st.set_names(&t);
        }
    }
}

/// The big time, what it is, how far through (0 to 1, for the ones that have an end) and whether it is going.
fn shown(st: &State) -> (String, String, Option<f64>, bool) {
    let s = &st.settings;
    match st.tab {
        Tab::Pomodoro => (model::clock(st.pomo.remaining_ms, false, true), st.pomo.label(s), Some(st.pomo.progress(s)), st.pomo.running),
        Tab::Countdown => (model::clock(st.count.remaining_ms, false, true), "Time left".to_string(), Some(1.0 - st.count.remaining_ms / (s.countdown_secs * 1000.0)), st.count.running),
        Tab::Stopwatch => (model::clock(st.watch.elapsed_ms, true, false), if st.watch.finished() { "Run finished".to_string() } else { format!("Next: {}", st.watch.next_name()) }, None, st.watch.running),
    }
}

fn chip(ui: &mut Ui, sk: Skin, id: impl std::hash::Hash + std::fmt::Debug, label: &str, on: bool) -> bool {
    let pal = sk.pal;
    let m = sk.look.metrics();
    let g = layout(ui.painter(), label, font(sk.look, 600, m.fs_small), if on { pal.chosen_fg } else { pal.text });
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(id), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let rad = CornerRadius::same(m.radius_small.round() as u8);
    let p = ui.painter();
    p.rect_filled(r, rad, if on { pal.chosen_bg } else if resp.hovered() { pal.hover_bg } else { pal.raised });
    p.rect_stroke(r, rad, Stroke::new(1.0, if on { pal.chosen_bg } else { pal.line }), StrokeKind::Inside);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp.clicked()
}

/// The splits taken so far: name, the lap, the time, and how far ahead or behind the best run (a gold lap is the best that split has had).
fn splits_table(ui: &mut Ui, sk: Skin, look: crate::app::shell::theme::Look, st: &State) {
    let pal = sk.pal;
    let m = look.metrics();
    if st.watch.splits.is_empty() {
        controls::tip(ui, sk, "Your splits show up here.");
        return;
    }
    let w = ui.available_width();
    for (i, sp) in st.watch.splits.iter().enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
        let gold = st.watch.gold(&st.race, i);
        let p = ui.painter();
        p.line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
        let name = layout(p, &sp.name, font(look, 600, m.fs_small), pal.text);
        p.galley(pos2(r.left(), r.center().y - name.size().y / 2.0), name, Color32::PLACEHOLDER);
        let delta = st.watch.delta(&st.race, i);
        let right = |p: &egui::Painter, text: &str, x: f32, color: Color32, weight: u16| {
            let g = layout(p, text, font(look, weight, m.fs_small), color);
            p.galley(pos2(x - g.size().x, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        };
        right(p, &model::clock(sp.at_ms, true, false), r.right(), pal.text, 400);
        if let Some(d) = delta {
            right(p, &delta_words(d), r.right() - w * 0.36, if d <= 0.0 { with_alpha(pal.accent, 1.0) } else { pal.muted }, 600);
        }
        right(p, &model::clock(sp.lap_ms, true, false), r.right() - w * 0.62, if gold { pal.accent } else { pal.muted }, if gold { 800 } else { 400 });
    }
}
