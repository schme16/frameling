//! The first-run hello's screen (`src/ui/onboarding/Onboarding.tsx`): Quill on the left with what he says, the step on the right, and the foot with
//! Skip, the dots and Back and Next. Every step can be skipped. What was chosen is handed back when it ends; the window does the rest (the
//! workspace, the example or the quest, the areas put away).

use std::time::Instant;

use egui::{pos2, vec2, Color32, Context, Id, Rect, Sense, Stroke, StrokeKind, Ui};

use super::flow::*;
use crate::app::files::quill::Quill;
use crate::app::files::ui::{self, Kind};
use crate::app::mascot::lines::{line, lines};
use crate::app::mascot::scripts as qs;
use crate::app::mascot::timing::Beat;
use crate::app::prefs::theme_art;
use crate::app::prefs::widgets::{self, cr, Change, Control, Cx, Opt};
use crate::app::shell::prefs::ModePref;
use crate::app::shell::theme::{font, Look, Mode, Palette};
use crate::app::shell::Shell;

const W: f32 = 900.0;
const SIDE_W: f32 = 260.0;
const TITLES: [&str; 5] = ["Hello from Quill", "What would you like to make?", "Pick your colours", "A few handy settings", "All set!"];

/// How the hello ended.
pub enum Out {
    /// Still open.
    Open,
    /// Skipped part way: the window says so and, on a first run, shows the welcome sheet.
    Skipped,
    Finished { go: Go, state: FlowState, plan: Plan },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go {
    Quest,
    Template,
    Blank,
}

/// What the person has to wait for: Quill saying goodbye or hello again after the switch on the settings step.
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Bye(Instant),
    Back(Instant),
}

/// What the window knows that the hello's suggestion needs.
pub struct Know<'a> {
    pub completed: &'a [String],
    /// The areas that would be put away for the picks so far, and their plain names.
    pub tuck_ids: Vec<String>,
    pub tuck_names: Vec<String>,
    /// Whether Tiles and levels can be made (the Tiles feature is on).
    pub tiles_on: bool,
    /// The example the suggestion would open, by name, when there is one.
    pub template_name: Option<String>,
}

pub struct Onboarding {
    state: Option<FlowState>,
    quill: Quill,
    /// When the person last touched anything, for Quill nodding off.
    poked: Instant,
    asleep: u8,
    beat: u32,
    seen_step: &'static str,
    mood: Option<Mood>,
    /// Which mode's themes show, when the mode follows the computer.
    looking_dark: bool,
    /// What the name box holds as it is typed.
    drafts: std::collections::HashMap<String, String>,
    /// Who opened it: the first start, or "Meet Quill again" (a skip then goes back to where it was).
    pub first_run: bool,
    rolls: u32,
    /// The quest that was being played last frame, to tell when one starts.
    quest_seen: Option<String>,
}

impl Default for Onboarding {
    fn default() -> Self {
        Onboarding { state: None, quill: Quill::new(), poked: Instant::now(), asleep: 0, beat: 0, seen_step: "hello", mood: None, looking_dark: true, drafts: Default::default(), first_run: false, rolls: 0, quest_seen: None }
    }
}

fn random() -> f64 {
    // A cheap, good-enough stream: the clock, scrambled.
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1) as u64;
    let x = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((x >> 11) as f64) / ((1u64 << 53) as f64)
}

impl Onboarding {
    pub fn open(&mut self, first_run: bool) {
        let name = silly_name(&mut random, None);
        self.state = Some(start_flow(&name));
        self.first_run = first_run;
        self.poked = Instant::now();
        self.asleep = 0;
        self.beat = 0;
        self.mood = None;
        self.seen_step = "hello";
    }

    /// Opens it on a step (for a picture of one): `hello`, `make`, `themes`, `prefs` or `done`, with a pick or two so the later ones have something to say.
    pub fn open_at(&mut self, step: &str) {
        self.open(false);
        if let Some(s) = self.state.as_mut() {
            for a in [FlowAction::Goto(step.to_string())] {
                *s = reduce_flow(s, &a);
            }
            if matches!(step, "done" | "themes" | "prefs") {
                for i in ["sprites", "motion"] {
                    *s = reduce_flow(s, &FlowAction::Toggle(i.to_string()));
                }
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.state.is_some()
    }

    /// A quest started while the hello was up: the hello steps aside without a word. Left open, its backdrop took the first press on the quest
    /// card (Show me) as a click away and answered with a toast, and the press did nothing. Give it the quest being played now (None when there is
    /// none); true when it put the hello away.
    pub fn make_way_for_quest(&mut self, playing: Option<&str>) -> bool {
        let started = playing.is_some() && self.quest_seen.as_deref() != playing;
        self.quest_seen = playing.map(str::to_string);
        if started && self.state.is_some() {
            self.state = None;
            self.mood = None;
            return true;
        }
        false
    }

    pub fn interests(&self) -> Vec<String> {
        self.state.as_ref().map(|s| s.interests.clone()).unwrap_or_default()
    }

    fn set_step_marks(&mut self, step: &'static str) {
        if step != self.seen_step {
            self.seen_step = step;
            self.beat += 1;
            self.asleep = 0;
            self.poked = Instant::now();
            self.mood = None;
        }
    }
}

fn seg(ui: &mut Ui, cx: &mut Cx, id: Id, options: &[(&str, &str)], value: &str) -> Option<String> {
    let c = Control::Seg { options: options.iter().map(|(i, l)| Opt::new(i, l)).collect(), value: value.to_string() };
    let size = c.size(ui, cx);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    match widgets::control(ui, cx, id, r, &c, true) {
        Some(Change::Seg(v)) => Some(v),
        _ => None,
    }
}

fn switch(ui: &mut Ui, cx: &mut Cx, id: Id, on: bool) -> Option<bool> {
    let (r, _) = ui.allocate_exact_size(vec2(widgets::SWITCH_W, widgets::SWITCH_H), Sense::hover());
    match widgets::control(ui, cx, id, r, &Control::Switch { on }, true) {
        Some(Change::Switch(v)) => Some(v),
        _ => None,
    }
}

fn quill_beats(s: &FlowState, loves: bool, beat: u32) -> Vec<Beat> {
    match s.step {
        "hello" => {
            if beat <= 1 {
                vec![Beat::held("wave", 2400.0), Beat::held("talk", 3000.0), Beat::new("idle")]
            } else {
                vec![Beat::held("talk", 2400.0), Beat::new("idle")]
            }
        }
        "make" => {
            if s.last_pick.is_some() {
                vec![Beat::new("cheer"), Beat::new("idle")]
            } else {
                vec![Beat::held("point", 1600.0), Beat::new("idle")]
            }
        }
        "themes" => {
            if loves {
                vec![Beat::new("cheer"), Beat::new("cheer"), Beat::new("idle")]
            } else {
                vec![Beat::held("talk", 2600.0), Beat::new("idle")]
            }
        }
        "prefs" => vec![Beat::held("think", 1800.0), Beat::new("idle")],
        _ => vec![Beat::held("draw", 2200.0), Beat::new("cheer"), Beat::held("wave", 1600.0), Beat::new("idle")],
    }
}

/// What Quill says on each step.
fn quill_words(s: &FlowState, strawberry: &str, loves: bool, quill_on: bool, name: &str) -> Vec<String> {
    match s.step {
        "hello" => lines("onboarding.hello", &[]),
        "make" => vec![make_reaction(&s.interests, s.last_pick.as_deref())],
        "themes" => lines(if loves { "onboarding.themes.loved" } else { "onboarding.themes.hint" }, &[("theme", strawberry)]),
        "prefs" => lines(if quill_on { "onboarding.prefs.on" } else { "onboarding.prefs.off" }, &[]),
        _ => {
            let mut v = lines("onboarding.name", &[]);
            let shown = if name.trim().is_empty() { line("onboarding.done.noName", &[]) } else { name.trim().to_string() };
            v.extend(lines("onboarding.done", &[("name", &shown)]));
            v
        }
    }
}

impl Onboarding {
    /// Draws the hello. Called once a frame while it is open.
    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, know: &Know) -> Out {
        let Some(mut s) = self.state.clone() else { return Out::Open };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let m = look.metrics();
        self.quill.ensure(ctx);
        // Anything the person does wakes Quill.
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)))) {
            self.poked = Instant::now();
            if self.asleep == 1 {
                self.asleep = 2;
            }
        }
        if self.asleep == 0 && self.poked.elapsed().as_millis() as f64 > DOZE_MS {
            self.asleep = 1;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        self.set_step_marks(s.step);
        let themes: Vec<crate::app::shell::theme::Theme> = shell.themes().list.clone();
        let like: Vec<ThemeLike> = themes.iter().map(|t| ThemeLike { id: t.id.clone(), name: t.name.clone(), dark: t.mode == Mode::Dark }).collect();
        let picked = |dark: bool| like.iter().find(|t| t.id == if dark { shell.prefs.dark_theme.clone() } else { shell.prefs.light_theme.clone() }).cloned();
        let loved = [picked(true), picked(false)].into_iter().flatten().find(|t| is_strawberry(Some(t)));
        let loves = loved.is_some();
        let berry = loved.map(|t| t.name).or_else(|| strawberry_for(&like, false).map(|t| t.name.clone())).or_else(|| strawberry_for(&like, true).map(|t| t.name.clone())).unwrap_or_else(|| "Strawberry".to_string());
        let plan = plan_for(&s.interests.iter().filter(|i| *i != "tiles" || know.tiles_on).cloned().collect::<Vec<_>>(), know.completed);

        // What Quill says and does: a goodbye or a welcome back, or nodding off, or the step's own.
        let quill_on = shell.prefs.show_quill;
        let (words, beats): (Vec<String>, Vec<Beat>) = match self.mood {
            Some(Mood::Bye(at)) if at.elapsed().as_millis() as f64 > qs::SAD_HOLD_LONG + 2200.0 => {
                self.mood = None;
                (quill_words(&s, &berry, loves, quill_on, &s.name), quill_beats(&s, loves, self.beat))
            }
            Some(Mood::Back(at)) if at.elapsed().as_millis() > 3000 => {
                self.mood = None;
                (quill_words(&s, &berry, loves, quill_on, &s.name), quill_beats(&s, loves, self.beat))
            }
            Some(Mood::Bye(_)) => (qs::goodbye_long(), qs::goodbye_script(false)),
            Some(Mood::Back(_)) => (vec![qs::welcome_back()], qs::welcome_back_script()),
            None => match self.asleep {
                1 => (lines("onboarding.doze.asleep", &[]), vec![Beat::new("sleep")]),
                2 => {
                    let mut w = lines("onboarding.doze.woke", &[]);
                    w.extend(quill_words(&s, &berry, loves, quill_on, &s.name));
                    (w, vec![Beat::new("oops"), Beat::new("idle")])
                }
                _ => (quill_words(&s, &berry, loves, quill_on, &s.name), quill_beats(&s, loves, self.beat)),
            },
        };
        let show_quill = quill_on || matches!(self.mood, Some(Mood::Bye(_)));

        let mut action: Option<FlowAction> = None;
        let mut finish: Option<Go> = None;
        let mut leave = false;
        ui::raise(ctx, "onboarding");
        if ui::backdrop(ctx, &pal, "onboarding") || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            leave = true;
        }
        let pv = (shell.prefs.look, shell.prefs.sounds, shell.prefs.show_quill, shell.prefs.theme, shell.prefs.dark_theme.clone(), shell.prefs.light_theme.clone());
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        let side_w = SIDE_W;
        let main_w = W - side_w - 56.0;
        let i = step_index(s.step);
        let last = s.step == "done";
        let mut quill_switch: Option<bool> = None;
        let mut prefs_edit: Option<Box<dyn FnOnce(&mut crate::app::shell::prefs::Prefs)>> = None;
        let mut interests_toggle: Option<String> = None;
        let mut name_roll = false;
        ui::window(ctx, &mut cx, "onboarding", W, true, |ui, cx| {
            let (pal, look) = (cx.pal.clone(), cx.look);
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 20, bottom: 8 }).show(ui, |ui| {
                ui.set_width(W - 44.0);
                let top = ui.cursor().min;
                // Quill's side: what he says in bubbles, and him.
                let mut y = 0.0f32;
                let p = ui.painter().clone();
                for (n, w) in words.iter().enumerate() {
                    let g = p.layout_job(egui::text::LayoutJob::simple(w.clone(), font(look, 600, m.fs), pal.text, side_w - 28.0));
                    let r = Rect::from_min_size(top + vec2(0.0, y), vec2(side_w, g.size().y + 20.0));
                    // A bubble pops in, one after another.
                    let t = ui.ctx().animate_value_with_time(Id::unique(("ob-bubble", s.step, n, self.beat, self.rolls)), 1.0, 0.0);
                    let _ = t;
                    p.rect_filled(r, cr(m.radius), pal.panel_2);
                    p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                    p.galley(r.min + vec2(14.0, 10.0), g, Color32::PLACEHOLDER);
                    y += r.height() + 8.0;
                }
                if show_quill {
                    let side = 168.0;
                    self.quill.paint(&p, top + vec2((side_w - self.quill.drawn(side)) / 2.0, y + 6.0), &beats, side);
                    y += self.quill.drawn(side) + 6.0;
                }
                // The step.
                let main = Rect::from_min_size(top + vec2(side_w + 28.0, 0.0), vec2(main_w, 520.0));
                let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(main).layout(egui::Layout::top_down(egui::Align::Min)));
                sub.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui::words(&mut sub, TITLES[i], 800, 22.0, pal.text, look, main_w);
                ui::gap(&mut sub, 12.0);
                match s.step {
                    "hello" => {
                        ui::words(&mut sub, "Here is what you can do.", 400, m.fs, pal.muted, look, main_w);
                        ui::gap(&mut sub, 10.0);
                        for (icon, title, blurb) in [("brush", "Draw", "Brushes, shapes and fills."), ("film", "Animate", "Frame by frame, like a flipbook."), ("tween", "Tween", "Set two poses, get the middle free."), ("pixel", "Pixel art", "Crisp, chunky, game ready."), ("export", "Share", "GIFs, videos, sprite sheets, games.")] {
                            let (r, _) = sub.allocate_exact_size(vec2(main_w, 40.0), Sense::hover());
                            let c = pos2(r.left() + 18.0, r.center().y);
                            sub.painter().circle_filled(c, 18.0, pal.panel_2);
                            cx.icons.paint_at(&sub, icon, c, 20.0, pal.text);
                            let tg = sub.painter().layout_no_wrap(title.to_string(), font(look, 800, m.fs), pal.text);
                            sub.painter().galley(pos2(r.left() + 48.0, r.center().y - tg.size().y / 2.0), tg.clone(), Color32::PLACEHOLDER);
                            let bg = sub.painter().layout_no_wrap(blurb.to_string(), font(look, 400, m.fs), pal.muted);
                            sub.painter().galley(pos2(r.left() + 48.0 + tg.size().x + 12.0, r.center().y - bg.size().y / 2.0), bg, Color32::PLACEHOLDER);
                            ui::gap(&mut sub, 6.0);
                        }
                    }
                    "make" => {
                        ui::words(&mut sub, &line("onboarding.make.lead", &[]), 400, m.fs, pal.muted, look, main_w);
                        ui::gap(&mut sub, 10.0);
                        let cw = (main_w - 10.0) / 2.0;
                        let cards: Vec<&Interest> = INTERESTS.iter().filter(|x| x.id != "tiles" || know.tiles_on).collect();
                        for row in cards.chunks(2) {
                            let (area, _) = sub.allocate_exact_size(vec2(main_w, 78.0), Sense::hover());
                            for (n, x) in row.iter().enumerate() {
                                let r = Rect::from_min_size(area.min + vec2(n as f32 * (cw + 10.0), 0.0), vec2(cw, 70.0));
                                let on = s.interests.iter().any(|i| i == x.id);
                                let resp = sub.interact(r, Id::unique(("ob-card", x.id)), Sense::click());
                                let (bg, fg, soft) = if on { (pal.chosen_bg, pal.chosen_fg, pal.chosen_fg) } else { (if resp.hovered() { pal.hover_bg } else { pal.panel_2 }, pal.text, pal.muted) };
                                sub.painter().rect_filled(r, cr(m.radius), bg);
                                sub.painter().rect_stroke(r, cr(m.radius), Stroke::new(1.0, if on { Color32::TRANSPARENT } else { pal.line }), StrokeKind::Inside);
                                cx.icons.paint_at(&sub, if on { "check" } else { x.icon }, pos2(r.left() + 26.0, r.center().y), 22.0, fg);
                                let tg = sub.painter().layout_job(egui::text::LayoutJob::simple(x.title.to_string(), font(look, 800, m.fs), fg, cw - 62.0));
                                sub.painter().galley(pos2(r.left() + 50.0, r.top() + 12.0), tg.clone(), Color32::PLACEHOLDER);
                                let bg2 = sub.painter().layout_job(egui::text::LayoutJob::simple(x.blurb.to_string(), font(look, 400, m.fs_small), soft, cw - 62.0));
                                sub.painter().galley(pos2(r.left() + 50.0, r.top() + 14.0 + tg.size().y), bg2, Color32::PLACEHOLDER);
                                if resp.hovered() {
                                    sub.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.clicked() {
                                    interests_toggle = Some(x.id.to_string());
                                }
                            }
                        }
                        if s.interests.iter().any(|i| i == "tiles") && !know.tiles_on {
                            ui::words(&mut sub, &line("onboarding.tilesOff.note", &[]), 400, m.fs_small, pal.muted, look, main_w);
                        }
                    }
                    "themes" => {
                        let (mode_pref, dark_id, light_id) = (pv.3, pv.4.clone(), pv.5.clone());
                        ui::words(&mut sub, "Light or dark?", 700, m.fs, pal.text, look, main_w);
                        let hint = match mode_pref {
                            ModePref::System => "Auto follows your computer: light in the day, dark at night if it switches.",
                            ModePref::Dark => "Always dark, whatever your computer does.",
                            ModePref::Light => "Always light, whatever your computer does.",
                        };
                        ui::words(&mut sub, hint, 400, m.fs_small, pal.muted, look, main_w);
                        ui::gap(&mut sub, 6.0);
                        let cur = match mode_pref {
                            ModePref::System => "system",
                            ModePref::Dark => "dark",
                            ModePref::Light => "light",
                        };
                        if let Some(v) = seg(&mut sub, cx, Id::unique("ob-mode"), &[("system", "Auto"), ("dark", "Dark"), ("light", "Light")], cur) {
                            prefs_edit = Some(Box::new(move |p| p.theme = match v.as_str() { "dark" => ModePref::Dark, "light" => ModePref::Light, _ => ModePref::System }));
                        }
                        ui::gap(&mut sub, 8.0);
                        let dark = match mode_pref {
                            ModePref::System => {
                                ui::words(&mut sub, "Pick the theme for", 400, m.fs_small, pal.muted, look, main_w);
                                if let Some(v) = seg(&mut sub, cx, Id::unique("ob-looking"), &[("dark", "Dark mode"), ("light", "Light mode")], if self.looking_dark { "dark" } else { "light" }) {
                                    self.looking_dark = v == "dark";
                                }
                                ui::gap(&mut sub, 8.0);
                                self.looking_dark
                            }
                            ModePref::Dark => true,
                            ModePref::Light => false,
                        };
                        let chosen = if dark { dark_id } else { light_id };
                        let list: Vec<&crate::app::shell::theme::Theme> = themes.iter().filter(|t| (t.mode == Mode::Dark) == dark).collect();
                        let (cols, gap) = (4usize, 8.0f32);
                        let cw = (main_w - gap * (cols as f32 - 1.0)) / cols as f32;
                        let art_h = theme_art::card_height(cw - 8.0);
                        for row in list.chunks(cols) {
                            let (area, _) = sub.allocate_exact_size(vec2(main_w, art_h + 34.0), Sense::hover());
                            for (n, t) in row.iter().enumerate() {
                                let r = Rect::from_min_size(area.min + vec2(n as f32 * (cw + gap), 0.0), vec2(cw, art_h + 28.0));
                                let resp = sub.interact(r, Id::unique(("ob-theme", &t.id)), Sense::click());
                                let on = chosen == t.id;
                                let lift = if resp.hovered() { -1.0 } else { 0.0 };
                                let r = r.translate(vec2(0.0, lift));
                                sub.painter().rect_filled(r, cr(m.radius), pal.panel_2);
                                sub.painter().rect_stroke(r, cr(m.radius), Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.sunny } else { pal.line_soft }), StrokeKind::Inside);
                                let pic = Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(cw - 8.0, art_h));
                                theme_art::draw(&sub.painter().clone(), look, &Palette::from_theme(t), pic, theme_art::CARD);
                                let g = sub.painter().layout_no_wrap(t.name.clone(), font(look, 700, m.fs_small), pal.text);
                                sub.painter().galley(pos2(r.left() + 8.0, r.bottom() - 6.0 - g.size().y), g, Color32::PLACEHOLDER);
                                if resp.clicked() {
                                    let id = t.id.clone();
                                    prefs_edit = Some(Box::new(move |p| if dark { p.dark_theme = id } else { p.light_theme = id }));
                                }
                            }
                        }
                    }
                    "prefs" => {
                        let (lk, snd, qn) = (pv.0, pv.1, pv.2);
                        let row = |sub: &mut Ui, cx: &mut Cx, label: &str, hint: &str, f: &mut dyn FnMut(&mut Ui, &mut Cx)| {
                            let (r, _) = sub.allocate_exact_size(vec2(main_w, 54.0), Sense::hover());
                            let tg = sub.painter().layout_no_wrap(label.to_string(), font(look, 700, m.fs), pal.text);
                            sub.painter().galley(pos2(r.left(), r.top() + 6.0), tg.clone(), Color32::PLACEHOLDER);
                            let hg = sub.painter().layout_job(egui::text::LayoutJob::simple(hint.to_string(), font(look, 400, m.fs_small), pal.muted, main_w - 230.0));
                            sub.painter().galley(pos2(r.left(), r.top() + 8.0 + tg.size().y), hg, Color32::PLACEHOLDER);
                            let mut ctl = sub.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.right() - 210.0, r.top() + 8.0), vec2(210.0, 36.0))).layout(egui::Layout::right_to_left(egui::Align::Min)));
                            f(&mut ctl, cx);
                        };
                        row(&mut sub, cx, "Look", "Cosy is soft and rounded. Crisp is tighter and sharper.", &mut |ui, cx| {
                            if let Some(v) = seg(ui, cx, Id::unique("ob-look"), &[("cosy", "Cosy"), ("crisp", "Crisp")], if lk == Look::Cosy { "cosy" } else { "crisp" }) {
                                prefs_edit = Some(Box::new(move |p| p.look = if v == "crisp" { Look::Crisp } else { Look::Cosy }));
                            }
                        });
                        row(&mut sub, cx, "Sounds", "Little sound effects, as they arrive.", &mut |ui, cx| {
                            if let Some(v) = switch(ui, cx, Id::unique("ob-sounds"), snd) {
                                prefs_edit = Some(Box::new(move |p| p.sounds = v));
                            }
                        });
                        row(&mut sub, cx, "Show Quill", &line("onboarding.prefs.showQuill", &[]), &mut |ui, cx| {
                            if let Some(v) = switch(ui, cx, Id::unique("ob-quill"), qn) {
                                quill_switch = Some(v);
                            }
                        });
                        ui::gap(&mut sub, 8.0);
                        ui::words(&mut sub, "Units, the mouse wheel and the rest are in Preferences whenever you want them. Less motion follows your computer's own setting.", 400, m.fs, pal.muted, look, main_w);
                    }
                    _ => {
                        ui::words(&mut sub, "Name your first animation", 700, m.fs, pal.text, look, main_w);
                        ui::gap(&mut sub, 4.0);
                        let draft = self.drafts.entry("name".into()).or_insert_with(|| s.name.clone());
                        sub.horizontal(|ui| {
                            let resp = ui::input(ui, cx, Id::unique("ob-name"), draft, main_w - 90.0, "");
                            if resp.changed() {
                                action = Some(FlowAction::Name(draft.clone()));
                            }
                            ui.add_space(8.0);
                            if ui::btn_icon(ui, cx, Id::unique("ob-roll"), "refresh", "Roll", Kind::Plain) {
                                name_roll = true;
                            }
                        });
                        ui::gap(&mut sub, 4.0);
                        ui::words(&mut sub, "You can rename it any time by clicking its name at the top.", 400, m.fs_small, pal.muted, look, main_w);
                        ui::gap(&mut sub, 10.0);
                        let ws = match plan.workspace { "pixel" => "Pixel", "animate" => "Animate", _ => "Draw" };
                        let shown = if s.name.trim().is_empty() { line("onboarding.done.leadNoName", &[]) } else { s.name.trim().to_string() };
                        let lead = line("onboarding.done.lead", &[("workspace", ws), ("name", &shown)]);
                        ui::words(&mut sub, &lead, 400, m.fs, pal.muted, look, main_w);
                        ui::gap(&mut sub, 8.0);
                        if !know.tuck_ids.is_empty() {
                            let mut on = s.tuck;
                            ui::words(&mut sub, &format!("Puts {} out of sight for now, so the menus and panels stay small. Preferences > Features brings any of it back.", name_list(&know.tuck_names)), 400, m.fs_small, pal.muted, look, main_w);
                            if ui::tick(&mut sub, cx, Id::unique("ob-tuck"), &mut on, "Tuck away what you didn't pick", 600, pal.text, m.fs) {
                                action = Some(FlowAction::Tuck(on));
                            }
                            ui::gap(&mut sub, 8.0);
                        }
                        let quest_title = crate::app::quests::catalogue::quest_by_id(&plan.quest).map(|q| q.title.clone());
                        let go_btn = |sub: &mut Ui, cx: &mut Cx, key: &str, title: &str, blurb: &str, icon: &str, main: bool| -> bool {
                            let (r, resp) = sub.allocate_exact_size(vec2(main_w, 52.0), Sense::click());
                            let (bg, fg, soft) = if main { (pal.chosen_bg, pal.chosen_fg, pal.chosen_fg) } else { (if resp.hovered() { pal.hover_bg } else { pal.panel_2 }, pal.text, pal.muted) };
                            sub.painter().rect_filled(r, cr(m.radius), bg);
                            sub.painter().rect_stroke(r, cr(m.radius), Stroke::new(1.0, if main { Color32::TRANSPARENT } else { pal.line }), StrokeKind::Inside);
                            cx.icons.paint_at(sub, icon, pos2(r.left() + 26.0, r.center().y), 24.0, fg);
                            let tg = sub.painter().layout_no_wrap(title.to_string(), font(look, 800, m.fs), fg);
                            sub.painter().galley(pos2(r.left() + 52.0, r.top() + 8.0), tg.clone(), Color32::PLACEHOLDER);
                            let bg2 = sub.painter().layout_job(egui::text::LayoutJob::simple(blurb.to_string(), font(look, 400, m.fs_small), soft, main_w - 66.0));
                            sub.painter().galley(pos2(r.left() + 52.0, r.top() + 10.0 + tg.size().y), bg2, Color32::PLACEHOLDER);
                            if resp.hovered() {
                                sub.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let _ = key;
                            resp.clicked()
                        };
                        if let Some(qt) = &quest_title {
                            let q = plan.quest.clone();
                            let icon = crate::app::quests::catalogue::quest_by_id(&q).map(|q| q.icon.clone()).unwrap_or_else(|| "star".into());
                            if go_btn(&mut sub, cx, "quest", "Show me how", &line("onboarding.done.quest", &[("quest", qt)]), &icon, true) {
                                finish = Some(Go::Quest);
                            }
                            ui::gap(&mut sub, 6.0);
                        }
                        if let Some(tn) = &know.template_name {
                            if go_btn(&mut sub, cx, "template", "Open an example", &line("onboarding.done.example", &[("example", tn)]), "film", false) {
                                finish = Some(Go::Template);
                            }
                            ui::gap(&mut sub, 6.0);
                        }
                        let blank = match plan.blank { Some("blank-pixel") => "Just a blank pixel grid", Some("blank-level") => "Just a blank level", _ => "Just a blank page" };
                        if go_btn(&mut sub, cx, "blank", blank, &line("onboarding.done.blank", &[]), "brush", false) {
                            finish = Some(Go::Blank);
                        }
                    }
                }
                let used = (sub.min_rect().height()).max(y);
                ui.allocate_space(vec2(W - 44.0, used.max(380.0)));
            });
            // The foot: Skip, the dots, Back and Next.
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 16 }).show(ui, |ui| {
                let inner = W - 44.0;
                ui.set_width(inner);
                ui::line(ui, &pal, inner);
                ui::gap(ui, 10.0);
                let (r, _) = ui.allocate_exact_size(vec2(inner, m.control_h), Sense::hover());
                let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
                if !last && ui::btn(&mut foot, cx, Id::unique("ob-skip"), "Skip for now", Kind::Quiet, true) {
                    leave = true;
                }
                // The dots, in the middle.
                let dots = STEPS.len() as f32 * 14.0;
                for (n, _) in STEPS.iter().enumerate() {
                    let c = pos2(r.center().x - dots / 2.0 + n as f32 * 14.0 + 7.0, r.center().y);
                    let col = if n == i { pal.sunny } else if n < i { pal.sunny_deep } else { pal.line };
                    ui.painter().circle_filled(c, if n == i { 5.0 } else { 4.0 }, col);
                }
                let mut end = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
                if !last && ui::btn_ring(&mut end, cx, Id::unique("ob-next"), if s.step == "hello" { "Let's go!" } else { "Next" }, Kind::Primary) {
                    action = Some(FlowAction::Next);
                }
                if i > 0 {
                    end.add_space(8.0);
                    if ui::btn(&mut end, cx, Id::unique("ob-back"), "Back", Kind::Plain, true) {
                        action = Some(FlowAction::Back);
                    }
                }
            });
        });
        if let Some(id) = interests_toggle {
            action = Some(FlowAction::Toggle(id));
        }
        if let Some(f) = prefs_edit {
            f(&mut shell.prefs);
            shell.prefs_changed();
        }
        if let Some(on) = quill_switch {
            shell.prefs.show_quill = on;
            shell.prefs_changed();
            self.mood = Some(if on { Mood::Back(Instant::now()) } else { Mood::Bye(Instant::now()) });
            if !on && shell.prefs.sounds && !cfg!(test) {
                crate::app::edit::cue::play(crate::app::edit::cue::Cue::Goodbye, shell.prefs.sound_volume);
            }
        }
        if name_roll {
            let fresh = silly_name(&mut random, Some(&s.name));
            self.drafts.insert("name".into(), fresh.clone());
            self.rolls += 1;
            action = Some(FlowAction::Name(fresh));
        }
        if let Some(a) = action {
            s = reduce_flow(&s, &a);
        }
        if leave {
            self.state = None;
            return Out::Skipped;
        }
        if let Some(go) = finish {
            self.state = None;
            return Out::Finished { go, state: s, plan };
        }
        if s.ended == Some("done") {
            self.state = None;
            return Out::Finished { go: Go::Blank, state: s, plan };
        }
        self.state = Some(s);
        Out::Open
    }
}
