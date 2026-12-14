//! The bloop: a colour carried out of a panel toward an open colour wheel turns into a round blob of colour. Over a place it leans
//! toward it and a dot of the colour grows there, joined to the blob by a stretch of goo, to show where it would sit. Let go on a place and
//! the blob springs into it; let go anywhere else and it shrinks away. This file is the pure part (timing, springs, which place is
//! previewed, what to draw); `paint_bloop` at the bottom puts it on the screen.

use egui::{Color32, Context, Id, LayerId, Order, Pos2, Stroke, Vec2};

use super::edit::slot_under;
use super::paint::{over, TOOL_R};
use super::ring::slot_at;
use crate::app::shell::theme::Palette;

/// How long the swatch takes to bloop out into a blob, in seconds.
pub const GROW_FOR: f64 = 0.2;
/// How long a dropped blob takes to spring into its place.
pub const LAND_FOR: f64 = 0.22;
/// How long a blob let go of elsewhere takes to shrink away.
pub const AWAY_FOR: f64 = 0.16;
/// How long the preview on a place takes to settle when the blob reaches it.
pub const ATTACH_FOR: f64 = 0.2;
/// The size of the swatch it comes out of, and of the blob.
pub const SWATCH_R: f32 = 8.0;
pub const BLOB_R: f32 = 17.0;
/// How far toward a place the blob leans while it is over it (0 stays at the pointer, 1 sits on the place).
pub const LEAN: f32 = 0.4;

/// Starts quickly, overshoots a little, and settles on 1.
pub fn spring(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.70158_f64, 2.70158_f64);
    let u = t - 1.0;
    (1.0 + c3 * u * u * u + c1 * u * u) as f32
}

fn ease_out(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (1.0 - (1.0 - t).powi(3)) as f32
}

fn ease_in(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (t * t) as f32
}

/// The blob's radius `age` seconds after it was picked up: it grows from the swatch's size, past the full size and back.
pub fn grow(age: f64) -> f32 {
    SWATCH_R + (BLOB_R - SWATCH_R) * spring(age / GROW_FOR)
}

/// How attached the preview on a place is, `age` seconds after the blob reached it: 0 nothing, 1 settled (a little past on the way).
pub fn attach(age: f64) -> f32 {
    spring(age / ATTACH_FOR)
}

/// Where the blob sits while carried over `slot_at`: it leans toward the place by `LEAN` of the way, as far as the preview has settled.
pub fn lean_to(pointer: Pos2, place: Pos2, attached: f32) -> Pos2 {
    pointer + (place - pointer) * (LEAN * attached.clamp(0.0, 1.0))
}

/// A dropped blob `age` seconds after it was let go: how far along the way to its place (0 where it was let go, 1 in the place), and its
/// radius, which springs from the blob's size to fill the place.
pub fn land(age: f64) -> (f32, f32) {
    let t = age / LAND_FOR;
    (ease_out(t), BLOB_R + (TOOL_R - BLOB_R) * spring(t))
}

/// How much of a blob let go of elsewhere is left `age` seconds after: it shrinks to nothing.
pub fn away(age: f64) -> f32 {
    1.0 - ease_in(age / AWAY_FOR)
}

/// The little dots that make the stretch of goo between a place and the blob, as (position, radius): the neck is thinner than either end.
pub fn goo(from: Pos2, from_r: f32, to: Pos2, to_r: f32, beads: usize) -> Vec<(Pos2, f32)> {
    let beads = beads.max(2);
    (0..beads)
        .map(|i| {
            let t = i as f32 / (beads - 1) as f32;
            let pinch = 1.0 - 0.45 * (std::f32::consts::PI * t).sin();
            (from + (to - from) * t, (from_r + (to_r - from_r) * t) * pinch)
        })
        .collect()
}

/// What the window tells the bloop each frame.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The colour being carried now, if one is.
    pub carrying: Option<Color32>,
    /// Where the colour wheel is drawn, if it is up.
    pub ring: Option<Pos2>,
    pub pointer: Option<Pos2>,
    /// A colour was let go this frame: which, and the place it was let go on.
    pub dropped: Option<(Color32, Option<usize>)>,
    pub now: f64,
    /// Reduce motion: no springing, the blob just follows and the drop just lands.
    pub calm: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Idle,
    /// Carried over an open wheel. `slot` is the place it is over, and since when.
    Carry { since: f64, slot: Option<usize>, slot_since: f64 },
    /// Let go on a place: flying into it from `from`.
    Land { from: Pos2, slot: usize, since: f64 },
    /// Let go anywhere else: shrinking away where it was.
    Away { from: Pos2, since: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct Bloop {
    pub phase: Phase,
    pub colour: Color32,
    last: Pos2,
}

impl Default for Bloop {
    fn default() -> Bloop {
        Bloop { phase: Phase::Idle, colour: Color32::WHITE, last: Pos2::ZERO }
    }
}

impl Bloop {
    /// Whether anything is on screen (so the window keeps repainting only while it is).
    pub fn animating(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Runs a frame.
    pub fn step(&mut self, f: &Frame) {
        if let Some(p) = f.pointer {
            self.last = p;
        }
        if let Some((col, slot)) = f.dropped {
            self.colour = col;
            self.phase = match (f.ring, slot) {
                _ if f.calm => Phase::Idle,
                (Some(_), Some(slot)) => Phase::Land { from: self.last, slot, since: f.now },
                (Some(_), None) => Phase::Away { from: self.last, since: f.now },
                _ => Phase::Idle,
            };
            return;
        }
        match (f.carrying, f.ring) {
            (Some(col), Some(centre)) => {
                self.colour = col;
                let slot = f.pointer.and_then(|p| slot_under(centre, p));
                self.phase = match self.phase {
                    Phase::Carry { since, slot: was, slot_since } => Phase::Carry { since, slot, slot_since: if was == slot { slot_since } else { f.now } },
                    _ => Phase::Carry { since: f.now, slot, slot_since: f.now },
                };
            }
            _ => {
                if let Phase::Carry { .. } = self.phase {
                    // Put down with Esc, or the wheel went away under it.
                    self.phase = if f.calm { Phase::Idle } else { Phase::Away { from: self.last, since: f.now } };
                }
            }
        }
        match self.phase {
            Phase::Land { since, .. } if f.now - since >= LAND_FOR => self.phase = Phase::Idle,
            Phase::Away { since, .. } if f.now - since >= AWAY_FOR => self.phase = Phase::Idle,
            _ => {}
        }
    }

    /// What to draw now, for a wheel drawn round `centre`.
    pub fn view(&self, centre: Pos2, pointer: Option<Pos2>, now: f64, calm: bool) -> Option<View> {
        let pointer = pointer.unwrap_or(self.last);
        match self.phase {
            Phase::Idle => None,
            Phase::Carry { since, slot, slot_since } => {
                let r = if calm { BLOB_R } else { grow(now - since) };
                match slot {
                    Some(s) => {
                        let place = centre + slot_at(s);
                        let a = if calm { 1.0 } else { attach(now - slot_since) };
                        Some(View { at: lean_to(pointer, place, a), r, alpha: 1.0, dot: Some(Dot { at: place, r: TOOL_R * 0.55 * a.max(0.0), ring: a.clamp(0.0, 1.0) }), goo: a > 0.02 })
                    }
                    None => Some(View { at: pointer, r, alpha: 1.0, dot: None, goo: false }),
                }
            }
            Phase::Land { from, slot, since } => {
                let (q, r) = land(now - since);
                let place = centre + slot_at(slot);
                // It melts into the place: whole until the last third, then gone to show the place itself.
                let alpha = 1.0 - ease_in(((now - since) / LAND_FOR - 0.65) / 0.35);
                Some(View { at: from + (place - from) * q, r, alpha, dot: None, goo: false })
            }
            Phase::Away { from, since } => {
                let k = away(now - since);
                Some(View { at: from, r: BLOB_R * k, alpha: k, dot: None, goo: false })
            }
        }
    }
}

/// The dot of colour that grows on a place the blob is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub at: Pos2,
    pub r: f32,
    /// How strong the ring round the place is, 0 to 1.
    pub ring: f32,
}

/// What the bloop looks like this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub at: Pos2,
    pub r: f32,
    pub alpha: f32,
    pub dot: Option<Dot>,
    /// Draw the stretch between the dot and the blob.
    pub goo: bool,
}

fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// Draws the bloop over everything.
pub fn paint_bloop(ctx: &Context, v: &View, colour: Color32, pal: &Palette) {
    let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::NULL.with("wheel bloop")));
    let fill = over(pal.panel, colour);
    if let Some(d) = v.dot {
        // The place lights up in the colour it would take.
        p.circle_stroke(d.at, TOOL_R + 3.0, Stroke::new(2.5 * d.ring, fade(fill, 0.8 * d.ring)));
        p.circle_filled(d.at, d.r.max(0.0), fill);
        if v.goo {
            for (at, r) in goo(d.at, d.r, v.at, v.r, 9) {
                p.circle_filled(at, r.max(0.0), fill);
            }
        }
    }
    p.circle_filled(v.at + Vec2::new(0.0, 2.5), v.r.max(0.0), fade(Color32::BLACK, 0.18 * v.alpha));
    p.circle(v.at, v.r.max(0.0), fade(fill, v.alpha), Stroke::new(2.0, fade(pal.raised, v.alpha)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::wheel::ring::SLOTS;

    const RING: Pos2 = Pos2::new(500.0, 400.0);

    fn frame(now: f64) -> Frame {
        Frame { carrying: Some(Color32::RED), ring: Some(RING), pointer: Some(RING + Vec2::new(300.0, 300.0)), dropped: None, now, calm: false }
    }

    #[test]
    fn the_spring_starts_at_nothing_overshoots_and_settles_on_one() {
        assert!(spring(0.0).abs() < 1e-6);
        assert!((spring(1.0) - 1.0).abs() < 1e-6);
        assert!(spring(0.5) > 0.5);
        let peak = (0..=100).map(|i| spring(i as f64 / 100.0)).fold(0.0_f32, f32::max);
        assert!(peak > 1.02 && peak < 1.2, "a little overshoot, not a lot: {peak}");
        assert_eq!(spring(5.0), spring(1.0));
    }

    #[test]
    fn it_blooms_out_of_the_swatch_into_a_bigger_circle() {
        assert_eq!(grow(0.0), SWATCH_R);
        assert!((grow(GROW_FOR) - BLOB_R).abs() < 1e-4);
        assert!(grow(GROW_FOR * 0.6) > SWATCH_R);
        assert!(grow(10.0) == grow(GROW_FOR));
    }

    #[test]
    fn it_leans_toward_a_place_only_as_far_as_the_preview_has_settled() {
        let (p, place) = (Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0));
        assert_eq!(lean_to(p, place, 0.0), p);
        assert!((lean_to(p, place, 1.0).x - 100.0 * LEAN).abs() < 1e-4);
        // An overshooting spring never pulls it past its full lean.
        assert_eq!(lean_to(p, place, 1.1), lean_to(p, place, 1.0));
    }

    #[test]
    fn landing_runs_from_where_it_was_let_go_to_the_place_and_fills_it() {
        let (q0, r0) = land(0.0);
        assert_eq!(q0, 0.0);
        assert!((r0 - BLOB_R).abs() < 1e-4);
        let (q1, r1) = land(LAND_FOR);
        assert_eq!(q1, 1.0);
        assert!((r1 - TOOL_R).abs() < 1e-4);
        // It is never behind where it was a moment ago.
        let mut last = 0.0;
        for i in 0..=20 {
            let (q, _) = land(LAND_FOR * i as f64 / 20.0);
            assert!(q >= last);
            last = q;
        }
        assert!(LAND_FOR >= 0.15 && LAND_FOR <= 0.25, "the springy animation is 150 to 250 ms");
    }

    #[test]
    fn a_blob_let_go_elsewhere_shrinks_to_nothing() {
        assert_eq!(away(0.0), 1.0);
        assert_eq!(away(AWAY_FOR), 0.0);
        assert!(away(AWAY_FOR / 2.0) < 1.0 && away(AWAY_FOR / 2.0) > 0.0);
    }

    #[test]
    fn the_goo_runs_from_one_end_to_the_other_and_is_thinner_between() {
        let beads = goo(Pos2::new(0.0, 0.0), 10.0, Pos2::new(100.0, 0.0), 10.0, 9);
        assert_eq!(beads.len(), 9);
        assert_eq!(beads[0].0, Pos2::new(0.0, 0.0));
        assert_eq!(beads[8].0, Pos2::new(100.0, 0.0));
        assert!(beads[4].1 < beads[0].1 && beads[4].1 < beads[8].1);
        assert_eq!(goo(Pos2::ZERO, 1.0, Pos2::new(1.0, 0.0), 1.0, 0).len(), 2);
    }

    #[test]
    fn it_shows_only_while_a_colour_is_carried_over_the_open_wheel() {
        let mut b = Bloop::default();
        assert!(!b.animating());
        b.step(&Frame { ring: None, ..frame(1.0) });
        assert!(!b.animating(), "no wheel up, nothing to bloop onto");
        b.step(&frame(1.1));
        assert!(matches!(b.phase, Phase::Carry { slot: None, .. }));
        assert!(b.animating());
    }

    #[test]
    fn hovering_a_place_previews_that_place_and_moving_to_another_starts_it_afresh() {
        let mut b = Bloop::default();
        b.step(&frame(1.0));
        for s in [0, 5, SLOTS - 1] {
            let over_it = RING + slot_at(s);
            b.step(&Frame { pointer: Some(over_it), ..frame(2.0 + s as f64) });
            let Phase::Carry { slot, slot_since, .. } = b.phase else { panic!("carrying") };
            assert_eq!(slot, Some(s));
            assert_eq!(slot_since, 2.0 + s as f64);
            // Staying on it keeps the clock it started with.
            b.step(&Frame { pointer: Some(over_it), ..frame(2.1 + s as f64) });
            let Phase::Carry { slot_since, .. } = b.phase else { panic!("carrying") };
            assert_eq!(slot_since, 2.0 + s as f64);
        }
        b.step(&frame(9.0));
        assert!(matches!(b.phase, Phase::Carry { slot: None, .. }), "off every place, no preview");
    }

    #[test]
    fn the_preview_has_a_dot_a_goo_and_a_blob_leaning_toward_the_place() {
        let mut b = Bloop::default();
        let s = 3;
        let place = RING + slot_at(s);
        let near = place + Vec2::new(10.0, 0.0);
        b.step(&Frame { pointer: Some(near), ..frame(1.0) });
        let v = b.view(RING, Some(near), 1.0 + ATTACH_FOR, false).expect("something to draw");
        let dot = v.dot.expect("a dot on the place");
        assert_eq!(dot.at, place);
        assert!(dot.r > 0.0 && v.goo);
        assert!((v.at - place).length() < (near - place).length(), "it leans toward the place");
        // Not over a place: just the blob at the pointer.
        let far = RING + Vec2::new(400.0, 400.0);
        b.step(&Frame { pointer: Some(far), ..frame(2.0) });
        let v = b.view(RING, Some(far), 3.0, false).unwrap();
        assert_eq!((v.at, v.dot, v.goo), (far, None, false));
    }

    #[test]
    fn dropping_on_a_place_flies_into_it_and_then_is_done() {
        let mut b = Bloop::default();
        b.step(&frame(1.0));
        let at = RING + Vec2::new(60.0, 50.0);
        b.step(&Frame { pointer: Some(at), ..frame(1.5) });
        b.step(&Frame { carrying: None, pointer: Some(at), dropped: Some((Color32::RED, Some(2))), ..frame(2.0) });
        assert!(matches!(b.phase, Phase::Land { slot: 2, .. }));
        let v = b.view(RING, Some(at), 2.0, false).unwrap();
        assert_eq!(v.at, at);
        let v = b.view(RING, Some(at), 2.0 + LAND_FOR, false).unwrap();
        assert!((v.at - (RING + slot_at(2))).length() < 1e-3);
        assert_eq!(v.alpha, 0.0, "melted into the place itself");
        b.step(&Frame { carrying: None, pointer: Some(at), ..frame(2.0 + LAND_FOR + 0.01) });
        assert!(!b.animating());
    }

    #[test]
    fn dropping_elsewhere_shrinks_it_away_and_esc_does_too() {
        let mut b = Bloop::default();
        b.step(&frame(1.0));
        b.step(&Frame { carrying: None, dropped: Some((Color32::RED, None)), ..frame(2.0) });
        assert!(matches!(b.phase, Phase::Away { .. }));
        b.step(&Frame { carrying: None, ..frame(2.0 + AWAY_FOR + 0.01) });
        assert!(!b.animating());
        // Put down with Esc: it was being carried and now is not, with nothing dropped.
        b.step(&frame(3.0));
        b.step(&Frame { carrying: None, ..frame(3.1) });
        assert!(matches!(b.phase, Phase::Away { .. }));
    }

    #[test]
    fn reduce_motion_skips_the_springs() {
        let mut b = Bloop::default();
        b.step(&Frame { calm: true, ..frame(1.0) });
        let v = b.view(RING, Some(RING), 1.0, true).unwrap();
        assert_eq!(v.r, BLOB_R);
        b.step(&Frame { carrying: None, dropped: Some((Color32::RED, Some(1))), calm: true, ..frame(1.5) });
        assert!(!b.animating(), "the drop just lands");
    }
}
