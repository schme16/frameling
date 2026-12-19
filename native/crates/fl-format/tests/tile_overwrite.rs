//! `tileOverwrite`: what a drawing does when moved, pasted or sent tiles would land on other tiles. It is optional: a drawing that
//! never says keeps no field and uses the person's preference, a known answer survives a save and a reopen, and an odd one is dropped.

use fl_format::load::{load_file, Blobs};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};

const WHEN: &str = "2026-12-13T00:00:00.000Z";

fn doc(extra: Option<Value>) -> Value {
    let mut d = json!({"format": "frameling", "version": 3, "id": "t", "name": "Tiles", "width": 64, "height": 64, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    if let Some(v) = extra {
        d["tileOverwrite"] = v;
    }
    d
}

fn reopened(d: &Value) -> Value {
    let bytes = save_file(d, &Blobs::new(), "test", WHEN, &SaveOptions::default()).expect("saves");
    load_file(&bytes).expect("opens").doc
}

#[test]
fn an_old_drawing_has_no_field_and_stays_without_one() {
    let back = reopened(&doc(None));
    assert!(back.get("tileOverwrite").is_none());
}

#[test]
fn each_answer_survives_a_save_and_a_reopen() {
    for a in ["replace", "keep", "ask"] {
        assert_eq!(reopened(&doc(Some(json!(a))))["tileOverwrite"], a);
    }
}

#[test]
fn an_answer_nobody_knows_is_dropped_so_the_drawing_follows_the_preference() {
    for odd in [json!("sometimes"), json!(3), json!(null), json!(true)] {
        assert!(reopened(&doc(Some(odd))).get("tileOverwrite").is_none());
    }
}
