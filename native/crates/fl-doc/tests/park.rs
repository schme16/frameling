//! A drawing can be put aside and brought back whole (this is what a tab is): same document, same Undo and Redo, same view.

use fl_doc::store::{Parked, Store, UiPatch};
use serde_json::{Value, json};

fn page(id: &str, name: &str) -> Value {
    json!({"format": "frameling", "version": 5, "id": id, "name": name, "width": 100, "height": 100, "fps": 12, "length": 4,
           "layers": [{"id": "l1", "kind": "vector", "name": "Layer", "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []})
}

fn rename(s: &mut Store, to: &str) {
    let to = to.to_string();
    s.update("Rename", move |d| { d.set(&[], "name", json!(to)); }, Default::default());
}

/// The front drawing out, a new one in (what opening a file in a new tab does).
fn open_beside(s: &mut Store, id: &str, name: &str) -> Parked {
    let p = s.park().expect("nothing was in the way");
    s.load(page(id, name), Default::default(), None, None);
    p
}

#[test]
fn a_drawing_comes_back_as_it_was_left_with_its_undo_and_redo() {
    let mut s = Store::new(page("d_a", "A"));
    rename(&mut s, "A1");
    rename(&mut s, "A2");
    s.undo();
    s.mark_saved("/tmp/a.frameling");
    rename(&mut s, "A3");
    s.undo();
    s.set_ui(UiPatch { frame: Some(2.0), zoom: Some(3.5), pan_x: Some(-40.0), pan_y: Some(12.0), selection: Some(vec!["s1".into()]), ..Default::default() });
    let was = s.doc().clone();
    let labels = (s.undo_label().map(str::to_string), s.redo_label().map(str::to_string));
    let (steps, weight) = (s.history_list(), s.history_weight());

    let a = open_beside(&mut s, "d_b", "B");
    assert_eq!(s.doc()["name"], "B");
    assert!(!s.can_undo() && !s.can_redo(), "the other drawing has its own, empty, history");
    assert_eq!(s.ui().file_path, None);
    rename(&mut s, "B1");
    assert!(s.can_undo());

    let b = s.unpark(a).expect("brought back");
    assert_eq!(s.doc(), &was);
    assert_eq!((s.undo_label().map(str::to_string), s.redo_label().map(str::to_string)), labels);
    assert_eq!((s.history_list().0.len(), s.history_list().1.len()), (steps.0.len(), steps.1.len()));
    assert_eq!(s.history_weight(), weight);
    let ui = s.ui();
    assert_eq!((ui.frame, ui.zoom, ui.pan_x, ui.pan_y), (2.0, 3.5, -40.0, 12.0));
    assert_eq!(ui.selection, vec!["s1".to_string()]);
    assert_eq!(ui.file_path.as_deref(), Some("/tmp/a.frameling"));
    assert!(ui.dirty, "A3 was made after the save");
    // Undo goes step by step, and the Redo that was waiting is still there.
    s.redo();
    assert_eq!(s.doc()["name"], "A3");
    s.undo();
    assert_eq!(s.doc()["name"], "A1");
    s.undo();
    assert_eq!(s.doc()["name"], "A");
    // And the other one is intact too.
    assert_eq!(b.name(), "B1");
    assert!(b.can_undo() && !b.can_redo());
}

#[test]
fn each_drawing_has_its_own_stamp_even_at_the_same_version() {
    let mut s = Store::new(page("d_a", "A"));
    let a_stamp = s.stamp();
    let a = open_beside(&mut s, "d_b", "B");
    assert_ne!(s.stamp(), a_stamp);
    let b = s.unpark(a).unwrap();
    // Back in front, A is not the stamp it was, but it is not B's either.
    let a_again = s.stamp();
    let _a = s.unpark(b).unwrap();
    assert_ne!(s.stamp(), a_again);
    assert!(s.doc_version > 0);
}

#[test]
fn the_change_count_only_ever_goes_up_across_a_switch() {
    let mut s = Store::new(page("d_a", "A"));
    for i in 0..5 {
        rename(&mut s, &format!("A{i}"));
    }
    let high = s.doc_version;
    let a = open_beside(&mut s, "d_b", "B");
    assert!(s.doc_version > high, "a new drawing never reuses a count that was seen");
    let seen = s.doc_version;
    let _b = s.unpark(a).unwrap();
    assert!(s.doc_version > seen);
}

#[test]
fn a_switch_counts_as_opening_a_drawing_but_keeps_the_view() {
    let mut s = Store::new(page("d_a", "A"));
    s.set_ui(UiPatch { zoom: Some(2.0), pan_x: Some(30.0), ..Default::default() });
    let loads = s.loads;
    let a = open_beside(&mut s, "d_b", "B");
    assert_eq!(s.loads, loads + 2, "parked, then opened");
    assert!(!s.take_restored_view(), "a file opened fresh gets its page fitted");
    let _b = s.unpark(a).unwrap();
    assert_eq!(s.loads, loads + 3);
    assert!(s.take_restored_view(), "a drawing brought back keeps its zoom and pan");
    assert!(!s.take_restored_view(), "and it says so once");
}

#[test]
fn nothing_is_swapped_in_the_middle_of_a_group_of_changes() {
    let mut s = Store::new(page("d_a", "A"));
    let mark = s.start_group();
    assert!(s.park().is_none());
    assert_eq!(s.doc()["name"], "A", "nothing moved");
    s.end_group(&mark, "Two things");
    assert!(s.park().is_some());
}

#[test]
fn the_tool_and_the_colours_stay_with_the_person() {
    let mut s = Store::new(page("d_a", "A"));
    s.set_ui(UiPatch { tool: Some("pencil".into()), ..Default::default() });
    s.set_ui_with(|u| u.color = "#ff0000".into());
    let a = open_beside(&mut s, "d_b", "B");
    assert_eq!(s.ui().tool, "pencil");
    assert_eq!(s.ui().color, "#ff0000");
    s.set_ui(UiPatch { tool: Some("brush".into()), ..Default::default() });
    let _b = s.unpark(a).unwrap();
    assert_eq!(s.ui().tool, "brush");
    assert_eq!(s.ui().color, "#ff0000");
}

#[test]
fn a_tile_being_edited_goes_away_and_comes_back_open() {
    let mut s = Store::new(page("d_a", "A"));
    let tile = page("d_tile", "Tile");
    s.enter_nested(tile, "tile:1", Box::new(|parent, child| {
        let mut p = parent.clone();
        p["merged"] = child["name"].clone();
        p
    }), None);
    rename(&mut s, "Tile edited");
    let a = open_beside(&mut s, "d_b", "B");
    assert_eq!(s.nested_tag(), None);
    assert_eq!(a.doc_id(), "d_a", "the parked drawing is named by the one it belongs to");
    assert_eq!(a.root_doc()["merged"], "Tile edited", "saving it would keep the tile's edits");
    let _b = s.unpark(a).unwrap();
    assert_eq!(s.nested_tag(), Some("tile:1"));
    assert_eq!(s.doc()["name"], "Tile edited");
    s.exit_nested();
    assert_eq!(s.doc()["name"], "A");
}

#[test]
fn a_parked_drawing_tells_what_a_tab_shows() {
    let mut s = Store::new(page("d_a", "Cat"));
    rename(&mut s, "Cat walk");
    s.set_ui(UiPatch { file_path: Some(Some("/home/x/cat.frameling".into())), ..Default::default() });
    let mut a = open_beside(&mut s, "d_b", "B");
    assert_eq!((a.name(), a.doc_id(), a.file_path(), a.dirty()), ("Cat walk", "d_a", Some("/home/x/cat.frameling"), true));
    a.mark_saved("/home/x/cat2.frameling");
    assert_eq!((a.file_path(), a.dirty()), (Some("/home/x/cat2.frameling"), false));
    a.set_doc_id("d_copy");
    assert_eq!(a.doc_id(), "d_copy");
}

#[test]
fn many_drawings_can_be_parked_and_each_comes_back_to_itself() {
    let mut s = Store::new(page("d_0", "n0"));
    let mut parked = Vec::new();
    for i in 1..6 {
        rename(&mut s, &format!("edited {}", i - 1));
        parked.push(open_beside(&mut s, &format!("d_{i}"), &format!("n{i}")));
    }
    assert_eq!(s.doc()["name"], "n5");
    for p in parked.into_iter().rev() {
        assert!(s.unpark(p).is_ok());
    }
    assert_eq!(s.doc()["name"], "edited 0");
    assert!(s.can_undo());
}

#[test]
fn a_refused_switch_hands_the_drawing_back_untouched() {
    let mut s = Store::new(page("d_a", "A"));
    let b = open_beside(&mut s, "d_b", "B");
    let mark = s.start_group();
    let back = s.unpark(b).expect_err("a group is open");
    assert_eq!(back.name(), "A", "the one offered is returned whole");
    assert_eq!(s.doc()["name"], "B", "and the front one did not move");
    s.end_group(&mark, "Done");
    assert!(s.unpark(back).is_ok());
}

#[test]
fn a_drawing_nobody_has_looked_at_yet_is_fitted_not_kept_at_its_corner() {
    let mut s = Store::new(page("d_a", "A"));
    let a = open_beside(&mut s, "d_b", "B");
    let _b = s.unpark(a).unwrap();
    assert!(!s.take_restored_view(), "A was never zoomed or panned, so there is no view to bring back");
}

#[test]
fn switching_moves_the_drawing_it_does_not_copy_it() {
    // A big drawing (many shapes in many drawings) and a long history: a switch only swaps what the store holds.
    let mut doc = page("d_big", "Big");
    let shapes: Vec<Value> = (0..400).map(|i| json!({"id": format!("s{i}"), "kind": "path", "points": (0..40).map(|p| json!([p, i])).collect::<Vec<_>>()})).collect();
    for d in 0..200 {
        doc["drawings"][format!("dr{d}")] = json!({"id": format!("dr{d}"), "kind": "vector", "shapes": shapes});
    }
    let mut s = Store::new(doc);
    for i in 0..50 {
        rename(&mut s, &format!("step {i}"));
    }
    let mut away = open_beside(&mut s, "d_small", "Small");
    let t = std::time::Instant::now();
    for _ in 0..100 {
        away = s.unpark(away).unwrap();
    }
    let each = t.elapsed().as_secs_f64() * 1000.0 / 100.0;
    assert!(each < 5.0, "a switch took {each:.2} ms; it should take about nothing");
    // An even number of switches leaves the small drawing in front: one more brings the big one back, history intact.
    assert_eq!(s.undo_label(), None);
    let _ = s.unpark(away).unwrap();
    assert_eq!(s.undo_label(), Some("Rename"));
}

#[test]
fn a_drawing_behind_others_can_let_go_of_its_oldest_steps_to_share_the_memory() {
    let mut s = Store::new(page("d_a", "A"));
    for i in 0..30 {
        rename(&mut s, &format!("A{i}"));
    }
    let mut a = open_beside(&mut s, "d_b", "B");
    let all = a.history_weight();
    assert_eq!(a.trim_history_to(all), 0, "within the budget: nothing goes");
    let gone = a.trim_history_to(0);
    assert_eq!(gone, 20, "only the last ten steps stay");
    assert!(a.history_weight() < all);
    s.unpark(a).unwrap();
    assert_eq!(s.doc()["name"], "A29");
    for _ in 0..10 {
        s.undo();
    }
    assert_eq!(s.doc()["name"], "A19", "the steps kept still undo");
    assert!(!s.can_undo(), "the older ones are gone");
}
