//! Sarah's report: after deleting a frame and undoing it, Redo did nothing. One Undo brings the frame back, one Redo takes it out
//! again, on one layer and on all of them, for a one-frame drawing, a held one and an empty frame.

use fl_doc::settle::add_app_settlers;
use fl_doc::store::Store;
use fl_doc::tl::ops::{Behave, Ops};
use serde_json::{json, Value};

fn doc() -> Value {
    let drawing = |id: &str, x: f64| json!({ "id": id, "kind": "vector", "shapes": [{ "id": format!("s-{id}"), "type": "rect", "x": x, "y": 10, "width": 20, "height": 20, "fill": "#ff0000", "stroke": "#000000", "strokeWidth": 1 }] });
    json!({
        "id": "doc", "name": "Test", "width": 320, "height": 180, "fps": 12, "length": 12, "background": "#ffffff",
        "layers": [
            { "id": "a", "name": "Ink", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
                { "id": "c1", "start": 0, "length": 1, "drawingId": "d1" },
                { "id": "c2", "start": 1, "length": 3, "drawingId": "d2" },
                { "id": "c3", "start": 6, "length": 1, "drawingId": "d3" }
            ]},
            { "id": "b", "name": "Colour", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
                { "id": "c4", "start": 0, "length": 8, "drawingId": "d4" }
            ]}
        ],
        "drawings": { "d1": drawing("d1", 0.0), "d2": drawing("d2", 30.0), "d3": drawing("d3", 60.0), "d4": drawing("d4", 90.0) }
    })
}

fn store() -> Store {
    let mut s = Store::new(doc());
    add_app_settlers(&mut s);
    s
}

fn round_trip(name: &str, act: impl Fn(&mut Store) -> bool) {
    let mut s = store();
    let before = s.doc().clone();
    assert!(act(&mut s), "{name}: the frame comes out");
    let after = s.doc().clone();
    assert_ne!(after, before, "{name}: something changed");
    s.undo();
    assert_eq!(*s.doc(), before, "{name}: one Undo brings it back");
    assert!(s.can_redo(), "{name}: Redo is on");
    s.redo();
    assert_eq!(*s.doc(), after, "{name}: one Redo takes it out again");
    s.undo();
    s.redo();
    assert_eq!(*s.doc(), after, "{name}: and again");
}

#[test]
fn redo_takes_a_removed_frame_out_again() {
    round_trip("a one-frame drawing", |s| Ops::new(s, Behave::default()).remove_frame(Some("a"), Some(0.0)).ok);
    round_trip("a held drawing", |s| Ops::new(s, Behave::default()).remove_frame(Some("a"), Some(2.0)).ok);
    round_trip("an empty frame", |s| Ops::new(s, Behave::default()).remove_frame(Some("a"), Some(4.0)).ok);
    round_trip("every layer", |s| Ops::new(s, Behave::default()).remove_frame_all(Some(0.0)).ok);
}

#[test]
fn redo_deletes_keys_again() {
    round_trip("two keys", |s| Ops::new(s, Behave::default()).delete_keys(&["c:a:c1", "c:a:c2"]).is_ok());
}
