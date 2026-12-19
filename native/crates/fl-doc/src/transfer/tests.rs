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

/// A drawing with a 2 x 1 tile map using tiles 3 and 5 (5 flipped), from a tile set of three 2 x 2 tiles.
fn tiled(tw: u32) -> (Value, Blobs) {
    let tile = |key: u32, name: &str, d: &str| json!({"key": key, "name": name, "frames": [{"drawingId": d, "duration": 1}]});
    let px = |id: &str| json!({"id": id, "kind": "pixel", "width": tw, "height": tw, "pixels": {"$blob": format!("drawing:{id}")}});
    let doc = json!({
        "format": "frameling", "version": 5, "id": "tsrc", "name": "Village", "width": 64, "height": 48, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [{"id": "t", "name": "Ground", "kind": "tilemap", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c", "start": 0, "length": 1, "drawingId": "tm"}]}],
        "drawings": {"tm": {"id": "tm", "kind": "tilemap", "columns": 2, "rows": 1, "cells": [3, crate::tiles::cells::FLIP_X | 5]}, "p1": px("p1"), "p3": px("p3"), "p5": px("p5")},
        "tileset": {"tileWidth": tw, "tileHeight": tw, "nextKey": 6, "tiles": [tile(1, "Water", "p1"), tile(3, "Grass", "p3"), tile(5, "Path", "p5")]},
        "clips": [], "markers": [], "swatches": []
    });
    let mut blobs = Blobs::new();
    for (k, v) in [("p1", 1u8), ("p3", 3), ("p5", 5)] {
        blobs.insert(format!("drawing:{k}"), vec![v; (tw * tw * 4) as usize]);
    }
    (doc, blobs)
}

fn tile_names(store: &Store) -> Vec<String> {
    crate::tiles::model::tiles_of(store.doc()).iter().map(|t| s_or_empty(t, "name").to_string()).collect()
}

#[test]
fn a_tile_map_brings_the_tiles_it_uses_with_new_keys() {
    let (doc, blobs) = tiled(2);
    let b = take_layers(&doc, &blobs, &["t".into()]).unwrap();
    assert_eq!(b.tiles.len(), 2, "only the tiles the map uses, not Water");
    let mut store = target(1);
    put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(tile_names(&store), vec!["Grass", "Path"], "a tile set made to hold them");
    assert_eq!(crate::tiles::model::tile_size(store.doc()), (2.0, 2.0));
    let ground = layers(store.doc()).iter().find(|l| s_or_empty(l, "name") == "Ground").unwrap().clone();
    let map = fl_format::packed::drawing_cloned(store.doc(), s_or_empty(&ground["cels"][0], "drawingId")).unwrap();
    let cells = crate::tiles::model::cells_of(&map);
    let key = |name: &str| crate::tiles::model::tiles_of(store.doc()).iter().find(|t| s_or_empty(t, "name") == name).map(|t| f(t, "key") as u32).unwrap();
    assert_eq!(cells, vec![key("Grass"), crate::tiles::cells::FLIP_X | key("Path")], "the cells point at the new keys, flips kept");
    // Each tile's picture came along with its pixels.
    let grass = crate::tiles::model::find_tile(store.doc(), key("Grass")).unwrap();
    let pic = s_or_empty(&grass["frames"][0], "drawingId");
    assert_eq!(store.blobs.get(&format!("drawing:{pic}")).unwrap()[0], 3);
    assert!(store.undo_label().is_some_and(|l| l == "Bring in a layer"));
}

#[test]
fn a_second_map_from_the_same_tile_set_reuses_the_tiles_already_there() {
    let (doc, blobs) = tiled(2);
    let b = take_layers(&doc, &blobs, &["t".into()]).unwrap();
    let mut store = target(1);
    put(&mut store, &b, Fit::Longer).unwrap();
    let drawings_once = store.doc()["drawings"].as_object().unwrap().len();
    put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(tile_names(&store), vec!["Grass", "Path"], "no doubles");
    assert_eq!(store.doc()["drawings"].as_object().unwrap().len(), drawings_once + 1, "only the second map's own drawing");
}

#[test]
fn tiles_of_another_size_say_why_they_cant_come_in() {
    let (doc, blobs) = tiled(2);
    let b = take_layers(&doc, &blobs, &["t".into()]).unwrap();
    let (other, _) = tiled(4);
    let mut store = Store::new(other);
    let why = put(&mut store, &b, Fit::Longer).unwrap_err();
    assert!(why.starts_with("Its tiles are 2 by 2 and that drawing's are 4 by 4"), "{why}");
}

#[test]
fn a_tile_with_the_same_name_but_other_pixels_comes_in_as_its_own_tile() {
    let (doc, blobs) = tiled(2);
    let b = take_layers(&doc, &blobs, &["t".into()]).unwrap();
    let (mine, mut my_blobs) = tiled(2);
    my_blobs.insert("drawing:p3".into(), vec![9; 16]);
    let mut store = Store::new(mine);
    store.blobs = my_blobs;
    put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(tile_names(&store), vec!["Water", "Grass", "Path", "Grass 2"], "Path is the same and reused; this Grass is not");
}

fn foldered() -> Value {
    let (mut doc, _) = source();
    // Body sits in "Inner", which sits in "Outer"; Sky is in "Outer" directly.
    doc["folders"] = json!({"f": {"id": "f", "name": "Inner", "parent": "o", "visible": true}, "o": {"id": "o", "name": "Outer", "visible": true}});
    doc["layers"][0]["folder"] = json!("o");
    doc
}

#[test]
fn a_folder_arrives_as_a_folder_with_its_folders_and_layers() {
    let doc = foldered();
    let (_, blobs) = source();
    let b = take_folder(&doc, &blobs, "o").unwrap();
    assert_eq!(b.items.len(), 2);
    assert_eq!(b.folders.len(), 2);
    let mut store = target(6);
    store.set_ui(UiPatch { active_layer_id: Some(Some("a".into())), ..Default::default() });
    let words = put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(words, "Brought in the folder Outer from Bird.");
    let d = store.doc();
    assert_eq!(names(&store), vec!["Back", "Sky", "Body", "Front"]);
    let sky = &layers(d)[1];
    let body = &layers(d)[2];
    let outer = s_or_empty(sky, "folder");
    assert!(!outer.is_empty() && outer != "o", "a new folder");
    assert_eq!(s_or_empty(&d["folders"][outer], "name"), "Outer");
    assert!(d["folders"][outer].get("parent").is_none(), "on the stage there");
    let inner = s_or_empty(body, "folder");
    assert_eq!(s_or_empty(&d["folders"][inner], "name"), "Inner");
    assert_eq!(s_or_empty(&d["folders"][inner], "parent"), outer);
    assert!(store.undo_label().is_some_and(|l| l == "Bring in a folder"));
}

#[test]
fn what_comes_in_beside_a_layer_in_a_folder_joins_that_folder() {
    let (doc, blobs) = source();
    let b = take_layers(&doc, &blobs, &["px".into()]).unwrap();
    let mut store = target(6);
    store.update("Folder", |d| {
        d.root()["folders"] = json!({"g": {"id": "g", "name": "Trees", "visible": true}});
        d.root()["layers"][0]["folder"] = json!("g");
    }, Default::default());
    store.set_ui(UiPatch { active_layer_id: Some(Some("a".into())), ..Default::default() });
    put(&mut store, &b, Fit::Longer).unwrap();
    assert_eq!(names(&store), vec!["Back", "Sky", "Front"]);
    assert_eq!(s_or_empty(&layers(store.doc())[1], "folder"), "g", "it sits with Back in Trees");
}

#[test]
fn an_empty_or_missing_folder_says_so() {
    let mut doc = foldered();
    let (_, blobs) = source();
    assert_eq!(take_folder(&doc, &blobs, "nope").unwrap_err(), "Pick a folder first.");
    doc["folders"]["e"] = json!({"id": "e", "name": "Empty", "visible": true});
    assert!(take_folder(&doc, &blobs, "e").unwrap_err().starts_with("The folder Empty is empty"));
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
    // Leave the empty tile map out.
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

#[test]
fn a_new_drawing_starts_with_the_layer_and_the_settings_it_came_from() {
    let (mut doc, blobs) = source();
    doc["fps"] = json!(8);
    doc["background"] = Value::Null;
    doc["swatches"] = json!([{"id": "k", "name": "Beak", "color": "#fa0"}]);
    let b = take_layers(&doc, &blobs, &["px".into()]).unwrap();
    let (new, pics) = start_new(&b, &doc).unwrap();
    let ls = layers(&new);
    assert_eq!(ls.len(), 1, "just that layer, no empty one beside it");
    assert_eq!(s_or_empty(&ls[0], "name"), "Sky");
    assert_eq!(s_or_empty(&new, "name"), "Sky");
    assert_eq!((f(&new, "width"), f(&new, "height"), f(&new, "fps"), f(&new, "length")), (64.0, 48.0, 8.0, 6.0));
    assert!(new["background"].is_null(), "see-through stays see-through");
    assert_eq!(new["swatches"], doc["swatches"]);
    assert_ne!(new["id"], doc["id"]);
    let dr = s_or_empty(&ls[0]["cels"][0], "drawingId");
    assert_eq!(pics.get(&format!("drawing:{dr}")), Some(&vec![1u8, 2, 3, 4]));
}

#[test]
fn a_new_drawing_can_start_from_a_folder_a_tile_map_shapes_or_an_artboard() {
    let (_, blobs) = source();
    let doc = foldered();
    let (new, _) = start_new(&take_folder(&doc, &blobs, "o").unwrap(), &doc).unwrap();
    assert_eq!((s_or_empty(&new, "name"), layers(&new).len(), new["folders"].as_object().unwrap().len()), ("Outer", 2, 2));

    let (mut td, tb) = tiled(2);
    td["tileset"]["gridX"] = json!(1);
    let (new, _) = start_new(&take_layers(&td, &tb, &["t".into()]).unwrap(), &td).unwrap();
    assert_eq!(crate::tiles::model::tiles_of(&new).len(), 2, "only the tiles it uses");
    assert_eq!(f(&new["tileset"], "gridX"), 1.0);

    let shape = json!({"id": "r", "type": "path", "paths": [], "fill": "#ff0000", "stroke": null, "opacity": 1});
    let (new, _) = start_new(&take_shapes(&doc, &blobs, vec![shape]).unwrap(), &doc).unwrap();
    assert_eq!((s_or_empty(&new, "name"), layers(&new).len()), ("From Bird", 1));

    let b = take_board(&doc, &blobs, &crate::boards::active_id(&doc)).unwrap();
    let (new, _) = start_new(&b, &doc).unwrap();
    assert_eq!((layers(&new).len(), f(&new, "width")), (3, 64.0));
    assert!(list(&new, "artboards").is_empty(), "the artboard is the page");
}
