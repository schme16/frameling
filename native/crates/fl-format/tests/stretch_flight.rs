//! `stretchFlight` on an emitter: its spray stretches with it. Optional: an emitter that never says keeps no field, true survives a save
//! and a reopen, and anything else is dropped.

use fl_format::load::{load_file, Blobs};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};

const WHEN: &str = "2026-12-21T00:00:00.000Z";

fn reopened(flag: Option<Value>) -> Value {
    let mut sh = json!({"id": "e", "type": "particles", "transform": {"x": 10, "y": 10, "scaleX": 2, "scaleY": 1, "rotation": 0, "skew": 0}, "preset": "sparkle"});
    if let Some(f) = flag {
        sh["stretchFlight"] = f;
    }
    let d = json!({"format": "frameling", "version": 3, "id": "t", "name": "Sparks", "width": 64, "height": 64, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l", "name": "Sparks", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 4, "drawingId": "v"}]}],
        "drawings": {"v": {"id": "v", "kind": "vector", "shapes": [sh]}}, "clips": [], "markers": [], "swatches": []});
    let bytes = save_file(&d, &Blobs::new(), "test", WHEN, &SaveOptions::default()).expect("saves");
    load_file(&bytes).expect("opens").doc["drawings"]["v"]["shapes"][0].clone()
}

#[test]
fn an_emitter_without_it_stays_without_it() {
    assert!(reopened(None).get("stretchFlight").is_none());
}

#[test]
fn true_survives_a_save_and_a_reopen() {
    assert_eq!(reopened(Some(json!(true)))["stretchFlight"], json!(true));
}

#[test]
fn anything_else_is_dropped() {
    for odd in [json!(false), json!("yes"), json!(1)] {
        assert!(reopened(Some(odd.clone())).get("stretchFlight").is_none(), "{odd}");
    }
}
