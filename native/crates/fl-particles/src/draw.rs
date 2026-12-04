//! Posing an emitter for a frame, and what each particle is made of (`src/particles/draw.ts`).
//!
//! A posed emitter is the shape with four more fields: `posedTime` (seconds), `posedFps`, and for symbol particles `posedSprites`
//! (the symbol posed at each of its frames) and `posedSpriteSize`. The renderer asks `pieces` for what to paint; the export formats
//! that draw particles their own way ask for `posed_particles` and `sprites`.

use fl_doc::jv::{f_or, list, num, s};
use fl_doc::symbols::Mat;
use fl_geom::js::{max, min};
use fl_geom::jsmath::{atan2, cos, sin};
use kurbo::{Affine, BezPath, Cap, Circle, Join, Point, Rect, Shape, Stroke, StrokeOpts};
use serde_json::Value;
use std::f64::consts::PI;

use crate::model::{particles_at, Params, Particle, Sprite};

/// The soft puff's three stops (`softSprite`): the colour, two thirds of it, then nothing.
pub const SOFT_STOPS: [(f64, f64); 3] = [(0.0, 1.0), (0.45, 170.0 / 255.0), (1.0, 0.0)];

/// Whether an emitter has been posed (it carries the time it is posed at).
pub fn is_posed(s: &Value) -> bool {
    s.get("posedTime").is_some()
}

/// `posedParticles`: the particles of a posed emitter (of an unposed one: at time 0).
pub fn posed_particles(s: &Value) -> Vec<Particle> {
    particles_at(&Params::of(s), if is_posed(s) { f_or(s, "posedTime", 0.0) } else { 0.0 })
}

/// The posed copies of the symbol, one per frame of its own animation (empty for any other sprite).
pub fn posed_sprites(s: &Value) -> &[Value] {
    if s.get("sprite").and_then(Value::as_str) == Some("symbol") { list(s, "posedSprites") } else { &[] }
}

/// `drawingsSize`: a rough box of what a set of drawings covers (point extents; good enough to size a sprite).
pub fn drawings_size(ds: &[&Value]) -> f64 {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut pt = |x: f64, y: f64, r: f64| {
        x0 = min(x0, x - r);
        y0 = min(y0, y - r);
        x1 = max(x1, x + r);
        y1 = max(y1, y + r);
    };
    for d in ds {
        match s(d, "kind") {
            Some("pixel") => {
                let (w, h) = (f_or(d, "width", 0.0), f_or(d, "height", 0.0));
                if w > 0.0 && h > 0.0 {
                    let (x, y) = (f_or(d, "x", 0.0), f_or(d, "y", 0.0));
                    pt(x, y, 0.0);
                    pt(x + w, y + h, 0.0);
                }
            }
            Some("vector") => {
                for sh in list(d, "shapes") {
                    match s(sh, "type") {
                        Some("stroke") => {
                            let r = f_or(&sh["brush"], "size", 0.0) / 2.0;
                            for p in list(sh, "points") {
                                pt(f_or(p, "x", 0.0), f_or(p, "y", 0.0), r);
                            }
                        }
                        Some("fill") | Some("path") => {
                            for sp in list(sh, "paths") {
                                for p in list(sp, "points") {
                                    pt(f_or(p, "x", 0.0), f_or(p, "y", 0.0), 0.0);
                                }
                            }
                        }
                        Some("text") | Some("particles") | Some("instance") => pt(f_or(&sh["transform"], "x", 0.0), f_or(&sh["transform"], "y", 0.0), 20.0),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if x0.is_finite() { max(1.0, max(x1 - x0, y1 - y0)) } else { 1.0 }
}

/// `poseParticles`: pose an emitter: when, and the symbol's pictures. `pose_symbol` gives the symbol at each of its frames.
pub fn pose_particles(doc: &Value, sh: &Value, local: f64, pose_symbol: &dyn Fn(f64) -> Option<Value>, symbol_length: f64) -> Value {
    let mut out = sh.clone();
    let fps = f_or(doc, "fps", 24.0);
    out["posedTime"] = num(max(0.0, local) / max(1.0, fps));
    out["posedFps"] = num(fps);
    if s(sh, "sprite") == Some("symbol") && s(sh, "symbolId").is_some_and(|x| !x.is_empty()) {
        let n = max(1.0, min(240.0, symbol_length)) as usize;
        let sprites: Vec<Value> = (0..n).filter_map(|f| pose_symbol(f as f64)).collect();
        let size = match sprites.first() {
            Some(first) => {
                let drawings: Vec<&Value> = list(&first["posed"], "layers").iter().filter_map(|l| l.get("drawing")).collect();
                drawings_size(&drawings)
            }
            None => 1.0,
        };
        out["posedSprites"] = Value::Array(sprites);
        out["posedSpriteSize"] = num(size);
    }
    out
}

/// One thing to paint for a particle, in stage space.
#[derive(Debug, Clone)]
pub enum Piece {
    /// A shape filled with a colour (`colour` may carry its own alpha; `alpha` is the particle's, already times the emitter's).
    Fill { path: BezPath, colour: String, alpha: f64 },
    /// A soft puff: a round gradient from the colour in the middle to nothing at the rim.
    Soft { x: f64, y: f64, r: f64, colour: String, alpha: f64 },
    /// The symbol's picture number `sprite`, with its own matrix: `m` takes the symbol's space to the stage.
    Instance { m: Mat, sprite: usize },
}

fn star(r: f64, points: usize, inner: f64) -> BezPath {
    let mut p = BezPath::new();
    for i in 0..points * 2 {
        let a = (i as f64 * PI) / points as f64 - PI / 2.0;
        let rr = if i % 2 == 1 { r * inner } else { r };
        let at = Point::new(cos(a) * rr, sin(a) * rr);
        if i == 0 {
            p.move_to(at);
        } else {
            p.line_to(at);
        }
    }
    p.close_path();
    p
}

fn stroked(path: &BezPath, width: f64, tol: f64) -> BezPath {
    let style = Stroke::new(width).with_caps(Cap::Round).with_join(Join::Round);
    kurbo::stroke(path.iter(), &style, &StrokeOpts::default(), tol)
}

/// `drawSprite` and `drawParticles`: what a posed emitter paints, back to front. `tol` is how closely curves are cut, in stage pixels.
pub fn pieces(s: &Value, tol: f64) -> Vec<Piece> {
    let params = Params::of(s);
    if params.opacity <= 0.0 {
        return Vec::new();
    }
    let list_ = posed_particles(s);
    let sprites = posed_sprites(s);
    let fps = f_or(s, "posedFps", 24.0);
    let sprite_size = f_or(s, "posedSpriteSize", 1.0);
    let mut out = Vec::with_capacity(list_.len());
    for p in &list_ {
        let a = p.alpha * params.opacity;
        if a <= 0.003 || p.size <= 0.01 {
            continue;
        }
        let a = min(1.0, a);
        if params.sprite == Sprite::Streak {
            // Streaks follow the way the particle moves; their length is how far it goes in a twentieth of a second.
            let len = max(p.size * 2.0, fl_geom::js::hypot(p.vx, p.vy) * 0.05);
            let ang = atan2(p.vy, p.vx);
            let mut line = BezPath::new();
            line.move_to((p.x, p.y));
            line.line_to((p.x - cos(ang) * len, p.y - sin(ang) * len));
            out.push(Piece::Fill { path: stroked(&line, p.size, tol), colour: p.color.clone(), alpha: a });
            continue;
        }
        let r = p.size / 2.0;
        let rot = Affine::translate((p.x, p.y)) * if p.rotation != 0.0 { Affine::rotate(p.rotation * PI / 180.0) } else { Affine::IDENTITY };
        if params.sprite == Sprite::Symbol && !sprites.is_empty() {
            let k = p.size / max(1.0, sprite_size);
            let inner = ((p.age * fps).floor() as i64).rem_euclid(sprites.len() as i64) as usize;
            let m = rot * Affine::scale(k);
            out.push(Piece::Instance { m: m.as_coeffs(), sprite: inner });
            continue;
        }
        let local: BezPath = match params.sprite {
            Sprite::Square => Rect::new(-r, -r, -r + p.size, -r + p.size).to_path(tol),
            Sprite::Star => star(r, 5, 0.45),
            Sprite::Spark => star(r, 4, 0.22),
            Sprite::Confetti => {
                // A paper bit seen from the side as it flips.
                let flip = cos(p.rotation * PI / 90.0);
                let h = p.size * 0.5 * flip;
                let h = if h == 0.0 || h.is_nan() { 0.01 } else { h };
                Rect::new(-r, -r * 0.5 * flip, -r + p.size, -r * 0.5 * flip + h).to_path(tol)
            }
            Sprite::Flake => {
                let mut lines = BezPath::new();
                for i in 0..3 {
                    let ang = (i as f64 * PI) / 3.0;
                    lines.move_to((cos(ang) * r, sin(ang) * r));
                    lines.line_to((-cos(ang) * r, -sin(ang) * r));
                }
                stroked(&lines, max(0.6, p.size / 9.0), tol)
            }
            Sprite::Soft => {
                out.push(Piece::Soft { x: p.x, y: p.y, r, colour: p.color.chars().take(7).collect(), alpha: a });
                continue;
            }
            _ => Circle::new((0.0, 0.0), max(0.01, r)).to_path(tol),
        };
        out.push(Piece::Fill { path: rot * local, colour: p.color.clone(), alpha: a });
    }
    out
}
