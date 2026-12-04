//! What cutting curves into short straight pieces in the scene builder (`RenderOptions::flatten`) costs, and what it buys.
//! Draws 5,000 brush strokes at 4K with the cut at 0.03, 0.1 and 0.25 px and with none (the engine cuts the curves itself),
//! timing the builder and both back ends, and counting the pieces; then holds every golden to its limits at each setting.
//!
//! ```text
//! xvfb-run -a cargo run --release -p fl-render --example curve-cut
//! ```
use fl_render::golden::{self, Cases};
use fl_render::tolerance::limits_for;
use fl_render::{build_scene, build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, Op, RenderOptions, View};
use serde_json::{json, Value};
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn time(runs: usize, mut f: impl FnMut()) -> f64 {
    f();
    median((0..runs).map(|_| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1000.0
    }).collect())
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

/// A picture `k` times too big, averaged down (in premultiplied terms) to its real size.
fn boxed_down(img: &golden::Image, k: u32) -> golden::Image {
    let (w, h) = (img.width / k, img.height / k);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f64; 4];
            for j in 0..k {
                for i in 0..k {
                    let p = (((y * k + j) * img.width + x * k + i) * 4) as usize;
                    let a = img.rgba[p + 3] as f64;
                    for (c, s) in acc.iter_mut().take(3).enumerate() {
                        *s += img.rgba[p + c] as f64 * a;
                    }
                    acc[3] += a;
                }
            }
            let n = (k * k) as f64;
            if acc[3] > 0.0 {
                out.extend((0..3).map(|c| (acc[c] / acc[3]).round() as u8));
            } else {
                out.extend([0, 0, 0]);
            }
            out.push((acc[3] / n).round() as u8);
        }
    }
    golden::Image::new(w, h, out).unwrap()
}

fn segments(scene: &fl_render::Scene) -> usize {
    scene.ops.iter().map(|o| if let Op::Fill { path, .. } = o { path.elements().len() } else { 0 }).sum()
}

fn main() -> anyhow::Result<()> {
    let cases = Cases::load()?;
    let mut gpu = GpuRenderer::new()?;
    println!("GPU: {}", gpu.as_ref().map_or("none".to_string(), |g| g.adapter.clone()));
    let doc = stress_doc(&cases, 5000)?;
    let view = View::export(3840.0, 2160.0, 1.0);
    println!("\n5,000 strokes at 3840x2160, median of 15 runs, ms\n{:<12} {:>10} {:>8} | {:>12} | {:>10} {:>10}", "cut (px)", "segments", "build", "cpu 8t u8", "gpu", "gpu+read");
    for (label, flatten) in [("0.03", 0.03), ("0.1", 0.1), ("0.25", 0.25), ("none", 0.0)] {
        let opts = RenderOptions { flatten, ..Default::default() };
        let scene = build_scene(&doc, 0.0, &opts, &view);
        let build = time(15, || {
            std::hint::black_box(build_scene(&doc, 0.0, &opts, &view));
        });
        let cpu = time(15, || {
            std::hint::black_box(render_cpu(&scene, CpuOptions { threads: 8, quality: false }).unwrap());
        });
        let (g1, g2) = match gpu.as_mut() {
            Some(g) => (time(15, || g.render_wait(&scene).unwrap()), time(15, || {
                std::hint::black_box(g.render(&scene).unwrap());
            })),
            None => (f64::NAN, f64::NAN),
        };
        println!("{:<12} {:>10} {:>8.1} | {:>12.1} | {:>10.1} {:>10.1}", label, segments(&scene), build, cpu, g1, g2);
    }

    // Against the truth: the same picture drawn 8 times as big (cut at 0.03 px there, so 0.004 px of the original) and boxed
    // down, which is what an ideal anti-aliaser would make of it.
    println!("\nmean difference from an 8x supersampled picture (0 to 255), vello_cpu");
    println!("{:<22} {:>8} {:>8} {:>8} {:>8}", "case", "0.03", "0.1", "0.25", "none");
    for name in ["fill-shape", "fill-shape-hole", "stroke-pressure", "stroke-taper", "linestyle-joins", "tip-nib", "repeat-ring", "tween-shape-f3"] {
        let Some(c) = cases.case(name) else { continue };
        let loaded = c.load_doc(&cases)?;
        let d = &loaded.doc;
        let (w, h) = (d["width"].as_f64().unwrap_or(1.0), d["height"].as_f64().unwrap_or(1.0));
        let base = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), flatten: 0.03, ..Default::default() };
        let big = render_cpu(&build_scene_blobs(d, &loaded.blobs, c.frame as f64, &base, &View::export(w, h, 8.0)), CpuOptions::default())?;
        let truth = boxed_down(&big, 8);
        let mut row = format!("{name:<22}");
        for flatten in [0.03, 0.1, 0.25, 0.0] {
            let img = render_cpu(&build_scene_blobs(d, &loaded.blobs, c.frame as f64, &RenderOptions { flatten, ..base }, &View::export(w, h, 1.0)), CpuOptions::default())?;
            let r = golden::compare(&truth, &img, &golden::Tolerance { max_channel: 255, max_share: 1.0 })?;
            row += &format!(" {:>8.3}", r.mean_diff);
        }
        println!("{row}");
    }

    println!("\ngoldens drawn on vello_cpu at each cut, against their limits (cases that are drawn: {})", cases.cases.len());
    for (label, flatten) in [("0.03", 0.03), ("0.1", 0.1), ("0.25", 0.25), ("none", 0.0)] {
        let (mut drawn, mut pass, mut failed) = (0, 0, Vec::new());
        let mut worst = (0.0f64, String::new());
        for c in &cases.cases {
            let loaded = c.load_doc(&cases)?;
            let d = &loaded.doc;
            let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), flatten, ..Default::default() };
            let scene = build_scene_blobs(d, &loaded.blobs, c.frame as f64, &opts, &View::export(d["width"].as_f64().unwrap_or(1.0), d["height"].as_f64().unwrap_or(1.0), c.scale));
            if !scene.unsupported.is_empty() {
                continue;
            }
            let img = render_cpu(&scene, CpuOptions::default())?;
            let lim = limits_for(c);
            let r = golden::compare(&c.golden()?, &img, &lim.tol)?;
            drawn += 1;
            if r.mean_diff > worst.0 {
                worst = (r.mean_diff, c.name.clone());
            }
            if r.passes(&lim.tol) && r.mean_diff <= lim.max_mean {
                pass += 1;
            } else {
                failed.push(format!("{} (max {}, mean {:.2}, {:.3}% beyond)", c.name, r.max_diff, r.mean_diff, r.share_beyond * 100.0));
            }
        }
        println!("cut {label:<5} {pass} of {drawn} within their limits; highest mean difference {:.3} ({}); outside: {}", worst.0, worst.1, if failed.is_empty() { "none".to_string() } else { failed.join(", ") });
    }
    Ok(())
}
