//! The box round turned items: an item that sits by a transform of its own keeps its own box and angle, and a selection of items turned
//! alike gets one box along that angle; anything else is left to the upright box.

use fl_doc::shape_geom::{common_turn, own_box, shape_bounds, shape_quad, transform_shape, turned_selection_box};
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
    let turned = transform_shape(&doc, &kinds, &sh, &fl_geom::matrix::rotate_about(40f64.to_radians(), c.0, c.1));
    let (_, m2) = own_box(&doc, &kinds, &turned).unwrap();
    assert!(near(m2[1].atan2(m2[0]).to_degrees(), 20.0));
    // The matrix a corner drag along the item's own x makes: a stretch in its own coordinates, carried to the page.
    let stretch = fl_geom::matrix::multiply(&fl_geom::matrix::multiply(&m2, &fl_geom::matrix::scale_about(1.5, 1.0, 0.0, 0.0)), &fl_doc::symbols::invert(&m2));
    let stretched = transform_shape(&doc, &kinds, &turned, &stretch);
    let (b3, m3) = own_box(&doc, &kinds, &stretched).unwrap();
    // Still at 20 degrees and unskewed, 1.5 times as wide along its own x, the height as it was.
    assert!(near(m3[1].atan2(m3[0]).to_degrees(), 20.0));
    assert!(near(m3[0].hypot(m3[1]), 1.5) && near(m3[2].hypot(m3[3]), 1.0));
    assert!(near(b3.w, 200.0) && near(b3.h, 90.0));
    let skew = fl_doc::symbols::decompose(&m3, (0.0, 0.0))["skew"].as_f64().unwrap();
    assert!(skew.abs() < 1e-6, "{skew}");
}
