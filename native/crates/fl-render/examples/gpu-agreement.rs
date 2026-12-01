//! How far Vello on the GPU strays from vello_cpu on every drawn golden: the biggest per-channel difference, the share of pixels
//! beyond 8, 12 and 16 levels, and the mean, worst first. This is what the CPU-vs-GPU limit in `tests/vello_gpu.rs` is set from.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example gpu-agreement
//! ```
use fl_render::golden::{self, Cases, Tolerance};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};

fn main() -> anyhow::Result<()> {
    let cases = Cases::load()?;
    let Some(mut gpu) = GpuRenderer::new()? else {
        println!("no GPU adapter");
        return Ok(());
    };
    println!("GPU: {}", gpu.adapter);
    let mut rows = Vec::new();
    for c in &cases.cases {
        let loaded = c.load_doc(&cases)?;
        let doc = &loaded.doc;
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), c.scale));
        if !scene.unsupported.is_empty() {
            continue;
        }
        let cpu = render_cpu(&scene, CpuOptions::default())?;
        let img = gpu.render(&scene)?;
        let share = |t: u8| golden::compare(&cpu, &img, &Tolerance { max_channel: t, max_share: 1.0 }).map(|r| r.share_beyond);
        let r = golden::compare(&cpu, &img, &Tolerance { max_channel: 255, max_share: 1.0 })?;
        rows.push((c.name.clone(), r.max_diff, share(4)?, share(8)?, share(16)?, r.mean_diff));
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.5.partial_cmp(&a.5).unwrap()));
    println!("{:<30} {:>5} {:>9} {:>9} {:>9} {:>7}", "case", "max", ">4", ">8", ">16", "mean");
    for (n, m, a, b, c, mean) in rows.iter().take(14) {
        println!("{n:<30} {m:>5} {:>8.3}% {:>8.3}% {:>8.3}% {mean:>7.3}", a * 100.0, b * 100.0, c * 100.0);
    }
    let worst = |f: fn(&(String, u8, f64, f64, f64, f64)) -> f64| rows.iter().map(f).fold(0.0, f64::max);
    println!("\n{} cases; worst max {}, worst share >4 {:.3}%, >8 {:.3}%, >16 {:.3}%, worst mean {:.3}", rows.len(), rows.iter().map(|r| r.1).max().unwrap_or(0), worst(|r| r.2) * 100.0, worst(|r| r.3) * 100.0, worst(|r| r.4) * 100.0, worst(|r| r.5));
    Ok(())
}
