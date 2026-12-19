//! Copying and moving a layer to another artboard in one step (testers, 13 Dec): the layer lands on top of the other board's
//! stack with its own drawings, a pair goes as a pair, and the cases that can't work say so.

use fl_doc::draft::produce;
use fl_doc::tl::edit::{layer_to_artboard, why_not_to_artboard};
use fl_doc::tl::Cx;
use serde_json::{json, Value};

fn doc() -> Value {
    json!({
        "id": "doc", "width": 100, "height": 100, "length": 12, "fps": 12,
        "folders": {"f1": {"id": "f1", "name": "Hair"}},
        "layers": [
            {"id": "bg", "name": "Background", "kind": "vector", "cels": [{"id": "c0", "drawingId": "v0", "start": 0, "length": 12}]},
            {"id": "ink", "name": "Ink", "kind": "vector", "folder": "f1", "clipToBelow": true, "cels": [
                {"id": "c1", "drawingId": "v1", "start": 0, "length": 6},
                {"id": "c2", "drawingId": "v1", "start": 6, "length": 6}
            ]}
        ],
        "drawings": {
            "v0": {"id": "v0", "kind": "vector", "shapes": [{"id": "s0"}]},
            "v1": {"id": "v1", "kind": "vector", "shapes": [{"id": "s1"}]}
        },
        "artboards": [
            {"id": "A", "name": "Idle", "x": 0, "y": 0},
            {"id": "B", "name": "Run", "x": 200, "y": 0, "content": {"width": 100, "height": 100, "length": 12, "layers": [
                {"id": "run1", "name": "Legs", "kind": "vector", "cels": []}
            ], "clips": [], "markers": []}},
            {"id": "V", "name": "Run square", "x": 400, "y": 0, "variationOf": "B"}
        ],
        "activeArtboard": "A"
    })
}

fn board_layers(doc: &Value, b: usize) -> Vec<Value> {
    doc["artboards"][b]["content"]["layers"].as_array().cloned().unwrap_or_default()
}

fn run(doc: &mut Value, layer: &str, board: &str, moving: bool) -> Option<Vec<String>> {
    let mut cx = Cx::default();
    let mut out = None;
    produce(doc, |d| out = layer_to_artboard(d, &mut cx, layer, board, moving));
    out
}

#[test]
fn a_copy_lands_on_top_of_the_other_board_with_drawings_of_its_own() {
    let mut d = doc();
    let made = run(&mut d, "ink", "B", false).expect("copied");
    assert_eq!(made.len(), 1);
    // The original stays.
    assert_eq!(d["layers"].as_array().unwrap().len(), 2);
    let there = board_layers(&d, 1);
    assert_eq!(there.len(), 2);
    let copy = &there[1];
    assert_eq!(copy["id"], made[0].as_str());
    assert_eq!(copy["name"], "Ink");
    // What pointed at this board's other layers stays behind.
    assert!(copy.get("folder").is_none() && copy.get("clipToBelow").is_none());
    // Both cels held the same drawing: the copy has one new drawing, shared by its two cels, not the original's.
    let cels = copy["cels"].as_array().unwrap();
    assert_eq!(cels.len(), 2);
    let nd = cels[0]["drawingId"].as_str().unwrap();
    assert_eq!(cels[1]["drawingId"], nd);
    assert_ne!(nd, "v1");
    assert_ne!(cels[0]["id"], "c1");
    // Its shapes are copies too (new ids that remember where they came from), as Duplicate layer makes them.
    assert_eq!(d["drawings"][nd]["shapes"][0]["origin"], "s1");
    assert!(d["drawings"].get("v1").is_some());
}

#[test]
fn a_move_takes_the_layer_off_this_board_and_keeps_its_drawings_alive_there() {
    let mut d = doc();
    let made = run(&mut d, "ink", "B", true).expect("moved");
    let here: Vec<&str> = d["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap()).collect();
    assert_eq!(here, vec!["bg"]);
    let there = board_layers(&d, 1);
    assert_eq!(there[1]["id"], made[0].as_str());
    let nd = there[1]["cels"][0]["drawingId"].as_str().unwrap();
    assert!(d["drawings"].get(nd).is_some(), "the moved layer's drawing is kept");
    assert!(d["drawings"].get("v1").is_none(), "the original's drawing went with it");
}

#[test]
fn a_pair_goes_as_a_pair() {
    let mut d = doc();
    let layers = d["layers"].as_array_mut().unwrap();
    layers[1]["pair"] = json!("inkpx");
    layers.push(json!({"id": "inkpx", "name": "Ink (pixels)", "kind": "pixel", "pixelSize": 1, "pair": "ink", "cels": [{"id": "c3", "drawingId": "p1", "start": 0, "length": 12}]}));
    d["drawings"]["p1"] = json!({"id": "p1", "kind": "pixel"});
    let made = run(&mut d, "ink", "B", false).expect("copied");
    assert_eq!(made.len(), 2);
    let there = board_layers(&d, 1);
    assert_eq!(there.len(), 3);
    assert_eq!(there[1]["pair"], there[2]["id"]);
    assert_eq!(there[2]["pair"], there[1]["id"]);
    // The originals are still each other's pair.
    assert_eq!(d["layers"][1]["pair"], "inkpx");
}

#[test]
fn the_cases_that_cannot_work_say_why() {
    let d = doc();
    assert!(why_not_to_artboard(&d, "ink", "B", false).is_none());
    assert!(why_not_to_artboard(&d, "ink", "A", false).is_some(), "its own board");
    assert!(why_not_to_artboard(&d, "ink", "V", false).is_some(), "a variation follows its original");
    assert!(why_not_to_artboard(&d, "ink", "gone", false).is_some());
    assert!(why_not_to_artboard(&d, "nope", "B", false).is_some());
    let mut shared = doc();
    shared["sharedLayers"] = json!(true);
    assert!(why_not_to_artboard(&shared, "ink", "B", false).is_some());
    // The last layer can be copied but not moved.
    let mut one = doc();
    one["layers"].as_array_mut().unwrap().remove(0);
    assert!(why_not_to_artboard(&one, "ink", "B", false).is_none());
    assert!(why_not_to_artboard(&one, "ink", "B", true).is_some());
    let mut d2 = one.clone();
    assert!(run(&mut d2, "ink", "B", true).is_none());
    assert_eq!(d2, one, "a refused move changes nothing");
}
