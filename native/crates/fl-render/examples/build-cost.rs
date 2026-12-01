//! What the scene builder costs on 5,000 brush strokes at 4K: median and 95th percentile of many runs, in milliseconds.
//!
//! ```text
//! cargo run --release -p fl-render --example build-cost -- [runs]
//! ```
use fl_render::golden::Cases;
use fl_render::{build_scene, RenderOptions, View};
use serde_json::{json, Value};
use std::time::Instant;

fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
}

/// 5,000 wandering brush strokes of about 110 points on a 4K page.
fn stress_doc(cases: &Cases, n: usize) -> anyhow::Result<Value> {
    let c = cases.case("stroke-pressure").ok_or_else(|| anyhow::anyhow!("no stroke-pressure"))?;
    let mut doc = c.load_doc(cases)?.doc;
    let brush = doc["drawings"]["v3i"]["shapes"][0]["brush"].clone();
    let mut seed = 0x2545F491u64;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let palette = ["#1d1b26", "#e5484d", "#3e63dd", "#30a46c", "#f5c542"];
    let shapes: Vec<Value> = (0..n)
        .map(|i| {
            let (mut x, mut y, mut a) = (rnd() * 3700.0 + 70.0, rnd() * 2000.0 + 70.0, rnd() * std::f64::consts::TAU);
            let pts: Vec<Value> = (0..110)
                .map(|k| {
                    a += (rnd() - 0.5) * 0.35;
                    x += a.cos() * 2.6;
                    y += a.sin() * 2.6;
                    json!({"x": x, "y": y, "p": 0.2 + 0.8 * (k as f64 / 110.0 * std::f64::consts::PI).sin().abs()})
                })
                .collect();
            let mut b = brush.clone();
            b["size"] = json!(2.0 + rnd() * 12.0);
            json!({"id": format!("s{i}"), "type": "stroke", "points": pts, "brush": b, "color": palette[i % 5], "opacity": 1})
        })
        .collect();
    doc["width"] = json!(3840);
    doc["height"] = json!(2160);
    doc["drawings"]["v3i"]["shapes"] = Value::Array(shapes);
    Ok(doc)
}


fn main() -> anyhow::Result<()> {
    let runs: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(30);
    let cases = Cases::load()?;
    let mut doc = stress_doc(&cases, 5000)?;
    let view = View::export(3840.0, 2160.0, 1.0);
    let opts = RenderOptions::default();
    let time = |f: &mut dyn FnMut(usize)| {
        let t: Vec<f64> = (0..runs).map(|i| {
            let t = Instant::now();
            f(i);
            t.elapsed().as_secs_f64() * 1000.0
        }).collect();
        stats(t)
    };
    println!("5,000 strokes at 3840x2160, {runs} runs each, build time in ms (median, p95)");
    // Nothing remembered: the caches are emptied before each build.
    let (m, p) = time(&mut |_| {
        fl_render::cache::clear();
        std::hint::black_box(build_scene(&doc, 0.0, &opts, &view));
    });
    println!("  cold (caches emptied each run)          {m:>8.1} {p:>8.1}");
    // The same frame again.
    fl_render::cache::clear();
    build_scene(&doc, 0.0, &opts, &view);
    let (m, p) = time(&mut |_| {
        std::hint::black_box(build_scene(&doc, 0.0, &opts, &view));
    });
    println!("  same frame again                        {m:>8.1} {p:>8.1}");
    // A frame change: 25 of the strokes (half a percent) are different each time, the rest are what they were.
    let (m, p) = time(&mut |i| {
        let shapes = doc["drawings"]["v3i"]["shapes"].as_array_mut().unwrap();
        for k in 0..25 {
            let at = (i * 25 + k) * 7 % 5000;
            shapes[at]["points"][0]["x"] = json!(100.0 + (i * 25 + k) as f64 * 0.37);
        }
        std::hint::black_box(build_scene(&doc, 0.0, &opts, &view));
    });
    println!("  frame change (25 strokes differ)        {m:>8.1} {p:>8.1}");
    // The view moves (a pan): the outlines are known, the paths in the view are not.
    let (m, p) = time(&mut |i| {
        let v = View { transform: [1.0, 0.0, 0.0, 1.0, -(i as f64) * 3.0, 0.0], ..view };
        std::hint::black_box(build_scene(&doc, 0.0, &opts, &v));
    });
    println!("  pan (outlines known, view paths not)    {m:>8.1} {p:>8.1}");
    // 3,000 flat fills in a grid that share edges: the seam fix has every one of them to look at.
    let mut grid = doc.clone();
    let fills: Vec<Value> = (0..3000)
        .map(|k| {
            let (i, j) = ((k % 60) as f64, (k / 60) as f64);
            let (x, y, w, h) = (i * 63.7, j * 43.1, 63.7, 43.1);
            let pts: Vec<Value> = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].iter().map(|(a, b)| json!({"x": a, "y": b})).collect();
            let fill = ["#1d1b26", "#e5484d", "#3e63dd", "#30a46c", "#f5c542"][k % 5];
            json!({"id": format!("f{k}"), "type": "path", "paths": [{"closed": true, "points": pts}], "fill": fill, "stroke": null, "opacity": 1})
        })
        .collect();
    grid["drawings"]["v3i"]["shapes"] = Value::Array(fills);
    let (m, p) = time(&mut |_| {
        std::hint::black_box(build_scene(&grid, 0.0, &opts, &view));
    });
    println!("\n3,000 touching flat fills at 3840x2160 (seam fix over all of them): {m:.1} ms median, {p:.1} p95");
    let st = fl_render::cache::stats();
    println!("  caches after: {} outlines, {} paths, {:.0} MB", st.outlines, st.paths, st.bytes as f64 / 1048576.0);
    Ok(())
}
