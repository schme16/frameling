//! Sarah's report: in tile making the palette didn't carry over and wasn't saved. An open tile paints from the drawing's own palette
//! and swatches, and a change to either while it is open is kept when the tile is put away.

use fl_doc::store::{Store, UpdateOpts};
use fl_doc::tiles::ops::Tiles;
use serde_json::{json, Value};

fn doc() -> Value {
    json!({
        "format": "frameling", "version": 5, "id": "d", "name": "Tiles", "width": 64, "height": 64, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [{ "id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [] }],
        "drawings": {}, "clips": [], "markers": [],
        "palette": { "name": "Mine", "colors": ["#112233", "#445566", "#778899"] },
        "swatches": [{ "color": "#abcdef", "name": "Sky" }]
    })
}

#[test]
fn an_open_tile_uses_the_drawings_palette_and_keeps_changes_to_it() {
    let mut s = Store::new(doc());
    let mut t = Tiles::new();
    t.new_tile(&mut s, true);
    assert!(s.nested_tag().is_some(), "the tile is open");
    assert_eq!(s.doc()["palette"], doc()["palette"], "the tile shows the drawing's palette");
    assert_eq!(s.doc()["swatches"], doc()["swatches"], "and its swatches");
    let changed = json!({ "name": "Mine", "colors": ["#112233", "#445566", "#778899", "#ff0000"] });
    let p = changed.clone();
    s.update("Add a colour", move |d| { d.put_key(&[], "palette", Some(p)); }, UpdateOpts::default());
    s.update("Add a swatch", |d| { d.put_key(&[], "swatches", Some(json!([{ "color": "#abcdef", "name": "Sky" }, { "color": "#00ff00", "name": "Grass" }]))); }, UpdateOpts::default());
    t.finish_edit(&mut s);
    assert!(s.nested_tag().is_none(), "back in the drawing");
    assert_eq!(s.doc()["palette"], changed, "the new colour is kept");
    assert_eq!(s.doc()["swatches"].as_array().map(Vec::len), Some(2), "and the new swatch");
}

#[test]
fn a_tile_left_alone_changes_no_colours() {
    let mut s = Store::new(doc());
    let mut t = Tiles::new();
    t.new_tile(&mut s, true);
    t.finish_edit(&mut s);
    assert_eq!(s.doc()["palette"], doc()["palette"]);
    assert_eq!(s.doc()["swatches"], doc()["swatches"]);
}
