//! Pixel layers and tilemaps drawn as images: the part of a bitmap in view is all that is cut out, the big-map path (blocks of tiles,
//! each a bitmap) draws what the one-bitmap path does and is kept from frame to frame, and a zoomed-in window shows the same hard
//! blocks a big export does.

use fl_render::golden::{self, Cases, Image, Tolerance};
use fl_render::pixels;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, Op, RenderOptions, Scene, View};
use kurbo::Affine;
use std::sync::Arc;

const EXACT: Tolerance = Tolerance { max_channel: 0, max_share: 0.0 };

fn crop(img: &Image, x: u32, y: u32, w: u32, h: u32) -> Image {
    let mut out = Vec::new();
    for row in y..y + h {
        let s = ((row * img.width + x) * 4) as usize;
        out.extend_from_slice(&img.rgba[s..s + w as usize * 4]);
    }
    Image::new(w, h, out).unwrap()
}

#[test]
fn a_window_zoomed_in_shows_the_same_blocks_as_a_big_export() {
    let cases = Cases::load().unwrap();
    for name in ["pixel-size-3", "tilemap-f0", "tilemap-pixel-size-2"] {
        let c = cases.case(name).unwrap();
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        let opts = RenderOptions { background: false, ..Default::default() };
        let (w, h) = (doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap());
        // Not 7.5: pixel middles would land exactly on a block edge, and which block gets the tie depends on rounding.
        let k = 7.3;
        let big = render_cpu(&build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &View::export(w, h, k)), CpuOptions::default()).unwrap();
        let (px, py) = (61.0, 37.0);
        let view = View { width: 80, height: 60, transform: [k, 0.0, 0.0, k, -px, -py] };
        let scene = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &view);
        for op in &scene.ops {
            if let Op::Image { image, .. } = op {
                // The window shows about 10 x 8 tile pixels; whole slots (8 px) round that up, so at most 3 x 2 of them.
                assert!(image.width <= 24 && image.height <= 16, "{name}: kept {}x{} of a bitmap the window shows a sliver of", image.width, image.height);
            }
        }
        let small = render_cpu(&scene, CpuOptions::default()).unwrap();
        let want = crop(&big, px as u32, py as u32, 80, 60);
        let r = golden::compare(&want, &small, &EXACT).unwrap();
        assert!(r.passes(&EXACT), "{name}: {}", r.line());
    }
}

#[test]
fn a_big_map_drawn_a_tile_at_a_time_is_the_same_picture() {
    let cases = Cases::load().unwrap();
    for name in ["tilemap-f0", "tilemap-f2", "tilemap-pixel-size-2"] {
        let c = cases.case(name).unwrap();
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        let (w, h) = (doc["width"].as_u64().unwrap() as u32, doc["height"].as_u64().unwrap() as u32);
        let layer = doc["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "tilemap").unwrap();
        let ps = layer["pixelSize"].as_f64().unwrap();
        let id = layer["cels"][0]["drawingId"].as_str().unwrap();
        let d = &doc["drawings"][id];
        let draw = |max: u64| {
            let ops: Vec<Op> = pixels::tilemap_with(doc, &loaded.blobs, d, c.frame as f64, ps, &Affine::IDENTITY, (w as f64, h as f64), max, None).into_iter().map(|(image, transform)| Op::Image { image, transform, smooth: false }).collect();
            render_cpu(&Scene { width: w, height: h, ops, ..Default::default() }, CpuOptions::default()).unwrap()
        };
        let (one, many) = (draw(u64::MAX), draw(0));
        let r = golden::compare(&one, &many, &EXACT).unwrap();
        assert!(r.passes(&EXACT), "{name}: {}", r.line());
        assert!(one.rgba.iter().any(|b| *b != 0), "{name} drew nothing");
    }
}

#[test]
fn flags_turn_a_tile_as_the_canvas_does() {
    // Diagonal mirror first, then left-right, then top-bottom.
    assert_eq!(pixels::flag_matrix(0), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(pixels::flag_matrix(0x2000_0000), [0.0, 1.0, 1.0, 0.0]);
    assert_eq!(pixels::flag_matrix(0x8000_0000 | 0x2000_0000), [0.0, 1.0, -1.0, 0.0]);
    assert_eq!(pixels::flag_matrix(0x4000_0000 | 0x2000_0000), [0.0, -1.0, 1.0, 0.0]);
    assert_eq!(pixels::flag_matrix(0xE000_0000), [0.0, -1.0, -1.0, 0.0]);
}

#[test]
fn a_map_too_big_for_one_bitmap_is_laid_in_blocks_that_are_found_again() {
    let cases = Cases::load().unwrap();
    let c = cases.case("tilemap-f0").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let doc = &loaded.doc;
    let (w, h) = (doc["width"].as_u64().unwrap() as f64, doc["height"].as_u64().unwrap() as f64);
    let layer = doc["layers"].as_array().unwrap().iter().find(|l| l["kind"] == "tilemap").unwrap();
    let ps = layer["pixelSize"].as_f64().unwrap();
    let d = &doc["drawings"][layer["cels"][0]["drawingId"].as_str().unwrap()];
    // Not room for all of the map in a bitmap, so it comes in blocks.
    let max = (w * h / ps / ps * 0.75) as u64;
    let lay = || {
        fl_render::cache::frame(|reader| {
            let mut fresh = fl_render::cache::Fresh::default();
            let out = pixels::tilemap_with(doc, &loaded.blobs, d, c.frame as f64, ps, &Affine::IDENTITY, (w, h), max, Some((reader, &mut fresh)));
            (out, fresh)
        })
    };
    let first = lay();
    assert!(first.len() > 1 && first.len() < 64, "a few blocks, not a bitmap a tile: {}", first.len());
    let again = lay();
    assert_eq!(again.len(), first.len());
    assert!(first.iter().zip(&again).all(|(a, b)| Arc::ptr_eq(&a.0, &b.0)), "the second time every block comes from the cache");
}
