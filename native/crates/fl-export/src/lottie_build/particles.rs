//! Particles in Lottie (`particlesToLottie` in `src/particles/exports.ts`): every particle that is alive on any of the frames gets a slot
//! (a small shape moved by a group transform, or a precomp of its symbol), faded right out on the frames it isn't there, so every frame
//! has the same number of items.

use fl_doc::jv::{f_or, s};
use fl_geom::js::hypot;
use fl_geom::jsmath::{atan2, cos, sin};
use fl_particles::model::Sprite;
use fl_particles::sprites::{particle_sprites, ParticleSprite, SPRITE_UNIT};
use serde_json::{json, Value};
use std::f64::consts::PI;

use super::{Item, SymSprite};
use crate::lottie::*;

const K: f64 = 0.5522847498;

fn pt(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y})
}

/// `circleSub`.
fn circle_sub(r: f64) -> Value {
    let k = r * K;
    json!({"closed": true, "points": [
        {"x": r, "y": 0, "c1": pt(0.0 - k, -r), "c2": pt(r, -k)},
        {"x": 0, "y": r, "c1": pt(r, k), "c2": pt(k, r)},
        {"x": -r, "y": 0, "c1": pt(-k, r), "c2": pt(-r, k)},
        {"x": 0, "y": -r, "c1": pt(-r, -k), "c2": pt(-k, -r)},
    ]})
}

/// `rectSub`.
fn rect_sub(x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({"closed": true, "points": [pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)]})
}

/// `starSub`.
fn star_sub(r: f64, points: usize, inner: f64) -> Value {
    let pts: Vec<Value> = (0..points * 2)
        .map(|i| {
            let a = (i as f64 * PI) / points as f64 - PI / 2.0;
            let rr = if i % 2 == 1 { r * inner } else { r };
            pt(cos(a) * rr, sin(a) * rr)
        })
        .collect();
    json!({"closed": true, "points": pts})
}

fn open_line(pts: &[(f64, f64)]) -> Value {
    json!({"closed": false, "points": pts.iter().map(|p| pt(p.0, p.1)).collect::<Vec<_>>()})
}

/// `particleLook`: one particle as a sprite look (symbol sprites are handled as precomp layers instead).
fn particle_look(tints: &[Tint], sprite: Sprite, sp: &ParticleSprite) -> ShapeLook {
    let (rgb, calpha) = tinted(&sp.p.color, tints);
    let radius = SPRITE_UNIT / 2.0;
    let fill_of = || Some(LFill { rgb, o: r3(calpha * 100.0), grad: None });
    let p = &sp.p;
    let look = |paths: Vec<Value>, fill: Option<LFill>, stroke: Option<LStroke>, tr: Tr| ShapeLook { paths: paths.iter().map(lottie_path).collect(), fill, stroke, tr: Some(tr), ..Default::default() };
    match sprite {
        Sprite::Streak => {
            let len = (p.size * 2.0).max(hypot(p.vx, p.vy) * 0.05);
            let ang = atan2(p.vy, p.vx);
            // Drawn along its own axis and moved by the group, so only the length changes the path and the position keys thin out.
            let (c, sn) = (cos(ang), sin(ang));
            look(vec![open_line(&[(0.0, 0.0), (-len, 0.0)])], None, Some(LStroke { rgb, o: r3(calpha * 100.0), w: r3(p.size), lc: 2.0, lj: 2.0, grad: None, dash: None }), tr_of(&[c, sn, -sn, c, p.x, p.y], sp.alpha))
        }
        Sprite::Flake => {
            let lines: Vec<Value> = (0..3)
                .map(|i| {
                    let a = (i as f64 * PI) / 3.0;
                    open_line(&[(cos(a) * radius, sin(a) * radius), (-cos(a) * radius, -sin(a) * radius)])
                })
                .collect();
            let k = (1e-4f64).max(p.size / SPRITE_UNIT);
            look(lines, None, Some(LStroke { rgb, o: r3(calpha * 100.0), w: r3((0.6f64).max(p.size / 9.0) / k), lc: 2.0, lj: 2.0, grad: None, dash: None }), tr_of(&sp.m, sp.alpha))
        }
        Sprite::Soft => ShapeLook { paths: vec![lottie_path(&circle_sub(radius))], soft: Some(rgb), tr: Some(tr_of(&sp.m, sp.alpha)), ..Default::default() },
        Sprite::Square => look(vec![rect_sub(-radius, -radius, SPRITE_UNIT, SPRITE_UNIT)], fill_of(), None, tr_of(&sp.m, sp.alpha)),
        Sprite::Confetti => look(vec![rect_sub(-radius, -radius * 0.5, SPRITE_UNIT, SPRITE_UNIT * 0.5)], fill_of(), None, tr_of(&sp.m, sp.alpha)),
        Sprite::Star | Sprite::Spark => {
            let (points, inner) = if sprite == Sprite::Star { (5, 0.45) } else { (4, 0.22) };
            look(vec![star_sub(radius, points, inner)], fill_of(), None, tr_of(&sp.m, sp.alpha))
        }
        _ => look(vec![circle_sub(radius)], fill_of(), None, tr_of(&sp.m, sp.alpha)),
    }
}

/// `fillGaps`: copies the nearest shown frame's item into frames where it's missing, faded right out. None when it never shows.
pub(super) fn fill_gaps(col: &[Option<Item>], hide: &dyn Fn(&Item) -> Item) -> Option<Vec<Item>> {
    let first_shown = col.iter().position(|x| x.is_some())?;
    let mut last = col[first_shown].clone().unwrap();
    let mut out = Vec::with_capacity(col.len());
    for (i, x) in col.iter().enumerate() {
        match x {
            Some(x) => {
                last = x.clone();
                out.push(x.clone());
            }
            None => out.push(hide(if i < first_shown { col[first_shown].as_ref().unwrap() } else { &last })),
        }
    }
    Some(out)
}

pub(super) fn hide_look(i: &Item) -> Item {
    match i {
        Item::Look(l) => {
            let mut l = l.clone();
            if let Some(t) = l.tr.as_mut() {
                t.o = 0.0;
            }
            Item::Look(l)
        }
        other => other.clone(),
    }
}

fn hide_sym(i: &Item) -> Item {
    match i {
        Item::Sym(x) => Item::Sym(SymSprite { alpha: 0.0, ..x.clone() }),
        other => other.clone(),
    }
}

/// `particlesToLottie`: a slot per particle that is alive on any of the frames; one list of items for every frame.
pub(super) fn particles_to_lottie(tints: &[Tint], frames: &[&Value]) -> Vec<Vec<Item>> {
    let per: Vec<Vec<ParticleSprite>> = frames.iter().map(|sh| particle_sprites(sh)).collect();
    let mut keys: Vec<f64> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for list in &per {
        for sp in list {
            if seen.insert(sp.key.to_bits()) {
                keys.push(sp.key);
            }
        }
    }
    let by_key: Vec<std::collections::HashMap<u64, &ParticleSprite>> = per.iter().map(|list| list.iter().map(|sp| (sp.key.to_bits(), sp)).collect()).collect();
    let mut slots: Vec<Vec<Item>> = Vec::new();
    for key in keys {
        let col: Vec<Option<Item>> = by_key
            .iter()
            .enumerate()
            .map(|(f, m)| {
                let sp = m.get(&key.to_bits())?;
                let sh = frames[f];
                Some(match sp.inner {
                    Some(inner) => Item::Sym(SymSprite { symbol_id: s(sh, "symbolId").unwrap_or("").to_string(), m: sp.m, alpha: sp.alpha, inner: inner as f64 }),
                    None => Item::Look(particle_look(tints, Sprite::of(s(sh, "sprite").unwrap_or("dot")), sp)),
                })
            })
            .collect();
        let hide: &dyn Fn(&Item) -> Item = if matches!(col.iter().flatten().next(), Some(Item::Sym(_))) { &hide_sym } else { &hide_look };
        if let Some(full) = fill_gaps(&col, hide) {
            slots.push(full);
        }
    }
    let _ = f_or;
    (0..frames.len()).map(|f| slots.iter().map(|c| c[f].clone()).collect()).collect()
}
