//! What a frame of a heavy bent puppet costs: a saved document drawn at each of some frames in turn, the scene built and drawn on the
//! CPU, and on the card when there is one (milliseconds, median).
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example puppet-cost -- [--shapes] [--no-stamp] <file.frameling> [frames, e.g. 6,12,18]
//! ```
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, Op, RenderOptions, View};
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    // `--shapes` draws the shapes again for every triangle (how it was), without it a heavy drawing is a picture laid by each triangle.
    if args.peek().is_some_and(|a| a == "--shapes") {
        args.next();
        fl_render::mesh::set_heavy_from(usize::MAX);
    }
    // The app puts its document's stamp on every frame, so a bent drawing's picture is known to be the same one without a look through
    // it. `--no-stamp` builds as a caller with no stamp would (the drawing is compared with the one the picture was made from).
    let stamped = if args.peek().is_some_and(|a| a == "--no-stamp") {
        args.next();
        None
    } else {
        Some(fl_render::mesh::doc_stamp(1))
    };
    let path = args.next().ok_or_else(|| anyhow::anyhow!("a .frameling file"))?;
    let frames: Vec<f64> = args.next().unwrap_or_else(|| "6,12,18".into()).split(',').filter_map(|f| f.parse().ok()).collect();
    let loaded = fl_format::load::load_file(&std::fs::read(&path)?).map_err(|e| anyhow::anyhow!(e.message))?;
    let doc = loaded.doc;
    let (w, h) = (doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap());
    let view = View::export(w, h, 1.0);
    let opts = RenderOptions::default();
    let mut gpu = GpuRenderer::new()?;
    println!("GPU: {}", gpu.as_ref().map_or("none".to_string(), |g| g.adapter.clone()));
    let runs = 30;
    let (mut build, mut cpu, mut card, mut ops) = (Vec::new(), Vec::new(), Vec::new(), 0);
    for _ in 0..runs {
        for &f in &frames {
            let t = Instant::now();
            let scene = build_scene_blobs(&doc, &loaded.blobs, f, &opts, &view);
            build.push(t.elapsed().as_secs_f64() * 1000.0);
            ops = scene.ops.len();
            let t = Instant::now();
            std::hint::black_box(render_cpu(&scene, CpuOptions::default())?);
            cpu.push(t.elapsed().as_secs_f64() * 1000.0);
            if let Some(g) = gpu.as_mut() {
                let t = Instant::now();
                std::hint::black_box(g.render(&scene)?);
                card.push(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
    }
    let last = build_scene_blobs(&doc, &loaded.blobs, *frames.last().unwrap(), &opts, &view);
    let layers = last.ops.iter().filter(|o| matches!(o, Op::PushLayer { .. })).count();
    println!("{path}: {ops} ops in the last frame, {layers} layers");
    let best = |v: &[f64]| v.iter().cloned().fold(f64::INFINITY, f64::min);
    let card_s = |f: &dyn Fn(&[f64]) -> f64| if card.is_empty() { "-".to_string() } else { format!("{:.2} ms", f(&card)) };
    println!("median: build {:.2} ms   cpu draw {:.2} ms   card draw+read {}", median(build.clone()), median(cpu.clone()), card_s(&|v| median(v.to_vec())));
    println!("best:   build {:.2} ms   cpu draw {:.2} ms   card draw+read {}", best(&build), best(&cpu), card_s(&best));
    drop(stamped);
    Ok(())
}
