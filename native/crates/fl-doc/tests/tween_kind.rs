//! Switching in-betweens between moving symbols and morphing shapes (`setTweenKind`).

use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::ops::{Behave, Ops};
use serde_json::{json, Value};

fn store(with_symbol: bool) -> Store {
    let shape = if with_symbol { json!({"id": "s1", "type": "instance", "symbolId": "y", "transform": {"x": 0, "y": 0, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}}) } else { json!({"id": "s1", "type": "rect", "x": 0, "y": 0, "w": 10, "h": 10}) };
    let doc = json!({"width": 100, "height": 100, "fps": 12, "length": 4, "layers": [
        {"id": "l1", "name": "Layer", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
            {"id": "c1", "start": 0, "length": 2, "drawingId": "d1", "tween": {"ease": "linear", "hints": [{"id": "h", "from": {"x": 0, "y": 0}, "to": {"x": 1, "y": 1}}]}},
            {"id": "c2", "start": 2, "length": 2, "drawingId": "d2"}]}],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [shape]}, "d2": {"id": "d2", "kind": "vector", "shapes": []}}});
    let mut s = Store::new(doc);
    s.set_ui(UiPatch { active_layer_id: Some(Some("l1".into())), frame: Some(0.0), ..Default::default() });
    s
}

fn tween(s: &Store) -> Value {
    s.doc()["layers"][0]["cels"][0]["tween"].clone()
}

#[test]
fn a_morph_and_back_again_each_one_undo_step() {
    let mut s = store(true);
    assert!(Ops::new(&mut s, Behave::default()).set_tween_kind(true).is_ok());
    assert_eq!(tween(&s)["kind"], "shape");
    assert!(Ops::new(&mut s, Behave::default()).set_tween_kind(false).is_ok());
    let t = tween(&s);
    assert!(t.get("kind").is_none() && t.get("hints").is_none(), "the morph's kind and hints go: {t}");
    assert_eq!(t["ease"], "linear");
    s.undo();
    assert_eq!(tween(&s)["kind"], "shape");
}

#[test]
fn moving_as_one_piece_needs_a_symbol() {
    let mut s = store(false);
    Ops::new(&mut s, Behave::default()).set_tween_kind(true).unwrap();
    let why = Ops::new(&mut s, Behave::default()).set_tween_kind(false).unwrap_err();
    assert!(why.starts_with("Moving as one piece needs a symbol"), "{why}");
    assert_eq!(tween(&s)["kind"], "shape");
}

#[test]
fn with_no_in_betweens_here_it_says_so() {
    let mut s = store(true);
    s.set_ui(UiPatch { frame: Some(2.0), ..Default::default() });
    assert_eq!(Ops::new(&mut s, Behave::default()).set_tween_kind(true).unwrap_err(), "Pick a frame with in-betweens first.");
}
