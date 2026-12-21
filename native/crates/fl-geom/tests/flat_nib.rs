//! A flat pen nib (`tip.flat`): the line is swept by a rectangle, not an oval. The pencil's square and chisel tips are this.

use fl_format::types::{Shape, StrokeShape};
use fl_geom::tip::resolve_tip;
use fl_geom::tip_ribbon::nib_shapes;
use serde_json::json;

fn line(tip: serde_json::Value, size: f64) -> StrokeShape {
    let pts: Vec<serde_json::Value> = (0..=10).map(|i| json!({"x": 20.0 + i as f64 * 8.0, "y": 50.0, "p": 0.5})).collect();
    serde_json::from_value(json!({"id": "s", "type": "stroke", "points": pts, "color": "#000000", "opacity": 1,
        "brush": {"size": size, "thinning": 0, "smoothing": 0, "streamline": 0, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": tip}}))
    .expect("a stroke reads")
}

/// The box round everything the nib drew.
fn bounds(s: &StrokeShape) -> (f64, f64, f64, f64) {
    let tip = resolve_tip(s.brush.tip.as_ref().unwrap());
    let shapes = nib_shapes(s, &tip).expect("the nib draws");
    let Shape::Fill(f) = &shapes[0] else { panic!("a fill") };
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in f.paths.iter().flat_map(|p| fl_geom::bezier::sp_points(p).iter()) {
        (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
    }
    (x0, y0, x1, y1)
}

#[test]
fn a_square_nib_makes_a_band_as_tall_as_it_is_wide_with_square_ends() {
    let s = line(json!({"kind": "nib", "flat": true, "roundness": 1, "nibAngle": 0, "angle": "upright"}), 10.0);
    let (x0, y0, x1, y1) = bounds(&s);
    assert!((y1 - y0 - 10.0).abs() < 0.05, "10 tall, got {}", y1 - y0);
    assert!((x0 - 15.0).abs() < 0.05 && (x1 - 105.0).abs() < 1.0, "ends stand square half a size past the ends: {x0} {x1}");
}

/// The outline's points.
fn outline(s: &StrokeShape) -> Vec<(f64, f64)> {
    let tip = resolve_tip(s.brush.tip.as_ref().unwrap());
    let shapes = nib_shapes(s, &tip).expect("the nib draws");
    let Shape::Fill(f) = &shapes[0] else { panic!("a fill") };
    f.paths.iter().flat_map(|p| fl_geom::bezier::sp_points(p).iter()).map(|p| (p.x, p.y)).collect()
}

#[test]
fn an_oval_nib_is_round_at_the_ends_and_a_flat_one_has_corners() {
    let near = |pts: &[(f64, f64)]| pts.iter().any(|p| (p.0 - 15.0).abs() < 0.1 && (p.1 - 45.0).abs() < 0.1);
    assert!(near(&outline(&line(json!({"kind": "nib", "flat": true, "roundness": 1, "nibAngle": 0, "angle": "upright"}), 10.0))), "the square's corner is there");
    assert!(!near(&outline(&line(json!({"kind": "nib", "roundness": 1, "nibAngle": 0, "angle": "upright"}), 10.0))), "the oval cuts it off");
}

#[test]
fn a_chisel_is_thick_one_way_and_thin_the_other() {
    let thin = line(json!({"kind": "nib", "flat": true, "roundness": 0.25, "nibAngle": 45, "angle": "upright"}), 20.0);
    let (_, y0, _, y1) = bounds(&thin);
    // Dragged sideways, a 20 long chisel at 45 degrees with a quarter thickness shows its tilt: taller than its thickness, shorter than its length.
    let height = y1 - y0;
    assert!(height > 5.0 && height < 20.0, "{height}");
}

#[test]
fn flat_is_kept_and_read_back_and_an_old_nib_stays_oval() {
    let tip: fl_format::types::BrushTip = serde_json::from_value(json!({"kind": "nib", "flat": true, "roundness": 0.5})).unwrap();
    assert!(resolve_tip(&tip).flat);
    assert_eq!(serde_json::to_value(&tip).unwrap()["flat"], json!(true));
    let old: fl_format::types::BrushTip = serde_json::from_value(json!({"kind": "nib", "roundness": 0.5})).unwrap();
    assert!(!resolve_tip(&old).flat);
    assert!(serde_json::to_value(&old).unwrap().get("flat").is_none());
}
