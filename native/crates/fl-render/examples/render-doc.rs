//! Draws a document (a plain doc.json, or a .frameling file) on the CPU and writes it as a PNG: the native half of a picture that sits
//! next to today's (`scripts/native/render-docs.cjs`).
//!
//! ```text
//! cargo run -p fl-render --example render-doc -- <doc.json|file.frameling> <out.png> [frame] [scale]
//! ```
//! `FRAMELING_FONT_FILES=<path>:<path>` makes the text in the document able to use those font files; `FRAMELING_MESH_SHAPES=1` draws a
//! heavy bent drawing's shapes again for every triangle, as it was before it became a picture laid by each triangle.
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};

fn main() -> anyhow::Result<()> {
    if std::env::var_os("FRAMELING_MESH_SHAPES").is_some() {
        fl_render::mesh::set_heavy_from(usize::MAX);
    }
    let mut args = std::env::args().skip(1);
    let (path, out) = (args.next().ok_or_else(|| anyhow::anyhow!("a document"))?, args.next().ok_or_else(|| anyhow::anyhow!("an output file"))?);
    let frame: f64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0.0);
    let scale: f64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(1.0);
    let bytes = std::fs::read(&path)?;
    let (doc, blobs) = if path.ends_with(".json") {
        (serde_json::from_slice(&bytes)?, fl_format::load::Blobs::new())
    } else {
        let l = fl_format::load::load_file(&bytes).map_err(|e| anyhow::anyhow!(e.message))?;
        (l.doc, l.blobs)
    };
    let (w, h) = (doc["width"].as_f64().unwrap_or(1.0), doc["height"].as_f64().unwrap_or(1.0));
    let scene = build_scene_blobs(&doc, &blobs, frame, &RenderOptions::default(), &View::export(w, h, scale));
    let img = render_cpu(&scene, CpuOptions::default())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(&out)?), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&img.rgba)?;
    Ok(())
}
