//! What a continuous zoom over a drawing full of chalk costs, frame by frame, and how sharp each frame is.
//!
//! ```text
//! cargo run --release -p fl-render --example zoom-cost -- <doc.json> [today|card|sharp] [WxH] [frames] [out-dir|-] [repeats]
//! FL_GPU_ADAPTER=llvmpipe ...        # the software Vulkan
//! ```
//!
//! `sharp` makes every picture again at every step (what staying sharp costs without the card). `today` is the zoom as it was before the card drew chalk: every line shows its stretched overview while the view moves. `card` is the
//! card drawing every line at the view it is at (`tooth_gpu.rs`). Each frame is the scene built plus the card finishing it (what
//! the canvas spends on a frame, less putting it on the window). After the zoom comes the settle: the sharp pictures made a few
//! milliseconds a frame, then the one swap. Pictures of a few frames along the zoom are compared with the settled picture of the same
//! view (the CPU's, as every export draws it): how far off, and how much of its edge detail they keep.

use fl_render::golden::Image;
use fl_render::{build_scene, render_cpu, tooth, CpuOptions, GpuRenderer, RenderOptions, View};
use serde_json::Value;
use std::time::Instant;

fn pct(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() as f64 - 1.0) * p).round() as usize]
}

fn line(name: &str, v: &[f64]) {
    println!("{name:<8} median {:>6.2}  p95 {:>6.2}  max {:>6.2}  over 20 ms: {}", pct(v, 0.5), pct(v, 0.95), pct(v, 1.0), v.iter().filter(|x| **x > 20.0).count());
}

/// The mean of the picture's local edge strength (what sharpness is made of) and how far two pictures are apart, over colour.
fn edges(img: &Image) -> f64 {
    let (w, h) = (img.width as usize, img.height as usize);
    let lum = |x: usize, y: usize| {
        let o = (y * w + x) * 4;
        0.3 * img.rgba[o] as f64 + 0.59 * img.rgba[o + 1] as f64 + 0.11 * img.rgba[o + 2] as f64
    };
    let mut sum = 0.0;
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            sum += (lum(x + 1, y) - lum(x, y)).abs() + (lum(x, y + 1) - lum(x, y)).abs();
        }
    }
    sum / (w * h) as f64
}

fn mean_diff(a: &Image, b: &Image) -> f64 {
    a.rgba.iter().zip(&b.rgba).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.rgba.len() as f64
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let doc: Value = serde_json::from_slice(&std::fs::read(args.first().ok_or_else(|| anyhow::anyhow!("a doc.json"))?)?)?;
    let mode = args.get(1).cloned().unwrap_or_else(|| "card".into());
    let (card, sharp) = (mode == "card", mode == "sharp");
    let (w, h) = args.get(2).and_then(|s| s.split_once('x')).map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap_or((1920u32, 1080u32));
    let frames: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(240);
    let out = args.get(4).cloned().filter(|s| s != "-");
    let reps: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(3);
    let mut gpu = GpuRenderer::new()?.ok_or_else(|| anyhow::anyhow!("no GPU adapter"))?;
    println!("GPU: {}   {}x{}   {} frames   {}", gpu.adapter, w, h, frames, if card { "card draws the chalk" } else if sharp { "every picture made again at every step" } else { "today: stretched overview" });
    let opts = RenderOptions::default();
    let (cx, cy) = (doc["width"].as_f64().unwrap() / 2.0, doc["height"].as_f64().unwrap() / 2.0);
    let view_at = |z: f64| View { width: w, height: h, transform: [z, 0.0, 0.0, z, w as f64 / 2.0 - cx * z, h as f64 / 2.0 - cy * z] };
    // The gesture of the clips: in from far out to 3x, and back.
    let keys = [0.45, 3.0, 0.45];
    let zoom_of = |i: usize| {
        let t = i as f64 / (frames - 1) as f64 * (keys.len() - 1) as f64;
        let k = (t.floor() as usize).min(keys.len() - 2);
        keys[k] + (keys[k + 1] - keys[k]) * (t - k as f64)
    };

    // The view the zoom starts on, settled: every picture is sharp.
    tooth::set_gpu(false);
    tooth::set_hold(false);
    tooth::set_slice_ms(0.0);
    let t0 = Instant::now();
    let first = build_scene(&doc, 0.0, &opts, &view_at(zoom_of(0)));
    gpu.render_wait(&first)?;
    println!("first view settled in {:.0} ms (every picture made)", t0.elapsed().as_secs_f64() * 1000.0);
    tooth::take_pending();
    tooth::take_held();

    // The zoom: the view moves every frame, over and over (the machine is shared, so the load is noted with each run).
    let load = || std::fs::read_to_string("/proc/loadavg").map(|s| s.split_whitespace().next().unwrap_or("?").to_string()).unwrap_or_default();
    let keep: Vec<usize> = vec![frames / 4, frames / 2 - 10, frames / 2];
    let mut mids: Vec<(usize, Image)> = Vec::new();
    let mut ops = 0;
    for rep in 0..reps {
        tooth::set_gpu(card);
        tooth::set_hold(!sharp);
        tooth::set_slice_ms(if sharp { 0.0 } else { 1e-9 });
        let (mut builds, mut draws, mut totals) = (Vec::new(), Vec::new(), Vec::new());
        let before = load();
        for i in 0..frames {
            let v = view_at(zoom_of(i));
            let t = Instant::now();
            let scene = build_scene(&doc, 0.0, &opts, &v);
            let b = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            gpu.render_wait(&scene)?;
            let d = t.elapsed().as_secs_f64() * 1000.0;
            ops = scene.ops.len();
            if i > 0 {
                builds.push(b);
                draws.push(d);
                totals.push(b + d);
            }
            if rep == 0 && keep.contains(&i) {
                mids.push((i, gpu.render(&scene)?));
            }
            tooth::take_pending();
        }
        println!("run {} (load average {} to {}): {} ops, sent {:?}", rep + 1, before, load(), ops, gpu.tooth_sent());
        line("build", &builds);
        line("draw", &draws);
        line("frame", &totals);
    }

    // The settle: sharp pictures a few milliseconds a frame, then the swap in one frame.
    tooth::set_slice_ms(8.0);
    let last = view_at(zoom_of(frames - 1));
    let (mut n, mut worst, t0) = (0, 0.0f64, Instant::now());
    loop {
        let t = Instant::now();
        let scene = build_scene(&doc, 0.0, &opts, &last);
        gpu.render_wait(&scene)?;
        worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
        n += 1;
        let (pending, held) = (tooth::take_pending(), tooth::take_held());
        if pending == 0 {
            tooth::set_hold(false);
            if held == 0 || n > 400 {
                break;
            }
        }
    }
    let t = Instant::now();
    let scene = build_scene(&doc, 0.0, &opts, &last);
    gpu.render_wait(&scene)?;
    println!("settle: {n} frames, {:.0} ms in all, longest {:.1} ms; the swap frame {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0, worst, t.elapsed().as_secs_f64() * 1000.0);

    // How sharp the frames along the zoom were, against the settled picture of the same view.
    tooth::set_gpu(false);
    tooth::set_hold(false);
    tooth::set_slice_ms(0.0);
    for (i, img) in &mids {
        let z = zoom_of(*i);
        let reference = {
            // The CPU's own picture (what every export draws): the card's Vello can lose pictures when too many big ones are on show.
            let scene = build_scene(&doc, 0.0, &opts, &view_at(z));
            render_cpu(&scene, CpuOptions { threads: 8, quality: true })?
        };
        let (e, er) = (edges(img), edges(&reference));
        println!("frame {i:>3} at zoom {z:.2}: mean difference from the settled picture {:.2} of 255, edge detail kept {:.1} %", mean_diff(img, &reference), e / er * 100.0);
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir)?;
            let tag = if card { "card" } else { "today" };
            img.write_png(std::path::Path::new(&format!("{dir}/{tag}-{i}.png")))?;
            reference.write_png(std::path::Path::new(&format!("{dir}/settled-{i}.png")))?;
        }
    }
    Ok(())
}
