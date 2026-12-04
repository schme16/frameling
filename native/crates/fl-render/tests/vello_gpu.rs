//! Vello on the GPU against vello_cpu, drawing the same scene. Skips (and says so) when this machine has no adapter, so run it
//! under xvfb to be sure it ran: `xvfb-run -a cargo test -p fl-render --test vello_gpu -- --nocapture`. `FL_GPU_ADAPTER=llvmpipe`
//! picks the software Vulkan.

use fl_render::golden::{self, Cases, Tolerance};
use fl_render::tolerance::limits_for;
use fl_render::{build_scene, build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};

/// How far the GPU may stray from the CPU picture. Gradients are dithered pictures drawn the same by both now, so what is left is
/// the two engines' own rounding: measured over every drawn golden (`--example gpu-agreement`, on the card and on llvmpipe) the
/// worst pixel is 2 levels of 255 off and the worst mean 0.74, so 3 levels and a mean of 1 leave a little room.
const AGREE: Tolerance = Tolerance { max_channel: 3, max_share: 0.0005 };
const AGREE_MEAN: f64 = 1.0;

/// Colour adjust steepens a level of rounding, and an outline round a turned copy in a symbol is a stamp pattern the half floats place a level apart (the card keeps half floats between effects, the CPU keeps 32-bit floats): up to 4 levels
/// on a few edge pixels. Paper tooth on a layer reads the card's own picture back, whose edge pixels are Vello's and not vello_cpu's, and
/// the tooth turns the see-through of an edge pixel into paint, so those few pixels can differ by a third of the range.
fn agree_for(name: &str) -> Tolerance {
    match name {
        "fx-adjust" | "fx-symbol" => Tolerance { max_channel: 5, max_share: 0.001 },
        "fx-tooth-layer" => Tolerance { max_channel: 90, max_share: 0.003 },
        // Soft puffs: dozens of faint round gradients piled on each other, each rounded to 8 bits by the two engines in its own way, so a
        // level or two a layer adds up to 8 where the puffs overlap most (smoke), and less where they are thin.
        n if n.starts_with("particles-smoke") => Tolerance { max_channel: 10, max_share: 0.08 },
        "particles-showcase-f14" => Tolerance { max_channel: 9, max_share: 0.012 },
        _ => AGREE,
    }
}

#[test]
fn gpu_agrees_with_cpu() {
    let Some(mut gpu) = GpuRenderer::new().expect("open the GPU") else {
        println!("SKIPPED: no GPU adapter on this machine");
        return;
    };
    println!("GPU: {}", gpu.adapter);
    let cases = Cases::load().unwrap();
    let (mut n, mut bad) = (0, Vec::new());
    for c in &cases.cases {
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), c.scale));
        if !scene.unsupported.is_empty() {
            continue;
        }
        let cpu = render_cpu(&scene, CpuOptions::default()).unwrap();
        let img = gpu.render(&scene).unwrap();
        let agree = agree_for(&c.name);
        let r = golden::compare(&cpu, &img, &agree).unwrap();
        n += 1;
        if !r.passes(&agree) || r.mean_diff > AGREE_MEAN {
            let _ = golden::check(&format!("gpu-{}", c.name), &cpu, &img, &agree);
            bad.push(format!("{}: {}", c.name, r.line()));
        }
    }
    println!("{n} cases drawn on the GPU, {} differ from vello_cpu", bad.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The GPU picture is also held to the goldens, by the same limits as the CPU one.
#[test]
fn gpu_matches_the_goldens() {
    let Some(mut gpu) = GpuRenderer::new().expect("open the GPU") else {
        println!("SKIPPED: no GPU adapter on this machine");
        return;
    };
    let cases = Cases::load().unwrap();
    let mut bad = Vec::new();
    for name in ["fill-shape-hole", "stroke-pressure", "linestyle-dash", "gradient-radial", "gradient-diamond", "layer-opacity", "symbol-static", "tween-classic-f2", "camera-all", "repeat-ring", "scale-2-shapes", "tip-chalk", "background-transparent", "pixel-size-3", "pixel-layer-opacity", "pixel-transparent-page", "pixel-size-4-scale-2", "tilemap-f2", "tilemap-pixel-size-2", "blend-add", "blend-linear-dodge", "blend-subtract", "blend-divide", "blend-color-burn", "blend-hue", "blend-opacity-multiply", "blend-clip-to-below", "blend-mask-show", "blend-mask-hide", "folder-nested"] {
        let c = cases.case(name).unwrap();
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), c.scale));
        let img = gpu.render(&scene).unwrap();
        let lim = limits_for(c);
        if let Err((_, why)) = golden::check(&format!("gpu-{name}"), &c.golden().unwrap(), &img, &lim.tol) {
            bad.push(why);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Vello on the GPU draws nothing far from the origin (its transforms are f32), so the builder composes the view in f64 and
/// the GPU only sees view-sized numbers. Art a million pixels away, viewed there, must draw the same as art at the origin.
#[test]
fn art_far_from_the_origin_still_draws() {
    let cases = Cases::load().unwrap();
    let c = cases.case("fill-shape").unwrap();
    let doc = c.load_doc(&cases).unwrap().doc;
    let far = 1.0e6;
    let mut moved = doc.clone();
    fn shift(v: &mut serde_json::Value, d: f64) {
        match v {
            serde_json::Value::Object(m) => {
                if m.get("x").is_some_and(|x| x.is_number()) && m.get("y").is_some_and(|y| y.is_number()) {
                    for k in ["x", "y"] {
                        let n = m[k].as_f64().unwrap() + d;
                        m.insert(k.to_string(), serde_json::json!(n));
                    }
                }
                for x in m.values_mut() {
                    shift(x, d);
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|x| shift(x, d)),
            _ => {}
        }
    }
    shift(&mut moved["drawings"], far);
    let opts = RenderOptions { background: false, ..Default::default() };
    let near = build_scene(&doc, 0.0, &opts, &View::export(96.0, 96.0, 1.0));
    let mut view = View::export(96.0, 96.0, 1.0);
    view.transform[4] = -far;
    view.transform[5] = -far;
    let away = build_scene(&moved, 0.0, &opts, &view);
    assert!(away.fills() > 0 && near.fills() == away.fills(), "{} fills near, {} far", near.fills(), away.fills());
    let want = render_cpu(&near, CpuOptions::default()).unwrap();
    let t = Tolerance { max_channel: 8, max_share: 0.0 };
    let cpu = render_cpu(&away, CpuOptions::default()).unwrap();
    assert!(golden::compare(&want, &cpu, &t).unwrap().passes(&t), "vello_cpu far from the origin");
    if let Some(mut gpu) = GpuRenderer::new().unwrap() {
        let img = gpu.render(&away).unwrap();
        let r = golden::compare(&want, &img, &t).unwrap();
        assert!(r.passes(&t) && r.mean_diff < 0.1, "GPU far from the origin: {}", r.line());
        // And it really drew something.
        assert!(img.rgba.chunks_exact(4).any(|p| p[3] > 0));
    } else {
        println!("SKIPPED the GPU half: no adapter");
    }
}

/// A picture the builder keeps from frame to frame (a dithered gradient) must still draw after a frame with no pictures in it, and
/// a scene with a pass-blended layer must draw the same the second time as the first: Vello's image atlas has to survive both.
#[test]
fn kept_pictures_and_passes_draw_the_same_every_frame() {
    let Some(mut gpu) = GpuRenderer::new().expect("open the GPU") else {
        println!("SKIPPED: no GPU adapter on this machine");
        return;
    };
    let cases = Cases::load().unwrap();
    let scene_of = |name: &str| {
        let c = cases.case(name).unwrap();
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &RenderOptions::default(), &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), c.scale))
    };
    let (with_pictures, plain, with_pass) = (scene_of("gradient-linear"), scene_of("fill-shape"), scene_of("blend-linear-dodge"));
    let first = gpu.render(&with_pictures).unwrap();
    gpu.render(&plain).unwrap();
    let again = gpu.render(&with_pictures).unwrap();
    assert_eq!(first.rgba, again.rgba, "a kept picture came out different after a scene with none");
    let a = gpu.render(&with_pass).unwrap();
    gpu.render(&plain).unwrap();
    let b = gpu.render(&with_pass).unwrap();
    assert_eq!(a.rgba, b.rgba, "a pass-blended scene came out different the second time");
}
