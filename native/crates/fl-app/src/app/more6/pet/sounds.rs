//! When Quill's room makes a sound, and which. The six sounds themselves are in `edit/cue.rs`; this is the rule for letting them out.
//! Every one is just for fun, so it follows three switches: Sounds in Preferences, his own `quill.sounds` setting, and Reduce motion.

use crate::app::edit::cue::{pet_allowed, play_pitched, rally_pitch, Cue};

/// Whether his room may make sounds now, and how loud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sounds {
    pub on: bool,
    pub volume: f64,
}

impl Sounds {
    /// From the three switches. Tests never make a sound.
    pub fn new(app_sounds: bool, quill_sounds: bool, reduced: bool, volume: f64) -> Sounds {
        Sounds { on: pet_allowed(app_sounds, quill_sounds, reduced) && !cfg!(test), volume }
    }

    /// Plays one now, if he may. `pitch` is 1 for the sound as written.
    pub fn play(&self, cue: Cue, pitch: f64) {
        if self.on && play_pitched(cue, self.volume, pitch) {
            super::panel::trace(&format!("cue {}", cue.id()));
        }
    }

    /// The note of a rally: one step higher for each hit.
    pub fn rally(&self, count: u32) {
        self.play(Cue::PetRally, rally_pitch(count));
    }

    /// A toy landing: a little higher and lighter the softer it hits, from its speed in pixels a second.
    pub fn bounce(&self, speed: f32) {
        self.play(Cue::PetToyBounce, toy_pitch(speed));
    }
}

/// How the pitch of a bounce follows how hard it landed: 0.8 for a hard thud up to 1.25 for a gentle tap.
pub fn toy_pitch(speed: f32) -> f64 {
    let s = if speed.is_finite() { (speed / 900.0).clamp(0.0, 1.0) } else { 0.5 };
    1.25 - 0.45 * s as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_soft_landing_is_higher_than_a_hard_one_and_nothing_is_out_of_range() {
        assert!(toy_pitch(100.0) > toy_pitch(500.0) && toy_pitch(500.0) > toy_pitch(900.0));
        for s in [0.0, 150.0, 900.0, 5000.0, f32::NAN, f32::INFINITY, -4.0] {
            let p = toy_pitch(s);
            assert!(p.is_finite() && (0.79..=1.26).contains(&p), "{s}: {p}");
        }
    }

    #[test]
    fn no_sound_gets_out_in_a_test_and_the_switches_all_count() {
        // In a test `on` is always false, whatever the switches say, so nothing here can make a noise.
        assert!(!Sounds::new(true, true, false, 0.6).on);
        assert!(!Sounds::new(false, true, false, 0.6).on);
    }
}
