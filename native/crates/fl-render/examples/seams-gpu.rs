//! The seam fix on the card: each kind of join (`samples::joins_in`) drawn by Vello on the GPU and by vello_cpu, how far apart the two are,
//! and how far the card's picture is from the true coverage (`measure`), with the fix off and on. The see-through joins are added up
//! with `Compose::Plus` layers, which the card has to do the same as the CPU.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example seams-gpu
//! ```
use fl_render::golden::{self, Image, Tolerance};
use fl_render::measure::{leak, truth};
use fl_render::samples::{joins_in, JOINS, JOINS_SIZE};
use fl_render::{build_scene, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};

fn main() -> anyhow::Result<()> {
    let Some(mut gpu) = GpuRenderer::new()? else {
        println!("no GPU adapter");
        return Ok(());
    };
    println!("GPU: {}", gpu.adapter);
    println!("{:<18} {:>12} {:>22} {:>22}", "join", "cpu vs card", "card, no fix", "card, with the fix");
    println!("{:<18} {:>12} {:>22} {:>22}", "", "max  mean", "leak  lines  furthest", "leak  lines  furthest");
    let (w, h) = JOINS_SIZE;
    for (kind, dark) in JOINS.iter().flat_map(|k| [(*k, false), (*k, true)]) {
        let doc = joins_in(kind, dark);
        let t: Image = truth(&doc);
        let view = View::export(w as f64, h as f64, 1.0);
        let on = build_scene(&doc, 0.0, &RenderOptions::default(), &view);
        let off = build_scene(&doc, 0.0, &RenderOptions { seams: false, ..Default::default() }, &view);
        let (cpu, card, card_off) = (render_cpu(&on, CpuOptions::default())?, gpu.render(&on)?, gpu.render(&off)?);
        let r = golden::compare(&cpu, &card, &Tolerance { max_channel: 255, max_share: 1.0 })?;
        let (a, b) = (leak(&card_off, &t), leak(&card, &t));
        println!("{:<18} {:>4} {:>6.3} {:>8.2} {:>6} {:>9.1} {:>8.2} {:>6} {:>9.1}", format!("{kind}-{}", if dark { "dark" } else { "light" }), r.max_diff, r.mean_diff, a.mean, a.lines, a.furthest, b.mean, b.lines, b.furthest);
    }
    Ok(())
}
