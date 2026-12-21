//! `tileSlots`: which tile shows in each neighbour slot of tile mode. It is optional: an old drawing has none and stays without one, good
//! picks survive a save and a reopen, and anything odd or empty is dropped so the drawing repeats itself in every slot as before.

use fl_format::load::{load_file, Blobs};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};

const WHEN: &str = "2026-12-14T00:00:00.000Z";

fn doc(extra: Option<Value>) -> Value {
    let mut d = json!({"format": "frameling", "version": 3, "id": "t", "name": "Tiles", "width": 64, "height": 64, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    if let Some(v) = extra {
        d["tileSlots"] = v;
    }
    d
}

fn reopened(d: &Value) -> Value {
    let bytes = save_file(d, &Blobs::new(), "test", WHEN, &SaveOptions::default()).expect("saves");
    load_file(&bytes).expect("opens").doc
}

#[test]
fn an_old_drawing_has_no_field_and_stays_without_one() {
    assert!(reopened(&doc(None)).get("tileSlots").is_none());
}

#[test]
fn good_picks_survive_a_save_and_a_reopen() {
    let picks = json!({"a": {"2": {"board": "b", "flipX": true}, "9": {"flipY": true}}, "b": {"4": {"board": "a"}}});
    assert_eq!(reopened(&doc(Some(picks.clone())))["tileSlots"], picks);
}

#[test]
fn odd_and_empty_answers_are_dropped() {
    for odd in [json!(3), json!("x"), json!(null), json!([]), json!({}), json!({"a": 5}), json!({"a": {}}), json!({"a": {"2": {}}})] {
        assert!(reopened(&doc(Some(odd))).get("tileSlots").is_none());
    }
}

#[test]
fn only_real_slots_real_boards_and_true_flips_are_kept() {
    let odd = json!({"a": {"5": {"board": "b"}, "0": {"board": "b"}, "10": {"flipX": true}, "x": {"flipX": true},
        "1": {"board": "", "flipX": false, "flipY": "yes"}, "2": {"board": 7, "flipX": true}, "3": 4, "6": {"board": "c", "junk": 1}}});
    assert_eq!(reopened(&doc(Some(odd)))["tileSlots"], json!({"a": {"2": {"flipX": true}, "6": {"board": "c"}}}));
}

#[test]
fn a_tiles_own_slots_survive_a_save_and_a_reopen() {
    let mut d = doc(None);
    d["drawings"] = json!({"p1": {"id": "p1", "kind": "pixel", "width": 2, "height": 2, "pixels": {"$blob": "drawing:p1"}}});
    let slots = json!({"2": {"board": "tile:2", "flipX": true}});
    d["tileset"] = json!({"tileWidth": 2, "tileHeight": 2, "tiles": [
        {"key": 1, "name": "A", "frames": [{"drawingId": "p1", "duration": 1}], "slots": slots},
        {"key": 2, "name": "B", "frames": [{"drawingId": "p1", "duration": 1}], "slots": {"5": {"board": "x"}, "3": {}}}]});
    let mut blobs = Blobs::new();
    blobs.insert("drawing:p1".into(), vec![255u8; 16]);
    let bytes = save_file(&d, &blobs, "test", WHEN, &SaveOptions::default()).expect("saves");
    let back = load_file(&bytes).expect("opens").doc;
    assert_eq!(back["tileset"]["tiles"][0]["slots"], slots);
    assert!(back["tileset"]["tiles"][1].get("slots").is_none(), "nothing worth keeping, so no field");
}
