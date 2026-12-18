use super::*;
use fl_format::load::Blobs;
use serde_json::json;

fn source() -> (Value, Blobs) {
    let inst = json!({"id": "i1", "type": "instance", "symbolId": "wing", "transform": {"x": 5, "y": 6, "rotation": 0, "scaleX": 1, "scaleY": 1, "skew": 0}, "opacity": 1});
    let rect = json!({"id": "r", "type": "path", "paths": [], "fill": "#ff0000", "stroke": null, "opacity": 1});
    let doc = json!({
        "format": "frameling", "version": 5, "id": "src", "name": "Bird", "width": 64, "height": 48, "fps": 12, "length": 6, "background": "#ffffff",
        "layers": [
            {"id": "px", "name": "Sky", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 6, "drawingId": "dp"}]},
            {"id": "v", "name": "Body", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "folder": "f", "cels": [{"id": "c2", "start": 0, "length": 3, "drawingId": "dv"}, {"id": "c3", "start": 3, "length": 3, "drawingId": "dv2"}]},
            {"id": "t", "name": "Ground", "kind": "tilemap", "visible": true, "locked": false, "opacity": 1, "cels": []}
        ],
        "drawings": {
            "dp": {"id": "dp", "kind": "pixel", "width": 2, "height": 2, "pixels": {"$blob": "drawing:dp"}},
            "dv": {"id": "dv", "kind": "vector", "shapes": [inst, rect]},
            "dv2": {"id": "dv2", "kind": "vector", "shapes": []},
            "sd": {"id": "sd", "kind": "vector", "shapes": [{"id": "w", "type": "path", "paths": [], "fill": "#00f", "stroke": null, "opacity": 1}]}
        },
        "symbols": {"wing": {"id": "wing", "name": "Wing", "length": 1, "origin": {"x": 0, "y": 0}, "layers": [{"id": "sl", "name": "s", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "sc", "start": 0, "length": 1, "drawingId": "sd"}]}]}},
        "clips": [], "markers": [], "swatches": []
    });
    let mut blobs = Blobs::new();
    blobs.insert("drawing:dp".into(), vec![1u8, 2, 3, 4]);
    (doc, blobs)
}

fn target(length: u32) -> Store {
    Store::new(json!({
        "format": "frameling", "version": 5, "id": "dst", "name": "Scene", "width": 100, "height": 80, "fps": 12, "length": length, "background": "#ffffff",
        "layers": [{"id": "a", "name": "Back", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": length, "drawingId": "dv"}]},
                   {"id": "b", "name": "Front", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []}],
        "drawings": {"dv": {"id": "dv", "kind": "vector", "shapes": [{"id": "r", "type": "path", "paths": [], "fill": "#000", "stroke": null, "opacity": 1}]}},
        "clips": [], "markers": [], "swatches": []
    }))
}

fn names(store: &Store) -> Vec<String> {
    layers(store.doc()).iter().map(|l| s_or_empty(l, "name").to_string()).collect()
}

#[test]
fn layers_bring_their_drawings_symbols_and_pixels_with_new_ids_in_one_undo_step() {
    let (doc, blobs) = source();
    let b = take_layers(&doc, &blobs, &["px".into(), "v".into()]).unwrap();
    assert_eq!(b.drawings.len(), 4, "both layers' drawings and the symbol's");
    assert_eq!(b.symbols.len(), 1);
    assert_eq!(b.blobs.len(), 1);
    let mut store = target(6);
    store.set_ui(UiPatch { active_layer_id: Some(Some("a".into())), ..Default::default() });
    let words = put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(words, "Brought in 2 layers from Bird.");
    // Above the layer you were on, bottom first as they were.
    assert_eq!(names(&store), vec!["Back", "Sky", "Body", "Front"]);
    let d = store.doc();
    let body = &layers(d)[2];
    assert_ne!(s_or_empty(body, "id"), "v");
    assert!(body.get("folder").is_none(), "the folder belongs to the other drawing");
    // The target's own drawing "dv" is untouched; the copy got a new id and points at the copied symbol.
    let dv = s_or_empty(&list(body, "cels")[0], "drawingId").to_string();
    assert_ne!(dv, "dv");
    let copy = fl_format::packed::drawing_cloned(d, &dv).unwrap();
    let sym = s_or_empty(&list(&copy, "shapes")[0], "symbolId").to_string();
    assert_ne!(sym, "wing");
    let sd = s_or_empty(&list(&d["symbols"][&sym], "layers")[0]["cels"][0], "drawingId").to_string();
    assert!(fl_format::packed::drawing_cloned(d, &sd).is_some(), "the symbol's own drawing came too");
    assert_eq!(list(&fl_format::packed::drawing_cloned(d, "dv").unwrap(), "shapes").len(), 1);
    // The pixels are there under the new drawing's name.
    let sky = &layers(d)[1];
    let dp = s_or_empty(&list(sky, "cels")[0], "drawingId").to_string();
    let key = fl_format::packed::drawing_cloned(d, &dp).unwrap()["pixels"]["$blob"].as_str().unwrap().to_string();
    assert_eq!(key, format!("drawing:{dp}"));
    assert_eq!(store.blobs.get(&key).map(Vec::as_slice), Some(&[1u8, 2, 3, 4][..]));
    assert_eq!(store.ui().active_layer_id.as_deref(), Some(s_or_empty(body, "id")));
    store.undo();
    assert_eq!(names(&store), vec!["Back", "Front"]);
}

#[test]
fn a_longer_layer_makes_the_animation_longer_or_is_cut_to_fit() {
    let (doc, blobs) = source();
    let b = take_layers(&doc, &blobs, &["v".into()]).unwrap();
    let mut store = target(4);
    assert!(runs_long(&b, store.doc()));
    let words = put(&mut store, &b, Fit::Longer).unwrap();
    assert!(words.ends_with("The animation is now 6 frames long, to fit."), "{words}");
    assert_eq!(f(store.doc(), "length"), 6.0);
    let mut store = target(4);
    put(&mut store, &b, Fit::Cut).unwrap();
    assert_eq!(f(store.doc(), "length"), 4.0);
    let body = layers(store.doc()).iter().find(|l| s(l, "name") == Some("Body")).unwrap();
    let spans: Vec<(f64, f64)> = list(body, "cels").iter().map(|c| (f(c, "start"), f(c, "length"))).collect();
    assert_eq!(spans, vec![(0.0, 3.0), (3.0, 1.0)]);
}

#[test]
fn a_tile_map_says_why_it_stays() {
    let (doc, blobs) = source();
    let why = take_layers(&doc, &blobs, &["t".into()]).unwrap_err();
    assert!(why.starts_with("Ground is a tile map"), "{why}");
}

#[test]
fn shapes_land_on_the_drawing_you_are_on_or_on_a_layer_of_their_own() {
    let (doc, blobs) = source();
    let shapes = list(&fl_format::packed::drawing_cloned(&doc, "dv").unwrap(), "shapes").to_vec();
    let b = take_shapes(&doc, &blobs, shapes).unwrap();
    assert_eq!(b.symbols.len(), 1);
    let mut store = target(6);
    store.set_ui(UiPatch { active_layer_id: Some(Some("a".into())), ..Default::default() });
    put(&mut store, &b, Fit::Longer).unwrap();
    let dv = fl_format::packed::drawing_cloned(store.doc(), "dv").unwrap();
    let ids: Vec<&str> = list(&dv, "shapes").iter().map(|x| s_or_empty(x, "id")).collect();
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[0], "r");
    assert!(ids[1] != "i1" && ids[2] != "r", "the copies get new ids");
    // On an empty layer they get a layer of their own.
    let mut store = target(6);
    store.set_ui(UiPatch { active_layer_id: Some(Some("b".into())), ..Default::default() });
    let words = put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(words, "Brought in 2 shapes from Bird, on a layer of their own.");
    assert_eq!(names(&store), vec!["Back", "Front", "From Bird"]);
}

#[test]
fn an_artboard_comes_in_beside_the_others_with_its_own_drawings() {
    let (doc, blobs) = source();
    let mut doc = doc;
    // Leave the tile map out: it can't travel.
    doc["layers"].as_array_mut().unwrap().pop();
    let b = take_board(&doc, &blobs, &crate::boards::active_id(&doc)).unwrap();
    let mut store = target(6);
    let words = put(&mut store, &b, Fit::Longer).unwrap();
    assert!(words.starts_with("Brought in the artboard Artboard"), "{words}");
    let boards = list(store.doc(), "artboards");
    assert_eq!(boards.len(), 2);
    let c = &boards[1]["content"];
    assert_eq!(f(c, "width"), 64.0);
    assert_eq!(list(c, "layers").len(), 2);
    assert_ne!(s_or_empty(&list(c, "layers")[1]["cels"][0], "drawingId"), "dv");
    // The open artboard is still the one you were on.
    assert_eq!(names(&store), vec!["Back", "Front"]);
}
