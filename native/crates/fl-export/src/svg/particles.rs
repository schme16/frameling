//! Particles as SVG (`particlesToSvg` in `src/particles/exports.ts`): each particle is one small element, a soft puff a round gradient
//! shared by colour, and a symbol particle the symbol's own drawing, written once and placed with `<use>`.

use fl_doc::jv::{f_or, mat_value, with};
use fl_geom::js::hypot;
use fl_geom::jsmath::{atan2, cos, sin};
use fl_particles::draw::{posed_particles, posed_sprites};
use fl_particles::model::{Params, Particle, Sprite};
use fl_particles::sprites::particle_sprites;
use serde_json::Value;
use std::f64::consts::PI;

use super::{n2, Ctx};

/// A colour as an SVG fill and its alpha (an 8 digit hex carries it).
fn svg_color(c: &str) -> (String, f64) {
    if c.len() == 9 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit()) {
        return (c[..7].to_string(), u32::from_str_radix(&c[7..], 16).unwrap_or(255) as f64 / 255.0);
    }
    (c.to_string(), 1.0)
}

impl Ctx<'_> {
    /// `softPuff`: the app's soft puff as a gradient: full colour in the middle, two thirds at 45%, nothing at the edge.
    fn soft_puff(&mut self, fill: &str, x: f64, y: f64, r: f64, opacity: &str) -> String {
        let id = format!("soft-{}", fill.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>());
        let def = format!("<radialGradient id=\"{id}\"><stop offset=\"0\" stop-color=\"{fill}\"/><stop offset=\"0.45\" stop-color=\"{fill}\" stop-opacity=\"0.667\"/><stop offset=\"1\" stop-color=\"{fill}\" stop-opacity=\"0\"/></radialGradient>");
        // Without a collector the gradient travels with the particle.
        let carried = match self.shared.as_mut() {
            Some(sh) => {
                match sh.soft.iter_mut().find(|(i, _)| *i == id) {
                    Some(e) => e.1 = def,
                    None => sh.soft.push((id.clone(), def)),
                }
                String::new()
            }
            None => def,
        };
        format!("{carried}<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"url(#{id})\"{opacity}/>", n2(x), n2(y), n2(r))
    }

    /// `sharedSprite`: a symbol sprite body's shared id, while a writer is collecting them (None when none is).
    fn shared_sprite(&mut self, body: &str) -> Option<String> {
        let sh = self.shared.as_mut()?;
        if let Some((_, id)) = sh.sprites.iter().find(|(b, _)| b == body) {
            return Some(id.clone());
        }
        let id = format!("sprite{}", sh.sprites.len());
        sh.sprites.push((body.to_string(), id.clone()));
        Some(id)
    }

    /// `particleToSvg`: a particle as an SVG element (symbol sprites go through `symbol_particles_to_svg`).
    fn particle_to_svg(&mut self, params: &Params, p: &Particle) -> String {
        let (fill, calpha) = svg_color(&p.color);
        let a = p.alpha * params.opacity * calpha;
        if a <= 0.003 || p.size <= 0.01 {
            return String::new();
        }
        let r = p.size / 2.0;
        let op = if a < 1.0 { format!(" opacity=\"{}\"", n2(a)) } else { String::new() };
        let at = format!("translate({} {}) rotate({})", n2(p.x), n2(p.y), n2(p.rotation));
        match params.sprite {
            Sprite::Streak => {
                let len = (p.size * 2.0).max(hypot(p.vx, p.vy) * 0.05);
                let ang = atan2(p.vy, p.vx);
                format!("<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{fill}\" stroke-width=\"{}\" stroke-linecap=\"round\"{op}/>", n2(p.x), n2(p.y), n2(p.x - cos(ang) * len), n2(p.y - sin(ang) * len), n2(p.size))
            }
            Sprite::Square => format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\" transform=\"{at}\"{op}/>", n2(-r), n2(-r), n2(p.size), n2(p.size)),
            Sprite::Confetti => {
                let flip = cos(p.rotation * PI / 90.0);
                format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\" transform=\"{at} scale(1 {})\"{op}/>", n2(-r), n2(-r * 0.5), n2(p.size), n2(p.size * 0.5), n2(flip))
            }
            Sprite::Star | Sprite::Spark => {
                let (points, inner) = if params.sprite == Sprite::Star { (5, 0.45) } else { (4, 0.22) };
                let pts: Vec<String> = (0..points * 2)
                    .map(|i| {
                        let ang = (i as f64 * PI) / points as f64 - PI / 2.0;
                        let rr = if i % 2 == 1 { r * inner } else { r };
                        format!("{},{}", n2(cos(ang) * rr), n2(sin(ang) * rr))
                    })
                    .collect();
                format!("<polygon points=\"{}\" fill=\"{fill}\" transform=\"{at}\"{op}/>", pts.join(" "))
            }
            Sprite::Flake => {
                let d: String = (0..3)
                    .map(|i| {
                        let ang = (i as f64 * PI) / 3.0;
                        format!("M{} {}L{} {}", n2(cos(ang) * r), n2(sin(ang) * r), n2(-cos(ang) * r), n2(-sin(ang) * r))
                    })
                    .collect();
                format!("<path d=\"{d}\" stroke=\"{fill}\" stroke-width=\"{}\" stroke-linecap=\"round\" fill=\"none\" transform=\"{at}\"{op}/>", n2((0.6f64).max(p.size / 9.0)))
            }
            Sprite::Soft => self.soft_puff(&fill, p.x, p.y, r, &op),
            _ => format!("<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{fill}\"{op}/>", n2(p.x), n2(p.y), n2(r)),
        }
    }

    /// `symbolParticlesToSvg`: particles drawing a symbol: the symbol's own drawing, moved, turned and sized per particle.
    fn symbol_particles_to_svg(&mut self, s: &Value) -> String {
        let mut parts: Vec<String> = Vec::new();
        for sp in particle_sprites(s) {
            let Some(inner) = sp.inner else { continue };
            if sp.alpha <= 0.0 {
                continue;
            }
            let sprite = &posed_sprites(s)[inner];
            let bare = with(&with(sprite, "opacity", fl_doc::jv::num(1.0)), "posed", with(&sprite["posed"], "matrix", mat_value(&[1.0, 0.0, 0.0, 1.0, 0.0, 0.0])));
            let body = self.instance_to_svg(&bare);
            if body.is_empty() {
                continue;
            }
            let m: Vec<String> = sp.m.iter().map(|v| fl_geom::js::num_to_string(fl_geom::js::round(v * 10000.0) / 10000.0)).collect();
            let tf = format!(" transform=\"matrix({})\"{}", m.join(" "), if sp.alpha < 1.0 { format!(" opacity=\"{}\"", n2(sp.alpha)) } else { String::new() });
            match self.shared_sprite(&body) {
                Some(id) => parts.push(format!("<use href=\"#{id}\"{tf}/>")),
                None => parts.push(format!("<g{tf}>{body}</g>")),
            }
        }
        if parts.is_empty() { String::new() } else { format!("<g>{}</g>", parts.concat()) }
    }

    /// `particlesToSvg`: a posed emitter as SVG.
    pub(crate) fn particles_to_svg(&mut self, s: &Value) -> String {
        if f_or(s, "opacity", 1.0) <= 0.0 {
            return String::new();
        }
        if !posed_sprites(s).is_empty() {
            return self.symbol_particles_to_svg(s);
        }
        let params = Params::of(s);
        let parts: Vec<String> = posed_particles(s).iter().map(|p| self.particle_to_svg(&params, p)).filter(|x| !x.is_empty()).collect();
        if parts.is_empty() { String::new() } else { format!("<g>{}</g>", parts.concat()) }
    }
}
