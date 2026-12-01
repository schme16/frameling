//! lost.rs held to what today's TypeScript gives (native/goldens/geom/lost): the causes found, the nearest frame that shows something,
//! the words, and the document after the one-click fix.

use fl_doc::lost::*;
use fl_doc::pose::Kinds;
use fl_doc::shape_kinds::ShapeBox;
use fl_doc::store::Store;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn cases() -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/lost/find.json.gz");
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    match serde_json::from_str::<Value>(&text).unwrap()["cases"].take() {
        Value::Array(a) => a,
        _ => panic!("no cases"),
    }
}

fn kind_word(k: LostKind) -> &'static str {
    match k {
        LostKind::HiddenLayer => "hidden-layer",
        LostKind::HiddenFolder => "hidden-folder",
        LostKind::ClearLayer => "clear-layer",
        LostKind::ClearFolder => "clear-folder",
        LostKind::Masked => "masked",
        LostKind::ClearShapes => "clear-shapes",
        LostKind::OffPage => "off-page",
    }
}

fn no_pixels(_: &Value) -> Option<ShapeBox> {
    None
}

fn near(a: &Value, b: &Value, what: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= 1e-9 * 1f64.max(x.abs()).max(y.abs()), "{what}: got {x}, want {y}");
        }
        (Value::Object(x), Value::Object(y)) => {
            let (mut kx, mut ky): (Vec<_>, Vec<_>) = (x.keys().collect(), y.keys().collect());
            kx.sort();
            ky.sort();
            assert_eq!(kx, ky, "{what}: keys");
            for (k, v) in x {
                near(v, &y[k], &format!("{what}.{k}"));
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{what}: length");
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                near(p, q, &format!("{what}[{i}]"));
            }
        }
        _ => assert_eq!(a, b, "{what}"),
    }
}

#[test]
fn the_causes_the_nearest_frame_and_the_words_match_today() {
    let kinds = Kinds::new();
    let env = Env { kinds: &kinds, pixel_box: &no_pixels };
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let frame = c["frame"].as_f64().unwrap();
        let got = find_lost(&c["doc"], &env, frame);
        match (&got, &c["causes"]) {
            (None, Value::Null) => {}
            (Some(g), Value::Array(w)) => {
                assert_eq!(g.len(), w.len(), "{name}: how many causes");
                for (x, y) in g.iter().zip(w) {
                    assert_eq!(kind_word(x.kind), y["kind"].as_str().unwrap(), "{name}: kind");
                    assert_eq!(x.layer_id, y["layerId"].as_str().unwrap(), "{name}: layer");
                    assert_eq!(x.folder_id.as_deref(), y["folderId"].as_str(), "{name}: folder");
                    assert_eq!(x.mask_id.as_deref(), y["maskId"].as_str(), "{name}: mask");
                    let ids: Vec<&str> = y["shapeIds"].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap()).collect()).unwrap_or_default();
                    assert_eq!(x.shape_ids.iter().map(String::as_str).collect::<Vec<_>>(), ids, "{name}: shapes");
                    let b = x.bounds.unwrap();
                    let wb = &y["bounds"];
                    for (got, key) in [(b.x, "x"), (b.y, "y"), (b.w, "w"), (b.h, "h")] {
                        assert!((got - wb[key].as_f64().unwrap()).abs() < 1e-9, "{name}: bounds {key}");
                    }
                }
            }
            _ => panic!("{name}: got {got:?}, want {:?}", c["causes"]),
        }
        let want_near = c["near"].as_f64();
        assert_eq!(nearest_shown(&c["doc"], &env, frame), want_near, "{name}: nearest frame");
        for (i, f) in c["fixes"].as_array().unwrap().iter().enumerate() {
            let cause = &got.as_ref().unwrap()[i];
            assert_eq!(lost_message(cause), f["message"].as_str().unwrap(), "{name}: words");
            assert_eq!(lost_fix_label(cause), f["label"].as_str().unwrap(), "{name}: fix label");
        }
    }
}

#[test]
fn the_one_click_fix_leaves_the_document_as_today_does() {
    let kinds = Kinds::new();
    let env = Env { kinds: &kinds, pixel_box: &no_pixels };
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let frame = c["frame"].as_f64().unwrap();
        let Some(causes) = find_lost(&c["doc"], &env, frame) else { continue };
        for (cause, f) in causes.iter().zip(c["fixes"].as_array().unwrap()) {
            let mut store = Store::new(c["doc"].clone());
            fix_lost(&mut store, &kinds, cause, frame);
            near(store.doc(), &f["doc"], &format!("{name} fix {}", kind_word(cause.kind)));
            assert_eq!(store.undo_label(), f["undo"].as_str(), "{name}: the undo step's name");
        }
    }
}
