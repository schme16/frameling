//! Writes what the native renderer draws for every effects golden (`fx-*` cases), on the card when there is one, as `<folder>/<case>.png`,
//! for the side-by-sides with today's pictures (`native/scripts/effects-sheets.py` puts them together).
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example fx-pictures -- <folder>
//! ```
use fl_render::golden::Cases;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/fx-pictures".into()));
    std::fs::create_dir_all(&out)?;
    let cases = Cases::load()?;
    let mut gpu = GpuRenderer::new()?;
    println!("drawn on {}", gpu.as_ref().map_or("the CPU", |g| g.adapter.as_str()));
    for c in cases.cases.iter().filter(|c| c.name.starts_with("fx-")) {
        let loaded = c.load_doc(&cases)?;
        let doc = &loaded.doc;
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), c.scale));
        let img = match gpu.as_mut() {
            Some(g) => g.render(&scene)?,
            None => render_cpu(&scene, CpuOptions::default())?,
        };
        img.write_png(&out.join(format!("{}.png", c.name)))?;
    }
    Ok(())
}
