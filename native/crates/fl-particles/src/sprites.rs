//! Particles as small pieces with a matrix each, for formats that can't draw them the canvas way (Lottie, SVG with symbol sprites)
//! (`src/particles/sprites.ts`). A particle is its sprite at a set size.

use fl_doc::jv::f_or;
use fl_doc::symbols::{mul, Mat};
use fl_geom::jsmath::{cos, sin};
use serde_json::Value;
use std::f64::consts::PI;

use crate::draw::{posed_particles, posed_sprites};
use crate::model::{Params, Particle, Sprite};

/// The size particle sprites are drawn at before scaling, so rounded points stay accurate.
pub const SPRITE_UNIT: f64 = 10.0;

/// One particle with its matrix.
#[derive(Debug, Clone)]
pub struct ParticleSprite {
    pub key: f64,
    pub p: Particle,
    /// Sprite space (`SPRITE_UNIT` across, centred on 0,0) to stage. Streaks don't use it.
    pub m: Mat,
    pub alpha: f64,
    /// Symbol sprites: which frame of the symbol that is (an index into the emitter's `posedSprites`).
    pub inner: Option<usize>,
}

/// `particleSprites`: the particles of a posed emitter, each with its matrix, in drawing order.
pub fn particle_sprites(s: &Value) -> Vec<ParticleSprite> {
    let params = Params::of(s);
    let list = posed_particles(s);
    let sprites = posed_sprites(s);
    let fps = f_or(s, "posedFps", 24.0);
    let sprite_size = f_or(s, "posedSpriteSize", 1.0);
    list.into_iter()
        .map(|p| {
            let mut alpha = fl_geom::js::min(1.0, p.alpha * params.opacity);
            if alpha <= 0.003 || p.size <= 0.01 {
                alpha = 0.0;
            }
            let r = p.rotation * PI / 180.0;
            let base: Mat = [cos(r), sin(r), -sin(r), cos(r), p.x, p.y];
            if !sprites.is_empty() {
                let k = p.size / fl_geom::js::max(1.0, sprite_size);
                let inner = ((p.age * fps).floor() as i64).rem_euclid(sprites.len() as i64) as usize;
                let pm = fl_doc::jv::mat_of(sprites[inner].get("posed").and_then(|x| x.get("matrix"))).unwrap_or(fl_doc::symbols::IDENTITY_MAT);
                return ParticleSprite { key: p.key, m: mul(&mul(&base, &[k, 0.0, 0.0, k, 0.0, 0.0]), &pm), alpha, inner: Some(inner), p };
            }
            let mut k = p.size / SPRITE_UNIT;
            let mut ky = k;
            if params.sprite == Sprite::Confetti {
                let c = cos(p.rotation * PI / 90.0);
                ky = k * if c == 0.0 || c.is_nan() { 0.001 } else { c };
            }
            if k == 0.0 {
                k = 1e-4;
            }
            ParticleSprite { key: p.key, m: mul(&base, &[k, 0.0, 0.0, ky, 0.0, 0.0]), alpha, inner: None, p }
        })
        .collect()
}
