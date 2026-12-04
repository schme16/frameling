//! How Quill picks his words. A line is one of a set, and he never says the same one twice running: nothing he has said among his last five
//! is said again while there is anything else to say. Remarks that depend on where he is and what he has noticed (the rain, the night, a
//! moment he remembers) also wait their turn, so he comments now and then and never keeps on.
//!
//! Pure on purpose: the clock is passed in, so all of it is tested without waiting.

use std::collections::{BTreeMap, VecDeque};

/// How many of his last words he won't say again.
pub const REMEMBER: usize = 5;

/// What he said lately, newest last.
#[derive(Default, Debug)]
pub struct Recent(VecDeque<String>);

impl Recent {
    /// Picks one of a set by the roll (0 up to 1), leaving out anything he said among his last five. A set with only that to say says it
    /// anyway, except that it won't be the very last thing he said when there is another way to put it.
    pub fn pick(&mut self, all: &[String], roll: f64) -> String {
        if all.is_empty() {
            return String::new();
        }
        let fresh: Vec<&String> = all.iter().filter(|l| !self.0.contains(l)).collect();
        let pool: Vec<&String> = if !fresh.is_empty() {
            fresh
        } else {
            let not_last: Vec<&String> = all.iter().filter(|l| self.0.back() != Some(*l)).collect();
            if not_last.is_empty() { all.iter().collect() } else { not_last }
        };
        let roll = if roll.is_finite() { roll.clamp(0.0, 1.0) } else { 0.0 };
        let said = pool[((roll * pool.len() as f64) as usize).min(pool.len() - 1)].clone();
        self.0.retain(|l| *l != said);
        self.0.push_back(said.clone());
        while self.0.len() > REMEMBER {
            self.0.pop_front();
        }
        said
    }

    #[cfg(test)]
    fn said(&self) -> Vec<&str> {
        self.0.iter().map(String::as_str).collect()
    }
}

/// When each kind of remark was last made, in seconds on whatever clock is passed in.
#[derive(Default, Debug)]
pub struct Cooldowns(BTreeMap<&'static str, f64>);

impl Cooldowns {
    /// True, and starts the wait, when a remark of this kind hasn't been made for `gap_s` seconds.
    pub fn ready(&mut self, key: &'static str, now_s: f64, gap_s: f64) -> bool {
        if self.0.get(key).is_some_and(|at| now_s - *at < gap_s && now_s >= *at) {
            return false;
        }
        self.0.insert(key, now_s);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("line {i}")).collect()
    }

    #[test]
    fn he_never_says_one_of_his_last_five_again_while_there_is_something_else() {
        let all = set(8);
        let mut r = Recent::default();
        let mut said: Vec<String> = Vec::new();
        // Whatever the dice, over a long run no line comes back within five of itself.
        let mut roll: f64 = 0.1234;
        for _ in 0..400 {
            roll = (roll * 7919.0 + 0.371).fract();
            let l = r.pick(&all, roll);
            let from = said.len().saturating_sub(REMEMBER);
            assert!(!said[from..].contains(&l), "{l} came back within five");
            said.push(l);
        }
        assert_eq!(r.said().len(), REMEMBER);
    }

    #[test]
    fn a_short_set_gets_as_much_variety_as_it_has() {
        let mut r = Recent::default();
        let two = set(2);
        let mut last = r.pick(&two, 0.0);
        for i in 0..20 {
            let l = r.pick(&two, (i as f64 * 0.37).fract());
            assert_ne!(l, last, "twice running");
            last = l;
        }
        // One line is all he has, so one line is what he says.
        let one = set(1);
        assert_eq!(r.pick(&one, 0.9), "line 0");
        assert_eq!(r.pick(&one, 0.1), "line 0");
        assert_eq!(r.pick(&[], 0.5), "");
    }

    #[test]
    fn a_bad_roll_still_picks_something() {
        let all = set(3);
        let mut r = Recent::default();
        for roll in [f64::NAN, -4.0, 1.0, 9.0, f64::INFINITY] {
            assert!(all.contains(&r.pick(&all, roll)), "{roll}");
        }
    }

    #[test]
    fn a_remark_waits_its_turn() {
        let mut c = Cooldowns::default();
        assert!(c.ready("rain", 100.0, 360.0));
        assert!(!c.ready("rain", 200.0, 360.0));
        assert!(c.ready("night", 200.0, 360.0), "each kind waits on its own");
        assert!(c.ready("rain", 461.0, 360.0));
        // A clock that jumps back doesn't lock him quiet for ever.
        assert!(c.ready("rain", 5.0, 360.0));
    }

    /// The lines this part of his mind says, and the gaps each one fills.
    const NEW_LINES: [(&str, &[&str]); 24] = [
        ("pet.fav.colour", &["colour"]),
        ("pet.undo.comfort", &[]),
        ("pet.sky.rain", &[]),
        ("pet.sky.night", &[]),
        ("pet.sky.bird", &[]),
        ("pet.personality.cosy", &[]),
        ("pet.personality.zippy", &[]),
        ("pet.personality.pixel", &[]),
        ("pet.personality.painterly", &[]),
        ("pet.personality.quiet", &[]),
        ("pet.personality.showoff", &[]),
        ("pet.memory.recall", &["what", "when"]),
        ("pet.doodle.start", &["prompt"]),
        ("pet.doodle.done", &["prompt"]),
        ("pet.doodle.hang", &[]),
        ("pet.focus.start", &[]),
        ("pet.focus.stop", &[]),
        ("pet.focus.done", &[]),
        ("pet.prop.new", &["things"]),
        ("pet.plane.none", &[]),
        ("pet.present.rainbow", &["name"]),
        ("pet.present.stamp", &["name"]),
        ("pet.present.sticker", &["name"]),
        ("pet.present.postcard", &["name"]),
    ];

    #[test]
    fn every_new_line_exists_fills_cleanly_and_has_no_em_dash() {
        use crate::app::mascot::lines::{lines, placeholders, text_of};
        for (id, gaps) in NEW_LINES {
            let raw: Vec<String> = lines(id, &[]);
            assert!(raw.len() >= 3, "{id} has a few ways of being said");
            let mut names = placeholders(&raw);
            names.sort();
            let mut want: Vec<String> = gaps.iter().map(|g| g.to_string()).collect();
            want.sort();
            assert_eq!(names, want, "{id}");
            let vars: Vec<(&str, &str)> = gaps.iter().map(|g| (*g, "a thing")).collect();
            for l in lines(id, &vars) {
                assert!(!l.contains('{') && !l.contains('}') && !l.contains('\u{2014}') && !l.contains('\u{2013}') && !l.trim().is_empty(), "{id}: {l}");
                assert!(l.matches('!').count() <= 1, "{id}: one exclamation mark at most: {l}");
            }
            assert!(text_of(id).is_some());
        }
        // Every remark a leaning can file is one of them.
        use super::super::personality::Flavour;
        for f in [Flavour::Cosy, Flavour::Zippy, Flavour::Painterly, Flavour::Pixel, Flavour::Quiet, Flavour::ShowOff] {
            assert!(NEW_LINES.iter().any(|(id, _)| *id == f.line_id()), "{}", f.line_id());
        }
    }
}
