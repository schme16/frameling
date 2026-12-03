//! Quill's house as a panel (`QuillPetPanel.tsx`): the room first (him pottering between the window, the cushion, the desk and the bowl,
//! what he got up to while you were away, and the way to his lessons), then his things and his presents as tabs.

use std::collections::HashMap;
use std::time::Instant;

use egui::{pos2, vec2, Color32, Id, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui};

use super::away::{self, Happening, Lately};
use super::made::{self, shown, Made};
use super::model::*;
use super::potter::{clock_runs, Doing, potters, start_potter, step_potter, Gate, Potter, PotterCtx, Spot, TRAVEL_MS};
use super::presence::{self, Phase, Presence, Where, DOOR_MS};
use super::room::{self, ROOM_H};
use super::tricks::{self, Run, Trick};
use super::{Fuss, Shared, Tab, TABS, THING_SIZE};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::dock::view::cr;
use crate::app::edit::widgets::chip;
use crate::app::files::quill::Quill;
use crate::app::mascot::stage;
use crate::app::mascot::timing::Beat;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::themed_scroll;
use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::store::Store;

/// How long he's proud of a save for, in milliseconds.
const FINISHED_MS: f64 = 6000.0;

/// How long he walks between two spots, as long as the hop.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Where along his room he is drawn, and which way he faces: he walks to wherever he's headed and keeps facing that way until he's off again.
struct Walk {
    from: f32,
    to: f32,
    spot: Spot,
    since: Instant,
    left: bool,
}

impl Walk {
    fn new(spot: Spot) -> Walk {
        Walk { from: spot.x(), to: spot.x(), spot, since: Instant::now(), left: false }
    }

    fn at(&self, still: bool) -> (f32, bool) {
        if still {
            return (self.to, self.left);
        }
        let t = (self.since.elapsed().as_secs_f64() * 1000.0 / TRAVEL_MS).min(1.0) as f32;
        (self.from + (self.to - self.from) * ease(t), self.left)
    }

    fn moving(&self) -> bool {
        self.since.elapsed().as_secs_f64() * 1000.0 < TRAVEL_MS
    }

    /// Heads for a spot. Does nothing when he is already going there.
    fn go(&mut self, spot: Spot, still: bool) {
        if spot == self.spot {
            return;
        }
        let (now, _) = self.at(still);
        self.from = if still { spot.x() } else { now };
        self.to = spot.x();
        self.left = spot.x() < self.spot.x();
        self.spot = spot;
        self.since = Instant::now();
    }
}

pub struct QuillPetPanel {
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    quill: Quill,
    thumbs: HashMap<String, Option<TextureHandle>>,
    active: Instant,
    potter: Potter,
    acc: f64,
    last_ui: Option<Instant>,
    walk: Walk,
    /// What he got up to, as it was when the Room tab opened, so marking it looked at doesn't make it vanish from under you.
    lately: Option<Option<Lately>>,
    /// This is the house window's own copy, not the one docked in the rail: it is the one that can be called away and that has a door.
    windowed: bool,
    presence: Presence,
    /// The trick he's doing, if he is.
    trick: Option<Run>,
    last_trick: Option<Trick>,
    /// Where he stood, in pixels along the room, when he started walking out of the door.
    door_from: Option<f32>,
    /// When you last pushed his toy.
    poked: Option<Instant>,
}

impl QuillPetPanel {
    pub fn new(shared: Rc<Shared>, store: Rc<RefCell<Store>>) -> QuillPetPanel {
        QuillPetPanel { shared, store, quill: Quill::new(), thumbs: HashMap::new(), active: Instant::now(), potter: start_potter(), acc: 0.0, last_ui: None, walk: Walk::new(Spot::Middle), lately: None, windowed: false, presence: Presence::default(), trick: None, last_trick: None, door_from: None, poked: None }
    }

    /// The copy that lives in his house window.
    pub fn windowed(mut self) -> QuillPetPanel {
        self.windowed = true;
        self
    }

    /// He starts a trick from wherever he stands.
    fn start_trick(&mut self, t: Trick) {
        self.shared.wake_nap();
        self.trick = Some(Run::start(t, self.walk.spot));
        self.last_trick = Some(t);
        self.acc = 0.0;
    }

    fn thumb(&mut self, ctx: &egui::Context, id: &str, url: &str) -> Option<TextureHandle> {
        self.thumbs
            .entry(id.to_string())
            .or_insert_with(|| crate::app::files::b64::data_url_bytes(url).and_then(|b| crate::app::files::pictures::decode_png(&b)).map(|img| ctx.load_texture(format!("quill-thing-{id}"), img, TextureOptions::LINEAR)))
            .clone()
    }
}

impl QuillPetPanel {
    /// A picture of yours, kept sharp so pixel art stays blocky when it's this small. Looked up by the thing and when it was saved, so a
    /// drawing saved again shows its new picture.
    fn made_thumb(&mut self, ctx: &egui::Context, m: &Made) -> Option<TextureHandle> {
        let key = format!("made-{}-{}", m.id, m.made_at);
        self.thumbs.entry(key.clone()).or_insert_with(|| crate::app::files::b64::data_url_bytes(&m.picture).and_then(|b| crate::app::files::pictures::decode_png(&b)).map(|img| ctx.load_texture(format!("quill-{key}"), img, TextureOptions::NEAREST))).clone()
    }
}

fn anim_for(m: Mood, fussed: Option<Fuss>) -> &'static str {
    match (m, fussed) {
        (Mood::Proud, _) => "cheer",
        (Mood::Happy, Some(Fuss::Given)) => "holding",
        (Mood::Happy, Some(Fuss::Stroked)) => "nuzzle",
        (Mood::Happy, Some(Fuss::Fed)) => "eat",
        (Mood::Happy, None) => "draw",
        (Mood::Excited, _) => "hop",
        (Mood::Asleep, _) => "sleep",
        (Mood::Sleepy, _) => "idle",
        (Mood::Curious, _) => "think",
        (Mood::Cosy, _) => "idle",
    }
}

/// A colour as the saved file writes it: `#rgb`, `#rrggbb` or `#rrggbbaa`.
fn hex_colour(c: &str) -> Color32 {
    let h = c.trim_start_matches('#');
    let p = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
    let out = match h.len() {
        3 => (|| Some(Color32::from_rgb(p(0, 1)? * 17, p(1, 1)? * 17, p(2, 1)? * 17)))(),
        6 => (|| Some(Color32::from_rgb(p(0, 2)?, p(2, 2)?, p(4, 2)?)))(),
        8 => (|| Some(Color32::from_rgba_unmultiplied(p(0, 2)?, p(2, 2)?, p(4, 2)?, p(6, 2)?)))(),
        _ => None,
    };
    out.unwrap_or(Color32::GRAY)
}

/// A drawing of his own, in the little paper box beside what he says about it.
fn paint_doodle(p: &egui::Painter, r: Rect, seed: u32, colours: &[String]) {
    p.rect_filled(r, cr(4.0), Color32::from_rgb(0xff, 0xfd, 0xf6));
    let k = r.width() / 64.0;
    for d in away::doodle(seed, colours) {
        let pts: Vec<egui::Pos2> = d.pts.iter().map(|(x, y)| pos2(r.left() + x * k, r.top() + y * k)).collect();
        p.add(egui::Shape::line(pts, Stroke::new(2.4 * k, hex_colour(&d.colour))));
    }
}

/// The toy he moved, for the room to put where he left it. Only the newest, and only while you still have it.
fn moved_toy<'a>(lately: Option<&'a Lately>, things: &'a [PetThing]) -> Option<(&'a PetThing, Spot, &'a str)> {
    let l = lately?;
    l.did.iter().find_map(|h| match h {
        Happening::Moved { thing_id, to, .. } => things.iter().find(|t| &t.id == thing_id).map(|t| (t, *to, t.name.as_str())),
        _ => None,
    })
}

impl Panel for QuillPetPanel {
    fn id(&self) -> &str {
        "quill-pet"
    }
    fn title(&self) -> &str {
        "Quill"
    }
    fn icon(&self) -> &str {
        "heart"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let sk = Skin::new(&pal, look);
        if !self.windowed && self.shared.window_open.get() {
            // His house is open as a window of its own, and there is one of him: this one leaves him to it.
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                controls::head(ui, sk, "Quill", None);
                controls::tip(ui, sk, "His house is open in a window of its own, so he's there and not here. Close that window and he'll be back in this panel.");
                ui.add_space(6.0);
                if chip(ui, sk, Id::unique("quill-to-window"), "Go to his window", false, true).clicked() {
                    self.shared.open_house.set(true);
                }
            });
            return;
        }
        self.quill.ensure(ui.ctx());
        let pet = self.shared.pet.borrow().clone();
        let tab = self.shared.tab.get();
        let show_quill = cx.shell.prefs.show_quill;
        let reduced = cx.shell.prefs.reduce_motion;
        let playing = self.store.try_borrow().map(|s| s.ui().playing).unwrap_or(false);
        // The real canvas signals (`signals.rs`): when you last changed the drawing, and whether you just saved.
        let since_edit = self.shared.since_edit();
        let just_finished = self.shared.since_finished() < FINISHED_MS;
        let (wall, toy) = self.shared.yours();
        let has_toy = toy.is_some();
        let stream_safe = cx.shell.prefs.stream_safe;
        let fussed = self.shared.fuss.get().filter(|_| self.shared.since_fuss() < 4000.0).map(|(_, f)| f);
        // Left alone, he dozes: how long since anything moved in this window.
        // His house can be a window of its own, so what you do in the drawing window counts too.
        let busy = |i: &egui::InputState| i.pointer.velocity() != egui::Vec2::ZERO || i.pointer.any_down() || !i.events.is_empty();
        if ui.ctx().input(busy) || ui.ctx().input_for(egui::ViewportId::ROOT, busy) {
            self.active = Instant::now();
        }
        let since_input = self.active.elapsed().as_secs_f64() * 1000.0;
        // Back after a break: he says hello before anything else, and waves for a few seconds.
        if tab == Tab::Room && show_quill {
            self.shared.claim_hello();
        }
        let napping = if show_quill { self.shared.nap.get() } else { None };
        let mood = mood_now(NowCtx { since_input, since_edit, playing, just_finished, just_fussed: fussed.is_some(), days_away: if tab == Tab::Room && self.shared.greeting() { 1.0 } else { 0.0 } });
        if just_finished {
            // Proud for a few seconds, then back to himself: wake up to see it end.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis((FINISHED_MS - self.shared.since_finished()).max(50.0) as u64 + 50));
        }
        // Once you draw something he's up and joining in.
        if napping.is_some() && matches!(mood, Mood::Happy | Mood::Proud) {
            self.shared.wake_nap();
        }
        // Only while he's just being cosy does he potter. Anything louder (you drawing, a fuss, sleepiness) is his mood's.
        let pottering = mood == Mood::Cosy && napping.is_none();

        let now = Instant::now();
        let dt = self.last_ui.map(|t| now.duration_since(t).as_secs_f64() * 1000.0).unwrap_or(0.0);
        self.last_ui = Some(now);
        // His house is a window and can sit on another screen: it counts as focused while any window of Frameling has focus, so he doesn't
        // freeze when you go back to drawing. When nothing of Frameling has focus there is still no timer at all.
        let focused = ui.ctx().input(|i| i.viewport().focused.unwrap_or(true)) || ui.ctx().input_for(egui::ViewportId::ROOT, |i| i.viewport().focused.unwrap_or(true));
        let minimized = ui.ctx().input(|i| i.viewport().minimized.unwrap_or(false));
        let room_shown = show_quill && tab == Tab::Room;

        // Who has him. Only the window has a door: the docked panel keeps him where he is, as it always did.
        if self.windowed {
            let here = presence::where_is(stage::raw_holder(ui.ctx()).as_deref());
            if room_shown {
                let was_out = self.presence.out_at().is_some();
                self.presence.step(dt.min(100.0), here, reduced);
                if was_out && self.presence.draws_him() {
                    // Walking back in: he starts in the middle of an empty room, says he's back, and the walk takes it from there.
                    self.potter = start_potter();
                    self.walk = Walk::new(Spot::Middle);
                    self.trick = None;
                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.house.back", &[]);
                }
                if self.presence.at_door().is_some() {
                    ui.ctx().request_repaint();
                }
                stage::hold_house(ui.ctx(), self.presence.holds_him());
                if self.presence.wants_him() {
                    stage::want(ui.ctx(), "house", "");
                }
            } else {
                // Not showing him now, so nothing waits on the house and nothing is drawn: he is where the claims say.
                self.presence.phase = if here == Where::House { Phase::In } else { Phase::Out(here) };
                self.door_from = None;
                stage::hold_house(ui.ctx(), false);
            }
        }
        let here_now = room_shown && (!self.windowed || self.presence.draws_him());

        // News of what he has learned, and a trick someone asked for.
        if here_now && napping.is_none() && self.trick.is_none() && self.presence.at_door().is_none() {
            if let Some(t) = self.shared.announce_tricks() {
                self.start_trick(t);
            }
        }
        if let Some(req) = self.shared.trick_req.take() {
            let have = tricks::known(pet.closeness);
            if self.windowed && self.presence.out_at().is_some() {
                *self.shared.said.borrow_mut() = self.shared.pick_line(if self.presence.out_at() == Some(Where::Canvas) { "pet.house.canvas" } else { "pet.house.helping" }, &[]);
            } else if have.is_empty() {
                *self.shared.said.borrow_mut() = self.shared.pick_line("pet.trick.none", &[]);
            } else {
                let shared = self.shared.clone();
                let pick = req.filter(|t| have.contains(t)).or_else(|| tricks::pick(&have, self.last_trick, &mut || shared.random()));
                if let Some(t) = pick {
                    self.start_trick(t);
                }
            }
        }
        let pottering = pottering && self.trick.is_none() && (!self.windowed || self.presence.phase == Phase::In);

        // The one clock in his house: it ticks once a second, and only while someone could see the result. Otherwise there is no timer at
        // all. Coming back to it never catches up on the time you were away.
        let gate = Gate { shown: here_now, on_screen: !minimized && ui.is_rect_visible(ui.max_rect()), focused, playing, reduced };
        if reduced {
            // Reduced motion settles him: back to sitting in the middle, ready for when it's turned off. A trick he was asked for still
            // plays, standing where he is.
            if self.trick.is_none() {
                self.potter = start_potter();
            }
            self.acc = 0.0;
        } else if clock_runs(gate) {
            self.acc += if dt > 2500.0 { 0.0 } else { dt };
            let ctx = PotterCtx { has_colours: !pet.colours.is_empty(), since_input, has_toy };
            while self.acc >= 1000.0 {
                self.acc -= 1000.0;
                if potters(gate) && pottering {
                    let shared = self.shared.clone();
                    let before = self.potter.mv.doing;
                    self.potter = step_potter(&self.potter, 1000.0, &ctx, &mut || shared.random());
                    // Now and then, when a moment is over, he does one of his tricks by himself.
                    if self.potter.mv.doing != before && self.potter.left == self.potter.mv.ms {
                        let have = tricks::known(pet.closeness);
                        if !have.is_empty() && self.shared.random() < tricks::OF_HIS_OWN {
                            if let Some(t) = tricks::pick(&have, self.last_trick, &mut || shared.random()) {
                                self.start_trick(t);
                                break;
                            }
                        }
                    }
                }
            }
            if !reduced {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis((1000.0 - self.acc).max(50.0) as u64));
            }
        }
        // A trick under way moves on with the same rule: only while he can be seen.
        if let Some(run) = self.trick.take() {
            if clock_runs(gate) && dt <= 2500.0 {
                let (t, end) = (run.trick, run.last_spot());
                match run.advance(dt) {
                    Some(r) => {
                        self.trick = Some(r);
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                    }
                    None => {
                        // Done: he settles where he ended up, and says a word about it.
                        self.potter = start_potter();
                        self.potter.mv.spot = end;
                        *self.shared.said.borrow_mut() = self.shared.pick_line(t.line_id(), &[]);
                    }
                }
            } else {
                self.trick = Some(run);
            }
        }

        let mut acts: Vec<Act> = Vec::new();
        enum Act {
            Tab(Tab),
            Pat,
            Give,
            Go(String),
            GoPresent(String),
            OpenPresent(String),
            Quests,
            Trick(Option<Trick>),
            /// You pressed a drawing on his wall or his toy.
            Wall,
            Toy,
            Feed(String),
        }
        // Out helping, he can't be scratched or asked for a trick: there's nobody home.
        let away = self.windowed && self.presence.out_at().is_some();
        let drawing_colour = self.store.try_borrow().map(|s| s.ui().color.clone()).unwrap_or_default();
        let today = self.shared.today();
        let tz = self.shared.tz().clone();
        let now_ms = crate::app::files::disk::now_ms();
        themed_scroll(ui, &pal, "quill-pet-scroll", |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                controls::head(ui, sk, "Quill", None);
                // The three tabs as one segmented control (`.qp-tabs`), the one in hand in gold.
                let labels: Vec<String> = TABS.iter().map(|(t, label)| if *t == Tab::Presents && unopened_count(&pet) > 0 { format!("{label} ({})", unopened_count(&pet)) } else { label.to_string() }).collect();
                let names: Vec<&str> = labels.iter().map(String::as_str).collect();
                let now = TABS.iter().position(|(t, _)| *t == tab).unwrap_or(0);
                if let Some(i) = controls::choice_row(ui, sk, "quill-tabs", &names, now, true) {
                    acts.push(Act::Tab(TABS[i].0));
                }
                ui.add_space(8.0);
                if tab != Tab::Room {
                    self.lately = None;
                }
                match tab {
                    Tab::Room => {
                        if self.lately.is_none() {
                            // Snapshot what's showing as the tab opens, then mark it looked at.
                            let showing = away::lately_showing(&pet, &today);
                            if showing.is_some() {
                                self.shared.note_lately_seen();
                            }
                            self.lately = Some(showing);
                        }
                        let lately = self.lately.clone().flatten();
                        if show_quill {
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROOM_H), Sense::hover());
                            room::paint_room(ui.painter(), &pal, r);
                            let clip = ui.painter().with_clip_rect(r);
                            if let Some((thing, spot, name)) = moved_toy(lately.as_ref(), &pet.things) {
                                let tex = self.thumb(ui.ctx(), &thing.id, &thing.picture);
                                let tr = room::paint_toy(&clip, &pal, r, spot, tex.as_ref());
                                let resp = ui.interact(tr, Id::unique("quill-toy"), Sense::hover());
                                resp.on_hover_text(format!("{name}, {}", away::toy_place(spot)));
                            }
                            // Your newest drawings, hung on his wall. Small pictures kept when you saved, so this is a few images and no render.
                            let on_wall = shown(&wall.iter().collect::<Vec<_>>(), stream_safe);
                            for (i, w) in on_wall.iter().enumerate() {
                                let fr = room::frame_rect(r, made::WALL_X[i % made::WALL_X.len()]);
                                let resp = ui.interact(fr, Id::unique(("quill-wall", w.made.id.as_str())), Sense::click());
                                crate::app::shell::pointer::hand(&resp);
                                let tex = if w.picture.is_some() { self.made_thumb(ui.ctx(), w.made) } else { None };
                                room::paint_frame(&clip, &pal, fr, resp.hovered(), tex.as_ref());
                                if resp.on_hover_text(format!("{}, made by you", w.name)).clicked() {
                                    acts.push(Act::Wall);
                                }
                            }
                            let door = self.presence.at_door().filter(|_| self.windowed);
                            let out = self.presence.out_at().filter(|_| self.windowed);
                            room::paint_door(&clip, &pal, r, if door.is_some() || out.is_some() { 1.0 } else { 0.0 });
                            let size = 112.0;
                            let side = self.quill.drawn(size);
                            let words: String;
                            if let Some(w) = out {
                                // Out helping: the room is empty, with a note on the door about where he is.
                                self.door_from = None;
                                let note = crate::app::mascot::lines::line(if w == Where::Canvas { "pet.house.canvas" } else { "pet.house.helping" }, &[]);
                                let g = ui.painter().layout(note, font(look, 400, look.metrics().fs_small + 1.0), pal.muted, r.width() - 80.0);
                                ui.painter().galley(pos2(r.center().x - g.size().x / 2.0 - 8.0, r.center().y - g.size().y / 2.0 - 6.0), g, Color32::PLACEHOLDER);
                                words = "Out helping".into();
                            } else {
                                let performing = self.trick.as_ref().filter(|_| napping.is_none());
                                let spot = if let Some(run) = performing { run.part().spot } else { napping.unwrap_or(if matches!(mood, Mood::Asleep | Mood::Sleepy) { Spot::Bed } else { self.potter.mv.spot }) };
                                self.walk.go(spot, reduced);
                                let (x, mut left) = self.walk.at(reduced);
                                let mut px = room::x_of(r, x);
                                let off = r.right() + side / 2.0 + 6.0;
                                if let Some((p, leaving)) = door {
                                    // Through the door: out to the right when he's called away, back in from there when he's let go.
                                    let from = if leaving { *self.door_from.get_or_insert(px) } else { room::x_of(r, Spot::Middle.x()) };
                                    px = from + (off - from) * ease(p);
                                    left = !leaving;
                                } else {
                                    self.door_from = None;
                                }
                                if (self.walk.moving() && !reduced) || door.is_some() {
                                    ui.ctx().request_repaint();
                                }
                                let at = pos2(px - side / 2.0, r.bottom() - 12.0 - side);
                                let beats: Vec<Beat> = if door.is_some() {
                                    vec![Beat::held("hop", DOOR_MS)]
                                } else if let Some(run) = performing {
                                    run.part().beats.clone()
                                } else if napping.is_some() {
                                    vec![Beat::new("deep-sleep")]
                                } else if pottering {
                                    self.potter.mv.beats.clone()
                                } else {
                                    vec![Beat::new(anim_for(mood, fussed))]
                                };
                                let qr = self.quill.paint_facing(&clip, at, &beats, size, left);
                                let resp = ui.interact(qr.shrink(side * 0.15), Id::unique("quill-pat"), Sense::click());
                                if resp.clicked() && door.is_none() {
                                    acts.push(Act::Pat);
                                }
                                resp.on_hover_text("Give him a scratch");
                                words = if let Some(run) = performing { run.trick.words().to_string() } else if let Some(s) = napping { away::slept_words(s) } else if pottering { self.potter.mv.words.to_string() } else { mood_words(mood).to_string() };
                            }
                            // Your newest sprite, a toy on his floor in front of him: it bounces while he plays with it, and when you push it.
                            if let Some(t) = &toy {
                                let on_floor = shown(&[t], stream_safe);
                                let tr = room::toy_rect(r, made::TOY_X);
                                let resp = ui.interact(tr, Id::unique("quill-yours-toy"), Sense::click());
                                crate::app::shell::pointer::hand(&resp);
                                let playing_toy = pottering && self.potter.mv.doing == Doing::Play && self.potter.mv.spot == Spot::Middle;
                                let poke = self.poked.map(|t| t.elapsed().as_secs_f64() * 1000.0).filter(|ms| *ms < 520.0);
                                let (lift, turn) = if reduced {
                                    (0.0, 0.0)
                                } else if let Some(ms) = poke {
                                    room::toy_motion(room::Bounce::Poked, ms)
                                } else if playing_toy {
                                    room::toy_motion(room::Bounce::Playing, ui.input(|i| i.time) * 1000.0)
                                } else {
                                    (0.0, 0.0)
                                };
                                if poke.is_some() || (playing_toy && !reduced) {
                                    ui.ctx().request_repaint();
                                }
                                let tex = if on_floor[0].picture.is_some() { self.made_thumb(ui.ctx(), t) } else { None };
                                room::paint_yours_toy(&clip, &pal, tr, resp.hovered(), tex.as_ref(), lift, turn);
                                if resp.on_hover_text(format!("{}, a toy for him. Press it to give it a push.", on_floor[0].name)).clicked() {
                                    acts.push(Act::Toy);
                                }
                            }
                            ui.add_space(4.0);
                            controls::tip(ui, sk, &words);
                            ui.add_space(6.0);
                            let said = self.shared.said.borrow().clone();
                            let g = ui.painter().layout(said, font(look, 400, look.metrics().fs_small + 1.0), pal.text, ui.available_width() - 20.0);
                            let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 16.0), Sense::hover());
                            ui.painter().rect_filled(br, crate::app::shell::theme::card_radius(), pal.panel_2);
                            ui.painter().galley(pos2(br.left() + 10.0, br.top() + 8.0), g, Color32::PLACEHOLDER);
                        } else {
                            controls::tip(ui, sk, "Quill is switched off in Preferences, so he isn't here. Turn Show Quill back on and he'll come straight back.");
                        }
                        if show_quill {
                            ui.add_space(10.0);
                            controls::head(ui, sk, "His pencils", None);
                            let recent = &pet.colours[pet.colours.len().saturating_sub(5)..];
                            if recent.is_empty() {
                                controls::tip(ui, sk, "Draw with a colour and he'll pick it up");
                            } else {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for c in recent {
                                        let (sw, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                        ui.painter().rect_filled(sw, cr(5.0), hex_colour(c));
                                        ui.painter().rect_stroke(sw, cr(5.0), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                                        resp.on_hover_text(c.as_str());
                                    }
                                });
                            }
                            ui.add_space(6.0);
                            let has_colour = !drawing_colour.is_empty() && !pet.colours.iter().any(|c| c.eq_ignore_ascii_case(&drawing_colour));
                            let give = chip(ui, sk, Id::unique("quill-feed"), "Give him this colour", false, has_colour && !away);
                            if give.on_hover_text(if has_colour { format!("Give him {drawing_colour}") } else { "He already has this one".to_string() }).clicked() {
                                acts.push(Act::Feed(drawing_colour.clone()));
                            }
                        }
                        ui.add_space(10.0);
                        let stage = stage_of(pet.closeness);
                        let together = if pet.days == 0.0 { "Day one".to_string() } else if pet.days == 1.0 { "1 day together".to_string() } else { format!("{} days together", pet.days) };
                        controls::head(ui, sk, stage.name, Some(together.as_str()));
                        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                        ui.painter().rect_filled(bar, 3.0, pal.raised);
                        ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * stage_progress(pet.closeness) as f32, bar.height())), 3.0, pal.accent);
                        match next_stage(pet.closeness) {
                            Some((n, to_go)) => controls::tip(ui, sk, &format!("{} to go until {}", to_go.ceil(), n.name.to_lowercase())),
                            None => controls::tip(ui, sk, "As close as it gets"),
                        }
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if chip(ui, sk, Id::unique("quill-pat-chip"), "Give him a scratch", false, show_quill && !away).clicked() {
                                acts.push(Act::Pat);
                            }
                            if chip(ui, sk, Id::unique("quill-give"), "Give him this drawing", false, show_quill && !away).clicked() {
                                acts.push(Act::Give);
                            }
                            if chip(ui, sk, Id::unique("quill-trick-chip"), "Show me a trick", false, show_quill && !away).clicked() {
                                acts.push(Act::Trick(None));
                            }
                        });
                        ui.add_space(12.0);
                        controls::head(ui, sk, "Tricks", None);
                        let have = tricks::known(pet.closeness);
                        if have.is_empty() {
                            controls::tip(ui, sk, "He hasn't learned any yet. They come as you two get to know each other.");
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                for t in &have {
                                    if chip(ui, sk, Id::unique(("quill-trick", t.id())), t.name(), false, show_quill && !away).on_hover_text("Ask him to show you").clicked() {
                                        acts.push(Act::Trick(Some(*t)));
                                    }
                                }
                            });
                        }
                        if let Some((t, _)) = tricks::next_to_learn(pet.closeness) {
                            let at = STAGES.iter().find(|s| s.id == t.stage_id()).map_or("", |s| s.name);
                            controls::tip(ui, sk, &format!("He'll learn another when you're {}.", at.to_lowercase()));
                        }
                        if let Some(l) = &lately {
                            ui.add_space(12.0);
                            controls::head(ui, sk, "What he got up to", None);
                            ui.add_space(4.0);
                            for h in &l.did {
                                let text = away::say_happening(h, now_ms, &tz);
                                let w = ui.available_width();
                                let g = ui.painter().layout(text, font(look, 400, look.metrics().fs_small), pal.text, (w - 52.0).max(40.0));
                                let (row, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(33.0) + 6.0), Sense::hover());
                                let pic = Rect::from_min_size(pos2(row.left(), row.top() + 3.0), vec2(44.0, 33.0));
                                match h {
                                    Happening::Drew { seed, colours, .. } => paint_doodle(ui.painter(), pic, *seed, colours),
                                    Happening::Moved { thing_id, .. } | Happening::Remembered { thing_id, .. } => {
                                        if let Some(t) = pet.things.iter().find(|t| &t.id == thing_id) {
                                            ui.painter().rect_filled(pic, crate::app::shell::theme::control_radius(), pal.panel_2);
                                            if let Some(tx) = self.thumb(ui.ctx(), &t.id, &t.picture) {
                                                ui.painter().image(tx.id(), pic.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                            }
                                            ui.painter().rect_stroke(pic, crate::app::shell::theme::control_radius(), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                                        }
                                    }
                                    _ => {}
                                }
                                ui.painter().galley(pos2(row.left() + 52.0, row.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                            }
                        }
                        ui.add_space(12.0);
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().top(), Stroke::new(1.0, pal.line_soft));
                        ui.add_space(10.0);
                        controls::head(ui, sk, "Lessons with Quill", None);
                        controls::tip(ui, sk, "Short lessons that teach by doing, with Quill beside you.");
                        ui.add_space(4.0);
                        if chip(ui, sk, Id::unique("quill-quests"), "Open Quests", false, true).clicked() {
                            acts.push(Act::Quests);
                        }
                    }
                    Tab::Things => {
                        controls::tip(ui, sk, "Drawings you gave him. He keeps a little picture of each, for as long as you like.");
                        ui.add_space(6.0);
                        if chip(ui, sk, Id::unique("quill-give2"), "Give him this drawing", false, true).clicked() {
                            acts.push(Act::Give);
                        }
                        ui.add_space(8.0);
                        if pet.things.is_empty() {
                            controls::tip(ui, sk, "He has nothing of yours yet. Give him a drawing and he'll keep a little picture of it.");
                        }
                        ui.horizontal_wrapped(|ui| {
                            for t in pet.things.iter().rev() {
                                let tex = self.thumb(ui.ctx(), &t.id, &t.picture);
                                ui.vertical(|ui| {
                                    let (r, resp) = ui.allocate_exact_size(vec2(THING_SIZE as f32, THING_SIZE as f32), Sense::click());
                                    ui.painter().rect_filled(r, 6.0, pal.raised);
                                    if let Some(tx) = &tex {
                                        ui.painter().image(tx.id(), r.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                    }
                                    resp.on_hover_text(format!("{}. Click to let it go.", t.name)).clicked().then(|| acts.push(Act::Go(t.id.clone())));
                                });
                            }
                        });
                    }
                    Tab::Presents => {
                        controls::head(ui, sk, "From Quill", None);
                        controls::tip(ui, sk, "What he made you, out of drawings you gave him. He never asks if you've opened one.");
                        ui.add_space(6.0);
                        if pet.presents.is_empty() {
                            let none = self.shared.pick_line("pet.present.none", &[]);
                            controls::tip(ui, sk, &none);
                        }
                        for p in pet.presents.iter().rev() {
                            let tex = self.thumb(ui.ctx(), &p.id, &p.picture);
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                                ui.painter().rect_filled(r, 6.0, pal.raised);
                                if let Some(tx) = &tex {
                                    ui.painter().image(tx.id(), r.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                if !p.opened {
                                    ui.painter().rect_stroke(r.expand(1.0), 7.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Outside);
                                }
                                ui.vertical(|ui| {
                                    controls::tip(ui, sk, &p.name);
                                    ui.horizontal_wrapped(|ui| {
                                        if chip(ui, sk, Id::unique(("quill-open", p.id.as_str())), "Open it as a drawing", false, true).clicked() {
                                            acts.push(Act::OpenPresent(p.id.clone()));
                                        }
                                        if chip(ui, sk, Id::unique(("quill-letgo", p.id.as_str())), "Let it go", false, true).clicked() {
                                            acts.push(Act::GoPresent(p.id.clone()));
                                        }
                                    });
                                });
                            });
                        }
                    }
                }
            });
        });
        for a in acts {
            match a {
                Act::Tab(t) => self.shared.tab.set(t),
                Act::Pat => self.shared.pat.set(true),
                Act::Give => self.shared.give.set(true),
                Act::Go(id) => {
                    self.shared.let_go(&id);
                    self.thumbs.remove(&id);
                }
                Act::GoPresent(id) => {
                    self.shared.let_go_present(&id);
                    self.thumbs.remove(&id);
                }
                Act::OpenPresent(id) => *self.shared.open_doc.borrow_mut() = Some(id),
                Act::Quests => cx.shell.request("quests.open"),
                Act::Trick(t) => {
                    self.shared.trick_req.set(Some(t));
                    ui.ctx().request_repaint();
                }
                Act::Wall => *self.shared.said.borrow_mut() = self.shared.pick_line("pet.wall", &[]),
                Act::Toy => {
                    self.poked = Some(Instant::now());
                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.toy", &[]);
                    ui.ctx().request_repaint();
                }
                Act::Feed(c) => self.shared.feed(&c),
            }
        }
    }
}
