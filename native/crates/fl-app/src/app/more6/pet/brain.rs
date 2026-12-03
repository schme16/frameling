//! How Quill decides what to do. Each moment he asks the room what is on offer (`objects.rs`), weighs it by how much he feels like it
//! (`drives.rs`) and by how long it's been since he did the same, and picks from the best few, so he is easy to read and still not a loop.
//! What he picks he sees through as a little plan: set off, take a moment to look, do it, wind down.
//!
//! It never makes him worse off. Nothing here is saved, nothing grows while you are away, and nothing is a debt: it is how he feels like
//! spending a quiet minute. Whatever you do cuts across it: drawing brings him to his desk to draw along, a scratch is always answered, and
//! when you come back to a room with him asleep in it he wakes up first.
//!
//! Pure on purpose: `(state, dt, what the world is like, personality, a random number)` in, a list of things that happened out. A whole
//! afternoon of him is a unit test, with no window and no clock.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::drives::{step_drives, Drive, Drives, WorldSignals};
use super::objects::*;
use super::personality::Personality;
use super::physics::{travel_ms, Gait, DESK_Y};
use super::potter::Spot;
use super::sky::Weather;
use super::visitor::VisitorKind;
use super::Fuss;
use crate::app::mascot::timing::Beat;

/// How many of his last doings count against doing the same again.
pub const HISTORY: usize = 12;
/// A step longer than this is a gap (the window was hidden, you went away), and isn't lived through.
pub const MAX_DT_MS: f32 = 2500.0;
/// How long a thought stays in the air, in milliseconds.
pub const THOUGHT_MS: f32 = 2600.0;
const FADE_IN_MS: f32 = 250.0;
const FADE_OUT_MS: f32 = 500.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlanStage {
    /// Hopping over to wherever it happens.
    Approach,
    /// A moment to take it in before doing it.
    Anticipate,
    Perform,
    /// Winding down.
    Resolve,
}

/// What he is in the middle of.
#[derive(Clone, Debug)]
pub struct ActivePlan {
    pub offer: ActionOffer,
    pub stage: PlanStage,
    /// Since the plan began, hop included.
    pub elapsed_ms: f32,
    /// How long all of it takes, hop included.
    pub target_ms: f32,
    approach_ms: f32,
    anticipate_ms: f32,
    perform_ms: f32,
    /// Which of its ways of looking he picked, so one doing doesn't always look the same.
    pub variant: u8,
    performed: bool,
    /// What it was like outside when he set off, for the words that go with looking out.
    weather: Weather,
    /// How long until he next gives the toy a push, while he plays with it.
    bat_in_ms: f32,
}

impl ActivePlan {
    fn stage_at(&self, t: f32) -> PlanStage {
        if t < self.approach_ms {
            PlanStage::Approach
        } else if t < self.approach_ms + self.anticipate_ms {
            PlanStage::Anticipate
        } else if t < self.approach_ms + self.anticipate_ms + self.perform_ms {
            PlanStage::Perform
        } else {
            PlanStage::Resolve
        }
    }
}

/// Why a plan stopped.
#[derive(Clone, PartialEq, Debug)]
pub struct PlanEnd {
    pub id: ActionId,
    pub priority: Priority,
    pub elapsed_ms: f32,
    pub min_ms: f32,
    /// What cut across it, when it didn't finish.
    pub by: Option<Priority>,
}

/// What happened in a tick that the room should know about.
#[derive(Clone, PartialEq, Debug)]
pub enum BrainEvent {
    PlanStarted(ActionId),
    PlanEnded(PlanEnd),
    /// A little picture goes up in a bubble.
    ShowThought(ThoughtIcon),
    /// It's time for one of his tricks. Which one is the room's to pick, from what he knows.
    StartTrick,
    /// He has got to the doing itself, past the hop over and the moment of taking it in.
    Performing(ActionId),
    /// He is playing with a toy and it's time to give it a push. Where it is and how hard is the room's to work out.
    BatToy(String),
}

#[derive(Clone, Debug)]
pub struct BrainState {
    pub drives: Drives,
    pub current: Option<ActivePlan>,
    pub history: VecDeque<ActionId>,
    pub cooldowns: BTreeMap<ActionId, f32>,
    /// The picture in the air, and how long it has left.
    pub thought: Option<(ThoughtIcon, f32)>,
    /// New things in his room he hasn't got round to yet.
    pub novel_ids: Vec<String>,
    /// Where he is along his room, or is on his way to.
    pub x: f32,
    clock_ms: f64,
    known_ids: BTreeSet<String>,
    seen_items: bool,
    seen_fuss: Option<u64>,
    seen_finish: Option<u64>,
    handled_fuss: Option<u64>,
    handled_finish: Option<u64>,
    handled_toss: Option<u64>,
    handled_treat: Option<u64>,
    handled_visitor: Option<u64>,
    /// How far across his room he can go, in pixels, as the room last said.
    span_px: f32,
    greeted: bool,
    undo_handled: bool,
    undo_was: bool,
    cursor_was_in: bool,
    last_tempo: u32,
    recent_stroke: bool,
}

impl BrainState {
    /// Starts a run: his drives from the time of day, sitting in the middle of the room for a few seconds so opening the panel doesn't set
    /// him off at once.
    pub fn new(hour: f32) -> BrainState {
        let mut b = BrainState {
            drives: Drives::for_hour(hour),
            current: None,
            history: VecDeque::new(),
            cooldowns: BTreeMap::new(),
            thought: None,
            novel_ids: Vec::new(),
            x: Spot::Middle.x(),
            clock_ms: 0.0,
            known_ids: BTreeSet::new(),
            seen_items: false,
            seen_fuss: None,
            seen_finish: None,
            handled_fuss: None,
            handled_finish: None,
            handled_toss: None,
            handled_treat: None,
            handled_visitor: None,
            span_px: 240.0,
            greeted: false,
            undo_handled: false,
            undo_was: false,
            cursor_was_in: false,
            last_tempo: 0,
            recent_stroke: false,
        };
        b.settle_at(Spot::Middle.x(), 5000.0);
        b
    }

    /// Sits him down where he is for a moment: after a trick, a door, anything that took him over. What he fancies next is decided after.
    /// Whatever he was in the middle of counts as done, so a trick he was asked for in the middle of it doesn't bring it straight back.
    pub fn settle_at(&mut self, x: f32, ms: f32) {
        if let Some(p) = self.current.take() {
            self.finish(&p.offer.id, None, 8000.0);
        }
        self.x = x.clamp(0.0, 1.0);
        self.thought = None;
        let offer = ActionOffer { id: ActionId::Rest, object: RoomObject::Floor, target_x: self.x, target_y: 0.0, utility: 0.45, priority: Priority::Ambient, min_ms: ms, max_ms: ms, thought: None };
        self.current = Some(ActivePlan { offer, stage: PlanStage::Perform, elapsed_ms: 0.0, target_ms: ms, approach_ms: 0.0, anticipate_ms: 0.0, perform_ms: ms, variant: 0, performed: true, weather: Weather::Clear, bat_in_ms: 0.0 });
    }

    /// Already sitting down at `x`, with nothing started since (so settling him again would change nothing).
    pub fn is_settled_at(&self, x: f32) -> bool {
        (self.x - x).abs() < 1e-6 && self.current.as_ref().is_some_and(|p| p.offer.id == ActionId::Rest && p.elapsed_ms == 0.0 && p.performed)
    }

    /// Where he should be along his room.
    pub fn target_x(&self) -> f32 {
        self.x
    }

    /// How high up he is headed, in pixels: the desk top for what he does at his desk, the floor for the rest.
    pub fn target_y(&self) -> f32 {
        match &self.current {
            Some(p) if (0.15..0.3).contains(&p.offer.target_y) => DESK_Y,
            _ => 0.0,
        }
    }

    /// He is fast asleep or dozing off: for the z that drifts up.
    pub fn is_sleeping(&self) -> bool {
        self.current.as_ref().is_some_and(|p| p.offer.id.kind() == Kind::Sleep && p.stage == PlanStage::Perform)
    }

    /// He is going after a toy you flung or a treat you tossed.
    pub fn is_chasing(&self) -> bool {
        self.current.as_ref().is_some_and(|p| matches!(p.offer.id, ActionId::ChaseToy(_) | ActionId::CatchTreat))
    }

    /// The toy or treat is dealt with, so he can get on with his day. Nothing happens if he wasn't after one.
    pub fn release_chase(&mut self, rng: &mut dyn FnMut() -> f64) -> Vec<BrainEvent> {
        let mut ev = Vec::new();
        if self.is_chasing() {
            self.end(None, rng, &mut ev);
        }
        ev
    }

    #[cfg(test)]
    pub fn current_id(&self) -> Option<&ActionId> {
        self.current.as_ref().map(|p| &p.offer.id)
    }

    /// Whether he wants to be looked at often (he is setting off or taking something in, or a thought is coming or going). Resting calmly
    /// he is happy to be looked at twice a second.
    pub fn needs_fast(&self) -> bool {
        let moving = self.current.as_ref().is_some_and(|p| matches!(p.stage, PlanStage::Approach | PlanStage::Anticipate));
        let thinking = self.thought.is_some_and(|(_, left)| left > THOUGHT_MS - FADE_IN_MS - 50.0 || left < FADE_OUT_MS + 50.0);
        moving || thinking
    }

    /// The thought in the air and how solid it is, 0 to 1.
    pub fn thought_shown(&self) -> Option<(ThoughtIcon, f32)> {
        self.thought.map(|(i, left)| (i, thought_alpha(left)))
    }

    /// What he plays now.
    pub fn beats(&self) -> Vec<Beat> {
        match &self.current {
            Some(p) => beats_of(p, self.recent_stroke),
            None => vec![Beat::new("idle")],
        }
    }

    /// What it says under him, in plain words.
    pub fn words(&self) -> &'static str {
        self.current.as_ref().map_or("Pottering about", words_of)
    }

    fn count_of(&self, id: &ActionId) -> usize {
        self.history.iter().filter(|h| *h == id).count()
    }

    fn is_new(&self, id: &ActionId) -> bool {
        match id {
            ActionId::LookAtFrame(i) | ActionId::PlayToy(i) => self.novel_ids.contains(i),
            _ => false,
        }
    }

    /// How much he fancies one offer, with everything weighed.
    pub fn score(&self, o: &ActionOffer, w: &WorldSnapshot, p: &Personality) -> f32 {
        let novelty = if o.priority == Priority::Ambient {
            let last = self.history.back() == Some(&o.id);
            if last {
                0.0
            } else {
                0.35f32.powi(self.count_of(&o.id) as i32) + if self.is_new(&o.id) { 0.55 } else { 0.0 }
            }
        } else {
            1.0
        };
        let distance = 1.0 - 0.18 * (self.x - o.target_x).abs();
        o.utility * p.mul(o.id.kind()) * novelty * distance * time_of_day(&o.id, w.hour)
    }

    fn on_cooldown(&self, id: &ActionId) -> bool {
        self.cooldowns.get(id).is_some_and(|c| *c > 0.0)
    }

    /// What he could do, scored, best first, leaving out what is resting.
    fn candidates(&self, w: &WorldSnapshot, p: &Personality) -> Vec<(f32, ActionOffer)> {
        let mut v: Vec<(f32, ActionOffer)> = collect_offers(w, &self.drives, p).into_iter().filter(|o| !self.on_cooldown(&o.id)).map(|o| (self.score(&o, w, p), o)).filter(|(s, _)| *s > 0.01).collect();
        v.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// Picks the next thing: the highest kind of thing that's asking, and among whatever he just fancies, one of the best three.
    fn decide(&self, w: &WorldSnapshot, p: &Personality, rng: &mut dyn FnMut() -> f64) -> Option<ActionOffer> {
        let all = self.candidates(w, p);
        let top = all.iter().map(|(_, o)| o.priority).max()?;
        let pool: Vec<&(f32, ActionOffer)> = all.iter().filter(|(_, o)| o.priority == top).collect();
        if top != Priority::Ambient {
            return pool.first().map(|(_, o)| o.clone());
        }
        let three = &pool[..pool.len().min(3)];
        // A little warmer when he's playful, so a lively Quill is more of a surprise than a sleepy one.
        let t = 0.22 + 0.15 * self.drives.playfulness;
        let best = three[0].0;
        let weights: Vec<f64> = three.iter().map(|(s, _)| (((*s - best) / t) as f64).exp()).collect();
        let mut r = rng() * weights.iter().sum::<f64>();
        for (wt, (_, o)) in weights.iter().zip(three.iter().map(|x| *x)) {
            r -= wt;
            if r < 0.0 {
                return Some(o.clone());
            }
        }
        Some(three[0].1.clone())
    }

    /// Whether `cand` may cut across what he's doing now.
    fn may_cut(&self, cur: &ActivePlan, cand: &ActionOffer, cand_score: f32, w: &WorldSnapshot, p: &Personality) -> bool {
        if cand.id == cur.offer.id {
            return false;
        }
        if cand.priority > cur.offer.priority {
            // Being touched is answered at once. Waking up is too, once he has stirred. The rest wait a little so he isn't yanked about.
            return match cand.priority {
                Priority::Tactile | Priority::Door => true,
                _ => cand.id == ActionId::Wake || cur.elapsed_ms >= 0.4 * cur.offer.min_ms,
            };
        }
        if cand.priority == cur.offer.priority && cand.priority >= Priority::Reactive {
            // Two things asking at the same level: the clearly louder one wins, once he's had a moment.
            let hysteresis = 0.25 * (1.0 - cur.elapsed_ms / cur.offer.min_ms.max(1.0)).clamp(0.0, 1.0);
            return cur.elapsed_ms >= 800.0 && cand_score > self.score(&cur.offer, w, p) + hysteresis + 0.35;
        }
        false
    }

    fn start(&mut self, offer: ActionOffer, w: &WorldSnapshot, rng: &mut dyn FnMut() -> f64, ev: &mut Vec<BrainEvent>) {
        // The room drives him after a toy or a treat, so there is no hop of his own to wait for.
        let chasing = matches!(offer.id, ActionId::ChaseToy(_) | ActionId::CatchTreat);
        let far = (offer.target_x - self.x).abs() > 0.02 && !chasing;
        // As long as the hop takes: a short way is a waddle, across the room is a chain of hops, and the desk is a jump.
        let up = if (0.15..0.3).contains(&offer.target_y) { DESK_Y } else { 0.0 };
        let approach_ms = if far { travel_ms((offer.target_x - self.x).abs() * self.span_px, up, Gait::Easy).max(250.0) } else { 0.0 };
        let span = offer.max_ms - offer.min_ms;
        let l = (offer.min_ms + (rng() as f32) * span).round().max(offer.min_ms);
        let (ant, res) = timings(&offer.id);
        let perform_ms = (l - ant - res).max(200.0);
        let variant = (rng() * 10.0) as u8;
        match &offer.id {
            ActionId::Fussed(_) => self.handled_fuss = w.fuss.map(|f| f.serial),
            ActionId::Celebrate => self.handled_finish = w.finished.map(|f| f.0),
            ActionId::Greet => self.greeted = true,
            ActionId::UndoSympathy => self.undo_handled = true,
            ActionId::ChaseToy(_) => self.handled_toss = w.toss.as_ref().map(|t| t.0),
            ActionId::CatchTreat => self.handled_treat = w.treat,
            ActionId::WatchVisitor(_) => self.handled_visitor = w.visitor.map(|v| v.0),
            _ => {}
        }
        self.x = offer.target_x.clamp(0.0, 1.0);
        if let Some(icon) = offer.thought {
            self.thought = Some((icon, THOUGHT_MS));
            ev.push(BrainEvent::ShowThought(icon));
        }
        ev.push(BrainEvent::PlanStarted(offer.id.clone()));
        let target_ms = approach_ms + ant + perform_ms + res;
        let stage = if far { PlanStage::Approach } else if ant > 0.0 { PlanStage::Anticipate } else { PlanStage::Perform };
        self.current = Some(ActivePlan { offer, stage, elapsed_ms: 0.0, target_ms, approach_ms, anticipate_ms: ant, perform_ms, variant, performed: false, weather: w.weather, bat_in_ms: 700.0 });
    }

    fn end(&mut self, by: Option<Priority>, rng: &mut dyn FnMut() -> f64, ev: &mut Vec<BrainEvent>) {
        let Some(p) = self.current.take() else { return };
        let id = p.offer.id.clone();
        ev.push(BrainEvent::PlanEnded(PlanEnd { id: id.clone(), priority: p.offer.priority, elapsed_ms: p.elapsed_ms, min_ms: p.offer.min_ms, by }));
        let co_work_rest = 8000.0 + 6000.0 * rng() as f32;
        self.finish(&id, by, co_work_rest);
    }

    /// What having done something leaves behind: it goes in his recent doings, and a few of them rest a while, so a run of one kind of news
    /// never loops.
    fn finish(&mut self, id: &ActionId, by: Option<Priority>, co_work_rest: f32) {
        self.history.push_back(id.clone());
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
        if let ActionId::LookAtFrame(i) | ActionId::PlayToy(i) = id {
            self.novel_ids.retain(|n| n != i);
        }
        let rest = match id {
            ActionId::Celebrate => 8000.0,
            ActionId::Greet => 60_000.0,
            ActionId::UndoSympathy => 45_000.0,
            ActionId::ShowOff => 25_000.0,
            // He draws along, then has a stretch and a look about before he settles back down to it.
            ActionId::DeskCoWork if by.is_none() => co_work_rest,
            _ => 0.0,
        };
        if rest > 0.0 {
            self.cooldowns.insert(id.clone(), rest);
        }
    }

    /// What has happened since the last look that the drives should feel, and what is news. Fills the parts of the snapshot only he knows.
    fn read(&mut self, w: &WorldSnapshot) -> (WorldSnapshot, WorldSignals) {
        let mut w = w.clone();
        // New things in the room are interesting. The first look just takes note of what is already there.
        let items: Vec<(&String, bool)> = w.wall.iter().map(|i| (&i.id, true)).chain(w.toys.iter().map(|i| (&i.id, false))).collect();
        let mut fresh: Vec<(String, bool)> = Vec::new();
        for (id, wall) in &items {
            if !self.known_ids.contains(*id) {
                fresh.push(((*id).clone(), *wall));
            }
        }
        for (id, wall) in fresh {
            self.known_ids.insert(id.clone());
            if self.seen_items {
                self.drives.bump(Drive::Curiosity, if wall { 0.5 } else { 0.6 });
                if !wall {
                    self.drives.bump(Drive::Playfulness, 0.2);
                }
                self.novel_ids.push(id);
            }
        }
        self.seen_items = true;
        // The pointer coming into his room.
        let inside = w.cursor_x.is_some();
        if inside && !self.cursor_was_in {
            self.drives.bump(Drive::Curiosity, 0.25);
        }
        self.cursor_was_in = inside;
        // Things you did to him or for him.
        if let Some(f) = w.fuss.filter(|f| f.age_ms < FUSS_MS) {
            if self.seen_fuss != Some(f.serial) {
                self.seen_fuss = Some(f.serial);
                self.drives.bump(Drive::Sociability, 0.25);
                match f.kind {
                    Fuss::Stroked => self.drives.bump(Drive::Playfulness, 0.25),
                    Fuss::Fed => self.drives.bump(Drive::Creativity, 0.3),
                    Fuss::Given => self.drives.bump(Drive::Creativity, 0.4),
                }
            }
        }
        if let Some((serial, age)) = w.finished.filter(|f| f.1 < FINISHED_MS) {
            if self.seen_finish != Some(serial) {
                self.seen_finish = Some(serial);
                self.drives.bump(Drive::Sociability, 0.4);
                let _ = age;
            }
        }
        if w.undo_struggling && !self.undo_was {
            self.drives.bump(Drive::Sociability, 0.3);
        }
        if !w.undo_struggling {
            self.undo_handled = false;
        }
        self.undo_was = w.undo_struggling;
        // What is news and not yet dealt with.
        w.asleep = self.current.as_ref().is_some_and(|p| p.offer.id == ActionId::DeepSleep);
        w.news = News {
            fuss: w.fuss.filter(|f| f.age_ms < FUSS_MS && Some(f.serial) != self.handled_fuss).map(|f| f.kind),
            finished: w.finished.is_some_and(|f| f.1 < FINISHED_MS && Some(f.0) != self.handled_finish),
            greet: w.greeting && !self.greeted,
            undo: w.undo_struggling && !self.undo_handled,
            toss: false,
            treat: false,
            visitor: w.visitor.filter(|v| Some(v.0) != self.handled_visitor).map(|v| v.1),
        };
        w.news.toss = w.toss.as_ref().is_some_and(|t| Some(t.0) != self.handled_toss);
        w.news.treat = w.treat.is_some_and(|t| Some(t) != self.handled_treat);
        w.x = self.x;
        self.span_px = w.span_px.max(60.0);
        let new_strokes = w.stroke_tempo.saturating_sub(self.last_tempo);
        self.last_tempo = w.stroke_tempo;
        self.recent_stroke = w.drawing() && (new_strokes > 0 || w.since_edit_ms < 2200.0);
        let sig = WorldSignals { user_present: w.since_input_ms < 60_000.0, in_flow: w.drawing(), new_strokes };
        (w, sig)
    }
}

/// Moves him `dt_ms` on: his drives, what he's in the middle of, and what he does next. Whatever happened is in what comes back.
pub fn tick_brain(b: &mut BrainState, dt_ms: f32, world: &WorldSnapshot, p: &Personality, rng: &mut dyn FnMut() -> f64) -> Vec<BrainEvent> {
    let mut ev = Vec::new();
    // A gap is not lived through: coming back to him never catches up on the time you were away.
    let dt = if dt_ms.is_finite() && dt_ms <= MAX_DT_MS { dt_ms.max(0.0) } else { 0.0 };
    b.clock_ms += dt as f64;
    let (w, sig) = b.read(world);
    let active = b.current.as_ref().filter(|p| p.stage != PlanStage::Approach).map(|p| p.offer.id.kind());
    step_drives(&mut b.drives, dt / 1000.0, active, &sig);
    for c in b.cooldowns.values_mut() {
        *c -= dt;
    }
    b.cooldowns.retain(|_, c| *c > 0.0);
    if let Some((i, left)) = b.thought {
        b.thought = if left - dt > 0.0 { Some((i, left - dt)) } else { None };
    }
    // Where he is in what he's doing.
    let mut finished = false;
    if let Some(plan) = b.current.as_mut() {
        plan.elapsed_ms += dt;
        plan.stage = plan.stage_at(plan.elapsed_ms);
        if plan.stage == PlanStage::Perform && !plan.performed {
            plan.performed = true;
            ev.push(BrainEvent::Performing(plan.offer.id.clone()));
            if plan.offer.id == ActionId::ShowOff {
                ev.push(BrainEvent::StartTrick);
            }
        }
        // Playing with a toy, he gives it a push every so often.
        if plan.stage == PlanStage::Perform {
            if let ActionId::PlayToy(id) = &plan.offer.id {
                plan.bat_in_ms -= dt;
                if plan.bat_in_ms <= 0.0 {
                    plan.bat_in_ms = 1500.0;
                    ev.push(BrainEvent::BatToy(id.clone()));
                }
            }
        }
        finished = plan.elapsed_ms >= plan.target_ms;
    }
    if finished {
        b.end(None, rng, &mut ev);
    }
    // Something louder cuts across it.
    if let Some(cur) = b.current.clone() {
        let cut = b.candidates(&w, p).into_iter().find(|(s, o)| b.may_cut(&cur, o, *s, &w, p));
        if let Some((_, o)) = cut {
            let by = Some(o.priority);
            b.end(by, rng, &mut ev);
            // Out of a deep sleep he wakes first, whatever it is, and then goes on to it.
            let o = if cur.offer.id == ActionId::DeepSleep && o.id != ActionId::Wake { wake_offer(&w) } else { o };
            b.start(o, &w, rng, &mut ev);
        }
    }
    if b.current.is_none() {
        let o = b.decide(&w, p, rng).unwrap_or_else(|| ActionOffer { id: ActionId::Rest, object: RoomObject::Floor, target_x: w.x, target_y: 0.0, utility: 0.45, priority: Priority::Ambient, min_ms: 3000.0, max_ms: 3000.0, thought: None });
        b.start(o, &w, rng, &mut ev);
    }
    ev
}

fn wake_offer(w: &WorldSnapshot) -> ActionOffer {
    ActionOffer { id: ActionId::Wake, object: RoomObject::Cushion, target_x: w.x, target_y: 0.0, utility: 3.0, priority: Priority::Reactive, min_ms: 1400.0, max_ms: 1400.0, thought: None }
}

/// How the hour of the day tilts what he fancies: cosier and sleepier at night, a look out of the window at dawn and dusk, lively mornings.
pub fn time_of_day(id: &ActionId, hour: f32) -> f32 {
    let h = if hour.is_finite() { hour.rem_euclid(24.0) } else { 12.0 };
    let night = h >= 21.0 || h < 5.0;
    let edge = (5.0..8.0).contains(&h) || (17.0..20.5).contains(&h);
    match id {
        ActionId::Nap | ActionId::SunNap | ActionId::DeepSleep | ActionId::Rest if night => 1.2,
        ActionId::LookOut if edge => 1.25,
        ActionId::PlayToy(_) | ActionId::Hop if (7.0..12.0).contains(&h) => 1.1,
        _ => 1.0,
    }
}

/// How the thought's bubble fades in and out, 0 to 1, with `left` ms to go.
pub fn thought_alpha(left: f32) -> f32 {
    let into = THOUGHT_MS - left;
    let a = (into / FADE_IN_MS).clamp(0.0, 1.0).min((left / FADE_OUT_MS).clamp(0.0, 1.0));
    a * a * (3.0 - 2.0 * a)
}

/// How long he takes it in before, and winds down after, in milliseconds.
fn timings(id: &ActionId) -> (f32, f32) {
    match id {
        ActionId::Nap | ActionId::SunNap => (2400.0, 1000.0),
        ActionId::DeepSleep => (2400.0, 1400.0),
        ActionId::Wake => (0.0, 0.0),
        ActionId::Rest => (300.0, 300.0),
        ActionId::Stroll(_) => (300.0, 400.0),
        ActionId::LookOut | ActionId::WatchVisitor(_) | ActionId::LookAtFrame(_) | ActionId::DeskDoodle | ActionId::DeskCoWork | ActionId::Admire => (600.0, 500.0),
        ActionId::Snack | ActionId::PlayToy(_) => (500.0, 500.0),
        ActionId::Hop => (200.0, 300.0),
        ActionId::WatchCursor => (300.0, 300.0),
        ActionId::ShowOff => (0.0, 0.0),
        ActionId::UndoSympathy => (400.0, 500.0),
        ActionId::Celebrate | ActionId::Greet | ActionId::Fussed(_) => (0.0, 400.0),
        ActionId::ChaseToy(_) | ActionId::CatchTreat => (0.0, 0.0),
        ActionId::CheckIn => (300.0, 500.0),
        ActionId::LaunchPaperPlane => (900.0, 300.0),
        ActionId::WaterSprout | ActionId::FlipSketchbook | ActionId::AdmireMiniEasel => (600.0, 500.0),
        ActionId::WarmPawsAtMug => (700.0, 600.0),
        ActionId::FocusAtDesk => (500.0, 700.0),
    }
}

/// What to play for a plan, where it is now.
pub fn beats_of(p: &ActivePlan, drawing_now: bool) -> Vec<Beat> {
    let id = &p.offer.id;
    let v = p.variant;
    // Never a list of nothing but idle: the mascot turns a resting idle into a doze when nobody has touched anything for a while, and he
    // would look asleep while saying he is having a wander. A look to the side after the first moment keeps him awake.
    let settle = || vec![Beat::held("idle", 1800.0), Beat::new("think")];
    match p.stage {
        PlanStage::Approach => vec![Beat::held("hop", p.approach_ms as f64)],
        PlanStage::Anticipate => match id {
            ActionId::Nap | ActionId::SunNap | ActionId::DeepSleep => vec![Beat::held("nuzzle", 2400.0)],
            ActionId::Snack => settle(),
            ActionId::PlayToy(_) => vec![Beat::new("hop")],
            ActionId::LookOut | ActionId::WatchVisitor(_) | ActionId::WatchCursor => vec![Beat::new("point")],
            ActionId::Hop => vec![Beat::new("hop")],
            ActionId::LaunchPaperPlane => vec![Beat::new("holding")],
            ActionId::WarmPawsAtMug => vec![Beat::new("nuzzle")],
            _ => vec![Beat::new("think")],
        },
        PlanStage::Resolve => match id {
            ActionId::Nap | ActionId::SunNap | ActionId::DeepSleep => vec![Beat::new("wake"), Beat::new("idle")],
            _ => settle(),
        },
        PlanStage::Perform => match id {
            ActionId::Nap | ActionId::SunNap => vec![Beat::new("sleep")],
            // He looks, and points at it now and then.
            ActionId::WatchVisitor(_) => if v < 5 { vec![Beat::new("point"), Beat::new("think")] } else { vec![Beat::new("think"), Beat::new("point")] },
            ActionId::DeepSleep => vec![Beat::new("deep-sleep")],
            ActionId::Wake => vec![Beat::new("wake"), Beat::new("idle")],
            ActionId::Rest => settle(),
            ActionId::Stroll(_) => if v < 7 { settle() } else { vec![Beat::new("think")] },
            ActionId::LookOut => {
                // Now and then something goes by outside and he points at it.
                if v < 2 {
                    vec![Beat::new("point")]
                } else {
                    if v < 7 { vec![Beat::new("think")] } else { settle() }
                }
            }
            ActionId::LookAtFrame(_) => vec![Beat::new("think")],
            ActionId::Snack => vec![Beat::new("eat")],
            ActionId::Admire => vec![Beat::new("holding")],
            ActionId::DeskDoodle => vec![Beat::new("draw")],
            // He draws while you do, and looks up at your work in between.
            ActionId::DeskCoWork => vec![Beat::new(if drawing_now { "draw" } else { "think" })],
            ActionId::PlayToy(_) => vec![Beat::new("hop"), Beat::new(if v < 5 { "point" } else { "idle" })],
            ActionId::Hop => vec![Beat::new("hop"), Beat::new("idle")],
            ActionId::WatchCursor => vec![Beat::new(if v < 5 { "think" } else { "point" })],
            ActionId::ShowOff => settle(),
            ActionId::UndoSympathy => vec![Beat::new("think")],
            // The room has him hopping after it; between hops he watches it.
            ActionId::ChaseToy(_) | ActionId::CatchTreat => vec![Beat::new("think")],
            ActionId::Celebrate => vec![Beat::new("cheer")],
            ActionId::LaunchPaperPlane => vec![Beat::new("cheer")],
            ActionId::WaterSprout => vec![Beat::new("holding"), Beat::new("idle")],
            ActionId::WarmPawsAtMug => vec![Beat::held("nuzzle", 4000.0), Beat::new("idle")],
            ActionId::FlipSketchbook => vec![Beat::new("holding"), Beat::new("think")],
            ActionId::AdmireMiniEasel => vec![Beat::new(if v < 5 { "think" } else { "point" })],
            ActionId::FocusAtDesk => vec![Beat::new(if drawing_now || v < 6 { "draw" } else { "think" })],
            ActionId::Greet | ActionId::CheckIn => vec![Beat::new("wave"), Beat::new("idle")],
            ActionId::Fussed(f) => vec![Beat::new(match f {
                Fuss::Stroked => "nuzzle",
                Fuss::Given => "holding",
                Fuss::Fed => "eat",
            })],
        },
    }
}

/// What it says under him while he does it, in plain words.
pub fn words_of(p: &ActivePlan) -> &'static str {
    let pick = |xs: &[&'static str]| xs[p.variant as usize % xs.len()];
    match &p.offer.id {
        ActionId::Nap => "Having a nap",
        ActionId::SunNap => pick(&["Curled up in the sunshine", "Having a nap in the sun"]),
        ActionId::WatchVisitor(VisitorKind::Bird) => pick(&["Spotted a bird", "A bird has come to the window"]),
        ActionId::WatchVisitor(VisitorKind::Butterfly) => pick(&["Watching a butterfly", "A butterfly at the window"]),
        ActionId::WatchVisitor(VisitorKind::Leaf) => pick(&["Watching a leaf blow by", "A leaf is going past"]),
        ActionId::DeepSleep => "Curled up for a snooze",
        ActionId::Wake => "Waking up",
        ActionId::Rest => pick(&["Having a sit", "Thinking about nothing"]),
        ActionId::Stroll(_) => pick(&["Having a wander", "Pottering about", "Taking a stroll"]),
        ActionId::LookOut => {
            if p.weather == Weather::Rain && p.variant >= 2 {
                pick(&["Watching the rain", "Listening to the rain"])
            } else if p.weather == Weather::Snow && p.variant >= 2 {
                pick(&["Watching the snow fall", "Watching the snow"])
            } else if p.variant < 2 {
                "Spotted something outside"
            } else {
                pick(&["Looking out of the window", "Watching the clouds"])
            }
        }
        ActionId::LookAtFrame(_) => pick(&["Looking at your drawing", "Admiring your work on his wall"]),
        ActionId::Snack => pick(&["Having a snack", "Munching a pencil colour"]),
        ActionId::Admire => "Admiring a pencil",
        ActionId::DeskDoodle => pick(&["Drawing something", "Doodling at his desk"]),
        ActionId::DeskCoWork => pick(&["Drawing along with you", "Keeping you company at his desk"]),
        ActionId::PlayToy(_) => pick(&["Playing with your sprite", "Having a go with your toy", "Batting your sprite about"]),
        ActionId::Hop => "Hopping for no reason",
        ActionId::WatchCursor => pick(&["Watching your pointer", "Following your pointer"]),
        ActionId::ShowOff => "Showing off",
        ActionId::UndoSympathy => "Keeping you company",
        ActionId::Celebrate => "Proud of you",
        ActionId::Greet => "Pleased you're back",
        ActionId::CheckIn => pick(&["Saying hello", "Waving at you"]),
        ActionId::Fussed(_) => "Happy",
        ActionId::ChaseToy(_) => pick(&["Fetching it back", "After your toy"]),
        ActionId::CatchTreat => "Going for the treat",
        ActionId::LaunchPaperPlane => pick(&["Launching his paper plane", "Off goes the paper plane"]),
        ActionId::WaterSprout => pick(&["Watering his sprout", "Looking after his sprout"]),
        ActionId::WarmPawsAtMug => pick(&["Warming his paws on a mug", "Having something warm"]),
        ActionId::FlipSketchbook => pick(&["Flicking through his sketchbooks", "Looking back at old sketches"]),
        ActionId::AdmireMiniEasel => pick(&["Admiring his little easel", "Looking at his easel"]),
        ActionId::FocusAtDesk => "Working quietly beside you",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::more6::pet::potter::seeded;

    const DT: f32 = 100.0;

    fn p() -> Personality {
        Personality::default()
    }

    /// A drawing room: your sprite, two drawings, a few colours tasted, a trick or two learned.
    fn furnished() -> WorldSnapshot {
        WorldSnapshot {
            has_colours: true,
            wall: vec![RoomItem { id: "w1".into(), x: 0.62 }, RoomItem { id: "w2".into(), x: 0.9 }],
            toys: vec![RoomItem { id: "t1".into(), x: 0.34 }],
            tricks_known: true,
            ..Default::default()
        }
    }

    /// Runs `secs` of him, calling `shape` each tick to say what the world is like (ms since the run began is given).
    fn run(b: &mut BrainState, secs: f32, rng: &mut dyn FnMut() -> f64, mut shape: impl FnMut(f64, &mut WorldSnapshot), mut seen: impl FnMut(&BrainState, &[BrainEvent], f64)) {
        let mut w = furnished();
        let ticks = (secs * 1000.0 / DT) as usize;
        for i in 0..ticks {
            let now = i as f64 * DT as f64;
            shape(now, &mut w);
            let ev = tick_brain(b, DT, &w, &p(), rng);
            seen(b, &ev, now);
        }
    }

    /// Leaves him alone until he is in a deep sleep, and returns how long that took, in seconds.
    fn sleep_deeply(b: &mut BrainState, rng: &mut dyn FnMut() -> f64) -> f64 {
        let mut now = 0.0;
        loop {
            let w = WorldSnapshot { since_input_ms: 20_000.0 + now, ..furnished() };
            tick_brain(b, DT, &w, &p(), rng);
            now += DT as f64;
            assert!(now < 1_200_000.0, "he never went to sleep");
            if b.current.as_ref().is_some_and(|c| c.offer.id == ActionId::DeepSleep && c.elapsed_ms > 3000.0) {
                return now / 1000.0;
            }
        }
    }

    /// A user who is about: moving things now and then, sometimes drawing a burst.
    fn busy_user(now: f64, w: &mut WorldSnapshot) {
        let s = now / 1000.0;
        w.since_input_ms = (s * 7.0 % 25.0) * 1000.0;
        let burst = (s % 140.0) < 40.0;
        w.since_edit_ms = if burst { (s * 3.0 % 2.0) * 1000.0 } else { 40_000.0 + (s % 140.0) * 1000.0 };
        w.stroke_tempo = if burst { 3 } else { 0 };
        w.hour = 10.0;
    }

    #[test]
    fn ten_thousand_ticks_of_him_stay_sane_varied_unhurried_and_never_repeat_themselves() {
        for seed in [7, 11, 23, 42, 99] {
            let mut rng = seeded(seed);
            let mut b = BrainState::new(10.0);
            let mut kinds = std::collections::HashSet::new();
            let mut started: Vec<(ActionId, Priority)> = Vec::new();
            let mut cut_early = 0;
            run(&mut b, 1000.0, &mut rng, busy_user, |b, ev, _| {
                // 1. Every drive is a real number from 0 to 1, every tick.
                assert!(b.drives.is_sane(), "{:?}", b.drives);
                assert!(b.thought.is_none_or(|(_, l)| l.is_finite() && l >= 0.0));
                for e in ev {
                    match e {
                        BrainEvent::PlanStarted(id) => {
                            kinds.insert(std::mem::discriminant(id));
                            started.push((id.clone(), Priority::Ambient));
                        }
                        BrainEvent::PlanEnded(end) => {
                            // 4. A plan only stops early when something higher cuts across it.
                            match end.by {
                                None => assert!(end.elapsed_ms + 0.5 >= end.min_ms, "{:?} ended at {} of {}", end.id, end.elapsed_ms, end.min_ms),
                                Some(by) => {
                                    assert!(by > end.priority || (by == end.priority && by >= Priority::Reactive), "{:?} was cut by {by:?}", end.id);
                                    if end.elapsed_ms < end.min_ms {
                                        cut_early += 1;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            });
            // 2. At least six different things in a thousand seconds.
            assert!(kinds.len() >= 6, "only {} kinds", kinds.len());
            assert!(started.len() > 40, "{} plans", started.len());
            // 3. Never the same thing twice running, unless it is news (those carry their own rest).
            for pair in started.windows(2) {
                let news = matches!(pair[1].0, ActionId::DeskCoWork | ActionId::Celebrate | ActionId::Fussed(_) | ActionId::Greet | ActionId::UndoSympathy | ActionId::Wake);
                assert!(pair[0].0 != pair[1].0 || news, "twice running: {:?}", pair[0].0);
            }
            let _ = cut_early;
        }
    }

    #[test]
    fn left_alone_he_is_never_still_for_long_and_never_repeats() {
        let mut rng = seeded(3);
        let mut b = BrainState::new(14.0);
        let mut seq: Vec<ActionId> = Vec::new();
        run(&mut b, 600.0, &mut rng, |_, w| w.since_input_ms = 5000.0, |_, ev, _| {
            for e in ev {
                if let BrainEvent::PlanStarted(id) = e {
                    seq.push(id.clone());
                }
            }
        });
        assert!(seq.len() > 25);
        for pair in seq.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
        let distinct: std::collections::HashSet<_> = seq.iter().map(std::mem::discriminant).collect();
        assert!(distinct.len() >= 6, "{} kinds", distinct.len());
    }

    #[test]
    fn while_you_draw_he_is_at_his_desk_within_ten_seconds_and_does_not_stay_there_for_good() {
        for seed in [1, 2, 3, 4, 5, 6] {
            let mut rng = seeded(seed);
            let mut b = BrainState::new(11.0);
            // Let him get on with his own day for a while, so he starts from anywhere (asleep, at the window, wherever).
            run(&mut b, 15.0 + seed as f32 * 23.0, &mut rng, |_, w| w.since_input_ms = 5000.0 + seed as f64 * 70_000.0, |_, _, _| {});
            let mut at_desk_by = None;
            let mut away_from_desk = false;
            let mut desk_x = None;
            run(
                &mut b,
                120.0,
                &mut rng,
                |now, w| {
                    // A stroke every couple of seconds, without a break.
                    w.since_input_ms = 0.0;
                    w.since_edit_ms = now % 2000.0;
                    w.stroke_tempo = 4;
                },
                |b, _, now| {
                    let here = b.current_id() == Some(&ActionId::DeskCoWork);
                    if here && at_desk_by.is_none() {
                        at_desk_by = Some(now);
                        desk_x = Some(b.target_x());
                    }
                    if at_desk_by.is_some() && !here {
                        away_from_desk = true;
                    }
                },
            );
            let t = at_desk_by.unwrap_or(f64::INFINITY);
            assert!(t <= 10_000.0, "seed {seed}: reached the desk at {t} ms");
            assert_eq!(desk_x, Some(Spot::Desk.x()));
            assert!(away_from_desk, "seed {seed}: he never looked up from the desk in two minutes of drawing");
            // And once you stop he carries on with his day.
            let mut ids = BTreeSet::new();
            run(&mut b, 120.0, &mut rng, |_, w| w.since_input_ms = 5000.0, |b, _, _| {
                if let Some(id) = b.current_id() {
                    ids.insert(id.clone());
                }
            });
            assert!(ids.len() >= 3, "seed {seed}: {ids:?}");
        }
    }

    #[test]
    fn the_desk_is_left_alone_when_you_ask_him_to() {
        let mut rng = seeded(9);
        let mut b = BrainState::new(11.0);
        let mut desk = 0;
        run(&mut b, 120.0, &mut rng, |now, w| {
            w.since_input_ms = 0.0;
            w.since_edit_ms = now % 2000.0;
            w.stroke_tempo = 4;
            w.coworks = false;
        }, |b, _, _| {
            if b.current_id() == Some(&ActionId::DeskCoWork) {
                desk += 1;
            }
        });
        assert_eq!(desk, 0);
    }

    #[test]
    fn a_long_quiet_puts_him_into_a_deep_sleep_and_you_coming_back_wakes_him_first() {
        let mut rng = seeded(5);
        let mut b = BrainState::new(15.0);
        let took = sleep_deeply(&mut b, &mut rng);
        assert!(took > 100.0, "not before a good while: {took}");
        // He's in it now; you move the mouse.
        let mut order: Vec<ActionId> = Vec::new();
        run(&mut b, 8.0, &mut rng, |_, w| w.since_input_ms = 100.0, |_, ev, _| {
            for e in ev {
                if let BrainEvent::PlanStarted(id) = e {
                    order.push(id.clone());
                }
            }
        });
        assert_eq!(order.first(), Some(&ActionId::Wake), "{order:?}");
    }

    #[test]
    fn drawing_wakes_him_and_then_takes_him_to_his_desk() {
        let mut rng = seeded(2);
        let mut b = BrainState::new(15.0);
        sleep_deeply(&mut b, &mut rng);
        let mut order: Vec<ActionId> = Vec::new();
        run(&mut b, 8.0, &mut rng, |now, w| {
            w.since_input_ms = 0.0;
            w.since_edit_ms = now % 1500.0;
            w.stroke_tempo = 2;
        }, |_, ev, _| {
            for e in ev {
                if let BrainEvent::PlanStarted(id) = e {
                    order.push(id.clone());
                }
            }
        });
        assert_eq!(&order[..2], &[ActionId::Wake, ActionId::DeskCoWork], "{order:?}");
    }

    #[test]
    fn a_scratch_is_answered_at_once_whatever_he_is_doing_and_only_once() {
        let mut rng = seeded(8);
        let mut b = BrainState::new(12.0);
        run(&mut b, 30.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |_, _, _| {});
        let mut answered = Vec::new();
        run(&mut b, 12.0, &mut rng, |now, w| {
            w.since_input_ms = 0.0;
            // The scratch is news for four seconds, as it is in the house.
            w.fuss = Some(FussSeen { kind: Fuss::Stroked, serial: 1, age_ms: now });
        }, |_, ev, now| {
            for e in ev {
                if let BrainEvent::PlanStarted(id @ ActionId::Fussed(_)) = e {
                    answered.push((id.clone(), now));
                }
            }
        });
        assert_eq!(answered.len(), 1, "{answered:?}");
        assert!(answered[0].1 <= 200.0, "answered at {}", answered[0].1);
        // A second one, a new serial, is answered again.
        run(&mut b, 8.0, &mut rng, |now, w| w.fuss = Some(FussSeen { kind: Fuss::Fed, serial: 2, age_ms: now }), |_, ev, _| {
            for e in ev {
                if let BrainEvent::PlanStarted(id @ ActionId::Fussed(_)) = e {
                    answered.push((id.clone(), 0.0));
                }
            }
        });
        assert_eq!(answered.len(), 2);
        assert_eq!(answered[1].0, ActionId::Fussed(Fuss::Fed));
    }

    #[test]
    fn a_save_is_cheered_once_even_in_the_middle_of_drawing() {
        let mut rng = seeded(4);
        let mut b = BrainState::new(12.0);
        let mut cheers = 0;
        run(&mut b, 40.0, &mut rng, |now, w| {
            w.since_input_ms = 0.0;
            w.since_edit_ms = now % 2000.0;
            w.stroke_tempo = 3;
            if now > 20_000.0 {
                w.finished = Some((1, now - 20_000.0));
            }
        }, |_, ev, _| cheers += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::Celebrate))).count());
        assert_eq!(cheers, 1);
    }

    #[test]
    fn a_run_of_undos_gets_a_quiet_peek_and_then_he_leaves_it() {
        let mut rng = seeded(6);
        let mut b = BrainState::new(12.0);
        let mut peeks = 0;
        run(&mut b, 90.0, &mut rng, |_, w| {
            w.since_input_ms = 0.0;
            w.undo_struggling = true;
        }, |_, ev, _| peeks += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::UndoSympathy))).count());
        assert_eq!(peeks, 1, "once for the run, never nagging");
    }

    #[test]
    fn something_new_in_his_room_is_looked_at_soon() {
        let mut rng = seeded(12);
        let mut b = BrainState::new(12.0);
        run(&mut b, 20.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |_, _, _| {});
        assert!(b.novel_ids.is_empty(), "what was already there is not new");
        let mut looked = None;
        run(&mut b, 60.0, &mut rng, |_, w| {
            w.since_input_ms = 3000.0;
            w.wall.push(RoomItem { id: "w3".into(), x: 0.14 });
            w.wall.dedup_by(|a, b| a.id == b.id);
        }, |_, ev, now| {
            for e in ev {
                if let BrainEvent::PlanStarted(ActionId::LookAtFrame(id)) = e {
                    if id == "w3" && looked.is_none() {
                        looked = Some(now);
                    }
                }
            }
        });
        assert!(looked.is_some_and(|t| t < 40_000.0), "{looked:?}");
    }

    #[test]
    fn he_shows_a_thought_when_he_sets_off_and_it_fades_in_and_out() {
        let mut rng = seeded(21);
        let mut b = BrainState::new(12.0);
        let mut shown = 0;
        run(&mut b, 200.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |b, ev, _| {
            shown += ev.iter().filter(|e| matches!(e, BrainEvent::ShowThought(_))).count();
            if let Some((_, a)) = b.thought_shown() {
                assert!((0.0..=1.0).contains(&a));
            }
        });
        assert!(shown >= 8, "{shown}");
        assert_eq!(thought_alpha(THOUGHT_MS), 0.0);
        assert!(thought_alpha(THOUGHT_MS / 2.0) > 0.99);
        assert!(thought_alpha(40.0) < 0.1);
        assert!(thought_alpha(THOUGHT_MS - 125.0) > 0.4 && thought_alpha(THOUGHT_MS - 125.0) < 0.6);
    }

    #[test]
    fn a_trick_is_asked_for_when_he_feels_like_showing_off_and_never_without_one_learned() {
        let mut rng = seeded(31);
        let mut b = BrainState::new(12.0);
        let mut tricks = 0;
        run(&mut b, 1000.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |_, ev, _| tricks += ev.iter().filter(|e| matches!(e, BrainEvent::StartTrick)).count());
        assert!(tricks >= 2, "{tricks}");
        let mut b = BrainState::new(12.0);
        let mut none = 0;
        run(&mut b, 600.0, &mut rng, |_, w| {
            w.since_input_ms = 3000.0;
            w.tricks_known = false;
        }, |_, ev, _| none += ev.iter().filter(|e| matches!(e, BrainEvent::StartTrick)).count());
        assert_eq!(none, 0);
    }

    #[test]
    fn a_trick_he_has_just_done_is_not_done_again_at_once_and_what_he_was_in_the_middle_of_counts_as_done() {
        let mut rng = seeded(31);
        let mut b = BrainState::new(12.0);
        let w = WorldSnapshot { since_input_ms: 3000.0, ..furnished() };
        // Until he wants to show off.
        let mut now = 0.0;
        loop {
            let ev = tick_brain(&mut b, DT, &w, &p(), &mut rng);
            now += DT as f64;
            assert!(now < 900_000.0, "he never showed off");
            if ev.contains(&BrainEvent::StartTrick) {
                break;
            }
        }
        // The room runs the trick, then sits him down.
        b.settle_at(Spot::Middle.x(), 3000.0);
        assert!(b.history.back() == Some(&ActionId::ShowOff));
        let mut again = 0;
        for _ in 0..200 {
            again += tick_brain(&mut b, DT, &w, &p(), &mut rng).iter().filter(|e| matches!(e, BrainEvent::StartTrick)).count();
        }
        assert_eq!(again, 0, "twenty seconds on he has not started another");
    }

    #[test]
    fn nothing_is_owed_after_a_month_away() {
        use crate::app::more6::pet::model::{apply, mood_now, DayCount, Mood, NowCtx, PetEvent, PetState};
        // He is only ever ticked while someone can see him, and a gap is no more than a moment, so a month changes nothing at all.
        let mut rng = seeded(1);
        let mut b = BrainState::new(9.0);
        run(&mut b, 120.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |_, _, _| {});
        let before = b.drives;
        let month_ms = 30.0 * 86_400.0 * 1000.0;
        tick_brain(&mut b, month_ms as f32, &furnished(), &p(), &mut rng);
        assert!(b.drives.is_sane());
        let d = b.drives;
        for dr in super::super::drives::DRIVES {
            assert!((d.get(dr) - before.get(dr)).abs() < 0.2, "{dr:?} did not build up while you were away");
        }
        // Each day he starts afresh from the hour, and thirty of them leave him as sane as the first.
        for day in 0..30 {
            let mut b = BrainState::new((day * 7 % 24) as f32);
            let mut rng = seeded(100 + day as u32);
            run(&mut b, 300.0, &mut rng, busy_user, |b, _, _| assert!(b.drives.is_sane()));
        }
        // How close you are never goes down and nothing he feels is sad after thirty days.
        let pet = PetState { closeness: 123.0, ..Default::default() };
        let out = apply(&pet, &DayCount::default(), &PetEvent::Visited, 30.0 * 86_400_000.0, &jiff::tz::TimeZone::UTC);
        assert!(out.pet.closeness >= 123.0);
        let mood = mood_now(NowCtx { since_input: 0.0, since_edit: f64::INFINITY, playing: false, just_finished: false, just_fussed: false, days_away: 30.0 });
        assert_eq!(mood, Mood::Excited);
    }

    #[test]
    fn every_drive_looks_after_itself_and_none_sits_at_the_top() {
        let mut rng = seeded(77);
        let mut b = BrainState::new(10.0);
        let mut pinned = [0usize; 6];
        let mut n = 0usize;
        run(&mut b, 1000.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |b, _, _| {
            n += 1;
            for (i, d) in super::super::drives::DRIVES.iter().enumerate() {
                if b.drives.get(*d) >= 0.98 {
                    pinned[i] += 1;
                }
            }
        });
        for (i, k) in pinned.iter().enumerate() {
            assert!((*k as f32) < n as f32 * 0.1, "drive {i} was at the top {k} of {n} ticks");
        }
    }

    #[test]
    fn a_sleepy_hour_and_a_lively_one_choose_differently() {
        let count = |hour: f32, id_is: fn(&ActionId) -> bool| {
            let mut rng = seeded(5);
            let mut b = BrainState::new(hour);
            let mut n = 0;
            run(&mut b, 1000.0, &mut rng, |_, w| {
                w.since_input_ms = 20_000.0;
                w.hour = hour;
            }, |_, ev, _| {
                n += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(id) if id_is(id))).count();
            });
            n
        };
        let sleeps = |id: &ActionId| id.is_sleep();
        assert!(count(23.0, sleeps) >= count(9.0, sleeps));
    }

    #[test]
    fn the_cheapest_places_to_look_are_cheap_to_ask_about() {
        // He is asked at two looks a second when resting calmly, and a lot more only while he is setting off or a thought is coming or going.
        let mut rng = seeded(40);
        let mut b = BrainState::new(12.0);
        let (mut fast, mut calm) = (0, 0);
        run(&mut b, 300.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |b, _, _| if b.needs_fast() { fast += 1 } else { calm += 1 });
        assert!(calm > fast, "{calm} calm against {fast} fast");
    }

    #[test]
    fn a_flung_toy_is_chased_at_once_and_once_and_he_lets_it_go_when_the_room_says() {
        let mut rng = seeded(14);
        let mut b = BrainState::new(12.0);
        run(&mut b, 20.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |_, _, _| {});
        let mut started = Vec::new();
        run(&mut b, 6.0, &mut rng, |_, w| {
            w.since_input_ms = 0.0;
            w.toss = Some((1, "eraser".to_string()));
        }, |_, ev, now| {
            for e in ev {
                if let BrainEvent::PlanStarted(id @ ActionId::ChaseToy(_)) = e {
                    started.push((id.clone(), now));
                }
            }
        });
        assert_eq!(started.len(), 1, "{started:?}");
        assert!(started[0].1 <= 200.0, "chased at {} ms", started[0].1);
        assert!(b.is_chasing());
        // Nothing else cuts across it while the room says it is still on, however long that takes.
        run(&mut b, 40.0, &mut rng, |_, w| {
            w.since_input_ms = 0.0;
            w.toss = Some((1, "eraser".to_string()));
        }, |b, _, _| assert!(b.is_chasing()));
        // The room says it is over: he goes back to his own day, and the same fling is not chased again.
        let ev = b.release_chase(&mut rng);
        assert!(ev.iter().any(|e| matches!(e, BrainEvent::PlanEnded(end) if matches!(end.id, ActionId::ChaseToy(_)))));
        assert!(!b.is_chasing());
        let mut again = 0;
        run(&mut b, 10.0, &mut rng, |_, w| w.toss = Some((1, "eraser".to_string())), |_, ev, _| again += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::ChaseToy(_)))).count());
        assert_eq!(again, 0);
        // A new fling is a new chase.
        run(&mut b, 2.0, &mut rng, |_, w| w.toss = Some((2, "eraser".to_string())), |_, ev, _| again += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::ChaseToy(_)))).count());
        assert_eq!(again, 1);
        assert!(b.release_chase(&mut rng).len() == 1 && b.release_chase(&mut rng).is_empty(), "letting go when he isn't chasing does nothing");
    }

    #[test]
    fn a_tossed_treat_comes_before_a_chase_and_ends_when_the_room_says() {
        let mut rng = seeded(15);
        let mut b = BrainState::new(12.0);
        run(&mut b, 10.0, &mut rng, |_, w| {
            w.since_input_ms = 0.0;
            w.toss = Some((1, "eraser".to_string()));
        }, |_, _, _| {});
        assert!(b.is_chasing());
        let mut order = Vec::new();
        run(&mut b, 3.0, &mut rng, |_, w| {
            w.since_input_ms = 0.0;
            w.toss = Some((1, "eraser".to_string()));
            w.treat = Some(1);
        }, |_, ev, _| {
            for e in ev {
                if let BrainEvent::PlanStarted(id) = e {
                    order.push(id.clone());
                }
            }
        });
        assert_eq!(order.first(), Some(&ActionId::CatchTreat), "{order:?}");
        assert_eq!(b.current_id(), Some(&ActionId::CatchTreat));
        b.release_chase(&mut rng);
        assert!(!b.is_chasing());
    }

    #[test]
    fn playing_with_a_toy_gives_it_a_push_every_so_often_and_only_while_he_is_at_it() {
        let mut rng = seeded(16);
        let mut b = BrainState::new(9.0);
        let mut pushes: Vec<(f64, String)> = Vec::new();
        let mut playing_ms = 0.0;
        run(&mut b, 600.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |b, ev, now| {
            if matches!(b.current_id(), Some(ActionId::PlayToy(_))) && b.current.as_ref().is_some_and(|c| c.stage == PlanStage::Perform) {
                playing_ms += DT as f64;
            }
            for e in ev {
                if let BrainEvent::BatToy(id) = e {
                    assert!(matches!(b.current_id(), Some(ActionId::PlayToy(t)) if t == id), "a push outside of playing: {:?}", b.current_id());
                    pushes.push((now, id.clone()));
                }
            }
        });
        assert!(playing_ms > 5000.0, "he never played: {playing_ms}");
        assert!(pushes.len() >= 3, "{pushes:?}");
        assert!(pushes.iter().all(|(_, id)| id == "t1"));
        // Never in a rush: a second and a bit between pushes in the same game.
        for w in pushes.windows(2) {
            let gap = w[1].0 - w[0].0;
            assert!(gap >= 1400.0 || gap > 20_000.0, "{gap}");
        }
    }

    #[test]
    fn how_long_the_hop_over_takes_follows_how_far_it_is() {
        let approach = |from: f32, to: f32| {
            let mut b = BrainState::new(12.0);
            b.settle_at(from, 100.0);
            let mut o = ActionOffer { id: ActionId::Stroll(0), object: RoomObject::Floor, target_x: to, target_y: 0.0, utility: 1.0, priority: Priority::Ambient, min_ms: 3000.0, max_ms: 3000.0, thought: None };
            let w = WorldSnapshot { span_px: 300.0, ..Default::default() };
            let mut ev = Vec::new();
            b.start(o.clone(), &w, &mut seeded(1), &mut ev);
            let near = b.current.as_ref().unwrap().approach_ms;
            o.target_y = 0.22;
            b.settle_at(from, 100.0);
            b.start(o, &w, &mut seeded(1), &mut ev);
            (near, b.current.as_ref().unwrap().approach_ms)
        };
        let (short, short_desk) = approach(0.5, 0.6);
        let (long, _) = approach(0.1, 0.9);
        assert!(long > short * 2.0, "{short} vs {long}");
        assert!(short_desk > short, "the jump up onto the desk takes longer: {short} vs {short_desk}");
        // Already there, no hop at all.
        assert_eq!(approach(0.5, 0.51).0, 0.0);
    }

    #[test]
    fn what_he_plays_follows_where_he_is_in_it() {
        let mut rng = seeded(50);
        let mut b = BrainState::new(12.0);
        b.settle_at(0.9, 100.0);
        let w = WorldSnapshot { since_input_ms: 3000.0, ..furnished() };
        let mut saw_hop = false;
        let mut saw_perform = false;
        for _ in 0..400 {
            tick_brain(&mut b, DT, &w, &p(), &mut rng);
            let beats = b.beats();
            assert!(!beats.is_empty() && b.words().len() > 3);
            match b.current.as_ref().map(|c| c.stage) {
                Some(PlanStage::Approach) => {
                    saw_hop = true;
                    let ms = b.current.as_ref().map_or(0.0, |c| c.approach_ms as f64);
                    assert_eq!(beats[0], Beat::held("hop", ms));
                }
                Some(PlanStage::Perform) => saw_perform = true,
                _ => {}
            }
        }
        assert!(saw_hop && saw_perform);
    }

    #[test]
    fn a_visitor_at_the_window_brings_him_over_at_once_and_the_same_one_is_looked_at_only_once() {
        let mut rng = seeded(21);
        let mut b = BrainState::new(11.0);
        run(&mut b, 12.0, &mut rng, |_, w| w.since_input_ms = 3000.0, |_, _, _| {});
        let mut started = Vec::new();
        let mut shown = Vec::new();
        run(&mut b, 8.0, &mut rng, |_, w| {
            w.since_input_ms = 3000.0;
            w.visitor = Some((1, VisitorKind::Bird, 14.0));
        }, |_, ev, now| {
            for e in ev {
                match e {
                    BrainEvent::PlanStarted(id @ ActionId::WatchVisitor(_)) => started.push((id.clone(), now)),
                    BrainEvent::ShowThought(i) => shown.push(*i),
                    _ => {}
                }
            }
        });
        assert_eq!(started.len(), 1, "{started:?}");
        assert!(started[0].1 <= 1500.0, "went to look at {} ms", started[0].1);
        assert!(shown.contains(&ThoughtIcon::Bird), "a bird in his thought: {shown:?}");
        assert_eq!(b.target_x(), Spot::Window.x());
        // However long it stays, it isn't taken twice; a new one is.
        let mut again = 0;
        run(&mut b, 40.0, &mut rng, |_, w| {
            w.since_input_ms = 3000.0;
            w.visitor = Some((1, VisitorKind::Bird, 14.0));
        }, |_, ev, _| again += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::WatchVisitor(_)))).count());
        assert_eq!(again, 0);
        run(&mut b, 3.0, &mut rng, |_, w| {
            w.since_input_ms = 3000.0;
            w.visitor = Some((2, VisitorKind::Butterfly, 14.0));
        }, |_, ev, _| again += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::WatchVisitor(VisitorKind::Butterfly)))).count());
        assert_eq!(again, 1);
        assert_eq!(b.words().is_empty(), false);
    }

    #[test]
    fn he_does_not_leave_his_desk_for_a_visitor_while_you_are_drawing_hard() {
        let mut rng = seeded(22);
        let mut b = BrainState::new(11.0);
        let drawing = |w: &mut WorldSnapshot| {
            w.since_input_ms = 0.0;
            w.since_edit_ms = 300.0;
            w.stroke_tempo = 4;
        };
        // He settles in at his desk first.
        run(&mut b, 3.0, &mut rng, |_, w| drawing(w), |_, _, _| {});
        assert_eq!(b.current_id(), Some(&ActionId::DeskCoWork));
        // Then something lands on the sill, in the middle of a stroke: he stays where he is.
        let mut watched = 0;
        run(&mut b, 6.0, &mut rng, |_, w| {
            drawing(w);
            w.visitor = Some((1, VisitorKind::Bird, 14.0));
        }, |_, ev, _| watched += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::WatchVisitor(_)))).count());
        assert_eq!(watched, 0);
        assert_eq!(b.current_id(), Some(&ActionId::DeskCoWork));
    }

    #[test]
    fn the_sun_on_his_floor_is_a_place_to_nap_and_it_is_where_the_sun_lands() {
        let d = Drives::for_hour(13.0);
        let w = WorldSnapshot { sunbeam: Some((0.41, 1.0)), since_input_ms: 30_000.0, ..furnished() };
        let offers = collect_offers(&w, &d, &p());
        let sun = offers.iter().find(|o| o.id == ActionId::SunNap).expect("a nap in the sun");
        assert_eq!((sun.target_x, sun.target_y), (0.41, 0.0));
        assert_eq!(sun.object, RoomObject::Sunbeam);
        assert_eq!(sun.id.kind(), Kind::Sleep);
        // No sun, no offer.
        assert!(!collect_offers(&furnished(), &d, &p()).iter().any(|o| o.id == ActionId::SunNap));
        // Sleepier, he fancies it more.
        let tired = Drives { energy: 0.1, ..d };
        let fresh = Drives { energy: 0.95, ..d };
        let u = |dr: &Drives| collect_offers(&w, dr, &p()).iter().find(|o| o.id == ActionId::SunNap).unwrap().utility;
        assert!(u(&tired) > u(&fresh));
    }

    #[test]
    fn left_in_a_sunny_room_he_naps_in_the_sun_now_and_then_and_it_looks_like_a_nap() {
        let mut rng = seeded(23);
        let mut b = BrainState::new(13.0);
        let mut naps = 0;
        let mut asleep_in_it = false;
        run(&mut b, 1200.0, &mut rng, |_, w| {
            w.since_input_ms = 20_000.0;
            w.hour = 13.0;
            w.sunbeam = Some((0.41, 1.0));
        }, |b, ev, _| {
            naps += ev.iter().filter(|e| matches!(e, BrainEvent::PlanStarted(ActionId::SunNap))).count();
            if b.current_id() == Some(&ActionId::SunNap) && b.is_sleeping() {
                asleep_in_it = true;
                assert_eq!(b.target_x(), 0.41);
            }
        });
        assert!(naps >= 1, "never napped in the sun in twenty minutes");
        assert!(asleep_in_it);
    }

    #[test]
    fn what_he_says_about_the_window_follows_what_is_outside() {
        let mut rng = seeded(24);
        let mut b = BrainState::new(11.0);
        let mut said: BTreeSet<&'static str> = BTreeSet::new();
        for (wx, want) in [(Weather::Rain, "rain"), (Weather::Snow, "snow")] {
            let mut found = false;
            for _ in 0..40 {
                run(&mut b, 60.0, &mut rng, |_, w| {
                    w.since_input_ms = 3000.0;
                    w.weather = wx;
                }, |b, _, _| {
                    if b.current_id() == Some(&ActionId::LookOut) {
                        let t = b.words();
                        said.insert(t);
                        found |= t.to_lowercase().contains(want);
                    }
                });
                if found {
                    break;
                }
            }
            assert!(found, "he never said anything about the {want}: {said:?}");
        }
    }

    #[test]
    fn the_props_out_in_his_room_each_get_a_turn_and_none_that_are_put_away_do() {
        use super::super::props::PROPS;
        for seed in [2, 5, 9] {
            let mut rng = seeded(seed);
            let mut b = BrainState::new(11.0);
            let mut did = std::collections::BTreeSet::new();
            run(&mut b, 1500.0, &mut rng, |_, w| {
                w.props = PROPS.to_vec();
                w.since_input_ms = 8000.0;
            }, |_, ev, _| {
                for e in ev {
                    if let BrainEvent::PlanStarted(id) = e {
                        did.insert(id.clone());
                    }
                }
            });
            for want in [ActionId::LaunchPaperPlane, ActionId::WaterSprout, ActionId::WarmPawsAtMug, ActionId::FlipSketchbook, ActionId::AdmireMiniEasel] {
                assert!(did.contains(&want), "seed {seed}: he never got round to {want:?}");
            }
        }
        // With them put away he never reaches for one.
        let mut rng = seeded(3);
        let mut b = BrainState::new(11.0);
        run(&mut b, 600.0, &mut rng, |_, w| w.since_input_ms = 8000.0, |_, ev, _| {
            for e in ev {
                if let BrainEvent::PlanStarted(id) = e {
                    assert!(!matches!(id, ActionId::LaunchPaperPlane | ActionId::WaterSprout | ActionId::WarmPawsAtMug | ActionId::FlipSketchbook | ActionId::AdmireMiniEasel | ActionId::FocusAtDesk), "{id:?}");
                }
            }
        });
    }

    #[test]
    fn a_focus_sprint_keeps_him_at_his_desk_the_whole_time_and_lets_him_go_when_it_is_over() {
        let mut rng = seeded(4);
        let mut b = BrainState::new(14.0);
        run(&mut b, 40.0, &mut rng, |_, _| {}, |_, _, _| {});
        let mut at_desk_since = None;
        let mut left = false;
        run(&mut b, 300.0, &mut rng, |_, w| {
            w.focus = true;
            w.since_input_ms = 30_000.0;
        }, |b, _, now| {
            let here = b.current_id() == Some(&ActionId::FocusAtDesk);
            if here && at_desk_since.is_none() {
                at_desk_since = Some(now);
            }
            if at_desk_since.is_some() && !here {
                left = true;
            }
        });
        assert!(at_desk_since.is_some_and(|t| t < 15_000.0), "he gets to his desk quickly: {at_desk_since:?}");
        assert!(!left, "and stays there");
        // Over, he goes back to his own day.
        let mut other = false;
        run(&mut b, 120.0, &mut rng, |_, w| w.since_input_ms = 10_000.0, |b, _, _| {
            if b.current_id().is_some_and(|id| *id != ActionId::FocusAtDesk) {
                other = true;
            }
        });
        assert!(other);
    }
}
