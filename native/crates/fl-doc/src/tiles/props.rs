//! A tile's collision, values and terrain as one bundle. While a tile is open on the canvas the bundle lives in the tile document's
//! `ext`, so changes to it undo with the drawing and land in the tileset as one step when you press Done (`src/tiles/props.ts`).

use serde_json::{Map, Value};

/// The key in the tile document's `ext`.
pub const TILE_PROPS_EXT: &str = "tiles.props";

/// A copy of what a tile carries: an object with `collision`, `data` and `terrain` where the tile has them.
pub fn props_of(t: Option<&Value>) -> Map<String, Value> {
    let mut p = Map::new();
    let Some(t) = t else { return p };
    if let Some(c) = t.get("collision").filter(|c| !c.is_null()) {
        p.insert("collision".into(), c.clone());
    }
    if let Some(d) = t.get("data").and_then(Value::as_object).filter(|d| !d.is_empty()) {
        p.insert("data".into(), Value::Object(d.clone()));
    }
    if let Some(x) = t.get("terrain").filter(|x| !x.is_null()) {
        p.insert("terrain".into(), x.clone());
    }
    p
}

/// Puts the bundle on the tile; anything the bundle leaves out is removed from the tile.
pub fn write_props(t: &mut Value, p: &Map<String, Value>) {
    let o = t.as_object_mut().expect("a tile");
    match p.get("collision").filter(|c| c.get("shapes").and_then(Value::as_array).is_some_and(|s| !s.is_empty())) {
        Some(c) => {
            o.insert("collision".into(), c.clone());
        }
        None => {
            o.shift_remove("collision");
        }
    }
    match p.get("data").filter(|d| d.as_object().is_some_and(|m| !m.is_empty())) {
        Some(d) => {
            o.insert("data".into(), d.clone());
        }
        None => {
            o.shift_remove("data");
        }
    }
    match p.get("terrain") {
        Some(x) => {
            o.insert("terrain".into(), x.clone());
        }
        None => {
            o.shift_remove("terrain");
        }
    }
}

/// The bundle kept in a tile document's `ext`, if it has one.
pub fn props_in_ext(doc: &Value) -> Option<Map<String, Value>> {
    doc.get("ext").and_then(|e| e.get(TILE_PROPS_EXT)).and_then(Value::as_object).cloned()
}
