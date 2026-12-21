//! The particle maths held to today's (`native/goldens/particles`, made by `test/native/particles.gen.test.ts`): every particle's
//! place, size, colour and age at a spread of times, to 1e-9, plus the random numbers, the colour mixes, the boxes and the presets.
use fl_particles::model::{emitter_box, max_life, mix_hex, new_particles, particles_at, rand, Params, PARTICLE_PRESETS};
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/particles/particles.json.gz");
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(std::fs::read(p).unwrap().as_slice()).read_to_end(&mut s).unwrap();
    serde_json::from_slice(&s).unwrap()
}

const EPS: f64 = 1e-9;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPS || (a.is_nan() && b.is_nan())
}

/// `FL_BLESS=1` writes today's particles into the golden (after a change to how they fly that is meant), and says which cases changed.
#[test]
fn bless_particles() {
    if std::env::var("FL_BLESS").is_err() {
        return;
    }
    let mut g = golden();
    for c in g["cases"].as_array_mut().unwrap() {
        let p = Params::of(&c["shape"]);
        let name = c["name"].as_str().unwrap().to_string();
        for at in c["at"].as_array_mut().unwrap() {
            let t = at["t"].as_f64().unwrap();
            let got = particles_at(&p, t);
            let next: Vec<Value> = got
                .iter()
                .map(|a| serde_json::json!({"x": a.x, "y": a.y, "vx": a.vx, "vy": a.vy, "size": a.size, "rotation": a.rotation, "alpha": a.alpha, "age": a.age, "key": a.key, "color": a.color}))
                .collect();
            let differs = at["particles"].as_array().unwrap().iter().zip(&next).any(|(w, n)| ["x", "y", "vx", "vy"].iter().any(|k| !near(w[*k].as_f64().unwrap(), n[*k].as_f64().unwrap())));
            if differs {
                println!("changed: {name} at {t}");
            }
            at["particles"] = Value::Array(next);
        }
    }
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/particles/particles.json.gz");
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut z, serde_json::to_string(&g).unwrap().as_bytes()).unwrap();
    std::fs::write(p, z.finish().unwrap()).unwrap();
}

#[test]
fn particles_are_where_todays_are() {
    let g = golden();
    let (mut checked, mut worst) = (0usize, 0f64);
    for c in g["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let p = Params::of(&c["shape"]);
        for at in c["at"].as_array().unwrap() {
            let t = at["t"].as_f64().unwrap();
            let want = at["particles"].as_array().unwrap();
            let got = particles_at(&p, t);
            assert_eq!(got.len(), want.len(), "{name} at {t}: how many");
            for (i, (a, w)) in got.iter().zip(want).enumerate() {
                for (k, v) in [("x", a.x), ("y", a.y), ("vx", a.vx), ("vy", a.vy), ("size", a.size), ("rotation", a.rotation), ("alpha", a.alpha), ("age", a.age), ("key", a.key)] {
                    let w = w[k].as_f64().unwrap_or_else(|| panic!("{name} at {t} #{i}: {k} is not a number in the golden"));
                    worst = worst.max((v - w).abs());
                    assert!(near(v, w), "{name} at {t} #{i}: {k} is {v}, want {w}");
                }
                assert_eq!(a.color, w["color"].as_str().unwrap(), "{name} at {t} #{i}: colour");
                checked += 1;
            }
        }
    }
    println!("{checked} particles checked, worst difference {worst:e}");
    assert!(checked > 5000);
}

#[test]
fn lifetimes_and_boxes_match() {
    for c in golden()["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        assert!(near(max_life(&Params::of(&c["shape"])), c["maxLife"].as_f64().unwrap()), "{name}: longest life");
        for (key, min) in [("box", 24.0), ("boxBig", 100.0)] {
            let b = emitter_box(&c["shape"], min);
            let w = &c[key];
            for (k, v) in [("x", b.x), ("y", b.y), ("w", b.w), ("h", b.h)] {
                assert!(near(v, w[k].as_f64().unwrap()), "{name}: {key}.{k} is {v}, want {}", w[k]);
            }
        }
    }
}

#[test]
fn random_numbers_are_todays() {
    for r in golden()["randoms"].as_array().unwrap() {
        let v = rand(r["seed"].as_f64().unwrap(), r["n"].as_f64().unwrap(), r["trait"].as_f64().unwrap());
        assert_eq!(v, r["v"].as_f64().unwrap(), "rand({}, {}, {})", r["seed"], r["n"], r["trait"]);
    }
}

#[test]
fn colour_mixes_are_todays() {
    for m in golden()["mixes"].as_array().unwrap() {
        let got = mix_hex(m["a"].as_str().unwrap(), m["b"].as_str().unwrap(), m["t"].as_f64().unwrap());
        assert_eq!(got, m["v"].as_str().unwrap(), "mix {} {} {}", m["a"], m["b"], m["t"]);
    }
}

#[test]
fn presets_make_the_emitters_todays_do() {
    let g = golden();
    let presets = g["presets"].as_array().unwrap();
    assert_eq!(presets.len(), PARTICLE_PRESETS.len());
    for (p, w) in PARTICLE_PRESETS.iter().zip(presets) {
        assert_eq!((p.id, p.label, p.description, p.icon), (w["id"].as_str().unwrap(), w["label"].as_str().unwrap(), w["description"].as_str().unwrap(), w["icon"].as_str().unwrap()));
        let values = Value::Object((p.values)());
        assert_eq!(values, w["values"], "{}: values", p.id);
        let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&values), keys(&w["values"]), "{}: the order of the values", p.id);
        let made = w["made"].as_array().unwrap();
        assert_eq!(new_particles("pt1", p.id, (10.0, 20.0), None, 1.0), made[0], "{}: new", p.id);
        assert_eq!(new_particles("pt2", p.id, (160.0, 100.0), Some((321.0, 200.0)), 77.0), made[1], "{}: new on a stage", p.id);
    }
}
