//! `axes` on a stroke, fill or path: the turn and slant its selection box lies along (`{rotation, skew}`, degrees). It is optional, so an
//! old drawing has none and reads as it did; good axes survive a save and a reopen; odd ones are dropped, and so are upright ones.

use fl_format::load::{load_file, Blobs};
use fl_format::save::{save_file, SaveOptions};
use fl_format::types::Shape;
use serde_json::{json, Value};

const WHEN: &str = "2026-12-15T00:00:00.000Z";

fn rect(extra: Value) -> Value {
    let mut sh = json!({"id": "r", "type": "path", "paths": [{"points": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 5}, {"x": 0, "y": 5}], "closed": true}], "fill": "#ff0000", "stroke": null, "opacity": 1});
    if let (Some(o), Some(e)) = (sh.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    sh
}

fn fill(extra: Value) -> Value {
    let mut sh = json!({"id": "f", "type": "fill", "paths": [{"points": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 5, "y": 8}], "closed": true}], "color": "#00ff00", "opacity": 1});
    if let (Some(o), Some(e)) = (sh.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    sh
}

fn stroke(extra: Value) -> Value {
    let mut sh = json!({"id": "k", "type": "stroke", "points": [{"x": 0, "y": 0, "p": 0.5}, {"x": 20, "y": 10, "p": 0.5}], "brush": {"size": 6, "thinning": 0, "smoothing": 0, "streamline": 0, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "color": "#000000", "opacity": 1});
    if let (Some(o), Some(e)) = (sh.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    sh
}

fn doc(shapes: Vec<Value>) -> Value {
    let layer = json!({"id": "l", "name": "Art", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "d"}]});
    json!({"format": "frameling", "version": 5, "id": "t", "name": "Axes", "width": 64, "height": 64, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [layer], "drawings": {"d": {"id": "d", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []})
}

fn reopened(shapes: Vec<Value>) -> Vec<Value> {
    let bytes = save_file(&doc(shapes), &Blobs::new(), "test", WHEN, &SaveOptions::default()).expect("saves");
    let d = load_file(&bytes).expect("opens").doc;
    d["drawings"]["d"]["shapes"].as_array().expect("shapes").clone()
}

#[test]
fn an_old_drawing_has_no_axes_and_stays_without_them() {
    for sh in reopened(vec![rect(json!({})), fill(json!({})), stroke(json!({}))]) {
        assert!(sh.get("axes").is_none(), "{sh}");
    }
}

#[test]
fn good_axes_survive_a_save_and_a_reopen_on_every_plain_kind() {
    let axes = json!({"rotation": 30.5, "skew": -12});
    for sh in reopened(vec![rect(json!({"axes": axes})), fill(json!({"axes": axes})), stroke(json!({"axes": axes}))]) {
        assert_eq!(sh["axes"], axes, "{sh}");
    }
}

#[test]
fn odd_or_upright_axes_are_dropped_and_extras_are_not_kept() {
    for odd in [json!(5), json!("x"), json!(null), json!([]), json!({}), json!({"rotation": 0, "skew": 0}), json!({"rotation": "a", "skew": "b"}), json!({"rotation": 10, "skew": 90})] {
        let out = reopened(vec![rect(json!({"axes": odd}))]);
        assert!(out[0].get("axes").is_none(), "{odd} -> {}", out[0]);
    }
    let out = reopened(vec![rect(json!({"axes": {"rotation": 20, "junk": 1}}))]);
    assert_eq!(out[0]["axes"], json!({"rotation": 20, "skew": 0}));
}

#[test]
fn the_typed_shape_keeps_axes_too() {
    // A shape read into the typed form and written back (as the geometry code does) still has its axes.
    let sh = rect(json!({"axes": {"rotation": 30, "skew": 0}}));
    let typed: Shape = serde_json::from_value(sh.clone()).expect("reads");
    assert_eq!(serde_json::to_value(&typed).expect("writes")["axes"], sh["axes"]);
}

#[test]
fn axes_do_not_touch_the_other_fields() {
    let with = reopened(vec![rect(json!({"axes": {"rotation": 30, "skew": 0}}))]);
    let without = reopened(vec![rect(json!({}))]);
    let mut a = with[0].clone();
    a.as_object_mut().unwrap().remove("axes");
    assert_eq!(a, without[0]);
}
