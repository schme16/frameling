//! Times a frame of the kitchen-sink document through the scene builder and both back ends (median of 40 runs, milliseconds).
//! The kitchen sink is drawn without what this wave does not draw (blend modes, masks, pixel layers, tilemaps, effects).
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example frame-times -- [case-name ...]
//! ```
use fl_render::golden::Cases;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn time(runs: usize, mut f: impl FnMut()) -> f64 {
    f();
    median((0..runs).map(|_| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1000.0
    }).collect())
}

fn main() -> anyhow::Result<()> {
    let mut names: Vec<String> = std::env::args().skip(1).collect();
    if names.is_empty() {
        names = ["kitchen-sink-f0", "kitchen-sink-f6", "kitchen-sink-f12", "kitchen-sink-f18"].map(String::from).to_vec();
    }
    let cases = Cases::load()?;
    let mut gpu = GpuRenderer::new()?;
    println!("GPU: {}", gpu.as_ref().map_or("none".to_string(), |g| g.adapter.clone()));
    println!("{:<18} {:>9} {:>6} {:>7} | {:>10} {:>10} {:>10} | {:>9} {:>9}", "frame", "size", "fills", "build", "cpu 1t f32", "cpu 1t u8", "cpu 8t u8", "gpu", "gpu+read");
    for name in &names {
        let c = cases.case(name).ok_or_else(|| anyhow::anyhow!("no case {name}"))?;
        let loaded = c.load_doc(&cases)?;
        let doc = loaded.doc;
        let (w, h) = (doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap());
        for scale in [1.0, 4.0] {
            let view = View::export(w, h, scale);
            let opts = RenderOptions::default();
            let scene = build_scene_blobs(&doc, &loaded.blobs, c.frame as f64, &opts, &view);
            let build = time(40, || {
                std::hint::black_box(build_scene_blobs(&doc, &loaded.blobs, c.frame as f64, &opts, &view));
            });
            let cpu = |threads, quality| time(40, || {
                std::hint::black_box(render_cpu(&scene, CpuOptions { threads, quality }).unwrap());
            });
            let (a, b, d) = (cpu(0, true), cpu(0, false), cpu(8, false));
            let (g1, g2) = match gpu.as_mut() {
                Some(g) => (time(40, || g.render_wait(&scene).unwrap()), time(40, || {
                    std::hint::black_box(g.render(&scene).unwrap());
                })),
                None => (f64::NAN, f64::NAN),
            };
            println!("{:<18} {:>4}x{:<4} {:>6} {:>7.2} | {:>10.2} {:>10.2} {:>10.2} | {:>9.2} {:>9.2}", format!("{name} x{scale}"), view.width, view.height, scene.fills(), build, a, b, d, g1, g2);
        }
    }
    Ok(())
}
