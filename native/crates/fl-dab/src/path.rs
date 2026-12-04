//! A stroke as a row of dabs (`src/dab/maths.ts`): where each dab goes, how big and which way round it is (`DabPath`), and what one
//! dab's tip says about the pixel at an offset from its middle (`Sampler`).

use crate::dynamics::{Effects, Inputs, Sense, effects_of, lerp_inputs};
use crate::rng::Rng;
use crate::soft::{MIN_SMOOTH_EDGE, Mirror, mirror_centres};
use crate::spec::{DabBrush, MIN_STEP, Picture, TipShape, level_for, taper_at};
use crate::js_round;
use std::f64::consts::PI;
use std::sync::Arc;

/// One dab to lay: where, how wide, which way round (radians) and how much paint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub angle: f64,
    pub flow: f64,
    /// The most paint this dab may leave on a pixel (a share of the brush's opacity), None when nothing drives it.
    pub cap: Option<f64>,
    /// How far along the stroke this dab is, in pixels of line.
    pub at: f64,
    /// Colour pushes from the brush's dynamics (0 when there are none).
    pub mix: f64,
    pub hue: f64,
    pub sat: f64,
    pub light: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

// ---------------------------------------------------------------- one dab's tip

enum Tip {
    Shape { square: bool, inv_rho: f64, gain: f64, w: f64, inner: f64, inner2: f64, r: f64, r2: f64 },
    /// A hard smooth round or square tip with the edge of a pixel grid: the share of each pixel the shape covers.
    Hard { square: bool, inv_rho: f64, gain: f64, r: f64, r_in: f64, r_in2: f64, r_out: f64, r_out2: f64 },
    Picture { pic: Arc<Picture>, level: usize, sharp: bool, inv: f64, inv_rho: f64, hw: f64, hh: f64 },
}

/// What a dab says about the pixel at an offset from its middle.
pub struct Sampler {
    tip: Tip,
    cos: f64,
    sin: f64,
    /// After a `cov` on a picture tip: the colour of the cell it landed on (r, g, b, a).
    pub cell: [u8; 4],
    /// How far from the middle a dab can reach, in pixels.
    pub reach: f64,
    /// The width the dab is snapped to the pixel grid by, per axis.
    pub across_x: f64,
    pub across_y: f64,
    /// True for a round or square tip whose edge is only the anti-aliasing ramp (a hard brush): see `touch` in stroke.rs.
    pub hard_edge: bool,
}

/// How far past the outline a pixel can still be partly covered (half a pixel's diagonal).
const AA_HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Makes the sampler for one dab. `crisp` keeps the edge sharp (a pixel is in or out); otherwise the edge is at least about a pixel wide.
pub fn sampler_for(b: &DabBrush, size: f64, angle: f64, crisp: bool) -> Sampler {
    let rho = b.roundness;
    let (cos, sin) = (libm::cos(angle), libm::sin(angle));
    if b.tip == TipShape::Picture {
        if let Some(pic) = &b.picture {
            let s = size.max(0.01) / (pic.w.max(pic.h) as f64);
            let sharp = crisp || b.sharp;
            let level = if sharp { 0 } else { level_for(pic, s) };
            let k = 1.0 / (1u32 << level) as f64;
            let hw = (pic.w as f64 / 2.0) * k;
            let hh = (pic.h as f64 / 2.0) * k;
            let inv = k / s;
            let inv_rho = inv / rho;
            let reach = crate::hypot(pic.w as f64 * s, pic.h as f64 * s * rho) / 2.0;
            return Sampler {
                tip: Tip::Picture { pic: pic.clone(), level, sharp, inv, inv_rho, hw, hh },
                cos,
                sin,
                cell: [0; 4],
                reach,
                across_x: js_round(pic.w as f64 * s),
                across_y: js_round(pic.h as f64 * s),
                hard_edge: false,
            };
        }
    }
    let thin = !crisp && size < 2.0;
    let gain = if thin { size.max(0.5) / 2.0 } else { 1.0 };
    let r = if thin { 1.0 } else { (size / 2.0).max(0.5) };
    let w = ((1.0 - b.hardness) * r).max(if crisp { 0.0 } else { MIN_SMOOTH_EDGE });
    let inner = r - w;
    let inner2 = if inner > 0.0 { inner * inner } else { -1.0 };
    let square = b.tip == TipShape::Square;
    let reach = if square { crate::hypot(r, r * rho) } else { r };
    let across = js_round(size);
    let hard_edge = !crisp && !thin && w <= MIN_SMOOTH_EDGE;
    if hard_edge {
        let (r_in, r_out) = (r - AA_HALF, r + AA_HALF);
        return Sampler {
            tip: Tip::Hard { square, inv_rho: 1.0 / rho, gain, r, r_in, r_in2: r_in * r_in, r_out, r_out2: r_out * r_out },
            cos,
            sin,
            cell: [0; 4],
            reach: reach + AA_HALF,
            across_x: across,
            across_y: across,
            hard_edge,
        };
    }
    Sampler { tip: Tip::Shape { square, inv_rho: 1.0 / rho, gain, w, inner, inner2, r, r2: r * r }, cos, sin, cell: [0; 4], reach, across_x: across, across_y: across, hard_edge }
}

impl Sampler {
    /// How much of the tip reaches a pixel `dx, dy` from the dab's middle, 0 to 1.
    #[inline]
    pub fn cov(&mut self, dx: f64, dy: f64) -> f64 {
        let u = dx * self.cos + dy * self.sin;
        match &self.tip {
            Tip::Shape { square, inv_rho, gain, w, inner, inner2, r, r2 } => {
                let v = (-dx * self.sin + dy * self.cos) * inv_rho;
                let fall = |d: f64| {
                    let t = (d - inner) / w;
                    if t <= 0.0 { 1.0 } else { 1.0 - t * t * (3.0 - 2.0 * t) }
                };
                if *square {
                    let d = u.abs().max(v.abs());
                    if d >= *r {
                        return 0.0;
                    }
                    if *w <= 0.0 || d <= *inner {
                        return *gain;
                    }
                    return fall(d) * gain;
                }
                let d2 = u * u + v * v;
                if d2 >= *r2 {
                    return 0.0;
                }
                if *w <= 0.0 || d2 <= *inner2 {
                    return *gain;
                }
                fall(d2.sqrt()) * gain
            }
            Tip::Hard { square, inv_rho, gain, r, r_in, r_in2, r_out, r_out2 } => {
                let v = (-dx * self.sin + dy * self.cos) * inv_rho;
                let (d, gx, gy);
                if *square {
                    let (au, av) = (u.abs(), v.abs());
                    d = if au > av { au } else { av };
                    if d >= *r_out {
                        return 0.0;
                    }
                    if d <= *r_in {
                        return *gain;
                    }
                    if au > av {
                        gx = self.cos;
                        gy = self.sin;
                    } else {
                        gx = -self.sin * inv_rho;
                        gy = self.cos * inv_rho;
                    }
                } else {
                    let d2 = u * u + v * v;
                    if d2 >= *r_out2 {
                        return 0.0;
                    }
                    if d2 <= *r_in2 {
                        return *gain;
                    }
                    d = d2.sqrt();
                    let (a, b) = (u / d, v / d);
                    gx = a * self.cos - b * self.sin * inv_rho;
                    gy = a * self.sin + b * self.cos * inv_rho;
                }
                let c = 0.5 + (r - d) / (gx.abs() + gy.abs());
                if c >= 1.0 { *gain } else if c <= 0.0 { 0.0 } else { c * gain }
            }
            Tip::Picture { pic, level, sharp, inv, inv_rho, hw, hh } => {
                let v = -dx * self.sin + dy * self.cos;
                let fx = u * inv + hw;
                let fy = v * inv_rho + hh;
                let l = &pic.levels[*level];
                let at = |ix: i64, iy: i64| -> f64 {
                    if ix < 0 || iy < 0 || ix >= l.w as i64 || iy >= l.h as i64 { 0.0 } else { l.mask[iy as usize * l.w + ix as usize] as f64 }
                };
                let (mut ix, mut iy) = (fx.floor() as i64, fy.floor() as i64);
                let c;
                if *sharp {
                    c = at(ix, iy);
                } else {
                    let (gx, gy) = (fx - 0.5, fy - 0.5);
                    let (jx, jy) = (gx.floor() as i64, gy.floor() as i64);
                    let (tx, ty) = (gx - jx as f64, gy - jy as f64);
                    let w00 = at(jx, jy) * (1.0 - tx) * (1.0 - ty);
                    let w10 = at(jx + 1, jy) * tx * (1.0 - ty);
                    let w01 = at(jx, jy + 1) * (1.0 - tx) * ty;
                    let w11 = at(jx + 1, jy + 1) * tx * ty;
                    c = w00 + w10 + w01 + w11;
                    let top = w00.max(w10).max(w01).max(w11);
                    ix = if top == w00 { jx } else if top == w10 { jx + 1 } else if top == w01 { jx } else { jx + 1 };
                    iy = if top == w00 { jy } else if top == w10 { jy } else { jy + 1 };
                }
                if c <= 0.0 {
                    return 0.0;
                }
                // The cell the spot landed on; one off the edge reads as clear, as an out-of-range typed array read does.
                if ix >= 0 && iy >= 0 && (ix as usize) < l.w && (iy as usize) < l.h {
                    let k = (iy as usize * l.w + ix as usize) * 4;
                    self.cell.copy_from_slice(&l.rgba[k..k + 4]);
                } else {
                    self.cell = [0; 4];
                }
                c
            }
        }
    }
}

/// How far a dab of this size reaches, for working out the box of pixels to look at.
pub fn reach_of(b: &DabBrush, size: f64) -> f64 {
    sampler_for(b, size, 0.0, true).reach
}

/// The dab and its images across the mirror lines (positions and turns), for mirror drawing. Just the dab when mirror is off.
pub fn mirror_dabs(mode: Mirror, ax2: f64, ay2: f64, d: &Dab) -> Vec<Dab> {
    let pts = mirror_centres(mode, ax2, ay2, d.x, d.y);
    if pts.len() == 1 {
        return vec![*d];
    }
    // Mirroring across a vertical line turns an angle a into half a turn minus a; across a horizontal line, minus a.
    let flips: &[u8] = match mode {
        Mirror::H => &[0],
        Mirror::V => &[1],
        _ => &[0, 1, 2],
    };
    let mut out = vec![*d];
    for (i, f) in flips.iter().enumerate() {
        out.push(Dab { x: pts[i + 1].0, y: pts[i + 1].1, angle: match f { 0 => PI - d.angle, 1 => -d.angle, _ => PI + d.angle }, ..*d });
    }
    out
}

// ---------------------------------------------------------------- the path of dabs

/// A place along the line where a dab goes, with how big it is there and what the dynamics make of it.
#[derive(Clone, Copy)]
struct Spot {
    x: f64,
    y: f64,
    size: f64,
    flow: f64,
    fx: Effects,
    at: f64,
    cap: f64,
}

/// Walks a pointer's path and says where each dab goes, how big and which way round it is.
pub struct DabPath {
    b: DabBrush,
    rng: Rng,
    last: Option<Pt>,
    last_sense: Sense,
    last_size: f64,
    last_flow: f64,
    /// How far the pen has gone since the last dab.
    owed: f64,
    /// The width of the last dab laid, and of the line at the end of the last stretch (the start of this one).
    dab_size: f64,
    end_size: f64,
    travelled: f64,
    heading: f64,
    dir_x: f64,
    dir_y: f64,
    prev: Option<Pt>,
    waiting: Option<Spot>,
    any: bool,
}

impl DabPath {
    pub fn new(b: DabBrush, rng: Rng) -> DabPath {
        DabPath { b, rng, last: None, last_sense: Sense::default(), last_size: 0.0, last_flow: 1.0, owed: 0.0, dab_size: 0.0, end_size: -1.0, travelled: 0.0, heading: 0.0, dir_x: 1.0, dir_y: 0.0, prev: None, waiting: None, any: false }
    }

    /// The dab spot at a point, with the dynamics worked out for it.
    fn spot(&mut self, at: Pt, mut size: f64, mut flow: f64, s: &Sense) -> Spot {
        let mut cap = 1.0;
        if let Some(t) = self.b.taper {
            if t.start > 0.0 {
                let (ks, kc) = taper_at(&t, self.travelled, t.start * self.b.size, t.start_opacity.unwrap_or(t.opacity));
                size = (size * ks).max(0.5);
                if self.b.gritty() {
                    let fp = self.b.fade_power();
                    flow *= if fp == 1.0 { kc } else { libm::pow(kc, fp) };
                } else {
                    cap = kc;
                }
            }
        }
        if self.b.dynamics.is_empty() {
            return Spot { x: at.x, y: at.y, size, flow, fx: Effects::NEUTRAL, at: self.travelled, cap };
        }
        let i = Inputs { pressure: s.pressure, tilt: s.tilt, twist: s.twist, speed: s.speed, heading: Some(self.heading), travelled: Some(self.travelled) };
        let fx = effects_of(&self.b.dynamics, &i, self.b.fade_length, &mut self.rng);
        Spot { x: at.x, y: at.y, size: (size * fx.size).max(0.5), flow: (flow * fx.flow).min(1.0), fx, at: self.travelled, cap }
    }

    /// Points along the way from the last point to `to`, a step apart (the first call gives `to` itself).
    fn walk(&mut self, to: Pt, size: f64, flow: f64, sense: &Sense) -> Vec<Spot> {
        let from = self.last;
        let s0 = self.last_sense;
        let (size0, flow0) = (self.last_size, self.last_flow);
        self.last = Some(to);
        self.last_sense = *sense;
        self.last_size = size;
        self.last_flow = flow;
        let Some(from) = from else {
            let sp = self.spot(to, size, flow, sense);
            self.dab_size = sp.size;
            self.end_size = sp.size;
            return vec![sp];
        };
        let mut out = Vec::new();
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let len = crate::hypot(dx, dy);
        if len == 0.0 {
            return out;
        }
        self.heading = libm::atan2(dy, dx);
        let plain = self.b.dynamics.is_empty();
        let base = self.travelled;
        // The width the line has at the two ends of this stretch (without dynamics or a start taper it is the event's own all along).
        let varies = !plain || self.b.taper.is_some_and(|t| t.start > 0.0);
        let s_a = if varies { if self.end_size >= 0.0 { self.end_size } else { self.dab_size } } else { size };
        let mut s_b = size;
        if varies {
            self.travelled = base + len;
            let spent = std::mem::replace(&mut self.rng, Rng::half());
            s_b = self.spot(to, size, flow, sense).size;
            self.rng = spent;
        }
        self.end_size = s_b;
        // Procreate puts the next dab a spacing of the average width of the two dabs away, not of the width of the last one alone,
        // so a line that thickens or thins does not crowd or stretch its steps. The width here is worked out along the stretch,
        // so the dab goes where the distance since the last one has caught up with that.
        let half = self.b.spacing / 2.0;
        let slope = (s_b - s_a) / len;
        let den = (1.0 - half * slope).max(0.25);
        let mut pos = 0.0;
        let mut since = self.owed;
        let mut last = self.dab_size;
        loop {
            let here = s_a + slope * pos;
            let mut e = (half * (last.max(0.5) + here.max(0.5)) - since) / den;
            if e < MIN_STEP - since {
                e = MIN_STEP - since;
            }
            if e < 0.0 {
                e = 0.0;
            }
            if pos + e > len {
                break;
            }
            pos += e;
            let k = pos / len;
            let at = Pt { x: from.x + dx * k, y: from.y + dy * k };
            let sz = if plain { size } else { size0 + (size - size0) * k };
            let fl = if plain { flow } else { flow0 + (flow - flow0) * k };
            self.travelled = base + pos;
            let s = if plain { *sense } else { lerp_inputs(&s0, sense, k) };
            let sp = self.spot(at, sz, fl, &s);
            out.push(sp);
            last = sp.size;
            since = 0.0;
        }
        self.dab_size = last;
        self.owed = since + (len - pos);
        self.travelled = base + len;
        out
    }

    /// One dab at a spot, with the brush's jitter and scatter on it.
    fn make(&mut self, at: &Spot) -> Dab {
        let b = &self.b;
        let size = at.size;
        let (mut x, mut y) = (at.x, at.y);
        let scatter = b.scatter + at.fx.scatter;
        if scatter > 0.0 {
            let a = self.rng.next() * PI * 2.0;
            let r = scatter * size * self.rng.next().sqrt();
            x += libm::cos(a) * r;
            y += libm::sin(a) * r;
        }
        let s = if b.size_jitter > 0.0 { (size * (1.0 - b.size_jitter * self.rng.next())).max(0.5) } else { size };
        let mut angle = (b.angle * PI) / 180.0 + at.fx.angle;
        if b.follow {
            angle += libm::atan2(self.dir_y, self.dir_x);
        }
        if b.angle_jitter > 0.0 {
            angle += (self.rng.next() * 2.0 - 1.0) * PI * b.angle_jitter;
        }
        let fx = &at.fx;
        Dab {
            x,
            y,
            size: s,
            angle,
            flow: at.flow,
            cap: (fx.opacity < 1.0 || at.cap < 1.0).then_some(fx.opacity * at.cap),
            at: at.at,
            mix: fx.mix,
            hue: fx.hue,
            sat: fx.sat,
            light: fx.light,
        }
    }

    /// Turns toward the heading from the last dab to this one, a little at a time so a corner does not make the tip jump.
    fn steer(&mut self, to: Pt) {
        let Some(p) = self.prev else { return };
        let (dx, dy) = (to.x - p.x, to.y - p.y);
        let len = crate::hypot(dx, dy);
        if len < 1e-6 {
            return;
        }
        self.dir_x += (dx / len - self.dir_x) * 0.5;
        self.dir_y += (dy / len - self.dir_y) * 0.5;
        let n = crate::hypot(self.dir_x, self.dir_y);
        let n = if n == 0.0 { 1.0 } else { n };
        self.dir_x /= n;
        self.dir_y /= n;
    }

    /// The dabs to lay to get to `to`. `size` is how wide the brush is right now and `flow` the paint per dab.
    pub fn to(&mut self, to: Pt, size: f64, flow: f64, sense: &Sense) -> Vec<Dab> {
        let mut out = Vec::new();
        for at in self.walk(to, size, flow, sense) {
            let here = Pt { x: at.x, y: at.y };
            if self.b.follow && self.prev.is_none() && !self.any && self.waiting.is_none() {
                // The first dab waits for a direction.
                self.waiting = Some(at);
                self.prev = Some(here);
                continue;
            }
            if let Some(w) = self.waiting.take() {
                let (dx, dy) = (at.x - w.x, at.y - w.y);
                let len = crate::hypot(dx, dy);
                let len = if len == 0.0 { 1.0 } else { len };
                self.dir_x = dx / len;
                self.dir_y = dy / len;
                out.push(self.make(&w));
                self.any = true;
                self.prev = Some(Pt { x: w.x, y: w.y });
            }
            self.steer(here);
            self.prev = Some(here);
            out.push(self.make(&at));
            self.any = true;
        }
        out
    }

    /// The stroke is over: a dab still waiting for a direction (a single click) is laid at the tip's own angle.
    pub fn end(&mut self) -> Vec<Dab> {
        let Some(w) = self.waiting.take() else { return Vec::new() };
        self.any = true;
        vec![self.make(&w)]
    }
}
