//! Several layers picked together (18 Dec): hiding, locking, onion skin, deleting, duplicating, stepping and dragging them all at once, each
//! as one undo step.

use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::effects_edit::{Drop, Node};
use fl_doc::tl::ops::{Behave, Ops};
use serde_json::{json, Value};

/// Five vector layers, bottom first: e, d, c, b, a.
fn doc() -> Value {
    let layer = |id: &str| json!({"id": id, "name": id, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": format!("c{id}"), "drawingId": format!("d{id}"), "start": 0, "length": 4}]});
    let drawing = |id: &str| json!({"id": format!("d{id}"), "kind": "vector", "shapes": []});
    let layers: Vec<Value> = ["e", "d", "c", "b", "a"].iter().map(|x| layer(x)).collect();
    json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 100, "height": 100, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": layers,
        "drawings": {"de": drawing("e"), "dd": drawing("d"), "dc": drawing("c"), "db": drawing("b"), "da": drawing("a")},
        "clips": [], "markers": [], "swatches": []})
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn order(store: &Store) -> Vec<String> {
    store.doc()["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_string()).collect()
}

fn store() -> Store {
    let mut s = Store::new(doc());
    s.set_ui(UiPatch { active_layer_id: Some(Some("b".into())), layer_picks: Some(ids(&["b", "d"])), ..Default::default() });
    s
}

fn flag(store: &Store, id: &str, key: &str) -> bool {
    store.doc()["layers"].as_array().unwrap().iter().find(|l| l["id"] == id).unwrap()[key].as_bool().unwrap_or(false)
}

#[test]
fn hide_lock_and_onion_change_every_picked_layer_in_one_step() {
    let mut s = store();
    assert!(Ops::new(&mut s, Behave::default()).set_layers_visible(&ids(&["b", "d"]), false).ok);
    assert!(!flag(&s, "b", "visible") && !flag(&s, "d", "visible") && flag(&s, "c", "visible"));
    assert_eq!(s.undo_label(), Some("Hide 2 layers"));
    s.undo();
    assert!(flag(&s, "b", "visible") && flag(&s, "d", "visible"));
    assert!(Ops::new(&mut s, Behave::default()).set_layers_locked(&ids(&["b", "d"]), true).ok);
    assert!(flag(&s, "b", "locked") && flag(&s, "d", "locked") && !flag(&s, "c", "locked"));
    assert!(Ops::new(&mut s, Behave::default()).set_layers_onion(&ids(&["b", "d"]), false).ok);
    assert_eq!(s.undo_label(), Some("Leave 2 layers out of onion skin"));
}

#[test]
fn deleting_takes_them_all_and_undo_brings_them_back() {
    let mut s = store();
    assert!(Ops::new(&mut s, Behave::default()).delete_layers(&ids(&["d", "b"])).ok);
    assert_eq!(order(&s), ids(&["e", "c", "a"]));
    assert_eq!(s.ui().active_layer_id.as_deref(), Some("a"), "the one above, as deleting one layer does");
    assert!(s.ui().layer_picks.is_empty());
    assert_eq!(s.undo_label(), Some("Delete 2 layers"));
    s.undo();
    assert_eq!(order(&s), ids(&["e", "d", "c", "b", "a"]));
    // Every layer picked: the last one stays.
    assert!(Ops::new(&mut s, Behave::default()).delete_layers(&ids(&["e", "d", "c", "b", "a"])).ok);
    assert_eq!(order(&s).len(), 1);
}

#[test]
fn duplicating_copies_each_above_its_original_and_picks_the_copies() {
    let mut s = store();
    assert!(Ops::new(&mut s, Behave::default()).duplicate_layers(&ids(&["d", "b"])).ok);
    let o = order(&s);
    assert_eq!(o.len(), 7);
    assert_eq!(s.undo_label(), Some("Duplicate 2 layers"));
    let picks = s.ui().layer_picks.clone();
    assert_eq!(picks.len(), 2);
    let at = |id: &str| o.iter().position(|x| x == id).unwrap();
    // Each copy sits just above its original, and the one drawn on is the copy of the one that was.
    assert!(picks.iter().any(|p| at(p) == at("d") + 1));
    assert!(picks.iter().any(|p| at(p) == at("b") + 1));
    assert_eq!(at(s.ui().active_layer_id.as_deref().unwrap()), at("b") + 1);
}

#[test]
fn stepping_moves_them_together_and_stops_at_the_top() {
    let mut s = store();
    assert!(Ops::new(&mut s, Behave::default()).step_layers(&ids(&["d", "b"]), true).ok);
    assert_eq!(order(&s), ids(&["e", "c", "d", "a", "b"]));
    assert_eq!(s.undo_label(), Some("Move 2 layers up"));
    // b is at the top now, so neither moves.
    assert!(!Ops::new(&mut s, Behave::default()).step_layers(&ids(&["d", "b"]), true).ok);
    assert_eq!(order(&s), ids(&["e", "c", "d", "a", "b"]));
}

#[test]
fn dragging_lands_them_together_in_their_order() {
    let mut s = store();
    assert!(Ops::new(&mut s, Behave::default()).move_layers(&ids(&["d", "b"]), &Node::Layer("e".into()), Drop::Below));
    assert_eq!(order(&s), ids(&["d", "b", "e", "c", "a"]));
    s.undo();
    assert_eq!(order(&s), ids(&["e", "d", "c", "b", "a"]));
    // Dropping on one of themselves does nothing.
    assert!(!Ops::new(&mut s, Behave::default()).move_layers(&ids(&["d", "b"]), &Node::Layer("d".into()), Drop::Above));
}

mod frames {
    use fl_doc::store::Store;
    use fl_doc::tl::ops::{Behave, Ops};
    use serde_json::{json, Value};

    fn cel(id: &str, start: f64, length: f64) -> Value {
        json!({"id": id, "start": start, "length": length, "drawingId": format!("d{id}")})
    }

    fn doc() -> Value {
        json!({
            "version": 1, "fps": 12, "length": 12, "width": 100, "height": 100,
            "layers": [
                {"id": "a", "name": "A", "kind": "vector", "visible": true, "cels": [cel("a1", 0.0, 2.0), cel("a2", 2.0, 2.0), cel("a3", 4.0, 1.0)]},
                {"id": "b", "name": "B", "kind": "vector", "visible": true, "cels": [cel("b1", 0.0, 3.0), cel("b2", 3.0, 1.0)]},
                {"id": "c", "name": "C", "kind": "vector", "visible": true, "locked": true, "cels": [cel("c1", 0.0, 1.0)]}
            ],
            "drawings": {
                "da1": {"id": "da1", "kind": "vector", "shapes": []}, "da2": {"id": "da2", "kind": "vector", "shapes": []},
                "da3": {"id": "da3", "kind": "vector", "shapes": []}, "db1": {"id": "db1", "kind": "vector", "shapes": []},
                "db2": {"id": "db2", "kind": "vector", "shapes": []}, "dc1": {"id": "dc1", "kind": "vector", "shapes": []}
            }
        })
    }

    fn spans(store: &Store, layer: usize) -> Vec<(f64, f64)> {
        store.doc()["layers"][layer]["cels"].as_array().unwrap().iter().map(|c| (c["start"].as_f64().unwrap(), c["length"].as_f64().unwrap())).collect()
    }

    fn refs(r: &[&str]) -> Vec<String> {
        r.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn add_a_frame_holds_each_picked_drawing_one_longer_in_one_undo_step() {
        let mut store = Store::new(doc());
        let o = Ops::new(&mut store, Behave::default()).insert_frame_picked(&refs(&["c:a:a1", "c:a:a2", "c:b:b2", "c:c:c1", "e:a:fx:0"]));
        assert!(o.ok);
        // a1 and a2 each one longer, and a3 moved along by both.
        assert_eq!(spans(&store, 0), vec![(0.0, 3.0), (3.0, 3.0), (6.0, 1.0)]);
        assert_eq!(spans(&store, 1), vec![(0.0, 3.0), (3.0, 2.0)]);
        // The locked layer is left alone.
        assert_eq!(spans(&store, 2), vec![(0.0, 1.0)]);
        assert_eq!(store.undo_label(), Some("Add a frame to 3 drawings"));
        store.undo();
        assert_eq!(spans(&store, 0), vec![(0.0, 2.0), (2.0, 2.0), (4.0, 1.0)]);
    }

    #[test]
    fn remove_a_frame_shortens_each_picked_drawing() {
        let mut store = Store::new(doc());
        assert!(Ops::new(&mut store, Behave::default()).remove_frame_picked(&refs(&["c:a:a1", "c:b:b1"])).ok);
        assert_eq!(spans(&store, 0), vec![(0.0, 1.0), (1.0, 2.0), (3.0, 1.0)]);
        assert_eq!(spans(&store, 1), vec![(0.0, 2.0), (2.0, 1.0)]);
    }

    #[test]
    fn nothing_picked_does_nothing() {
        let mut store = Store::new(doc());
        assert!(!Ops::new(&mut store, Behave::default()).insert_frame_picked(&refs(&["c:c:c1", "c:a:gone"])).ok);
    }
}
