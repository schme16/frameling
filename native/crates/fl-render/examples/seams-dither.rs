//! Writes the before and after pictures of the seam fix and the gradient dither, cropped and magnified:
//! `seams-before-after.png` (left: seams off, right: on; CPU on top, GPU below when there is an adapter) and
//! `dither-before-after.png` (a shallow grey ramp with its contrast stretched 8x: left plain, right dithered).
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example seams-dither -- [folder]
//! ```

use fl_render::golden::Image;
use fl_render::samples::{seams, shallow_ramp};
use fl_render::{build_scene, render_cpu, CpuOptions, GpuRenderer, RenderOptions, Scene, View};
use serde_json::{json, Value};
use std::path::PathBuf;

fn scene_of(doc: &Value, opts: &RenderOptions) -> Scene {
    build_scene(doc, 0.0, opts, &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), 1.0))
}

fn crop_zoom(img: &Image, x: u32, y: u32, w: u32, h: u32, k: u32, map: impl Fn(&[u8]) -> [u8; 4]) -> Image {
    let mut out = vec![0u8; (w * k * h * k * 4) as usize];
    for j in 0..h * k {
        for i in 0..w * k {
            let s = (((y + j / k) * img.width + x + i / k) * 4) as usize;
            let d = ((j * w * k + i) * 4) as usize;
            out[d..d + 4].copy_from_slice(&map(&img.rgba[s..s + 4]));
        }
    }
    Image { width: w * k, height: h * k, rgba: out }
}

fn side_by_side(parts: &[&Image]) -> Image {
    let gap = 6;
    let h = parts.iter().map(|p| p.height).max().unwrap();
    let w: u32 = parts.iter().map(|p| p.width).sum::<u32>() + gap * (parts.len() as u32 - 1);
    let mut out = vec![200u8; (w * h * 4) as usize];
    let mut x0 = 0;
    for p in parts {
        for y in 0..p.height {
            let d = ((y * w + x0) * 4) as usize;
            let s = (y * p.width * 4) as usize;
            out[d..d + (p.width * 4) as usize].copy_from_slice(&p.rgba[s..s + (p.width * 4) as usize]);
        }
        x0 += p.width + gap;
    }
    Image { width: w, height: h, rgba: out }
}

fn stack(a: &Image, b: &Image) -> Image {
    let w = a.width.max(b.width);
    let mut rgba = vec![200u8; (w * (a.height + b.height + 6) * 4) as usize];
    for (img, y0) in [(a, 0), (b, a.height + 6)] {
        for y in 0..img.height {
            let d = (((y0 + y) * w) * 4) as usize;
            rgba[d..d + (img.width * 4) as usize].copy_from_slice(&img.rgba[(y * img.width * 4) as usize..][..(img.width * 4) as usize]);
        }
    }
    Image { width: w, height: a.height + b.height + 6, rgba }
}

fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| format!("{}/../../target/render-sheets", env!("CARGO_MANIFEST_DIR"))));
    std::fs::create_dir_all(&dir)?;
    let mut gpu = GpuRenderer::new()?;
    // The seams, on a page, around where four cells meet and along a diagonal join (crop 40 x 22 pixels, 8x).
    let doc = seams(json!("#f4f0e8"));
    let (off, on) = (RenderOptions { seams: false, ..Default::default() }, RenderOptions::default());
    let rows: Vec<Image> = {
        let mut rows = Vec::new();
        let mut one = |draw: &mut dyn FnMut(&Scene) -> Image| {
            let (a, b) = (draw(&scene_of(&doc, &off)), draw(&scene_of(&doc, &on)));
            let id = |p: &[u8]| [p[0], p[1], p[2], p[3]];
            let crops: Vec<Image> = [&a, &b].iter().map(|i| crop_zoom(i, 30, 22, 40, 22, 8, id)).collect();
            let diag = [&a, &b].iter().map(|i| crop_zoom(i, 10, 88, 40, 22, 8, id)).collect::<Vec<_>>();
            rows.push(side_by_side(&[&crops[0], &crops[1], &diag[0], &diag[1]]));
        };
        one(&mut |s| render_cpu(s, CpuOptions::default()).unwrap());
        if let Some(g) = gpu.as_mut() {
            one(&mut |s| g.render(s).unwrap());
        }
        rows
    };
    let sheet = if rows.len() == 2 { stack(&rows[0], &rows[1]) } else { rows[0].clone() };
    sheet.write_png(&dir.join("seams-before-after.png"))?;
    // The gradient: 5 levels over 512 pixels, the picture's contrast stretched 8x so every level is a clear step.
    let doc = shallow_ramp();
    let stretch = |p: &[u8]| {
        let v = ((p[0] as i32 - 102) * 51 + 20).clamp(0, 255) as u8;
        [v, v, v, 255]
    };
    let mut rows = Vec::new();
    let mut one = |draw: &mut dyn FnMut(&Scene) -> Image| {
        let (a, b) = (draw(&scene_of(&doc, &RenderOptions { dither: false, ..Default::default() })), draw(&scene_of(&doc, &RenderOptions::default())));
        rows.push(side_by_side(&[&crop_zoom(&a, 0, 0, 512, 24, 1, stretch), &crop_zoom(&b, 0, 0, 512, 24, 1, stretch)]));
    };
    one(&mut |s| render_cpu(s, CpuOptions::default()).unwrap());
    if let Some(g) = gpu.as_mut() {
        one(&mut |s| g.render(s).unwrap());
    }
    let sheet = if rows.len() == 2 { stack(&rows[0], &rows[1]) } else { rows[0].clone() };
    sheet.write_png(&dir.join("dither-before-after.png"))?;
    println!("wrote {}", dir.display());
    Ok(())
}
