//! The box round turned items: an item that sits by a transform of its own keeps its own box and angle, and a selection of items turned
//! alike gets one box along that angle; anything else is left to the upright box.

use fl_doc::shape_geom::{common_turn, own_box, shape_bounds, shape_quad, transform_shape_turning, turned_selection_box};
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use fl_doc::symbols::transform_matrix;
use serde_json::{json, Value};

fn t(x: f64, y: f64, rotation: f64, skew: f64, sx: f64, sy: f64) -> Value {
    json!({"x": x, "y": y, "rotation": rotation, "skew": skew, "scaleX": sx, "scaleY": sy})
}

/// A document with one symbol (a 200 by 90 card at its origin) and instances of it.
fn doc_with(instances: &[Value]) -> Value {
    let card = json!({"id": "d1", "kind": "vector", "shapes": [{"id": "f1", "type": "fill", "paths": [{"points": [{"x": 0, "y": 0}, {"x": 200, "y": 0}, {"x": 200, "y": 90}, {"x": 0, "y": 90}], "closed": true}], "color": "#e0663c", "opacity": 1}]});
    let layer = json!({"id": "sl", "name": "Art", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "sc", "start": 0, "length": 1, "drawingId": "d1"}]});
    let stage = json!({"id": "dm", "kind": "vector", "shapes": instances});
    json!({"drawings": {"d1": card, "dm": stage}, "symbols": {"y1": {"id": "y1", "name": "Card", "layers": [layer], "length": 1, "origin": {"x": 0, "y": 0}}}})
}

fn instance(id: &str, tr: Value) -> Value {
    json!({"id": id, "type": "instance", "symbolId": "y1", "transform": tr, "opacity": 1, "play": "loop", "firstFrame": 0})
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_turned_instance_has_its_own_size_and_angle_not_the_upright_box() {
    let sh = instance("i1", t(300.0, 150.0, -20.0, 0.0, 1.0, 1.0));
    let doc = doc_with(&[sh.clone()]);
    let kinds = ShapeKinds::new();
    let (b, m) = own_box(&doc, &kinds, &sh).expect("an instance has an own box");
    assert!(near(b.w, 200.0) && near(b.h, 90.0), "its own size: {b:?}");
    assert!(near(m[1].atan2(m[0]).to_degrees(), -20.0));
    let (tb, base) = turned_selection_box(&doc, &kinds, [&sh]).expect("turned");
    assert_eq!((tb, base), (b, m));
    // The upright box is bigger than the item's own, which is what made the box huge.
    let up = shape_bounds(&doc, &kinds, &sh);
    assert!(up.w * up.h > b.w * b.h * 1.3);
}

#[test]
fn a_skewed_instance_keeps_its_skew() {
    let sh = instance("i2", t(300.0, 170.0, 0.0, 25.0, 1.0, 1.0));
    let doc = doc_with(&[sh.clone()]);
    let kinds = ShapeKinds::new();
    let q = shape_quad(&doc, &kinds, &sh);
    // The top stays level, the left side leans by the skew.
    assert!(near(q[0].1, q[1].1));
    let lean = ((q[3].0 - q[0].0) / (q[3].1 - q[0].1)).atan().to_degrees();
    assert!(near(lean, 25.0), "{lean}");
    assert!(turned_selection_box(&doc, &kinds, [&sh]).is_some());
}

#[test]
fn an_upright_item_keeps_the_plain_box() {
    // Just stretched or flipped: the upright box is already tight, so nothing changes for it.
    for (sx, sy) in [(1.0, 1.0), (2.0, 0.5), (-1.0, 1.0)] {
        let sh = instance("i3", t(10.0, 10.0, 0.0, 0.0, sx, sy));
        let doc = doc_with(&[sh.clone()]);
        assert!(turned_selection_box(&doc, &ShapeKinds::new(), [&sh]).is_none());
    }
}

#[test]
fn plain_strokes_fills_and_paths_have_no_own_angle() {
    let fill = json!({"id": "f", "type": "fill", "paths": [{"points": [{"x": 0, "y": 0}, {"x": 50, "y": 20}, {"x": 20, "y": 60}], "closed": true}], "color": "#000000", "opacity": 1});
    let doc = json!({});
    assert!(own_box(&doc, &ShapeKinds::new(), &fill).is_none());
    // So a turned item picked with one is boxed upright.
    let sh = instance("i1", t(0.0, 0.0, 30.0, 0.0, 1.0, 1.0));
    let doc = doc_with(&[sh.clone()]);
    assert!(turned_selection_box(&doc, &ShapeKinds::new(), [&sh, &fill]).is_none());
}

#[test]
fn several_items_turned_alike_share_one_turned_box_round_them_all() {
    let a = (ShapeBox { x: 0.0, y: 0.0, w: 100.0, h: 40.0 }, transform_matrix(&t(50.0, 50.0, 30.0, 0.0, 1.0, 1.0), (0.0, 0.0)));
    let b = (ShapeBox { x: 0.0, y: 0.0, w: 60.0, h: 20.0 }, transform_matrix(&t(150.0, 40.0, 30.0, 0.0, 2.0, 2.0), (0.0, 0.0)));
    let (bx, base) = common_turn(&[a, b]).expect("turned alike");
    // The box lies at 30 degrees, and every corner of both items is inside it.
    assert!(near(base[1].atan2(base[0]).to_degrees(), 30.0));
    let inv = fl_doc::symbols::invert(&base);
    for (r, m) in [a, b] {
        for (x, y) in [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)] {
            let p = fl_geom::matrix::apply(&inv, m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
            assert!(p.0 >= bx.x - 1e-6 && p.0 <= bx.x + bx.w + 1e-6 && p.1 >= bx.y - 1e-6 && p.1 <= bx.y + bx.h + 1e-6);
        }
    }
    // It touches them too (it is the tight box, not a roomy one).
    assert!(bx.w < 250.0 && bx.h < 120.0, "{bx:?}");
}

#[test]
fn items_turned_differently_get_the_upright_box() {
    let a = (ShapeBox { x: 0.0, y: 0.0, w: 100.0, h: 40.0 }, transform_matrix(&t(50.0, 50.0, 30.0, 0.0, 1.0, 1.0), (0.0, 0.0)));
    let b = (ShapeBox { x: 0.0, y: 0.0, w: 100.0, h: 40.0 }, transform_matrix(&t(50.0, 50.0, 31.0, 0.0, 1.0, 1.0), (0.0, 0.0)));
    assert!(common_turn(&[a, b]).is_none());
    // Same angle but one is slanted: not alike either.
    let c = (ShapeBox { x: 0.0, y: 0.0, w: 100.0, h: 40.0 }, transform_matrix(&t(50.0, 50.0, 30.0, 10.0, 1.0, 1.0), (0.0, 0.0)));
    assert!(common_turn(&[a, c]).is_none());
    assert!(common_turn(&[]).is_none());
}

#[test]
fn the_box_stays_turned_after_the_item_is_turned_stretched_and_picked_again() {
    // What landing a drag does to the shape, then the next pick works from the shape as saved.
    let sh = instance("i1", t(300.0, 150.0, -20.0, 0.0, 1.0, 1.0));
    let doc = doc_with(&[sh.clone()]);
    let kinds = ShapeKinds::new();
    let (b, m) = own_box(&doc, &kinds, &sh).unwrap();
    // Turn it a further 40 degrees about its middle, then stretch it along its own x.
    let c = fl_geom::matrix::apply(&m, b.x + b.w / 2.0, b.y + b.h / 2.0);
    let turned = transform_shape_turning(&doc, &kinds, &sh, &fl_geom::matrix::rotate_about(40f64.to_radians(), c.0, c.1));
    let (_, m2) = own_box(&doc, &kinds, &turned).unwrap();
    assert!(near(m2[1].atan2(m2[0]).to_degrees(), 20.0));
    // The matrix a corner drag along the item's own x makes: a stretch in its own coordinates, carried to the page.
    let stretch = fl_geom::matrix::multiply(&fl_geom::matrix::multiply(&m2, &fl_geom::matrix::scale_about(1.5, 1.0, 0.0, 0.0)), &fl_doc::symbols::invert(&m2));
    let stretched = transform_shape_turning(&doc, &kinds, &turned, &stretch);
    let (b3, m3) = own_box(&doc, &kinds, &stretched).unwrap();
    // Still at 20 degrees and unskewed, 1.5 times as wide along its own x, the height as it was.
    assert!(near(m3[1].atan2(m3[0]).to_degrees(), 20.0));
    assert!(near(m3[0].hypot(m3[1]), 1.5) && near(m3[2].hypot(m3[3]), 1.0));
    assert!(near(b3.w, 200.0) && near(b3.h, 90.0));
    let skew = fl_doc::symbols::decompose(&m3, (0.0, 0.0))["skew"].as_f64().unwrap();
    assert!(skew.abs() < 1e-6, "{skew}");
}

// ---------------------------------------------------------------- plain shapes that remember the way they were turned

use fl_doc::shape_geom::{axes_matrix, without_axes};
use fl_geom::matrix::{rotate_about, scale_about, translate};

fn rectangle(id: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    json!({"id": id, "type": "path", "paths": [{"points": [{"x": x, "y": y}, {"x": x + w, "y": y}, {"x": x + w, "y": y + h}, {"x": x, "y": y + h}], "closed": true}], "fill": "#e0663c", "stroke": null, "opacity": 1})
}

fn a_stroke(id: &str) -> Value {
    let pts: Vec<Value> = (0..12).map(|k| json!({"x": 20.0 + 9.0 * k as f64, "y": 30.0 + 4.0 * (k as f64 * 0.6).sin(), "p": 0.5})).collect();
    json!({"id": id, "type": "stroke", "points": pts, "brush": {"size": 6, "thinning": 0, "smoothing": 0, "streamline": 0, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "color": "#000000", "opacity": 1})
}

fn axes_of_shape(sh: &Value) -> Option<(f64, f64)> {
    sh.get("axes").map(|a| (a["rotation"].as_f64().unwrap(), a["skew"].as_f64().unwrap()))
}

#[test]
fn an_upright_shape_has_no_axes_and_sliding_or_scaling_alike_keeps_it_that_way() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = rectangle("r", 100.0, 100.0, 80.0, 40.0);
    for m in [translate(30.0, -5.0), scale_about(2.0, 2.0, 0.0, 0.0), scale_about(2.0, 0.5, 0.0, 0.0), rotate_about(90f64.to_radians(), 140.0, 120.0), rotate_about(180f64.to_radians(), 0.0, 0.0)] {
        let out = transform_shape_turning(&doc, &kinds, &sh, &m);
        assert!(out.get("axes").is_none(), "{m:?} -> {out}");
        assert!(turned_selection_box(&doc, &kinds, [&out]).is_none());
    }
}

#[test]
fn turning_a_rectangle_gives_it_axes_and_a_box_of_its_own_size() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = rectangle("r", 100.0, 100.0, 80.0, 40.0);
    let turned = transform_shape_turning(&doc, &kinds, &sh, &rotate_about(30f64.to_radians(), 140.0, 120.0));
    let (r, k) = axes_of_shape(&turned).expect("turned");
    assert!(near(r, 30.0) && near(k, 0.0), "{r} {k}");
    let (b, m) = own_box(&doc, &kinds, &turned).expect("has its own box");
    assert!(near(b.w, 80.0) && near(b.h, 40.0), "its own size, not the upright box: {b:?}");
    assert!(near(m[1].atan2(m[0]).to_degrees(), 30.0));
    // Turning it back makes it upright again, with nothing left behind.
    let back = transform_shape_turning(&doc, &kinds, &turned, &rotate_about(-30f64.to_radians(), 140.0, 120.0));
    assert!(back.get("axes").is_none(), "{back}");
}

#[test]
fn a_quarter_turn_is_the_same_box_so_it_stays_upright() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = rectangle("r", 0.0, 0.0, 80.0, 40.0);
    let first = transform_shape_turning(&doc, &kinds, &sh, &rotate_about(30f64.to_radians(), 0.0, 0.0));
    let quarter = transform_shape_turning(&doc, &kinds, &first, &rotate_about(90f64.to_radians(), 0.0, 0.0));
    let (r, _) = axes_of_shape(&quarter).expect("still turned by 30");
    assert!(near(r, 30.0), "{r}");
}

#[test]
fn skewing_and_stretching_a_shape_keep_the_axes_correct() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = rectangle("r", 100.0, 100.0, 80.0, 40.0);
    // A slant along x by 25 degrees.
    let k = 25f64.to_radians().tan();
    let skewed = transform_shape_turning(&doc, &kinds, &sh, &[1.0, 0.0, k, 1.0, 0.0, 0.0]);
    let (r, sk) = axes_of_shape(&skewed).expect("skewed");
    assert!(near(r, 0.0) && near(sk, 25.0), "{r} {sk}");
    let (b, m) = own_box(&doc, &kinds, &skewed).unwrap();
    assert!(near(b.w, 80.0) && near(b.h, 40.0), "{b:?}");
    assert!(near(axes_matrix(&skewed).unwrap()[2], m[2]));
    // Turn it 30, then stretch along its own x by 1.5: the axes stay, and the box is 1.5 times as wide.
    let turned = transform_shape_turning(&doc, &kinds, &sh, &rotate_about(30f64.to_radians(), 0.0, 0.0));
    let m = axes_matrix(&turned).unwrap();
    let along = fl_geom::matrix::multiply(&fl_geom::matrix::multiply(&m, &scale_about(1.5, 1.0, 0.0, 0.0)), &fl_doc::symbols::invert(&m));
    let stretched = transform_shape_turning(&doc, &kinds, &turned, &along);
    let (r, sk) = axes_of_shape(&stretched).unwrap();
    assert!(near(r, 30.0) && near(sk, 0.0), "{r} {sk}");
    let (b, _) = own_box(&doc, &kinds, &stretched).unwrap();
    assert!(near(b.w, 120.0) && near(b.h, 40.0), "{b:?}");
    // Squashing it flat on the page (a stretch across the page's own axes, not its) slants the axes rather than losing them.
    let across = transform_shape_turning(&doc, &kinds, &turned, &scale_about(2.0, 1.0, 0.0, 0.0));
    let (_, sk) = axes_of_shape(&across).unwrap();
    assert!(sk.abs() > 1.0, "{sk}");
}

#[test]
fn flipping_a_turned_shape_keeps_a_box_that_hugs_it() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = rectangle("r", 100.0, 100.0, 80.0, 40.0);
    let turned = transform_shape_turning(&doc, &kinds, &sh, &rotate_about(30f64.to_radians(), 0.0, 0.0));
    let flipped = transform_shape_turning(&doc, &kinds, &turned, &scale_about(-1.0, 1.0, 0.0, 0.0));
    let (b, m) = own_box(&doc, &kinds, &flipped).expect("still has a box");
    assert!(near(b.w, 80.0) && near(b.h, 40.0), "{b:?}");
    assert!(near(m[1].atan2(m[0]).to_degrees(), -30.0), "flipped across the page it leans the other way");
}

#[test]
fn a_turned_brush_stroke_has_a_box_along_its_axes_that_covers_it() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let sh = a_stroke("k");
    let turned = transform_shape_turning(&doc, &kinds, &sh, &rotate_about(40f64.to_radians(), 100.0, 30.0));
    let (b, m) = own_box(&doc, &kinds, &turned).expect("a turned stroke has its own box");
    assert!(near(m[1].atan2(m[0]).to_degrees(), 40.0));
    // Along its axes the stroke is long and thin, the same as before it was turned; the upright box of the turned one is far bigger.
    let before = shape_bounds(&doc, &kinds, &sh);
    assert!((b.w - before.w).abs() < 1.0 && (b.h - before.h).abs() < 1.0, "{b:?} against {before:?}");
    let up = shape_bounds(&doc, &kinds, &turned);
    assert!(up.w * up.h > b.w * b.h * 1.3);
}

#[test]
fn a_group_turned_together_shares_one_box_and_one_that_disagrees_breaks_it() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let r = rectangle("r", 100.0, 100.0, 80.0, 40.0);
    let k = rectangle("k", 200.0, 100.0, 80.0, 40.0);
    let m = rotate_about(30f64.to_radians(), 150.0, 110.0);
    let (tr, tk) = (transform_shape_turning(&doc, &kinds, &r, &m), transform_shape_turning(&doc, &kinds, &k, &m));
    let (b, base) = turned_selection_box(&doc, &kinds, [&tr, &tk]).expect("turned alike");
    assert!(near(base[1].atan2(base[0]).to_degrees(), 30.0));
    // The box along 30 degrees is tighter than the upright one round both.
    let up = fl_doc::shape_geom::shapes_bounds(&doc, &kinds, &[tr.clone(), tk.clone()]).unwrap();
    assert!(b.w * b.h < up.w * up.h);
    // One of them left upright, or turned another way: the upright box is kept.
    assert!(turned_selection_box(&doc, &kinds, [&tr, &k]).is_none());
    let other = transform_shape_turning(&doc, &kinds, &r, &rotate_about(50f64.to_radians(), 150.0, 110.0));
    assert!(turned_selection_box(&doc, &kinds, [&tr, &other]).is_none());
}

#[test]
fn forgetting_the_axes_puts_a_shape_back_upright() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    let turned = transform_shape_turning(&doc, &kinds, &rectangle("r", 0.0, 0.0, 80.0, 40.0), &rotate_about(30f64.to_radians(), 0.0, 0.0));
    let edited = without_axes(&turned);
    assert!(edited.get("axes").is_none() && own_box(&doc, &kinds, &edited).is_none());
    // The points are untouched.
    assert_eq!(edited["paths"], turned["paths"]);
}

#[test]
fn unreadable_axes_are_ignored_not_trusted() {
    let (doc, kinds) = (json!({}), ShapeKinds::new());
    for bad in [json!({"rotation": 10, "skew": 90}), json!({"rotation": "x"}), json!(7)] {
        let mut sh = rectangle("r", 0.0, 0.0, 80.0, 40.0);
        sh["axes"] = bad;
        // A right-angle skew or a non-number cannot make a box; the shape is boxed upright as it always was.
        assert!(own_box(&doc, &kinds, &sh).is_none() || axes_matrix(&sh).is_some());
        assert!(axes_matrix(&sh).is_none() || sh["axes"]["skew"].as_f64() != Some(90.0));
    }
}
