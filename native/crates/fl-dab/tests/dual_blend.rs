//! How a dual brush's second stroke combines with the first's paint (`laid.blend`, Procreate's `dualBlendMode`): Multiply (the default)
//! caps the paint at what the second stroke holds, Colour burn (10) blends the paint's amount with it, and a grain blends with the
//! picture by its number (`grain.rise`).

use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use serde_json::{Value, json};

/// A square 60 across and a laid round second brush a third as wide, so the second stroke covers only the middle.
fn brush(blend: Option<u64>, opacity: f64) -> DabBrush {
    let mut laid = json!({ "tip": "round", "size": 0.3, "hardness": 1, "spacing": 0.1, "scatter": 0, "angleJitter": 0 });
    if let Some(b) = blend {
        laid["blend"] = json!(b);
    }
    DabBrush::clean(&json!({
        "tip": "square", "size": 60, "hardness": 1, "spacing": 0.05, "aliased": false, "opacity": opacity,
        "dual": { "tip": "round", "size": 1, "density": 1, "cut": false, "laid": laid }
    }))
}

fn paint(b: DabBrush) -> Vec<u8> {
    let p = { let mut p = DabParams::new(b, [0, 0, 0, 255], EdgeMode::Smooth); p.seed = Some(3.0); p };
    let mut s = DabStroke::new(BufferSurface::new(vec![0; 160 * 80 * 4], 160, 80), p);
    let sense = Sense { pressure: Some(1.0), speed: Some(0.1), ..Sense::default() };
    let mut x = 40.0;
    while x <= 120.0 {
        s.move_to(Pt { x, y: 40.0 }, 60.0, 1.0, &sense);
        x += 1.0;
    }
    s.finish();
    s.surface().pixels.clone()
}

fn alpha(px: &[u8], x: usize, y: usize) -> u8 {
    px[(y * 160 + x) * 4 + 3]
}

#[test]
fn multiply_holds_the_paint_to_the_second_stroke() {
    let px = paint(brush(None, 1.0));
    assert!(alpha(&px, 80, 40) > 240, "in the middle, where the second stroke is");
    assert_eq!(alpha(&px, 80, 22), 0, "outside the second stroke nothing goes on");
}

#[test]
fn colour_burn_leaves_solid_paint_alone() {
    // Paint that has built up to full stays full: burning 1 with anything gives 1.
    let px = paint(brush(Some(10), 1.0));
    assert!(alpha(&px, 80, 40) > 240);
    assert!(alpha(&px, 80, 22) > 240, "a solid stroke shows through, where Multiply would cut it: {}", alpha(&px, 80, 22));
}

#[test]
fn colour_burn_takes_the_faint_paint_away_where_the_second_stroke_is_not() {
    // Half strength paint, so burning it with nothing (outside the second stroke) takes all of it, and with the full second stroke keeps it.
    let px = paint(brush(Some(10), 0.5));
    let mid = alpha(&px, 80, 40);
    assert!((120..=135).contains(&mid), "half the paint where the second stroke is full: {mid}");
    assert_eq!(alpha(&px, 80, 22), 0, "none where it is not");
}

#[test]
fn the_blend_number_is_kept_in_the_brush_and_one_is_the_default() {
    let with = brush(Some(10), 1.0).to_value();
    assert_eq!(with["dual"]["laid"]["blend"], json!(10));
    let plain = brush(None, 1.0).to_value();
    assert!(plain["dual"]["laid"].get("blend").is_none());
    // Add (3) was Normal when Procreate loaded it, and an unknown number is the default.
    for odd in [3u64, 99] {
        assert!(brush(Some(odd), 1.0).to_value()["dual"]["laid"].get("blend").is_none(), "{odd}");
    }
}

/// A picture paper 16 across: the left half dark (`0x40`), the right half light (`0xe0`), and a brush with `rise` for its grain.
fn grain_brush(rise: Value) -> DabBrush {
    let mut bytes = vec![0u8; 16 * 16];
    for y in 0..16 {
        for x in 0..16 {
            bytes[y * 16 + x] = if x < 8 { 0x40 } else { 0xe0 };
        }
    }
    DabBrush::clean(&json!({
        "tip": "square", "size": 50, "hardness": 1, "spacing": 0.05, "aliased": false,
        "grain": { "picture": { "side": 16, "data": fl_dab::packed::encode_bytes(&bytes) }, "depth": 1, "scale": 1, "rise": rise }
    }))
}

#[test]
fn a_grain_blend_by_number_is_read_and_kept() {
    for (rise, want) in [(json!(7), Some(json!(7))), (json!(8), Some(json!(8))), (json!("height"), Some(json!("height"))), (json!(40), None), (json!("x"), None)] {
        let v = grain_brush(rise.clone()).to_value();
        assert!(v["grain"].get("picture").is_some(), "the picture should be kept");
        assert_eq!(v["grain"].get("rise").cloned(), want, "{rise}");
    }
}
