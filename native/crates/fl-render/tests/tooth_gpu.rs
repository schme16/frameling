//! The card's chalk lines against the CPU's pictures of the same lines, at views along a zoom: within a mean of 0.6 steps of 255, and
//! under one pixel in 500 more than 8 steps off (they differ at the pixels where the paper's height decides whether there is pigment). Skips (and says so) when this machine
//! has no adapter; `FL_GPU_ADAPTER=llvmpipe` picks the software Vulkan. `TOOTH_DOC=path/doc.json` draws a drawing of your own.

use fl_render::golden::Image;
use fl_render::{build_scene, render_cpu, tooth, CpuOptions, GpuRenderer, RenderOptions, View};
use serde_json::{json, Value};

/// A page of chalk lines of different sticks, widths and pressures, a few over each other.
fn chalk(n: usize) -> Value {
    let mut seed = 7u32;
    let mut r = move || {
        seed = seed.wrapping_add(0x6d2b79f5);
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    };
    let cols = ["#f4efe6", "#e9c46a", "#8ecae6", "#f4a261", "#b5e48c", "#ffb3c1"];
    let media = [(70, 45, 10, 95, 40), (70, 15, 50, 88, 50), (80, 30, 42, 98, 35)];
    let shapes: Vec<Value> = (0..n)
        .map(|i| {
            let (mut x, mut y, mut a) = (r() * 640.0, r() * 400.0, r() * 6.28);
            let mut points = Vec::new();
            for _ in 0..14 {
                points.push(json!({"x": (x * 10.0).round() / 10.0, "y": (y * 10.0).round() / 10.0, "p": ((0.25 + 0.75 * r()) * 100.0).round() / 100.0}));
                a += (r() - 0.5) * 0.9;
                let s = 3.0 + r() * 6.0;
                x = (x + a.cos() * s).clamp(0.0, 640.0);
                y = (y + a.sin() * s).clamp(0.0, 400.0);
            }
            let (press, edge, soft, cover, streak) = media[i % 3];
            json!({
                "id": format!("s{i}"), "type": "stroke", "points": points, "realPressure": true, "color": cols[i % 6], "opacity": 1.0,
                "brush": {"size": (6.0 + r() * 14.0 * 10.0).round() / 10.0, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0.0, "taperEnd": 0.0, "capStart": true, "capEnd": true},
                "effects": [{"id": format!("fx{i}"), "kind": "tooth", "values": {"press": press, "tooth": 100, "edge": edge, "soft": soft, "cover": cover, "streak": streak, "paper": i % 5, "grain": 1, "seed": i % 1000}}],
            })
        })
        .collect();
    json!({
        "format": "frameling", "version": 5, "id": "t", "name": "t", "width": 640.0, "height": 400.0, "fps": 12, "length": 1, "background": "#20242b",
        "layers": [{"id": "l", "name": "l", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]}],
        "drawings": {"d": {"id": "d", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []
    })
}

fn doc() -> Value {
    match std::env::var("TOOTH_DOC") {
        Ok(p) => serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap(),
        Err(_) => chalk(60),
    }
}

fn view(doc: &Value, w: u32, h: u32, z: f64, dx: f64) -> View {
    let (cx, cy) = (doc["width"].as_f64().unwrap() / 2.0, doc["height"].as_f64().unwrap() / 2.0);
    View { width: w, height: h, transform: [z, 0.0, 0.0, z, w as f64 / 2.0 - cx * z + dx, h as f64 / 2.0 - cy * z] }
}

/// The picture as the card draws it, and as the CPU does: (card on the GPU, card's lines through the CPU's pictures, plain CPU).
fn three(gpu: &mut GpuRenderer, d: &Value, v: &View) -> (Image, Image, Image) {
    let o = RenderOptions::default();
    tooth::set_slice_ms(1e-9);
    tooth::set_hold(true);
    tooth::set_gpu(true);
    let card = build_scene(d, 0.0, &o, v);
    tooth::set_gpu(false);
    tooth::set_hold(false);
    tooth::set_slice_ms(0.0);
    let plain = build_scene(d, 0.0, &o, v);
    assert!(card.ops.iter().any(|o| matches!(o, fl_render::Op::Tooth { .. })), "the card was given lines");
    let on_card = gpu.render(&card).unwrap();
    let through_cpu = render_cpu(&card, CpuOptions::default()).unwrap();
    let cpu = render_cpu(&plain, CpuOptions::default()).unwrap();
    if std::env::var("TOOTH_PLAIN_ON_GPU").is_ok() {
        let (m, a, o) = apart(&gpu.render(&plain).unwrap(), &cpu);
        println!("   the CPU pictures drawn by Vello on the card vs CPU: max {m} mean {a:.3} over-8 {o:.5}");
    }
    (on_card, through_cpu, cpu)
}

/// Most channel steps apart, and the mean, over every channel.
fn apart(a: &Image, b: &Image) -> (u8, f64, f64) {
    let (mut max, mut sum, mut over) = (0u8, 0u64, 0u64);
    for (x, y) in a.rgba.iter().zip(&b.rgba) {
        let d = x.abs_diff(*y);
        max = max.max(d);
        sum += d as u64;
        over += (d > 8) as u64;
    }
    (max, sum as f64 / a.rgba.len() as f64, over as f64 / a.rgba.len() as f64)
}

#[test]
fn the_card_draws_the_cpus_picture_along_a_zoom() {
    let Some(mut gpu) = GpuRenderer::new().expect("open the GPU") else {
        println!("SKIPPED: no GPU adapter on this machine");
        return;
    };
    println!("GPU: {}", gpu.adapter);
    let d = doc();
    for (z, dx) in [(0.45, 0.0), (1.0, 0.0), (1.0, 33.4), (1.73, 0.0), (2.8, 0.0), (3.0, 0.0), (3.0, -120.3), (6.0, 15.0)] {
        let (w, h) = std::env::var("TOOTH_SIZE").ok().and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((960, 540));
        let v = view(&d, w, h, z, dx);
        let (card, through, cpu) = three(&mut gpu, &d, &v);
        let (m1, a1, o1) = apart(&through, &cpu);
        let (m2, a2, o2) = apart(&card, &cpu);
        println!("zoom {z:<4} pan {dx:>6}: fallback vs CPU max {m1} mean {a1:.3} over-8 {o1:.5} | card vs CPU max {m2} mean {a2:.3} over-8 {o2:.5} | {:?}", gpu.tooth_sent());
        assert_eq!(m1, 0, "zoom {z}: the CPU's picture of a card line is the plain frame's picture");
        assert!(a2 < 0.6 && o2 < 0.002, "zoom {z}: the card's lines are not the CPU's ({m2} at most, {a2:.3} on average)");
    }
}
