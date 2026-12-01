//! What a dithered gradient costs the scene builder, and whether the card's image memory stays put over many frames: a 4K
//! page-filling gradient built 40 times (median and 95th percentile, ms), then drawn on the GPU for many frames with the process's
//! resident memory sampled along the way, once with a picture worked out fresh every frame (what the builder did before it kept
//! them) and once with the kept picture.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example gradient-cost -- [frames] [fresh|kept]
//! ```
use fl_render::{build_scene, cache, GpuRenderer, RenderOptions, View};
use serde_json::{json, Value};
use std::time::Instant;

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
}

/// Resident memory in MB.
fn rss() -> f64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    s.split_whitespace().nth(1).and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1048576.0
}

fn doc(w: u32, h: u32) -> Value {
    let shape = json!({
        "id": "g", "type": "fill", "paths": [{ "closed": true, "points": [{ "x": 0, "y": 0 }, { "x": w, "y": 0 }, { "x": w, "y": h }, { "x": 0, "y": h }] }],
        "color": "#000000", "opacity": 1,
        "gradient": { "kind": "radial", "stops": [{ "at": 0, "color": "#3a4a6b" }, { "at": 1, "color": "#10131c" }], "from": { "x": w / 2, "y": h / 2 }, "to": { "x": w, "y": h / 2 } }
    });
    json!({
        "format": "frameling", "version": 5, "id": "sample", "name": "sample", "width": w, "height": h, "fps": 12, "length": 1,
        "background": "#000000", "clips": [], "markers": [], "swatches": [],
        "layers": [{ "id": "l", "name": "art", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c", "start": 0, "length": 1, "drawingId": "d" }] }],
        "drawings": { "d": { "id": "d", "kind": "vector", "shapes": [shape] } }
    })
}

fn main() -> anyhow::Result<()> {
    let frames: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(400);
    let d = doc(3840, 2160);
    let view = View::export(3840.0, 2160.0, 1.0);
    let opts = RenderOptions::default();
    let time = |f: &mut dyn FnMut()| {
        stats((0..40).map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        }).collect())
    };
    let (m, p) = time(&mut || {
        cache::clear();
        std::hint::black_box(build_scene(&d, 0.0, &opts, &view));
    });
    println!("4K gradient build, picture worked out every time:  median {m:.1} ms, p95 {p:.1} ms");
    cache::clear();
    build_scene(&d, 0.0, &opts, &view);
    let (m, p) = time(&mut || {
        std::hint::black_box(build_scene(&d, 0.0, &opts, &view));
    });
    println!("4K gradient build, picture kept:                   median {m:.1} ms, p95 {p:.1} ms");

    let Some(mut gpu) = GpuRenderer::new()? else {
        println!("no GPU adapter: memory part skipped");
        return Ok(());
    };
    println!("\nGPU: {}; {frames} frames at 3840x2160, resident memory in MB every {} frames", gpu.adapter, frames / 8);
    // One mode a run (the second would start from the first's memory): `fresh` or `kept`.
    let only = std::env::args().nth(2);
    for (label, keep) in [("fresh picture every frame", false), ("kept picture", true)] {
        if only.as_deref().is_some_and(|o| (o == "kept") != keep) {
            continue;
        }
        cache::clear();
        let mut line = format!("{label:<28}");
        for f in 0..=frames {
            if !keep {
                cache::clear();
            }
            let scene = build_scene(&d, 0.0, &opts, &view);
            gpu.render_wait(&scene)?;
            if f % (frames / 8).max(1) == 0 {
                line += &format!(" {:>6.0}", rss());
            }
        }
        println!("{line}");
    }
    Ok(())
}
