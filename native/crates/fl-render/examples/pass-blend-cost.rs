//! What a scene with a Linear dodge, Subtract or Divide layer costs on the GPU at 1920 x 1920 (a 64 x 64 golden at 30x): the
//! time for the card to finish a frame (`render_wait`, no read back) and for a frame with the picture read back, median and 95th
//! percentile of 40 runs, in ms.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example pass-blend-cost
//! ```
use fl_render::golden::Cases;
use fl_render::{build_scene_blobs, GpuRenderer, RenderOptions, View};
use std::time::Instant;

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
}

fn main() -> anyhow::Result<()> {
    let cases = Cases::load()?;
    let Some(mut gpu) = GpuRenderer::new()? else {
        println!("no GPU adapter");
        return Ok(());
    };
    println!("GPU: {}\n{:<22} {:>22} {:>22}", gpu.adapter, "case at 30x", "frame (median, p95)", "frame + read back");
    for name in ["blend-add", "blend-linear-dodge", "blend-subtract", "blend-divide"] {
        let c = cases.case(name).ok_or_else(|| anyhow::anyhow!("no case {name}"))?;
        let loaded = c.load_doc(&cases)?;
        let doc = &loaded.doc;
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &RenderOptions::default(), &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), 30.0));
        gpu.render_wait(&scene)?;
        let a = stats((0..40).map(|_| {
            let t = Instant::now();
            gpu.render_wait(&scene).unwrap();
            t.elapsed().as_secs_f64() * 1000.0
        }).collect());
        let b = stats((0..40).map(|_| {
            let t = Instant::now();
            std::hint::black_box(gpu.render(&scene).unwrap());
            t.elapsed().as_secs_f64() * 1000.0
        }).collect());
        println!("{:<22} {:>10.2} {:>10.2} {:>10.2} {:>10.2}", name, a.0, a.1, b.0, b.1);
    }
    Ok(())
}
