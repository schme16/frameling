//! A fine paper (`fine`): each pixel reads a 2 by 2 patch of a paper twice as fine and averages, so very fine grit is soft grey, not dither.
//! The same checks as `test/dab/grain-fine.test.ts`.

use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use fl_dab::texture::{clean_grain, grain_tile, tile_side};
use serde_json::{Value, json};

fn grain(fine: bool) -> Value {
    let mut g = json!({"paper": "fine", "depth": 0.8, "scale": 0.25, "smooth": true, "moving": false, "hold": 0.1});
    if fine {
        g["fine"] = json!(true);
    }
    g
}

fn draw(fine: bool) -> Vec<u8> {
    let (w, h) = (120usize, 40usize);
    let brush = DabBrush::clean(&json!({"tip": "round", "size": 20, "hardness": 0.3, "flow": 0.4, "spacing": 0.05, "aliased": false, "grain": grain(fine)}));
    let (size, flow) = (brush.size, brush.flow);
    let mut p = DabParams::new(brush, [20, 20, 20, 255], EdgeMode::Smooth);
    p.seed = Some(2.0);
    let mut s = DabStroke::new(BufferSurface::new(vec![0; w * h * 4], w, h), p);
    let mut x = 12.0;
    while x <= 108.0 {
        s.move_to(Pt { x, y: 20.0 }, size, flow, &Sense { pressure: Some(1.0), ..Sense::default() });
        x += 2.0;
    }
    s.finish();
    s.surface().pixels.clone()
}

/// How much a pixel differs from its neighbour along the row over the painted part: dither is high, soft grey low.
fn speckle(px: &[u8]) -> f64 {
    let w = 120;
    let (mut sum, mut n) = (0.0, 0.0);
    for y in 12..28 {
        for x in 20..100 {
            let (a, b) = (px[(y * w + x) * 4 + 3] as f64, px[(y * w + x + 1) * 4 + 3] as f64);
            if a > 0.0 || b > 0.0 {
                sum += (a - b).abs();
                n += 1.0;
            }
        }
    }
    sum / f64::max(1.0, n)
}

#[test]
fn fine_is_kept_only_on_a_smooth_paper() {
    assert!(clean_grain(Some(&grain(true))).unwrap().fine);
    assert!(!clean_grain(Some(&grain(false))).unwrap().fine);
    let blocks = json!({"paper": "fine", "depth": 0.8, "scale": 1, "moving": false, "fine": true});
    assert!(!clean_grain(Some(&blocks)).unwrap().fine);
}

#[test]
fn the_tile_is_built_at_twice_the_scale() {
    let a = grain_tile(&clean_grain(Some(&grain(false))).unwrap(), None, false);
    let b = grain_tile(&clean_grain(Some(&grain(true))).unwrap(), None, false);
    assert_eq!(tile_side(&b), 2 * tile_side(&a));
}

#[test]
fn it_draws_soft_grey_where_one_reading_per_pixel_is_dither() {
    assert!(speckle(&draw(true)) < speckle(&draw(false)) * 0.85);
}
