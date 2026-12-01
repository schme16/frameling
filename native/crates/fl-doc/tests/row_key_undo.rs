//! Undoing an edit to a row's own keys (a camera's position, zoom and turn, a symbol's place): one Undo takes the whole move or
//! delete back, one Redo brings it again, and neither leaves anything else changed.

use fl_doc::settle::add_app_settlers;
use fl_doc::store::Store;
use fl_doc::tl::ops::{Behave, Ops};
use serde_json::{json, Value};

fn camera_doc() -> Value {
    let view = |x: f64, zoom: f64| json!({ "x": x, "y": 90, "zoom": zoom, "rotation": 0 });
    json!({
        "id": "doc", "name": "Test", "width": 320, "height": 180, "fps": 12, "length": 16, "background": "#ffffff",
        "layers": [{
            "id": "cam", "name": "Camera", "kind": "camera", "visible": true, "locked": false, "opacity": 1,
            "cels": [
                { "id": "c1", "start": 0, "length": 4, "drawingId": "k1" },
                { "id": "c2", "start": 4, "length": 4, "drawingId": "k2" },
                { "id": "c3", "start": 12, "length": 4, "drawingId": "k3" }
            ]
        }],
        "drawings": {
            "k1": { "id": "k1", "kind": "camera", "view": view(160.0, 1.0) },
            "k2": { "id": "k2", "kind": "camera", "view": view(200.0, 1.5) },
            "k3": { "id": "k3", "kind": "camera", "view": view(120.0, 2.0) }
        }
    })
}

fn store() -> Store {
    let mut s = Store::new(camera_doc());
    add_app_settlers(&mut s);
    s
}

fn starts(doc: &Value) -> Vec<f64> {
    doc["layers"][0]["cels"].as_array().unwrap().iter().map(|c| c["start"].as_f64().unwrap()).collect()
}

#[test]
fn undoing_a_moved_row_key_puts_it_back_and_redo_moves_it_again() {
    let mut s = store();
    let before = s.doc().clone();
    let r = Ops::new(&mut s, Behave::default()).move_keys(&["p:cam:cam-position:c2"], 2.0, None);
    assert!(r.is_ok(), "the move is allowed: {r:?}");
    let moved = s.doc().clone();
    assert_ne!(moved, before, "the key moved");
    assert!(starts(&moved).contains(&6.0), "the camera key now sits on frame 7: {:?}", starts(&moved));
    s.undo();
    assert_eq!(*s.doc(), before, "one Undo takes the whole move back");
    assert!(s.can_redo());
    s.redo();
    assert_eq!(*s.doc(), moved, "one Redo does it again, the same");
}

#[test]
fn undoing_a_deleted_row_key_brings_it_back() {
    let mut s = store();
    let before = s.doc().clone();
    let r = Ops::new(&mut s, Behave::default()).delete_keys(&["p:cam:cam-zoom:c2"]);
    assert!(r.is_ok(), "the delete is allowed: {r:?}");
    let after = s.doc().clone();
    assert_ne!(after, before);
    s.undo();
    assert_eq!(*s.doc(), before);
    s.redo();
    assert_eq!(*s.doc(), after);
}
