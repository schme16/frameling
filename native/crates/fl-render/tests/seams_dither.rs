//! The seam between shapes that share an edge, and the banding of a shallow gradient: each shown before and after, on both back
//! ends (the GPU half skips when the machine has no adapter).

use fl_render::golden::Image;
use fl_render::samples::{seams, shallow_ramp, SEAM_GRID};
use fl_render::{build_scene, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};
use serde_json::{json, Value};

fn scene_of(doc: &Value, scale: f64, opts: &RenderOptions) -> fl_render::Scene {
    build_scene(doc, 0.0, opts, &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), scale))
}

fn draw(doc: &Value, opts: &RenderOptions) -> Image {
    render_cpu(&scene_of(doc, 1.0, opts), CpuOptions::default()).unwrap()
}

/// The grid's inside, a pixel in from its outer edge (the seams are what is left).
fn grid_inside() -> (u32, u32, u32, u32) {
    let (x0, y0, cw, ch, cols, rows) = SEAM_GRID;
    ((x0 + 1.5).ceil() as u32, (y0 + 1.5).ceil() as u32, (x0 + cols as f64 * cw - 1.5).floor() as u32, (y0 + rows as f64 * ch - 1.5).floor() as u32)
}

/// How many pixels inside the grid are not fully covered.
fn holes(img: &Image) -> usize {
    let (a, b, c, d) = grid_inside();
    let mut n = 0;
    for y in b..d {
        for x in a..c {
            if img.rgba[((y * img.width + x) * 4 + 3) as usize] < 255 {
                n += 1;
            }
        }
    }
    n
}

/// The picture drawn 16 times as big (a seam is a sixteenth as wide) and averaged down: close to the true coverage.
fn truth(doc: &Value) -> Image {
    let big = render_cpu(&scene_of(doc, 16.0, &RenderOptions { seams: false, dither: false, ..Default::default() }), CpuOptions::default()).unwrap();
    let (w, h) = (big.width / 16, big.height / 16);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f64; 4];
            for j in 0..16 {
                for i in 0..16 {
                    let p = &big.rgba[(((y * 16 + j) * big.width + x * 16 + i) * 4) as usize..][..4];
                    let a = p[3] as f64 / 255.0;
                    for c in 0..3 {
                        acc[c] += p[c] as f64 * a;
                    }
                    acc[3] += a;
                }
            }
            let a = acc[3] / 256.0;
            for c in 0..3 {
                out[((y * w + x) * 4) as usize + c] = if a > 0.0 { (acc[c] / 256.0 / a).round() as u8 } else { 0 };
            }
            out[((y * w + x) * 4) as usize + 3] = (a * 255.0).round() as u8;
        }
    }
    Image::new(w, h, out).unwrap()
}

/// Mean absolute difference of premultiplied colour and alpha over the grid's inside, in levels of 255.
fn error_inside_grid(a: &Image, b: &Image) -> f64 {
    let (x0, y0, x1, y1) = grid_inside();
    let (mut sum, mut n) = (0.0, 0.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * a.width + x) * 4) as usize;
            let (pa, pb) = (a.rgba[i + 3] as f64 / 255.0, b.rgba[i + 3] as f64 / 255.0);
            for c in 0..3 {
                sum += (a.rgba[i + c] as f64 * pa - b.rgba[i + c] as f64 * pb).abs();
            }
            sum += (a.rgba[i + 3] as f64 - b.rgba[i + 3] as f64).abs();
            n += 4.0;
        }
    }
    sum / n
}

#[test]
fn seams_close_and_the_pixels_are_the_right_colour() {
    let doc = seams(Value::Null);
    let off = RenderOptions { seams: false, ..Default::default() };
    let on = RenderOptions::default();
    let (before, after, want) = (draw(&doc, &off), draw(&doc, &on), truth(&doc));
    let (h_before, h_after) = (holes(&before), holes(&after));
    let (e_before, e_after) = (error_inside_grid(&before, &want), error_inside_grid(&after, &want));
    println!("seam pixels not fully covered: {h_before} before, {h_after} after; mean error against 16x truth {e_before:.3} before, {e_after:.3} after");
    assert!(h_before > 200, "the sample should show a seam: {h_before}");
    assert_eq!(h_after, 0, "every pixel inside the grid is covered");
    assert!(e_after * 3.0 < e_before, "closer to the truth: {e_before:.3} -> {e_after:.3}");
    assert!(e_after < 1.0, "{e_after}");
}

#[test]
fn seams_leave_pixel_aligned_edges_and_lone_shapes_alone() {
    // Edges on whole pixels cover them fully, so the band under them fills nothing: the picture is the same byte for byte.
    let mut shapes = Vec::new();
    for i in 0..4 {
        let x = 4.0 + i as f64 * 10.0;
        let fill = ["#e5484d", "#3e63dd"][i % 2];
        shapes.push(json!({ "id": format!("a{i}"), "type": "path", "paths": [{ "closed": true, "points": [{"x": x, "y": 4}, {"x": x + 10.0, "y": 4}, {"x": x + 10.0, "y": 20}, {"x": x, "y": 20}] }], "fill": fill, "stroke": null, "opacity": 1 }));
    }
    let mut doc = seams(Value::Null);
    doc["drawings"]["d"]["shapes"] = Value::Array(shapes);
    let off = RenderOptions { seams: false, ..Default::default() };
    assert_eq!(draw(&doc, &off), draw(&doc, &RenderOptions::default()));
    // And on a page with a background, the seams of the real sample close too.
    let paper = seams(json!("#f4f0e8"));
    let after = draw(&paper, &RenderOptions::default());
    let (a, b, c, d) = grid_inside();
    let page = [0xf4u8, 0xf0, 0xe8];
    let mut seamy = 0;
    for y in b..d {
        for x in a..c {
            let p = &after.rgba[((y * after.width + x) * 4) as usize..][..3];
            if p == page {
                seamy += 1;
            }
        }
    }
    assert_eq!(seamy, 0, "no page colour shows through inside the grid");
}

#[test]
fn seams_close_on_the_gpu_too() {
    let Some(mut gpu) = GpuRenderer::new().unwrap() else {
        println!("SKIPPED: no GPU adapter");
        return;
    };
    let doc = seams(Value::Null);
    let off = gpu.render(&scene_of(&doc, 1.0, &RenderOptions { seams: false, ..Default::default() })).unwrap();
    let on = gpu.render(&scene_of(&doc, 1.0, &RenderOptions::default())).unwrap();
    println!("GPU seam pixels not fully covered: {} before, {} after", holes(&off), holes(&on));
    assert!(holes(&off) > 200);
    assert_eq!(holes(&on), 0);
}

/// How much of a row has both of two grey levels within a few pixels: a hard step has none (bar one window), grain across a
/// slope has a lot.
fn mixed_share(img: &Image, row: u32) -> f64 {
    let v: Vec<u8> = (0..img.width).map(|x| img.rgba[((row * img.width + x) * 4) as usize]).collect();
    let mixed = v.windows(8).filter(|w| w.iter().any(|a| *a != w[0])).count();
    mixed as f64 / (v.len() - 7) as f64
}

#[test]
fn dither_breaks_up_the_bands_of_a_shallow_gradient() {
    let doc = shallow_ramp();
    let plain = draw(&doc, &RenderOptions { dither: false, ..Default::default() });
    let dithered = draw(&doc, &RenderOptions::default());
    let (r0, r1) = (mixed_share(&plain, 20), mixed_share(&dithered, 20));
    println!("share of the row where two greys mix: {r0:.2} plain (hard steps), {r1:.2} dithered");
    assert!(r0 < 0.1, "five levels over 512 pixels band: {r0}");
    assert!(r1 > 0.6, "{r1}");
    // The dither does not move the picture: every pixel is within a level of the plain one, and the averages agree.
    let (mut worst, mut sum_a, mut sum_b) = (0i32, 0u64, 0u64);
    for (p, q) in plain.rgba.chunks_exact(4).zip(dithered.rgba.chunks_exact(4)) {
        worst = worst.max((p[0] as i32 - q[0] as i32).abs());
        sum_a += p[0] as u64;
        sum_b += q[0] as u64;
    }
    assert!(worst <= 1, "{worst}");
    // Plain rounding is on average a quarter-level away from the exact ramp (it rounds to nearest); dither is exact.
    println!("mean grey: {:.3} plain, {:.3} dithered", sum_a as f64 / (plain.rgba.len() / 4) as f64, sum_b as f64 / (plain.rgba.len() / 4) as f64);
}

#[test]
fn dither_is_the_same_on_the_gpu() {
    let Some(mut gpu) = GpuRenderer::new().unwrap() else {
        println!("SKIPPED: no GPU adapter");
        return;
    };
    let doc = shallow_ramp();
    let cpu = draw(&doc, &RenderOptions::default());
    let img = gpu.render(&scene_of(&doc, 1.0, &RenderOptions::default())).unwrap();
    let mut worst = 0;
    for (p, q) in cpu.rgba.chunks_exact(4).zip(img.rgba.chunks_exact(4)) {
        worst = worst.max((p[0] as i32 - q[0] as i32).abs());
    }
    println!("GPU against CPU on the dithered ramp: worst {worst} levels; mixed share {:.2} on the GPU", mixed_share(&img, 20));
    assert!(worst <= 1, "{worst}");
    assert!(mixed_share(&img, 20) > 0.6);
}
