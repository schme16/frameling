//! A stroke that was only slid keeps its box (shifted), without the outline being worked out again.

use fl_doc::shape_geom::{note_slid, shape_bounds, transform_shape, typed_stroke};
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::{json, Value};

fn stroke() -> Value {
    let pts: Vec<Value> = (0..10).map(|k| json!({ "x": 20.0 + 6.0 * k as f64, "y": 30.0 + 7.0 * (k as f64 * 0.7).sin(), "p": 0.4 + 0.05 * k as f64 })).collect();
    json!({ "id": "s1", "type": "stroke", "points": pts, "brush": { "size": 6, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true }, "color": "#336699", "opacity": 1 })
}

#[test]
fn a_slid_stroke_has_the_box_a_fresh_outline_gives() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = stroke();
    let before = shape_bounds(&doc, &kinds, &sh);
    let moved = transform_shape(&doc, &kinds, &sh, &[1.0, 0.0, 0.0, 1.0, 40.0, -15.0]);
    note_slid(&sh, &moved, 40.0, -15.0);
    // The box the cache now gives for the slid stroke, against one worked out from its own outline.
    let seeded = shape_bounds(&doc, &kinds, &moved);
    let outline = fl_geom::outline::stroke_outline_whole(&typed_stroke(&moved).expect("a stroke"));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &outline {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    for (got, want) in [(seeded.x, x0), (seeded.y, y0), (seeded.x + seeded.w, x1), (seeded.y + seeded.h, y1)] {
        assert!((got - want).abs() < 1e-6, "{got} against {want}");
    }
    assert!((seeded.x - (before.x + 40.0)).abs() < 1e-9 && (seeded.w - before.w).abs() < 1e-9);
}

#[test]
fn a_shape_that_is_not_a_stroke_is_left_alone() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let fill = json!({ "id": "f1", "type": "fill", "paths": [], "color": "#000000", "opacity": 1 });
    note_slid(&fill, &fill, 5.0, 5.0);
    let _ = shape_bounds(&doc, &kinds, &fill);
}
