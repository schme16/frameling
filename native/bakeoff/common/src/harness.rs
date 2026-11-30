//! The command line every engine binary shares: `quality <dir>` draws the quality scenes to PNGs and times them,
//! `bench <dir>` runs the 5,000-stroke 4K stress scene, `dump <dir>` writes the scenes as JSON for the Chromium page.

use crate::*;
use std::io::Write;
use std::time::Instant;

pub fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    let f = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

pub fn stats(v: &mut Vec<f64>) -> (f64, f64, f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n == 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let med = if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 };
    let p95 = v[((n as f64 * 0.95).ceil() as usize).clamp(1, n) - 1];
    (med, p95, v[0], v[n - 1])
}

fn env_usize(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

pub fn run(mut eng: Box<dyn Engine>) {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("quality");
    let dir = std::path::PathBuf::from(args.get(2).cloned().unwrap_or_else(|| "out".into()));
    let name = eng.name();
    println!("engine {name}: {}", eng.info());
    match cmd {
        "quality" => {
            let out = dir.join(&name);
            std::fs::create_dir_all(&out).unwrap();
            let only = std::env::var("BK_ONLY").ok();
            let mut report = serde_json::Map::new();
            report.insert("info".into(), eng.info().into());
            for sc in gen::quality_scenes() {
                if let Some(o) = &only {
                    if !o.split(',').any(|x| x == sc.name) {
                        continue;
                    }
                }
                let t = Instant::now();
                let r = eng.render(&sc, &IDENT);
                let first = ms(t);
                let notes = eng.take_notes();
                match r {
                    Ok(px) => {
                        write_png(&out.join(format!("{}.png", sc.name)), px.w, px.h, &px.rgba);
                        let mut times = vec![];
                        for _ in 0..env_usize("BK_QRUNS", 15) {
                            let t = Instant::now();
                            let _ = eng.render_wait(&sc, &IDENT);
                            times.push(ms(t));
                        }
                        let _ = eng.take_notes();
                        let (med, p95, _, _) = stats(&mut times);
                        println!("  {:10} first {:8.2} ms  median {:7.2}  p95 {:7.2}  {}", sc.name, first, med, p95, notes.join("; "));
                        report.insert(sc.name.clone(), serde_json::json!({"first_ms": first, "median_ms": med, "p95_ms": p95, "notes": notes}));
                    }
                    Err(e) => {
                        println!("  {:10} FAILED: {e}", sc.name);
                        report.insert(sc.name.clone(), serde_json::json!({"error": e, "notes": notes}));
                    }
                }
            }
            std::fs::write(out.join("quality.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
        }
        "bench" => {
            std::fs::create_dir_all(&dir).unwrap();
            let n = env_usize("BK_STROKES", 5000);
            let runs = env_usize("BK_RUNS", 40);
            let budget_s = env_usize("BK_BUDGET_S", 40) as f64;
            let scene = gen::stress(n);
            let extra = gen::stress_extra();
            println!("stress: {n} strokes, {} segments", gen::stress_points(&scene));
            let mut result = serde_json::Map::new();
            result.insert("info".into(), eng.info().into());
            result.insert("strokes".into(), n.into());
            let mut measure = |label: &str, eng: &mut Box<dyn Engine>, f: &mut dyn FnMut(&mut Box<dyn Engine>, usize) -> Result<(), String>| {
                for i in 0..3 {
                    let r = f(eng, 1000 + i);
                    let _ = eng.take_notes();
                    if let Err(e) = r {
                        println!("  {label}: FAILED {e}");
                        result.insert(label.into(), serde_json::json!({"error": e}));
                        return;
                    }
                }
                let start = Instant::now();
                let mut times = vec![];
                for i in 0..runs {
                    let t = Instant::now();
                    if let Err(e) = f(eng, i) {
                        println!("  {label}: FAILED {e}");
                        result.insert(label.into(), serde_json::json!({"error": e}));
                        return;
                    }
                    times.push(ms(t));
                    if start.elapsed().as_secs_f64() > budget_s && times.len() >= 8 {
                        break;
                    }
                }
                let runs_done = times.len();
                let samples = times.clone();
                let (med, p95, min, max) = stats(&mut times);
                let notes = eng.take_notes();
                println!("  {label:22} median {med:8.2} ms  p95 {p95:8.2}  min {min:8.2}  max {max:8.2}  ({runs_done} runs) {}", notes.join("; "));
                result.insert(label.into(), serde_json::json!({"median_ms": med, "p95_ms": p95, "min_ms": min, "max_ms": max, "runs": runs_done, "notes": notes, "samples": samples}));
            };
            let want = |n: &str| std::env::var("BK_MEASURES").map(|v| v.split(',').any(|x| x == n)).unwrap_or(true);
            if want("full_frame") { measure("full_frame", &mut eng, &mut |e, _| e.render_wait(&scene, &IDENT)); }
            if want("pan") { measure("pan", &mut eng, &mut |e, i| {
                let v = translate(-(i as f64) * 37.3 % 900.0, -(i as f64) * 11.1 % 400.0);
                e.render_wait(&scene, &v)
            }); }
            if want("pan_retained") && eng.render_wait_retained(&scene, &IDENT).is_ok() {
                measure("pan_retained", &mut eng, &mut |e, i| {
                    let v = translate(-(i as f64) * 37.3 % 900.0, -(i as f64) * 11.1 % 400.0);
                    e.render_wait_retained(&scene, &v)
                });
            }
            // After one stroke is added: the naive way is the whole frame again, which is the same cost as full_frame
            // for an engine with no cache, so that one is reported as full_frame. The kept-picture way is below.
            if want("add_one_cached") && eng.incr_prepare(&scene, &IDENT).is_ok() {
                measure("add_one_cached", &mut eng, &mut |e, _| e.incr_add(&scene, &extra, &IDENT));
            } else {
                println!("  add_one_cached: not available");
            }
            let _ = eng.take_notes();
            std::fs::write(dir.join(format!("bench-{name}{}.json", std::env::var("BK_TAG").unwrap_or_default())), serde_json::to_string_pretty(&result).unwrap()).unwrap();
        }
        "frames" => {
            // A panning run of the stress scene at a quarter size, for the clip.
            std::fs::create_dir_all(&dir).unwrap();
            let mut sc = gen::stress(env_usize("BK_STROKES", 5000));
            sc.w = 960;
            sc.h = 540;
            for i in 0..env_usize("BK_FRAMES", 120) {
                let v = mul(&scale(0.25, 0.25), &translate(-(i as f64) * 17.0, -(i as f64) * 5.0));
                let px = eng.render(&sc, &v).unwrap();
                write_png(&dir.join(format!("f{i:04}.png")), px.w, px.h, &px.rgba);
            }
        }
        "dump" => {
            std::fs::create_dir_all(&dir).unwrap();
            for sc in gen::quality_scenes() {
                std::fs::write(dir.join(format!("{}.json", sc.name)), serde_json::to_string(&sc).unwrap()).unwrap();
            }
            let sc = gen::stress(env_usize("BK_STROKES", 5000));
            std::fs::write(dir.join("stress.json"), serde_json::to_string(&sc).unwrap()).unwrap();
            let _ = std::io::stdout().flush();
        }
        _ => eprintln!("usage: <engine> quality|bench|dump <dir>"),
    }
}

/// Premultiply-and-composite straight RGBA over opaque `bg`; engines that draw into a transparent target use this.
pub fn over_bg(px: &mut [u8], bg: Rgba) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as f32 / 255.0;
        for k in 0..3 {
            let v = p[k] as f32 * a + bg[k] * 255.0 * (1.0 - a);
            p[k] = v.round().clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}
