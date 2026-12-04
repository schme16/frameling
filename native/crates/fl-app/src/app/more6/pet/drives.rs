//! Quill's appetites. Six small rhythms, each between 0 and 1, that make him fancy one thing over another: a nap, a look out of the window,
//! a snack, a go at the toy. They are not needs. Nothing here ever goes wrong when a drive is high or low, nothing is saved, and nothing
//! grows while you are away: they start each run softly from the time of day and then look after themselves, because every one of them has
//! something he does on his own that settles it.
//!
//! Pure on purpose (no window, no clock, no random numbers), so a whole afternoon of him is a unit test.

use std::f32::consts::TAU;

use super::objects::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drive {
    Energy,
    Curiosity,
    Playfulness,
    Creativity,
    Snackiness,
    Sociability,
}

pub const DRIVES: [Drive; 6] = [Drive::Energy, Drive::Curiosity, Drive::Playfulness, Drive::Creativity, Drive::Snackiness, Drive::Sociability];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drives {
    pub energy: f32,
    pub curiosity: f32,
    pub playfulness: f32,
    pub creativity: f32,
    pub snackiness: f32,
    pub sociability: f32,
}

/// What the world is doing that moves his drives along.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct WorldSignals {
    /// You are about: something moved in Frameling lately.
    pub user_present: bool,
    /// You are in the middle of drawing. He gives you room: his wish for company settles instead of climbing.
    pub in_flow: bool,
    /// Strokes since the last step.
    pub new_strokes: u32,
}

impl Drives {
    /// Where a run starts, from the hour of the day (0 to 24): peppier in the morning, cosier at night, a little hungrier near mealtimes,
    /// and a bit more in the mood to make things in the evening. Never near the ends, so he always has a taste for something.
    pub fn for_hour(hour: f32) -> Drives {
        let h = if hour.is_finite() { hour.rem_euclid(24.0) } else { 12.0 };
        let wave = |peak: f32| (TAU * (h - peak) / 24.0).cos();
        let mut d = Drives {
            energy: 0.58 + 0.27 * wave(9.0),
            curiosity: 0.5 + 0.1 * wave(15.0),
            playfulness: 0.45 + 0.2 * wave(10.0),
            creativity: 0.45 + 0.2 * wave(20.0),
            snackiness: 0.35 + 0.15 * (TAU * (h - 12.5) / 12.0).cos(),
            sociability: 0.5,
        };
        d.settle();
        d
    }

    #[cfg(test)]
    pub fn get(&self, d: Drive) -> f32 {
        match d {
            Drive::Energy => self.energy,
            Drive::Curiosity => self.curiosity,
            Drive::Playfulness => self.playfulness,
            Drive::Creativity => self.creativity,
            Drive::Snackiness => self.snackiness,
            Drive::Sociability => self.sociability,
        }
    }

    fn slot(&mut self, d: Drive) -> &mut f32 {
        match d {
            Drive::Energy => &mut self.energy,
            Drive::Curiosity => &mut self.curiosity,
            Drive::Playfulness => &mut self.playfulness,
            Drive::Creativity => &mut self.creativity,
            Drive::Snackiness => &mut self.snackiness,
            Drive::Sociability => &mut self.sociability,
        }
    }

    /// Something happened that stirs a drive (a new drawing on the wall, a scratch). Always stays between 0 and 1.
    pub fn bump(&mut self, d: Drive, by: f32) {
        let v = self.slot(d);
        *v = (*v + by).clamp(0.0, 1.0);
        if !v.is_finite() {
            *v = 0.5;
        }
    }

    /// Back into 0 to 1, with anything odd put to the middle.
    pub fn settle(&mut self) {
        for d in DRIVES {
            let v = self.slot(d);
            *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
        }
    }

    /// True when every drive is a real number between 0 and 1.
    #[cfg(test)]
    pub fn is_sane(&self) -> bool {
        DRIVES.iter().all(|d| {
            let v = self.get(*d);
            v.is_finite() && (0.0..=1.0).contains(&v)
        })
    }
}

/// Moves the drives `dt_s` seconds on. Each one climbs slowly by itself (slower the nearer the top), and is settled by what he is doing about
/// it. A step bigger than a few seconds is no more than a few seconds: coming back to it never catches up on the time you were away.
pub fn step_drives(d: &mut Drives, dt_s: f32, active: Option<Kind>, w: &WorldSignals) {
    let dt = if dt_s.is_finite() { dt_s.clamp(0.0, 2.5) } else { 0.0 };
    let climb = |v: f32, rate: f32| rate * (1.0 - 0.6 * v) * dt;
    // Energy: a little goes with hopping and playing, it comes back resting and most of all asleep, and it leans towards a middling level.
    let e = d.energy;
    d.energy += match active {
        Some(Kind::Sleep) => 0.04 * dt,
        Some(Kind::Rest) => 0.012 * dt,
        Some(Kind::Play) => -0.008 * dt,
        Some(Kind::Stroll) => -0.004 * dt,
        _ => 0.0,
    } + 0.0015 * (0.6 - e) * dt;
    d.curiosity += climb(d.curiosity, 0.006) - if active == Some(Kind::Look) { 0.05 * dt } else { 0.0 };
    // He only gets lively when he has the energy for it.
    if d.energy > 0.55 {
        d.playfulness += climb(d.playfulness, 0.007);
    }
    d.playfulness -= if active == Some(Kind::Play) { 0.06 * dt } else { 0.0 };
    d.creativity += climb(d.creativity, 0.005) - if active == Some(Kind::Create) { 0.05 * dt } else { 0.0 };
    d.creativity += (0.04 * w.new_strokes as f32).min(0.2) * (1.0 - d.creativity);
    d.snackiness += climb(d.snackiness, 0.003) - if active == Some(Kind::Snack) { 0.09 * dt } else { 0.0 };
    // Company: it climbs when you are about, settles while you are in the middle of drawing so he never nags, and a bit of fuss settles it.
    d.sociability += if w.in_flow {
        -0.005 * dt
    } else if w.user_present {
        climb(d.sociability, 0.01)
    } else {
        0.0
    } - if active == Some(Kind::Social) { 0.05 * dt } else { 0.0 };
    d.settle();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hour_starts_him_somewhere_sensible_and_peppier_in_the_morning() {
        for i in 0..=480 {
            let d = Drives::for_hour(i as f32 * 0.05);
            assert!(d.is_sane());
            for dr in DRIVES {
                assert!((0.1..=0.95).contains(&d.get(dr)), "{dr:?} at {i}");
            }
        }
        assert!(Drives::for_hour(9.0).energy > Drives::for_hour(23.0).energy + 0.3);
        assert!(Drives::for_hour(f32::NAN).is_sane());
        assert!(Drives::for_hour(-5.0).is_sane() && Drives::for_hour(400.0).is_sane());
    }

    #[test]
    fn bumps_never_leave_nought_to_one() {
        let mut d = Drives::for_hour(12.0);
        d.bump(Drive::Curiosity, 40.0);
        d.bump(Drive::Energy, -40.0);
        d.bump(Drive::Snackiness, f32::NAN);
        assert_eq!((d.curiosity, d.energy), (1.0, 0.0));
        assert!(d.is_sane());
    }

    #[test]
    fn left_alone_the_appetites_climb_and_each_one_is_settled_by_its_own_doing() {
        let w = WorldSignals { user_present: true, ..Default::default() };
        let mut d = Drives { energy: 0.7, curiosity: 0.2, playfulness: 0.2, creativity: 0.2, snackiness: 0.2, sociability: 0.2 };
        for _ in 0..600 {
            step_drives(&mut d, 0.1, None, &w);
        }
        assert!(d.curiosity > 0.3 && d.creativity > 0.25 && d.sociability > 0.3, "{d:?}");
        for (kind, drive) in [(Kind::Look, Drive::Curiosity), (Kind::Play, Drive::Playfulness), (Kind::Create, Drive::Creativity), (Kind::Snack, Drive::Snackiness), (Kind::Social, Drive::Sociability)] {
            let mut x = Drives { energy: 0.7, curiosity: 0.9, playfulness: 0.9, creativity: 0.9, snackiness: 0.9, sociability: 0.9 };
            let before = x.get(drive);
            for _ in 0..100 {
                step_drives(&mut x, 0.1, Some(kind), &w);
            }
            assert!(x.get(drive) < before - 0.1, "{kind:?} settles {drive:?}");
        }
        let mut x = Drives { energy: 0.2, ..d };
        for _ in 0..200 {
            step_drives(&mut x, 0.1, Some(Kind::Sleep), &w);
        }
        assert!(x.energy > 0.5, "a sleep puts the energy back");
    }

    #[test]
    fn a_wish_for_company_settles_while_you_are_in_the_middle_of_drawing() {
        let mut d = Drives::for_hour(12.0);
        d.sociability = 0.8;
        for _ in 0..300 {
            step_drives(&mut d, 0.1, None, &WorldSignals { user_present: true, in_flow: true, new_strokes: 0 });
        }
        assert!(d.sociability < 0.7);
    }

    #[test]
    fn a_long_gap_is_only_a_few_seconds_and_strokes_stir_creativity_a_little() {
        let mut a = Drives::for_hour(10.0);
        let mut b = a;
        step_drives(&mut a, 30.0 * 86_400.0, None, &WorldSignals::default());
        step_drives(&mut b, 2.5, None, &WorldSignals::default());
        assert_eq!(a, b, "a month is no more than a moment: nothing builds up while you are away");
        let mut c = Drives { creativity: 0.1, ..a };
        step_drives(&mut c, 0.1, None, &WorldSignals { new_strokes: 50, ..Default::default() });
        assert!(c.creativity > 0.25 && c.creativity < 0.4, "{}", c.creativity);
        step_drives(&mut c, f32::NAN, None, &WorldSignals::default());
        assert!(c.is_sane());
    }
}
