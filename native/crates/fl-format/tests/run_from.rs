//! `runFrom` on a key: how many frames its emitters had already run when it began. Optional: a key that never says keeps no field, a
//! number survives a save and a reopen, and anything else is dropped (the key then starts its emitters from its first frame).

use fl_format::load::{load_file, Blobs};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};

const WHEN: &str = "2026-12-21T00:00:00.000Z";

fn reopened(run: Option<Value>) -> Value {
    let mut cel = json!({"id": "c2", "start": 4, "length": 4, "drawingId": "v"});
    if let Some(r) = run {
        cel["runFrom"] = r;
    }
    let d = json!({"format": "frameling", "version": 3, "id": "t", "name": "Sparks", "width": 64, "height": 64, "fps": 12, "length": 8, "background": "#ffffff",
        "layers": [{"id": "l", "name": "Sparks", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 4, "drawingId": "v"}, cel]}],
        "drawings": {"v": {"id": "v", "kind": "vector", "shapes": []}}, "clips": [], "markers": [], "swatches": []});
    let bytes = save_file(&d, &Blobs::new(), "test", WHEN, &SaveOptions::default()).expect("saves");
    load_file(&bytes).expect("opens").doc["layers"][0]["cels"][1].clone()
}

#[test]
fn a_key_without_it_stays_without_it() {
    assert!(reopened(None).get("runFrom").is_none());
}

#[test]
fn a_number_survives_a_save_and_a_reopen() {
    assert_eq!(reopened(Some(json!(4)))["runFrom"], json!(4));
}

#[test]
fn nonsense_is_dropped() {
    for odd in [json!("4"), json!(-3), json!(0), json!(null)] {
        assert!(reopened(Some(odd.clone())).get("runFrom").is_none(), "{odd}");
    }
}
