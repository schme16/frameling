//! What moving 280 of 4,000 strokes costs the picture, frame by frame, with no window to show it in: the scene builder and the card
//! (Vello draws, then the result is read back so the card has finished), median of many runs, in milliseconds. This reaches the real card
//! (an RTX 4080 here) without a screen, where a virtual screen's own way of showing a window would be in every number.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example move-frames -- [runs]
//! VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/nvidia_icd.json WGPU_BACKEND=vulkan cargo run --release -p fl-render --example move-frames
//! ```
//!
//! The frames of a move: the page without the picked shapes (made once, or ahead of time), the picked shapes on their own picture (made
//! once and slid) and the whole page again once the move has landed.
use fl_format::load::Blobs;
use fl_render::{build_scene_blobs, build_scene_leaving, GpuRenderer, Leave, RenderOptions, View};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn doc_with(shapes: Vec<Value>, background: &str) -> Value {
    json!({ "format": "frameling", "version": 5, "id": "d", "name": "T", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": background,
            "layers": [{ "id": "l1", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c1", "start": 0, "length": 24, "drawingId": "d1" }] }],
            "drawings": { "d1": { "id": "d1", "kind": "vector", "shapes": shapes } }, "clips": [], "markers": [], "swatches": [] })
}

fn strokes(n: usize, picked: usize) -> Vec<Value> {
    let brush = json!({ "size": 3, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true });
    (0..n)
        .map(|i| {
            // The picked ones sit in a cluster at the top left, the others are spread over the page and away from it.
            let (x, y) = if i < picked { (80.0 + (i * 53 % 300) as f64, 70.0 + (i * 29 % 160) as f64) } else { (560.0 + (i * 37 % 700) as f64, 20.0 + (i * 91 % 690) as f64) };
            let pts: Vec<Value> = (0..10).map(|k| json!({ "x": x + 6.0 * k as f64 * (0.15 * k as f64).cos(), "y": y + 6.0 * k as f64 * (0.15 * k as f64).sin(), "p": 0.5 })).collect();
            json!({ "id": format!("s{i}"), "type": "stroke", "points": pts, "brush": brush, "color": "#336699", "opacity": 1 })
        })
        .collect()
}

fn main() -> anyhow::Result<()> {
    let runs: usize = std::env::args().nth(1).and_then(|r| r.parse().ok()).unwrap_or(30);
    let Some(mut gpu) = GpuRenderer::new()? else {
        println!("no card to draw on");
        return Ok(());
    };
    println!("card: {}", gpu.adapter);
    let all = strokes(4000, 280);
    let page = doc_with(all.clone(), "#ffffff");
    let picked_only = doc_with(all[..280].to_vec(), "#00000000");
    let hide: HashSet<String> = (0..280).map(|i| format!("s{i}")).collect();
    let (blobs, opts, view) = (Blobs::new(), RenderOptions::default(), View::window(1400, 900, (640.0, 360.0), 1.0, 1.0));
    let mut row = |name: &str, doc: &Value, leave: Option<Leave>| {
        let _ = build_scene_leaving(doc, &blobs, 0.0, &opts, &view, leave);
        let mut build = Vec::new();
        let mut scenes = Vec::new();
        for _ in 0..runs {
            let t = Instant::now();
            scenes.push(build_scene_leaving(doc, &blobs, 0.0, &opts, &view, leave));
            build.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let _ = gpu.render(&scenes[0]);
        let draw: Vec<f64> = scenes
            .iter()
            .map(|s| {
                let t = Instant::now();
                let _ = gpu.render(s).unwrap();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        println!("{name:<44} ops {:>5}   build {:>6.2}   draw+read {:>6.2}   together {:>6.2}", scenes[0].ops.len(), median(build.clone()), median(draw.clone()), median(build) + median(draw));
    };
    let leave = Leave { drawing: "d1", shapes: &hide };
    row("the whole page, as it stands", &page, None);
    row("the page without the 280 (the first frame)", &page, Some(leave));
    row("the 280 on a picture of their own (once)", &picked_only, None);
    row("the whole page again (after the move lands)", &page, None);
    let _ = build_scene_blobs;
    Ok(())
}
