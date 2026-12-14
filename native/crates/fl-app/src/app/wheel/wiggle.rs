//! The wiggled circle the wheel is drawn with: a circle whose radius ripples softly, the same gentle sway as the wave the theme
//! picker's card is cut along (`prefs/theme_art.rs`, one slow S that never gets sharp). Pure shape maths, plus the two ways to put
//! one on screen (a feathered fill and a line), so it can be tested without a window.

use egui::epaint::{Mesh, PathShape};
use egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2};

/// What a wiggle is like: how many ripples round the rim, how deep (a share of the radius), and where the first one starts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wig {
    pub lobes: f32,
    pub amp: f32,
    pub phase: f32,
}

/// The tools' circles: a soft seven-ripple wiggle.
pub const TOOL: Wig = Wig { lobes: 7.0, amp: 0.085, phase: 0.0 };
/// The middle one: a few more ripples, a little shallower, so it reads as the same family but calmer.
pub const MIDDLE: Wig = Wig { lobes: 9.0, amp: 0.05, phase: 0.6 };

impl Wig {
    /// The same wiggle turned by `phase` more, so neighbours do not all ripple in step.
    pub fn turned(self, by: f32) -> Wig {
        Wig { phase: self.phase + by, ..self }
    }
}

/// The radius at angle `theta` for a circle of radius `r` that is `t` of the way from a plain circle (0) to the full wiggle (1).
/// Straight between the two, so halfway is half as deep a ripple. `t` may go past 1 (the spring overshoots) and the ripple deepens.
pub fn radius_at(theta: f32, r: f32, w: Wig, t: f32) -> f32 {
    r * (1.0 + w.amp * t * (w.lobes * theta + w.phase).sin())
}

/// How the morph is timed: takes its straight progress `u` (0 to 1) and gives how far the shape has gone, with a small overshoot on
/// the way so it springs. 0 gives 0, 1 gives 1, and it is smooth between.
pub fn springy(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    let (c1, c3) = (1.8f32, 2.8f32);
    let v = u - 1.0;
    1.0 + c3 * v * v * v + c1 * v * v
}

/// Moves `cur` toward `target` at a pace that would take `dur` seconds end to end, in a step of `dt`. No time, no animation.
pub fn step(cur: f32, target: f32, dt: f32, dur: f32) -> f32 {
    if dur <= 0.0 {
        return target;
    }
    let d = dt / dur;
    if cur < target { (cur + d).min(target) } else { (cur - d).max(target) }
}

/// How many points to draw a circle of radius `r` with, so the rim looks smooth with every ripple (at least eight to a ripple).
pub fn segments(r: f32, w: Wig) -> usize {
    ((r * 1.7).ceil() as usize).max((w.lobes * 8.0).ceil() as usize).clamp(48, 128)
}

/// The rim's points, written into `out` (cleared first, so one buffer can be used again and again).
pub fn outline(out: &mut Vec<Pos2>, centre: Pos2, r: f32, w: Wig, t: f32, n: usize) {
    out.clear();
    out.extend((0..n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        // Clockwise from straight up, the way the ring counts.
        centre + Vec2::new(a.sin(), -a.cos()) * radius_at(a, r, w, t)
    }));
}

/// A rim that is `k` of the way from one wiggle (`from`, at depth `ft`, radius `fr`) to another (`to`, depth `tt`, radius `tr`): the radius
/// at each angle is blended, so a place's circle can grow into the middle one as it lands on it. 0 is the first exactly, 1 the second.
#[allow(clippy::too_many_arguments)]
pub fn outline_blend(out: &mut Vec<Pos2>, centre: Pos2, from: (f32, Wig, f32), to: (f32, Wig, f32), k: f32, n: usize) {
    out.clear();
    out.extend((0..n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (r0, r1) = (radius_at(a, from.0, from.1, from.2), radius_at(a, to.0, to.1, to.2));
        centre + Vec2::new(a.sin(), -a.cos()) * (r0 + (r1 - r0) * k)
    }));
}

/// Fills the shape whose rim is `pts` and which can be seen from `centre` all the way round, soft at the edge (a half-point feather,
/// as egui does for its own shapes). egui's own polygon fill assumes a shape that never dents, which a wiggle does.
pub fn fill(p: &Painter, centre: Pos2, pts: &[Pos2], colour: Color32) {
    let n = pts.len();
    if n < 3 || colour.a() == 0 {
        return;
    }
    let mut m = Mesh::default();
    m.vertices.reserve(2 * n + 1);
    m.indices.reserve(9 * n);
    m.colored_vertex(centre, colour);
    for q in pts {
        let out = (*q - centre).normalized();
        m.colored_vertex(*q - out * 0.5, colour);
    }
    for q in pts {
        let out = (*q - centre).normalized();
        m.colored_vertex(*q + out * 0.5, Color32::TRANSPARENT);
    }
    let n = n as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        m.add_triangle(0, 1 + i, 1 + j);
        m.add_triangle(1 + i, 1 + j, 1 + n + j);
        m.add_triangle(1 + i, 1 + n + j, 1 + n + i);
    }
    p.add(Shape::mesh(m));
}

/// The rim as a closed line.
pub fn rim(p: &Painter, pts: &[Pos2], stroke: Stroke) {
    if stroke.width > 0.0 && stroke.color.a() > 0 {
        p.add(PathShape::closed_line(pts.to_vec(), stroke));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blended_rim_is_the_first_at_nought_and_the_second_at_one() {
        let c = Pos2::new(10.0, 20.0);
        let (a, b) = ((31.0, TOOL.turned(0.9), 1.0), (44.0, MIDDLE, 1.0));
        let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
        outline(&mut x, c, 31.0, TOOL.turned(0.9), 1.0, 64);
        outline_blend(&mut y, c, a, b, 0.0, 64);
        assert_eq!(x, y);
        outline(&mut x, c, 44.0, MIDDLE, 1.0, 64);
        outline_blend(&mut z, c, a, b, 1.0, 64);
        assert!(x.iter().zip(&z).all(|(p, q)| (*p - *q).length() < 1e-3));
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn at_nought_it_is_a_plain_circle_all_the_way_round() {
        for i in 0..64 {
            let a = i as f32 / 64.0 * std::f32::consts::TAU;
            assert!(close(radius_at(a, 30.0, TOOL, 0.0), 30.0), "angle {a}");
        }
    }

    #[test]
    fn at_one_the_radius_ripples_by_the_full_depth_and_no_more() {
        let (lo, hi) = (0..720).map(|i| radius_at(i as f32 / 720.0 * std::f32::consts::TAU, 30.0, TOOL, 1.0)).fold((f32::MAX, f32::MIN), |(l, h), r| (l.min(r), h.max(r)));
        assert!(close(hi, 30.0 * (1.0 + TOOL.amp)) || hi > 30.0 * (1.0 + TOOL.amp * 0.99), "high {hi}");
        assert!(lo < 30.0 * (1.0 - TOOL.amp * 0.99), "low {lo}");
        // It starts on the circle and sways to both sides: the ripple has no net size.
        assert!(close(radius_at(0.0, 30.0, TOOL, 1.0), 30.0));
    }

    #[test]
    fn between_it_is_the_straight_mix_of_the_two_shapes() {
        for i in 0..40 {
            let a = i as f32 * 0.37;
            let (circle, wig) = (radius_at(a, 30.0, TOOL, 0.0), radius_at(a, 30.0, TOOL, 1.0));
            assert!(close(radius_at(a, 30.0, TOOL, 0.25), circle + (wig - circle) * 0.25));
            assert!(close(radius_at(a, 30.0, TOOL, 0.5), circle + (wig - circle) * 0.5));
        }
    }

    #[test]
    fn the_wiggle_joins_up_with_itself_where_the_rim_starts_and_ends() {
        // A whole number of ripples, so the last point runs into the first with no step.
        for w in [TOOL, MIDDLE, TOOL.turned(2.0)] {
            assert_eq!(w.lobes.fract(), 0.0);
            let tau = std::f32::consts::TAU;
            assert!(close(radius_at(0.0, 30.0, w, 1.0), radius_at(tau, 30.0, w, 1.0)));
        }
    }

    #[test]
    fn the_spring_starts_at_nothing_lands_on_whole_and_overshoots_between() {
        assert!(close(springy(0.0), 0.0));
        assert!(close(springy(1.0), 1.0));
        let peak = (0..=100).map(|i| springy(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(peak > 1.05 && peak < 1.2, "peak {peak}");
        // Out of range progress is held at the ends.
        assert!(close(springy(-1.0), 0.0) && close(springy(3.0), 1.0));
        // It never goes backwards before it peaks.
        let mut last = 0.0;
        for i in 0..=50 {
            let v = springy(i as f32 / 100.0);
            assert!(v >= last);
            last = v;
        }
    }

    #[test]
    fn a_step_goes_both_ways_never_passes_and_no_time_is_instant() {
        assert!(close(step(0.0, 1.0, 0.05, 0.2), 0.25));
        assert!(close(step(0.9, 1.0, 0.05, 0.2), 1.0));
        assert!(close(step(1.0, 0.0, 0.05, 0.2), 0.75));
        assert!(close(step(0.1, 0.0, 0.05, 0.2), 0.0));
        assert_eq!(step(0.3, 1.0, 0.016, 0.0), 1.0);
        assert_eq!(step(0.3, 0.3, 0.016, 0.2), 0.3);
    }

    #[test]
    fn a_reversed_step_turns_round_from_where_it_is() {
        // Half way out, the pointer leaves: it comes back from there, not from the end.
        let half = step(0.0, 1.0, 0.1, 0.2);
        assert!(close(half, 0.5));
        assert!(close(step(half, 0.0, 0.05, 0.2), 0.25));
    }

    #[test]
    fn the_outline_has_enough_points_and_reuses_its_buffer() {
        let mut buf = Vec::new();
        let n = segments(31.0, TOOL);
        assert!(n >= (TOOL.lobes as usize) * 8);
        outline(&mut buf, Pos2::new(10.0, 20.0), 31.0, TOOL, 1.0, n);
        assert_eq!(buf.len(), n);
        let cap = buf.capacity();
        outline(&mut buf, Pos2::new(10.0, 20.0), 31.0, TOOL, 0.0, n);
        assert_eq!(buf.len(), n);
        assert_eq!(buf.capacity(), cap, "no new allocation");
        // The plain circle: every point is 31 from the middle. The first is straight up.
        assert!(buf.iter().all(|q| close((*q - Pos2::new(10.0, 20.0)).length(), 31.0)));
        assert!(close(buf[0].x, 10.0) && close(buf[0].y, 20.0 - 31.0));
    }

    #[test]
    fn the_middle_is_calmer_than_the_tools() {
        assert!(MIDDLE.amp < TOOL.amp && MIDDLE.lobes > TOOL.lobes);
    }
}
