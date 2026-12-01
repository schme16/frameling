//! What effects cost a frame at 4K (3840 x 2160, a 1920 x 1080 document at scale 2): the time for the card to finish a frame
//! (`render_wait`, nothing read back) and for a frame with the picture read back, median and 95th percentile of 30 runs (`FL_FX_RUNS` changes that), in ms. A
//! scene with nothing on it is the baseline, then a few blurred layers (the brief's case), each effect on its own, and a stack.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example fx-cost
//! FL_GPU_ADAPTER=llvmpipe xvfb-run -a cargo run --release -p fl-render --example fx-cost     # software Vulkan
//! ```
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};
use serde_json::{json, Value};
use std::time::Instant;

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
}

fn blob(id: &str, cx: f64, cy: f64, r: f64, c: &str) -> Value {
    let k = 0.5523 * r;
    json!({ "id": id, "type": "path", "fill": c, "stroke": null, "opacity": 1, "paths": [{ "closed": true, "points": [
        {"x": cx + r, "y": cy, "c1": {"x": cx + r, "y": cy - k}, "c2": {"x": cx + k, "y": cy - r}},
        {"x": cx, "y": cy - r, "c1": {"x": cx - k, "y": cy - r}, "c2": {"x": cx - r, "y": cy - k}},
        {"x": cx - r, "y": cy, "c1": {"x": cx - r, "y": cy + k}, "c2": {"x": cx - k, "y": cy + r}},
        {"x": cx, "y": cy + r, "c1": {"x": cx + k, "y": cy + r}, "c2": {"x": cx + r, "y": cy + k}} ] }] })
}

/// A 1920 x 1080 document of `n` layers, each a handful of big shapes; `fx` says which layers carry which effects.
fn doc(n: usize, fx: &dyn Fn(usize) -> Vec<Value>) -> Value {
    let mut layers = Vec::new();
    let mut drawings = serde_json::Map::new();
    for i in 0..n {
        let shapes: Vec<Value> = (0..6).map(|k| blob(&format!("s{i}_{k}"), 200.0 + 280.0 * k as f64 + 40.0 * i as f64, 250.0 + 120.0 * (i % 5) as f64, 90.0 + 20.0 * ((i + k) % 4) as f64, ["#e5484d", "#3e63dd", "#30a46c", "#f5c542", "#8e4ec6"][(i + k) % 5])).collect();
        drawings.insert(format!("d{i}"), json!({ "id": format!("d{i}"), "kind": "vector", "shapes": shapes }));
        let mut l = json!({ "id": format!("l{i}"), "name": format!("l{i}"), "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": format!("c{i}"), "start": 0, "length": 1, "drawingId": format!("d{i}") }] });
        let e = fx(i);
        if !e.is_empty() {
            l["effects"] = Value::Array(e);
        }
        layers.push(l);
    }
    json!({ "format": "frameling", "version": 5, "id": "x", "name": "x", "width": 1920, "height": 1080, "fps": 12, "length": 1, "background": "#ffffff", "clips": [], "markers": [], "swatches": [], "layers": layers, "drawings": drawings })
}

fn effect(kind: &str, values: Value) -> Value {
    json!({ "id": format!("e-{kind}"), "kind": kind, "on": true, "values": values })
}

fn main() -> anyhow::Result<()> {
    let Some(mut gpu) = GpuRenderer::new()? else {
        println!("no GPU adapter");
        return Ok(());
    };
    println!("GPU: {}\n{:<36} {:>10} {:>8} | {:>10} {:>8} | {:>9}", gpu.adapter, "scene at 3840 x 2160", "frame", "p95", "+read back", "p95", "CPU (ms)");
    let blur = |r: f64| effect("blur", json!({ "radius": r }));
    let rows: Vec<(&str, Value)> = vec![
        ("no effects, 8 layers", doc(8, &|_| vec![])),
        ("3 layers soften 4 px", doc(8, &|i| if i < 3 { vec![blur(4.0)] } else { vec![] })),
        ("3 layers soften 4, 12 and 40 px", doc(8, &|i| match i { 0 => vec![blur(4.0)], 1 => vec![blur(12.0)], 2 => vec![blur(40.0)], _ => vec![] })),
        ("6 layers soften 8 px", doc(8, &|i| if i < 6 { vec![blur(8.0)] } else { vec![] })),
        ("1 layer glow 12 px", doc(8, &|i| if i == 0 { vec![effect("glow", json!({ "size": 12 }))] } else { vec![] })),
        ("1 layer shadow 6 px", doc(8, &|i| if i == 0 { vec![effect("shadow", json!({ "softness": 6 }))] } else { vec![] })),
        ("1 layer outline 6 px", doc(8, &|i| if i == 0 { vec![effect("outline", json!({ "width": 6 }))] } else { vec![] })),
        ("1 layer pixelate 8 px", doc(8, &|i| if i == 0 { vec![effect("pixelate", json!({ "size": 8 }))] } else { vec![] })),
        ("1 layer colour adjust", doc(8, &|i| if i == 0 { vec![effect("adjust", json!({ "hue": 40, "saturation": 130 }))] } else { vec![] })),
        ("1 layer film grain", doc(8, &|i| if i == 0 { vec![effect("grain", json!({ "amount": 30 }))] } else { vec![] })),
        ("1 layer wave", doc(8, &|i| if i == 0 { vec![effect("wave", json!({ "amount": 8 }))] } else { vec![] })),
        ("1 layer colour fringe", doc(8, &|i| if i == 0 { vec![effect("fringe", json!({ "distance": 6 }))] } else { vec![] })),
        ("1 layer motion blur 40 px", doc(8, &|i| if i == 0 { vec![effect("motionblur", json!({ "length": 40 }))] } else { vec![] })),
        ("1 layer dark corners", doc(8, &|i| if i == 0 { vec![effect("vignette", json!({ "amount": 60 }))] } else { vec![] })),
        ("1 layer soften + shadow + outline", doc(8, &|i| if i == 0 { vec![blur(3.0), effect("outline", json!({ "width": 4 })), effect("shadow", json!({ "softness": 8 }))] } else { vec![] })),
    ];
    let cpu_too = std::env::var("FL_FX_CPU").is_ok();
    let runs: usize = std::env::var("FL_FX_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(30);
    for (name, d) in rows {
        let blobs = fl_format::load::Blobs::new();
        let scene = build_scene_blobs(&d, &blobs, 0.0, &RenderOptions::default(), &View { width: 3840, height: 2160, transform: [2.0, 0.0, 0.0, 2.0, 0.0, 0.0] });
        assert!(scene.unsupported.is_empty(), "{:?}", scene.unsupported);
        gpu.render_wait(&scene)?;
        let a = stats((0..runs).map(|_| {
            let t = Instant::now();
            gpu.render_wait(&scene).unwrap();
            t.elapsed().as_secs_f64() * 1000.0
        }).collect());
        let b = stats((0..runs).map(|_| {
            let t = Instant::now();
            std::hint::black_box(gpu.render(&scene).unwrap());
            t.elapsed().as_secs_f64() * 1000.0
        }).collect());
        let cpu = if cpu_too {
            let t = Instant::now();
            std::hint::black_box(render_cpu(&scene, CpuOptions { threads: 8, quality: true })?);
            format!("{:.0}", t.elapsed().as_secs_f64() * 1000.0)
        } else {
            "-".into()
        };
        println!("{:<36} {:>10.2} {:>8.2} | {:>10.2} {:>8.2} | {:>9}", name, a.0, a.1, b.0, b.1, cpu);
    }
    Ok(())
}
