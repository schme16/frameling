//! The canvas-wide greyscale filter (the Go greyscale dare): colour goes, lightness stays, and clear pixels stay clear.

use fl_render::scene::{Op, Paint};
use fl_render::{render_cpu, CpuOptions, Scene};
use kurbo::{Rect, Shape};
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::Fill;

fn fill(x0: f64, c: [f32; 4]) -> Op {
    Op::Fill { path: Rect::new(x0, 0.0, x0 + 10.0, 20.0).to_path(0.1).into(), rule: Fill::NonZero, paint: Paint::Solid(AlphaColor::<Srgb>::new(c)) }
}

#[test]
fn greyscale_drains_colour_keeps_lightness_and_leaves_clear_pixels_clear() {
    let mut scene = Scene { width: 40, height: 20, ..Default::default() };
    // Red, green, blue, and a gap with nothing in it.
    scene.ops = vec![fill(0.0, [1.0, 0.0, 0.0, 1.0]), fill(10.0, [0.0, 1.0, 0.0, 1.0]), fill(20.0, [0.0, 0.0, 1.0, 1.0])];
    let plain = render_cpu(&scene, CpuOptions::default()).unwrap();
    fl_render::filter::greyscale(&mut scene);
    let grey = render_cpu(&scene, CpuOptions::default()).unwrap();
    let px = |img: &fl_render::golden::Image, x: usize| -> [u8; 4] { img.rgba[(10 * img.width as usize + x) * 4..][..4].try_into().unwrap() };
    for (x, want) in [(5, 0.30), (15, 0.59), (25, 0.11)] {
        let p = px(&grey, x);
        assert!(p[0] == p[1] && p[1] == p[2], "x={x}: {p:?} still has colour (it was {:?})", px(&plain, x));
        assert!((p[0] as f32 / 255.0 - want).abs() < 0.03, "x={x}: lightness {} where {want} was wanted", p[0]);
        assert_eq!(p[3], 255);
    }
    assert_eq!(px(&grey, 35), px(&plain, 35), "a pixel with nothing in it stays as it was");
}
