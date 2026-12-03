//! The little things that drift off him: hearts when you stroke him, a z when he sleeps, crumbs of a colour when he eats it, sparkles,
//! a puff of dust when he lands. At most sixty-four exist at once, kept in one list that is never grown, so a busy room costs nothing.
//! They are all just decoration, so with reduced motion none are made.

use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Shape, Stroke};

use crate::app::shell::widgets::with_alpha;

/// The most there are at once.
pub const CAP: usize = 64;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Heart,
    Zzz,
    Crumb(Color32),
    Sparkle(Color32),
    Dust,
    #[allow(dead_code)]
    Note,
    #[allow(dead_code)]
    Steam,
}

impl Kind {
    /// How long one lasts, in seconds.
    fn life(self) -> f32 {
        match self {
            Kind::Heart => 1.15,
            Kind::Zzz => 1.9,
            Kind::Crumb(_) => 0.75,
            Kind::Sparkle(_) => 0.55,
            Kind::Dust => 0.42,
            Kind::Note => 1.4,
            Kind::Steam => 1.5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub kind: Kind,
    /// Where it is, in the room: pixels from the left wall and up from the floor line.
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    /// Which way and how far it sways, for the ones that drift.
    phase: f32,
}

impl Particle {
    /// How solid it is, 0 to 1: quick in, a long fade out.
    pub fn alpha(&self) -> f32 {
        let t = (self.age / self.life).clamp(0.0, 1.0);
        ((t * 8.0).min(1.0) * (1.0 - t).powf(0.8)).clamp(0.0, 1.0)
    }
}

#[derive(Debug)]
pub struct Particles {
    items: Vec<Particle>,
}

impl Particles {
    pub fn new() -> Particles {
        Particles { items: Vec::with_capacity(CAP) }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[cfg(test)]
    pub fn items(&self) -> &[Particle] {
        &self.items
    }

    /// Makes `n` of a kind at `(x, y)`. Nothing at all with reduced motion. Past the cap the oldest go first.
    pub fn spawn(&mut self, kind: Kind, x: f32, y: f32, n: usize, rng: &mut dyn FnMut() -> f64, reduced: bool) {
        if reduced {
            return;
        }
        for i in 0..n {
            let r = |rng: &mut dyn FnMut() -> f64| rng() as f32;
            let (vx, vy, size) = match kind {
                Kind::Heart => ((r(rng) - 0.5) * 22.0, 34.0 + r(rng) * 18.0, 5.0 + r(rng) * 2.5),
                Kind::Zzz => (6.0 + r(rng) * 6.0, 16.0 + r(rng) * 8.0, 9.0 + r(rng) * 3.0),
                Kind::Crumb(_) => ((r(rng) - 0.5) * 120.0, 90.0 + r(rng) * 120.0, 2.0 + r(rng) * 1.6),
                Kind::Sparkle(_) => {
                    let a = (i as f32 / n.max(1) as f32) * std::f32::consts::TAU + r(rng);
                    (a.cos() * 60.0, a.sin() * 60.0, 3.0 + r(rng) * 2.0)
                }
                Kind::Dust => ((r(rng) - 0.5) * 70.0, 6.0 + r(rng) * 14.0, 3.0 + r(rng) * 2.0),
                Kind::Note => ((r(rng) - 0.5) * 14.0, 26.0 + r(rng) * 10.0, 6.0),
                Kind::Steam => ((r(rng) - 0.5) * 8.0, 20.0 + r(rng) * 8.0, 4.0 + r(rng) * 2.0),
            };
            if self.items.len() >= CAP {
                self.items.remove(0);
            }
            self.items.push(Particle { kind, x, y, vx, vy, age: 0.0, life: kind.life() * (0.85 + r(rng) * 0.3), size, phase: r(rng) * 6.28 });
        }
    }

    /// Moves them on `dt` seconds and drops the ones that are done.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        for p in &mut self.items {
            p.age += dt;
            match p.kind {
                Kind::Crumb(_) => {
                    p.vy -= 520.0 * dt;
                    if p.y <= 0.0 && p.vy < 0.0 {
                        p.vy = 0.0;
                        p.vx *= 0.5;
                        p.y = 0.0;
                    }
                }
                Kind::Sparkle(_) | Kind::Dust => {
                    p.vx *= (-4.0 * dt).exp();
                    p.vy *= (-4.0 * dt).exp();
                }
                Kind::Heart | Kind::Zzz | Kind::Note | Kind::Steam => {
                    p.vx += (p.age * 5.0 + p.phase).sin() * 40.0 * dt;
                }
            }
            p.x += p.vx * dt;
            p.y += p.vy * dt;
        }
        self.items.retain(|p| p.age < p.life);
    }

    /// Draws them. `origin` is where the left end of the floor line is on the screen.
    pub fn paint(&self, p: &Painter, origin: Pos2, ink: Color32) {
        for q in &self.items {
            let a = q.alpha();
            if a <= 0.01 {
                continue;
            }
            let at = pos2(origin.x + q.x, origin.y - q.y);
            match q.kind {
                Kind::Heart => heart(p, at, q.size, with_alpha(Color32::from_rgb(0xf0, 0x5a, 0x78), a)),
                Kind::Zzz => {
                    let t = (q.age / q.life).clamp(0.0, 1.0);
                    p.text(at, Align2::CENTER_CENTER, if t < 0.5 { "z" } else { "Z" }, FontId::proportional(q.size * (0.8 + 0.5 * t)), with_alpha(ink, a * 0.85));
                }
                Kind::Crumb(c) => {
                    p.rect_filled(egui::Rect::from_center_size(at, vec2(q.size, q.size)), 0.5, with_alpha(c, a));
                }
                Kind::Sparkle(c) => {
                    let s = q.size * (1.0 - 0.5 * (q.age / q.life));
                    let st = Stroke::new(1.3, with_alpha(c, a));
                    p.line_segment([at - vec2(s, 0.0), at + vec2(s, 0.0)], st);
                    p.line_segment([at - vec2(0.0, s), at + vec2(0.0, s)], st);
                    p.circle_filled(at, s * 0.35, with_alpha(Color32::WHITE, a));
                }
                Kind::Dust => {
                    p.circle_filled(at, q.size * (0.6 + 0.8 * (q.age / q.life)), with_alpha(ink, a * 0.22));
                }
                Kind::Note => {
                    let c = with_alpha(ink, a * 0.9);
                    p.circle_filled(at, 2.4, c);
                    p.line_segment([at + vec2(2.2, 0.0), at + vec2(2.2, -8.0)], Stroke::new(1.3, c));
                    p.line_segment([at + vec2(2.2, -8.0), at + vec2(5.5, -5.5)], Stroke::new(1.3, c));
                }
                Kind::Steam => {
                    p.circle_filled(at, q.size * (0.7 + 0.9 * (q.age / q.life)), with_alpha(ink, a * 0.16));
                }
            }
        }
    }
}

/// A heart out of two round humps and a point, `s` across a hump.
fn heart(p: &Painter, c: Pos2, s: f32, col: Color32) {
    p.circle_filled(c + vec2(-s * 0.5, -s * 0.3), s * 0.6, col);
    p.circle_filled(c + vec2(s * 0.5, -s * 0.3), s * 0.6, col);
    p.add(Shape::convex_polygon(vec![c + vec2(-s * 1.07, -s * 0.05), c + vec2(s * 1.07, -s * 0.05), c + vec2(0.0, s * 1.15)], col, Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng() -> impl FnMut() -> f64 {
        crate::app::more6::pet::potter::seeded(5)
    }

    #[test]
    fn there_are_never_more_than_the_cap_and_the_list_is_never_grown() {
        let mut p = Particles::new();
        let mut r = rng();
        for _ in 0..50 {
            p.spawn(Kind::Heart, 10.0, 10.0, 7, &mut r, false);
            assert!(p.len() <= CAP);
        }
        assert_eq!(p.len(), CAP);
        assert!(p.items.capacity() <= CAP + 8, "{}", p.items.capacity());
    }

    #[test]
    fn with_reduced_motion_none_are_made_at_all() {
        let mut p = Particles::new();
        let mut r = rng();
        for k in [Kind::Heart, Kind::Zzz, Kind::Crumb(Color32::RED), Kind::Sparkle(Color32::GOLD), Kind::Dust, Kind::Note, Kind::Steam] {
            p.spawn(k, 10.0, 10.0, 5, &mut r, true);
        }
        assert!(p.is_empty());
    }

    #[test]
    fn they_fade_and_go() {
        let mut p = Particles::new();
        let mut r = rng();
        p.spawn(Kind::Heart, 50.0, 10.0, 3, &mut r, false);
        let y0 = p.items[0].y;
        p.step(0.3);
        assert!(p.items[0].y > y0, "hearts rise");
        assert!(p.items[0].alpha() > 0.2);
        for _ in 0..40 {
            p.step(0.05);
        }
        assert!(p.is_empty(), "all gone after a couple of seconds");
    }

    #[test]
    fn crumbs_fall_and_lie_on_the_floor_until_they_are_gone() {
        let mut p = Particles::new();
        let mut r = rng();
        p.spawn(Kind::Crumb(Color32::BLUE), 80.0, 30.0, 8, &mut r, false);
        for _ in 0..30 {
            p.step(0.02);
        }
        assert!(p.items.iter().all(|c| c.y >= 0.0));
    }

    #[test]
    fn every_kind_has_a_life_and_is_visible_when_young() {
        let mut p = Particles::new();
        let mut r = rng();
        for k in [Kind::Heart, Kind::Zzz, Kind::Crumb(Color32::RED), Kind::Sparkle(Color32::GOLD), Kind::Dust, Kind::Note, Kind::Steam] {
            p.spawn(k, 10.0, 10.0, 1, &mut r, false);
        }
        assert_eq!(p.len(), 7);
        p.step(0.1);
        assert!(p.items().iter().all(|q| q.life > 0.3 && q.alpha() > 0.05));
    }
}
