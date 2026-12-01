//! Effects seen from outside: what the builder wraps in a group, how the animation and the cheap paths come out, and the blur that
//! halves a wide one against a plain gaussian.

use fl_render::fx::cpu::{self, Img};
use fl_render::fx::{Chain, Frame, Step};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, Op, RenderOptions, View};
use serde_json::{json, Value};

fn rect(id: &str, x: f64, y: f64, w: f64, h: f64, c: &str) -> Value {
    json!({ "id": id, "type": "path", "paths": [{ "closed": true, "points": [{"x":x,"y":y},{"x":x+w,"y":y},{"x":x+w,"y":y+h},{"x":x,"y":y+h}] }], "fill": c, "stroke": null, "opacity": 1 })
}

fn layer(id: &str, drawing: &str, extra: Value) -> Value {
    let mut l = json!({ "id": id, "name": id, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": format!("c{id}"), "start": 0, "length": 32, "drawingId": drawing }] });
    for (k, v) in extra.as_object().unwrap() {
        l[k] = v.clone();
    }
    l
}

fn doc(layers: Vec<Value>, drawings: Value, extra: Value) -> Value {
    let mut d = json!({ "format": "frameling", "version": 5, "id": "x", "name": "x", "width": 64, "height": 48, "fps": 12, "length": 32, "background": "#ffffff", "clips": [], "markers": [], "swatches": [], "layers": layers, "drawings": drawings });
    for (k, v) in extra.as_object().unwrap() {
        d[k] = v.clone();
    }
    d
}

fn scene_at(d: &Value, frame: f64) -> fl_render::Scene {
    build_scene_blobs(d, &fl_format::load::Blobs::new(), frame, &RenderOptions::default(), &View::export(64.0, 48.0, 1.0))
}

fn fx_ops(s: &fl_render::Scene) -> Vec<&Chain> {
    s.ops.iter().filter_map(|o| if let Op::PushFx { chain } = o { Some(&**chain) } else { None }).collect()
}

fn blur_doc(effects: Value) -> Value {
    doc(vec![layer("a", "d", json!({ "effects": effects }))], json!({ "d": { "id": "d", "kind": "vector", "shapes": [rect("r", 20.0, 14.0, 24.0, 20.0, "#3e63dd")] } }), json!({}))
}

#[test]
fn a_layer_with_effects_is_a_group_and_a_plain_one_is_not() {
    let s = scene_at(&blur_doc(json!([{ "id": "e", "kind": "blur", "on": true, "values": { "radius": 3 } }])), 0.0);
    assert!(s.unsupported.is_empty(), "{:?}", s.unsupported);
    assert_eq!(fx_ops(&s).len(), 1);
    assert!(matches!(fx_ops(&s)[0].steps[0], Step::Blur { sigma } if sigma == 3.0));
    // Off, nothing to do (a 0 px blur) and an unknown kind all leave the plain, cheap path.
    for e in [json!([{ "id": "e", "kind": "blur", "on": false, "values": { "radius": 3 } }]), json!([{ "id": "e", "kind": "blur", "values": { "radius": 0 } }]), json!([{ "id": "e", "kind": "nonsense" }])] {
        assert!(fx_ops(&scene_at(&blur_doc(e), 0.0)).is_empty());
    }
}

#[test]
fn animated_values_follow_the_frame_and_shapes_ignore_their_keys() {
    let keys = json!([{ "frame": 0, "values": { "radius": 0 } }, { "frame": 8, "values": { "radius": 16 } }]);
    let d = blur_doc(json!([{ "id": "e", "kind": "blur", "values": { "radius": 2 }, "keys": keys }]));
    let sigma = |f: f64| match &fx_ops(&scene_at(&d, f))[..] {
        [c] => match c.steps[0] {
            Step::Blur { sigma } => sigma,
            _ => panic!(),
        },
        [] => 0.0,
        _ => panic!(),
    };
    assert_eq!((sigma(0.0), sigma(4.0), sigma(8.0), sigma(20.0)), (0.0, 8.0, 16.0, 16.0));
    // The same effect on a shape: its keys are ignored, the saved 2 px is what is drawn at every frame.
    let mut shape = rect("r", 20.0, 14.0, 24.0, 20.0, "#3e63dd");
    shape["effects"] = json!([{ "id": "e", "kind": "blur", "values": { "radius": 2 }, "keys": keys }]);
    let d = doc(vec![layer("a", "d", json!({}))], json!({ "d": { "id": "d", "kind": "vector", "shapes": [shape] } }), json!({}));
    for f in [0.0, 4.0, 8.0] {
        let s = scene_at(&d, f);
        assert_eq!(fx_ops(&s).len(), 1, "frame {f}: {:?}", s.ops.len());
        assert!(matches!(fx_ops(&s)[0].steps[0], Step::Blur { sigma } if sigma == 2.0), "frame {f}");
    }
}

#[test]
fn settings_are_in_view_pixels_and_the_stage_is_where_it_sits() {
    let d = blur_doc(json!([{ "id": "e", "kind": "pixelate", "values": { "size": 10 } }, { "id": "f", "kind": "vignette", "values": { "amount": 50 } }]));
    let s = build_scene_blobs(&d, &fl_format::load::Blobs::new(), 0.0, &RenderOptions::default(), &View { width: 200, height: 100, transform: [2.0, 0.0, 0.0, 2.0, 30.0, 10.0] });
    let c = fx_ops(&s)[0];
    // 10 px squares at scale 2 are 20, starting at the stage corner (30, 10): the first whole square is at 30 - 40 = -10 and 10 - 20 = -10.
    assert!(matches!(c.steps[0], Step::Pixelate { cell, ox, oy } if cell == 20.0 && ox == -10.0 && oy == -10.0), "{:?}", c.steps[0]);
    // The dark corners are measured from the stage's middle: (30 + 64, 10 + 48).
    let Step::Kernel(k) = &c.steps[1] else { panic!() };
    assert_eq!(k.a[..2], [94.0, 58.0]);
}

#[test]
fn a_blurred_layer_blurs_and_the_others_stay_sharp() {
    let d = doc(
        vec![layer("a", "d", json!({})), layer("b", "e", json!({ "effects": [{ "id": "e", "kind": "blur", "values": { "radius": 4 } }] }))],
        json!({ "d": { "id": "d", "kind": "vector", "shapes": [rect("r", 4.0, 4.0, 12.0, 12.0, "#e5484d")] }, "e": { "id": "e", "kind": "vector", "shapes": [rect("q", 30.0, 14.0, 20.0, 20.0, "#3e63dd")] } }),
        json!({}),
    );
    let img = render_cpu(&scene_at(&d, 0.0), CpuOptions::default()).unwrap();
    let px = |x: usize, y: usize| img.rgba[(y * 64 + x) * 4..][..4].to_vec();
    // The red square's edge is still hard: its corner pixel is red, the one beside it white.
    assert_eq!(px(4, 4), vec![229, 72, 77, 255]);
    assert_eq!(px(3, 4), vec![255, 255, 255, 255]);
    // The blue one is soft: its edge is half way, and its middle is blue (a little paler, the soft edge is within reach of it).
    let edge = px(30, 24);
    assert!(edge[0] > 100 && edge[0] < 200, "{edge:?}");
    let mid = px(40, 24);
    assert!(mid[0].abs_diff(62) < 10 && mid[2].abs_diff(221) < 10 && mid[3] == 255, "{mid:?}");
}

#[test]
fn a_wide_blur_done_on_a_halved_picture_is_a_plain_gaussian() {
    let (w, h) = (200usize, 150usize);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let d = (((x as f32 - 90.0).powi(2) + (y as f32 - 70.0).powi(2)).sqrt()) < 40.0 || (x > 150 && y > 110);
            if d {
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&[200, 60, 40, 255]);
            }
        }
    }
    let src = Img::from_straight(&rgba, w, h);
    for sigma in [8.0f32, 20.0, 45.0] {
        // The reference: both passes at full size with taps all the way out (slow, so only here).
        let k = cpu::gauss_taps(sigma);
        let r = (k.len() / 2) as isize;
        let mut mid = Img::new(w, h);
        let mut want = Img::new(w, h);
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let mut a = 0.0;
                    for i in -r..=r {
                        let xx = x as isize + i;
                        if xx >= 0 && (xx as usize) < w {
                            a += src.px[(y * w + xx as usize) * 4 + c] * k[(i + r) as usize];
                        }
                    }
                    mid.px[(y * w + x) * 4 + c] = a;
                }
            }
        }
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let mut a = 0.0;
                    for j in -r..=r {
                        let yy = y as isize + j;
                        if yy >= 0 && (yy as usize) < h {
                            a += mid.px[(yy as usize * w + x) * 4 + c] * k[(j + r) as usize];
                        }
                    }
                    want.px[(y * w + x) * 4 + c] = a;
                }
            }
        }
        let got = cpu::blur_in(&src, sigma, (0, 0, w, h));
        let worst = got.px.iter().zip(&want.px).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);

        // Under a level and a half of 255, at every size of blur.
        assert!(worst * 255.0 < 1.5, "sigma {sigma}: {}", worst * 255.0);
    }
}

#[test]
fn a_blur_only_works_on_the_part_that_can_change() {
    // A small shape in a big picture: the result is the same as blurring all of it.
    let (w, h) = (300usize, 200usize);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 90..110 {
        for x in 140..170 {
            rgba[(y * w + x) * 4..][..4].copy_from_slice(&[10, 200, 90, 255]);
        }
    }
    let chain = Chain::new(&fl_doc::effects::active_effects(&[json!({ "id": "e", "kind": "blur", "values": { "radius": 9 } })], 0.0, true), &Frame { scale: 1.0, origin: (0.0, 0.0), stage: (w as f64, h as f64), lin: None }).unwrap();
    let part = cpu::apply(&chain, &rgba, w, h);
    let src = Img::from_straight(&rgba, w, h);
    let all = cpu::blur_in(&src, 9.0, (0, 0, w, h)).to_straight();
    let worst = part.iter().zip(&all).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
    assert!(worst <= 1, "{worst}");
}

#[test]
fn effects_on_a_mask_layer_soften_the_cut() {
    let d = doc(
        vec![layer("a", "d", json!({})), layer("m", "e", json!({ "mask": "show", "effects": [{ "id": "e", "kind": "blur", "values": { "radius": 5 } }] }))],
        json!({ "d": { "id": "d", "kind": "vector", "shapes": [rect("r", 0.0, 0.0, 64.0, 48.0, "#3e63dd")] }, "e": { "id": "e", "kind": "vector", "shapes": [rect("q", 16.0, 12.0, 32.0, 24.0, "#000000")] } }),
        json!({}),
    );
    let s = scene_at(&d, 0.0);
    assert!(s.unsupported.is_empty(), "{:?}", s.unsupported);
    assert_eq!(fx_ops(&s).len(), 1);
    let img = render_cpu(&s, CpuOptions::default()).unwrap();
    let px = |x: usize, y: usize| img.rgba[(y * 64 + x) * 4..][..4].to_vec();
    let mid = px(32, 24);
    assert!(mid[0].abs_diff(62) < 10 && mid[3] == 255, "{mid:?}");
    // At the mask's edge the blue is half there: a soft cut, not a hard one.
    let edge = px(16, 24);
    assert!(edge[0] > 120 && edge[0] < 240, "{edge:?}");
}



// ---------------------------------------------------------------- effects inside a symbol that is stretched, leaned or turned

/// A symbol whose one layer is a rectangle with `effects`, copied once with `transform` into a 160 x 120 stage.
fn symbol_doc(effects: Value, transform: Value) -> Value {
    let sym_layer = layer("face", "sd", json!({ "effects": effects }));
    let mut d = doc(vec![layer("insts", "id", json!({}))], json!({
        "sd": { "id": "sd", "kind": "vector", "shapes": [rect("r", -10.0, -8.0, 20.0, 16.0, "#3e63dd")] },
        "id": { "id": "id", "kind": "vector", "shapes": [{ "id": "i1", "type": "instance", "symbolId": "sym", "transform": transform, "opacity": 1, "play": "loop", "firstFrame": 0 }] }
    }), json!({ "width": 160, "height": 120 }));
    d["symbols"] = json!({ "sym": { "id": "sym", "name": "Box", "layers": [sym_layer], "length": 4, "origin": { "x": 0, "y": 0 } } });
    d
}

fn render_symbol(effects: Value, transform: Value) -> fl_render::golden::Image {
    let d = symbol_doc(effects, transform);
    let scene = build_scene_blobs(&d, &fl_format::load::Blobs::new(), 0.0, &RenderOptions::default(), &View::export(160.0, 120.0, 1.0));
    render_cpu(&scene, CpuOptions::default()).unwrap()
}

/// How many pixels the picture takes to go from nearly clear to nearly solid along one line of it, the middle row or column.
fn edge_width(img: &fl_render::golden::Image, horizontal: bool) -> f64 {
    let (w, h) = (img.width as usize, img.height as usize);
    // The box is blue on a white stage: how far the red channel has fallen from 255 to the box's own (0x3e).
    let at = |x: usize, y: usize| (255.0 - img.rgba[(y * w + x) * 4] as f64) / (255.0 - 62.0);
    let line: Vec<f64> = if horizontal { (0..w).map(|x| at(x, h / 2)).collect() } else { (0..h).map(|y| at(w / 2, y)).collect() };
    let first_solid = line.iter().position(|v| *v > 0.9).unwrap_or(0);
    let first_hint = line.iter().position(|v| *v > 0.1).unwrap_or(0);
    (first_solid as f64 - first_hint as f64).abs()
}

#[test]
fn a_blur_in_a_stretched_copy_is_stretched_with_it() {
    let blur = json!([{ "id": "e", "kind": "blur", "values": { "radius": 2 } }]);
    let even = render_symbol(blur.clone(), json!({ "x": 80, "y": 60, "scaleX": 2, "scaleY": 2, "rotation": 0, "skew": 0 }));
    let (ex, ey) = (edge_width(&even, true), edge_width(&even, false));
    assert!((ex - ey).abs() <= 1.5, "evenly grown: a round blur ({ex} wide, {ey} tall)");
    let wide = render_symbol(blur, json!({ "x": 80, "y": 60, "scaleX": 3, "scaleY": 1, "rotation": 0, "skew": 0 }));
    let (wx, wy) = (edge_width(&wide, true), edge_width(&wide, false));
    assert!(wx > wy * 2.0, "stretched three times across: the soft edge is stretched too ({wx} across, {wy} down)");
}

#[test]
fn a_pixelate_grid_turns_with_a_turned_copy() {
    let pix = json!([{ "id": "e", "kind": "pixelate", "values": { "size": 4 } }]);
    let plain = render_symbol(pix.clone(), json!({ "x": 80, "y": 60, "scaleX": 2, "scaleY": 2, "rotation": 0, "skew": 0 }));
    let turned = render_symbol(pix, json!({ "x": 80, "y": 60, "scaleX": 2, "scaleY": 2, "rotation": 30, "skew": 0 }));
    // Unturned, the blocks are square to the stage, so most rows are the same as the one above them. Turned with the copy, the blocks are
    // turned, so a row is nearly always different from the one above it.
    let same_as_above = |img: &fl_render::golden::Image| {
        let (w, h) = (img.width as usize, img.height as usize);
        let row = |y: usize| &img.rgba[y * w * 4..(y + 1) * w * 4];
        let busy: Vec<usize> = (1..h).filter(|y| row(*y).chunks(4).any(|p| (255 - p[0] as i32) > 100)).collect();
        busy.iter().filter(|y| row(**y) == row(**y - 1)).count() as f64 / busy.len().max(1) as f64
    };
    let (flat, tilted) = (same_as_above(&plain), same_as_above(&turned));
    assert!(flat > 0.6, "square to the stage: {flat}");
    assert!(tilted < 0.35, "turned with the copy: {tilted}");
}

/// A chain run on just the part of the picture that has ink (`apply`) comes out as the same bytes as the chain run on the whole
/// picture a step at a time: the ink in the middle, at a corner, touching the edges, and none.
#[test]
fn a_chain_on_the_inked_part_is_the_chain_on_the_whole_picture() {
    use fl_render::fx::{KernelKind, KernelParams};
    let (w, h) = (130usize, 97usize);
    let kern = |kind, a, b, c| Step::Kernel(KernelParams { kind, a, b, c, i: 3, n: 5 });
    let chains = vec![
        vec![Step::Blur { sigma: 20.0 }, Step::Glow { sigma: 7.0, rgba: [1.0, 0.5, 0.2, 0.8], strength: 1.5 }, Step::Shadow { sigma: 3.3, dx: 2.3, dy: -1.7, rgba: [0.0, 0.0, 0.0, 0.6] }, Step::Adjust { hue: 40.0, saturation: 1.2, brightness: 1.1, contrast: 0.9 }],
        vec![Step::Outline { offsets: vec![[2.0, 0.0], [0.0, 2.0], [-1.4, -1.4], [1.4, 1.4]], rgba: [1.0, 0.0, 0.0, 1.0] }, Step::Pixelate { cell: 9.0, ox: -3.0, oy: -4.0 }],
        vec![kern(KernelKind::Wave, [3.0, 0.2, 1.0, 0.5], [1.0, 0.0, 0.0, 1.0], [10.0, 10.0]), kern(KernelKind::Fringe, [2.5, 1.0, 0.0, 0.0], [0.0; 4], [0.0; 2]), kern(KernelKind::MotionBlur, [1.0, 0.5, -6.0, 6.0], [0.0; 4], [0.0; 2])],
        vec![kern(KernelKind::Vignette, [65.0, 48.0, 70.0, 50.0], [0.0, 0.0, 0.0, 0.5], [0.3, 1.0]), kern(KernelKind::Grain, [0.1, 2.0, 0.0, 0.0], [0.5, 0.0, 0.0, 0.0], [0.0; 2]), Step::Blur { sigma: 1.0 }],
    ];
    let boxes: [Option<(usize, usize, usize, usize)>; 5] = [Some((40, 30, 80, 60)), Some((0, 0, 20, 15)), Some((100, 80, 130, 97)), Some((0, 0, 130, 97)), None];
    for ink in boxes {
        let mut rgba = vec![0u8; w * h * 4];
        if let Some((x0, y0, x1, y1)) = ink {
            for y in y0..y1 {
                for x in x0..x1 {
                    let o = (y * w + x) * 4;
                    rgba[o..o + 4].copy_from_slice(&[(x * 3) as u8, (y * 5) as u8, 90, 60 + ((x + y) % 190) as u8]);
                }
            }
        }
        for steps in &chains {
            let chain = Chain { steps: steps.clone() };
            let mut whole = Img::from_straight(&rgba, w, h);
            for st in steps {
                whole = cpu::run_step(st, &whole);
            }
            assert_eq!(cpu::apply(&chain, &rgba, w, h), whole.to_straight(), "ink {ink:?}");
        }
    }
}
