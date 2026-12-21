//! Drawing a tileset tile: the copies round it can show the other tiles of the set, and the tile keeps that layout when it is put back
//! and opened again.

use fl_doc::tiles::edit::{apply_tile_doc, tile_document};
use fl_doc::tiles::model::find_tile;
use fl_doc::tiles::slots::{after_flip, after_pick, layout_of, slot_name, source_doc, sources, KEY};
use serde_json::{json, Value};

fn parent() -> Value {
    let tile = |k: u32, name: &str, d: &str| json!({"key": k, "name": name, "frames": [{"drawingId": d, "duration": 1}]});
    let pic = |d: &str| json!({"id": d, "kind": "pixel", "width": 2, "height": 2, "pixels": {"$blob": format!("drawing:{d}")}});
    json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 32, "height": 32, "fps": 12, "length": 1, "layers": [], "clips": [], "markers": [],
        "drawings": {"p1": pic("p1"), "p2": pic("p2"), "p3": pic("p3")},
        "tileset": {"tileWidth": 2, "tileHeight": 2, "tiles": [tile(1, "Bench upper", "p1"), tile(2, "Bench middle", "p2"), tile(3, "Bench lower", "p3")]}})
}

fn with(mut d: Value, to: Option<Value>) -> Value {
    match to {
        Some(v) => d[KEY] = v,
        None => {
            d.as_object_mut().unwrap().remove(KEY);
        }
    }
    d
}

#[test]
fn the_other_tiles_of_the_set_can_be_picked() {
    let sub = tile_document(&parent(), 1, &mut Vec::new()).unwrap();
    assert_eq!(sources(&sub), [("tile:2".to_string(), "Bench middle".to_string()), ("tile:3".to_string(), "Bench lower".to_string())]);
    let sub = with(sub.clone(), after_pick(&sub, 8, Some("tile:3")));
    assert_eq!(layout_of(&sub)[7].board.as_deref(), Some("tile:3"));
    assert_eq!(slot_name(&sub, &layout_of(&sub)[7]), "Bench lower");
    // The slot shows that tile's own picture.
    let shown = source_doc(&sub, "tile:3");
    assert_eq!(shown["layers"][0]["cels"][0]["drawingId"], "p3");
    assert_eq!(shown["drawings"]["p3"]["pixels"]["$blob"], "drawing:p3");
}

#[test]
fn the_tile_keeps_its_layout_when_put_back_and_opened_again() {
    let mut d = parent();
    let sub = tile_document(&d, 1, &mut Vec::new()).unwrap();
    let sub = with(sub.clone(), after_pick(&sub, 2, Some("tile:2")));
    let sub = with(sub.clone(), after_flip(&sub, 2, true));
    apply_tile_doc(&mut d, 1, &sub, None);
    assert_eq!(find_tile(&d, 1).unwrap()["slots"], json!({"2": {"board": "tile:2", "flipX": true}}));
    assert!(find_tile(&d, 2).unwrap().get("slots").is_none(), "other tiles are untouched");
    // The neighbours are only carried while the tile is open.
    assert!(find_tile(&d, 1).unwrap().get("ext").is_none());
    let again = tile_document(&d, 1, &mut Vec::new()).unwrap();
    assert_eq!(layout_of(&again)[1].board.as_deref(), Some("tile:2"));
    assert!(layout_of(&again)[1].flip_x);
    // Putting every slot back removes the field.
    let back = with(again.clone(), after_pick(&again, 2, None));
    let back = with(back.clone(), after_flip(&back, 2, true));
    apply_tile_doc(&mut d, 1, &back, None);
    assert!(find_tile(&d, 1).unwrap().get("slots").is_none());
}

#[test]
fn a_pick_of_a_tile_that_is_gone_shows_this_one() {
    let mut d = parent();
    d["tileset"]["tiles"][0]["slots"] = json!({"4": {"board": "tile:9"}});
    let sub = tile_document(&d, 1, &mut Vec::new()).unwrap();
    assert!(layout_of(&sub)[3].board.is_none());
}
