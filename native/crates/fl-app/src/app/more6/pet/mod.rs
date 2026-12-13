//! Quill's house (`src/quillpet/`): the one panel where he lives when the pet is on, called Quill everywhere. He potters round his room
//! (`potter.rs`), you can give him a scratch, and it shows how well you two know each other. Three tabs: the Room (him, what he got up to
//! while you were away, and the way to his lessons), His things (drawings you gave him, kept as little pictures) and Presents (what he made
//! you, in crayon). Nothing here nags, and nothing here goes down. What he remembers is `model.rs`, kept in this computer's own file.

pub mod away;
pub mod brain;
pub mod crayon;
pub mod doodle_recipes;
pub mod doodle_together;
pub mod drives;
pub mod focus;
#[cfg(test)]
mod goldens;
pub mod gifts;
pub mod model;
pub mod objects;
pub mod panel;
pub mod personality;
pub mod particles;
#[cfg(test)]
mod perf_gate;
pub mod physics;
pub mod play;
pub mod house;
pub mod made;
pub mod memory;
pub mod potter;
pub mod presence;
pub mod presents;
pub mod props;
pub mod props_paint;
pub mod room;
pub mod signals;
pub mod sky;
pub mod sounds;
pub mod thought;
pub mod tricks;
pub mod visitor;
pub mod voice;
pub mod window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use fl_doc::choices::{AskOpts, Choices};
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::store::Store;
use jiff::tz::TimeZone;
use serde_json::{json, Value};

pub use self::panel::QuillPetPanel;

use self::gifts::{COWORK_CHOICE, LATELY_CHOICE, PERSONALITY_CHOICE, PRESENTS_CHOICE, SOUNDS_CHOICE, WEATHER_CHOICE, YOURS_CHOICE};
use self::memory::{MemoryEntry, MemoryKind};
use self::personality::{Habit, Personality};
use self::made::{Made, MadePic};
use self::props::PropId;
use self::model::*;
use self::potter::Spot;
use self::signals::{CanvasPulse, PulseKind, Step, UndoBurst};
use self::tricks::Trick;
use crate::app::ask::{Action, Queue, ToastOpts};
use crate::app::mascot::lines::lines;
use crate::app::mascot::timing::Beat;
use crate::app::shell::commands::{CommandTable, Handler};

/// How big the little pictures of what you give him are.
pub const THING_SIZE: f64 = 72.0;
/// How much of a drawing he'll hang on to, in characters of JSON.
pub const SOURCE_BUDGET: usize = 180_000;
/// How long he waves hello for when the room opens on a return.
pub const GREET_MS: f64 = 6000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Room,
    Things,
    Presents,
}

pub const TABS: [(Tab, &str); 3] = [(Tab::Room, "Room"), (Tab::Things, "His things"), (Tab::Presents, "Presents")];

/// What a fuss was, so he answers in kind.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Fuss {
    Stroked,
    Given,
    /// You gave him a colour: he munches it.
    Fed,
}

/// What the panel, the commands and the window share.
pub struct Shared {
    pub pet: RefCell<PetState>,
    count: RefCell<DayCount>,
    pub tab: Cell<Tab>,
    fuss: Cell<Option<(Instant, Fuss)>>,
    tz: TimeZone,
    /// A command wants the house opened (the window does it: it holds the dock).
    pub open_house: Cell<bool>,
    /// His house is open as a window of its own, so the docked panel leaves him to it: there is one of him.
    pub window_open: Cell<bool>,
    /// A command wants him to show a trick: Some(None) is whichever he fancies, Some(Some(t)) is that one.
    pub trick_req: Cell<Option<Option<Trick>>>,
    /// A command wants this frame given to him.
    pub give: Cell<bool>,
    pub pat: Cell<bool>,
    /// A command wants him given the colour you are drawing with.
    pub feed_now: Cell<bool>,
    /// A command wants the colour you are drawing with tossed into his room, or his ball thrown to him.
    pub toss_now: Cell<bool>,
    pub throw_now: Cell<bool>,
    /// What he's saying under him, in his voice.
    pub said: RefCell<String>,
    /// The last time anything changed in the drawing. None until something has.
    last_edit: Cell<Option<Instant>>,
    /// When you last saved: he's proud of you for a few seconds.
    finished_at: Cell<Option<Instant>>,
    /// The last thing that happened on the canvas, for what he does next.
    pulse: RefCell<Option<CanvasPulse>>,
    /// Undos in the last few seconds: a run of them says it isn't going well.
    undo_burst: RefCell<UndoBurst>,
    /// Strokes in the last few seconds, for how fast you are drawing.
    strokes: RefCell<UndoBurst>,
    /// Counted up each time you fuss him or save, so the brain answers each one once.
    fuss_n: Cell<u64>,
    finished_n: Cell<u64>,
    /// True once you have drawn in the document that is open. Opening a file or a template starts it at false, so only work you made counts.
    edited_by_you: Cell<bool>,
    /// What of yours is in his room: your drawings on his wall and your newest sprite on his floor (`made.rs`).
    made: RefCell<Vec<Made>>,
    playing: Cell<bool>,
    choices: RefCell<Option<Choices>>,
    next_look: Cell<Instant>,
    made_n: Cell<u32>,
    /// A present to open as a drawing of your own (the window does it: it holds the files).
    pub open_doc: RefCell<Option<String>>,
    returned: Cell<bool>,
    greet_until: Cell<Option<Instant>>,
    hello: Cell<bool>,
    /// Where he's been found asleep, when it's somewhere new. Only for this run: it wakes when you give him a scratch.
    pub nap: Cell<Option<Spot>>,
    /// The desk lamp as you have left it, for this run: None is left to the time of day (on once it is dark).
    pub lamp: Cell<Option<bool>>,
    /// A command wants the lamp flipped. The room knows whether it is on, so it does the flipping.
    pub lamp_flip: Cell<bool>,
    /// What he said lately, so he doesn't say the same thing twice running, and when each kind of remark was last made.
    recent: RefCell<voice::Recent>,
    cool: RefCell<voice::Cooldowns>,
    started: Instant,
    /// The doodle he is drawing with you, and how the last one came out (`doodle_together.rs`).
    pub doodle: RefCell<Option<doodle_together::Session>>,
    pub doodle_out: RefCell<Option<doodle_together::Outcome>>,
    /// A command wants a doodle begun, or the one under way finished.
    pub doodle_req: Cell<bool>,
    doodle_last: Cell<Option<usize>>,
    /// He finished a doodle and the room sets off a few sparkles.
    pub doodle_burst: Cell<bool>,
    /// The focus sprint under way, a command asking for one (Some(Some(minutes)) starts, Some(None) stops) and that one running out.
    pub focus: Cell<Option<focus::Sprint>>,
    pub focus_req: Cell<Option<Option<u32>>>,
    pub focus_done: Cell<bool>,
    /// A command wants the list of room items shown, or his paper plane launched.
    pub items_req: Cell<bool>,
    pub plane_req: Cell<bool>,
    /// A command wants the doodles hung on his wall.
    pub hang_req: Cell<bool>,
    props_check: Cell<Instant>,
    undo_said: Cell<bool>,
    /// He got a colour he loves: the room sets off a little burst of sparkles.
    pub fav_burst: Cell<bool>,
    rng: RefCell<Box<dyn FnMut() -> f64>>,
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("quill-pet.json"))
}

fn read() -> PetState {
    file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn now_ms() -> f64 {
    crate::app::files::disk::now_ms()
}

impl Shared {
    pub fn new() -> Rc<Shared> {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ (d.as_secs() as u32)).unwrap_or(7);
        // `FRAMELING_PET_SEED` fixes his dice, so a clip can be taken again and show the same day.
        let seed = std::env::var("FRAMELING_PET_SEED").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(seed);
        Rc::new(Shared {
            pet: RefCell::new(read()),
            count: RefCell::default(),
            tab: Cell::new(Tab::Room),
            fuss: Cell::new(None),
            tz: TimeZone::system(),
            open_house: Cell::new(false),
            window_open: Cell::new(false),
            trick_req: Cell::new(None),
            give: Cell::new(false),
            pat: Cell::new(false),
            feed_now: Cell::new(false),
            toss_now: Cell::new(false),
            throw_now: Cell::new(false),
            said: RefCell::new(lines("pet.hello", &[]).into_iter().next().unwrap_or_default()),
            last_edit: Cell::new(None),
            finished_at: Cell::new(None),
            pulse: RefCell::new(None),
            undo_burst: RefCell::new(UndoBurst::default()),
            strokes: RefCell::new(UndoBurst::default()),
            fuss_n: Cell::new(0),
            finished_n: Cell::new(0),
            edited_by_you: Cell::new(false),
            made: RefCell::new(made::load()),
            playing: Cell::new(false),
            choices: RefCell::new(None),
            next_look: Cell::new(Instant::now() + std::time::Duration::from_millis(gifts::look_up_ms() as u64)),
            made_n: Cell::new(0),
            open_doc: RefCell::new(None),
            returned: Cell::new(false),
            greet_until: Cell::new(None),
            hello: Cell::new(false),
            nap: Cell::new(None),
            lamp: Cell::new(None),
            lamp_flip: Cell::new(false),
            recent: RefCell::default(),
            cool: RefCell::default(),
            started: Instant::now(),
            doodle: RefCell::new(None),
            doodle_out: RefCell::new(None),
            doodle_req: Cell::new(false),
            doodle_last: Cell::new(None),
            doodle_burst: Cell::new(false),
            focus: Cell::new(None),
            focus_req: Cell::new(None),
            focus_done: Cell::new(false),
            items_req: Cell::new(false),
            plane_req: Cell::new(false),
            hang_req: Cell::new(false),
            props_check: Cell::new(Instant::now() - std::time::Duration::from_secs(10)),
            undo_said: Cell::new(false),
            fav_burst: Cell::new(false),
            rng: RefCell::new(Box::new(potter::seeded(seed))),
        })
    }

    /// One random number, 0 up to 1.
    pub fn random(&self) -> f64 {
        (self.rng.borrow_mut())()
    }

    /// One of a set of his lines, picked by the dice.
    pub fn pick_line(&self, id: &str, vars: &[(&str, &str)]) -> String {
        let all = lines(id, vars);
        if all.is_empty() {
            return String::new();
        }
        let roll = self.random();
        self.recent.borrow_mut().pick(&all, roll)
    }

    // ---------------------------------------------------------------- what kind of Quill he is

    /// What he has grown into so far.
    pub fn personality(&self) -> Personality {
        self.pet.borrow().personality.clone()
    }

    /// Whether he keeps growing from how you draw and play. On unless you have asked him to stay just as he is.
    pub fn learns(&self) -> bool {
        !self.choices.borrow().as_ref().is_some_and(|c| c.current_choice(PERSONALITY_CHOICE).as_deref() == Some("still"))
    }

    /// One more of a habit of yours. Gives back whether it counted: only some do (see `personality::note`).
    pub fn learn(&self, h: Habit) -> bool {
        if !self.learns() {
            return false;
        }
        let mut next = self.pet.borrow().clone();
        let counted = model::learn(&mut next, &mut self.count.borrow_mut(), h);
        if counted && next != *self.pet.borrow() {
            *self.pet.borrow_mut() = next;
            self.save();
        }
        counted
    }

    /// A moment he'll remember. A second of the same kind takes the place of the first (the first drawing stays the first).
    pub fn remember(&self, kind: MemoryKind, label: &str) {
        if !self.learns() {
            return;
        }
        let now = now_ms();
        let next = memory::remember(&self.pet.borrow().memories, MemoryEntry { kind, label: label.to_string(), date_ms: now });
        if next != self.pet.borrow().memories {
            self.pet.borrow_mut().memories = next;
            self.save();
        }
    }

    /// He played with a toy, so he comes to have a favourite.
    pub fn toy_played(&self, id: &str) {
        if !self.learns() || id.is_empty() {
            return;
        }
        let mut pet = self.pet.borrow_mut();
        let n = pet.personality.toy_plays.entry(id.to_string()).or_insert(0);
        *n = n.saturating_add(1);
        // He keeps his top few, so the list stays small however many sprites you've had.
        if pet.personality.toy_plays.len() > 12 {
            let weakest = pet.personality.toy_plays.iter().min_by_key(|(_, n)| **n).map(|(k, _)| k.clone());
            if let Some(k) = weakest {
                pet.personality.toy_plays.remove(&k);
            }
        }
        drop(pet);
        self.save();
    }

    /// The hour where you are, 0 up to 24.
    fn hour(&self) -> f32 {
        panel::hour_now(self)
    }

    /// You drew a stroke: what kind of drawing it is, how you are going about it, and the late hour, all nudge him a little.
    fn drew_like_you(&self, layer_kind: &str) {
        let hour = self.hour();
        let late = !(5.0..23.0).contains(&hour);
        if (hour >= 23.0 || hour < 4.0) && self.learns() {
            let today = day_key(now_ms(), &self.tz);
            let had = self.pet.borrow().memories.iter().any(|m| m.kind == MemoryKind::LateNight && day_key(m.date_ms, &self.tz) == today);
            if !had {
                self.remember(MemoryKind::LateNight, "");
            }
        }
        if props::is_evening(hour) {
            self.milestone(|m| !std::mem::replace(&mut m.evening, true));
        }
        let habit = match layer_kind {
            "vector" => Habit::Vector,
            "pixel" | "tile" => Habit::Pixel,
            _ => return,
        };
        // Only some strokes count; for one that does, how was it drawn?
        if !self.learn(habit) {
            return;
        }
        let tempo = self.stroke_tempo();
        if late {
            self.learn(Habit::Night);
        } else if tempo >= 5 {
            self.learn(Habit::Brisk);
        } else if tempo <= 2 {
            self.learn(Habit::Calm);
        }
        if self.since_fuss() > 600_000.0 {
            self.learn(Habit::Alone);
        }
    }

    fn secs(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// A word about the weather or the dark outside, now and then, when he looks out of his window.
    pub fn sky_remark(&self, raining: bool, night: bool) -> bool {
        let (key, id, gap) = if raining {
            ("rain", "pet.sky.rain", 420.0)
        } else if night {
            ("night", "pet.sky.night", 600.0)
        } else {
            return false;
        };
        if !self.cool.borrow_mut().ready(key, self.secs(), gap) {
            return false;
        }
        *self.said.borrow_mut() = self.pick_line(id, &[]);
        true
    }

    /// In a calm moment, now and then, he says something of his own: a moment he remembers, or what he is like. Never twice close together.
    pub fn calm_remark(&self) -> bool {
        let roll = self.random();
        if roll < 0.3 {
            let (pet, now) = (self.pet.borrow().clone(), now_ms());
            let Some(m) = memory::recallable(&pet.memories, now, &self.tz, self.random()) else { return false };
            if !self.cool.borrow_mut().ready("recall", self.secs(), 900.0) {
                return false;
            }
            *self.said.borrow_mut() = self.pick_line("pet.memory.recall", &[("what", &memory::phrase(m)), ("when", &memory::when(m, now, &self.tz))]);
            true
        } else if roll < 0.6 {
            let Some(f) = self.personality().flavour() else { return false };
            if !self.cool.borrow_mut().ready("flavour", self.secs(), 420.0) {
                return false;
            }
            *self.said.borrow_mut() = self.pick_line(f.line_id(), &[]);
            true
        } else {
            false
        }
    }

    /// A colour he loves: sparkles, and he says so.
    fn adores(&self, colour: &str) -> bool {
        let p = self.personality();
        if !p.likes(colour) {
            return false;
        }
        let word = p.favourite_word().unwrap_or("favourite");
        *self.said.borrow_mut() = self.pick_line("pet.fav.colour", &[("colour", word)]);
        self.fav_burst.set(true);
        true
    }

    /// A gentle word when a drawing isn't going well, never advice, and never twice close together. Gives back whether he said it.
    pub fn comfort(&self) -> bool {
        if !self.cool.borrow_mut().ready("comfort", self.secs(), 240.0) {
            return false;
        }
        *self.said.borrow_mut() = self.pick_line("pet.undo.comfort", &[]);
        true
    }

    /// Called as the room is looked after: the moment a run of Undos begins, he says something kind. Works even while he is at his desk
    /// drawing along, which is when you'd most want it.
    pub fn undo_comfort(&self) -> bool {
        let now = self.undo_struggling();
        let was = self.undo_said.replace(now);
        now && !was && self.comfort()
    }

    fn save(&self) {
        if let (Some(p), Ok(text)) = (file(), serde_json::to_string(&*self.pet.borrow())) {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Off the frame: Quill is told about every stroke, and the disk takes its time to say it has the file.
            crate::app::files::disk::write_atomic_later(p, text.into_bytes());
        }
    }

    /// Something happened that he'd care about. Returns the points it was worth.
    pub fn tell(&self, ev: PetEvent) -> f64 {
        let mut a = apply(&self.pet.borrow(), &self.count.borrow(), &ev, now_ms(), &self.tz);
        if !self.learns() {
            // Asked to stay just as he is: what he'd have learned from this is let go.
            let old = self.pet.borrow();
            a.pet.personality = old.personality.clone();
            a.pet.memories = old.memories.clone();
        }
        let gained = a.gained;
        let changed = a.pet != *self.pet.borrow();
        *self.pet.borrow_mut() = a.pet;
        *self.count.borrow_mut() = a.count;
        if changed {
            self.save();
        }
        gained
    }

    pub fn note_fuss(&self, f: Fuss) {
        self.fuss.set(Some((Instant::now(), f)));
        self.fuss_n.set(self.fuss_n.get() + 1);
    }

    fn since_fuss(&self) -> f64 {
        self.fuss.get().map_or(f64::INFINITY, |(t, _)| t.elapsed().as_secs_f64() * 1000.0)
    }

    /// Something in the drawing changed: he won't make you a present while you're at it.
    pub fn edited(&self) {
        self.last_edit.set(Some(Instant::now()));
    }

    /// Milliseconds since the drawing last changed. Infinite when it hasn't, this run.
    pub fn since_edit(&self) -> f64 {
        self.last_edit.get().map_or(f64::INFINITY, |t| t.elapsed().as_secs_f64() * 1000.0)
    }

    /// Milliseconds since you last saved. Infinite when you haven't, this run.
    pub fn since_finished(&self) -> f64 {
        self.finished_at.get().map_or(f64::INFINITY, |t| t.elapsed().as_secs_f64() * 1000.0)
    }

    /// The last thing that happened on the canvas, if anything has.
    pub fn pulse(&self) -> Option<CanvasPulse> {
        self.pulse.borrow().clone()
    }

    /// Four or more Undos in the last eight seconds.
    pub fn undo_struggling(&self) -> bool {
        self.undo_burst.borrow_mut().struggling(now_ms())
    }

    /// True once you have drawn in the document that is open.
    pub fn edited_by_you(&self) -> bool {
        self.edited_by_you.get()
    }

    /// Strokes in the last eight seconds: how brisk your drawing is.
    pub fn stroke_tempo(&self) -> u32 {
        self.strokes.borrow_mut().count(now_ms()) as u32
    }

    /// The last scratch, colour or drawing you gave him, for the brain: what it was, which one it was, and how long ago.
    pub fn fuss_seen(&self) -> Option<objects::FussSeen> {
        self.fuss.get().map(|(t, kind)| objects::FussSeen { kind, serial: self.fuss_n.get(), age_ms: t.elapsed().as_secs_f64() * 1000.0 })
    }

    /// The last save or export, for the brain: which one it was, and how long ago.
    pub fn finished_seen(&self) -> Option<(u64, f64)> {
        self.finished_at.get().map(|t| (self.finished_n.get(), t.elapsed().as_secs_f64() * 1000.0))
    }

    /// Whether he keeps you company at his desk while you draw. On unless you've asked him to leave you to it.
    pub fn coworks(&self) -> bool {
        !self.choices.borrow().as_ref().is_some_and(|c| c.current_choice(gifts::COWORK_CHOICE).as_deref() == Some("quiet"))
    }

    /// Whether the sky outside his window is the real one (its weather and who drops by). On unless you have asked for a plain clear one.
    pub fn sky_live(&self) -> bool {
        !self.choices.borrow().as_ref().is_some_and(|c| c.current_choice(WEATHER_CHOICE).as_deref() == Some("clear"))
    }

    /// Whether his room makes its soft sounds (as well as Sounds being on in Preferences). On unless you have asked him to be quiet.
    pub fn makes_sounds(&self) -> bool {
        !self.choices.borrow().as_ref().is_some_and(|c| c.current_choice(SOUNDS_CHOICE).as_deref() == Some("no"))
    }

    /// What the canvas did this frame (`signals.rs`): he notices it, and tastes the colour you drew with. `layer_kind` is the kind of the
    /// layer you're on.
    pub fn canvas(&self, step: &Step, colour: &str, layer_kind: &str) {
        if step.opened {
            // Opening a document (or a template) is not you drawing, so he doesn't count it or take its colour.
            self.edited_by_you.set(false);
        }
        if step.edited {
            self.edited();
            self.edited_by_you.set(true);
            let kind = if step.undid { PulseKind::Undo } else { PulseKind::Stroke };
            *self.pulse.borrow_mut() = Some(CanvasPulse { at: Instant::now(), kind, layer_kind: layer_kind.to_string() });
            if step.undid {
                self.undo_burst.borrow_mut().note(now_ms());
            } else {
                self.strokes.borrow_mut().note(now_ms());
            }
            if step.drew {
                self.tell(PetEvent::Drew);
                self.drew_like_you(layer_kind);
            }
            // The colour goes in his quills. Worth no closeness: that would be paying you to change colour. Only a colour he hasn't
            // just tasted is told, so a long stroke isn't a long list of nothing.
            let new = !colour.is_empty() && !self.pet.borrow().colours.last().is_some_and(|c| c.eq_ignore_ascii_case(colour));
            if new {
                self.tell(PetEvent::Noticed(colour.to_string()));
            }
        }
        if step.played {
            self.tell(PetEvent::Played);
        }
    }

    /// A save worked: he's proud of you for a few seconds, and the picture goes in his room when it is yours. Returns true when it did.
    pub fn saved(&self, pic: Option<MadePic>, layer_kind: &str) -> bool {
        self.finished_at.set(Some(Instant::now()));
        self.finished_n.set(self.finished_n.get() + 1);
        *self.pulse.borrow_mut() = Some(CanvasPulse { at: Instant::now(), kind: PulseKind::Save, layer_kind: layer_kind.to_string() });
        if self.edited_by_you.get() {
            self.tell(PetEvent::Finished);
            self.remember(MemoryKind::FirstDrawing, "");
        }
        let Some(pic) = pic else { return false };
        // Kept even with Quill hidden, so he has it when he comes back. Not kept when you've switched this off, or didn't draw in it.
        if self.yours_off() || !self.edited_by_you.get() {
            return false;
        }
        self.keep_made(Made { id: if pic.id.is_empty() { format!("m{:x}", now_ms() as u64) } else { pic.id }, name: pic.name, kind: pic.kind, picture: format!("data:image/png;base64,{}", crate::app::files::b64::encode(&pic.png)), made_at: now_ms() });
        true
    }

    /// An export worked: he's proud of you for a few seconds, the same as for a save.
    pub fn exported(&self, layer_kind: &str) {
        self.finished_at.set(Some(Instant::now()));
        self.finished_n.set(self.finished_n.get() + 1);
        *self.pulse.borrow_mut() = Some(CanvasPulse { at: Instant::now(), kind: PulseKind::Export, layer_kind: layer_kind.to_string() });
        if self.edited_by_you.get() {
            self.tell(PetEvent::Finished);
            self.remember(MemoryKind::BigExport, "");
            self.milestone(|m| !std::mem::replace(&mut m.exported, true));
        }
    }

    /// Puts one of yours in his room, and keeps it.
    pub fn keep_made(&self, item: Made) {
        let next = made::add(&self.made.borrow(), item);
        made::save(&next);
        *self.made.borrow_mut() = next;
    }

    /// You switched showing your work off.
    pub fn yours_off(&self) -> bool {
        self.choices.borrow().as_ref().is_some_and(|c| c.current_choice(YOURS_CHOICE).as_deref() == Some("hide"))
    }

    /// What is in his room right now: your newest drawings for the wall, and your newest sprite for the floor. Nothing at all until you
    /// have made something, and nothing again if you switch it off.
    pub fn yours(&self) -> (Vec<Made>, Option<Made>) {
        if self.yours_off() {
            return (Vec::new(), None);
        }
        let all = self.made.borrow();
        (made::wall_of(&all).into_iter().cloned().collect(), made::toy_of(&all).cloned())
    }

    /// You give him a colour: it goes in his quills, and he munches it.
    pub fn feed(&self, colour: &str) {
        self.tell(PetEvent::Fed(colour.to_string()));
        self.note_fuss(Fuss::Fed);
        self.wake_nap();
        if !self.adores(colour) {
            *self.said.borrow_mut() = self.pick_line("pet.fed", &[]);
        }
    }

    /// He caught the colour you tossed. A new one goes in his pencils like any other he's given; one he already has is just a treat.
    pub fn treat_eaten(&self, colour: &str) {
        let has = self.pet.borrow().colours.iter().any(|c| c.eq_ignore_ascii_case(colour));
        if has {
            self.note_fuss(Fuss::Fed);
            self.wake_nap();
            if !self.adores(colour) {
                *self.said.borrow_mut() = self.pick_line("pet.treat.again", &[]);
            }
        } else {
            self.feed(colour);
        }
    }

    /// A game of fetch kept going this many times. Remembers the best, and says whether this beat it (and was worth a mention).
    pub fn note_rally(&self, n: u32) -> bool {
        // A game starting is a game of fetch, and that is what he learns from.
        if n == 1 {
            self.learn(Habit::Fetch);
        }
        let best = self.pet.borrow().best_rally;
        if n <= best {
            return false;
        }
        self.pet.borrow_mut().best_rally = n;
        self.save();
        if n >= 3 {
            self.remember(MemoryKind::BestRally, &n.to_string());
            *self.said.borrow_mut() = self.pick_line("pet.rally.best", &[]);
        }
        n >= 3
    }

    pub fn let_go(&self, id: &str) {
        let next = let_go(&self.pet.borrow(), id);
        *self.pet.borrow_mut() = next;
        self.save();
    }

    pub fn let_go_present(&self, id: &str) {
        let next = let_go_of_present(&self.pet.borrow(), id);
        *self.pet.borrow_mut() = next;
        self.save();
    }

    pub fn open_present_mark(&self, id: &str) {
        let next = open_present(&self.pet.borrow(), id);
        if next != *self.pet.borrow() {
            *self.pet.borrow_mut() = next;
            self.save();
        }
    }

    /// The first time today counts as a visit.
    pub fn visit(&self) {
        let today = day_key(now_ms(), &self.tz);
        if self.pet.borrow().last_day != today {
            self.tell(PetEvent::Visited);
        }
    }

    // ---------------------------------------------------------------- coming back to his house

    /// Whole days since he last saw you, by the day it fell on. 0 the first time you meet.
    pub fn days_away(&self, at: f64) -> f64 {
        let last = self.pet.borrow().last_day.clone();
        let mut it = last.split('-').map(|x| x.parse::<i32>().ok());
        let (Some(Some(y)), Some(Some(m)), Some(Some(d))) = (it.next(), it.next(), it.next()) else { return 0.0 };
        let Ok(date) = jiff::civil::Date::new(y as i16, m as i8, d as i8) else { return 0.0 };
        let Ok(z) = date.to_zoned(self.tz.clone()) else { return 0.0 };
        days_between(z.timestamp().as_millisecond() as f64, at, &self.tz)
    }

    /// Runs once as the pet starts, before he notes you've arrived, so it can see that the day is new. It works out whether there's news.
    /// The length of the break is read here once, handed to `come_back` to choose how many nice things he did, and let go: it is never
    /// stored, never returned and never worded.
    pub fn settle_in(&self, at: f64, choices: &Choices) {
        let gap = self.days_away(at);
        if gap < 1.0 {
            return;
        }
        self.returned.set(true);
        // The pet can switch this off. Then you still get the hello, and no news.
        if choices.current_choice(LATELY_CHOICE).as_deref() == Some("no") {
            return;
        }
        let pet = self.pet.borrow().clone();
        let next = away::come_back(&pet, gap, &day_key(at, &self.tz), &mut || self.random());
        if next == pet {
            return;
        }
        if let Some(l) = away::read_lately(next.lately.as_ref()) {
            if let Some(away::Happening::Slept { spot, .. }) = l.did.iter().find(|h| matches!(h, away::Happening::Slept { .. })) {
                self.nap.set(Some(*spot));
            }
        }
        *self.pet.borrow_mut() = next;
        self.save();
    }

    /// True when the room should say hello: you came back.
    pub fn came_back(&self) -> bool {
        self.returned.get()
    }

    /// Says hello once per run.
    pub fn claim_hello(&self) -> bool {
        if self.hello.get() || !self.came_back() {
            return false;
        }
        self.hello.set(true);
        *self.said.borrow_mut() = lines("pet.hello.again", &[]).into_iter().next().unwrap_or_default();
        true
    }

    /// True for a few seconds after the room first opens on a return, for the wave.
    pub fn greeting(&self) -> bool {
        if !self.came_back() {
            return false;
        }
        let until = match self.greet_until.get() {
            Some(t) => t,
            None => {
                let t = Instant::now() + std::time::Duration::from_millis(GREET_MS as u64);
                self.greet_until.set(Some(t));
                t
            }
        };
        Instant::now() < until
    }

    /// Wakes him from wherever he fell asleep.
    pub fn wake_nap(&self) {
        self.nap.set(None);
    }

    /// He has learned something since you last looked: he says so, and it is marked as told, so it's news only once. Gives back the one he
    /// shows off. Nothing here ever says how long you were gone, only that he has a new trick.
    pub fn announce_tricks(&self) -> Option<Trick> {
        let (next, newest) = tricks::announce(&self.pet.borrow())?;
        *self.pet.borrow_mut() = next;
        self.save();
        *self.said.borrow_mut() = self.pick_line("pet.trick.learned", &[("name", newest.name())]);
        Some(newest)
    }

    /// Remembers that the news has been looked at.
    pub fn note_lately_seen(&self) {
        let next = away::mark_lately_seen(&self.pet.borrow());
        if next != *self.pet.borrow() {
            *self.pet.borrow_mut() = next;
            self.save();
        }
    }

    pub fn today(&self) -> String {
        day_key(now_ms(), &self.tz)
    }

    pub fn tz(&self) -> &TimeZone {
        &self.tz
    }
}

// ---------------------------------------------------------------- what is in his room, and what you do together

impl Shared {
    /// Something you did together that earns a prop. `f` turns it on and says whether it was news.
    fn milestone(&self, f: impl FnOnce(&mut props::Milestones) -> bool) {
        let mut m = self.pet.borrow().milestones.clone();
        if f(&mut m) {
            self.pet.borrow_mut().milestones = m;
            self.save();
        }
    }

    /// Brings what he has earned up to date, at most every couple of seconds, and gives back what is new. The first time, a Quill who
    /// has been here before keeps the desk lamp he already had.
    pub fn sync_props(&self, force: bool) -> Vec<PropId> {
        if !force && self.props_check.get().elapsed().as_secs_f32() < 2.0 {
            return Vec::new();
        }
        self.props_check.set(Instant::now());
        {
            let pet = self.pet.borrow();
            if pet.earned_props.is_empty() && !pet.milestones.had_lamp && pet.met_at > 0.0 && day_key(pet.met_at, &self.tz) != day_key(now_ms(), &self.tz) {
                drop(pet);
                self.milestone(|m| !std::mem::replace(&mut m.had_lamp, true));
            }
        }
        let stats = props::MadeStats { drawings: self.made.borrow().iter().filter(|m| m.kind == made::MadeKind::Drawing).count() };
        let s = props::sync(&self.pet.borrow(), &stats);
        if s.pet != *self.pet.borrow() {
            *self.pet.borrow_mut() = s.pet;
            self.save();
        }
        s.fresh
    }

    /// The props out in his room right now.
    pub fn placed_props(&self) -> Vec<PropId> {
        let pet = self.pet.borrow();
        let mut out = vec![PropId::EraserBall];
        out.extend(pet.placed_props.iter().copied().filter(|p| *p != PropId::EraserBall));
        out
    }

    /// Puts one of his props out, or away.
    pub fn toggle_prop(&self, p: PropId) {
        let next = props::toggle(&self.pet.borrow(), p);
        if next != *self.pet.borrow() {
            *self.pet.borrow_mut() = next;
            self.save();
        }
    }

    /// He is working beside you (a doodle or a focus sprint), so he stays at his desk.
    pub fn working(&self) -> bool {
        self.doodle.borrow().is_some() || self.focus.get().is_some()
    }

    // ---- doodle together

    /// Starts a doodle: two words, and he sits down to draw them.
    pub fn start_doodle(&self) {
        if self.doodle.borrow().is_some() {
            return;
        }
        *self.doodle_out.borrow_mut() = None;
        let (r, a) = doodle_recipes::pick_prompt(self.random(), self.random(), self.doodle_last.get());
        self.doodle_last.set(Some(r));
        let seed = (self.random() * 4_294_967_295.0) as u32;
        let len = doodle_together::pick_length(self.random());
        let session = doodle_together::Session::new(r, a, seed, len, &self.pet.borrow().colours);
        let prompt = session.prompt();
        *self.doodle.borrow_mut() = Some(session);
        self.wake_nap();
        *self.said.borrow_mut() = self.pick_line("pet.doodle.start", &[("prompt", &prompt)]);
    }

    /// Ends the doodle, at the time or when you press Done. `store` is where your canvas is, for the other half of the card.
    pub fn finish_doodle(&self, store: Option<&Store>) -> bool {
        let Some(s) = self.doodle.borrow_mut().take() else { return false };
        let prompt = s.prompt();
        let at = now_ms();
        let drew = self.edited_by_you() && self.last_edit.get().is_some_and(|t| t > s.started);
        let mine = store.filter(|_| drew).and_then(|st| {
            let doc = st.root_doc().into_owned();
            let png = crate::app::files::saver::preview_png(&doc, &st.blobs, st.ui().frame, &[96.0], 30_000)?;
            Some(format!("data:image/png;base64,{}", crate::app::files::b64::encode(&png)))
        });
        let Some(his) = doodle_together::picture(&s.lines, &s.pencils, &prompt, 120.0) else { return false };
        let out = doodle_together::Outcome { prompt: prompt.clone(), at, his, mine };
        let (kind, label) = doodle_together::memory_of(&out);
        *self.doodle_out.borrow_mut() = Some(out);
        self.remember(kind, &label);
        self.tell(PetEvent::Doodled);
        self.doodle_burst.set(true);
        *self.said.borrow_mut() = self.pick_line("pet.doodle.done", &[("prompt", &prompt)]);
        true
    }

    /// Hangs his doodle, and yours when there is one, on his wall.
    pub fn hang_doodle(&self) -> bool {
        let Some(out) = self.doodle_out.borrow_mut().take() else { return false };
        for m in doodle_together::for_the_wall(&out) {
            self.keep_made(m);
        }
        *self.said.borrow_mut() = self.pick_line("pet.doodle.hang", &[]);
        true
    }

    // ---- a focus sprint

    pub fn start_focus(&self, mins: u32) {
        self.focus.set(Some(focus::Sprint::start(mins)));
        self.focus_done.set(false);
        self.wake_nap();
        *self.said.borrow_mut() = self.pick_line("pet.focus.start", &[]);
    }

    pub fn stop_focus(&self) {
        if self.focus.take().is_some() {
            *self.said.borrow_mut() = self.pick_line("pet.focus.stop", &[]);
        }
    }

    /// The sprint has run out: he is pleased, and the room does the stretch and the trick.
    pub fn focus_finished(&self) -> bool {
        if self.focus.get().is_some_and(|s| s.over()) {
            self.focus.set(None);
            self.focus_done.set(true);
            *self.said.borrow_mut() = self.pick_line("pet.focus.done", &[]);
            return true;
        }
        false
    }
}

/// The shapes on the frame you're on, from the vector layers you can see. Pixel, tile and bones layers aren't something he can hold a
/// crayon to, so they're left out, and if nothing is left he keeps the picture alone.
pub fn source_of(doc: &Value, frame: f64, budget: usize) -> Option<Value> {
    let mut shapes: Vec<Value> = Vec::new();
    for layer in list(doc, "layers") {
        if s_or_empty(layer, "kind") != "vector" || layer.get("visible") == Some(&Value::Bool(false)) || fl_doc::jv::truthy(layer.get("reference")) || fl_doc::jv::truthy(layer.get("rig")) {
            continue;
        }
        let Some(i) = fl_doc::doc::cel_at(layer, frame) else { continue };
        let did = s_or_empty(&list(layer, "cels")[i], "drawingId");
        if let Some(d) = doc.get("drawings").and_then(|d| d.get(did)).filter(|d| s_or_empty(d, "kind") == "vector") {
            shapes.extend(list(d, "shapes").iter().cloned());
        }
    }
    if shapes.is_empty() {
        return None;
    }
    if serde_json::to_string(&shapes).ok()?.len() > budget {
        return None;
    }
    Some(json!({"width": f(doc, "width"), "height": f(doc, "height"), "background": doc.get("background").cloned().unwrap_or(Value::Null), "shapes": shapes}))
}

/// A small picture of the frame you're on, ready to be given. None when it can't be drawn.
pub fn thing_from_now(store: &Store, at: f64) -> Option<PetThing> {
    let doc = store.root_doc().into_owned();
    let png = crate::app::files::saver::preview_png(&doc, &store.blobs, store.ui().frame, &[THING_SIZE], 30_000)?;
    let picture = format!("data:image/png;base64,{}", crate::app::files::b64::encode(&png));
    let name = fl_doc::notes::board_of(&doc).and_then(|b| list(&doc, "artboards").iter().find(|a| s_or_empty(a, "id") == b).map(|a| s_or_empty(a, "name").to_string())).filter(|n| !n.is_empty()).or_else(|| Some(s_or_empty(&doc, "name").to_string()).filter(|n| !n.is_empty())).unwrap_or_else(|| "A drawing".into());
    let id = format!("t{:x}", at as u64);
    Some(PetThing { id, name, picture, given_at: at, source: source_of(&doc, store.ui().frame, SOURCE_BUDGET) })
}

/// The commands, and what they ask of the window.
pub fn register(table: &mut CommandTable, shared: &Rc<Shared>, show_quill: Rc<dyn Fn() -> bool>, choices: &Choices, asks: &Queue) {
    *shared.choices.borrow_mut() = Some(choices.clone());
    for (id, tab) in [("quillPet.open", Tab::Room), ("quillPet.things", Tab::Things), ("quillPet.presents", Tab::Presents), ("quillPet.lately", Tab::Room)] {
        let s = shared.clone();
        table.register(
            id,
            Handler::new(move || {
                s.tab.set(tab);
                s.open_house.set(true);
            }),
        );
    }
    // Not tied to Show Quill: with him switched off the window opens and says so, which tells you more than a command that does nothing.
    let s = shared.clone();
    table.register(
        "quillPet.trick",
        Handler::new(move || {
            s.trick_req.set(Some(None));
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        }),
    );
    let (s, on) = (shared.clone(), show_quill.clone());
    table.register("quillPet.pat", Handler::new(move || s.pat.set(true)).enabled(move || on()));
    let show_quill2 = show_quill.clone();
    let show_quill3 = show_quill.clone();
    let (s, on) = (shared.clone(), show_quill);
    table.register("quillPet.give", Handler::new(move || s.give.set(true)).enabled(move || on()));
    let (s, on) = (shared.clone(), show_quill2);
    table.register("quillPet.feed", Handler::new(move || s.feed_now.set(true)).enabled(move || on()));
    // Tossing him a colour and throwing his ball are for when you'd rather not use the pointer. Both open his house so you can see it.
    let s = shared.clone();
    table.register(
        "quillPet.toss",
        Handler::new(move || {
            s.toss_now.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        }),
    );
    let s = shared.clone();
    table.register(
        "quillPet.throw",
        Handler::new(move || {
            s.throw_now.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        }),
    );
    let (s, ch, asks2) = (shared.clone(), choices.clone(), asks.clone());
    table.register(
        "quillPet.coWork",
        Handler::new(move || {
            let leaving = ch.current_choice(COWORK_CHOICE).as_deref() != Some("quiet");
            ch.set_choice(COWORK_CHOICE, Some(if leaving { "quiet" } else { "join" }));
            asks2.toast(if leaving { "Quill will leave you to it while you draw. He still has his own day." } else { "Quill will draw along with you at his desk." }, ToastOpts { duration_ms: Some(3000), ..Default::default() });
            if !leaving {
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }
        }),
    );
    let (s, ch, asks2) = (shared.clone(), choices.clone(), asks.clone());
    table.register(
        "quillPet.sounds",
        Handler::new(move || {
            let quiet = ch.current_choice(SOUNDS_CHOICE).as_deref() != Some("no");
            ch.set_choice(SOUNDS_CHOICE, Some(if quiet { "no" } else { "yes" }));
            asks2.toast(if quiet { "Quill's room is quiet now. No purrs, hops or chirps." } else { "Quill's room has its soft sounds back. They follow the Sounds switch in Preferences." }, ToastOpts { duration_ms: Some(3200), ..Default::default() });
            if !quiet {
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }
        }),
    );
    let (s, ch, asks2) = (shared.clone(), choices.clone(), asks.clone());
    table.register(
        "quillPet.weather",
        Handler::new(move || {
            let live = ch.current_choice(WEATHER_CHOICE).as_deref() != Some("clear");
            ch.set_choice(WEATHER_CHOICE, Some(if live { "clear" } else { "live" }));
            asks2.toast(if live { "Quill's window is a plain clear sky now, with nobody dropping by." } else { "Quill's window shows the real sky again, with its weather and visitors." }, ToastOpts { duration_ms: Some(3200), ..Default::default() });
            if !live {
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }
        }),
    );
    let (s, ch, asks2) = (shared.clone(), choices.clone(), asks.clone());
    table.register(
        "quillPet.personality",
        Handler::new(move || {
            let growing = ch.current_choice(PERSONALITY_CHOICE).as_deref() != Some("still");
            ch.set_choice(PERSONALITY_CHOICE, Some(if growing { "still" } else { "grow" }));
            asks2.toast(if growing { "Quill will stay just as he is now." } else { "Quill will keep growing into his own kind of Quill." }, ToastOpts { duration_ms: Some(3000), ..Default::default() });
            if !growing {
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }
        }),
    );
    let s = shared.clone();
    table.register(
        "quillPet.doodleTogether",
        Handler::new(move || {
            s.doodle_req.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        }),
    );
    for (id, mins) in [("quillPet.focus15", 15u32), ("quillPet.focus25", 25u32)] {
        let s = shared.clone();
        table.register(
            id,
            Handler::new(move || {
                s.focus_req.set(Some(Some(mins)));
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }),
        );
    }
    let s = shared.clone();
    table.register("quillPet.focusStop", Handler::new(move || s.focus_req.set(Some(None))));
    let s = shared.clone();
    table.register(
        "quillPet.roomItems",
        Handler::new(move || {
            s.items_req.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        }),
    );
    let (s, s2) = (shared.clone(), shared.clone());
    table.register(
        "quillPet.hangDoodles",
        Handler::new(move || {
            s.hang_req.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        })
        .enabled(move || s2.doodle_out.borrow().is_some()),
    );
    let (s, on) = (shared.clone(), show_quill3);
    table.register(
        "quillPet.plane",
        Handler::new(move || {
            s.plane_req.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        })
        .enabled(move || on()),
    );
    let s = shared.clone();
    table.register(
        "quillPet.lamp",
        Handler::new(move || {
            s.lamp_flip.set(true);
            s.tab.set(Tab::Room);
            s.open_house.set(true);
        }),
    );
    let (s, ch, asks) = (shared.clone(), choices.clone(), asks.clone());
    table.register(
        "quillPet.yours",
        Handler::new(move || {
            let hiding = ch.current_choice(YOURS_CHOICE).as_deref() != Some("hide");
            ch.set_choice(YOURS_CHOICE, Some(if hiding { "hide" } else { "show" }));
            asks.toast(if hiding { "His room is plain for now. Your work is still kept." } else { "Your work is back on his wall and floor." }, ToastOpts { duration_ms: Some(3000), ..Default::default() });
            if !hiding {
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }
        }),
    );
}

/// He's made you one. The news is a quiet toast you can ignore: the present waits on his shelf either way, and he never asks about it again.
fn say_made(shared: &Rc<Shared>, asks: &Queue, present: &Present, reason: PresentReason) {
    let style = presents::Style::from_kind(&present.kind);
    let id = match style {
        presents::Style::Crayon => if reason == PresentReason::Stage { "pet.present.stage" } else { "pet.present.made" },
        presents::Style::Rainbow => "pet.present.rainbow",
        presents::Style::Stamp => "pet.present.stamp",
        presents::Style::Sticker => "pet.present.sticker",
        presents::Style::Postcard => "pet.present.postcard",
    };
    let line = shared.pick_line(id, &[("name", &present.name)]);
    let s = shared.clone();
    asks.toast(
        &line,
        ToastOpts {
            action: Some(Action::new("Have a look", move || {
                s.tab.set(Tab::Presents);
                s.open_house.set(true);
            })),
            duration_ms: Some(8000),
            quill: Some(Some(vec![Beat::new("cheer")])),
            ..Default::default()
        },
    );
    // The first time, ask whether he should carry on doing this. The present is already made: the question is about the next one, never
    // about this one.
    if let Some(ch) = shared.choices.borrow().clone() {
        let _ = ch.with_choice(PRESENTS_CHOICE, |_| {}, &AskOpts::default());
    }
}

/// Makes one if he'd like to and it's a good moment. True when he made one.
pub fn try_present(shared: &Rc<Shared>, asks: &Queue, playing: bool, at: f64) -> bool {
    let Some(ch) = shared.choices.borrow().clone() else { return false };
    if ch.current_choice(PRESENTS_CHOICE).as_deref() == Some("no") {
        return false;
    }
    if !gifts::quiet_now(shared.since_edit(), playing) {
        return false;
    }
    let pet = shared.pet.borrow().clone();
    let Some(reason) = present_due(&pet, at, shared.tz()) else { return false };
    let n = shared.made_n.get();
    shared.made_n.set(n + 1);
    // A step of knowing each other brings a new kind, and he makes that one first; otherwise he picks among the ones he knows.
    let known = presents::unlocked_styles(pet.closeness);
    let style = match reason {
        PresentReason::Stage => known.last().copied().unwrap_or(presents::Style::Crayon),
        PresentReason::Thanks => presents::pick_style(&pet, shared.random()),
    };
    let Some(present) = gifts::make_present(&pet, at, n, style, &presents::sky_hex(shared.hour())) else { return false };
    // Marked before the news, so a stage only ever earns one present even if something goes wrong after.
    if reason == PresentReason::Stage {
        let marked = mark_seen(&shared.pet.borrow(), &present_mark(&stage_of(pet.closeness)));
        *shared.pet.borrow_mut() = marked;
    }
    let next = add_present(&shared.pet.borrow(), present.clone());
    *shared.pet.borrow_mut() = next;
    shared.save();
    say_made(shared, asks, &present, reason);
    true
}

/// Each frame: what the commands asked for, and now and then a look up to see whether he'd like to make you something. Returns true when
/// the house should be opened.
pub fn frame(shared: &Rc<Shared>, store: &Rc<RefCell<Store>>, asks: &Queue, show_quill: bool) -> bool {
    let playing = store.try_borrow().map(|s| s.ui().playing).unwrap_or(false);
    shared.playing.set(playing);
    if shared.pat.take() {
        shared.tell(PetEvent::Petted);
        shared.note_fuss(Fuss::Stroked);
        shared.wake_nap();
        *shared.said.borrow_mut() = shared.pick_line("pet.petted", &[]);
        shared.tab.set(Tab::Room);
        shared.open_house.set(true);
    }
    if shared.give.take() {
        let got = store.try_borrow().ok().and_then(|s| thing_from_now(&s, now_ms()));
        match got {
            Some(t) => {
                shared.tell(PetEvent::Gave(t));
                shared.note_fuss(Fuss::Given);
                shared.wake_nap();
                *shared.said.borrow_mut() = shared.pick_line("pet.given", &[]);
                shared.tab.set(Tab::Things);
                shared.open_house.set(true);
            }
            None => {
                asks.toast("Quill couldn't take that one just now. Please try again.", ToastOpts::default());
            }
        }
    }
    if shared.feed_now.take() {
        // The colour you are drawing with, handed over. He has most of them already, and says so rather than munching the same one twice.
        let colour = store.try_borrow().map(|s| s.ui().color.clone()).unwrap_or_default();
        let has = shared.pet.borrow().colours.iter().any(|c| c.eq_ignore_ascii_case(&colour));
        if colour.is_empty() {
        } else if has {
            asks.toast("He already has this colour.", ToastOpts { duration_ms: Some(3000), ..Default::default() });
        } else {
            shared.feed(&colour);
            shared.tab.set(Tab::Room);
            shared.open_house.set(true);
        }
    }
    // Doodle together: begun, ended by Done, or run out of time. Focus sprints the same.
    if shared.doodle_req.take() {
        if shared.doodle.borrow().is_some() {
            let st = store.try_borrow().ok();
            shared.finish_doodle(st.as_deref());
        } else {
            shared.start_doodle();
        }
        shared.tab.set(Tab::Room);
        shared.open_house.set(true);
    }
    if shared.hang_req.take() {
        if shared.hang_doodle() {
            shared.tab.set(Tab::Room);
        }
    }
    if shared.doodle.borrow().as_ref().is_some_and(|d| d.over()) {
        let st = store.try_borrow().ok();
        shared.finish_doodle(st.as_deref());
    }
    match shared.focus_req.take() {
        Some(Some(mins)) => {
            shared.start_focus(mins);
            shared.open_house.set(true);
        }
        Some(None) => shared.stop_focus(),
        None => {}
    }
    shared.focus_finished();
    // What he has earned for his room, and a quiet word when something new turns up.
    let fresh = shared.sync_props(false);
    if show_quill && !fresh.is_empty() {
        let line = shared.pick_line("pet.prop.new", &[("things", &props::fresh_words(&fresh))]);
        let s = shared.clone();
        asks.toast(
            &line,
            ToastOpts {
                action: Some(Action::new("Have a look", move || {
                    s.items_req.set(true);
                    s.tab.set(Tab::Room);
                    s.open_house.set(true);
                })),
                duration_ms: Some(7000),
                quill: Some(Some(vec![Beat::new("cheer")])),
                ..Default::default()
            },
        );
    }
    if show_quill && Instant::now() >= shared.next_look.get() {
        shared.next_look.set(Instant::now() + std::time::Duration::from_millis(gifts::look_up_ms() as u64));
        try_present(shared, asks, playing, now_ms());
    }
    shared.open_house.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_he_can_hold_a_crayon_to_are_the_ones_on_the_visible_vector_layers() {
        let doc = json!({"width": 100, "height": 50, "background": "#fff", "layers": [
            {"id": "a", "kind": "vector", "visible": true, "cels": [{"start": 0, "length": 4, "drawingId": "d1"}]},
            {"id": "b", "kind": "vector", "visible": false, "cels": [{"start": 0, "length": 4, "drawingId": "d2"}]},
            {"id": "c", "kind": "pixel", "visible": true, "cels": [{"start": 0, "length": 4, "drawingId": "d3"}]},
            {"id": "r", "kind": "vector", "visible": true, "reference": true, "cels": [{"start": 0, "length": 4, "drawingId": "d2"}]}
        ], "drawings": {"d1": {"kind": "vector", "shapes": [{"id": "s1"}]}, "d2": {"kind": "vector", "shapes": [{"id": "s2"}]}, "d3": {"kind": "pixel"}}});
        let src = source_of(&doc, 1.0, SOURCE_BUDGET).unwrap();
        assert_eq!(src["shapes"], json!([{"id": "s1"}]));
        assert_eq!((src["width"].as_f64(), src["height"].as_f64()), (Some(100.0), Some(50.0)));
        assert!(source_of(&doc, 9.0, SOURCE_BUDGET).is_none(), "nothing drawn on that frame");
        assert!(source_of(&doc, 1.0, 5).is_none(), "too big to keep");
    }
}
