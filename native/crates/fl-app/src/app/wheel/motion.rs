//! How the ring moves in and out (pure timing maths, tested; `paint.rs` draws with it).
//!
//! Opening: the wiggly middle fades in first, then the places fan out from it, a touch after one another round the ring.
//! Closing: the places fan back in to the middle and vanish. After a pick, the picked place's circle flies over the middle and lands on
//! it (it is the tool in hand now), then the middle and the landed circle fade, and the wheel is gone. Everything is short: the whole
//! open is under a third of a second and the whole goodbye a little over.
//!
//! A flick can pick before the ring has finished opening, so the goodbye starts from where the opening had got to (`open_p`).

use egui::Vec2;

use super::ring::SLOTS;

/// The middle fades in over this long.
pub const CENTRE_IN: f64 = 0.09;
/// The first place starts to fan out this long after the ring opens (as the middle is nearly in), each next one `STAGGER` after.
pub const FAN_START: f64 = 0.05;
pub const STAGGER: f64 = 0.006;
/// One place takes this long to fan out, and to fan back in.
pub const FAN_FOR: f64 = 0.17;
/// Going: each place starts this much after the one before it, and the picked one flies for this long.
pub const IN_STAGGER: f64 = 0.004;
pub const FLY_FOR: f64 = 0.2;
/// Going: the middle (and a landed circle) start to fade this long after the pick, and take this long.
pub const FADE_AT: f64 = 0.17;
pub const FADE_FOR: f64 = 0.12;
/// How long the whole goodbye takes, from the pick.
pub const CLOSE_FOR: f64 = FADE_AT + FADE_FOR;

/// Starts quickly and settles.
pub fn ease_out(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (1.0 - (1.0 - t).powi(3)) as f32
}

/// Gentle at both ends.
pub fn ease_in_out(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

/// How solid the middle is `age` seconds after the ring opened, 0 to 1.
pub fn centre_in(age: f64) -> f32 {
    ease_out(age / CENTRE_IN)
}

/// How far place `slot` has fanned out from the middle `age` seconds after the ring opened: 0 is on the middle, 1 in its place.
pub fn fan_out(age: f64, slot: usize) -> f32 {
    ease_out((age - FAN_START - slot as f64 * STAGGER) / FAN_FOR)
}

/// How long the whole opening takes, until the last place is in.
pub fn open_total() -> f64 {
    FAN_START + STAGGER * (SLOTS - 1) as f64 + FAN_FOR
}

/// How far place `slot` is fanned out `gone` seconds after the ring went, having been `open_p` of the way out when it went.
pub fn fan_in(open_p: f32, gone: f64, slot: usize) -> f32 {
    open_p * (1.0 - ease_in_out((gone - slot as f64 * IN_STAGGER) / FAN_FOR))
}

/// How solid the middle is `gone` seconds after the ring went, having been `open_c` solid when it went.
pub fn centre_out(open_c: f32, gone: f64) -> f32 {
    open_c * (1.0 - ease_in_out((gone - FADE_AT) / FADE_FOR))
}

/// How far the picked place has flown toward the middle `gone` seconds after the pick: 0 in its place, 1 on the middle.
pub fn fly(gone: f64) -> f32 {
    ease_in_out(gone / FLY_FOR)
}

/// Where the picked circle is, as an offset from the middle, `q` (from `fly`) of the way home from `from` (its offset when it went).
pub fn flight(from: Vec2, q: f32) -> Vec2 {
    from * (1.0 - q)
}

/// How big a place's circle is as it fans: it grows from a little over a third to its full size.
pub fn fan_scale(p: f32) -> f32 {
    0.35 + 0.65 * p
}

/// How solid a place is as it fans (it is whole by a third of the way).
pub fn fan_alpha(p: f32) -> f32 {
    (p * 3.0).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_comes_first_then_the_places_fan_out_in_turn() {
        assert_eq!(centre_in(0.0), 0.0);
        assert_eq!(centre_in(CENTRE_IN), 1.0);
        // The first place has not left the middle before the middle is mostly in.
        assert_eq!(fan_out(FAN_START, 0), 0.0);
        assert!(centre_in(FAN_START) > 0.8);
        // A later place starts later and is never ahead of an earlier one.
        for age in [0.06, 0.1, 0.15, 0.2] {
            for s in 1..SLOTS {
                assert!(fan_out(age, s) <= fan_out(age, s - 1), "{age} {s}");
            }
        }
        // It only ever moves outward, ending exactly in place.
        let mut last = 0.0;
        for i in 0..=100 {
            let p = fan_out(i as f64 * 0.004, 5);
            assert!(p >= last && (0.0..=1.0).contains(&p));
            last = p;
        }
        assert_eq!(fan_out(open_total(), SLOTS - 1), 1.0);
    }

    #[test]
    fn the_whole_open_is_quick() {
        assert!(open_total() < 0.35, "{}", open_total());
        assert!(CLOSE_FOR < 0.35, "{}", CLOSE_FOR);
        // Everything is back in before the middle is gone, so nothing is left hanging when it vanishes.
        assert!(FAN_FOR + IN_STAGGER * (SLOTS - 1) as f64 <= CLOSE_FOR);
        assert!(FLY_FOR <= FADE_AT + 0.05);
    }

    #[test]
    fn going_fans_back_in_from_wherever_the_opening_had_got_to() {
        for open_p in [1.0, 0.6, 0.1, 0.0] {
            assert_eq!(fan_in(open_p, 0.0, 3), open_p, "starts where it was");
            assert_eq!(fan_in(open_p, CLOSE_FOR, 3), 0.0, "ends on the middle");
        }
        let mut last = 1.0;
        for i in 0..=60 {
            let p = fan_in(1.0, i as f64 * 0.005, 7);
            assert!(p <= last + 1e-6, "only ever comes in");
            last = p;
        }
        // The last place is the last to arrive.
        assert!(fan_in(1.0, 0.1, SLOTS - 1) >= fan_in(1.0, 0.1, 0));
    }

    #[test]
    fn the_middle_fades_after_the_places_are_in() {
        assert_eq!(centre_out(1.0, 0.0), 1.0);
        assert_eq!(centre_out(1.0, FADE_AT), 1.0);
        assert_eq!(centre_out(1.0, CLOSE_FOR), 0.0);
        // Gone in a flick before it was in: it only has as much to lose as it had.
        assert_eq!(centre_out(0.4, 0.0), 0.4);
        assert!(centre_out(1.0, FADE_AT + FADE_FOR / 2.0) < 1.0);
    }

    #[test]
    fn the_picked_circle_flies_from_its_place_to_the_middle_and_lands() {
        let from = Vec2::new(136.0, 0.0);
        assert_eq!(fly(0.0), 0.0);
        assert_eq!(flight(from, fly(0.0)), from);
        assert_eq!(fly(FLY_FOR), 1.0);
        assert_eq!(flight(from, fly(FLY_FOR)), Vec2::ZERO);
        assert_eq!(flight(from, fly(5.0)), Vec2::ZERO, "it stays landed");
        // Straight home: it only ever gets nearer, and stays on its line.
        let mut last = f32::MAX;
        for i in 0..=50 {
            let at = flight(from, fly(i as f64 * FLY_FOR / 50.0));
            assert!(at.length() <= last + 1e-4);
            assert!(at.y.abs() < 1e-4);
            last = at.length();
        }
        // It has landed before the middle starts to fade (a little overlap is fine).
        assert!(fly(FADE_AT) > 0.9);
        // A pick from half way out starts from there.
        let half = from * 0.5;
        assert_eq!(flight(half, 0.0), half);
    }

    #[test]
    fn a_place_grows_and_solidifies_as_it_fans() {
        assert_eq!(fan_scale(0.0), 0.35);
        assert_eq!(fan_scale(1.0), 1.0);
        assert_eq!(fan_alpha(0.0), 0.0);
        assert_eq!(fan_alpha(0.5), 1.0);
        assert!(fan_alpha(0.1) < fan_alpha(0.2));
    }
}
