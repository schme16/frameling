//! Undo across a save: pixel edits made before a file was saved come back pixel for pixel once it is opened again.

use fl_doc::store::{Store, UpdateOpts};
use fl_format::blobs::Blobs;
use fl_format::history::{HistorySource, Step};
use fl_format::load::{load_file, Loaded};
use fl_format::patch::{Patch, Seg};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};

fn doc() -> Value {
    json!({"format": "frameling", "version": 3, "id": "d", "name": "Pixels", "width": 8, "height": 8, "fps": 12, "length": 1, "background": null,
        "layers": [{"id": "l1", "name": "Ink", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "p1"}]}],
        "drawings": {"p1": {"id": "p1", "kind": "pixel", "x": 1, "y": 1, "width": 2, "height": 2, "pixels": {"$blob": "drawing:p1"}}},
        "clips": [], "markers": [], "swatches": []})
}

/// A block where every pixel is its own colour, so a wrong width or an offset shows.
fn block(w: usize, h: usize, seed: u8) -> Vec<u8> {
    (0..w * h).flat_map(|i| [seed, i as u8, 7, 255]).collect()
}

/// The drawing as it looks: its block, and the pixels in it.
fn look(doc: &Value, blobs: &Blobs) -> (Vec<i64>, Vec<u8>) {
    let d = &doc["drawings"]["p1"];
    let at = ["x", "y", "width", "height"].iter().map(|k| d[k].as_f64().unwrap() as i64).collect();
    (at, blobs.get(d["pixels"]["$blob"].as_str().unwrap()).expect("the pixels are there").to_vec())
}

fn save(s: &Store) -> Loaded {
    let (undo, redo) = s.history_for_save().expect("there are steps");
    let src = HistorySource { doc: s.doc(), undo: &undo, redo: &redo };
    let bytes = save_file(s.doc(), &s.blobs, "test", "2026-12-20T00:00:00.000Z", &SaveOptions { history: Some(&src), ..Default::default() }).unwrap();
    load_file(&bytes).unwrap()
}

/// One pixel edit the way the tools make it: new bytes under a new name, and the block they fill.
fn paint(s: &mut Store, key: &str, (x, y, w, h): (i64, i64, usize, usize), seed: u8) {
    s.blobs.insert(key.to_string(), block(w, h, seed));
    s.update("Draw pixels", |d| {
        let p = d.at(&["drawings".into(), "p1".into()]).unwrap();
        p["x"] = json!(x);
        p["y"] = json!(y);
        p["width"] = json!(w);
        p["height"] = json!(h);
        p["pixels"] = json!({"$blob": key});
    }, UpdateOpts::default());
}

fn painted() -> (Store, Vec<(Vec<i64>, Vec<u8>)>) {
    let mut blobs = Blobs::new();
    blobs.insert("drawing:p1".to_string(), block(2, 2, 1));
    let mut s = Store::new(Value::Null);
    s.load(doc(), blobs, None, None);
    let mut looks = vec![look(s.doc(), &s.blobs)];
    // Bigger, smaller and moved, then the same block with other pixels.
    for (key, at, seed) in [("stroke:a", (0, 0, 5, 4), 2), ("stroke:b", (2, 1, 3, 3), 3), ("stroke:c", (2, 1, 3, 3), 4)] {
        paint(&mut s, key, at, seed);
        looks.push(look(s.doc(), &s.blobs));
    }
    (s, looks)
}

#[test]
fn undo_after_reopening_puts_every_pixel_back() {
    let (mut s, looks) = painted();
    // One step undone, so there is something to redo as well.
    s.undo();
    let mut loaded = save(&s);
    // Saved and opened twice: the second save starts from steps that came out of a file.
    for _ in 0..2 {
        let mut again = Store::new(Value::Null);
        again.load(loaded.doc, loaded.blobs, None, loaded.history);
        assert_eq!((again.history_list().0.len(), again.history_list().1.len()), (2, 1));
        for want in [2, 1, 0] {
            assert_eq!(look(again.doc(), &again.blobs), looks[want], "undone to {want}");
            again.undo();
        }
        for want in [1, 2, 3] {
            again.redo();
            assert_eq!(look(again.doc(), &again.blobs), looks[want], "redone to {want}");
        }
        again.undo();
        loaded = save(&again);
    }
}

/// A file from 0.5.15 or earlier holds the name of the pixels and not the pixels. Newer steps still undo, and Undo stops there.
#[test]
fn undo_stops_at_a_step_whose_pixels_were_never_saved() {
    let path = |k: &[&str]| -> Vec<Seg> { k.iter().map(|k| Seg::from(*k)).collect() };
    let lost = json!({"l": "Draw pixels", "at": 1, "o": 0, "n": 0,
        "p": [Patch::replace(path(&["drawings", "p1", "pixels", "$blob"]), json!("stroke:a")).to_value()],
        "i": [Patch::replace(path(&["drawings", "p1", "width"]), json!(5)).to_value(), Patch::replace(path(&["drawings", "p1", "pixels", "$blob"]), json!("drawing:p1")).to_value()]});
    let fine = json!({"l": "Rename", "at": 2, "o": 0, "n": 0, "p": [Patch::replace(path(&["name"]), json!("Pixels")).to_value()], "i": [Patch::replace(path(&["name"]), json!("Before")).to_value()]});
    let steps = serde_json::to_vec(&json!({"v": 1, "undo": [lost, fine], "redo": []})).unwrap();
    let mut blobs = Blobs::new();
    blobs.insert("drawing:p1".to_string(), block(2, 2, 1));
    let got = fl_format::history::read_history(&doc(), &json!({"v": 1, "undo": 2, "redo": 0}), Some(&steps), None, 300, &mut blobs).unwrap();
    let labels: Vec<&str> = got.undo.iter().map(|s: &Step| s.label.as_str()).collect();
    assert_eq!(labels, ["Rename"]);
}
