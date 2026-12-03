//! Where things are in his room and how they move: Quill's hops and his squash and stretch, and the toys he plays with. Pure maths over
//! plain numbers, no window and no clock, so a whole afternoon of hopping and flinging is a unit test.
//!
//! The room is measured in pixels from its left wall (`x`) and up from the floor line his feet stand on (`y`). Everything that moves stays
//! inside it: he is kept clear of the walls by half his width, and a toy by its own radius.

use super::potter::Spot;
use super::room::{HALF, ROOM_H};

/// How hard a hop of his is pulled back down, in pixels a second a second.
pub const GRAVITY: f32 = 920.0;
/// Toys fall a little slower than he does, so a tossed ball hangs in the air.
pub const TOY_GRAVITY: f32 = 680.0;
/// How far a hop of his goes at most when he's just getting about.
pub const MAX_HOP: f32 = 84.0;
/// How far a hop goes when he's after something.
pub const CHASE_HOP: f32 = 124.0;
/// Closer than this and he waddles in little steps rather than hopping.
pub const WADDLE: f32 = 30.0;
/// How far away he can be and still jump up onto the desk.
pub const JUMP_REACH: f32 = 40.0;
/// The top of his desk, up from the floor line.
pub const DESK_Y: f32 = 22.0;
/// Half the width of the desk.
pub const DESK_HALF: f32 = 27.0;
/// How high the room goes above the floor line.
pub const CEILING: f32 = ROOM_H - 16.0;
/// How long he crouches before a hop on his own, in seconds, and how long a landing squashes before the next hop of a chain.
pub const WINDUP_S: f32 = 0.07;
pub const LAND_S: f32 = 0.045;
/// The spring that brings his squash and stretch back to 1.
/// How fast a toy loses sideways speed in the air, per second.
const AIR: f32 = 0.25;
const STIFFNESS: f32 = 180.0;
const DAMPING: f32 = 14.0;
/// The most a single step is lived through, in seconds: a long gap (a hidden window) isn't caught up on.
pub const MAX_STEP_S: f32 = 0.1;

/// How wide the room is, which is all the room-sized sums need.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds {
    pub w: f32,
}

impl Bounds {
    /// Where along the room (in pixels) a spot is, the same place `room::x_of` puts it.
    pub fn x_of(&self, frac: f32) -> f32 {
        HALF + (self.w - 2.0 * HALF).max(0.0) * frac
    }

    /// How far along (0 to 1) he is at `x`.
    pub fn frac_of(&self, x: f32) -> f32 {
        ((x - HALF) / (self.w - 2.0 * HALF).max(1.0)).clamp(0.0, 1.0)
    }

    pub fn quill_range(&self) -> (f32, f32) {
        (HALF, (self.w - HALF).max(HALF))
    }

    /// The top of the desk: where it starts, where it stops and how high it is.
    pub fn desk(&self) -> (f32, f32, f32) {
        let c = self.x_of(Spot::Desk.x());
        (c - DESK_HALF, c + DESK_HALF, DESK_Y)
    }

    /// The height he stands at for a spot that is `frac` of the way along, when the thing he is doing there is up on the desk.
    pub fn perch_at(&self, frac: f32) -> f32 {
        if (frac - Spot::Desk.x()).abs() < 0.004 {
            DESK_Y
        } else {
            0.0
        }
    }
}

/// How the room's width changed: where something at `x` is now, kept where it belongs in the room.
pub fn rescale(x: f32, old_w: f32, new_w: f32) -> f32 {
    if old_w <= 1.0 || new_w <= 1.0 {
        return x;
    }
    x * new_w / old_w
}

// ---------------------------------------------------------------- hops

/// One hop: where it ends up and how far above the higher of its two ends it goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hop {
    pub to_x: f32,
    pub to_y: f32,
    pub rise: f32,
}

/// The shape of one hop in the air: how long it takes and how fast it leaves.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flight {
    pub t: f32,
    pub vx: f32,
    pub vy: f32,
}

/// The parabola from one place to another that goes `rise` above the higher of them.
pub fn flight(x0: f32, y0: f32, x1: f32, y1: f32, rise: f32) -> Flight {
    let top = y0.max(y1) + rise.max(1.0);
    let tu = (2.0 * (top - y0) / GRAVITY).sqrt();
    let td = (2.0 * (top - y1) / GRAVITY).sqrt();
    let t = (tu + td).max(0.05);
    Flight { t, vx: (x1 - x0) / t, vy: GRAVITY * tu }
}

/// How he gets about: a gentle hop, or flat out after something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gait {
    Easy,
    Chase,
}

impl Gait {
    fn max_hop(self) -> f32 {
        match self {
            Gait::Easy => MAX_HOP,
            Gait::Chase => CHASE_HOP,
        }
    }
}

/// The next hop from `(x, y)` on the way to `(gx, gy)`: little steps when it's close, equal hops across the room, a run up and a jump to
/// get on the desk, and a hop off it.
pub fn next_hop(x: f32, y: f32, gx: f32, gy: f32, gait: Gait) -> Hop {
    let dx = gx - x;
    let (adx, s) = (dx.abs(), if dx < 0.0 { -1.0 } else { 1.0 });
    let max = gait.max_hop();
    if gy > y + 0.5 {
        // Up. From too far away he gets to a good place to jump from first.
        if adx > JUMP_REACH {
            let step = (adx - JUMP_REACH * 0.75).min(max);
            return Hop { to_x: x + s * step, to_y: y, rise: 4.0 + 0.2 * step };
        }
        return Hop { to_x: gx, to_y: gy, rise: 14.0 };
    }
    if gy < y - 0.5 {
        // Down: off the desk, in as few hops as it takes.
        let n = (adx / max).ceil().max(1.0);
        let len = adx / n;
        let last = n <= 1.0;
        return Hop { to_x: if last { gx } else { x + s * len }, to_y: gy, rise: 8.0 + 0.1 * len };
    }
    if adx <= WADDLE && gait == Gait::Easy {
        return Hop { to_x: gx, to_y: gy, rise: 2.5 + 0.05 * adx };
    }
    let n = (adx / max).ceil().max(1.0);
    let len = adx / n;
    Hop { to_x: if n <= 1.0 { gx } else { x + s * len }, to_y: y, rise: 4.0 + 0.2 * len }
}

/// Every hop it takes to get there, in order.
pub fn plan(x: f32, y: f32, gx: f32, gy: f32, gait: Gait) -> Vec<Hop> {
    let (mut cx, mut cy) = (x, y);
    let mut out = Vec::new();
    while ((gx - cx).abs() >= 1.0 || (gy - cy).abs() >= 0.5) && out.len() < 24 {
        let h = next_hop(cx, cy, gx, gy, gait);
        out.push(h);
        (cx, cy) = (h.to_x, h.to_y);
    }
    out
}

/// How long it takes to get from one place to another, in milliseconds: the crouch, every hop and every landing. The brain uses it to know
/// how long to give him to arrive.
pub fn travel_ms(dx: f32, dy: f32, gait: Gait) -> f32 {
    let hops = plan(0.0, 0.0, dx, dy, gait);
    let (mut x, mut y) = (0.0, 0.0);
    let mut s = WINDUP_S;
    for h in &hops {
        s += flight(x, y, h.to_x, h.to_y, h.rise).t + LAND_S;
        (x, y) = (h.to_x, h.to_y);
    }
    if hops.is_empty() {
        return 0.0;
    }
    (s - LAND_S) * 1000.0
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Ground,
    Windup(f32),
    Landing(f32),
    Air { f: Flight, t: f32, from: (f32, f32), to: (f32, f32) },
}

/// What happened to his body in a step.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BodyEvent {
    /// He left the ground.
    Launched,
    /// He came down, with how hard.
    Landed { impact: f32 },
    /// He got where he was going.
    Arrived,
}

/// His body: where he is, how he is moving, and how squashed or stretched he is.
#[derive(Clone, Debug)]
pub struct QuillBody {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub facing_left: bool,
    /// How wide and how tall he is drawn, 1 when he's himself.
    pub sx: f32,
    pub sy: f32,
    /// The place he is looking at, in the room.
    pub gaze_x: f32,
    pub grounded: bool,
    sxv: f32,
    syv: f32,
    goal: Option<(f32, f32)>,
    gait: Gait,
    phase: Phase,
    chain: bool,
    /// Counts up with every hop, so the picture can start its hop clip afresh each time.
    pub hops: u32,
    /// How high his hops go and how briskly he gets on with them, as multiples of the usual. His personality sets them; 1 is the usual.
    rise_mul: f32,
    pace: f32,
}

impl QuillBody {
    pub fn new(x: f32) -> QuillBody {
        QuillBody { x, y: 0.0, vx: 0.0, vy: 0.0, facing_left: false, sx: 1.0, sy: 1.0, gaze_x: x, grounded: true, sxv: 0.0, syv: 0.0, goal: None, gait: Gait::Easy, phase: Phase::Ground, chain: false, hops: 0, rise_mul: 1.0, pace: 1.0 }
    }

    /// How he hops: higher or lower, brisker or slower, as multiples of the usual (see `Personality::hop_style`). Kept near the usual so he
    /// is still plainly himself, whatever it is given.
    pub fn set_style(&mut self, rise: f32, pace: f32) {
        self.rise_mul = if rise.is_finite() { rise.clamp(0.7, 1.4) } else { 1.0 };
        self.pace = if pace.is_finite() { pace.clamp(0.8, 1.25) } else { 1.0 };
    }

    /// Sets him off for somewhere. Does nothing if he is already going there.
    pub fn go_to(&mut self, x: f32, y: f32, gait: Gait, b: &Bounds) {
        let (lo, hi) = b.quill_range();
        let g = (x.clamp(lo, hi), y.clamp(0.0, CEILING));
        self.gait = gait;
        if self.goal == Some(g) {
            return;
        }
        if self.goal.is_none() && (g.0 - self.x).abs() < 1.0 && (g.1 - self.y).abs() < 0.5 && matches!(self.phase, Phase::Ground) {
            return;
        }
        self.goal = Some(g);
    }

    /// Puts him there at once, standing.
    pub fn snap_to(&mut self, x: f32, y: f32) {
        self.x = x;
        self.y = y;
        self.vx = 0.0;
        self.vy = 0.0;
        self.goal = None;
        self.phase = Phase::Ground;
        self.grounded = true;
        self.chain = false;
        (self.sx, self.sy, self.sxv, self.syv) = (1.0, 1.0, 0.0, 0.0);
    }

    /// He is crouching, in the air or landing: the picture should be a hop, not a stand.
    pub fn hopping(&self) -> bool {
        !matches!(self.phase, Phase::Ground)
    }

    /// He still has somewhere to be.
    pub fn travelling(&self) -> bool {
        self.goal.is_some() || self.hopping()
    }

    /// Whether he is quite settled: nothing moving and no squash left, so nothing needs drawing again.
    pub fn at_rest(&self) -> bool {
        !self.travelling() && (self.sx - 1.0).abs() < 0.004 && (self.sy - 1.0).abs() < 0.004 && self.sxv.abs() < 0.05 && self.syv.abs() < 0.05
    }

    /// A jump on the spot: up and down again where he stands. Does nothing in the middle of another one.
    pub fn hop_in_place(&mut self, rise: f32) {
        if !matches!(self.phase, Phase::Ground | Phase::Landing(_)) {
            return;
        }
        let f = flight(self.x, self.y, self.x, self.y, rise);
        self.launch(f, (self.x, self.y), (self.x, self.y));
    }

    /// A push on his shape: `dx` wider and `dy` taller than he is, springing back.
    pub fn kick(&mut self, dx: f32, dy: f32) {
        self.sx = (self.sx + dx).clamp(0.6, 1.4);
        self.sy = (self.sy + dy).clamp(0.6, 1.4);
    }

    /// Turns him to look at `x`, when he is standing about and it is clearly to one side.
    pub fn look_at(&mut self, x: f32) {
        self.gaze_x = x;
        if self.grounded && !self.travelling() && (x - self.x).abs() > 14.0 {
            self.facing_left = x < self.x;
        }
    }

    fn launch(&mut self, f: Flight, from: (f32, f32), to: (f32, f32)) {
        self.phase = Phase::Air { f, t: 0.0, from, to };
        self.grounded = false;
        self.hops = self.hops.wrapping_add(1);
        if (to.0 - from.0).abs() > 0.5 {
            self.facing_left = to.0 < from.0;
        }
        // Stretched going up.
        self.sy = 1.0 + (0.1 + f.vy / 1400.0).min(0.22);
        self.sx = (2.0 - self.sy).clamp(0.8, 1.0);
        (self.sxv, self.syv) = (0.0, 0.0);
        self.vx = f.vx;
        self.vy = f.vy;
    }

    /// Lives `dt` seconds. With `still` (reduced motion) he is simply wherever he's going and stays there.
    pub fn step(&mut self, dt: f32, b: &Bounds, still: bool) -> Vec<BodyEvent> {
        let mut ev = Vec::new();
        let (lo, hi) = b.quill_range();
        if still {
            if let Some((gx, gy)) = self.goal.take() {
                self.snap_to(gx, gy);
                ev.push(BodyEvent::Arrived);
            } else {
                self.snap_to(self.x.clamp(lo, hi), self.y);
            }
            return ev;
        }
        let mut left = if dt.is_finite() { dt.clamp(0.0, MAX_STEP_S) } else { 0.0 };
        while left > 0.0 {
            let h = left.min(1.0 / 120.0);
            left -= h;
            self.sub(h, b, &mut ev);
        }
        self.x = self.x.clamp(lo, hi);
        self.y = self.y.clamp(0.0, CEILING);
        ev
    }

    fn spring(&mut self, h: f32) {
        for (s, v) in [(&mut self.sx, &mut self.sxv), (&mut self.sy, &mut self.syv)] {
            let a = -STIFFNESS * (*s - 1.0) - DAMPING * *v;
            *v += a * h;
            *s += *v * h;
        }
    }

    fn sub(&mut self, h: f32, b: &Bounds, ev: &mut Vec<BodyEvent>) {
        match self.phase {
            Phase::Windup(rem) => {
                let h = h * self.pace;
                // A crouch, held, and no springing back until he's gone.
                self.sy = 0.86;
                self.sx = 1.08;
                (self.sxv, self.syv) = (0.0, 0.0);
                let rem = rem - h;
                if rem > 0.0 {
                    self.phase = Phase::Windup(rem);
                } else {
                    self.phase = Phase::Ground;
                    self.chain = true;
                    self.begin_hop(b, ev);
                }
            }
            Phase::Landing(rem) => {
                self.spring(h);
                let rem = rem - h * self.pace;
                if rem > 0.0 {
                    self.phase = Phase::Landing(rem);
                } else {
                    self.phase = Phase::Ground;
                    self.chain = self.goal.is_some();
                }
            }
            Phase::Air { f, t, from, to } => {
                self.spring(h);
                let t = t + h * self.pace;
                if t >= f.t {
                    self.x = to.0;
                    self.y = to.1;
                    let impact = (f.vy - GRAVITY * f.t).abs();
                    self.vx = 0.0;
                    self.vy = 0.0;
                    self.grounded = true;
                    // Squashed by how hard it was.
                    let d = (impact / 1800.0).clamp(0.04, 0.26);
                    self.sy = 1.0 - d;
                    self.sx = 1.0 + 0.8 * d;
                    (self.sxv, self.syv) = (0.0, 0.0);
                    self.phase = Phase::Landing(LAND_S);
                    ev.push(BodyEvent::Landed { impact });
                } else {
                    self.x = from.0 + f.vx * t;
                    self.y = from.1 + f.vy * t - 0.5 * GRAVITY * t * t;
                    self.vx = f.vx;
                    self.vy = f.vy - GRAVITY * t;
                    self.phase = Phase::Air { f, t, from, to };
                }
            }
            Phase::Ground => {
                self.spring(h);
                self.vx = 0.0;
                self.vy = 0.0;
                self.grounded = true;
                self.begin_hop(b, ev);
            }
        }
    }

    /// On the ground with nothing in the air: either he's there, or he sets off (crouching first, unless he is already hopping along).
    fn begin_hop(&mut self, _b: &Bounds, ev: &mut Vec<BodyEvent>) {
        let Some((gx, gy)) = self.goal else {
            self.chain = false;
            return;
        };
        if (gx - self.x).abs() < 1.0 && (gy - self.y).abs() < 0.5 {
            self.x = gx;
            self.y = gy;
            self.goal = None;
            self.chain = false;
            ev.push(BodyEvent::Arrived);
            return;
        }
        if !self.chain {
            self.phase = Phase::Windup(WINDUP_S);
            return;
        }
        let hop = next_hop(self.x, self.y, gx, gy, self.gait);
        let f = flight(self.x, self.y, hop.to_x, hop.to_y, hop.rise * self.rise_mul);
        self.launch(f, (self.x, self.y), (hop.to_x, hop.to_y));
        ev.push(BodyEvent::Launched);
    }
}

// ---------------------------------------------------------------- toys

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToyKind {
    /// Your sprite, as a toy.
    Sprite,
    /// The one he always has, so there is something to throw from the first day.
    EraserBall,
    /// Not in his room yet: a toy a later prop can bring in.
    #[allow(dead_code)]
    YarnBall,
    #[allow(dead_code)]
    PaperPlane,
    /// A colour you tossed him.
    Treat,
}

impl ToyKind {
    pub fn radius(self) -> f32 {
        match self {
            ToyKind::Sprite => 14.0,
            ToyKind::EraserBall => 9.0,
            ToyKind::YarnBall => 10.0,
            ToyKind::PaperPlane => 9.0,
            ToyKind::Treat => 6.0,
        }
    }

    /// How much of its speed it keeps bouncing.
    pub fn bounce(self) -> f32 {
        match self {
            ToyKind::Sprite => 0.35,
            ToyKind::EraserBall => 0.62,
            ToyKind::YarnBall => 0.42,
            ToyKind::PaperPlane => 0.2,
            ToyKind::Treat => 0.5,
        }
    }

    /// How fast it slows down rolling on the floor, per second.
    fn roll(self) -> f32 {
        match self {
            ToyKind::Sprite => 6.0,
            ToyKind::EraserBall => 1.6,
            ToyKind::YarnBall => 2.8,
            ToyKind::PaperPlane => 8.0,
            ToyKind::Treat => 5.0,
        }
    }

    fn gravity(self) -> f32 {
        if self == ToyKind::PaperPlane {
            150.0
        } else {
            TOY_GRAVITY
        }
    }

    fn rolls(self) -> bool {
        matches!(self, ToyKind::EraserBall | ToyKind::YarnBall | ToyKind::Treat)
    }
}

/// A thing in his room that can be picked up, thrown and batted about.
#[derive(Clone, Debug)]
pub struct ToyBody {
    pub id: String,
    pub kind: ToyKind,
    /// Where the middle is.
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// How far turned, in radians, and how fast it is turning.
    pub rot: f32,
    pub vrot: f32,
    pub grabbed: bool,
    pub bounce: f32,
    pub radius: f32,
    /// A treat's colour, as the drawing writes it.
    pub colour: Option<String>,
    /// How long it has been lying still, in seconds.
    rest_s: f32,
    glide: f32,
    /// The hardest it hit the floor since this was last read, in pixels a second: what the room listens for to make a bounce's sound.
    pub impact: f32,
}

/// Lying still this long counts as at rest.
const REST_AFTER_S: f32 = 0.35;

impl ToyBody {
    pub fn new(id: &str, kind: ToyKind, x: f32, y: f32) -> ToyBody {
        ToyBody { id: id.to_string(), kind, x, y: y.max(kind.radius()), vx: 0.0, vy: 0.0, rot: 0.0, vrot: 0.0, grabbed: false, bounce: kind.bounce(), radius: kind.radius(), colour: None, rest_s: 0.0, glide: 0.0, impact: 0.0 }
    }

    pub fn moving(&self) -> bool {
        self.grabbed || self.rest_s < REST_AFTER_S
    }

    /// Lying still on something, for long enough to count.
    pub fn at_rest(&self) -> bool {
        !self.grabbed && self.rest_s >= REST_AFTER_S
    }

    /// Whether it is off the floor and the desk.
    pub fn in_the_air(&self, b: &Bounds) -> bool {
        !self.grabbed && self.y - self.radius > support(self.x, b) + 0.6
    }

    /// Barely moving on the floor or the desk: near enough to rest for a game to count as over.
    pub fn slow(&self, b: &Bounds) -> bool {
        !self.grabbed && !self.in_the_air(b) && self.vx.abs() < 16.0 && self.vy.abs() < 16.0
    }

    /// Wakes it, however still it was.
    pub fn wake(&mut self) {
        self.rest_s = 0.0;
    }

    /// Picked up: it goes where the pointer goes and hangs there, swinging. `dt` is in seconds; `(px, py)` is where it is held.
    pub fn hold(&mut self, px: f32, py: f32, dt: f32, b: &Bounds) {
        self.grabbed = true;
        self.rest_s = 0.0;
        let dt = dt.clamp(1e-3, MAX_STEP_S);
        let nx = px.clamp(self.radius, (b.w - self.radius).max(self.radius));
        let ny = py.clamp(self.radius, CEILING - self.radius);
        let vx = (nx - self.x) / dt;
        self.x = nx;
        self.y = ny;
        // A pendulum: it swings out behind the way it is pulled and settles when the hand does.
        let a = -90.0 * self.rot - 7.0 * self.vrot - vx * 0.012;
        self.vrot += a * dt;
        self.rot = (self.rot + self.vrot * dt).clamp(-0.9, 0.9);
        self.vx = 0.0;
        self.vy = 0.0;
    }

    /// Let go with a speed.
    pub fn release(&mut self, vx: f32, vy: f32) {
        self.grabbed = false;
        self.rest_s = 0.0;
        let m = 1100.0;
        let sp = (vx * vx + vy * vy).sqrt();
        let k = if sp > m { m / sp } else { 1.0 };
        self.vx = vx * k;
        self.vy = vy * k;
        self.vrot = (self.vx / 60.0).clamp(-14.0, 14.0);
    }

    pub fn step(&mut self, dt: f32, b: &Bounds) {
        if self.grabbed || !dt.is_finite() {
            return;
        }
        let mut left = dt.clamp(0.0, MAX_STEP_S);
        while left > 0.0 {
            let h = left.min(1.0 / 120.0);
            left -= h;
            self.sub(h, b);
        }
    }

    fn sub(&mut self, h: f32, b: &Bounds) {
        let r = self.radius;
        let before = self.y;
        if self.kind == ToyKind::PaperPlane {
            // A glider: it falls slowly, drifts from side to side and points where it is going.
            self.glide += h;
            self.vy += -self.kind.gravity() * h - self.vy * 2.2 * h;
            self.vx += (self.glide * 9.0).sin() * 160.0 * h;
        } else {
            self.vy -= self.kind.gravity() * h;
        }
        let drag = (-AIR * h).exp();
        self.vx *= drag;
        self.x += self.vx * h;
        self.y += self.vy * h;
        // Walls, the ceiling.
        if self.x < r {
            self.x = r;
            self.vx = self.vx.abs() * 0.6;
        } else if self.x > b.w - r {
            self.x = b.w - r;
            self.vx = -self.vx.abs() * 0.6;
        }
        if self.y > CEILING - r {
            self.y = CEILING - r;
            self.vy = -self.vy.abs() * self.bounce;
        }
        // The floor, or the desk top when it is coming down onto it.
        let (d0, d1, dy) = b.desk();
        let on_desk = self.vy <= 0.0 && self.x >= d0 && self.x <= d1 && before - r >= dy - 1.0 && self.y - r <= dy;
        let floor = if on_desk { dy } else { 0.0 };
        let resting_on_desk = self.x >= d0 && self.x <= d1 && (self.y - r - dy).abs() < 0.8 && self.vy.abs() < 1.0 && before - r >= dy - 1.0;
        let floor = if resting_on_desk { dy } else { floor };
        if self.y - r <= floor {
            self.y = floor + r;
            let hit = -self.vy;
            if hit > 60.0 {
                self.impact = self.impact.max(hit);
                self.vy = hit * self.bounce;
                if self.kind == ToyKind::PaperPlane {
                    self.vy *= 0.3;
                }
            } else {
                self.vy = 0.0;
            }
            // Rolling or sliding along it.
            self.vx *= (-self.kind.roll() * h).exp();
            if self.kind.rolls() {
                self.vrot = self.vx / r;
            } else {
                self.vrot *= (-9.0 * h).exp();
                self.rot *= (-5.0 * h).exp();
            }
            if self.vx.abs() < 4.0 && self.vy.abs() < 4.0 && hit < 60.0 {
                self.vx = 0.0;
                self.vy = 0.0;
                self.vrot = 0.0;
                self.rest_s += h;
            } else {
                self.rest_s = 0.0;
            }
        } else {
            self.rest_s = 0.0;
        }
        self.rot += self.vrot * h;
        if self.kind == ToyKind::PaperPlane && self.y - r > floor + 1.0 {
            self.rot = self.vy.atan2(self.vx.abs().max(1.0)) * if self.vx < 0.0 { -1.0 } else { 1.0 };
        }
    }
}

/// How high the thing under `x` is: the floor, or the desk top where there is one.
pub fn support(x: f32, b: &Bounds) -> f32 {
    let (d0, d1, dy) = b.desk();
    if x >= d0 && x <= d1 {
        dy
    } else {
        0.0
    }
}

/// Where a toy will come down and how long it takes (seconds), if it's left alone, looking up to three seconds ahead. Where it is now,
/// straight away, when it is lying still.
pub fn landing(t: &ToyBody, b: &Bounds) -> (f32, f32) {
    let mut c = t.clone();
    c.grabbed = false;
    let mut s = 0.0;
    let mut was_up = c.in_the_air(b);
    while s < 3.0 {
        c.step(1.0 / 60.0, b);
        s += 1.0 / 60.0;
        let up = c.in_the_air(b);
        if was_up && !up {
            return (c.x, s);
        }
        was_up = up;
        if !up && c.vy.abs() < 1.0 {
            break;
        }
    }
    (c.x, s)
}

// ---------------------------------------------------------------- throwing and batting

/// How fast something is going from where the pointer has been in the last few frames: `(seconds, x, y)`, oldest first.
pub fn fling_velocity(samples: &[(f64, f32, f32)]) -> (f32, f32) {
    let n = samples.len();
    if n < 2 {
        return (0.0, 0.0);
    }
    let (a, z) = (samples[0], samples[n - 1]);
    let dt = (z.0 - a.0) as f32;
    if dt < 0.004 {
        return (0.0, 0.0);
    }
    ((z.1 - a.1) / dt, (z.2 - a.2) / dt)
}

/// The speed that sends something from `x` to land near `to_x`, going up at `vy`. Kept to what a swipe could do.
pub fn arc_to(x: f32, to_x: f32, vy: f32) -> (f32, f32) {
    let t = (2.0 * vy / TOY_GRAVITY).max(0.2);
    (carry(to_x - x, t).clamp(-560.0, 560.0), vy)
}

/// The sideways speed that covers `d` pixels in `t` seconds against the air.
fn carry(d: f32, t: f32) -> f32 {
    d * AIR / (1.0 - (-AIR * t).exp())
}

/// How he bats a toy at `x` back towards `to_x`: loft and a bit of strength. `power` is 0 for a nudge, 1 for a proper swat.
pub fn bat_velocity(x: f32, to_x: f32, power: f32) -> (f32, f32) {
    let p = power.clamp(0.0, 1.0);
    arc_to(x, to_x, 200.0 + 170.0 * p)
}

/// A treat tossed from `from_x` on the floor to come down at `to_x`, reaching about `apex` high. Returns the speed.
pub fn toss_velocity(from_x: f32, to_x: f32, apex: f32) -> (f32, f32) {
    let vy = (2.0 * TOY_GRAVITY * apex.max(20.0)).sqrt();
    let t = 2.0 * vy / TOY_GRAVITY;
    (carry(to_x - from_x, t), vy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b() -> Bounds {
        Bounds { w: 320.0 }
    }

    fn run_body(body: &mut QuillBody, secs: f32) -> Vec<BodyEvent> {
        let mut ev = Vec::new();
        let mut t = 0.0;
        while t < secs {
            ev.extend(body.step(1.0 / 60.0, &b(), false));
            t += 1.0 / 60.0;
        }
        ev
    }

    #[test]
    fn a_short_way_is_a_waddle_and_a_long_way_is_a_chain_of_equal_hops() {
        let near = plan(100.0, 0.0, 120.0, 0.0, Gait::Easy);
        assert_eq!(near.len(), 1);
        assert!(near[0].rise < 4.0, "a waddle is a low step: {}", near[0].rise);
        let far = plan(60.0, 0.0, 260.0, 0.0, Gait::Easy);
        assert_eq!(far.len(), 3, "{far:?}");
        let lens: Vec<f32> = far.iter().scan(60.0, |x, h| { let l = h.to_x - *x; *x = h.to_x; Some(l) }).collect();
        assert!(lens.iter().all(|l| (l - 200.0 / 3.0).abs() < 0.01));
        assert!(far.iter().all(|h| h.rise > 10.0), "a hop is higher than a waddle");
        assert_eq!(far.last().map(|h| h.to_x), Some(260.0));
    }

    #[test]
    fn a_chase_covers_the_same_ground_in_fewer_hops() {
        assert!(plan(60.0, 0.0, 260.0, 0.0, Gait::Chase).len() < plan(60.0, 0.0, 260.0, 0.0, Gait::Easy).len());
    }

    #[test]
    fn the_desk_is_a_run_up_and_a_jump_and_coming_down_is_a_hop_off() {
        let up = plan(60.0, 0.0, 200.0, DESK_Y, Gait::Easy);
        assert!(up.len() >= 2);
        assert!(up[..up.len() - 1].iter().all(|h| h.to_y == 0.0), "he runs up on the floor");
        let jump = up.last().unwrap();
        assert_eq!((jump.to_x, jump.to_y), (200.0, DESK_Y));
        assert!(jump.rise >= 10.0);
        let down = plan(200.0, DESK_Y, 80.0, 0.0, Gait::Easy);
        assert_eq!(down.last().map(|h| (h.to_x, h.to_y)), Some((80.0, 0.0)));
    }

    #[test]
    fn a_hop_is_a_parabola_that_ends_exactly_where_it_was_aimed() {
        for (x0, y0, x1, y1, rise) in [(10.0, 0.0, 90.0, 0.0, 20.0), (50.0, 0.0, 70.0, DESK_Y, 14.0), (90.0, DESK_Y, 30.0, 0.0, 8.0)] {
            let f = flight(x0, y0, x1, y1, rise);
            let end_x = x0 + f.vx * f.t;
            let end_y = y0 + f.vy * f.t - 0.5 * GRAVITY * f.t * f.t;
            assert!((end_x - x1).abs() < 0.01 && (end_y - y1).abs() < 0.05, "{end_x} {end_y}");
        }
    }

    #[test]
    fn he_gets_there_lands_on_the_desk_and_squashes_when_he_lands() {
        let mut q = QuillBody::new(80.0);
        let (d0, d1, dy) = b().desk();
        q.go_to((d0 + d1) / 2.0, dy, Gait::Easy, &b());
        let mut squash_min: f32 = 1.0;
        let mut stretch_max: f32 = 1.0;
        let mut t = 0.0;
        let mut arrived = false;
        let mut highest: f32 = 0.0;
        while t < 6.0 && !arrived {
            for e in q.step(1.0 / 60.0, &b(), false) {
                if e == BodyEvent::Arrived {
                    arrived = true;
                }
            }
            squash_min = squash_min.min(q.sy);
            stretch_max = stretch_max.max(q.sy);
            highest = highest.max(q.y);
            t += 1.0 / 60.0;
        }
        assert!(arrived, "he never got there");
        assert!((q.x - (d0 + d1) / 2.0).abs() < 0.01 && (q.y - dy).abs() < 0.01);
        assert!(highest > dy, "he went up and over, not along");
        assert!(squash_min < 0.95, "a landing squashes: {squash_min}");
        assert!(stretch_max > 1.05, "a take-off stretches: {stretch_max}");
        // Left alone afterwards he springs back to himself.
        run_body(&mut q, 1.5);
        assert!((q.sx - 1.0).abs() < 0.01 && (q.sy - 1.0).abs() < 0.01);
        assert!(q.at_rest());
    }

    #[test]
    fn a_zippy_quill_hops_higher_and_gets_there_sooner_than_a_cosy_one() {
        let go = |rise: f32, pace: f32| {
            let mut q = QuillBody::new(80.0);
            q.set_style(rise, pace);
            q.go_to(250.0, 0.0, Gait::Easy, &b());
            let (mut t, mut high) = (0.0f32, 0.0f32);
            while !q.step(1.0 / 120.0, &b(), false).contains(&BodyEvent::Arrived) {
                high = high.max(q.y);
                t += 1.0 / 120.0;
                assert!(t < 10.0, "never got there");
            }
            (t, high)
        };
        let (t0, h0) = go(1.0, 1.0);
        let (tz, hz) = go(1.18, 1.12);
        let (tc, hc) = go(0.82, 0.88);
        assert!(hz > h0 * 1.1 && hc < h0 * 0.9, "heights {hc} {h0} {hz}");
        assert!(tz < t0 && t0 < tc, "times {tz} {t0} {tc}");
        // A silly number is still a hop.
        let (t, h) = go(f32::NAN, 1000.0);
        assert!(t > 0.0 && h > 0.0);
    }

    #[test]
    fn the_squash_spring_settles_without_ringing_forever() {
        let mut q = QuillBody::new(100.0);
        q.kick(0.2, -0.3);
        let mut swings = 0;
        let mut last = q.sy - 1.0;
        for _ in 0..180 {
            q.step(1.0 / 60.0, &b(), false);
            let now = q.sy - 1.0;
            if now * last < 0.0 && now.abs() > 0.004 {
                swings += 1;
            }
            last = now;
        }
        assert!(swings <= 3, "{swings}");
        assert!((q.sy - 1.0).abs() < 0.01);
    }

    #[test]
    fn it_takes_as_long_to_get_somewhere_as_the_plan_says() {
        for (gx, gy) in [(250.0, 0.0), (130.0, 0.0), (112.0, 0.0), (200.0, DESK_Y)] {
            let mut q = QuillBody::new(100.0);
            let guess = travel_ms(gx - 100.0, gy, Gait::Easy);
            q.go_to(gx, gy, Gait::Easy, &b());
            let mut t = 0.0;
            loop {
                if q.step(1.0 / 120.0, &b(), false).contains(&BodyEvent::Arrived) {
                    break;
                }
                t += 1.0 / 120.0;
                assert!(t < 10.0);
            }
            let took = t * 1000.0;
            assert!((took - guess).abs() < 90.0, "to {gx},{gy}: guessed {guess}, took {took}");
        }
        assert_eq!(travel_ms(0.0, 0.0, Gait::Easy), 0.0);
        assert!(travel_ms(200.0, 0.0, Gait::Easy) > travel_ms(60.0, 0.0, Gait::Easy));
    }

    #[test]
    fn he_never_leaves_the_room() {
        let bb = Bounds { w: 300.0 };
        let mut q = QuillBody::new(150.0);
        for goal in [-500.0, 9000.0, 20.0, 299.0] {
            q.go_to(goal, 0.0, Gait::Chase, &bb);
            for _ in 0..600 {
                q.step(1.0 / 60.0, &bb, false);
                assert!(q.x >= HALF - 0.001 && q.x <= 300.0 - HALF + 0.001 && q.y >= 0.0 && q.y <= CEILING, "{} {}", q.x, q.y);
            }
        }
        q.go_to(100.0, 5000.0, Gait::Easy, &bb);
        for _ in 0..600 {
            q.step(1.0 / 60.0, &bb, false);
            assert!(q.y <= CEILING);
        }
    }

    #[test]
    fn with_reduced_motion_he_is_simply_there() {
        let mut q = QuillBody::new(80.0);
        q.go_to(240.0, DESK_Y, Gait::Easy, &b());
        let ev = q.step(1.0 / 60.0, &b(), true);
        assert_eq!(ev, vec![BodyEvent::Arrived]);
        assert_eq!((q.x, q.y, q.sx, q.sy), (240.0, DESK_Y, 1.0, 1.0));
        assert!(!q.travelling());
    }

    #[test]
    fn a_hop_on_the_spot_goes_up_and_comes_back_down() {
        let mut q = QuillBody::new(150.0);
        q.hop_in_place(18.0);
        let mut top: f32 = 0.0;
        for _ in 0..90 {
            q.step(1.0 / 60.0, &b(), false);
            top = top.max(q.y);
        }
        assert!(top > 15.0 && q.y == 0.0 && q.x == 150.0);
    }

    #[test]
    fn he_turns_to_look_at_the_pointer_only_when_it_is_clearly_to_one_side() {
        let mut q = QuillBody::new(150.0);
        q.look_at(100.0);
        assert!(q.facing_left);
        q.look_at(155.0);
        assert!(q.facing_left, "a few pixels either way is not worth turning for");
        q.look_at(260.0);
        assert!(!q.facing_left);
    }

    #[test]
    fn a_resize_keeps_things_where_they_belong_in_the_room() {
        assert_eq!(rescale(100.0, 200.0, 400.0), 200.0);
        assert_eq!(rescale(100.0, 0.0, 400.0), 100.0);
        let small = Bounds { w: 200.0 };
        let big = Bounds { w: 400.0 };
        let f = small.frac_of(small.x_of(0.6));
        assert!((f - 0.6).abs() < 1e-5);
        assert!((big.x_of(f) - big.x_of(0.6)).abs() < 1e-3);
        assert_eq!(big.perch_at(Spot::Desk.x()), DESK_Y);
        assert_eq!(big.perch_at(Spot::Bed.x()), 0.0);
    }

    fn rest_time(kind: ToyKind, vx: f32, vy: f32, x: f32, y: f32) -> f32 {
        let mut t = ToyBody::new("t", kind, x, y);
        t.release(vx, vy);
        let bb = b();
        let mut s = 0.0;
        while s < 30.0 {
            t.step(1.0 / 60.0, &bb);
            s += 1.0 / 60.0;
            assert!(t.x >= t.radius - 0.001 && t.x <= bb.w - t.radius + 0.001 && t.y >= t.radius - 0.001 && t.y <= CEILING, "{kind:?} escaped to {} {}", t.x, t.y);
            if t.at_rest() {
                return s;
            }
        }
        f32::INFINITY
    }

    #[test]
    fn every_toy_comes_to_rest_within_twelve_seconds_and_never_leaves_the_room() {
        for kind in [ToyKind::EraserBall, ToyKind::Sprite, ToyKind::YarnBall, ToyKind::PaperPlane, ToyKind::Treat] {
            for (vx, vy, x, y) in [(900.0, 900.0, 40.0, 30.0), (-1100.0, 300.0, 280.0, 100.0), (0.0, 1100.0, 150.0, 20.0), (500.0, -500.0, 100.0, 120.0), (-300.0, 800.0, 60.0, 14.0), (800.0, 0.0, 30.0, 100.0)] {
                let s = rest_time(kind, vx, vy, x, y);
                assert!(s <= 12.0, "{kind:?} thrown at ({vx}, {vy}) from ({x}, {y}) was still moving after {s} s");
            }
        }
    }

    #[test]
    fn a_ball_bounces_and_loses_a_bit_each_time() {
        let mut t = ToyBody::new("e", ToyKind::EraserBall, 100.0, 120.0);
        t.release(0.0, 0.0);
        let mut peaks: Vec<f32> = Vec::new();
        let mut last_vy = 0.0;
        for _ in 0..600 {
            t.step(1.0 / 120.0, &b());
            if last_vy > 0.0 && t.vy <= 0.0 {
                peaks.push(t.y);
            }
            last_vy = t.vy;
        }
        assert!(peaks.len() >= 3, "{peaks:?}");
        assert!(peaks.windows(2).all(|w| w[1] < w[0]), "each bounce is lower: {peaks:?}");
    }

    #[test]
    fn a_toy_dropped_on_the_desk_stays_there_and_one_by_the_desk_does_not_climb_it() {
        let bb = b();
        let (d0, d1, dy) = bb.desk();
        let mut t = ToyBody::new("e", ToyKind::EraserBall, (d0 + d1) / 2.0, 80.0);
        t.release(0.0, 0.0);
        for _ in 0..600 {
            t.step(1.0 / 60.0, &bb);
        }
        assert!((t.y - t.radius - dy).abs() < 0.8 && t.at_rest(), "on the desk: {}", t.y);
        // Along the floor and through the desk's footprint it stays on the floor.
        let mut f = ToyBody::new("f", ToyKind::EraserBall, d0 - 60.0, 9.0);
        f.release(300.0, 0.0);
        let mut top: f32 = 0.0;
        for _ in 0..300 {
            f.step(1.0 / 60.0, &bb);
            top = top.max(f.y);
        }
        assert!(top < 12.0, "it rolled under, not up: {top}");
    }

    #[test]
    fn a_toy_rolled_off_the_edge_of_the_desk_falls_to_the_floor() {
        let bb = b();
        let (d0, d1, _) = bb.desk();
        let mut t = ToyBody::new("e", ToyKind::EraserBall, d1 - 2.0, DESK_Y + 9.0);
        t.release(120.0, 0.0);
        for _ in 0..300 {
            t.step(1.0 / 60.0, &bb);
        }
        assert!(t.y < 10.0 && t.x > d1, "{} {}", t.x, t.y);
        let _ = d0;
    }

    #[test]
    fn a_held_toy_swings_while_it_is_pulled_and_hangs_still_when_the_hand_does() {
        let bb = b();
        let mut t = ToyBody::new("s", ToyKind::Sprite, 100.0, 40.0);
        let mut x = 100.0;
        let mut worst: f32 = 0.0;
        for _ in 0..30 {
            x += 6.0;
            t.hold(x, 60.0, 1.0 / 60.0, &bb);
            worst = worst.max(t.rot.abs());
        }
        assert!(worst > 0.05, "it swung: {worst}");
        for _ in 0..240 {
            t.hold(x, 60.0, 1.0 / 60.0, &bb);
        }
        assert!(t.rot.abs() < 0.02, "and settled: {}", t.rot);
        assert!(t.grabbed);
        // Held outside the room it is kept in.
        t.hold(-50.0, 9999.0, 1.0 / 60.0, &bb);
        assert!(t.x >= t.radius && t.y <= CEILING - t.radius);
    }

    #[test]
    fn letting_go_uses_the_last_few_frames_and_not_more_than_a_swipe_can_do() {
        let samples = [(0.00, 100.0, 40.0), (0.02, 108.0, 44.0), (0.04, 116.0, 48.0), (0.06, 124.0, 52.0), (0.08, 132.0, 56.0)];
        let (vx, vy) = fling_velocity(&samples);
        assert!((vx - 400.0).abs() < 1.0 && (vy - 200.0).abs() < 1.0);
        assert_eq!(fling_velocity(&samples[..1]), (0.0, 0.0));
        assert_eq!(fling_velocity(&[(0.0, 1.0, 1.0), (0.001, 50.0, 50.0)]), (0.0, 0.0));
        let mut t = ToyBody::new("e", ToyKind::EraserBall, 50.0, 50.0);
        t.release(90_000.0, 90_000.0);
        assert!((t.vx * t.vx + t.vy * t.vy).sqrt() <= 1100.5);
        assert!(!t.grabbed);
    }

    #[test]
    fn a_bat_sends_the_toy_back_to_where_it_came_from() {
        let bb = b();
        for (from, to) in [(80.0, 260.0), (260.0, 60.0), (150.0, 160.0)] {
            let (vx, vy) = bat_velocity(from, to, 1.0);
            assert!(vy > 0.0 && (vx > 0.0) == (to > from) || (to - from).abs() < 20.0);
            let mut t = ToyBody::new("e", ToyKind::EraserBall, from, 30.0);
            t.release(vx, vy);
            let (lx, _) = landing(&t, &bb);
            assert!((lx - to).abs() < 70.0, "batted from {from} towards {to}, came down at {lx}");
        }
    }

    #[test]
    fn a_tossed_treat_comes_down_where_it_was_aimed() {
        let bb = b();
        let (vx, vy) = toss_velocity(40.0, 150.0, 110.0);
        let mut t = ToyBody::new("treat", ToyKind::Treat, 40.0, 6.0);
        t.release(vx, vy);
        let (lx, secs) = landing(&t, &bb);
        assert!((lx - 150.0).abs() < 12.0, "{lx}");
        assert!(secs > 0.8 && secs < 1.6, "a hang in the air: {secs}");
    }

    #[test]
    fn landing_looks_ahead_and_lying_still_is_where_it_already_is() {
        let bb = b();
        let still = ToyBody::new("e", ToyKind::EraserBall, 120.0, 9.0);
        assert_eq!(landing(&still, &bb).0, 120.0);
        let mut t = ToyBody::new("e", ToyKind::EraserBall, 100.0, 100.0);
        t.release(100.0, 0.0);
        assert!(t.in_the_air(&bb));
        let (x, s) = landing(&t, &bb);
        assert!(x > 100.0 && s > 0.2);
    }

    #[test]
    fn a_paper_plane_glides_and_falls_much_slower_than_a_ball() {
        let bb = b();
        let fall = |kind| {
            let mut t = ToyBody::new("p", kind, 150.0, 150.0);
            t.release(0.0, 0.0);
            let mut s = 0.0;
            while t.in_the_air(&bb) && s < 10.0 {
                t.step(1.0 / 60.0, &bb);
                s += 1.0 / 60.0;
            }
            s
        };
        assert!(fall(ToyKind::PaperPlane) > fall(ToyKind::EraserBall) * 1.6);
    }
}
