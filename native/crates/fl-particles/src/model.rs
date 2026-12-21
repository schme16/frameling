//! Particles: the maths and the presets (`src/particles/model.ts`). Pure, no drawing.
//!
//! Nothing is simulated step by step. Every particle's birth time and random traits come from the seed and its number, and
//! where it is at any moment comes from a closed formula (speed, gravity, wind and drag), so frame 200 costs the same as frame
//! 1, scrubbing backwards is free, and every export matches the canvas exactly.

use fl_doc::jv::{f_or, num, s};

fn s_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    s(v, k)
}
use fl_doc::symbols::Mat;
use fl_geom::js::{clamp, hypot, max, min, round};
use fl_geom::jsmath::{cos, sin, tan, to_i32};
use serde_json::{json, Value};

/// Never more than this many alive at once unless the emitter says so.
pub const DEFAULT_MAX: f64 = 2000.0;
/// Never more than this alive at once, whatever the settings say.
pub const HARD_MAX: f64 = 20000.0;

/// One particle at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    /// Stage position.
    pub x: f64,
    pub y: f64,
    /// Velocity, stage pixels per second (streaks point along it).
    pub vx: f64,
    pub vy: f64,
    /// Diameter, stage pixels.
    pub size: f64,
    /// Degrees.
    pub rotation: f64,
    pub color: String,
    /// 0 to 1.
    pub alpha: f64,
    /// Seconds since it was born.
    pub age: f64,
    /// Stays the same for a particle through its life (for symbol frames and colour picks).
    pub key: f64,
}

// ---------------------------------------------------------------- randomness

/// `rand`: a stable 0..1 number for (seed, particle, trait). Same inputs, same number, on every computer.
pub fn rand(seed: f64, n: f64, trait_: f64) -> f64 {
    // Math.imul((seed | 0) ^ 0x9e3779b9, 0x85ebca6b) ^ Math.imul(n | 0, 0xc2b2ae35) ^ Math.imul(trait + 1, 0x27d4eb2f)
    let m = |a: i32, b: u32| (a as u32).wrapping_mul(b);
    let mut h = ((to_i32(seed) as u32) ^ 0x9e3779b9).wrapping_mul(0x85ebca6b) ^ m(to_i32(n), 0xc2b2ae35) ^ m(to_i32(trait_ + 1.0), 0x27d4eb2f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a2d39);
    h ^= h >> 15;
    h as f64 / 4294967296.0
}

// ---------------------------------------------------------------- colours

fn parse_hex(c: &str) -> [f64; 4] {
    let h = c.replace('#', "");
    let full: String = if h.len() == 3 || h.len() == 4 { h.chars().flat_map(|x| [x, x]).collect() } else { h };
    // parseInt(text, 16): the hex digits it starts with (so "e!" is 14), and nothing when it starts with something else.
    let v = |i: usize| {
        let t: String = full.get(i..i + 2)?.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        i64::from_str_radix(&t, 16).ok().map(|n| n as f64)
    };
    let a = if full.len() >= 8 { v(6).map_or(1.0, |n| n / 255.0) } else { 1.0 };
    [v(0).unwrap_or(0.0), v(2).unwrap_or(0.0), v(4).unwrap_or(0.0), a]
}

fn hex2(n: f64) -> String {
    format!("{:02x}", max(0.0, min(255.0, round(n))) as u32)
}

/// `mixHex`: mixes two hex colours, t = 0 is `a`. Alpha in `a` or `b` comes out in the result's alpha.
pub fn mix_hex(a: &str, b: &str, t: f64) -> String {
    if a == b || t <= 0.0 {
        return a.to_string();
    }
    if t >= 1.0 {
        return b.to_string();
    }
    let (x, y) = (parse_hex(a), parse_hex(b));
    let al = x[3] + (y[3] - x[3]) * t;
    format!("#{}{}{}{}", hex2(x[0] + (y[0] - x[0]) * t), hex2(x[1] + (y[1] - x[1]) * t), hex2(x[2] + (y[2] - x[2]) * t), if al < 1.0 { hex2(al * 255.0) } else { String::new() })
}

// ---------------------------------------------------------------- the emitter

/// What each particle looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sprite {
    Dot,
    Soft,
    Square,
    Star,
    Spark,
    Streak,
    Confetti,
    Flake,
    Symbol,
}

impl Sprite {
    pub fn of(name: &str) -> Sprite {
        match name {
            "soft" => Sprite::Soft,
            "square" => Sprite::Square,
            "star" => Sprite::Star,
            "spark" => Sprite::Spark,
            "streak" => Sprite::Streak,
            "confetti" => Sprite::Confetti,
            "flake" => Sprite::Flake,
            "symbol" => Sprite::Symbol,
            _ => Sprite::Dot,
        }
    }
}

/// Where particles start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emitter {
    Point,
    Line,
    Area,
}

/// An emitter's settings, read from its shape (every field has the value a missing one means).
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    pub transform: [f64; 6],
    pub emitter: Emitter,
    pub width: f64,
    pub height: f64,
    pub rate: f64,
    pub burst: f64,
    pub emit_for: f64,
    pub prewarm: bool,
    pub life: f64,
    pub variance: f64,
    pub speed: f64,
    pub direction: f64,
    pub spread: f64,
    pub gravity: f64,
    pub wind: f64,
    pub drag: f64,
    pub wobble: f64,
    pub size_start: f64,
    pub size_end: f64,
    pub color_start: String,
    pub color_end: String,
    pub color_random: bool,
    pub opacity_start: f64,
    pub opacity_end: f64,
    pub spin: f64,
    pub sprite: Sprite,
    pub symbol_id: Option<String>,
    pub seed: f64,
    pub max: Option<f64>,
    pub opacity: f64,
    /// Set the first time the emitter is stretched or turned (`stretchFlight`): its spray stretches with it. Without it, as before
    /// December 2026, a stretch makes the particles bigger but they fly the same.
    pub stretch_flight: bool,
}

impl Params {
    /// The settings of an emitter shape.
    pub fn of(v: &Value) -> Params {
        let t = v.get("transform").cloned().unwrap_or(Value::Null);
        let f = |k: &str| f_or(v, k, 0.0);
        Params {
            transform: emitter_matrix(&t),
            emitter: match s(v, "emitter") {
                Some("line") => Emitter::Line,
                Some("area") => Emitter::Area,
                _ => Emitter::Point,
            },
            width: f("width"),
            height: f("height"),
            rate: f("rate"),
            burst: f("burst"),
            emit_for: f("emitFor"),
            prewarm: fl_doc::jv::truthy(v.get("prewarm")),
            life: f("life"),
            variance: f("variance"),
            speed: f("speed"),
            direction: f("direction"),
            spread: f("spread"),
            gravity: f("gravity"),
            wind: f("wind"),
            drag: f("drag"),
            wobble: f("wobble"),
            size_start: f("sizeStart"),
            size_end: f("sizeEnd"),
            color_start: s(v, "colorStart").unwrap_or("#ffffff").to_string(),
            color_end: s(v, "colorEnd").unwrap_or("#ffffff").to_string(),
            color_random: s(v, "colorBy") == Some("random"),
            opacity_start: f_or(v, "opacityStart", 1.0),
            opacity_end: f_or(v, "opacityEnd", 0.0),
            spin: f("spin"),
            sprite: Sprite::of(s(v, "sprite").unwrap_or("dot")),
            symbol_id: s(v, "symbolId").map(str::to_string),
            seed: f_or(v, "seed", 1.0),
            max: v.get("max").and_then(Value::as_f64),
            opacity: f_or(v, "opacity", 1.0),
            stretch_flight: fl_doc::jv::truthy(v.get("stretchFlight")),
        }
    }
}

/// `emitterMatrix`: the emitter's matrix (its space, centred on 0,0, to the stage).
pub fn emitter_matrix(t: &Value) -> Mat {
    let g = |k: &str| f_or(t, k, f64::NAN);
    let r = g("rotation") * std::f64::consts::PI / 180.0;
    let (c, sn) = (cos(r), sin(r));
    let k = tan(g("skew") * std::f64::consts::PI / 180.0);
    [c * g("scaleX"), sn * g("scaleX"), (c * k - sn) * g("scaleY"), (sn * k + c) * g("scaleY"), g("x"), g("y")]
}

fn vary(v: f64, variance: f64, r: f64) -> f64 {
    v * (1.0 + clamp(variance, 0.0, 1.0) * (2.0 * r - 1.0))
}

/// `maxLife`: the longest any particle lives, seconds.
pub fn max_life(p: &Params) -> f64 {
    max(0.01, p.life * (1.0 + clamp(p.variance, 0.0, 1.0)))
}

/// Displacement and velocity after `a` seconds, starting at `v0`, with constant pull `acc` and drag `k` (per second).
fn motion(v0: f64, acc: f64, k: f64, a: f64) -> (f64, f64) {
    if k <= 1e-6 {
        return (v0 * a + 0.5 * acc * a * a, v0 + acc * a);
    }
    let e = (-k * a).exp();
    let f = (1.0 - e) / k;
    (v0 * f + (acc / k) * (a - f), v0 * e + (acc / k) * (1.0 - e))
}

/// `particlesAt`: every particle alive `time` seconds after the emitter started. Particle n is born at n / rate (the burst ones at
/// 0), so which ones are alive is a small range of numbers, never a walk from the beginning.
pub fn particles_at(s: &Params, time: f64) -> Vec<Particle> {
    let mut out: Vec<Particle> = Vec::new();
    if !(time >= 0.0) || s.opacity <= 0.0 {
        return out;
    }
    let l = max_life(s);
    let t_all = if s.prewarm { time + l } else { time };
    let cap = max(1.0, min(HARD_MAX, round(s.max.unwrap_or(DEFAULT_MAX))));
    let m = s.transform;
    let avg_scale = {
        let a = (m[0] * m[3] - m[1] * m[2]).abs().sqrt();
        if a == 0.0 || a.is_nan() { 1.0 } else { a }
    };
    let add = |out: &mut Vec<Particle>, n: f64, born: f64| {
        let age = t_all - born;
        if age < 0.0 {
            return;
        }
        let life = max(0.02, vary(s.life, s.variance, rand(s.seed, n, 0.0)));
        if age >= life {
            return;
        }
        let u = age / life;
        // Where it starts, in emitter space, then on the stage.
        let (mut lx, mut ly) = (0.0, 0.0);
        match s.emitter {
            Emitter::Line => lx = (rand(s.seed, n, 1.0) - 0.5) * s.width,
            Emitter::Area => {
                lx = (rand(s.seed, n, 1.0) - 0.5) * s.width;
                ly = (rand(s.seed, n, 2.0) - 0.5) * s.height;
            }
            Emitter::Point => {}
        }
        let sx = m[0] * lx + m[2] * ly + m[4];
        let sy = m[1] * lx + m[3] * ly + m[5];
        let ang = (s.direction + s.spread * (2.0 * rand(s.seed, n, 3.0) - 1.0)) * std::f64::consts::PI / 180.0;
        let speed = max(0.0, vary(s.speed, s.variance, rand(s.seed, n, 4.0)));
        let k = max(0.0, s.drag);
        let wobble = |x: &mut f64, y: &mut f64, by: f64| {
            if s.wobble != 0.0 && !s.wobble.is_nan() {
                let ph = rand(s.seed, n, 5.0) * std::f64::consts::PI * 2.0;
                *x += s.wobble * by * sin(age * 2.1 + ph);
                *y += s.wobble * by * 0.6 * cos(age * 1.7 + ph * 1.3);
            }
        };
        let (x, y, vx, vy) = if s.stretch_flight {
            // It sets off the way the emitter sends it, turned, flipped and stretched with it, so a stretched emitter throws the same
            // spray, stretched. Gravity, wind and the wobble keep their own way (down stays down) and grow with the emitter's size.
            let dx = m[0] * cos(ang) + m[2] * sin(ang);
            let dy = m[1] * cos(ang) + m[3] * sin(ang);
            let (lx, lvx) = motion(dx * speed, 0.0, k, age);
            let (ly, lvy) = motion(dy * speed, 0.0, k, age);
            let (wx, wvx) = motion(0.0, s.wind, k, age);
            let (gy, gvy) = motion(0.0, s.gravity, k, age);
            let (mut x, mut y) = (sx + lx + wx * avg_scale, sy + ly + gy * avg_scale);
            wobble(&mut x, &mut y, avg_scale);
            (x, y, lvx + wvx * avg_scale, lvy + gvy * avg_scale)
        } else {
            // Which way it goes turns with the emitter; how far is in stage pixels.
            let mut dx = m[0] * cos(ang) + m[2] * sin(ang);
            let mut dy = m[1] * cos(ang) + m[3] * sin(ang);
            let len = {
                let h = hypot(dx, dy);
                if h == 0.0 || h.is_nan() { 1.0 } else { h }
            };
            dx /= len;
            dy /= len;
            let (px, vx) = motion(dx * speed, s.wind, k, age);
            let (py, vy) = motion(dy * speed, s.gravity, k, age);
            let (mut x, mut y) = (sx + px, sy + py);
            wobble(&mut x, &mut y, 1.0);
            (x, y, vx, vy)
        };
        let size_k = max(0.0, 1.0 + clamp(s.variance, 0.0, 1.0) * (rand(s.seed, n, 6.0) - 0.5));
        let size = max(0.0, (s.size_start + (s.size_end - s.size_start) * u) * size_k * avg_scale);
        let flip = if rand(s.seed, n, 9.0) < 0.5 && s.sprite == Sprite::Confetti { -1.0 } else { 1.0 };
        let spin = vary(s.spin, s.variance, rand(s.seed, n, 7.0)) * flip;
        let rotation = rand(s.seed, n, 8.0) * 360.0 + spin * age;
        // A quick fade in over the first few hundredths of its life, so particles never pop on.
        let fade_in = min(1.0, u / 0.04);
        let alpha = max(0.0, min(1.0, (s.opacity_start + (s.opacity_end - s.opacity_start) * u) * fade_in));
        let color = mix_hex(&s.color_start, &s.color_end, if s.color_random { rand(s.seed, n, 10.0) } else { u });
        out.push(Particle { x, y, vx, vy, size, rotation, color, alpha, age, key: n });
    };

    let bursts = min(HARD_MAX, max(0.0, round(s.burst))) as i64;
    for b in 0..bursts {
        add(&mut out, -1.0 - b as f64, 0.0);
    }
    if s.rate > 0.0 {
        let stop_at = if s.emit_for > 0.0 { s.emit_for } else { f64::INFINITY };
        let first = ((t_all - l) * s.rate).ceil();
        let last = (min(t_all, stop_at - 1e-9) * s.rate).floor();
        // Only the newest ones when there are more than the cap.
        let from = max(max(first, last - cap * 2.0), 0.0);
        let mut n = from;
        while n <= last {
            add(&mut out, n, n / s.rate);
            n += 1.0;
        }
    }
    let cap = cap as usize;
    if out.len() > cap {
        out.drain(0..out.len() - cap);
    }
    out
}

// ---------------------------------------------------------------- presets

/// A ready-made emitter.
pub struct ParticlePreset {
    pub id: &'static str,
    pub label: &'static str,
    /// One line, plain words.
    pub description: &'static str,
    pub icon: &'static str,
    /// Everything but where it sits: as the fields of a shape, in the order today's presets give them.
    pub values: fn() -> serde_json::Map<String, Value>,
}

/// What every preset starts from.
fn base() -> serde_json::Map<String, Value> {
    let v = json!({
        "emitter": "point", "width": 0, "height": 0, "rate": 20, "burst": 0, "emitFor": 0, "life": 1.5, "variance": 0.4, "speed": 80,
        "direction": -90, "spread": 30, "gravity": 0, "wind": 0, "drag": 0, "sizeStart": 8, "sizeEnd": 2, "colorStart": "#ffffff", "colorEnd": "#ffffff",
        "opacityStart": 1, "opacityEnd": 0, "spin": 0, "sprite": "dot", "opacity": 1
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

/// `{ ...base, ...changes }`: keys already in the base keep their place, new ones go on the end (as an object spread orders them).
fn over(changes: Value) -> serde_json::Map<String, Value> {
    let mut m = base();
    if let Value::Object(c) = changes {
        for (k, v) in c {
            m.insert(k, v);
        }
    }
    m
}

fn sparkle() -> serde_json::Map<String, Value> {
    over(json!({ "preset": "sparkle", "rate": 0, "burst": 36, "life": 0.9, "variance": 0.5, "speed": 260, "spread": 180, "drag": 3, "sizeStart": 16, "sizeEnd": 2, "colorStart": "#fff6a8", "colorEnd": "#ff9ad5", "spin": 180, "sprite": "spark" }))
}
fn smoke() -> serde_json::Map<String, Value> {
    over(json!({ "preset": "smoke", "emitter": "line", "width": 24, "rate": 14, "life": 3, "variance": 0.4, "speed": 50, "spread": 14, "wind": 10, "drag": 0.4, "wobble": 6, "sizeStart": 22, "sizeEnd": 90, "colorStart": "#9a9aa6", "colorEnd": "#d9d9e0", "opacityStart": 0.55, "opacityEnd": 0, "spin": 20, "sprite": "soft", "prewarm": true }))
}
fn rain() -> serde_json::Map<String, Value> {
    over(json!({ "preset": "rain", "emitter": "line", "width": 800, "rate": 160, "life": 1.2, "variance": 0.2, "speed": 700, "direction": 90, "spread": 3, "wind": 30, "sizeStart": 2, "sizeEnd": 2, "colorStart": "#9fc7ff", "colorEnd": "#9fc7ff", "opacityStart": 0.7, "opacityEnd": 0.7, "sprite": "streak", "prewarm": true }))
}
fn snow() -> serde_json::Map<String, Value> {
    over(json!({ "preset": "snow", "emitter": "line", "width": 800, "rate": 26, "life": 8, "variance": 0.5, "speed": 60, "direction": 90, "spread": 10, "wind": 4, "wobble": 14, "sizeStart": 9, "sizeEnd": 9, "colorStart": "#ffffff", "colorEnd": "#eaf4ff", "opacityStart": 0.95, "opacityEnd": 0.95, "spin": 40, "sprite": "flake", "prewarm": true }))
}
fn confetti() -> serde_json::Map<String, Value> {
    over(json!({ "preset": "confetti", "rate": 0, "burst": 90, "life": 3, "variance": 0.5, "speed": 520, "spread": 40, "gravity": 420, "drag": 1.6, "wobble": 8, "sizeStart": 12, "sizeEnd": 12, "colorStart": "#ff5d8f", "colorEnd": "#3ec7ff", "colorBy": "random", "opacityStart": 1, "opacityEnd": 1, "spin": 540, "sprite": "confetti" }))
}
fn dust() -> serde_json::Map<String, Value> {
    over(json!({ "preset": "dust", "emitter": "area", "width": 600, "height": 400, "rate": 6, "life": 6, "variance": 0.6, "speed": 6, "spread": 180, "wobble": 10, "sizeStart": 3, "sizeEnd": 3, "colorStart": "#fff1c9", "colorEnd": "#fff1c9", "opacityStart": 0.8, "opacityEnd": 0, "sprite": "soft", "prewarm": true }))
}

/// `PARTICLE_PRESETS`.
pub const PARTICLE_PRESETS: [ParticlePreset; 6] = [
    ParticlePreset { id: "sparkle", label: "Sparkle burst", description: "A pop of twinkly stars that flies out and fades. Great for magic, a ding, or a level up.", icon: "pt-burst", values: sparkle },
    ParticlePreset { id: "smoke", label: "Smoke", description: "Soft puffs that rise, spread and fade. Chimneys, campfires, steam.", icon: "pt-smoke", values: smoke },
    ParticlePreset { id: "rain", label: "Rain", description: "Streaks falling from the top of the stage. Turn the wind up for a storm.", icon: "pt-rain", values: rain },
    ParticlePreset { id: "snow", label: "Snow", description: "Flakes drifting down and swaying, already falling when it starts.", icon: "pt-snow", values: snow },
    ParticlePreset { id: "confetti", label: "Confetti", description: "A cheerful burst of paper bits that flutter down. Parties and wins.", icon: "pt-confetti", values: confetti },
    ParticlePreset { id: "dust", label: "Dust", description: "A few tiny specks floating in the air. Quiet, sunny rooms and old attics.", icon: "pt-dust", values: dust },
];

/// `presetById`.
pub fn preset_by_id(id: Option<&str>) -> Option<&'static ParticlePreset> {
    PARTICLE_PRESETS.iter().find(|p| Some(p.id) == id)
}

/// `newParticles`: a new emitter from a preset, centred at (x, y). Wide presets (rain, snow, dust) fit the stage width.
pub fn new_particles(id: &str, preset_id: &str, at: (f64, f64), stage: Option<(f64, f64)>, seed: f64) -> Value {
    let p = preset_by_id(Some(preset_id)).unwrap_or(&PARTICLE_PRESETS[0]);
    let mut v = (p.values)();
    if let Some((w, h)) = stage {
        if p.id == "rain" || p.id == "snow" {
            v.insert("width".into(), num(round(w * 1.2)));
        }
        if p.id == "dust" {
            v.insert("width".into(), num(w));
            v.insert("height".into(), num(h));
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("id".into(), json!(id));
    out.insert("type".into(), json!("particles"));
    out.insert("transform".into(), json!({ "x": num(at.0), "y": num(at.1), "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0 }));
    out.insert("seed".into(), num(seed));
    out.extend(v);
    Value::Object(out)
}

/// The looks a particle can have, and what the panel calls them.
pub const SPRITES: [(&str, &str); 9] = [("dot", "Dot"), ("soft", "Soft puff"), ("square", "Square"), ("star", "Star"), ("spark", "Twinkle"), ("streak", "Streak"), ("confetti", "Paper bit"), ("flake", "Snowflake"), ("symbol", "A symbol")];

/// A box on the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmitterBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `emitterBox`: the emitter's own box on the stage, for selecting and moving it (never smaller than `min`).
/// The emitter's box before its own transform (centred on its position) and the matrix that puts it on the stage.
pub fn emitter_own_box(s: &Value, min_size: f64) -> (EmitterBox, Mat) {
    let m = emitter_matrix(s.get("transform").unwrap_or(&Value::Null));
    let width = if s_of(s, "emitter") == Some("point") { 0.0 } else { f_or(s, "width", 0.0) };
    let height = if s_of(s, "emitter") == Some("area") { f_or(s, "height", 0.0) } else { 0.0 };
    let (hw, hh) = (max(min_size, width) / 2.0, max(min_size, height) / 2.0);
    (EmitterBox { x: -hw, y: -hh, w: hw * 2.0, h: hh * 2.0 }, m)
}

pub fn emitter_box(s: &Value, min_size: f64) -> EmitterBox {
    let m = emitter_matrix(s.get("transform").unwrap_or(&Value::Null));
    let width = if s_of(s, "emitter") == Some("point") { 0.0 } else { f_or(s, "width", 0.0) };
    let height = if s_of(s, "emitter") == Some("area") { f_or(s, "height", 0.0) } else { 0.0 };
    let (hw, hh) = (max(min_size, width) / 2.0, max(min_size, height) / 2.0);
    let pts = [(-hw, -hh), (hw, -hh), (-hw, hh), (hw, hh)].map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let x = pts.iter().fold(f64::INFINITY, |a, p| a.min(p.0));
    let y = pts.iter().fold(f64::INFINITY, |a, p| a.min(p.1));
    let x1 = pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.0));
    let y1 = pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.1));
    EmitterBox { x, y, w: x1 - x, h: y1 - y }
}
