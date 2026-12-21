//! A stretched emitter throws the same spray, stretched: the particles go twice as far on an emitter twice the size, and gravity still
//! pulls straight down on a turned one. Emitters from before (no `stretchFlight`) fly as they always did until they are stretched again,
//! and that first stretch leaves them looking the same.

use fl_particles::model::{particles_at, Params};
use serde_json::{json, Value};

fn burst(transform: Value, gravity: f64) -> Params {
    Params::of(&json!({"id": "e", "type": "particles", "transform": transform, "seed": 3, "emitter": "point", "rate": 0, "burst": 12, "life": 2,
        "variance": 0.3, "speed": 120, "direction": -90, "spread": 60, "gravity": gravity, "wind": 0, "drag": 0.5, "sizeStart": 10, "sizeEnd": 4,
        "colorStart": "#ffffff", "colorEnd": "#ff0000", "opacityStart": 1, "opacityEnd": 0, "sprite": "dot", "opacity": 1, "stretchFlight": true}))
}

fn at(x: f64, y: f64, sx: f64, sy: f64, rotation: f64) -> Value {
    json!({"x": x, "y": y, "scaleX": sx, "scaleY": sy, "rotation": rotation, "skew": 0})
}

#[test]
fn twice_the_size_flies_twice_as_far() {
    let one = particles_at(&burst(at(100.0, 100.0, 1.0, 1.0, 0.0), 0.0), 0.7);
    let two = particles_at(&burst(at(100.0, 100.0, 2.0, 2.0, 0.0), 0.0), 0.7);
    assert_eq!(one.len(), two.len());
    for (a, b) in one.iter().zip(&two) {
        assert!(((b.x - 100.0) - 2.0 * (a.x - 100.0)).abs() < 1e-9 && ((b.y - 100.0) - 2.0 * (a.y - 100.0)).abs() < 1e-9, "{} {}", a.x, b.x);
        assert!((b.size - 2.0 * a.size).abs() < 1e-9);
    }
}

#[test]
fn stretched_one_way_the_spray_stretches_that_way() {
    let one = particles_at(&burst(at(0.0, 0.0, 1.0, 1.0, 0.0), 0.0), 0.7);
    let wide = particles_at(&burst(at(0.0, 0.0, 3.0, 1.0, 0.0), 0.0), 0.7);
    for (a, b) in one.iter().zip(&wide) {
        assert!((b.x - 3.0 * a.x).abs() < 1e-9 && (b.y - a.y).abs() < 1e-9);
    }
}

#[test]
fn gravity_still_pulls_down_on_a_turned_flipped_emitter() {
    // With no launch speed, all that moves a particle is gravity.
    let mut p = burst(at(0.0, 0.0, -1.0, 1.0, 40.0), 300.0);
    p.speed = 0.0;
    for q in particles_at(&p, 0.5) {
        assert!(q.x.abs() < 1e-9 && q.y > 0.0, "{} {}", q.x, q.y);
    }
}

#[test]
fn an_old_stretched_emitter_looks_the_same_when_it_is_first_moved_on_to_the_new_way() {
    let kinds = fl_particles::kind::particles_kind();
    let old = json!({"id": "e", "type": "particles", "transform": at(0.0, 0.0, 2.0, 2.0, 30.0), "seed": 3, "emitter": "point", "rate": 0, "burst": 12,
        "life": 2, "variance": 0.3, "speed": 120, "direction": -90, "spread": 60, "gravity": 200, "wind": 30, "drag": 0.5, "wobble": 4, "sizeStart": 10,
        "sizeEnd": 4, "colorStart": "#ffffff", "colorEnd": "#ff0000", "opacityStart": 1, "opacityEnd": 0, "sprite": "dot", "opacity": 1});
    // A stretch of next to nothing: the same emitter, now marked.
    let same = (kinds.transform)(&old, &[1.0 + 1e-9, 0.0, 0.0, 1.0 + 1e-9, 0.0, 0.0]);
    assert_eq!(same["stretchFlight"], json!(true));
    let (a, b) = (particles_at(&Params::of(&old), 0.8), particles_at(&Params::of(&same), 0.8));
    for (p, q) in a.iter().zip(&b) {
        assert!((p.x - q.x).abs() < 1e-4 && (p.y - q.y).abs() < 1e-4, "{} {} / {} {}", p.x, p.y, q.x, q.y);
    }
    // A plain move leaves it as it was.
    let moved = (kinds.transform)(&old, &[1.0, 0.0, 0.0, 1.0, 5.0, 0.0]);
    assert!(moved.get("stretchFlight").is_none());
}
