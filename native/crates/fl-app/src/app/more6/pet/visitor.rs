//! Who drops by his window: a small bird that lands on the sill, a butterfly, a leaf blown past. One at a time, every two to four minutes of
//! his room being watched, and never at night or in the rain. Pure: `step` is told how long it has been, what the sky is like and a random
//! number, and says what happened. The window paints a visitor from `pose`; Quill hears of one from `watchable`.
//!
//! Positions are in the window's own measure: left to right 0 to 1 across the glass, top to bottom 0 to 1, with the sill at the bottom (1).

use super::sky::{SkyState, Weather};

/// Quiet between visitors, in seconds: a random one between these.
pub const EVERY_S: (f32, f32) = (120.0, 240.0);
/// How long a visitor takes to come in, before Quill can be told about it.
pub const ARRIVE_S: f32 = 1.2;
/// How long it takes to go.
pub const LEAVE_S: f32 = 1.2;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum VisitorKind {
    Bird,
    Butterfly,
    Leaf,
}

impl VisitorKind {
    pub fn id(self) -> &'static str {
        match self {
            VisitorKind::Bird => "bird",
            VisitorKind::Butterfly => "butterfly",
            VisitorKind::Leaf => "leaf",
        }
    }

    pub fn parse(s: &str) -> Option<VisitorKind> {
        [VisitorKind::Bird, VisitorKind::Butterfly, VisitorKind::Leaf].into_iter().find(|k| k.id() == s.trim().to_ascii_lowercase())
    }

    /// How long one stays, in seconds: a random one in this range.
    fn stay_s(self) -> (f32, f32) {
        match self {
            VisitorKind::Bird => (13.0, 19.0),
            VisitorKind::Butterfly => (10.0, 14.0),
            VisitorKind::Leaf => (8.0, 11.0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Visitor {
    pub kind: VisitorKind,
    /// A number that is different for each one, so Quill takes each only once.
    pub serial: u64,
    /// Seconds since it came into view.
    pub age: f32,
    /// When it starts to go, in seconds from arriving.
    pub leave_at: f32,
    /// How long the whole visit was meant to take, so a frightened one keeps to its path as it goes.
    pub span: f32,
    /// A number between 0 and 1 that makes this one's path its own: which side it comes from, where it sits.
    pub seed: f32,
    pub startled: bool,
}

impl Visitor {
    /// When it has gone, in seconds from arriving.
    pub fn end(&self) -> f32 {
        self.leave_at + LEAVE_S
    }

    pub fn leaving(&self) -> bool {
        self.age >= self.leave_at
    }
}

/// Where a visitor is and how it looks right now.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    /// 0 to 1 round and round, for a wing.
    pub flap: f32,
    /// A bird on the sill: still, hopping now and then.
    pub sitting: bool,
    /// Faces right (or drifts that way).
    pub right: bool,
    /// How far it is turned, in radians (a leaf turning over).
    pub turn: f32,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Visitor {
    pub fn pose(&self) -> Pose {
        let s = self.seed.clamp(0.0, 1.0);
        let from_left = s < 0.5;
        let dir = if from_left { 1.0 } else { -1.0 };
        let age = self.age.max(0.0);
        match self.kind {
            VisitorKind::Bird => {
                // On one side of the bar between the panes or the other, never behind it.
                let spot = if (s * 7.31).fract() < 0.5 { 0.14 + 0.2 * (s * 13.7).fract() } else { 0.66 + 0.2 * (s * 13.7).fract() };
                let (enter_x, exit_x): (f32, f32) = if from_left { (-0.25, 1.25) } else { (1.25, -0.25) };
                if age < ARRIVE_S {
                    let t = ease(age / ARRIVE_S);
                    // A swoop down onto the sill: in from the side, high, then settling.
                    let x = enter_x + (spot - enter_x) * t;
                    let y = 0.1 + 0.88 * t * t - 0.2 * (std::f32::consts::PI * t).sin();
                    Pose { x, y, flap: (age * 9.0).fract(), sitting: false, right: from_left, turn: 0.0 }
                } else if age < self.leave_at {
                    // On the sill, with a hop to one side and back every so often.
                    let hop = ((age * 0.55 + s * 5.0).sin() * 0.5 + 0.5).powi(6);
                    let shift = 0.05 * (age * 0.3 + s * 9.0).sin();
                    Pose { x: spot + shift, y: 1.0 - 0.06 * hop, flap: 0.0, sitting: hop < 0.2, right: (age * 0.3 + s * 9.0).cos() > 0.0, turn: 0.0 }
                } else {
                    let t = ease((age - self.leave_at) / LEAVE_S);
                    // Up and away, off the way it did not come, or the way it faces if it was startled.
                    let away = if self.startled { dir } else { -dir };
                    let x = spot + (if away > 0.0 { exit_x.max(enter_x) } else { exit_x.min(enter_x) } - spot) * t;
                    Pose { x, y: 1.0 - 1.15 * t * t, flap: (age * 11.0).fract(), sitting: false, right: away > 0.0, turn: 0.0 }
                }
            }
            VisitorKind::Butterfly => {
                // Drifts across the glass on a wandering line, with a quick wing.
                let t = (age / self.span.max(1.0)).clamp(0.0, 1.0);
                let x = if from_left { -0.15 + 1.3 * t } else { 1.15 - 1.3 * t };
                let y = 0.45 + 0.22 * (age * 1.7 + s * 6.0).sin() + 0.08 * (age * 4.3).sin() - 0.1 * (t - 0.5);
                let y = if self.startled && self.leaving() { y - 0.5 * ease((age - self.leave_at) / LEAVE_S) } else { y };
                Pose { x, y, flap: (age * 6.0).fract(), sitting: false, right: from_left, turn: 0.0 }
            }
            VisitorKind::Leaf => {
                let t = (age / self.span.max(1.0)).clamp(0.0, 1.0);
                let blown = if self.startled && self.leaving() { 0.7 * ease((age - self.leave_at) / LEAVE_S) } else { 0.0 };
                let x = if from_left { -0.12 + 1.24 * t + blown } else { 1.12 - 1.24 * t - blown };
                let y = -0.1 + 1.0 * t + 0.1 * (age * 2.1 + s * 4.0).sin();
                Pose { x, y, flap: 0.0, sitting: false, right: from_left, turn: age * 2.6 + s * 6.0 }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VisitorEvent {
    Arrived(VisitorKind),
    Left(VisitorKind),
    Startled(VisitorKind),
}

/// What he is watching for at his window.
#[derive(Clone, Debug)]
pub struct Visitors {
    pub current: Option<Visitor>,
    /// Seconds until the next one is due.
    pub next_in_s: f32,
    serial: u64,
    /// Quiet between visitors, a random one in this range. `FRAMELING_PET_VISITOR_S` shortens it, for clips.
    every: (f32, f32),
    /// Only this kind comes, whatever the sky is doing. For clips.
    forced: Option<VisitorKind>,
}

/// Which visitor the sky allows, from a random number 0 to 1. None when nothing would come: night, rain, or too cold and dark.
pub fn pick_kind(sky: &SkyState, r: f32) -> Option<VisitorKind> {
    if sky.daylight < 0.45 {
        return None;
    }
    match sky.weather {
        Weather::Rain => None,
        Weather::Snow => Some(VisitorKind::Bird),
        Weather::Breezy => Some(if r < 0.6 { VisitorKind::Leaf } else { VisitorKind::Bird }),
        Weather::Clear => Some(if sky.warm && r < 0.45 { VisitorKind::Butterfly } else { VisitorKind::Bird }),
        Weather::Cloudy => Some(if sky.warm && r < 0.2 { VisitorKind::Butterfly } else { VisitorKind::Bird }),
    }
}

impl Visitors {
    pub fn new(every: (f32, f32), forced: Option<VisitorKind>, rng: &mut dyn FnMut() -> f64) -> Visitors {
        let mut v = Visitors { current: None, next_in_s: 0.0, serial: 0, every, forced };
        v.next_in_s = v.gap(rng);
        v
    }

    fn gap(&self, rng: &mut dyn FnMut() -> f64) -> f32 {
        let (lo, hi) = self.every;
        lo + (hi - lo).max(0.0) * rng() as f32
    }

    /// Moves it on `dt` seconds. A gap of more than a few seconds (the window was hidden) is not lived through.
    pub fn step(&mut self, dt: f32, sky: &SkyState, rng: &mut dyn FnMut() -> f64) -> Vec<VisitorEvent> {
        let mut ev = Vec::new();
        if !dt.is_finite() || dt <= 0.0 || dt > 5.0 {
            return ev;
        }
        if let Some(v) = &mut self.current {
            v.age += dt;
            if v.age >= v.end() {
                ev.push(VisitorEvent::Left(v.kind));
                self.current = None;
                self.next_in_s = self.gap(rng);
            }
            return ev;
        }
        self.next_in_s -= dt;
        if self.next_in_s <= 0.0 {
            let kind = self.forced.or_else(|| pick_kind(sky, rng() as f32));
            match kind {
                Some(k) => {
                    let (lo, hi) = k.stay_s();
                    let stay = lo + (hi - lo) * rng() as f32;
                    self.serial += 1;
                    let seed = rng() as f32;
                    self.current = Some(Visitor { kind: k, serial: self.serial, age: 0.0, leave_at: ARRIVE_S + stay, span: ARRIVE_S + stay + LEAVE_S, seed, startled: false });
                    ev.push(VisitorEvent::Arrived(k));
                }
                // Not the weather for it: try again in a little while.
                None => self.next_in_s = 40.0,
            }
        }
        ev
    }

    /// A tap on the glass: whatever is there takes fright and goes.
    pub fn startle(&mut self) -> Option<VisitorEvent> {
        let v = self.current.as_mut()?;
        if v.leaving() {
            return None;
        }
        v.startled = true;
        v.leave_at = v.age.max(ARRIVE_S);
        Some(VisitorEvent::Startled(v.kind))
    }

    /// One he can be told about: it has come in, it is still here and it has not been frightened off. With how many seconds are left.
    pub fn watchable(&self) -> Option<(u64, VisitorKind, f32)> {
        let v = self.current.as_ref()?;
        (v.age >= ARRIVE_S * 0.6 && !v.leaving() && !v.startled).then_some((v.serial, v.kind, v.leave_at - v.age))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded(mut s: u32) -> impl FnMut() -> f64 {
        move || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 8) as f64 / 16_777_216.0
        }
    }

    fn day_sky() -> SkyState {
        // A clear, warm midday.
        let d = (20_000u32..20_400).find(|d| (3..6).all(|b| super::super::sky::weather_for(*d, b, false) == Weather::Clear)).unwrap();
        SkyState::at(12.0, d, false, 0.0)
    }

    /// Runs an hour of watching, a quarter of a second at a time.
    fn hour_of(sky: &SkyState, seed: u32) -> Vec<(f32, VisitorEvent)> {
        let mut rng = seeded(seed);
        let mut v = Visitors::new(EVERY_S, None, &mut rng);
        let mut out = Vec::new();
        let mut t = 0.0;
        while t < 3600.0 {
            for e in v.step(0.25, sky, &mut rng) {
                out.push((t, e));
            }
            t += 0.25;
        }
        out
    }

    #[test]
    fn one_comes_every_two_to_four_minutes_of_watching_and_goes_again() {
        let ev = hour_of(&day_sky(), 3);
        let arrivals: Vec<f32> = ev.iter().filter(|(_, e)| matches!(e, VisitorEvent::Arrived(_))).map(|x| x.0).collect();
        let lefts: Vec<f32> = ev.iter().filter(|(_, e)| matches!(e, VisitorEvent::Left(_))).map(|x| x.0).collect();
        assert!(arrivals.len() >= 10 && arrivals.len() <= 28, "{}", arrivals.len());
        assert!(lefts.len() + 1 >= arrivals.len());
        // The wait from one leaving to the next arriving is two to four minutes.
        for (l, a) in lefts.iter().zip(arrivals.iter().skip(1)) {
            let gap = a - l;
            assert!((119.0..=241.0).contains(&gap), "gap {gap}");
        }
        // Only one at a time.
        let mut here = 0;
        for (_, e) in &ev {
            match e {
                VisitorEvent::Arrived(_) => here += 1,
                VisitorEvent::Left(_) => here -= 1,
                _ => {}
            }
            assert!((0..=1).contains(&here));
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_visitors() {
        assert_eq!(hour_of(&day_sky(), 9), hour_of(&day_sky(), 9));
        assert_ne!(hour_of(&day_sky(), 9), hour_of(&day_sky(), 10));
    }

    #[test]
    fn nothing_comes_at_night_or_in_the_rain_and_the_wait_goes_on() {
        let night = SkyState::at(23.0, 20_000, false, 0.0);
        assert!(hour_of(&night, 1).is_empty());
        let wet = (20_000u32..20_400).find(|d| super::super::sky::weather_for(*d, 4, false) == Weather::Rain).unwrap();
        assert!(hour_of(&SkyState::at(13.0, wet, false, 0.0), 1).is_empty());
        assert!(pick_kind(&night, 0.1).is_none());
    }

    #[test]
    fn the_kind_follows_the_weather() {
        let mut s = day_sky();
        s.weather = Weather::Clear;
        assert_eq!(pick_kind(&s, 0.1), Some(VisitorKind::Butterfly));
        assert_eq!(pick_kind(&s, 0.9), Some(VisitorKind::Bird));
        s.warm = false;
        assert_eq!(pick_kind(&s, 0.1), Some(VisitorKind::Bird));
        s.weather = Weather::Breezy;
        assert_eq!(pick_kind(&s, 0.1), Some(VisitorKind::Leaf));
        s.weather = Weather::Snow;
        assert_eq!(pick_kind(&s, 0.1), Some(VisitorKind::Bird));
        s.weather = Weather::Rain;
        assert_eq!(pick_kind(&s, 0.5), None);
    }

    #[test]
    fn a_visitor_is_for_him_to_watch_once_it_is_in_and_until_it_starts_to_go() {
        let mut rng = seeded(5);
        let mut v = Visitors::new((1.0, 1.0), Some(VisitorKind::Bird), &mut rng);
        let sky = day_sky();
        let mut seen = None;
        let mut left_s = f32::MAX;
        for _ in 0..400 {
            v.step(0.1, &sky, &mut rng);
            match (v.watchable(), seen) {
                (Some((n, k, left)), None) => {
                    seen = Some((n, k));
                    assert!(v.current.unwrap().age >= ARRIVE_S * 0.6);
                    assert!(left > 5.0);
                }
                (Some((_, _, left)), Some(_)) => {
                    assert!(left < left_s + 1e-3, "counts down");
                    left_s = left;
                }
                _ => {}
            }
            if seen.is_some() && v.watchable().is_none() {
                break;
            }
        }
        assert_eq!(seen.map(|s| s.1), Some(VisitorKind::Bird));
        // By then it has begun to go.
        assert!(v.current.is_none_or(|c| c.leaving()));
    }

    #[test]
    fn a_tap_sends_it_off_at_once_and_it_is_no_longer_for_watching() {
        let mut rng = seeded(8);
        let mut v = Visitors::new((1.0, 1.0), Some(VisitorKind::Bird), &mut rng);
        let sky = day_sky();
        while v.watchable().is_none() {
            v.step(0.1, &sky, &mut rng);
        }
        assert_eq!(v.startle(), Some(VisitorEvent::Startled(VisitorKind::Bird)));
        assert!(v.watchable().is_none());
        // It is gone within a couple of seconds.
        let mut left = false;
        for _ in 0..30 {
            if v.step(0.1, &sky, &mut rng).contains(&VisitorEvent::Left(VisitorKind::Bird)) {
                left = true;
                break;
            }
        }
        assert!(left && v.current.is_none());
        // A tap with nobody there does nothing, and a second tap on one going does nothing more.
        assert_eq!(v.startle(), None);
    }

    #[test]
    fn every_pose_is_a_real_place_and_a_bird_sits_on_the_sill() {
        for kind in [VisitorKind::Bird, VisitorKind::Butterfly, VisitorKind::Leaf] {
            for seed in [0.0, 0.2, 0.49, 0.5, 0.8, 1.0] {
                let mut v = Visitor { kind, serial: 1, age: 0.0, leave_at: 10.0, span: 11.2, seed, startled: false };
                while v.age <= v.end() {
                    let p = v.pose();
                    assert!(p.x.is_finite() && p.y.is_finite() && p.flap.is_finite() && p.turn.is_finite(), "{kind:?} {seed} {}", v.age);
                    assert!((-0.4..=1.4).contains(&p.x) && (-0.4..=1.1).contains(&p.y), "{kind:?} {seed} {}: {p:?}", v.age);
                    if kind == VisitorKind::Bird && v.age > ARRIVE_S + 0.1 && v.age < v.leave_at {
                        assert!(p.y > 0.9 && p.y <= 1.0, "on the sill: {p:?}");
                        assert!((0.08..=0.92).contains(&p.x) && !(0.4..=0.6).contains(&p.x), "{p:?}");
                    }
                    v.age += 0.05;
                }
            }
        }
    }

    #[test]
    fn a_gap_in_time_is_not_lived_through() {
        let mut rng = seeded(2);
        let mut v = Visitors::new((10.0, 10.0), None, &mut rng);
        let before = v.next_in_s;
        assert!(v.step(600.0, &day_sky(), &mut rng).is_empty());
        assert!(v.step(f32::NAN, &day_sky(), &mut rng).is_empty());
        assert_eq!(v.next_in_s, before);
    }
}
