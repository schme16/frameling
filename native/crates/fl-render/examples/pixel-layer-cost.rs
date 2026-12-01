//! What the frame after a pen lift costs on a big pixel layer: a 3840 x 2160 layer (33 MB) in a 1400 x 900 window, a stroke is
//! "lifted" (a new version of the layer with a few tiles changed), and the scene is built and drawn again. Three ways:
//!   whole    the new version is a blob with no link to the old one, so the card is sent all of it (what it was before)
//!   linked   the new version says which rectangles changed (`Blobs::insert_derived`), so the card is sent only those
//!   idle     nothing changed: the same scene again
//! Median, 95th percentile and longest over 30 lifts, in ms: the scene builder, then the draw with the card's wait in.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example pixel-layer-cost
//! ```
use fl_format::load::Blobs;
use fl_render::{build_scene_blobs, GpuRenderer, RenderOptions, View};
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

fn stats(mut v: Vec<f64>) -> String {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    format!("median {:6.2}  p95 {:6.2}  max {:6.2}", at(0.5), at(0.95), at(1.0))
}

fn main() -> anyhow::Result<()> {
    let Some(mut gpu) = GpuRenderer::new()? else { anyhow::bail!("no graphics card to draw with") };
    println!("GPU: {}", gpu.adapter);
    let (w, h) = (3840u32, 2160u32);
    let doc = json!({
        "format": "frameling", "version": 5, "id": "d", "name": "p", "width": w, "height": h, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "p1"}]}],
        "drawings": {"p1": {"id": "p1", "kind": "pixel", "width": w, "height": h, "pixels": {"$blob": "drawing:p1"}}},
        "clips": [], "markers": [], "swatches": []
    });
    let mut seed = 99u32;
    let base: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect();
    let opts = RenderOptions::default();
    for (label, zoom) in [("fit (whole layer in view)", 0.3f64), ("zoomed in (a part in view)", 1.0)] {
        println!("\n{label}");
        for mode in ["whole", "linked", "idle"] {
            let mut blobs = Blobs::new();
            blobs.insert("drawing:p1".into(), base.clone());
            let mut doc = doc.clone();
            let view = View::window(1400, 900, (w as f64 / 2.0, h as f64 / 2.0), zoom, 1.0);
            // The first frames: the layer goes to the card.
            let mut scene = build_scene_blobs(&doc, &blobs, 0.0, &opts, &view);
            gpu.render_wait(&scene)?;
            let (mut build, mut draw, mut sent) = (Vec::new(), Vec::new(), 0usize);
            for n in 0..30u32 {
                let cur = blobs.get_shared(&doc["drawings"]["p1"]["pixels"]["$blob"].as_str().unwrap().to_string()).unwrap().clone();
                if mode != "idle" {
                    // A stroke: a few tiles of 256 x 256 get a new colour.
                    let mut bytes: Vec<u8> = (*cur).clone();
                    let mut rects = Vec::new();
                    for k in 0..6u32 {
                        let (x0, y0) = (300 + ((n * 7 + k * 5) % 12) * 256, 200 + ((n + k) % 6) * 256);
                        for y in y0..y0 + 256 {
                            for x in x0..x0 + 256 {
                                let i = ((y * w + x) * 4) as usize;
                                bytes[i..i + 4].copy_from_slice(&[(n * 9) as u8, 40, 200, 255]);
                            }
                        }
                        rects.push([x0, y0, x0 + 256, y0 + 256]);
                    }
                    let key = format!("stroke:{n}");
                    let from = doc["drawings"]["p1"]["pixels"]["$blob"].as_str().unwrap().to_string();
                    if mode == "linked" {
                        blobs.insert_derived(key.clone(), Arc::new(bytes), &from, w, h, rects);
                    } else {
                        blobs.insert(key.clone(), bytes);
                    }
                    doc["drawings"]["p1"]["pixels"] = json!({"$blob": key});
                }
                drop(cur);
                let t = Instant::now();
                scene = build_scene_blobs(&doc, &blobs, 0.0, &opts, &view);
                build.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = Instant::now();
                gpu.render_wait(&scene)?;
                draw.push(t.elapsed().as_secs_f64() * 1000.0);
                sent += gpu.layers_sent().bytes;
            }
            let total: Vec<f64> = build.iter().zip(&draw).map(|(a, b)| a + b).collect();
            println!("  {mode:<7} build {}\n          draw  {}\n          total {}   sent to the card {:.1} MB a frame", stats(build), stats(draw), stats(total), sent as f64 / 30.0 / 1e6);
        }
    }
    Ok(())
}
