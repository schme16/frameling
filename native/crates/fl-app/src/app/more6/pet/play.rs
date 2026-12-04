//! Playing with him. The room as it moves: Quill's body and his toys (`physics.rs`), the little things that drift off them
//! (`particles.rs`), and the games you can play, all in one place with no window in it:
//!
//! * **Rubbing** him. Dragging over his head or belly makes hearts, and every so often counts as a stroke; over the pencils on his back
//!   he gets ticklish and hops.
//! * **Fetch.** Pick a toy up, fling it, and he chases it and bats it back. While you and he keep it going, a count builds up (a rally).
//!   It stops quietly when the toy comes to rest: nothing is lost, nothing is owed.
//! * **A treat.** Toss him the colour you are drawing with and he hops over to catch it and eat it.
//!
//! Everything here is pure (the panel feeds it the pointer and the time) so a whole game of fetch is a unit test.

use super::particles::{Kind as Spark, Particles};
use super::physics::*;
use super::potter::Spot;
use egui::Color32;

/// The ball he always has, so there is something to throw from the first day.
pub const BALL_ID: &str = "eraser";
/// The colour you tossed him, while it is in the air.
pub const TREAT_ID: &str = "treat";
/// The paper plane he launches himself.
pub const PLANE_ID: &str = "plane";
/// How close to his head or belly the pointer has to be for a rub to count.
pub const HEART_EVERY_PX: f32 = 36.0;
pub const PET_EVERY_PX: f32 = 140.0;
/// How much rubbing the pencils on his back takes to tickle him.
pub const TICKLE_PX: f32 = 40.0;
/// How long after the last rub he still counts as being rubbed, in seconds.
const RUBBING_S: f32 = 0.45;
/// A toy has to hit the floor at least this hard (pixels a second) to be heard.
pub const BOUNCE_HEARD: f32 = 150.0;

// ---------------------------------------------------------------- rubbing

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    Head,
    Belly,
    /// The pencils on his back.
    Back,
}

/// Which part of him a spot is on. `u` and `v` are how far across and down his picture it is, 0 to 1, for him facing right (the way he is
/// drawn); a spot on the left-facing picture is mirrored by the caller. Nothing for the bit of air round him.
pub fn rub_zone(u: f32, v: f32) -> Option<Zone> {
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    if u < 0.42 {
        // The pencils fan out behind him, from his shoulders to his tail.
        return (0.1..0.8).contains(&v).then_some(Zone::Back);
    }
    if v < 0.07 || u > 0.98 {
        return None;
    }
    Some(if v < 0.62 { Zone::Head } else { Zone::Belly })
}

/// What a bit of rubbing earned.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RubOut {
    pub hearts: u32,
    pub pets: u32,
    pub tickle: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Rub {
    heart_px: f32,
    pet_px: f32,
    back_px: f32,
    since_s: f32,
    tickle_cd: f32,
    /// Whether the pointer is going over him now.
    pub down: bool,
}

impl Rub {
    /// A new rub starts from nothing.
    pub fn begin(&mut self) {
        self.heart_px = 0.0;
        self.pet_px = 0.0;
        self.back_px = 0.0;
        self.since_s = 0.0;
        self.down = true;
    }

    pub fn end(&mut self) {
        self.down = false;
    }

    /// The pointer moved `px` over `zone`.
    pub fn drag(&mut self, zone: Option<Zone>, px: f32) -> RubOut {
        let mut out = RubOut::default();
        let px = if px.is_finite() { px.clamp(0.0, 400.0) } else { 0.0 };
        match zone {
            Some(Zone::Head) | Some(Zone::Belly) => {
                self.since_s = 0.0;
                self.heart_px += px;
                self.pet_px += px;
                while self.heart_px >= HEART_EVERY_PX {
                    self.heart_px -= HEART_EVERY_PX;
                    out.hearts += 1;
                }
                while self.pet_px >= PET_EVERY_PX {
                    self.pet_px -= PET_EVERY_PX;
                    out.pets += 1;
                }
            }
            Some(Zone::Back) => {
                self.back_px += px;
                if self.back_px >= TICKLE_PX && self.tickle_cd <= 0.0 {
                    self.back_px = 0.0;
                    self.tickle_cd = 3.0;
                    out.tickle = true;
                }
            }
            None => {}
        }
        out
    }

    pub fn step(&mut self, dt: f32) {
        self.since_s += dt;
        self.tickle_cd = (self.tickle_cd - dt).max(0.0);
    }

    /// He is being rubbed right now: the pointer is down over him and has been going over his head or belly lately.
    pub fn active(&self) -> bool {
        self.down && self.since_s < RUBBING_S
    }
}

// ---------------------------------------------------------------- the pointer's last few frames, and the rally

/// The pointer's last five frames while something is held, so letting go sends it off at the speed the hand had.
#[derive(Clone, Debug, Default)]
pub struct Flick {
    s: Vec<(f64, f32, f32)>,
}

impl Flick {
    pub fn push(&mut self, t: f64, x: f32, y: f32) {
        if self.s.len() >= 5 {
            self.s.remove(0);
        }
        self.s.push((t, x, y));
    }

    pub fn velocity(&self) -> (f32, f32) {
        fling_velocity(&self.s)
    }
}

/// How many times in a row you and he have kept a toy going.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rally {
    pub count: u32,
    owner: Option<String>,
}

impl Rally {
    /// One more touch (a fling of yours, a bat of his) on this toy. Another toy starts again from one.
    pub fn touch(&mut self, id: &str) -> u32 {
        if self.owner.as_deref() != Some(id) {
            self.owner = Some(id.to_string());
            self.count = 0;
        }
        self.count += 1;
        self.count
    }

    /// The toy came to rest: it stops, quietly. Gives back how long it had been.
    pub fn rest(&mut self) -> u32 {
        let n = self.count;
        self.count = 0;
        self.owner = None;
        n
    }

    /// The count to show: nothing until it has been batted back and forth at least once.
    pub fn shown(&self) -> Option<u32> {
        (self.count >= 2).then_some(self.count)
    }

    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }
}

// ---------------------------------------------------------------- the room

/// Whose turn it is with the toy.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Turn {
    /// He is after it.
    Quill,
    /// It is on your side: you have to catch it and throw it again.
    You,
}

#[derive(Clone, Debug)]
struct Chase {
    id: String,
    turn: Turn,
    /// How long the toy has lain still on your turn, in seconds.
    linger: f32,
    /// A game he plays on his own with nobody throwing: how many more times he fetches it and bats it back. 0 for a game of yours.
    solo: u8,
}

/// What happened in a step that the panel should know about.
#[derive(Clone, PartialEq, Debug)]
pub enum SimEvent {
    /// You let a toy go: the rally is now this.
    Fling { rally: u32 },
    /// He batted it back: the rally is now this.
    Bat { rally: u32 },
    /// He nudged a toy about on his own.
    SoloBat,
    /// He caught the colour you tossed and ate it.
    Eaten { colour: String },
    /// The toy came to rest and the rally ended, at this many.
    RallyEnded { count: u32 },
    /// He is done going after the toy.
    ChaseOver,
    /// A toy hit the floor, this hard (pixels a second): for the sound of it.
    ToyBounce { speed: f32 },
}

/// What a step is told.
#[derive(Clone, Copy, Debug)]
pub struct StepIn {
    pub dt: f32,
    /// Where he is going, if nothing else has him: how far along the room in pixels and how high up.
    pub goal: (f32, f32),
    /// Reduced motion: nothing arcs, bounces or hops.
    pub still: bool,
    /// Where the pointer is in the room.
    pub pointer: Option<(f32, f32)>,
    /// He is free to go after things (no trick, door or nap has him).
    pub free: bool,
}

pub struct RoomSim {
    pub b: Bounds,
    pub body: QuillBody,
    pub toys: Vec<ToyBody>,
    pub parts: Particles,
    pub rally: Rally,
    pub rub: Rub,
    /// Go up each time you fling a toy or toss a treat, so the brain answers each once.
    pub fling_n: u64,
    pub treat_n: u64,
    /// How long he has left of eating, and of a swat, in seconds.
    pub eating_s: f32,
    pub swat_s: f32,
    held: Option<(String, Flick)>,
    chase: Option<Chase>,
    /// A toy he is making his way to for a nudge, and how long he keeps trying.
    play: Option<(String, f32)>,
    bat_cd: f32,
    /// How long the treat has been in the air, in seconds: he can't snatch it as it leaves the floor.
    treat_age: f32,
    rest_s: f32,
    had_look: bool,
    pointer_x: Option<f32>,
}

impl RoomSim {
    pub fn new(w: f32) -> RoomSim {
        let b = Bounds { w: w.max(2.0 * super::room::HALF + 10.0) };
        let mut ball = ToyBody::new(BALL_ID, ToyKind::EraserBall, b.x_of(0.64), 0.0);
        ball.wake();
        RoomSim { body: QuillBody::new(b.x_of(Spot::Middle.x())), toys: vec![ball], parts: Particles::new(), rally: Rally::default(), rub: Rub::default(), fling_n: 0, treat_n: 0, eating_s: 0.0, swat_s: 0.0, held: None, chase: None, play: None, bat_cd: 0.0, treat_age: 0.0, rest_s: 0.0, had_look: false, pointer_x: None, b }
    }

    /// The room is a different width now: everything keeps its place along it.
    pub fn resize(&mut self, w: f32) {
        let w = w.max(2.0 * super::room::HALF + 10.0);
        if (w - self.b.w).abs() < 0.5 {
            return;
        }
        let old = self.b.w;
        self.b.w = w;
        self.body.x = rescale(self.body.x, old, w);
        let (lo, hi) = self.b.quill_range();
        self.body.x = self.body.x.clamp(lo, hi);
        for t in &mut self.toys {
            t.x = rescale(t.x, old, w).clamp(t.radius, w - t.radius);
            t.wake();
        }
    }

    /// Your newest sprite is a toy on his floor: it drops in when there is a new one, and goes when there isn't one any more.
    pub fn sync_sprite(&mut self, id: Option<&str>) {
        let cur = self.toys.iter().position(|t| t.kind == ToyKind::Sprite);
        match (id, cur) {
            (Some(i), Some(k)) if self.toys[k].id == i => {}
            (Some(i), cur) => {
                if let Some(k) = cur {
                    self.drop_toy(k);
                }
                let mut t = ToyBody::new(i, ToyKind::Sprite, self.b.x_of(super::made::TOY_X), 70.0);
                t.wake();
                self.toys.push(t);
            }
            (None, Some(k)) => self.drop_toy(k),
            (None, None) => {}
        }
    }

    fn drop_toy(&mut self, k: usize) {
        let id = self.toys.remove(k).id;
        if self.held.as_ref().is_some_and(|(h, _)| *h == id) {
            self.held = None;
        }
        if self.chase.as_ref().is_some_and(|c| c.id == id) {
            self.chase = None;
        }
        if self.rally.owner() == Some(id.as_str()) {
            self.rally.rest();
        }
    }

    pub fn toy(&self, id: &str) -> Option<&ToyBody> {
        self.toys.iter().find(|t| t.id == id)
    }

    fn toy_mut(&mut self, id: &str) -> Option<&mut ToyBody> {
        self.toys.iter_mut().find(|t| t.id == id)
    }

    /// The toy under a spot in the room, the one on top first. A treat in the air can't be picked up.
    #[cfg(test)]
    pub fn toy_at(&self, x: f32, y: f32) -> Option<&ToyBody> {
        self.toys.iter().rev().filter(|t| t.kind != ToyKind::Treat).find(|t| (t.x - x).abs() <= t.radius + 3.0 && (t.y - y).abs() <= t.radius + 3.0)
    }

    pub fn holding(&self) -> Option<&str> {
        self.held.as_ref().map(|(i, _)| i.as_str())
    }

    pub fn chasing(&self) -> bool {
        self.chase.is_some()
    }

    pub fn treat_active(&self) -> bool {
        self.toys.iter().any(|t| t.kind == ToyKind::Treat)
    }

    /// Something is still moving or fading, so the room needs drawing again soon.
    pub fn animating(&self) -> bool {
        !self.body.at_rest() || self.toys.iter().any(|t| t.moving()) || !self.parts.is_empty() || self.eating_s > 0.0 || self.swat_s > 0.0 || self.rub.active()
    }

    // ---- what you do

    /// You pick a toy up.
    pub fn grab(&mut self, id: &str, t: f64) {
        let Some(toy) = self.toy_mut(id) else { return };
        toy.grabbed = true;
        let (x, y) = (toy.x, toy.y);
        let mut f = Flick::default();
        f.push(t, x, y);
        self.held = Some((id.to_string(), f));
        // It's on your side while you've got it.
        if let Some(c) = &mut self.chase {
            if c.id == id {
                c.turn = Turn::You;
                c.linger = 0.0;
            }
        }
    }

    /// You carry what you hold to `(x, y)`.
    pub fn drag(&mut self, x: f32, y: f32, t: f64, dt: f32) {
        let b = self.b;
        let Some((id, _)) = &self.held else { return };
        let id = id.clone();
        if let Some(toy) = self.toys.iter_mut().find(|k| k.id == id) {
            toy.hold(x, y, dt, &b);
            let (tx, ty) = (toy.x, toy.y);
            if let Some((_, f)) = &mut self.held {
                f.push(t, tx, ty);
            }
        }
    }

    /// You let go. It flies off at the speed your hand had; with reduced motion it is simply put down where it is. A toy starts a game of
    /// fetch, a treat gets him going after it.
    pub fn release(&mut self, still: bool) -> Vec<SimEvent> {
        let mut ev = Vec::new();
        let Some((id, flick)) = self.held.take() else { return ev };
        let b = self.b;
        let (vx, vy) = if still { (0.0, 0.0) } else { flick.velocity() };
        let Some(toy) = self.toys.iter_mut().find(|k| k.id == id) else { return ev };
        let kind = toy.kind;
        toy.release(vx, vy);
        toy.wake();
        if still {
            toy.y = support(toy.x, &b) + toy.radius;
            toy.vx = 0.0;
            toy.vy = 0.0;
        }
        if kind == ToyKind::Treat {
            self.treat_n += 1;
            self.treat_age = 0.0;
            return ev;
        }
        if still {
            return ev;
        }
        let count = self.rally.touch(&id);
        self.fling_n += 1;
        self.chase = Some(Chase { id, turn: Turn::Quill, linger: 0.0, solo: 0 });
        ev.push(SimEvent::Fling { rally: count });
        ev
    }

    /// You press a toy without moving it: it hops.
    pub fn poke(&mut self, id: &str, still: bool, rng: &mut dyn FnMut() -> f64) {
        if still {
            return;
        }
        if let Some(t) = self.toy_mut(id) {
            if t.grabbed {
                return;
            }
            t.wake();
            t.release((rng() as f32 - 0.5) * 120.0, 260.0);
        }
    }

    /// A colour is in your hand over his room: it hangs there until you let go.
    pub fn hold_treat(&mut self, colour: &str, x: f32, y: f32, t: f64) {
        if self.treat_active() {
            return;
        }
        let mut toy = ToyBody::new(TREAT_ID, ToyKind::Treat, x, y);
        toy.colour = Some(colour.to_string());
        toy.grabbed = true;
        let mut f = Flick::default();
        f.push(t, x, y);
        self.toys.push(toy);
        self.held = Some((TREAT_ID.to_string(), f));
        self.treat_age = 0.0;
    }

    /// A colour tossed in from the floor at `from_x`, to come down somewhere near him but not on him.
    pub fn toss_treat(&mut self, colour: &str, from_x: f32, rng: &mut dyn FnMut() -> f64) {
        if self.treat_active() {
            return;
        }
        let side = if rng() < 0.5 { -1.0 } else { 1.0 };
        let want = self.body.x + side * (70.0 + 70.0 * rng() as f32);
        let (lo, hi) = self.b.quill_range();
        let to = if want < lo || want > hi { self.body.x - side * (70.0 + 50.0 * rng() as f32) } else { want }.clamp(lo - 6.0, hi + 6.0);
        let from = from_x.clamp(10.0, self.b.w - 10.0);
        let (vx, vy) = toss_velocity(from, to, 96.0 + 24.0 * rng() as f32);
        let mut toy = ToyBody::new(TREAT_ID, ToyKind::Treat, from, 6.0);
        toy.colour = Some(colour.to_string());
        toy.release(vx, vy);
        toy.wake();
        self.toys.push(toy);
        self.treat_n += 1;
        self.treat_age = 0.0;
    }

    /// His ball tossed in from the door side, towards him. For when there is no pointer to throw with.
    pub fn throw_ball(&mut self) -> Vec<SimEvent> {
        let from = self.b.w - 30.0;
        let to = self.body.x;
        let (vx, vy) = arc_to(from, to, 300.0);
        let Some(ball) = self.toy_mut(BALL_ID) else { return Vec::new() };
        ball.grabbed = false;
        ball.x = from;
        ball.y = 80.0;
        ball.wake();
        ball.release(vx, vy);
        if self.held.as_ref().is_some_and(|(i, _)| i == BALL_ID) {
            self.held = None;
        }
        let count = self.rally.touch(BALL_ID);
        self.fling_n += 1;
        self.chase = Some(Chase { id: BALL_ID.to_string(), turn: Turn::Quill, linger: 0.0, solo: 0 });
        vec![SimEvent::Fling { rally: count }]
    }

    /// He launches his paper plane from his paws, across the room, and goes after it: he bats it back once and it settles. It is a
    /// game on his own, so it never counts towards a rally. False when the plane is already out or something else has him chasing.
    pub fn launch_plane(&mut self, rng: &mut dyn FnMut() -> f64) -> bool {
        if self.chase.is_some() || self.toys.iter().any(|t| t.id == PLANE_ID || t.kind == ToyKind::Treat) {
            return false;
        }
        let dir = if self.body.x < self.b.w / 2.0 { 1.0 } else { -1.0 };
        let from = (self.body.x + dir * 26.0).clamp(10.0, self.b.w - 10.0);
        let mut t = ToyBody::new(PLANE_ID, ToyKind::PaperPlane, from, self.body.y + 52.0);
        t.wake();
        t.release(dir * (230.0 + 70.0 * rng() as f32), 90.0 + 50.0 * rng() as f32);
        self.toys.push(t);
        self.fling_n += 1;
        // He throws it and watches it fly before he goes to bat it, so the flight is seen.
        self.bat_cd = 2.4;
        self.swat_s = 0.4;
        self.body.hop_in_place(10.0);
        self.chase = Some(Chase { id: PLANE_ID.to_string(), turn: Turn::Quill, linger: 0.0, solo: 1 });
        true
    }

    /// His mind has him nudging a toy: he makes his way over and gives it a push.
    pub fn play_with(&mut self, id: &str) {
        if self.chase.is_none() && self.toy(id).is_some() {
            self.play = Some((id.to_string(), 2.6));
        }
    }

    /// What the brain is told about the last toy flung: a number for the fling, and which toy.
    pub fn toss_seen(&self) -> Option<(u64, String)> {
        self.chase.as_ref().map(|c| (self.fling_n, c.id.clone()))
    }

    /// What the brain is told about a treat in the room: a number for the toss. Not while it is still in your hand.
    pub fn treat_seen(&self) -> Option<u64> {
        self.toys.iter().any(|t| t.kind == ToyKind::Treat && !t.grabbed).then_some(self.treat_n)
    }

    /// The toys that are lying about, for him to want to play with: their places along the room, 0 to 1.
    pub fn resting_toys(&self) -> Vec<(String, f32)> {
        self.toys.iter().filter(|t| t.kind != ToyKind::Treat && t.id != PLANE_ID && t.at_rest()).map(|t| (t.id.clone(), self.b.frac_of(t.x))).collect()
    }

    /// You carried a treat in and then took it back out of the room: it is gone.
    pub fn cancel_treat(&mut self) {
        self.toys.retain(|t| t.kind != ToyKind::Treat);
        if self.held.as_ref().is_some_and(|(i, _)| i == TREAT_ID) {
            self.held = None;
        }
    }

    /// He is done going after toys.
    pub fn end_chase(&mut self) {
        self.chase = None;
        self.play = None;
    }

    /// Where his mouth is, for eating.
    pub fn mouth(&self) -> (f32, f32) {
        (self.body.x + if self.body.facing_left { -18.0 } else { 18.0 }, self.body.y + 30.0)
    }

    // ---- time

    /// Lives `s.dt` seconds.
    pub fn step(&mut self, s: StepIn, rng: &mut dyn FnMut() -> f64) -> Vec<SimEvent> {
        let mut ev = Vec::new();
        let dt = if s.dt.is_finite() { s.dt.clamp(0.0, MAX_STEP_S) } else { 0.0 };
        let b = self.b;
        self.bat_cd = (self.bat_cd - dt).max(0.0);
        self.treat_age += dt;
        self.eating_s = (self.eating_s - dt).max(0.0);
        self.swat_s = (self.swat_s - dt).max(0.0);
        self.rub.step(dt);
        self.pointer_x = s.pointer.map(|p| p.0);
        if let Some((_, ttl)) = &mut self.play {
            *ttl -= dt;
        }
        if self.play.as_ref().is_some_and(|(_, ttl)| *ttl <= 0.0) {
            self.play = None;
        }
        let mut hardest = 0.0f32;
        for t in &mut self.toys {
            t.step(dt, &b);
            // A treat is eaten, not bounced; its sound is the crunch.
            if t.kind != ToyKind::Treat {
                hardest = hardest.max(t.impact);
            }
            t.impact = 0.0;
        }
        if hardest > BOUNCE_HEARD {
            ev.push(SimEvent::ToyBounce { speed: hardest });
        }
        self.rally_rests(dt, &mut ev);
        // Where he goes: after the treat, after the toy, or where his mind has him.
        let mut goal = (s.goal.0, s.goal.1, Gait::Easy);
        let mut looking: Option<f32> = s.pointer.map(|p| p.0);
        if s.free && !s.still {
            if let Some((g, look)) = self.go_after(dt, rng, &mut ev) {
                goal = g;
                looking = look.or(looking);
            }
        } else if s.free {
            // Reduced motion: no chasing, no batting: a toy put down is just a toy put down.
            self.chase = None;
            self.play = None;
        }
        // He stays put while you are stroking him.
        if self.rub.active() {
            goal = (self.body.x, self.body.y, Gait::Easy);
        }
        self.body.go_to(goal.0, goal.1, goal.2, &b);
        if let Some(x) = looking {
            if !self.had_look && s.pointer.is_some() {
                self.body.kick(-0.02, 0.05);
            }
            self.body.look_at(x);
        }
        self.had_look = s.pointer.is_some();
        for e in self.body.step(dt, &b, s.still) {
            if let BodyEvent::Landed { impact } = e {
                if impact > 380.0 {
                    self.parts.spawn(Spark::Dust, self.body.x - 12.0, self.body.y, 1, rng, s.still);
                    self.parts.spawn(Spark::Dust, self.body.x + 12.0, self.body.y, 1, rng, s.still);
                }
            }
        }
        self.parts.step(dt);
        ev
    }

    /// The rally ends when the toy lies still. A game on your side of the room ends with it.
    fn rally_rests(&mut self, dt: f32, ev: &mut Vec<SimEvent>) {
        let Some(owner) = self.rally.owner().map(str::to_string) else {
            self.rest_s = 0.0;
            return;
        };
        let b = self.b;
        let still = self.toy(&owner).is_none_or(|t| t.at_rest() || t.slow(&b));
        if still {
            self.rest_s += dt;
        } else {
            self.rest_s = 0.0;
        }
        if self.rest_s > 0.5 {
            self.rest_s = 0.0;
            let n = self.rally.rest();
            if n > 0 {
                ev.push(SimEvent::RallyEnded { count: n });
            }
        }
    }

    fn reach(&self, t: &ToyBody) -> bool {
        (t.x - self.body.x).abs() < 46.0 && t.y <= self.body.y + 66.0 && t.y >= self.body.y - 12.0
    }

    /// The pointer position to bat back towards: where you are, unless you are right on top of him, then the far side of the room.
    fn bat_target(&self, toy_x: f32, pointer: Option<f32>) -> f32 {
        match pointer {
            Some(p) if (p - self.body.x).abs() > 70.0 => p,
            _ => {
                if toy_x < self.b.w / 2.0 {
                    self.b.w - 40.0
                } else {
                    40.0
                }
            }
        }
    }

    /// His own mind or a toy or a treat has him. Gives back where he is headed and what he is looking at, or nothing when it hasn't.
    fn go_after(&mut self, dt: f32, rng: &mut dyn FnMut() -> f64, ev: &mut Vec<SimEvent>) -> Option<((f32, f32, Gait), Option<f32>)> {
        let b = self.b;
        // A treat in the air comes first.
        if let Some(k) = self.toys.iter().position(|t| t.kind == ToyKind::Treat && !t.grabbed) {
            let t = self.toys[k].clone();
            let aim = if t.in_the_air(&b) { landing(&t, &b).0 } else { t.x };
            let y = support(aim, &b);
            if self.reach(&t) && (self.treat_age > 0.4 || t.grabbed) {
                // Caught.
                let colour = t.colour.clone().unwrap_or_default();
                self.toys.remove(k);
                self.eating_s = 1.1;
                let (mx, my) = self.mouth();
                let c = parse_colour(&colour);
                self.parts.spawn(Spark::Crumb(c), mx, my, 9, rng, false);
                self.parts.spawn(Spark::Sparkle(c), mx, my + 6.0, 5, rng, false);
                self.body.hop_in_place(10.0);
                ev.push(SimEvent::Eaten { colour });
                return Some(((self.body.x, self.body.y, Gait::Easy), Some(t.x)));
            }
            return Some(((aim, y, Gait::Chase), Some(t.x)));
        }
        if self.eating_s > 0.0 {
            return Some(((self.body.x, self.body.y, Gait::Easy), None));
        }
        if let Some(c) = self.chase.clone() {
            let Some(t) = self.toy(&c.id).cloned() else {
                self.chase = None;
                ev.push(SimEvent::ChaseOver);
                return None;
            };
            match c.turn {
                Turn::You => {
                    if t.at_rest() {
                        let l = c.linger + dt;
                        if l > 1.2 && c.solo > 0 {
                            // Nobody to throw it back, so he fetches it again himself.
                            self.chase = Some(Chase { turn: Turn::Quill, linger: 0.0, solo: c.solo - 1, ..c });
                            return Some(((self.body.x, self.body.y, Gait::Easy), Some(t.x)));
                        }
                        if l > 1.2 {
                            self.chase = None;
                            if c.id == PLANE_ID {
                                // The plane has had its flight: it folds away with a little sparkle.
                                self.parts.spawn(Spark::Sparkle(Color32::from_rgb(0xff, 0xfd, 0xf6)), t.x, t.y, 5, rng, false);
                                self.toys.retain(|k| k.id != PLANE_ID);
                            }
                            ev.push(SimEvent::ChaseOver);
                            return None;
                        }
                        self.chase = Some(Chase { linger: l, ..c });
                    } else {
                        self.chase = Some(Chase { linger: 0.0, ..c });
                    }
                    // He stays where he is and watches it.
                    return Some(((self.body.x, self.body.y, Gait::Easy), Some(t.x)));
                }
                Turn::Quill => {
                    if t.grabbed {
                        return Some(((self.body.x, self.body.y, Gait::Easy), Some(t.x)));
                    }
                    let aim = if t.in_the_air(&b) { landing(&t, &b).0 } else { t.x };
                    if self.reach(&t) && self.bat_cd <= 0.0 {
                        let target = self.bat_target(t.x, self.pointer_x);
                        let (vx, vy) = bat_velocity(t.x, target, 0.9);
                        if let Some(toy) = self.toy_mut(&c.id) {
                            toy.release(vx, vy);
                            toy.wake();
                        }
                        self.bat_cd = 0.5;
                        self.swat_s = 0.35;
                        self.body.hop_in_place(14.0);
                        let (mx, my) = self.mouth();
                        self.parts.spawn(Spark::Sparkle(Color32::from_rgb(0xf5, 0xc5, 0x42)), mx, my, 4, rng, false);
                        // His own game with the plane is no rally.
                        let n = if c.id == PLANE_ID { 0 } else { self.rally.touch(&c.id) };
                        self.chase = Some(Chase { turn: Turn::You, linger: 0.0, ..c });
                        ev.push(SimEvent::Bat { rally: n });
                        return Some(((self.body.x, self.body.y, Gait::Easy), Some(t.x)));
                    }
                    let (lo, hi) = b.quill_range();
                    let ax = aim.clamp(lo, hi);
                    return Some(((ax, support(ax, &b), Gait::Chase), Some(t.x)));
                }
            }
        }
        if let Some((id, _)) = self.play.clone() {
            let Some(t) = self.toy(&id).cloned() else {
                self.play = None;
                return None;
            };
            if t.grabbed {
                self.play = None;
                return None;
            }
            if self.reach(&t) && self.bat_cd <= 0.0 && !t.in_the_air(&b) {
                // A nudge, off to whichever side has more room.
                let target = if t.x < b.w / 2.0 { t.x + 110.0 } else { t.x - 110.0 };
                let (vx, vy) = bat_velocity(t.x, target, 0.15 + 0.2 * rng() as f32);
                if let Some(toy) = self.toy_mut(&id) {
                    toy.release(vx, vy);
                    toy.wake();
                }
                self.bat_cd = 0.8;
                self.swat_s = 0.3;
                self.body.hop_in_place(9.0);
                self.play = None;
                ev.push(SimEvent::SoloBat);
                return Some(((self.body.x, self.body.y, Gait::Easy), Some(t.x)));
            }
            // He stands a little way from it, on the side he is on.
            let off = if self.body.x < t.x { -30.0 } else { 30.0 };
            let (lo, hi) = b.quill_range();
            return Some((((t.x + off).clamp(lo, hi), 0.0, Gait::Easy), Some(t.x)));
        }
        None
    }
}

/// A colour as the drawing writes it, as something to draw.
pub fn parse_colour(c: &str) -> Color32 {
    let h = c.trim_start_matches('#');
    let p = |i: usize, n: usize| u8::from_str_radix(h.get(i..i + n)?, 16).ok();
    let out = match h.len() {
        3 => (|| Some(Color32::from_rgb(p(0, 1)? * 17, p(1, 1)? * 17, p(2, 1)? * 17)))(),
        6 | 8 => (|| Some(Color32::from_rgb(p(0, 2)?, p(2, 2)?, p(4, 2)?)))(),
        _ => None,
    };
    out.unwrap_or(Color32::from_rgb(0xf5, 0xa5, 0x24))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::more6::pet::potter::seeded;

    fn sim() -> RoomSim {
        RoomSim::new(320.0)
    }

    fn tick(s: &mut RoomSim, rng: &mut dyn FnMut() -> f64, pointer: Option<(f32, f32)>) -> Vec<SimEvent> {
        let goal = (s.b.x_of(Spot::Middle.x()), 0.0);
        s.step(StepIn { dt: 1.0 / 60.0, goal, still: false, pointer, free: true }, rng)
    }

    fn run(s: &mut RoomSim, rng: &mut dyn FnMut() -> f64, secs: f32) -> Vec<SimEvent> {
        let mut all = Vec::new();
        for _ in 0..(secs * 60.0) as usize {
            all.extend(tick(s, rng, None));
        }
        all
    }

    // ---- rubbing

    #[test]
    fn his_head_and_belly_are_for_stroking_and_the_pencils_on_his_back_are_for_tickling() {
        assert_eq!(rub_zone(0.7, 0.4), Some(Zone::Head));
        assert_eq!(rub_zone(0.7, 0.8), Some(Zone::Belly));
        assert_eq!(rub_zone(0.2, 0.4), Some(Zone::Back));
        assert_eq!(rub_zone(0.2, 0.95), None, "below the pencils is air");
        assert_eq!(rub_zone(0.7, 0.02), None);
        assert_eq!(rub_zone(-0.1, 0.5), None);
        assert_eq!(rub_zone(0.5, 1.5), None);
    }

    #[test]
    fn a_heart_every_thirty_six_pixels_and_a_stroke_every_hundred_and_forty() {
        let mut r = Rub::default();
        r.begin();
        let (mut hearts, mut pets) = (0, 0);
        for _ in 0..70 {
            let o = r.drag(Some(Zone::Head), 4.0);
            hearts += o.hearts;
            pets += o.pets;
        }
        // 280 pixels.
        assert_eq!(hearts, 7, "280 / 36");
        assert_eq!(pets, 2, "280 / 140");
        // Over his belly counts the same, and a big jump counts every one it passed.
        let o = r.drag(Some(Zone::Belly), 150.0);
        assert!(o.hearts >= 4 && o.pets >= 1);
        // Nothing over the air.
        let o = r.drag(None, 500.0);
        assert_eq!(o, RubOut::default());
    }

    #[test]
    fn the_pencils_on_his_back_make_him_hop_but_not_again_at_once() {
        let mut r = Rub::default();
        r.begin();
        let mut tickles = 0;
        for _ in 0..40 {
            if r.drag(Some(Zone::Back), 5.0).tickle {
                tickles += 1;
            }
        }
        assert_eq!(tickles, 1, "once, then he's had enough for a bit");
        r.step(3.5);
        assert!(r.drag(Some(Zone::Back), 50.0).tickle);
        // A rub over his back is no stroke.
        let o = Rub::default().drag(Some(Zone::Back), 300.0);
        assert_eq!((o.hearts, o.pets), (0, 0));
    }

    #[test]
    fn he_counts_as_being_rubbed_only_while_the_pointer_is_down_and_going_over_him() {
        let mut r = Rub::default();
        assert!(!r.active());
        r.begin();
        r.drag(Some(Zone::Head), 5.0);
        assert!(r.active());
        r.step(0.6);
        assert!(!r.active());
        r.drag(Some(Zone::Head), 5.0);
        r.end();
        assert!(!r.active());
    }

    // ---- the rally

    #[test]
    fn a_rally_counts_touches_shows_from_two_and_ends_quietly() {
        let mut r = Rally::default();
        assert_eq!(r.shown(), None);
        assert_eq!(r.touch("ball"), 1);
        assert_eq!(r.shown(), None, "one fling is not a rally");
        assert_eq!(r.touch("ball"), 2);
        assert_eq!(r.shown(), Some(2));
        r.touch("ball");
        assert_eq!(r.rest(), 3);
        assert_eq!((r.count, r.shown(), r.owner()), (0, None, None));
        // Another toy starts again.
        r.touch("ball");
        r.touch("ball");
        assert_eq!(r.touch("sprite"), 1);
    }

    #[test]
    fn the_last_five_frames_of_the_hand_are_what_it_is_thrown_with() {
        let mut f = Flick::default();
        for i in 0..9 {
            f.push(i as f64 * 0.02, 100.0 + (i * i) as f32, 40.0);
        }
        let (vx, vy) = f.velocity();
        // The last five frames only: x goes 116, 125, 136, 149, 164 over 0.08 s.
        assert!((vx - (164.0 - 116.0) / 0.08).abs() < 1.0, "{vx}");
        assert_eq!(vy, 0.0);
        assert_eq!(Flick::default().velocity(), (0.0, 0.0));
    }

    // ---- fetch

    /// A game of fetch, played by a person who throws the ball back whenever it is on their side and stops after `throws` throws.
    fn play_fetch(throws: usize, seed: u32) -> (Vec<SimEvent>, RoomSim) {
        let mut s = sim();
        let mut rng = seeded(seed);
        run(&mut s, &mut rng, 1.5);
        let mut ev = Vec::new();
        let mut t = 0.0f64;
        let mut thrown = 0;
        let mut frames = 0;
        // Pick it up and fling it at the far wall.
        let pick = |s: &mut RoomSim, t: f64| {
            let (x, y) = { let b = s.toy(BALL_ID).unwrap(); (b.x, b.y) };
            s.grab(BALL_ID, t);
            s.drag(x, y, t, 1.0 / 60.0);
        };
        pick(&mut s, t);
        let fling = |s: &mut RoomSim, t: &mut f64| -> Vec<SimEvent> {
            // The hand sweeps right to left over a tenth of a second.
            let (x0, y0) = { let b = s.toy(BALL_ID).unwrap(); (b.x, b.y) };
            for i in 1..=5 {
                *t += 0.02;
                s.drag(x0 - 8.0 * i as f32, y0 + 4.0 * i as f32, *t, 0.02);
            }
            s.release(false)
        };
        ev.extend(fling(&mut s, &mut t));
        thrown += 1;
        while frames < 60 * 40 {
            frames += 1;
            t += 1.0 / 60.0;
            let e = tick(&mut s, &mut rng, Some((20.0, 60.0)));
            let batted = e.iter().any(|x| matches!(x, SimEvent::Bat { .. }));
            ev.extend(e);
            // You catch it as soon as he has batted it back, and throw it again.
            if batted && thrown < throws {
                // It's on its way to you: you reach up and grab it a moment later.
                for _ in 0..24 {
                    t += 1.0 / 60.0;
                    ev.extend(tick(&mut s, &mut rng, Some((20.0, 60.0))));
                }
                if s.toy(BALL_ID).is_some_and(|b| !b.at_rest()) {
                    pick(&mut s, t);
                    ev.extend(fling(&mut s, &mut t));
                    thrown += 1;
                }
            }
            if ev.iter().any(|x| matches!(x, SimEvent::RallyEnded { .. })) {
                break;
            }
        }
        (ev, s)
    }

    #[test]
    fn he_chases_a_flung_toy_and_bats_it_back_and_the_rally_counts_every_touch() {
        let (ev, _) = play_fetch(3, 4);
        let flings: Vec<u32> = ev.iter().filter_map(|e| if let SimEvent::Fling { rally } = e { Some(*rally) } else { None }).collect();
        let bats: Vec<u32> = ev.iter().filter_map(|e| if let SimEvent::Bat { rally } = e { Some(*rally) } else { None }).collect();
        assert!(!bats.is_empty(), "he never batted it back: {ev:?}");
        assert_eq!(flings[0], 1, "your first fling");
        assert_eq!(bats[0], 2, "his first bat");
        assert!(flings.len() >= 2, "you threw it again: {ev:?}");
        // Every touch is one more than the last.
        let mut all: Vec<u32> = ev.iter().filter_map(|e| match e { SimEvent::Fling { rally } | SimEvent::Bat { rally } => Some(*rally), _ => None }).collect();
        all.dedup();
        assert!(all.windows(2).all(|w| w[1] == w[0] + 1), "{all:?}");
        assert!(*all.last().unwrap() >= 3, "{all:?}");
    }

    #[test]
    fn when_the_toy_comes_to_rest_the_rally_ends_and_so_does_the_chase_and_nothing_is_lost() {
        let (ev, mut s) = play_fetch(1, 9);
        assert!(ev.iter().any(|e| matches!(e, SimEvent::RallyEnded { count } if *count >= 2)), "{ev:?}");
        let mut rng = seeded(3);
        let more = run(&mut s, &mut rng, 4.0);
        assert!(more.iter().any(|e| *e == SimEvent::ChaseOver) || !s.chasing(), "he gave it up");
        assert_eq!(s.rally.count, 0);
        assert!(!s.chasing());
    }

    #[test]
    fn he_stays_in_the_room_whatever_is_thrown_and_he_is_never_still_when_something_is_in_the_air() {
        let mut s = sim();
        let mut rng = seeded(2);
        for (i, (vx, vy)) in [(900.0, 600.0), (-1100.0, 100.0), (50.0, 1100.0)].into_iter().enumerate() {
            s.grab(BALL_ID, 0.0);
            s.toy_mut(BALL_ID).unwrap().vx = 0.0;
            let b = s.toy(BALL_ID).unwrap().clone();
            s.drag(b.x, b.y, 0.0, 1.0 / 60.0);
            if let Some((_, f)) = &mut s.held {
                f.s.clear();
                f.push(0.0, 0.0, 0.0);
                f.push(0.05, vx * 0.05, vy * 0.05);
            }
            s.release(false);
            for _ in 0..(60 * 14) {
                tick(&mut s, &mut rng, None);
                let t = s.toy(BALL_ID).unwrap();
                assert!(t.x >= t.radius - 0.01 && t.x <= s.b.w - t.radius + 0.01 && t.y <= CEILING, "throw {i}: ball at {} {}", t.x, t.y);
                let (lo, hi) = s.b.quill_range();
                assert!(s.body.x >= lo - 0.01 && s.body.x <= hi + 0.01 && s.body.y >= 0.0 && s.body.y <= CEILING);
            }
        }
    }

    #[test]
    fn with_reduced_motion_a_toy_is_just_put_down_and_he_does_not_go_after_it() {
        let mut s = sim();
        let mut rng = seeded(1);
        s.grab(BALL_ID, 0.0);
        s.drag(150.0, 120.0, 0.0, 0.02);
        s.drag(170.0, 130.0, 0.05, 0.02);
        let ev = s.release(true);
        assert!(ev.is_empty());
        let t = s.toy(BALL_ID).unwrap();
        assert_eq!((t.vx, t.vy), (0.0, 0.0));
        assert!((t.y - t.radius).abs() < 0.01, "put down on the floor, not dropped from the air");
        for _ in 0..120 {
            s.step(StepIn { dt: 1.0 / 60.0, goal: (s.b.x_of(0.52), 0.0), still: true, pointer: None, free: true }, &mut rng);
        }
        assert!(!s.chasing() && s.rally.count == 0);
        assert!(s.parts.is_empty());
        assert!(s.body.at_rest());
    }

    // ---- the treat

    #[test]
    fn a_tossed_colour_arcs_into_the_room_and_he_hops_to_it_and_eats_it() {
        let mut s = sim();
        let mut rng = seeded(7);
        run(&mut s, &mut rng, 1.0);
        s.toss_treat("#e5484d", 160.0, &mut rng);
        assert!(s.treat_active() && s.treat_n == 1);
        let mut eaten = None;
        let mut peak: f32 = 0.0;
        for i in 0..(60 * 8) {
            let ev = tick(&mut s, &mut rng, None);
            if let Some(t) = s.toy(TREAT_ID) {
                peak = peak.max(t.y);
            }
            if let Some(SimEvent::Eaten { colour }) = ev.into_iter().find(|e| matches!(e, SimEvent::Eaten { .. })) {
                eaten = Some((colour, i));
                break;
            }
        }
        let (colour, at) = eaten.expect("he never caught it");
        assert_eq!(colour, "#e5484d");
        assert!(peak > 60.0, "it went up in an arc: {peak}");
        assert!(at < 60 * 6, "caught within six seconds, at frame {at}");
        assert!(!s.treat_active() && s.eating_s > 0.0);
        // Crumbs of that colour, and sparkles.
        assert!(s.parts.items().iter().filter(|p| matches!(p.kind, Spark::Crumb(c) if c == parse_colour("#e5484d"))).count() >= 5);
        assert!(s.parts.items().iter().any(|p| matches!(p.kind, Spark::Sparkle(_))));
    }

    #[test]
    fn he_stays_where_he_is_while_you_stroke_him() {
        let mut s = sim();
        let mut rng = seeded(1);
        run(&mut s, &mut rng, 1.0);
        let x = s.body.x;
        s.rub.begin();
        s.rub.drag(Some(Zone::Head), 10.0);
        for _ in 0..20 {
            s.step(StepIn { dt: 1.0 / 60.0, goal: (s.b.x_of(Spot::Bowl.x()), 0.0), still: false, pointer: None, free: true }, &mut rng);
            s.rub.drag(Some(Zone::Head), 5.0);
        }
        assert!((s.body.x - x).abs() < 0.5, "he did not wander off: {} to {}", x, s.body.x);
    }

    #[test]
    fn a_second_treat_while_one_is_flying_is_not_thrown() {
        let mut s = sim();
        let mut rng = seeded(7);
        s.toss_treat("#fff", 100.0, &mut rng);
        s.toss_treat("#000", 100.0, &mut rng);
        assert_eq!(s.toys.iter().filter(|t| t.kind == ToyKind::Treat).count(), 1);
        assert_eq!(s.treat_n, 1);
    }

    #[test]
    fn a_treat_carried_in_by_hand_hangs_until_you_let_go_and_then_flies() {
        let mut s = sim();
        let mut rng = seeded(7);
        s.hold_treat("#3b82f6", 200.0, 90.0, 0.0);
        assert_eq!(s.holding(), Some(TREAT_ID));
        s.drag(210.0, 95.0, 0.05, 0.05);
        s.drag(230.0, 100.0, 0.10, 0.05);
        assert!(tick(&mut s, &mut rng, None).is_empty());
        assert!(s.toy(TREAT_ID).unwrap().grabbed, "he waits while it's in your hand");
        let ev = s.release(false);
        assert!(ev.is_empty(), "a treat is not a rally");
        assert_eq!(s.treat_n, 1);
        assert!(!s.toy(TREAT_ID).unwrap().grabbed);
        assert_eq!(s.rally.count, 0);
    }

    // ---- his own play and the room

    #[test]
    fn nudging_a_toy_on_his_own_walks_over_and_pushes_it_without_starting_a_rally() {
        let mut s = sim();
        let mut rng = seeded(3);
        run(&mut s, &mut rng, 2.0);
        let before = s.toy(BALL_ID).unwrap().x;
        let mut nudged = false;
        for _ in 0..(60 * 6) {
            s.play_with(BALL_ID);
            if tick(&mut s, &mut rng, None).contains(&SimEvent::SoloBat) {
                nudged = true;
                break;
            }
        }
        assert!(nudged);
        run(&mut s, &mut rng, 0.5);
        assert!((s.toy(BALL_ID).unwrap().x - before).abs() > 5.0, "the ball moved");
        assert_eq!(s.rally.count, 0);
    }

    #[test]
    fn your_sprite_drops_in_as_a_toy_and_goes_when_it_goes() {
        let mut s = sim();
        s.sync_sprite(Some("s1"));
        assert_eq!(s.toys.len(), 2);
        assert!(s.toy("s1").unwrap().y > 30.0, "it drops in");
        s.sync_sprite(Some("s1"));
        assert_eq!(s.toys.len(), 2, "the same one is not added twice");
        s.sync_sprite(Some("s2"));
        assert_eq!(s.toys.len(), 2, "a newer one replaces it");
        assert!(s.toy("s2").is_some() && s.toy("s1").is_none());
        s.sync_sprite(None);
        assert_eq!(s.toys.len(), 1);
        assert!(s.toy(BALL_ID).is_some(), "his ball is always there");
    }

    #[test]
    fn the_ball_is_there_on_the_first_day_and_can_be_picked_up_by_clicking_on_it() {
        let mut s = sim();
        let mut rng = seeded(1);
        run(&mut s, &mut rng, 1.0);
        let b = s.toy(BALL_ID).unwrap().clone();
        assert!(s.toy_at(b.x, b.y).is_some_and(|t| t.id == BALL_ID));
        assert!(s.toy_at(b.x + 60.0, b.y).is_none());
        s.poke(BALL_ID, false, &mut rng);
        assert!(s.toy(BALL_ID).unwrap().vy > 100.0);
    }

    #[test]
    fn the_room_resizing_keeps_everything_in_it_and_in_proportion() {
        let mut s = sim();
        let mut rng = seeded(1);
        run(&mut s, &mut rng, 1.0);
        let f = s.b.frac_of(s.toy(BALL_ID).unwrap().x);
        s.resize(520.0);
        run(&mut s, &mut rng, 1.0);
        let g = s.b.frac_of(s.toy(BALL_ID).unwrap().x);
        assert!((f - g).abs() < 0.08, "{f} vs {g}");
        s.resize(200.0);
        let (lo, hi) = s.b.quill_range();
        assert!(s.body.x >= lo && s.body.x <= hi);
        for t in &s.toys {
            assert!(t.x >= t.radius && t.x <= 200.0 - t.radius);
        }
    }

    #[test]
    fn he_is_never_asked_to_go_after_anything_when_he_is_not_free() {
        let mut s = sim();
        let mut rng = seeded(1);
        s.toss_treat("#fff", 100.0, &mut rng);
        let g = (s.b.x_of(Spot::Bed.x()), 0.0);
        for _ in 0..60 * 3 {
            s.step(StepIn { dt: 1.0 / 60.0, goal: g, still: false, pointer: None, free: false }, &mut rng);
        }
        assert!(s.treat_active(), "he didn't touch it");
        assert!((s.body.x - g.0).abs() < 1.0, "he went where he was sent");
    }

    #[test]
    fn what_the_brain_is_told_is_what_is_in_the_room() {
        let mut s = sim();
        let mut rng = seeded(1);
        run(&mut s, &mut rng, 1.0);
        assert_eq!(s.toss_seen(), None);
        assert_eq!(s.treat_seen(), None);
        assert_eq!(s.resting_toys().len(), 1, "the ball is lying there");
        s.throw_ball();
        assert_eq!(s.toss_seen(), Some((1, BALL_ID.to_string())));
        assert!(s.resting_toys().is_empty(), "a flying ball is not something to play with");
        s.hold_treat("#fff", 100.0, 80.0, 0.0);
        assert_eq!(s.treat_seen(), None, "not while it is still in your hand");
        s.cancel_treat();
        assert!(!s.treat_active() && s.holding().is_none());
        s.toss_treat("#fff", 100.0, &mut rng);
        assert_eq!(s.treat_seen(), Some(1));
    }

    #[test]
    fn colours_are_read_as_the_drawing_writes_them() {
        assert_eq!(parse_colour("#e5484d"), Color32::from_rgb(0xe5, 0x48, 0x4d));
        assert_eq!(parse_colour("#f00"), Color32::from_rgb(0xff, 0, 0));
        assert_eq!(parse_colour("#12345678"), Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(parse_colour("nonsense"), Color32::from_rgb(0xf5, 0xa5, 0x24));
    }

    // ---- the paper plane

    #[test]
    fn he_launches_his_paper_plane_goes_after_it_bats_it_and_it_folds_away_with_no_rally() {
        let mut s = sim();
        let mut rng = seeded(3);
        let seen_before = s.fling_n;
        assert!(s.launch_plane(&mut rng));
        assert_eq!(s.fling_n, seen_before + 1, "the brain is told, as it is for a throw");
        assert!(s.toss_seen().is_some_and(|(_, id)| id == PLANE_ID));
        assert!(!s.launch_plane(&mut rng), "one plane at a time");
        let mut ev = Vec::new();
        for _ in 0..(40.0 * 60.0) as usize {
            ev.extend(tick(&mut s, &mut rng, None));
            if !s.chasing() {
                break;
            }
        }
        assert!(ev.iter().any(|e| matches!(e, SimEvent::Bat { rally: 0 })), "he batted it back at least once, and it is no rally: {ev:?}");
        assert!(ev.contains(&SimEvent::ChaseOver));
        assert!(!s.chasing());
        assert!(s.toy(PLANE_ID).is_none(), "it folds away when it has had its flight");
        assert!(s.rally.shown().is_none());
        assert!(s.resting_toys().iter().all(|(id, _)| id != PLANE_ID));
        // The ball is still his, and the plane can go again.
        assert!(s.toy(BALL_ID).is_some() && s.launch_plane(&mut rng));
    }
}
