//! What a big tilemap costs the scene builder each frame: a 256 x 256 map of 8 px tiles (2048 x 2048 pixels) in a 2048 x 2048
//! picture, and a 640 x 640 one (5120 x 5120, over what one bitmap holds, so it is laid in blocks) in a 5120 x 5120 picture, built
//! 40 times (median and 95th percentile, ms), with the bitmaps worked out every time and with them kept.
//!
//! ```text
//! cargo run --release -p fl-render --example tilemap-cost
//! ```
use fl_render::golden::Cases;
use fl_render::{build_scene_blobs, cache, RenderOptions, View};
use serde_json::{json, Value};
use std::time::Instant;

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
}

fn main() -> anyhow::Result<()> {
    let cases = Cases::load()?;
    let c = cases.case("tilemap-f0").ok_or_else(|| anyhow::anyhow!("no tilemap-f0"))?;
    let loaded = c.load_doc(&cases)?;
    let mut doc = loaded.doc;
    let id = doc["drawings"].as_object().unwrap().iter().find(|(_, d)| d["kind"] == "tilemap").map(|(k, _)| k.clone()).unwrap();
    for (cols, rows, side) in [(256usize, 256usize, 2048.0f64), (640, 640, 5120.0)] {
        let mut seed = 12345u64;
        let cells: Vec<Value> = (0..cols * rows)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let r = (seed >> 33) as u32;
                // Tile keys 1 to 3 and any of the eight turns.
                json!(1 + (r % 3) | ((r >> 8) & 7) << 29)
            })
            .collect();
        doc["drawings"][&id]["columns"] = json!(cols);
        doc["drawings"][&id]["rows"] = json!(rows);
        doc["drawings"][&id]["cells"] = Value::Array(cells);
        let view = View::export(side, side, 1.0);
        let opts = RenderOptions::default();
        let ops = build_scene_blobs(&doc, &loaded.blobs, 0.0, &opts, &view).ops.len();
        let run = |keep: bool| {
            cache::clear();
            build_scene_blobs(&doc, &loaded.blobs, 0.0, &opts, &view);
            stats((0..40).map(|_| {
                let t = Instant::now();
                if !keep {
                    cache::clear();
                }
                std::hint::black_box(build_scene_blobs(&doc, &loaded.blobs, 0.0, &opts, &view));
                t.elapsed().as_secs_f64() * 1000.0
            }).collect())
        };
        let (m, p) = run(false);
        println!("{cols} x {rows} tilemap at {side}x{side} ({ops} ops), bitmaps laid every time: median {m:.1} ms, p95 {p:.1} ms");
        let (m, p) = run(true);
        println!("{cols} x {rows} tilemap at {side}x{side} ({ops} ops), bitmaps kept:            median {m:.1} ms, p95 {p:.1} ms");
    }
    Ok(())
}
