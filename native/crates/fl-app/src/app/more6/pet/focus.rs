//! The silent focus sprint: a quarter of an hour or twenty-five minutes with Quill working quietly beside a little hourglass. It starts
//! only when you press it, never nags and never counts anything against you: when it is over he stretches, gives a little chirp and shows
//! you a trick, and that is all. Stopping early is just as fine.
//!
//! Pure functions over seconds, so the whole thing is tested without waiting.

use std::time::Instant;

/// The two lengths, in minutes.
pub const LENGTHS: [u32; 2] = [15, 25];

/// How long a sprint of this many minutes is, in seconds. `FRAMELING_PET_FOCUS_S` makes every sprint that many seconds, for clips.
pub fn seconds(mins: u32) -> f64 {
    if let Some(s) = std::env::var("FRAMELING_PET_FOCUS_S").ok().and_then(|v| v.parse::<f64>().ok()).filter(|n| n.is_finite() && *n >= 2.0 && *n <= 7200.0) {
        return s;
    }
    mins as f64 * 60.0
}

/// A sprint under way.
#[derive(Clone, Copy, Debug)]
pub struct Sprint {
    pub mins: u32,
    pub started: Instant,
    pub len_s: f64,
}

impl Sprint {
    pub fn start(mins: u32) -> Sprint {
        Sprint { mins, started: Instant::now(), len_s: seconds(mins) }
    }

    pub fn left_s(&self) -> f64 {
        (self.len_s - self.started.elapsed().as_secs_f64()).max(0.0)
    }

    /// How much of the sand has run through, 0 to 1.
    pub fn fraction(&self) -> f32 {
        fraction(self.len_s - self.left_s(), self.len_s)
    }

    pub fn over(&self) -> bool {
        self.left_s() <= 0.0
    }
}

/// How much of the sand has run through after `elapsed` of `len` seconds. A bad number is the start.
pub fn fraction(elapsed: f64, len: f64) -> f32 {
    if !elapsed.is_finite() || !len.is_finite() || len <= 0.0 {
        return 0.0;
    }
    (elapsed / len).clamp(0.0, 1.0) as f32
}

/// What is left, in plain words: "14 min left", "Under a minute".
pub fn left_words(left_s: f64) -> String {
    if !left_s.is_finite() || left_s <= 0.0 {
        return "All done".to_string();
    }
    if left_s < 60.0 {
        return "Under a minute".to_string();
    }
    format!("{} min left", (left_s / 60.0).ceil() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_quarter_of_an_hour_or_twenty_five_minutes() {
        assert_eq!(LENGTHS, [15, 25]);
        if std::env::var("FRAMELING_PET_FOCUS_S").is_err() {
            assert_eq!(seconds(15), 900.0);
            assert_eq!(seconds(25), 1500.0);
        }
    }

    #[test]
    fn the_sand_only_runs_one_way_and_a_bad_number_is_the_start() {
        assert_eq!(fraction(0.0, 900.0), 0.0);
        assert!((fraction(450.0, 900.0) - 0.5).abs() < 1e-6);
        assert_eq!(fraction(2000.0, 900.0), 1.0);
        for bad in [f64::NAN, -5.0, f64::INFINITY] {
            assert!((0.0..=1.0).contains(&fraction(bad, 900.0)));
        }
        assert_eq!(fraction(10.0, 0.0), 0.0);
    }

    #[test]
    fn what_is_left_is_said_in_plain_words_and_never_in_seconds() {
        assert_eq!(left_words(900.0), "15 min left");
        assert_eq!(left_words(61.0), "2 min left");
        assert_eq!(left_words(60.0), "1 min left");
        assert_eq!(left_words(59.0), "Under a minute");
        assert_eq!(left_words(0.5), "Under a minute");
        assert_eq!(left_words(0.0), "All done");
        assert_eq!(left_words(f64::NAN), "All done");
        for s in [900.0, 61.0, 30.0, 0.0] {
            assert!(!left_words(s).contains('\u{2014}'));
        }
    }

    #[test]
    fn a_sprint_runs_down_and_ends_without_any_fuss() {
        let s = Sprint { mins: 15, started: Instant::now(), len_s: 0.01 };
        assert!(!s.over() || s.left_s() == 0.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(s.over() && s.fraction() == 1.0 && s.left_s() == 0.0);
        let long = Sprint::start(25);
        assert!(!long.over() && long.fraction() < 0.01 || std::env::var("FRAMELING_PET_FOCUS_S").is_ok());
    }
}
