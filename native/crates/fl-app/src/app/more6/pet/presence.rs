//! Where Quill is, when his house is a window of its own. There is one of him, so only one place draws him at a time: his house window, the
//! canvas (the preview's stage, where he sits), or somewhere he's out helping (a toast, a lesson, a question, the pen check, the first-run
//! hello). `mascot/claims.rs` says who has the highest claim; this is what the house does about it.
//!
//! The house holds the lowest claim, so he leaves it when anything else wants him, and comes back when they let go. He doesn't vanish: he walks
//! out of the door, and back in. While he does, the others wait (`stage::hold_house`), so there are never two of him on screen, not even for a
//! frame, and not when the house is open on another screen.

/// How long it takes him to walk out of the door, or back in.
pub const DOOR_MS: f64 = 600.0;

/// Who has him, as the house sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    /// Nobody else wants him: he's home.
    House,
    /// He's on the canvas (the preview's stage).
    Canvas,
    /// He's out helping somewhere else: a toast, a lesson, a question.
    Helping,
}

/// Where the highest claim says he is. `holder` is the key of whoever has him (`surface` or `surface:id`), or None when nobody asked.
pub fn where_is(holder: Option<&str>) -> Where {
    match holder.map(|k| k.split(':').next().unwrap_or(k)) {
        None => Where::House,
        Some(s) if s == "house" => Where::House,
        Some("ambient") => Where::Canvas,
        Some(_) => Where::Helping,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// Home, and drawn in his room.
    In,
    /// Walking out of the door. Others wait for him to be gone.
    Leaving(f64),
    /// Out. The room is empty, with a note about where he is.
    Out(Where),
    /// Walking back in.
    Entering(f64),
}

#[derive(Clone, Copy, Debug)]
pub struct Presence {
    pub phase: Phase,
}

impl Default for Presence {
    fn default() -> Presence {
        Presence { phase: Phase::In }
    }
}

impl Presence {
    /// Whether the house draws him now.
    pub fn draws_him(&self) -> bool {
        !matches!(self.phase, Phase::Out(_))
    }

    /// Whether the house is the one that has him right now: the others wait until he's out of the door.
    pub fn holds_him(&self) -> bool {
        self.draws_him()
    }

    /// Whether the house asks for him this frame. Out, it doesn't: he isn't there to ask for.
    pub fn wants_him(&self) -> bool {
        self.draws_him()
    }

    /// Where he is, when he's not in the house.
    pub fn out_at(&self) -> Option<Where> {
        match self.phase {
            Phase::Out(w) => Some(w),
            _ => None,
        }
    }

    /// While he walks through the door: how far along (0 inside, 1 gone), and whether he's leaving.
    pub fn at_door(&self) -> Option<(f32, bool)> {
        match self.phase {
            Phase::Leaving(left) => Some((1.0 - (left / DOOR_MS).clamp(0.0, 1.0) as f32, true)),
            Phase::Entering(left) => Some(((left / DOOR_MS).clamp(0.0, 1.0) as f32, false)),
            _ => None,
        }
    }

    /// Moves `dt` ms on, knowing who has the highest claim now. With less motion he is just there or not, with no walk through the door.
    pub fn step(&mut self, dt: f64, now: Where, reduced: bool) {
        let door = if reduced { 0.0 } else { DOOR_MS };
        self.phase = match self.phase {
            Phase::In if now != Where::House => {
                if door == 0.0 {
                    Phase::Out(now)
                } else {
                    Phase::Leaving(door)
                }
            }
            Phase::In => Phase::In,
            Phase::Leaving(left) => {
                let left = left - dt;
                if left > 0.0 {
                    Phase::Leaving(left)
                } else if now == Where::House {
                    Phase::Entering(door)
                } else {
                    Phase::Out(now)
                }
            }
            Phase::Out(_) if now == Where::House => {
                if door == 0.0 {
                    Phase::In
                } else {
                    Phase::Entering(door)
                }
            }
            Phase::Out(_) => Phase::Out(now),
            // Called away as he comes in: he turns round where he is.
            Phase::Entering(left) if now != Where::House => Phase::Leaving(door - left),
            Phase::Entering(left) => {
                let left = left - dt;
                if left > 0.0 { Phase::Entering(left) } else { Phase::In }
            }
        };
        // A walk of no length is no walk.
        if let Phase::Leaving(l) = self.phase {
            if l <= 0.0 {
                self.phase = Phase::Out(now);
            }
        }
        if let Phase::Entering(l) = self.phase {
            if l <= 0.0 {
                self.phase = Phase::In;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::mascot::claims::Claims;
    use crate::app::more6::pet::potter::seeded;

    #[test]
    fn who_has_him_says_where_he_is() {
        assert_eq!(where_is(None), Where::House);
        assert_eq!(where_is(Some("house")), Where::House);
        assert_eq!(where_is(Some("ambient:preview")), Where::Canvas);
        for s in ["toast:3", "quest:bar", "quest", "panel", "dialog", "check", "onboarding", "hello", "empty"] {
            assert_eq!(where_is(Some(s)), Where::Helping, "{s}");
        }
    }

    #[test]
    fn he_walks_out_when_called_away_and_back_in_when_let_go() {
        let mut p = Presence::default();
        p.step(16.0, Where::House, false);
        assert_eq!(p.phase, Phase::In);
        p.step(16.0, Where::Helping, false);
        assert!(matches!(p.phase, Phase::Leaving(_)) && p.holds_him() && p.draws_him());
        p.step(DOOR_MS, Where::Helping, false);
        assert_eq!(p.phase, Phase::Out(Where::Helping));
        assert!(!p.draws_him() && !p.holds_him() && !p.wants_him());
        p.step(16.0, Where::Canvas, false);
        assert_eq!(p.out_at(), Some(Where::Canvas), "he can move from one place to another while he's out");
        p.step(16.0, Where::House, false);
        assert!(matches!(p.phase, Phase::Entering(_)) && p.draws_him());
        p.step(DOOR_MS, Where::House, false);
        assert_eq!(p.phase, Phase::In);
    }

    #[test]
    fn the_walk_through_the_door_shows_how_far_along_he_is() {
        let mut p = Presence::default();
        p.step(0.0, Where::Helping, false);
        let (a, leaving) = p.at_door().unwrap();
        assert!(leaving && a < 0.05);
        p.step(DOOR_MS / 2.0, Where::Helping, false);
        let (b, _) = p.at_door().unwrap();
        assert!((b - 0.5).abs() < 0.01);
        assert!(p.at_door().is_some());
        p.step(DOOR_MS, Where::Helping, false);
        assert!(p.at_door().is_none());
    }

    #[test]
    fn with_less_motion_he_is_there_or_not_with_no_walk() {
        let mut p = Presence::default();
        p.step(16.0, Where::Helping, true);
        assert_eq!(p.phase, Phase::Out(Where::Helping));
        p.step(16.0, Where::House, true);
        assert_eq!(p.phase, Phase::In);
    }

    #[test]
    fn called_away_on_the_way_in_he_turns_round_where_he_is() {
        let mut p = Presence::default();
        p.step(0.0, Where::Helping, false);
        p.step(DOOR_MS, Where::Helping, false);
        p.step(0.0, Where::House, false);
        p.step(DOOR_MS / 4.0, Where::House, false);
        let before = p.at_door().unwrap().0;
        p.step(0.0, Where::Helping, false);
        let (after, leaving) = p.at_door().unwrap();
        assert!(leaving);
        assert!((before - after).abs() < 0.02, "he doesn't jump: {before} then {after}");
    }

    #[test]
    fn a_call_that_is_over_before_he_is_out_brings_him_straight_back() {
        let mut p = Presence::default();
        p.step(0.0, Where::Helping, false);
        p.step(DOOR_MS, Where::House, false);
        assert!(matches!(p.phase, Phase::Entering(_)));
    }

    /// The rule the whole thing is for: whatever anyone asks for, in whatever order, at most one place draws him, every frame.
    #[test]
    fn there_are_never_two_of_him_whatever_is_asked_for() {
        let others = ["ambient:preview", "empty:recent", "panel", "dialog:save", "quest:bar", "toast:1", "toast:2", "check", "onboarding", "hello"];
        for seed in 1..40u32 {
            let mut rng = seeded(seed);
            let mut p = Presence::default();
            let mut wants: Vec<&str> = Vec::new();
            let mut seen_out = false;
            let mut seen_back = false;
            for tick in 0..30000 {
                // Places come and go at random.
                if rng() < 0.004 {
                    // Now and then everyone lets go at once.
                    wants.clear();
                } else if rng() < 0.03 {
                    let s = others[(rng() * others.len() as f64) as usize % others.len()];
                    if let Some(i) = wants.iter().position(|w| *w == s) {
                        wants.remove(i);
                    } else {
                        wants.push(s);
                    }
                }
                // The frame's claims: the others, and the house when it wants him.
                let mut claims = Claims::new();
                for w in &wants {
                    let (s, id) = w.split_once(':').unwrap_or((w, ""));
                    claims.claim(s, id);
                }
                if p.wants_him() {
                    claims.claim("house", "");
                }
                let raw = claims.holder().map(str::to_string);
                // What the stage says to everyone: the house keeps him until he's out of the door.
                let effective = if p.holds_him() { Some("house".to_string()) } else { raw.clone() };
                let drawn_by_others = effective.as_deref().map_or(0, |k| if k == "house" { 0 } else { 1 });
                let drawn_by_house = usize::from(p.draws_him());
                assert!(drawn_by_others + drawn_by_house <= 1, "seed {seed} tick {tick}: {wants:?} {:?}", p.phase);
                assert_eq!(effective.as_deref() == Some("house"), p.draws_him());
                match p.phase {
                    Phase::Out(_) => seen_out = true,
                    Phase::In if seen_out => seen_back = true,
                    _ => {}
                }
                p.step(16.0, where_is(raw.as_deref()), false);
            }
            assert!(seen_out && seen_back, "seed {seed}: he went out and came back");
        }
    }

    #[test]
    fn when_nobody_else_wants_him_he_gets_home_and_stays() {
        let mut p = Presence::default();
        for _ in 0..200 {
            p.step(16.0, Where::Helping, false);
        }
        assert!(p.out_at().is_some());
        for _ in 0..200 {
            p.step(16.0, Where::House, false);
        }
        assert_eq!(p.phase, Phase::In);
    }
}
