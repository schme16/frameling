//! Writes a comparison sheet for every golden case: golden | vello_cpu | Vello on the GPU | difference (vello_cpu against the
//! golden: white equal, grey a little, red beyond the case's tolerance), each panel magnified with nearest-neighbour so
//! pixels can be seen. One PNG per case in the folder, plus index.txt with the numbers.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example render-goldens -- [folder] [--only name,name] [--zoom N]
//! ```
//! The folder defaults to native/target/render-sheets. Without a GPU adapter the third panel is left grey.

use fl_render::golden::{self, Cases, Image, Tolerance};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};
use std::path::PathBuf;
use std::time::Instant;

fn zoomed(img: &Image, k: u32) -> Image {
    let (w, h) = (img.width * k, img.height * k);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let s = (((y / k) * img.width + x / k) * 4) as usize;
            let d = ((y * w + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
        }
    }
    Image { width: w, height: h, rgba: out }
}

/// Paints transparent pixels over a light checkerboard, so see-through shows as see-through.
fn on_checks(img: &Image) -> Image {
    let mut out = img.clone();
    for (i, p) in out.rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % img.width, i as u32 / img.width);
        let back = if (x / 8 + y / 8) % 2 == 0 { 232u32 } else { 205u32 };
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + back * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    out
}

fn blank(w: u32, h: u32, grey: u8) -> Image {
    Image { width: w, height: h, rgba: [grey, grey, grey, 255].repeat((w * h) as usize) }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut dir = golden::diff_dir().join("../render-sheets");
    let (mut only, mut zoom): (Option<Vec<String>>, u32) = (None, 3);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--only" => only = args.next().map(|s| s.split(',').map(str::to_string).collect()),
            "--zoom" => zoom = args.next().and_then(|s| s.parse().ok()).unwrap_or(3),
            _ => dir = PathBuf::from(a),
        }
    }
    std::fs::create_dir_all(&dir)?;
    let cases = Cases::load()?;
    let mut gpu = GpuRenderer::new()?;
    match &gpu {
        Some(g) => println!("GPU: {}", g.adapter),
        None => println!("no GPU adapter: the Vello panel is left grey"),
    }
    let mut index = String::new();
    for c in &cases.cases {
        if only.as_ref().is_some_and(|o| !o.contains(&c.name)) {
            continue;
        }
        let loaded = c.load_doc(&cases)?;
        let doc = &loaded.doc;
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &View::export(doc["width"].as_f64().unwrap_or(1.0), doc["height"].as_f64().unwrap_or(1.0), c.scale));
        let gold = c.golden()?;
        let t = Instant::now();
        let cpu = render_cpu(&scene, CpuOptions::default())?;
        let cpu_ms = t.elapsed().as_secs_f64() * 1000.0;
        let gpu_img = match gpu.as_mut() {
            Some(g) => {
                let t = Instant::now();
                let i = g.render(&scene)?;
                Some((i, t.elapsed().as_secs_f64() * 1000.0))
            }
            None => None,
        };
        let tol: Tolerance = fl_render::tolerance::tolerance_for(c);
        let r = golden::compare(&gold, &cpu, &tol)?;
        let mut line = format!("{:<26} cpu {} | {:.1} ms", c.name, r.line(), cpu_ms);
        if let Some((g, ms)) = &gpu_img {
            let rg = golden::compare(&gold, g, &tol)?;
            let rc = golden::compare(&cpu, g, &tol)?;
            line += &format!(" | gpu {:.3} mean, {} max vs golden; vs cpu {:.3} mean, {} max | {:.1} ms", rg.mean_diff, rg.max_diff, rc.mean_diff, rc.max_diff, ms);
        }
        if !scene.unsupported.is_empty() {
            line += &format!(" | NOT DRAWN: {}", scene.unsupported.iter().cloned().collect::<Vec<_>>().join("; "));
        }
        println!("{line}");
        index += &line;
        index += "\n";
        let diff = golden::diff_image(&gold, &cpu, &tol);
        // The difference panel is the third of diff_image's three-up: cut it out.
        let (w, h) = (gold.width, gold.height);
        let mut dp = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            let s = ((y * w * 3 + 2 * w) * 4) as usize;
            dp[(y * w * 4) as usize..((y + 1) * w * 4) as usize].copy_from_slice(&diff.rgba[s..s + (w * 4) as usize]);
        }
        let diff = Image { width: w, height: h, rgba: dp };
        let panels: Vec<Image> = [on_checks(&gold), on_checks(&cpu), gpu_img.map(|g| on_checks(&g.0)).unwrap_or_else(|| blank(w, h, 150)), diff].iter().map(|p| zoomed(p, zoom)).collect();
        let gap = 6u32;
        let (pw, ph) = (panels[0].width, panels[0].height);
        let sheet_w = pw * 4 + gap * 3;
        let mut sheet = vec![255u8; (sheet_w * ph * 4) as usize];
        for (k, p) in panels.iter().enumerate() {
            for y in 0..ph {
                let d = ((y * sheet_w + k as u32 * (pw + gap)) * 4) as usize;
                let s = ((y * pw) * 4) as usize;
                sheet[d..d + (pw * 4) as usize].copy_from_slice(&p.rgba[s..s + (pw * 4) as usize]);
            }
        }
        Image { width: sheet_w, height: ph, rgba: sheet }.write_png(&dir.join(format!("{}.png", c.name)))?;
    }
    std::fs::write(dir.join("index.txt"), index)?;
    println!("sheets in {}", dir.display());
    Ok(())
}
