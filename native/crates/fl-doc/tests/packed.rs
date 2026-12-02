//! Drawings kept packed: a store that squeezes the drawings nobody is working on gives the same document, edits, Undo and Redo as one that
//! does not, and the file it saves is the same file.

use fl_doc::draft::Draft;
use fl_doc::path;
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_format::packed::{self, is_stub};
use serde_json::{json, Value};

fn stroke(id: &str, n: usize) -> Value {
    let pts: Vec<Value> = (0..n).map(|i| json!({"x": i as f64 * 1.25, "y": (i % 7) as f64, "p": 0.5})).collect();
    json!({"id": id, "type": "stroke", "color": "#112233", "opacity": 1, "brush": {"size": 6, "thinning": 0.6}, "points": pts})
}

/// Three frames, each with a drawing of one long line.
fn doc() -> Value {
    let cels: Vec<Value> = (0..3).map(|i| json!({"id": format!("c{i}"), "start": i, "length": 1, "drawingId": format!("d{i}")})).collect();
    let mut drawings = serde_json::Map::new();
    for i in 0..3 {
        drawings.insert(format!("d{i}"), json!({"id": format!("d{i}"), "kind": "vector", "shapes": [stroke(&format!("s{i}"), 200)]}));
    }
    json!({"format": "frameling", "version": 5, "id": "doc", "name": "t", "width": 100, "height": 100, "fps": 12, "length": 3, "animated": true, "background": "#ffffff",
        "layers": [{"id": "l", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels}],
        "drawings": Value::Object(drawings), "clips": [], "markers": [], "swatches": []})
}

fn packed_store() -> Store {
    let mut s = Store::new(doc());
    s.enable_packing(0);
    s
}

fn stubs(s: &Store) -> Vec<bool> {
    (0..3).map(|i| is_stub(&s.doc()["drawings"][format!("d{i}")])).collect()
}

fn plain(s: &Store) -> Value {
    packed::expanded_owned(s.doc())
}

#[test]
fn drawings_off_the_playhead_are_packed_and_read_the_same() {
    let s = packed_store();
    // Frame 0 is on show, so its drawing stays open.
    assert_eq!(stubs(&s), vec![false, true, true]);
    assert_eq!(plain(&s), doc());
    assert_eq!(*packed::drawing(s.doc(), "d2").unwrap(), doc()["drawings"]["d2"]);
}

#[test]
fn an_edit_opens_the_drawing_and_undo_and_redo_put_it_back() {
    let mut s = packed_store();
    s.set_ui(UiPatch { frame: Some(1.0), ..Default::default() });
    assert_eq!(stubs(&s), vec![true, true, true], "the playhead moved: the old frame is packed, and the new one is read from the cache");
    let edit = |d: &mut Draft| {
        d.set(&path!["drawings", "d2", "shapes", 0usize], "color", json!("#ff0000"));
    };
    s.update("Recolour", edit, UpdateOpts::default());
    assert!(!stubs(&s)[2], "a drawing that was just changed stays open");
    let mut want = doc();
    want["drawings"]["d2"]["shapes"][0]["color"] = json!("#ff0000");
    assert_eq!(plain(&s), want);
    assert!(s.can_undo());
    s.undo();
    assert_eq!(plain(&s), doc(), "Undo gives back the drawing it was");
    s.redo();
    assert_eq!(plain(&s), want);
    // Leave the frame: whatever was opened is squeezed again.
    s.set_ui(UiPatch { frame: Some(0.0), ..Default::default() });
    assert!(stubs(&s)[2], "the edited drawing is packed again once the playhead is elsewhere");
    assert_eq!(plain(&s), want);
}

#[test]
fn replacing_and_adding_whole_drawings_works_through_the_table() {
    let mut s = packed_store();
    s.update("Add", |d| { d.put_key(&path!["drawings"], "d9", Some(json!({"id": "d9", "kind": "vector", "shapes": [stroke("s9", 50)]}))); }, UpdateOpts::default());
    assert!(packed::drawing(s.doc(), "d9").is_some());
    s.update("Drop", |d| { d.put_key(&path!["drawings"], "d1", None); }, UpdateOpts::default());
    assert!(s.doc()["drawings"].get("d1").is_none());
    s.undo();
    assert_eq!(*packed::drawing(s.doc(), "d1").unwrap(), doc()["drawings"]["d1"]);
}

#[test]
fn the_file_saved_from_a_packed_store_is_the_file_saved_from_a_plain_one() {
    let blobs = fl_format::load::Blobs::new();
    let opts = fl_format::save::SaveOptions::default();
    let from_plain = fl_format::save::files_to_save(&doc(), &blobs, "t", "2026-01-01T00:00:00.000Z", &opts).unwrap();
    let s = packed_store();
    assert!(stubs(&s).iter().any(|x| *x));
    let from_packed = fl_format::save::files_to_save(s.doc(), &blobs, "t", "2026-01-01T00:00:00.000Z", &opts).unwrap();
    assert_eq!(from_plain.len(), from_packed.len());
    for (a, b) in from_plain.iter().zip(&from_packed) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.bytes, b.bytes, "{} is the same bytes", a.name);
    }
}

#[test]
fn reading_a_drawing_that_is_not_there_is_nothing() {
    let s = packed_store();
    assert!(packed::drawing(s.doc(), "nope").is_none());
}
