//! Quill's house as a panel (`QuillPetPanel.tsx`): the room first (him pottering between the window, the cushion, the desk and the bowl,
//! what he got up to while you were away, and the way to his lessons), then his things and his presents as tabs.

use std::collections::HashMap;
use std::time::Instant;

use egui::{pos2, vec2, Color32, Id, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui};

use super::away::{self, Happening, Lately};
use super::made::{self, shown, Made};
use super::model::*;
use super::brain::{tick_brain, BrainEvent, BrainState, MAX_DT_MS};
use super::objects::{ActionId, RoomItem, ThoughtIcon, WorldSnapshot, FINISHED_MS};
use super::particles::Kind as Spark;
use super::physics;
use super::personality::Habit;
use super::play::{self, RoomSim, SimEvent, StepIn, PLANE_ID, TREAT_ID};
use super::props::{self, PropId, PROPS};
use super::props_paint;
use super::{doodle_recipes, focus as focus_mod};
use super::potter::{clock_runs, Gate, Spot};
use super::thought;
use super::presence::{self, Phase, Presence, Where, DOOR_MS};
use super::room::{self, ROOM_H};
use super::sky::{self, SkyState, Weather};
use super::sounds::Sounds;
use super::visitor::{self, VisitorEvent, VisitorKind, Visitors};
use super::window::{self, WindowView};
use super::tricks::{self, Run, Trick};
use super::{Fuss, Shared, Tab, TABS, THING_SIZE};
use crate::app::controls::{self, Skin};
use crate::app::edit::cue::Cue;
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

/// How long he walks between two spots, as long as the hop.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The place in his room nearest to how far along it he is (0 to 1).
fn nearest_spot(x: f32) -> Spot {
    super::potter::SPOTS.into_iter().min_by(|a, b| (a.x() - x).abs().total_cmp(&(b.x() - x).abs())).unwrap_or(Spot::Middle)
}

pub struct QuillPetPanel {
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    quill: Quill,
    thumbs: HashMap<String, Option<TextureHandle>>,
    active: Instant,
    brain: BrainState,
    /// Time since the brain was last looked in on, in milliseconds.
    acc: f64,
    /// Where his room was drawn last frame, so where your pointer is in it can be read before it is drawn again.
    room_rect: Option<Rect>,
    /// How the room is drawn on screen: smaller when the dock is too short for all of it.
    room_map: room::RoomMap,
    /// The hour of the day, looked up every so often.
    hour: (Instant, f32),
    last_ui: Option<Instant>,
    /// His body and his toys in the room, and the games you play with them (`play.rs`).
    sim: RoomSim,
    /// Until the next z drifts up while he sleeps, in seconds.
    zzz_in: f32,
    /// A colour is being dragged from its button towards his room.
    treat_drag: bool,
    /// When the position was last put in the trace, if that is on.
    traced: Option<Instant>,
    /// What he last said, so a check can tell when he says something new.
    last_said: String,
    /// Where the button for tossing a colour was drawn last, for the trace.
    treat_rect: Option<Rect>,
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
    /// The day, as a number of days, and whether it is winter where you are: what the weather is picked from. Looked up with the hour.
    calendar: (u32, bool),
    /// Seconds the window has been watched, which is what its clouds, rain and twinkling move with. It stops when his clock does.
    sky_t: f32,
    /// Who drops by his window.
    visitors: Visitors,
    /// Where you last tapped the glass (across and down it, 0 to 1) and how many seconds ago.
    tap: Option<((f32, f32), f32)>,
    /// Since when the room has been on show without a break, so what is only just being set up in it makes no sound.
    room_since: Option<Instant>,
    /// He was in the air last frame, so a hop's sound is made once, as it begins.
    hop_was: bool,
    /// Seconds since the last hop's sound, so a run of hops is a few pops and not a patter.
    hop_quiet_s: f32,
    /// Seconds until the chirp for something at his window, held back a moment so it never lands on top of another sound and is lost.
    chirp_in_s: f32,
    /// Seconds left in which a toy being played with can be heard to bounce: someone has just picked it up, thrown it, poked it or batted it.
    toy_live_s: f32,
    /// The list of his room items is open.
    items_open: bool,
    /// He was working beside you last frame, so the brain is looked in on the moment that changes.
    was_working: bool,
    /// Seconds of his stretch left after a focus sprint, before he shows a trick.
    stretch_s: f32,
}

impl QuillPetPanel {
    pub fn new(shared: Rc<Shared>, store: Rc<RefCell<Store>>) -> QuillPetPanel {
        let hour = hour_now(&shared);
        let (calendar, visitors) = (calendar_now(&shared), new_visitors(&shared));
        QuillPetPanel { shared, store, quill: Quill::new(), thumbs: HashMap::new(), active: Instant::now(), brain: BrainState::new(hour), acc: 0.0, room_rect: None, room_map: room::RoomMap::default(), hour: (Instant::now(), hour), last_ui: None, sim: RoomSim::new(320.0), zzz_in: 1.0, treat_drag: false, traced: None, last_said: String::new(), treat_rect: None, lately: None, windowed: false, presence: Presence::default(), trick: None, last_trick: None, door_from: None, calendar, sky_t: 0.0, visitors, tap: None, room_since: None, hop_was: false, hop_quiet_s: 9.0, chirp_in_s: -1.0, toy_live_s: 0.0, items_open: false, was_working: false, stretch_s: 0.0 }
    }

    /// The copy that lives in his house window.
    pub fn windowed(mut self) -> QuillPetPanel {
        self.windowed = true;
        self
    }

    /// He starts a trick from wherever he stands.
    fn start_trick(&mut self, t: Trick) {
        trace(&format!("trick {}", t.id()));
        self.shared.wake_nap();
        self.trick = Some(Run::start(t, nearest_spot(self.sim.b.frac_of(self.sim.body.x))));
        self.last_trick = Some(t);
        self.acc = 0.0;
    }

    /// The hour and the day, looked up every half a minute.
    fn refresh_clock(&mut self) {
        if self.hour.0.elapsed().as_secs() >= 30 {
            self.hour = (Instant::now(), hour_now(&self.shared));
            self.calendar = calendar_now(&self.shared);
        }
    }

    /// The sky outside his window now: the real one, or a plain clear one when it has been asked to be.
    fn sky_state(&self, live: bool) -> SkyState {
        SkyState::at_with(self.hour.1, self.calendar.0, self.calendar.1, self.sky_t, if live { held_weather() } else { Some(Weather::Clear) })
    }

    fn thumb(&mut self, ctx: &egui::Context, id: &str, url: &str) -> Option<TextureHandle> {
        self.thumbs
            .entry(id.to_string())
            .or_insert_with(|| crate::app::files::b64::data_url_bytes(url).and_then(|b| crate::app::files::pictures::decode_png(&b)).map(|img| ctx.load_texture(format!("quill-thing-{id}"), img, TextureOptions::LINEAR)))
            .clone()
    }
}

impl QuillPetPanel {
    /// Everything his mind is told about the world: what you are doing, what is in his room and what he has been given.
    #[allow(clippy::too_many_arguments)]
    fn world(&self, ctx: &egui::Context, pet: &PetState, wall: &[Made], greeting: bool, hour: f32, sky: &SkyState, lamp_on: bool) -> WorldSnapshot {
        let since_input = self.active.elapsed().as_secs_f64() * 1000.0;
        // Opening a drawing isn't you drawing, so it doesn't bring him to his desk.
        let since_edit = if self.shared.edited_by_you() { self.shared.since_edit() } else { f64::INFINITY };
        let cursor_x = self.room_rect.and_then(|r| {
            let p = self.room_map.unproject(ctx.input(|i| i.pointer.hover_pos())?);
            let span = (r.width() - 2.0 * room::HALF).max(1.0);
            r.contains(p).then(|| ((p.x - r.left() - room::HALF) / span).clamp(0.0, 1.0))
        });
        WorldSnapshot {
            hour,
            x: self.brain.x,
            since_edit_ms: since_edit,
            since_input_ms: since_input,
            stroke_tempo: self.shared.stroke_tempo(),
            undo_struggling: self.shared.undo_struggling(),
            finished: self.shared.finished_seen(),
            fuss: self.shared.fuss_seen(),
            greeting,
            has_colours: !pet.colours.is_empty(),
            wall: wall.iter().take(made::WALL_X.len()).enumerate().map(|(i, m)| RoomItem { id: m.id.clone(), x: made::WALL_X[i] }).collect(),
            // What he can play with is whatever is lying about: your sprite and his own ball, wherever they ended up.
            toys: self.sim.resting_toys().into_iter().map(|(id, x)| RoomItem { id, x }).collect(),
            toss: self.sim.toss_seen(),
            treat: self.sim.treat_seen(),
            span_px: (self.sim.b.w - 2.0 * room::HALF).max(60.0),
            cursor_x,
            tricks_known: !tricks::known(pet.closeness).is_empty(),
            coworks: self.shared.coworks(),
            pixel_art: self.shared.pulse().is_some_and(|p| p.layer_kind == "pixel"),
            weather: sky.weather,
            sunbeam: sky.sunbeam_at(Spot::Window.x()).map(|x| (x, sky.sunbeam)),
            visitor: self.visitors.watchable(),
            lamp_on,
            props: self.shared.placed_props(),
            focus: self.shared.working(),
            ..Default::default()
        }
    }

    /// A picture of yours, kept sharp so pixel art stays blocky when it's this small. Looked up by the thing and when it was saved, so a
    /// drawing saved again shows its new picture.
    fn made_thumb(&mut self, ctx: &egui::Context, m: &Made) -> Option<TextureHandle> {
        let key = format!("made-{}-{}", m.id, m.made_at);
        self.thumbs.entry(key.clone()).or_insert_with(|| crate::app::files::b64::data_url_bytes(&m.picture).and_then(|b| crate::app::files::pictures::decode_png(&b)).map(|img| ctx.load_texture(format!("quill-{key}"), img, TextureOptions::NEAREST))).clone()
    }
}

/// What he is like, in a few warm words for under his friendship stage: "Cosy daydreamer, likes teal".
pub(super) fn about_him(p: &super::personality::Personality) -> String {
    let title = super::personality::trait_title(p);
    match p.favourite_word() {
        Some(c) => format!("{title}, likes {c}"),
        None => title.to_string(),
    }
}

/// With `FRAMELING_PET_TRACE=1` he says on stderr what he sets off to do, and when (seconds since 1970), so a clip can be cut to the
/// stretch that shows it.
pub(super) fn trace(what: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var("FRAMELING_PET_TRACE").is_ok_and(|v| v == "1" || v == "2")) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        eprintln!("quill-trace {now:.2} {what}");
    }
}

/// With `FRAMELING_PET_TRACE=2` he also says where he and his toys are, a few times a second, in the room's own measure, so a script can
/// find him on the screen.
fn trace_positions() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("FRAMELING_PET_TRACE").is_ok_and(|v| v == "2"))
}

/// With `FRAMELING_PET_BARE=1` the room is drawn without him, his toys and your drawings, so a picture can show just what is in it.
fn bare_stage() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("FRAMELING_PET_BARE").is_ok_and(|v| v == "1"))
}

/// The hour of the day where you are, from 0 to 24. `FRAMELING_PET_HOUR` holds it still (a number such as 6.8), for pictures and clips.
pub(super) fn hour_now(shared: &Shared) -> f32 {
    if let Some(h) = std::env::var("FRAMELING_PET_HOUR").ok().and_then(|v| v.parse::<f32>().ok()).filter(|h| h.is_finite()) {
        return h.rem_euclid(24.0);
    }
    let z = jiff::Timestamp::now().to_zoned(shared.tz().clone());
    z.hour() as f32 + z.minute() as f32 / 60.0 + z.second() as f32 / 3600.0
}

/// Today as a number of days, and whether it is winter where you are: what the weather outside his window is picked from.
fn calendar_now(shared: &Shared) -> (u32, bool) {
    let z = jiff::Timestamp::now().to_zoned(shared.tz().clone());
    let local = z.timestamp().as_second() + z.offset().seconds() as i64;
    let south = shared.tz().iana_name().is_some_and(sky::southern);
    ((local.div_euclid(86_400)).max(0) as u32, sky::is_winter(z.month(), south))
}

/// Who drops by: every two to four minutes of him being watched. `FRAMELING_PET_VISITOR_S` makes it that many seconds, and
/// `FRAMELING_PET_VISITOR` (bird, butterfly or leaf) makes it always that one, whatever the sky is doing, for clips.
fn new_visitors(shared: &Shared) -> Visitors {
    let every = std::env::var("FRAMELING_PET_VISITOR_S").ok().and_then(|v| v.parse::<f32>().ok()).filter(|n| *n > 0.0).map_or(visitor::EVERY_S, |n| (n, n));
    let forced = std::env::var("FRAMELING_PET_VISITOR").ok().and_then(|v| VisitorKind::parse(&v));
    Visitors::new(every, forced, &mut || shared.random())
}

/// The weather held to one kind by `FRAMELING_PET_WEATHER` (clear, cloudy, breezy, rain or snow), for pictures and clips.
fn held_weather() -> Option<Weather> {
    static W: std::sync::OnceLock<Option<Weather>> = std::sync::OnceLock::new();
    *W.get_or_init(|| std::env::var("FRAMELING_PET_WEATHER").ok().and_then(|v| Weather::parse(&v)))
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

/// The button for tossing a colour: a chip with the colour as a round treat on its left, which can be clicked or dragged.
fn treat_chip(ui: &mut Ui, s: Skin, text: &str, enabled: bool, colour: Color32) -> egui::Response {
    let m = s.look.metrics();
    let g = ui.painter().layout_no_wrap(text.to_string(), font(s.look, 600, m.fs_small), s.pal.text);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0 + 22.0, 24.0), Sense::hover());
    let resp = ui.interact(r, Id::NULL.with("quill-treat-chip"), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    let p = ui.painter();
    let rad = if s.look == crate::app::shell::theme::Look::Cosy { 12.0 } else { m.radius_small };
    if resp.hovered() && enabled {
        p.rect_filled(r, cr(rad), s.pal.hover_bg);
    }
    p.rect_stroke(r, cr(rad), Stroke::new(1.0, s.pal.line), egui::StrokeKind::Inside);
    let orb = pos2(r.left() + 15.0, r.center().y);
    p.circle_filled(orb, 9.0, crate::app::shell::widgets::with_alpha(colour, if enabled { 0.25 } else { 0.1 }));
    p.circle_filled(orb, 5.5, if enabled { colour } else { s.pal.line });
    p.circle_filled(orb + vec2(-1.8, -1.8), 1.6, Color32::from_white_alpha(if enabled { 200 } else { 60 }));
    p.galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp
}

impl QuillPetPanel {
    /// What the colour button does: a click tosses the colour into his room, a drag carries it in, and letting go inside the room throws it.
    /// Taken back out of the room, it is gone.
    fn treat_chip_logic(&mut self, ui: &mut Ui, treat: &egui::Response, colour: &str, reduced: bool) {
        let now_s = ui.input(|i| i.time);
        let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
        let (room_rect, map) = (self.room_rect, self.room_map);
        // The room's own measure may be scaled on screen: the pointer is read in it, the ghost colour is drawn where the pointer is.
        let inside = |p: Option<egui::Pos2>| p.zip(room_rect).is_some_and(|(p, r)| r.contains(map.unproject(p)));
        if treat.drag_started() {
            self.treat_drag = true;
        }
        if self.treat_drag && treat.dragged() {
            if let (Some(p), Some(r)) = (pointer, room_rect) {
                let (lx, ly) = room::local_of(r, map.unproject(p));
                if !reduced {
                    if r.contains(map.unproject(p)) && !self.sim.treat_active() {
                        self.sim.hold_treat(colour, lx, ly, now_s);
                    }
                    if self.sim.holding() == Some(TREAT_ID) {
                        let dt = ui.input(|i| i.stable_dt);
                        self.sim.drag(lx, ly, now_s, dt);
                    }
                }
                if self.sim.holding() != Some(TREAT_ID) {
                    // Still on its way to his room: the colour follows the pointer.
                    let c = play::parse_colour(colour);
                    let lp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::NULL.with("quill-treat-ghost")));
                    lp.circle_filled(p, 11.0, crate::app::shell::widgets::with_alpha(c, 0.25));
                    lp.circle_filled(p, 6.5, c);
                    lp.circle_filled(p + vec2(-2.0, -2.0), 1.8, Color32::from_white_alpha(210));
                }
            }
            ui.ctx().request_repaint();
        }
        if treat.drag_stopped() && self.treat_drag {
            self.treat_drag = false;
            if self.sim.holding() == Some(TREAT_ID) {
                if inside(pointer) {
                    self.sim.release(false);
                    self.shared.wake_nap();
                    self.acc = 1e6;
                } else {
                    self.sim.cancel_treat();
                }
            } else if reduced && inside(pointer) {
                self.shared.treat_eaten(colour);
            }
        }
        if treat.clicked() {
            if reduced {
                self.shared.treat_eaten(colour);
            } else if let Some(r) = room_rect {
                let sh = self.shared.clone();
                // Up from the floor under the button, as if it were thrown from there.
                self.sim.toss_treat(colour, map.unproject(treat.rect.center()).x - r.left(), &mut || sh.random());
                self.shared.wake_nap();
                self.acc = 1e6;
            }
            ui.ctx().request_repaint();
        }
    }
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
        if !show_quill {
            // He's switched off: a throw or a toss asked for now isn't kept for when he's back.
            self.shared.throw_now.set(false);
            self.shared.toss_now.set(false);
        }
        let reduced = cx.shell.prefs.reduce_motion;
        let playing = self.store.try_borrow().map(|s| s.ui().playing).unwrap_or(false);
        // The real canvas signals (`signals.rs`): when you last changed the drawing, and whether you just saved.
        let since_edit = self.shared.since_edit();
        let just_finished = self.shared.since_finished() < FINISHED_MS;
        let (wall, toy) = self.shared.yours();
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
        let greeting = tab == Tab::Room && self.shared.greeting();
        let mood = mood_now(NowCtx { since_input, since_edit, playing, just_finished, just_fussed: fussed.is_some(), days_away: if greeting { 1.0 } else { 0.0 } });
        if just_finished {
            // Proud for a few seconds, then back to himself: wake up to see it end.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis((FINISHED_MS - self.shared.since_finished()).max(50.0) as u64 + 50));
        }
        // Once you draw something he's up and joining in.
        if napping.is_some() && matches!(mood, Mood::Happy | Mood::Proud) {
            self.shared.wake_nap();
        }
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
                    self.brain.settle_at(Spot::Middle.x(), 5000.0);
                    self.sim.body.snap_to(self.sim.b.x_of(Spot::Middle.x()), 0.0);
                    self.sim.end_chase();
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
                    self.shared.learn(Habit::Trick);
                    self.start_trick(t);
                }
            }
        }
        // His own mind runs whenever he is in his room, free and standing about: drawing, a quiet spell, a scratch, a bird at the window are
        // all things it takes in, so he is never just held still by what you are doing.
        if here_now && napping.is_none() {
            self.shared.undo_comfort();
        }
        // The end of a focus sprint: he stretches, gives a chirp, and then shows a trick if he knows one.
        if here_now && self.shared.focus_done.take() {
            self.stretch_s = 2.2;
            self.shared.wake_nap();
            self.chirp_in_s = 0.1;
            self.trick = None;
        }
        if self.stretch_s > 0.0 {
            if dt <= 2500.0 {
                self.stretch_s -= (dt / 1000.0) as f32;
            }
            if self.stretch_s <= 0.0 {
                let have = tricks::known(pet.closeness);
                let shared = self.shared.clone();
                match tricks::pick(&have, self.last_trick, &mut || shared.random()) {
                    Some(t) => self.start_trick(t),
                    None => {
                        let x = Spot::Desk.x();
                        self.brain.settle_at(x, 3000.0);
                    }
                }
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        let brain_on = here_now && napping.is_none() && self.trick.is_none() && self.stretch_s <= 0.0 && (!self.windowed || self.presence.phase == Phase::In) && !reduced;

        // The one clock in his house: it only runs while someone could see the result. Otherwise there is no timer at all. Coming back to it
        // never catches up on the time you were away.
        let gate = Gate { shown: here_now, on_screen: !minimized && ui.is_rect_visible(ui.max_rect()), focused, playing, reduced };
        // Outside his window: the hour and the day, the sky they make, and whoever drops by. It moves on only while his clock does.
        self.refresh_clock();
        let sky_live = self.shared.sky_live();
        let live_sky = here_now && clock_runs(gate) && dt <= 2500.0 && !reduced;
        let dt_s = if live_sky { (dt / 1000.0) as f32 } else { 0.0 };
        self.sky_t += dt_s;
        let sky = self.sky_state(sky_live);
        let prefs = &cx.shell.prefs;
        let snd = Sounds::new(prefs.sounds, self.shared.makes_sounds(), reduced, prefs.sound_volume);
        if !sky_live || reduced {
            self.visitors.current = None;
        } else if live_sky {
            let shared = self.shared.clone();
            for ev in self.visitors.step(dt_s, &sky, &mut || shared.random()) {
                match ev {
                    VisitorEvent::Arrived(k) => trace(&format!("visitor {} arrived", k.id())),
                    VisitorEvent::Left(k) => trace(&format!("visitor {} left", k.id())),
                    VisitorEvent::Startled(k) => trace(&format!("visitor {} startled", k.id())),
                }
            }
        }
        if let Some((_, age)) = &mut self.tap {
            *age += (dt / 1000.0).min(0.2) as f32;
        }
        if self.tap.is_some_and(|(_, a)| a >= window::RIPPLE_S) {
            self.tap = None;
        }
        // The desk lamp: left to the time of day, until you press it.
        if self.shared.lamp_flip.take() {
            self.shared.lamp.set(Some(!self.shared.lamp.get().unwrap_or(sky.lamp_wanted())));
        }
        let lamp_out = props::is_out(&pet, PropId::DeskLamp);
        let lamp_on = lamp_out && self.shared.lamp.get().unwrap_or(sky.lamp_wanted());
        // Working beside you (a doodle or a focus sprint): he looks in on his mind the moment that starts or stops, and a sprint's end is
        // a stretch, a chirp and then a trick.
        let working = self.shared.working();
        if working != self.was_working {
            self.was_working = working;
            self.acc = 1e6;
            if !working && self.stretch_s <= 0.0 {
                let x = self.brain.x;
                self.brain.settle_at(x, 2500.0);
            }
        }
        if self.shared.items_req.take() {
            self.items_open = true;
        }
        // What is only just being set up in the room (a sprite dropping in) makes no sound.
        self.room_since = if here_now { Some(self.room_since.unwrap_or(now)) } else { None };
        let settled = self.room_since.is_some_and(|t| now.duration_since(t).as_secs_f32() > 2.0);
        self.hop_quiet_s = (self.hop_quiet_s + dt_s).min(60.0);
        self.toy_live_s = (self.toy_live_s - dt_s).max(0.0);
        if self.chirp_in_s >= 0.0 {
            self.chirp_in_s -= (dt / 1000.0).min(0.5) as f32;
            if self.chirp_in_s < 0.0 {
                snd.play(Cue::PetChirp, 1.0);
            }
        }
        if reduced {
            // Reduced motion settles him: back to sitting in the middle, ready for when it's turned off. A trick he was asked for still
            // plays, standing where he is.
            if self.trick.is_none() && !self.brain.is_settled_at(Spot::Middle.x()) {
                self.brain.settle_at(Spot::Middle.x(), 5000.0);
            }
            self.acc = 0.0;
        } else if clock_runs(gate) && brain_on {
            // Looked in on thirty times a second while he is setting off or a thought is coming or going, and twice a second when he is just
            // sitting about.
            let period = if self.brain.needs_fast() { 33.0 } else { 500.0 };
            self.acc += if dt > MAX_DT_MS as f64 { 0.0 } else { dt };
            if self.acc >= period {
                let step = self.acc;
                self.acc = 0.0;
                let world = self.world(ui.ctx(), &pet, &wall, greeting, self.hour.1, &sky, lamp_on);
                let shared = self.shared.clone();
                let events = tick_brain(&mut self.brain, step as f32, &world, &pet.personality, &mut || shared.random());
                for ev in events {
                    match &ev {
                        BrainEvent::PlanStarted(id) => {
                            trace(&format!("{id:?}"));
                            // Something at the window: a little cry of delight, and a word about it.
                            if let ActionId::WatchVisitor(k) = id {
                                self.chirp_in_s = 0.18;
                                *self.shared.said.borrow_mut() = self.shared.pick_line(match k {
                                    // A bird out in the snow is worth a word of its own.
                                    VisitorKind::Bird if sky.weather == Weather::Snow => "pet.sky.bird",
                                    VisitorKind::Bird => "pet.visitor.bird",
                                    VisitorKind::Butterfly => "pet.visitor.butterfly",
                                    VisitorKind::Leaf => "pet.visitor.leaf",
                                }, &[]);
                            }
                            // What the weather and the hour are doing outside, and now and then a thought of his own, in the calm moments.
                            match id {
                                ActionId::LookOut => {
                                    if !self.shared.sky_remark(sky.weather == Weather::Rain, sky.daylight < 0.2) {
                                        self.shared.calm_remark();
                                    }
                                }
                                ActionId::Rest | ActionId::Stroll(_) => {
                                    self.shared.calm_remark();
                                }
                                // He is keeping you company over a hard stretch: a gentle word.
                                ActionId::UndoSympathy => {
                                    self.shared.comfort();
                                }
                                // He plays with one thing more than another, and so comes to have a favourite.
                                ActionId::PlayToy(t) | ActionId::ChaseToy(t) => self.shared.toy_played(t),
                                _ => {}
                            }
                        }
                        BrainEvent::Performing(ActionId::Snack | ActionId::Fussed(Fuss::Fed)) => snd.play(Cue::PetCrunch, 1.0),
                        // What the props let him do: a plane across the room, a drink for the sprout, steam from the mug, a look at his easel.
                        BrainEvent::Performing(ActionId::LaunchPaperPlane) => {
                            if self.sim.launch_plane(&mut || shared.random()) {
                                self.toy_live_s = 10.0;
                            }
                        }
                        BrainEvent::Performing(ActionId::WaterSprout) => {
                            let x = self.sim.b.x_of(PropId::PottedSprout.x());
                            self.sim.parts.spawn(Spark::Sparkle(Color32::from_rgb(0x8f, 0xc9, 0xff)), x, 34.0, 7, &mut || shared.random(), reduced);
                        }
                        BrainEvent::Performing(ActionId::WarmPawsAtMug) => {
                            let x = self.sim.b.x_of(Spot::Desk.x()) - 22.0;
                            self.sim.parts.spawn(Spark::Steam, x, super::physics::DESK_Y + 16.0, 3, &mut || shared.random(), reduced);
                        }
                        BrainEvent::Performing(ActionId::AdmireMiniEasel) => {
                            let x = self.sim.b.x_of(PropId::MiniEasel.x());
                            self.sim.parts.spawn(Spark::Heart, x, 40.0, 2, &mut || shared.random(), reduced);
                        }
                        BrainEvent::PlanEnded(e) => trace(&format!("  ended {:?} after {:.1}s, cut by {:?}", e.id, e.elapsed_ms / 1000.0, e.by)),
                        BrainEvent::BatToy(id) => {
                            self.toy_live_s = 10.0;
                            self.sim.play_with(id);
                        }
                        _ => {}
                    }
                    // Now and then he is in the mood to show you a trick.
                    if ev == BrainEvent::StartTrick {
                        let have = tricks::known(pet.closeness);
                        if let Some(t) = tricks::pick(&have, self.last_trick, &mut || shared.random()) {
                            self.start_trick(t);
                            break;
                        }
                    }
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis((period - self.acc).max(16.0) as u64));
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
                        self.brain.settle_at(end.x(), 3000.0);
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
            /// You pressed a drawing on his wall.
            Wall,
            Feed(String),
            /// Begin the doodle, or press Done on the one under way.
            Doodle,
            HangDoodle,
            CloseDoodle,
            /// Start a focus sprint of this many minutes, or stop the one under way.
            Focus(Option<u32>),
            /// Put one of his props out or away.
            Prop(PropId),
        }
        // Out helping, he can't be scratched or asked for a trick: there's nobody home.
        let away = self.windowed && self.presence.out_at().is_some();
        let drawing_colour = self.store.try_borrow().map(|s| s.ui().color.clone()).unwrap_or_default();
        let today = self.shared.today();
        let tz = self.shared.tz().clone();
        let now_ms = crate::app::files::disk::now_ms();
        themed_scroll(ui, &pal, "quill-pet-scroll", |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                let top_y = ui.cursor().top();
                // A short dock has the tab to say whose it is: the name over the tabs would only take the room from his room.
                if ui.clip_rect().height() >= room::ROOM_H + 100.0 {
                    controls::head(ui, sk, "Quill", None);
                }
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
                            // When the dock is too short for the whole room it is drawn smaller, in a layer of its own scaled to fit (`room::RoomMap`).
                            let avail = ui.clip_rect().height() - (ui.cursor().top() - top_y) - 12.0;
                            let k = room::fit_scale(avail);
                            let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROOM_H * k), Sense::hover());
                            self.room_map = room::RoomMap { origin: outer.min, k };
                            let r = Rect::from_min_size(outer.min, vec2(outer.width() / k, ROOM_H));
                            let mut scaled = (k < 1.0).then(|| self.room_map.layer_ui(ui, r, outer));
                            let words: String;
                            {
                            let ui: &mut Ui = match scaled.as_mut() { Some(u) => u, None => ui };
                            self.room_rect = Some(r);
                            // The room can be any width (the window is resized): everything keeps its place along it.
                            self.sim.resize(r.width());
                            // Your newest sprite is a toy on his floor, and his own eraser ball is always there.
                            self.sim.sync_sprite(toy.as_ref().map(|t| t.id.as_str()));
                            // The commands for throwing his ball and tossing him a colour, for when you'd rather not use the pointer.
                            if self.shared.throw_now.take() && !away {
                                if reduced {
                                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.fetch.still", &[]);
                                } else {
                                    for e in self.sim.throw_ball() {
                                        if let SimEvent::Fling { rally } = e {
                                            self.toy_live_s = 10.0;
                                            self.shared.note_rally(rally);
                                        }
                                    }
                                    self.shared.wake_nap();
                                    self.acc = 1e6;
                                }
                            }
                            if self.shared.plane_req.take() && !away {
                                if reduced {
                                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.fetch.still", &[]);
                                } else if !props::is_out(&pet, PropId::PaperPlane) {
                                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.plane.none", &[]);
                                } else {
                                    let sh = self.shared.clone();
                                    self.shared.wake_nap();
                                    if self.sim.launch_plane(&mut || sh.random()) {
                                        self.toy_live_s = 10.0;
                                        self.acc = 1e6;
                                    }
                                }
                            }
                            if self.shared.toss_now.take() && !away {
                                if drawing_colour.is_empty() {
                                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.treat.none", &[]);
                                } else if reduced {
                                    self.shared.treat_eaten(&drawing_colour);
                                } else {
                                    let sh = self.shared.clone();
                                    let from = self.sim.b.w - 26.0;
                                    self.sim.toss_treat(&drawing_colour, from, &mut || sh.random());
                                    self.shared.wake_nap();
                                    self.acc = 1e6;
                                }
                            }
                            // The glass takes a tap, and the lamp a press. His own body, drawn later, is on top of both.
                            let glass = ui.interact(window::window_rect(r).expand(2.0), Id::NULL.with("quill-window"), Sense::click());
                            let lamp_resp = ui.interact(window::lamp_rect(r), Id::NULL.with("quill-lamp"), if lamp_out { Sense::click() } else { Sense::hover() });
                            if lamp_out {
                                crate::app::shell::pointer::hand(&lamp_resp);
                            }
                            if glass.clicked() {
                                let g = window::glass_rect(r);
                                let at = ui.ctx().input(|i| i.pointer.interact_pos()).map(|p| self.room_map.unproject(p)).map_or((0.5, 0.5), |p| (((p.x - g.left()) / g.width()).clamp(0.0, 1.0), ((p.y - g.top()) / g.height()).clamp(0.0, 1.0)));
                                if !reduced {
                                    self.tap = Some((at, 0.0));
                                }
                                match self.visitors.startle() {
                                    Some(e) => {
                                        if let VisitorEvent::Startled(k) = e {
                                            trace(&format!("visitor {} startled", k.id()));
                                        }
                                        *self.shared.said.borrow_mut() = self.shared.pick_line("pet.window.startled", &[]);
                                    }
                                    None => *self.shared.said.borrow_mut() = self.shared.pick_line("pet.window.tap", &[]),
                                }
                                ui.ctx().request_repaint();
                            }
                            if lamp_resp.clicked() {
                                self.shared.lamp.set(Some(!lamp_on));
                                *self.shared.said.borrow_mut() = self.shared.pick_line(if lamp_on { "pet.lamp.off" } else { "pet.lamp.on" }, &[]);
                                snd.play(Cue::Tick, 1.0);
                                ui.ctx().request_repaint();
                            }
                            let tip = format!("{}.{}", sky.words(), match self.visitors.current.as_ref().filter(|v| !v.leaving()) {
                                Some(v) => format!(" {} at the window.", match v.kind { VisitorKind::Bird => "A bird is", VisitorKind::Butterfly => "A butterfly is", VisitorKind::Leaf => "A leaf is blowing" }),
                                None => String::new(),
                            });
                            glass.on_hover_text(format!("{tip} Tap the glass."));
                            if lamp_out {
                                lamp_resp.clone().on_hover_text(if lamp_on { "His desk lamp. Press to switch it off." } else { "His desk lamp. Press to switch it on." });
                            }
                            {
                                let view = WindowView { sky: &sky, visitor: self.visitors.current.as_ref(), tap: self.tap, t: self.sky_t, reduced };
                                let look = room::Look { window: &view, beam_x: sky.sunbeam_at(Spot::Window.x()), lamp_on, lamp_hot: lamp_resp.hovered() && lamp_out, lamp_out };
                                room::paint_room(ui.painter(), &pal, r, &look);
                            }
                            // What he has earned for it: the rug and the lights behind, then the things that stand on his floor and desk.
                            let t_anim = ui.input(|i| i.time) as f32;
                            let placed = self.shared.placed_props();
                            let plane_out = self.sim.toy(PLANE_ID).is_some();
                            props_paint::paint_back(ui.painter(), &pal, r, &placed, t_anim, reduced);
                            props_paint::paint_front(ui.painter(), &pal, r, &placed, pet.days, plane_out, t_anim, reduced);
                            if !reduced && (placed.contains(&PropId::FairyLights) || placed.contains(&PropId::TeaMug)) && here_now {
                                ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
                            }
                            let sprint = self.shared.focus.get();
                            if let Some(sp) = sprint {
                                props_paint::paint_hourglass(ui.painter(), &pal, r, sp.fraction());
                                ui.interact(props_paint::hourglass_rect(r), Id::NULL.with("quill-hourglass"), Sense::hover()).on_hover_text(format!("His hourglass. {}.", focus_mod::left_words(sp.left_s())));
                                ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000));
                            }
                            for pid in &placed {
                                if let Some(pr) = props_paint::rect_of(*pid, r) {
                                    ui.interact(pr, Id::NULL.with(("quill-prop", pid.id())), Sense::hover()).on_hover_text(pid.tip());
                                }
                            }
                            let doodling = self.shared.doodle.borrow().clone();
                            if live_sky {
                                // Rain and twinkling want a smooth picture; a still blue sky hardly any.
                                let fps = if self.visitors.current.is_some() || self.tap.is_some() { 24.0 } else { sky.needs_fps() };
                                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(1.0 / fps));
                            }
                            let clip = ui.painter().with_clip_rect(r);
                            // `FRAMELING_PET_BARE=1` leaves him, his toys and what hangs on the wall out of the picture, for pictures of the room.
                            let vis = if bare_stage() { clip.with_clip_rect(Rect::NOTHING) } else { clip.clone() };
                            if let Some((thing, spot, name)) = moved_toy(lately.as_ref(), &pet.things) {
                                let tex = self.thumb(ui.ctx(), &thing.id, &thing.picture);
                                let tr = room::paint_toy(&vis, &pal, r, spot, tex.as_ref());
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
                                room::paint_frame(&vis, &pal, fr, resp.hovered(), tex.as_ref());
                                if resp.on_hover_text(format!("{}, made by you", w.name)).clicked() {
                                    acts.push(Act::Wall);
                                }
                            }
                            // The card he draws on while you doodle together.
                            if let Some(d) = &doodling {
                                let (drawn, tip) = doodle_recipes::partial(&d.lines, d.progress());
                                let card = props_paint::card_rect(r);
                                props_paint::paint_card(ui.painter(), &pal, card, &drawn, &d.pencils, tip, reduced, t_anim);
                                ui.interact(card, Id::NULL.with("quill-doodle-card"), Sense::hover()).on_hover_text(format!("Quill is drawing: {}", d.prompt()));
                                ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
                            }
                            let door = self.presence.at_door().filter(|_| self.windowed);
                            let out = self.presence.out_at().filter(|_| self.windowed);
                            room::paint_door(&clip, &pal, r, if door.is_some() || out.is_some() { 1.0 } else { 0.0 });
                            let size = 112.0;
                            let side = self.quill.drawn(size);
                            let now_s = ui.input(|i| i.time);
                            let pointer_dt = ui.input(|i| i.stable_dt);
                            // Where your pointer is in his room, in the room's own measure.
                            let hover = ui.ctx().input(|i| i.pointer.hover_pos()).map(|p| self.room_map.unproject(p)).filter(|p| r.contains(*p)).map(|p| room::local_of(r, p));

                            // What has him: a trick, a nap he was found in, the animation playing (then he cheers it on where he stands), or
                            // his own mind. Out helping he isn't in the room at all.
                            let mut bubble: Option<(Pos2, ThoughtIcon, f32, Color32)> = None;
                            let performing = self.trick.clone().filter(|_| napping.is_none());
                            let brain_shown = brain_on && !playing;
                            let target = if let Some(run) = &performing {
                                run.part().spot.x()
                            } else if let Some(s) = napping {
                                s.x()
                            } else if brain_shown {
                                self.brain.target_x()
                            } else if matches!(mood, Mood::Asleep | Mood::Sleepy) {
                                Spot::Bed.x()
                            } else if reduced {
                                Spot::Middle.x()
                            } else {
                                self.sim.b.frac_of(self.sim.body.x)
                            };
                            // Up on the desk for what he does at it, on the floor for the rest.
                            let goal_y = if brain_shown && performing.is_none() { self.brain.target_y() } else { self.sim.b.perch_at(target) };
                            let free = out.is_none() && door.is_none() && performing.is_none() && napping.is_none();
                            // The room moves only while someone could see it, and a long gap isn't lived through.
                            let live = here_now && clock_runs(gate) && dt <= 2500.0;
                            let sim_dt = if live { (dt / 1000.0) as f32 } else { 0.0 };
                            let shared = self.shared.clone();
                            // What he is like shows in how he hops, and a colour he loves sets off a burst of sparkles.
                            let (rise, pace) = pet.personality.hop_style();
                            self.sim.body.set_style(rise, pace);
                            if self.shared.doodle_burst.take() && !reduced {
                                let x = self.sim.b.x_of(Spot::Desk.x());
                                self.sim.parts.spawn(Spark::Sparkle(Color32::from_rgb(0xf5, 0xc5, 0x42)), x, 70.0, 10, &mut || shared.random(), reduced);
                                self.sim.parts.spawn(Spark::Heart, x, 80.0, 3, &mut || shared.random(), reduced);
                            }
                            if self.shared.fav_burst.take() && !reduced {
                                let (bx, by) = (self.sim.body.x, self.sim.body.y + 44.0);
                                self.sim.parts.spawn(Spark::Sparkle(Color32::from_rgb(0xf5, 0xc5, 0x42)), bx, by, 9, &mut || shared.random(), reduced);
                                self.sim.parts.spawn(Spark::Heart, bx, by + 6.0, 3, &mut || shared.random(), reduced);
                            }
                            let evs = self.sim.step(StepIn { dt: sim_dt, goal: (self.sim.b.x_of(target), goal_y), still: reduced, pointer: hover, free }, &mut || shared.random());
                            for e in evs {
                                match e {
                                    SimEvent::Fling { rally } => {
                                        self.toy_live_s = 10.0;
                                        self.shared.wake_nap();
                                        self.shared.note_rally(rally);
                                        // He answers a throw at once, not at the next look in.
                                        self.acc = 1e6;
                                    }
                                    SimEvent::Bat { rally } => {
                                        self.toy_live_s = 10.0;
                                        // His own game with his paper plane isn't a rally.
                                        if rally > 0 {
                                            self.shared.note_rally(rally);
                                            snd.rally(rally);
                                        }
                                    }
                                    SimEvent::Eaten { colour } => {
                                        snd.play(Cue::PetCrunch, 1.0);
                                        self.shared.treat_eaten(&colour);
                                    }
                                    SimEvent::ToyBounce { speed } => {
                                        if settled && self.toy_live_s > 0.0 {
                                            snd.bounce(speed);
                                        }
                                    }
                                    SimEvent::RallyEnded { .. } | SimEvent::SoloBat | SimEvent::ChaseOver => {}
                                }
                            }
                            // A little pop as each hop begins.
                            let hopping = self.sim.body.hopping() && !reduced && live;
                            if hopping && !self.hop_was && settled && self.hop_quiet_s > 0.8 {
                                snd.play(Cue::PetHop, 1.0);
                                self.hop_quiet_s = 0.0;
                            }
                            self.hop_was = hopping;
                            if self.sim.treat_seen().is_some() {
                                self.shared.wake_nap();
                                self.acc = self.acc.max(1e6);
                            }
                            // The toy or the treat is dealt with: he goes back to his own day.
                            if self.brain.is_chasing() && !self.sim.chasing() && !self.sim.treat_active() {
                                let sh = self.shared.clone();
                                for ev in self.brain.release_chase(&mut || sh.random()) {
                                    if let BrainEvent::PlanEnded(e) = &ev {
                                        trace(&format!("  ended {:?} after {:.1}s", e.id, e.elapsed_ms / 1000.0));
                                    }
                                }
                            }
                            let sleeping = napping.is_some() || (brain_shown && self.brain.is_sleeping());
                            self.zzz_in -= sim_dt;
                            if sleeping && free && self.zzz_in <= 0.0 && !reduced {
                                self.zzz_in = 1.7;
                                let (bx, by) = (self.sim.body.x + if self.sim.body.facing_left { -16.0 } else { 16.0 }, self.sim.body.y + 60.0);
                                self.sim.parts.spawn(Spark::Zzz, bx, by, 1, &mut || shared.random(), reduced);
                            }
                            if trace_positions() && self.traced.is_none_or(|t| t.elapsed().as_millis() >= 120) {
                                self.traced = Some(Instant::now());
                                let ball = self.sim.toy(play::BALL_ID).map_or((0.0, 0.0), |b| (b.x, b.y));
                                let chip = self.treat_rect.map_or((0.0, 0.0, 0.0, 0.0), |c| (c.left(), c.top(), c.width(), c.height()));
                                trace(&format!("pos room={:.0},{:.0},{:.0} q={:.1},{:.1} left={} ball={:.1},{:.1} rally={} best={} hop={} treat={} chip={:.0},{:.0},{:.0},{:.0} reduced={}", r.left(), r.bottom(), r.width(), self.sim.body.x, self.sim.body.y, self.sim.body.facing_left, ball.0, ball.1, self.sim.rally.count, pet.best_rally, self.sim.body.hopping(), self.sim.treat_active(), chip.0, chip.1, chip.2, chip.3, reduced));
                            }
                            if live && self.sim.animating() {
                                ui.ctx().request_repaint();
                            }

                            // His toys, on the floor and in the air.
                            let toy_tex = toy.as_ref().and_then(|m| if shown(&[m], stream_safe)[0].picture.is_some() { self.made_thumb(ui.ctx(), m) } else { None });
                            let toys = self.sim.toys.clone();
                            let bounds = self.sim.b;
                            let mut released: Vec<SimEvent> = Vec::new();
                            let mut poked: Option<String> = None;
                            for t in &toys {
                                let c = room::screen_of(r, t.x, t.y);
                                let hit = Rect::from_center_size(c, vec2(t.radius * 2.0 + 10.0, t.radius * 2.0 + 10.0));
                                let can = t.kind != physics::ToyKind::Treat && !away && door.is_none();
                                let resp = ui.interact(hit, Id::NULL.with(("quill-toy-body", t.id.as_str())), if can { Sense::click_and_drag() } else { Sense::hover() });
                                if can {
                                    crate::app::shell::pointer::hand(&resp);
                                    if resp.drag_started() {
                                        self.sim.grab(&t.id, now_s);
                                        self.toy_live_s = 10.0;
                                        self.shared.wake_nap();
                                    }
                                    if resp.dragged() {
                                        if let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()).map(|p| self.room_map.unproject(p)) {
                                            let (lx, ly) = room::local_of(r, p);
                                            self.sim.drag(lx, ly, now_s, pointer_dt);
                                        }
                                        ui.ctx().request_repaint();
                                    }
                                    if resp.drag_stopped() {
                                        released.extend(self.sim.release(reduced));
                                    }
                                    if resp.clicked() {
                                        poked = Some(t.id.clone());
                                    }
                                }
                                let tex = if t.kind == physics::ToyKind::Sprite { toy_tex.as_ref() } else { None };
                                room::paint_toy_body(&vis, &pal, r, t, physics::support(t.x, &bounds), tex, resp.hovered() || t.grabbed);
                                if can && !resp.is_pointer_button_down_on() {
                                    let tip = if t.kind == physics::ToyKind::Sprite { format!("{}, a toy for him. Pick it up and throw it.", toy.as_ref().map_or("Your sprite", |m| m.name.as_str())) } else { "His ball. Pick it up and throw it for him.".to_string() };
                                    resp.on_hover_text(tip);
                                }
                            }
                            for e in released {
                                if let SimEvent::Fling { rally } = e {
                                    self.toy_live_s = 10.0;
                                    self.shared.note_rally(rally);
                                    self.acc = 1e6;
                                }
                            }
                            if let Some(id) = poked {
                                self.toy_live_s = 10.0;
                                self.sim.poke(&id, reduced, &mut || shared.random());
                                if id != play::BALL_ID {
                                    *self.shared.said.borrow_mut() = self.shared.pick_line("pet.toy", &[]);
                                }
                                ui.ctx().request_repaint();
                            }

                            if let Some(w) = out {
                                // Out helping: the room is empty, with a note on the door about where he is.
                                self.door_from = None;
                                let note = crate::app::mascot::lines::line(if w == Where::Canvas { "pet.house.canvas" } else { "pet.house.helping" }, &[]);
                                let g = ui.painter().layout(note, font(look, 400, look.metrics().fs_small + 1.0), pal.muted, r.width() - 80.0);
                                ui.painter().galley(pos2(r.center().x - g.size().x / 2.0 - 8.0, r.center().y - g.size().y / 2.0 - 6.0), g, Color32::PLACEHOLDER);
                                words = "Out helping".into();
                            } else {
                                let body = self.sim.body.clone();
                                let mut left = body.facing_left;
                                let mut px = r.left() + body.x;
                                let mut scale = (body.sx, body.sy);
                                let mut up = body.y;
                                let off = r.right() + side / 2.0 + 6.0;
                                if let Some((p, leaving)) = door {
                                    // Through the door: out to the right when he's called away, back in from there when he's let go.
                                    let from = if leaving { *self.door_from.get_or_insert(px) } else { room::x_of(r, Spot::Middle.x()) };
                                    px = from + (off - from) * ease(p);
                                    left = !leaving;
                                    scale = (1.0, 1.0);
                                    up = 0.0;
                                    self.sim.body.snap_to((px - r.left()).clamp(0.0, r.width()), 0.0);
                                } else {
                                    self.door_from = None;
                                }
                                if door.is_some() {
                                    ui.ctx().request_repaint();
                                }
                                let rubbing = self.sim.rub.active() && door.is_none();
                                let beats: Vec<Beat> = if door.is_some() {
                                    vec![Beat::held("hop", DOOR_MS)]
                                } else if let Some(run) = &performing {
                                    run.part().beats.clone()
                                } else if self.stretch_s > 0.0 {
                                    // The end of a focus sprint: a stretch and a cheer.
                                    vec![Beat::new("wake"), Beat::new("cheer")]
                                } else if napping.is_some() {
                                    vec![Beat::new("deep-sleep")]
                                } else if rubbing {
                                    vec![Beat::new("nuzzle")]
                                } else if self.sim.eating_s > 0.0 {
                                    vec![Beat::new("eat")]
                                } else if self.sim.swat_s > 0.0 {
                                    vec![Beat::new("cheer")]
                                } else if body.hopping() && !reduced {
                                    // A fresh hop clip for each hop, so it starts from the crouch every time.
                                    vec![Beat::held("hop", 5000.0 + (body.hops % 64) as f64)]
                                } else if brain_shown {
                                    self.brain.beats()
                                } else {
                                    vec![Beat::new(anim_for(mood, fussed))]
                                };
                                let foot = pos2(px, r.bottom() - 12.0 - up);
                                let qr = self.quill.paint_transformed(&vis, foot, &beats, size, left, scale);
                                // What he's thinking of, in a little cloud beside his head. It is drawn after the room's light, so it stays clear.
                                if let Some((icon, a)) = self.brain.thought_shown().filter(|_| brain_shown) {
                                    let tint = pet.colours.last().map(|c| hex_colour(c)).unwrap_or(pal.accent);
                                    // Out in front of his face, clear of the pencils on his back, and kept inside the room.
                                    let x = (qr.center().x + if left { -44.0 } else { 44.0 }).clamp(r.left() + 18.0, r.right() - 18.0);
                                    let at = pos2(x, (qr.top() + 20.0 - 3.0 * a).max(r.top() + 16.0));
                                    bubble = Some((at, icon, a, tint));
                                }
                                // You can scratch him with a click, or rub him: drag over his head and belly for hearts, over the pencils on his
                                // back and he gets ticklish.
                                let resp = ui.interact(qr.shrink(side * 0.15), Id::NULL.with("quill-rub"), Sense::click_and_drag());
                                if door.is_none() {
                                    if resp.drag_started() {
                                        self.sim.rub.begin();
                                    }
                                    if resp.dragged() {
                                        if let Some(p) = ui.ctx().input(|i| i.pointer.latest_pos()).map(|p| self.room_map.unproject(p)) {
                                            let (u, v) = ((p.x - qr.left()) / qr.width().max(1.0), (p.y - qr.top()) / qr.height().max(1.0));
                                            let zone = play::rub_zone(if left { 1.0 - u } else { u }, v);
                                            let got = self.sim.rub.drag(zone, resp.drag_delta().length());
                                            let (lx, ly) = room::local_of(r, p);
                                            if got.hearts > 0 {
                                                snd.play(Cue::PetPurr, 1.0);
                                            }
                                            for _ in 0..got.hearts {
                                                self.sim.parts.spawn(Spark::Heart, lx, ly + 10.0, 1, &mut || shared.random(), reduced);
                                                self.sim.body.kick(0.0, -0.03);
                                            }
                                            for _ in 0..got.pets {
                                                acts.push(Act::Pat);
                                            }
                                            if got.tickle {
                                                self.sim.body.hop_in_place(16.0);
                                                self.sim.parts.spawn(Spark::Sparkle(pal.accent), qr.left() + side * 0.2 - r.left(), room::local_of(r, pos2(0.0, qr.top() + side * 0.4)).1, 3, &mut || shared.random(), reduced);
                                                *self.shared.said.borrow_mut() = self.shared.pick_line("pet.rub.pencils", &[]);
                                            }
                                        }
                                        ui.ctx().request_repaint();
                                    }
                                    if resp.drag_stopped() {
                                        self.sim.rub.end();
                                    }
                                    if resp.clicked() {
                                        acts.push(Act::Pat);
                                    }
                                }
                                if !resp.is_pointer_button_down_on() {
                                    resp.on_hover_text("Give him a scratch. Rub his head or belly for hearts.");
                                }
                                words = if let Some(run) = &performing {
                                    run.trick.words().to_string()
                                } else if let Some(s) = napping {
                                    away::slept_words(s)
                                } else if rubbing {
                                    "Enjoying that".to_string()
                                } else if let Some(d) = doodling.as_ref().filter(|_| brain_shown && !self.sim.treat_active() && !self.brain.is_chasing()) {
                                    format!("Drawing a {}", d.prompt())
                                } else if self.stretch_s > 0.0 {
                                    "Stretching after a good long work".to_string()
                                } else if self.sim.treat_active() || self.brain.is_chasing() {
                                    self.brain.words().to_string()
                                } else if brain_shown {
                                    self.brain.words().to_string()
                                } else {
                                    mood_words(mood).to_string()
                                };
                            }
                            // The light of the hour over the room and everything in it, then the lamp's glow, then what he is thinking.
                            window::paint_light(&clip, r, &sky, lamp_on);
                            if let Some((at, icon, a, tint)) = bubble {
                                thought::paint(&vis, &pal, at, icon, a, tint);
                            }
                            // The little things that drift off him, and the count of a game of fetch.
                            self.sim.parts.paint(&clip, room::screen_of(r, 0.0, 0.0), pal.muted);
                            if let Some(n) = self.sim.rally.shown() {
                                if let Some(t) = self.sim.rally.owner().and_then(|o| self.sim.toy(o)) {
                                    room::paint_rally(&clip, r, room::screen_of(r, t.x, t.y + t.radius + 8.0), n);
                                }
                            }
                            }
                            ui.add_space(4.0);
                            controls::tip(ui, sk, &words);
                            ui.add_space(6.0);
                            let said = self.shared.said.borrow().clone();
                            if said != self.last_said {
                                trace(&format!("say {said}"));
                                self.last_said = said.clone();
                            }
                            let g = ui.painter().layout(said, font(look, 400, look.metrics().fs_small + 1.0), pal.text, ui.available_width() - 20.0);
                            let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 16.0), Sense::hover());
                            ui.painter().rect_filled(br, crate::app::shell::theme::card_radius(), pal.panel_2);
                            ui.painter().galley(pos2(br.left() + 10.0, br.top() + 8.0), g, Color32::PLACEHOLDER);
                            ui.add_space(8.0);
                            // The things to do together, in one slim row under his room, so the room never moves when one starts: a doodle, a quiet focus sprint, and what is in his room.
                            let doodle_now = self.shared.doodle.borrow().as_ref().map(|d| (d.prompt(), d.progress()));
                            let sprint = self.shared.focus.get();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if doodle_now.is_some() {
                                    if chip(ui, sk, Id::unique("quill-doodle-done"), "Done!", true, !away).on_hover_text("Finish the doodle now").clicked() {
                                        acts.push(Act::Doodle);
                                    }
                                } else if chip(ui, sk, Id::unique("quill-doodle"), "Doodle together", false, !away && sprint.is_none()).on_hover_text("He draws something from two words while you draw whatever you like. About a minute, and you can stop any time.").clicked() {
                                    acts.push(Act::Doodle);
                                }
                                if let Some(sp) = sprint {
                                    if chip(ui, sk, Id::unique("quill-focus-stop"), "Stop focus", true, true).on_hover_text(format!("Put the {} minute hourglass away", sp.mins)).clicked() {
                                        acts.push(Act::Focus(None));
                                    }
                                    controls::tip(ui, sk, &focus_mod::left_words(sp.left_s()));
                                } else {
                                    for mins in focus_mod::LENGTHS {
                                        if chip(ui, sk, Id::unique(("quill-focus", mins)), &format!("Focus {mins} min"), false, !away && doodle_now.is_none()).on_hover_text("A quiet sprint: he works beside a little hourglass and stretches when it is up. It never nags.").clicked() {
                                            acts.push(Act::Focus(Some(mins)));
                                        }
                                    }
                                }
                                if chip(ui, sk, Id::unique("quill-items"), "Room items", self.items_open, true).on_hover_text("What he has earned for his room, and which are out").clicked() {
                                    self.items_open = !self.items_open;
                                }
                            });
                            if let Some((prompt, _)) = &doodle_now {
                                controls::tip(ui, sk, &format!("Doodling together: {prompt}. Draw whatever you like."));
                            }
                            if self.items_open {
                                ui.add_space(4.0);
                                egui::Frame::NONE.fill(pal.panel_2).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                                    controls::head(ui, sk, "His room items", None);
                                    controls::tip(ui, sk, "Earned by drawing and by getting to know each other, and never taken back. Press one to put it out or away.");
                                    ui.add_space(4.0);
                                    for p in PROPS {
                                        let earned = pet.earned_props.contains(&p) || p.always_out();
                                        let out = props::is_out(&pet, p);
                                        ui.horizontal(|ui| {
                                            let label = if earned { p.name().to_string() } else { format!("{} (not yet)", p.name()) };
                                            let r = chip(ui, sk, Id::unique(("quill-prop-chip", p.id())), &label, out, earned && !p.always_out());
                                            if r.on_hover_text(if earned { p.tip() } else { "He hasn't earned this one yet" }).clicked() {
                                                acts.push(Act::Prop(p));
                                            }
                                            controls::tip(ui, sk, p.earned_by());
                                        });
                                    }
                                });
                            }
                            // How the last doodle came out: his beside yours, and a way to keep them.
                            let outcome = self.shared.doodle_out.borrow().clone();
                            if let Some(o) = &outcome {
                                ui.add_space(4.0);
                                egui::Frame::NONE.fill(pal.panel_2).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                                    controls::head(ui, sk, &format!("You two doodled: {}", o.prompt), None);
                                    ui.horizontal(|ui| {
                                        for (who, url, key) in [("Quill's", Some(&o.his), format!("dq-{}", o.at)), ("Yours", o.mine.as_ref(), format!("dm-{}", o.at))] {
                                            ui.vertical(|ui| {
                                                ui.set_width(84.0);
                                                let (r, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
                                                ui.painter().rect_filled(r, cr(6.0), Color32::from_rgb(0xff, 0xfd, 0xf6));
                                                match url.and_then(|u| self.thumb(ui.ctx(), &key, u)) {
                                                    Some(tx) => {
                                                        ui.painter().image(tx.id(), room::contain(r.shrink(3.0), tx.size_vec2().x, tx.size_vec2().y), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                                    }
                                                    None => {
                                                        let g = ui.painter().layout(if who == "Yours" { "Nothing on your canvas".to_string() } else { String::new() }, font(look, 400, look.metrics().fs_small), Color32::from_gray(120), 72.0);
                                                        ui.painter().galley(pos2(r.left() + 6.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                                                    }
                                                }
                                                ui.painter().rect_stroke(r, cr(6.0), Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
                                                controls::tip(ui, sk, who);
                                            });
                                        }
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        if chip(ui, sk, Id::unique("quill-hang"), "Hang both on his wall", false, true).clicked() {
                                            acts.push(Act::HangDoodle);
                                        }
                                        if chip(ui, sk, Id::unique("quill-doodle-pat"), "Give him a scratch", false, !away).clicked() {
                                            acts.push(Act::Pat);
                                            acts.push(Act::CloseDoodle);
                                        }
                                        if chip(ui, sk, Id::unique("quill-doodle-close"), "Not now", false, true).clicked() {
                                            acts.push(Act::CloseDoodle);
                                        }
                                    });
                                });
                            }
                            ui.add_space(6.0);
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
                            // Toss it to him instead: click to throw it into his room, or drag it in and let go. He hops over to catch it.
                            let can_toss = !drawing_colour.is_empty() && !away;
                            let treat = treat_chip(ui, sk, "Toss him this colour", can_toss, play::parse_colour(&drawing_colour));
                            self.treat_rect = Some(treat.rect);
                            let treat = treat.on_hover_text(if can_toss { "Click to toss it into his room, or drag it in and let go. He'll catch it." } else { "Pick a colour first" });
                            if can_toss {
                                self.treat_chip_logic(ui, &treat, &drawing_colour, reduced);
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
                        // What he has grown into, in words: never a number.
                        controls::tip(ui, sk, &about_him(&pet.personality));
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
                                    controls::tip(ui, sk, &super::presents::Style::from_kind(&p.kind).title(&p.name));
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
                Act::Pat => {
                    snd.play(Cue::PetPurr, 1.0);
                    self.shared.pat.set(true);
                }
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
                Act::Feed(c) => self.shared.feed(&c),
                Act::Doodle => self.shared.doodle_req.set(true),
                Act::HangDoodle => {
                    self.shared.hang_doodle();
                }
                Act::CloseDoodle => {
                    *self.shared.doodle_out.borrow_mut() = None;
                }
                Act::Focus(m) => self.shared.focus_req.set(Some(m)),
                Act::Prop(p) => self.shared.toggle_prop(p),
            }
        }
    }
}
