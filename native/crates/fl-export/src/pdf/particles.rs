//! Particles in the PDF (`drawParticles` in `src/particles/exports.ts`): each one a small vector shape in its colour and see-through, a
//! symbol particle the symbol's own drawing moved, turned and sized, in a group of the particle's see-through.

use fl_doc::jv::f_or;
use fl_geom::js::hypot;
use fl_geom::jsmath::{atan2, cos, sin};
use fl_particles::draw::{posed_particles, posed_sprites};
use fl_particles::model::{Params, Particle, Sprite};
use serde_json::Value;
use std::f64::consts::PI;

use super::{num, raw_color, wash_color, Content, Frame};

/// `Content.circle`: a circle as four curves.
fn circle(cx: &mut Content, x: f64, y: f64, r: f64) {
    let k = 0.5523 * r;
    cx.push(format!("{} {} m", num(x + r), num(y)));
    cx.push(format!("{} {} {} {} {} {} c", num(x + r), num(y + k), num(x + k), num(y + r), num(x), num(y + r)));
    cx.push(format!("{} {} {} {} {} {} c", num(x - k), num(y + r), num(x - r), num(y + k), num(x - r), num(y)));
    cx.push(format!("{} {} {} {} {} {} c", num(x - r), num(y - k), num(x - k), num(y - r), num(x), num(y - r)));
    cx.push(format!("{} {} {} {} {} {} c h", num(x + k), num(y - r), num(x + r), num(y - k), num(x + r), num(y)));
}

/// `particleShape`: one particle's path and its paint operator.
fn particle_shape(cx: &mut Content, params: &Params, p: &Particle) {
    let r = p.size / 2.0;
    let rot = p.rotation * PI / 180.0;
    let (c, s) = (cos(rot), sin(rot));
    let at = format!("{} {} {} {} {} {} cm", num(c), num(s), num(-s), num(c), num(p.x), num(p.y));
    match params.sprite {
        Sprite::Streak => {
            let len = (p.size * 2.0).max(hypot(p.vx, p.vy) * 0.05);
            let ang = atan2(p.vy, p.vx);
            cx.push(format!("{} w 1 J {} {} m {} {} l S", num(p.size), num(p.x), num(p.y), num(p.x - cos(ang) * len), num(p.y - sin(ang) * len)));
        }
        Sprite::Square => cx.push(format!("q {at} {} {} {} {} re f Q", num(-r), num(-r), num(p.size), num(p.size))),
        Sprite::Confetti => {
            let f = cos(p.rotation * PI / 90.0);
            let flip = if f == 0.0 || f.is_nan() { 0.01 } else { f };
            cx.push(format!("q {at} 1 0 0 {} 0 0 cm {} {} {} {} re f Q", num(flip), num(-r), num(-r * 0.5), num(p.size), num(p.size * 0.5)));
        }
        Sprite::Star | Sprite::Spark => {
            let (points, inner) = if params.sprite == Sprite::Star { (5, 0.45) } else { (4, 0.22) };
            cx.push(format!("q {at}"));
            for i in 0..points * 2 {
                let a = (i as f64 * PI) / points as f64 - PI / 2.0;
                let rr = if i % 2 == 1 { r * inner } else { r };
                cx.push(format!("{} {} {}", num(cos(a) * rr), num(sin(a) * rr), if i > 0 { "l" } else { "m" }));
            }
            cx.push("h f Q");
        }
        Sprite::Flake => {
            cx.push(format!("q {at} {} w 1 J", num((0.6f64).max(p.size / 9.0))));
            for i in 0..3 {
                let a = (i as f64 * PI) / 3.0;
                cx.push(format!("{} {} m {} {} l", num(cos(a) * r), num(sin(a) * r), num(-cos(a) * r), num(-sin(a) * r)));
            }
            cx.push("S Q");
        }
        Sprite::Soft => {
            circle(cx, p.x, p.y, r * 0.7);
            cx.push("f");
        }
        _ => {
            circle(cx, p.x, p.y, r);
            cx.push("f");
        }
    }
}

impl Frame<'_> {
    /// `drawParticles`: a posed emitter into the page.
    pub(super) fn draw_particles(&mut self, cx: &mut Content, s: &Value) {
        let opacity = f_or(s, "opacity", 1.0);
        if opacity <= 0.0 {
            return;
        }
        let params = Params::of(s);
        let sprites = posed_sprites(s);
        let (fps, sprite_size) = (f_or(s, "posedFps", 24.0), f_or(s, "posedSpriteSize", 1.0));
        for p in posed_particles(s) {
            let a = p.alpha * opacity * if params.sprite == Sprite::Soft { 0.6 } else { 1.0 };
            if a <= 0.003 || p.size <= 0.01 {
                continue;
            }
            if !sprites.is_empty() {
                let k = p.size / sprite_size.max(1.0);
                let rot = p.rotation * PI / 180.0;
                let sprite = sprites[(((p.age * fps).floor() as i64).rem_euclid(sprites.len() as i64)) as usize].clone();
                self.grouped(cx, a, None, &mut |me: &mut Frame, c: &mut Content| {
                    c.push(format!("q {} {} {} {} {} {} cm", num(cos(rot) * k), num(sin(rot) * k), num(-sin(rot) * k), num(cos(rot) * k), num(p.x), num(p.y)));
                    me.draw_instance(c, &sprite);
                    c.push("Q");
                });
                continue;
            }
            cx.push("q");
            let c = wash_color(raw_color(&p.color), &self.washes);
            let alpha = a * c.a;
            cx.push(format!("{} {} {} rg {} {} {} RG", num(c.r), num(c.g), num(c.b), num(c.r), num(c.g), num(c.b)));
            if alpha < 0.999 {
                let st = self.w.state(alpha, alpha, "Normal");
                cx.push(format!("/{st} gs"));
            }
            particle_shape(cx, &params, &p);
            cx.push("Q");
        }
    }
}
