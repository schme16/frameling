use super::*;
use fl_format::load::Blobs;
use serde_json::json;

fn clip(name: &str, start: i64, end: i64, looping: bool) -> Value {
    json!({"id": format!("clip-{name}"), "name": name, "start": start, "end": end, "loop": looping})
}

fn keys(s: &str) -> Vec<String> {
    s.chars().map(String::from).collect()
}

#[test]
fn frames_merge_until_a_cel_changes() {
    assert_eq!(runs_of(&keys("aaabcc")), vec![Run { first: 0, length: 3 }, Run { first: 3, length: 1 }, Run { first: 4, length: 2 }]);
    // the same key coming back later is a new run (it can still share a tile)
    assert_eq!(runs_of(&keys("aba")).len(), 3);
    assert!(runs_of(&[]).is_empty());
}

#[test]
fn a_hold_is_whole_ms_and_says_when_it_was_rounded() {
    assert_eq!(hold_ms(50, 100.0), (500, true));
    assert_eq!(hold_ms(1, 100.0), (10, true));
    // 7 frames at 24 fps is 291.67 ms
    assert_eq!(hold_ms(7, 24.0), (292, false));
    // never less than 1 ms
    assert_eq!(hold_ms(1, 5000.0), (1, false));
    // halves go up, like Math.round
    assert_eq!(hold_ms(1, 200.0), (5, true));
    assert_eq!(hold_ms(1, 400.0), (3, false));
}

#[test]
fn tiles_fill_rows_left_to_right() {
    assert_eq!(tile_pos(0, 8, 48, 48), (0, 0));
    assert_eq!(tile_pos(7, 8, 48, 48), (336, 0));
    assert_eq!(tile_pos(8, 8, 48, 48), (0, 48));
    assert_eq!(tile_pos(10, 8, 48, 32), (96, 32));
    assert_eq!(sheet_size(0, 8, 48, 48), (384, 48), "an empty sheet still has one row");
    assert_eq!(sheet_size(8, 8, 48, 48), (384, 48));
    assert_eq!(sheet_size(9, 8, 48, 48), (384, 96));
    assert_eq!(sheet_size(121, 8, 48, 48), (384, 16 * 48));
}

#[test]
fn clips_come_from_the_board_or_the_board_is_the_clip() {
    let doc = json!({"length": 10, "clips": [clip("a", 0, 3, true), clip("b", 4, 9, false)]});
    let c = clips_of(&doc, "Board", true);
    assert_eq!(c.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    assert!(c[0].looping && !c[1].looping);
    // one clip across the whole board takes the artboard's name, but only when the file has artboards
    let one = json!({"length": 10, "clips": [clip("wave", 0, 9, true)]});
    assert_eq!(clips_of(&one, "wave 2", true)[0].name, "wave 2");
    assert_eq!(clips_of(&one, "wave 2", false)[0].name, "wave");
    // a clip over only part of the board keeps its own name
    let part = json!({"length": 10, "clips": [clip("wave", 0, 4, true)]});
    assert_eq!(clips_of(&part, "wave 2", true)[0].name, "wave");
    // no clips: one looping animation named after the board
    let none = json!({"length": 6, "clips": []});
    assert_eq!(clips_of(&none, "idle", false), vec![PlainClip { name: "idle".into(), start: 0, end: 5, looping: true }]);
}

// ---- a small document to build from

fn px(w: usize, h: usize, set: &[(usize, usize, [u8; 4])]) -> Vec<u8> {
    let mut v = vec![0u8; w * h * 4];
    for (x, y, c) in set {
        v[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(c);
    }
    v
}

fn drawing(id: &str, w: usize, h: usize) -> Value {
    json!({"id": id, "kind": "pixel", "x": 0, "y": 0, "width": w, "height": h, "pixels": {"$blob": format!("drawing:{id}")}})
}

fn layer(id: &str, cels: Value) -> Value {
    json!({"id": id, "name": id, "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": cels})
}

fn cel(id: &str, start: i64, length: i64, drawing: &str) -> Value {
    json!({"id": id, "start": start, "length": length, "drawingId": drawing})
}

/// A 4 x 2 document, 100 fps: a body layer and an eyes layer. The eyes blink on frames 2 to 3.
fn little() -> (Value, Blobs) {
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let mut blobs = Blobs::new();
    blobs.insert("drawing:body".into(), px(4, 2, &[(0, 0, red), (1, 0, red)]));
    blobs.insert("drawing:open".into(), px(4, 2, &[(3, 1, blue)]));
    blobs.insert("drawing:shut".into(), px(4, 2, &[(2, 1, blue)]));
    let doc = json!({
        "width": 4, "height": 2, "fps": 100, "length": 6, "background": null,
        "layers": [layer("body", json!([cel("c-body", 0, 6, "body")])), layer("eyes", json!([cel("c-open", 0, 2, "open"), cel("c-shut", 2, 2, "shut"), cel("c-open2", 4, 2, "open")]))],
        "drawings": {"body": drawing("body", 4, 2), "open": drawing("open", 4, 2), "shut": drawing("shut", 4, 2)},
        "clips": [clip("idle", 0, 5, true), clip("blink", 2, 3, false)],
        "artboards": [], "folders": {},
    });
    (doc, blobs)
}

fn frames_of(meta: &Value, name: &str) -> Vec<(i64, i64, i64)> {
    meta["anims"][name]["frames"].as_array().unwrap().iter().map(|f| (f["x"].as_i64().unwrap(), f["y"].as_i64().unwrap(), f["ms"].as_i64().unwrap())).collect()
}

#[test]
fn builds_one_animation_per_clip_with_one_tile_per_look() {
    let (doc, blobs) = little();
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let names: Vec<&String> = built.meta["anims"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["idle", "blink"]);
    assert_eq!((built.meta["frameW"].as_i64(), built.meta["frameH"].as_i64()), (Some(4), Some(2)));
    // idle: open for 2 frames, shut for 2, open again (the same tile as before) for 2: 20 ms, 20 ms, 20 ms
    assert_eq!(frames_of(&built.meta, "idle"), vec![(0, 0, 20), (4, 0, 20), (0, 0, 20)]);
    // blink: the shut tile is reused, 20 ms
    assert_eq!(frames_of(&built.meta, "blink"), vec![(4, 0, 20)]);
    assert_eq!(built.meta["anims"]["idle"]["loop"], true);
    assert_eq!(built.meta["anims"]["blink"]["loop"], false);
    // two tiles of 4 x 2 on a sheet 8 wide
    assert_eq!((built.image.w, built.image.h), (32, 2));
    let open = built.image.crop(0, 0, 4, 2);
    let shut = built.image.crop(4, 0, 4, 2);
    assert_eq!(&open.px[0..4], &[255, 0, 0, 255], "body is drawn");
    assert_eq!(&open.px[(4 + 3) * 4..(4 + 3) * 4 + 4], &[0, 0, 255, 255], "open eye");
    assert_eq!(&shut.px[(4 + 2) * 4..(4 + 2) * 4 + 4], &[0, 0, 255, 255], "shut eye");
    assert_eq!(&shut.px[(4 + 3) * 4..(4 + 3) * 4 + 4], &[0, 0, 0, 0]);
}

#[test]
fn hidden_layers_and_hidden_folders_are_left_out() {
    let (mut doc, blobs) = little();
    doc["layers"][1]["visible"] = json!(false);
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    // with the eyes gone every frame is the body alone: one tile
    assert_eq!(built.image.w, 32);
    for name in ["idle", "blink"] {
        assert!(frames_of(&built.meta, name).iter().all(|f| (f.0, f.1) == (0, 0)));
    }
    assert_eq!(frames_of(&built.meta, "idle"), vec![(0, 0, 60)]);
    // a layer in a folder that is switched off
    let (mut doc, blobs) = little();
    doc["folders"] = json!({"f": {"id": "f", "name": "Ref", "visible": false, "opacity": 1}});
    doc["layers"][0]["folder"] = json!("f");
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    assert_eq!(&built.image.crop(0, 0, 4, 2).px[0..4], &[0, 0, 0, 0], "the body is not drawn");
}

#[test]
fn a_vector_layer_is_left_out_with_a_warning() {
    let (mut doc, blobs) = little();
    doc["layers"].as_array_mut().unwrap().push(json!({"id": "v", "name": "Sketch", "kind": "vector", "visible": true, "opacity": 1, "cels": [], "shapes": []}));
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    assert!(built.warnings.iter().any(|w| w.contains("Sketch") && w.contains("vector")));
}

#[test]
fn a_fading_folder_fades_as_one_picture() {
    let (mut doc, mut blobs) = little();
    // two overlapping white layers in a half-faded folder: the overlap must not be brighter than the rest
    blobs.insert("drawing:wa".into(), px(4, 2, &[(0, 0, [255, 255, 255, 255]), (1, 0, [255, 255, 255, 255])]));
    blobs.insert("drawing:wb".into(), px(4, 2, &[(1, 0, [255, 255, 255, 255]), (2, 0, [255, 255, 255, 255])]));
    doc["drawings"]["wa"] = drawing("wa", 4, 2);
    doc["drawings"]["wb"] = drawing("wb", 4, 2);
    doc["folders"] = json!({"f": {"id": "f", "name": "Ghost", "visible": true, "opacity": 0.5}});
    doc["layers"] = json!([layer("wa", json!([cel("ca", 0, 6, "wa")])), layer("wb", json!([cel("cb", 0, 6, "wb")]))]);
    doc["layers"][0]["folder"] = json!("f");
    doc["layers"][1]["folder"] = json!("f");
    doc["clips"] = json!([clip("idle", 0, 5, true)]);
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    let t = built.image.crop(0, 0, 4, 2);
    assert_eq!(&t.px[0..4], &[255, 255, 255, 128]);
    assert_eq!(&t.px[4..8], &[255, 255, 255, 128], "the overlap is as faded as the rest");
    assert_eq!(&t.px[8..12], &[255, 255, 255, 128]);
    assert_eq!(&t.px[12..16], &[0, 0, 0, 0]);
}

#[test]
fn an_offset_key_slides_its_drawing_and_is_its_own_tile() {
    let (mut doc, blobs) = little();
    doc["layers"] = json!([layer("body", json!([cel("c1", 0, 3, "body"), {"id": "c2", "start": 3, "length": 3, "drawingId": "body", "offset": {"x": 1, "y": 1}}]))]);
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    assert_eq!(frames_of(&built.meta, "idle"), vec![(0, 0, 30), (4, 0, 30)]);
    let moved = built.image.crop(4, 0, 4, 2);
    assert_eq!(&moved.px[0..4], &[0, 0, 0, 0]);
    assert_eq!(&moved.px[(4 + 1) * 4..(4 + 1) * 4 + 4], &[255, 0, 0, 255], "the body moved one across and one down");
}

#[test]
fn artboards_are_built_in_order_each_named_after_its_clip_or_itself() {
    let (mut doc, blobs) = little();
    doc["clips"] = json!([]);
    doc["sharedLayers"] = json!(true);
    doc["artboards"] = json!([
        {"id": "artboard-idle", "name": "idle", "x": 0, "y": 0},
        {"id": "artboard-wave", "name": "wave", "x": 0, "y": 0, "content": {
            "width": 4, "height": 2, "background": null, "length": 2, "layers": [],
            "cels": {"body": [cel("w1", 0, 2, "body")], "eyes": [cel("w2", 0, 2, "shut")]},
            "clips": [clip("anything", 0, 1, false)], "markers": []}}
    ]);
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    let names: Vec<&String> = built.meta["anims"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["idle", "wave"], "the open board is first, then the others, each named after its artboard");
    assert_eq!(built.meta["anims"]["wave"]["loop"], false);
}

#[test]
fn the_same_name_twice_keeps_the_first_with_a_warning() {
    let (mut doc, blobs) = little();
    doc["clips"] = json!([clip("idle", 0, 2, true), clip("idle", 3, 5, false)]);
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    assert_eq!(built.meta["anims"].as_object().unwrap().len(), 1);
    assert_eq!(built.meta["anims"]["idle"]["loop"], true);
    assert!(built.warnings.iter().any(|w| w.contains("Two clips are called \"idle\"")));
}

#[test]
fn a_document_with_no_clips_is_one_looping_idle() {
    let (mut doc, blobs) = little();
    doc["clips"] = json!([]);
    let built = build_sheet(&doc, &blobs, 8).unwrap();
    assert_eq!(built.meta["anims"].as_object().unwrap().keys().collect::<Vec<_>>(), ["idle"]);
    assert_eq!(built.meta["anims"]["idle"]["loop"], true);
}
