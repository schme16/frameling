//! Tile actions on the store, each one undo step with a plain-words label (`src/tiles/ops.ts`, `tileEdit.ts`). Anything that changes the
//! whole document first puts away a tile that's open for editing, so the change lands in the document and not in the tile.

use super::data;
use super::edit::{apply_tile_doc, key_of_tag, tile_document};
use super::model::{self, find_tile, tile_index, tiles_of};
use super::selection;
use super::props::{props_of, write_props, TILE_PROPS_EXT};
use super::shapes::{clean_collision, shapes_of, whole_tile_box, Shape};
use super::terrain::{self, Mode};
use super::ui::{ShapeMode, TileUi};
use crate::doc::{find_layer, uid, BlobCopy, DEFAULT_TILE_SIZE};
use crate::jv::{f, f_or, list, num, s};
use crate::path;
use crate::store::{Store, UiPatch, UpdateOpts};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// What the tile workspace remembers between actions, apart from the document.
#[derive(Default)]
pub struct Tiles {
    pub ui: TileUi,
    /// What to say to the person (a toast): what an action that did a lot says it did.
    pub says: Vec<String>,
    /// Panels an action asks to bring up, by id.
    pub panels: Vec<String>,
    /// How things were before a tile was opened.
    back: Back,
    root: RefCell<(u64, Option<Rc<Value>>)>,
}

#[derive(Default, Clone, Copy)]
struct Back {
    tile_mode: bool,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
}

fn apply_made(store: &mut Store, made: Vec<BlobCopy>) {
    for m in made {
        m.apply(&mut store.blobs);
    }
}

fn unique_layer_name(doc: &Value, base: &str) -> String {
    let names: Vec<&str> = list(doc, "layers").iter().filter_map(|l| s(l, "name")).collect();
    if !names.contains(&base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let c = format!("{base} {n}");
        if !names.contains(&c.as_str()) {
            return c;
        }
        n += 1;
    }
}

/// A pixel size for a new tilemap layer: the pixel layers' one, else about 20 tiles across the stage.
pub fn tilemap_pixel_size(doc: &Value) -> f64 {
    for l in list(doc, "layers").iter().rev() {
        if matches!(s(l, "kind"), Some("pixel" | "tilemap")) {
            return f(l, "pixelSize");
        }
    }
    let tw = doc.get("tileset").map(|t| f_or(t, "tileWidth", DEFAULT_TILE_SIZE)).unwrap_or(DEFAULT_TILE_SIZE);
    1f64.max(super::cells::js_round(f(doc, "width") / (tw * 20.0)))
}

fn tile_layer(name: &str, ps: f64) -> Value {
    json!({"id": uid("l"), "name": name, "kind": "tilemap", "pixelSize": num(1f64.max(super::cells::js_round(ps))), "visible": true, "locked": false, "opacity": 1, "cels": []})
}

impl Tiles {
    pub fn new() -> Tiles {
        Tiles::default()
    }

    /// A new drawing was opened: a tile key means something only in its own drawing's tileset.
    pub fn fresh(&mut self) {
        self.ui.brush = 0;
        self.ui.flags = 0;
        self.ui.size_form = false;
        self.ui.value_form = false;
        self.ui.terrain = 0;
    }

    fn say(&mut self, words: String) {
        self.says.push(words);
    }

    /// The document as it would be saved, with a tile that is open merged in (worked out once for each change).
    pub fn with_root<R>(&self, store: &Store, f: impl FnOnce(&Value) -> R) -> R {
        if store.nested_tag().is_none() {
            return f(store.doc());
        }
        let stamp = store.stamp();
        let mut c = self.root.borrow_mut();
        if c.0 != stamp || c.1.is_none() {
            *c = (stamp, Some(Rc::new(store.root_doc().into_owned())));
        }
        let rc = c.1.clone().expect("just made");
        drop(c);
        f(&rc)
    }

    pub fn editing_key(&self, store: &Store) -> u32 {
        key_of_tag(store.nested_tag())
    }

    // ------------------------------------------------------------ the layer

    /// Adds a tilemap layer above `above` (the active layer when None; the top when `Some(None)`) and makes it active. Makes the tileset if needed.
    pub fn add_tilemap_layer(&mut self, store: &mut Store, above: Option<Option<&str>>) -> String {
        self.leave_edit(store);
        let above = match above {
            Some(a) => a.map(str::to_string),
            None => store.ui().active_layer_id.clone(),
        };
        let layer = tile_layer(&unique_layer_name(store.doc(), "Tiles"), tilemap_pixel_size(store.doc()));
        let id = s(&layer, "id").unwrap_or("").to_string();
        store.update(
            "Add tilemap layer",
            |d| {
                model::ensure_tileset(d.root(), None, None);
                let at = above.as_deref().and_then(|a| list(d.doc(), "layers").iter().position(|l| s(l, "id") == Some(a)));
                if let Some(Value::Array(ls)) = d.at(&path!["layers"]) {
                    let i = at.map_or(ls.len(), |i| i + 1);
                    ls.insert(i, layer.clone());
                }
            },
            UpdateOpts::default(),
        );
        store.set_ui(UiPatch { active_layer_id: Some(Some(id.clone())), tool: Some("tile-brush".into()), ..Default::default() });
        id
    }

    // ------------------------------------------------------------ the tileset

    /// Adds an empty tile after the brush tile (or at the end), picks it as the brush, and returns its key.
    pub fn new_tile(&mut self, store: &mut Store, open: bool) -> u32 {
        self.leave_edit(store);
        let after = self.ui.brush;
        let mut made = Vec::new();
        let mut key = 0;
        store.update(
            "New tile",
            |d| {
                let has = find_tile(d.doc(), after).is_some();
                key = model::add_tile(d.root(), &mut made, None, None, has.then_some(after));
            },
            UpdateOpts::default(),
        );
        apply_made(store, made);
        self.ui.brush = key;
        self.ui.flags = 0;
        if open {
            self.edit_tile(store, key);
        }
        key
    }

    pub fn duplicate_tile(&mut self, store: &mut Store, key: u32) -> u32 {
        self.leave_edit(store);
        let mut made_blobs = Vec::new();
        let mut made = 0;
        let blobs = store.blobs.clone();
        store.update("Duplicate tile", |d| made = model::duplicate_tile(d.root(), &blobs, &mut made_blobs, key).unwrap_or(0), UpdateOpts::default());
        apply_made(store, made_blobs);
        if made != 0 {
            self.ui.brush = made;
        }
        made
    }

    /// Flips the tile's own picture (and its shapes and terrain edges), so it shows flipped everywhere it's used.
    pub fn flip_tile(&mut self, store: &mut Store, key: u32, across: bool) -> bool {
        self.leave_edit(store);
        let mut made_blobs = Vec::new();
        let mut done = false;
        let blobs = store.blobs.clone();
        let label = if across { "Flip tile across" } else { "Flip tile up and down" };
        store.update(label, |d| done = model::flip_tile(d.root(), &blobs, &mut made_blobs, key, across), UpdateOpts::default());
        apply_made(store, made_blobs);
        done
    }

    /// A flipped copy just after the tile, picked as the brush. Returns the copy's key (0 when there was no tile).
    pub fn duplicate_flipped(&mut self, store: &mut Store, key: u32, across: bool) -> u32 {
        self.leave_edit(store);
        let mut made_blobs = Vec::new();
        let mut made = 0;
        let blobs = store.blobs.clone();
        store.update("Duplicate tile flipped", |d| made = model::duplicate_flipped(d.root(), &blobs, &mut made_blobs, key, across).unwrap_or(0), UpdateOpts::default());
        apply_made(store, made_blobs);
        if made != 0 {
            self.ui.brush = made;
        }
        made
    }

    pub fn delete_tile(&mut self, store: &mut Store, key: u32) -> bool {
        self.leave_edit(store);
        let Some(i) = tile_index(store.doc(), key) else { return false };
        let name = s(&tiles_of(store.doc())[i], "name").unwrap_or("").to_string();
        let mut cleared = 0;
        store.update(&format!("Delete tile \"{name}\""), |d| cleared = model::delete_tile(d.root(), key).map_or(0, |c| c), UpdateOpts::default());
        let left = tiles_of(store.doc());
        self.ui.brush = if left.is_empty() { 0 } else { f(&left[i.min(left.len() - 1)], "key") as u32 };
        if cleared > 0 {
            self.say(format!("Deleted \"{name}\" and cleared the {cleared} place{} it was used. Undo brings it all back.", if cleared == 1 { "" } else { "s" }));
        }
        true
    }

    /// The keys of the tiles in the set, in order.
    pub fn order(&self, store: &Store) -> Vec<u32> {
        self.with_root(store, |r| tiles_of(r).iter().map(|t| f(t, "key") as u32).collect())
    }

    /// What the tile actions work on right now: the chosen group, else the tile you paint with.
    pub fn targets(&self, store: &Store) -> Vec<u32> {
        self.ui.sel.targets(&self.order(store), self.ui.brush)
    }

    /// Those of `keys` that are in the set, in the order of the set, each once.
    fn present(store: &Store, keys: &[u32]) -> Vec<u32> {
        tiles_of(store.doc()).iter().map(|t| f(t, "key") as u32).filter(|k| keys.contains(k)).collect()
    }

    /// A copy of each tile, each just after its original, in one undo step ("Duplicate 3 tiles"; `flip` makes them mirrored: across
    /// or up and down). The copies become the chosen group and the last one the brush. Returns the copies' keys.
    pub fn duplicate_tiles(&mut self, store: &mut Store, keys: &[u32], flip: Option<bool>) -> Vec<u32> {
        let keys = Self::present(store, keys);
        if keys.len() < 2 {
            let one = keys.first().copied().unwrap_or(0);
            let made = match flip {
                Some(across) => self.duplicate_flipped(store, one, across),
                None => self.duplicate_tile(store, one),
            };
            return if made == 0 { Vec::new() } else { vec![made] };
        }
        self.leave_edit(store);
        let tail = match flip {
            None => "",
            Some(true) => " flipped across",
            Some(false) => " flipped up and down",
        };
        let label = selection::many_label("Duplicate", keys.len(), tail);
        let (mut made_blobs, mut made) = (Vec::new(), Vec::new());
        let blobs = store.blobs.clone();
        store.update(
            &label,
            |d| {
                for k in &keys {
                    let copy = match flip {
                        Some(across) => model::duplicate_flipped(d.root(), &blobs, &mut made_blobs, *k, across),
                        None => model::duplicate_tile(d.root(), &blobs, &mut made_blobs, *k),
                    };
                    made.extend(copy);
                }
            },
            UpdateOpts::default(),
        );
        apply_made(store, made_blobs);
        if let Some(last) = made.last().copied() {
            self.ui.brush = last;
            let order = self.order(store);
            self.ui.sel.set(&order, &made, last);
        }
        made
    }

    /// Flips each tile itself, in one undo step ("Flip 3 tiles across"). Returns how many were flipped.
    pub fn flip_tiles(&mut self, store: &mut Store, keys: &[u32], across: bool) -> usize {
        let keys = Self::present(store, keys);
        if keys.len() < 2 {
            return keys.first().map_or(0, |k| self.flip_tile(store, *k, across) as usize);
        }
        self.leave_edit(store);
        let (mut made_blobs, mut n) = (Vec::new(), 0);
        let blobs = store.blobs.clone();
        let label = selection::many_label("Flip", keys.len(), if across { " across" } else { " up and down" });
        store.update(&label, |d| n = keys.iter().filter(|k| model::flip_tile(d.root(), &blobs, &mut made_blobs, **k, across)).count(), UpdateOpts::default());
        apply_made(store, made_blobs);
        n
    }

    /// Deletes each tile, in one undo step ("Delete 3 tiles"), and says once how many places on maps were emptied. Returns how many went.
    pub fn delete_tiles(&mut self, store: &mut Store, keys: &[u32]) -> usize {
        let keys = Self::present(store, keys);
        if keys.len() < 2 {
            return keys.first().map_or(0, |k| self.delete_tile(store, *k) as usize);
        }
        self.leave_edit(store);
        let first = tile_index(store.doc(), keys[0]).unwrap_or(0);
        let mut cleared = 0;
        store.update(&selection::many_label("Delete", keys.len(), ""), |d| cleared = keys.iter().map(|k| model::delete_tile(d.root(), *k).unwrap_or(0)).sum(), UpdateOpts::default());
        let left = tiles_of(store.doc());
        self.ui.brush = if left.is_empty() { 0 } else { f(&left[first.min(left.len() - 1)], "key") as u32 };
        self.ui.sel.clear();
        if cleared > 0 {
            self.say(format!("Deleted {} tiles and cleared the {cleared} place{} they were used. Undo brings it all back.", keys.len(), if cleared == 1 { "" } else { "s" }));
        }
        keys.len()
    }

    pub fn move_tile(&mut self, store: &mut Store, key: u32, to: i64) -> bool {
        self.leave_edit(store);
        let mut ok = false;
        store.update("Move tile", |d| ok = model::move_tile(d.root(), key, to), UpdateOpts::default());
        ok
    }

    pub fn rename_tile(&mut self, store: &mut Store, key: u32, name: &str) -> bool {
        let editing = self.editing_key(store) == key;
        self.leave_edit(store);
        let mut ok = false;
        store.update("Rename tile", |d| ok = model::rename_tile(d.root(), key, name), UpdateOpts::default());
        if editing {
            self.edit_tile(store, key);
        }
        ok
    }

    pub fn set_tile_size(&mut self, store: &mut Store, w: f64, h: f64) -> bool {
        self.leave_edit(store);
        let (mut made, blobs, mut ok) = (Vec::new(), store.blobs.clone(), false);
        store.update("Change tile size", |d| ok = model::set_tile_size(d.root(), &blobs, &mut made, w, h), UpdateOpts::default());
        apply_made(store, made);
        ok
    }

    /// Moves the tile grid: where a tile edge sits from the stage's top-left corner, in art pixels. One undo step.
    pub fn set_tile_grid(&mut self, store: &mut Store, x: f64, y: f64) -> bool {
        self.leave_edit(store);
        let mut ok = false;
        store.update("Move tile grid", |d| ok = model::set_tile_grid(d.root(), x, y), UpdateOpts::default());
        ok
    }

    /// The tile size and the grid start together, from the Tileset panel's form: one undo step.
    pub fn set_tile_settings(&mut self, store: &mut Store, w: f64, h: f64, gx: f64, gy: f64) -> bool {
        self.leave_edit(store);
        let (mut made, blobs, mut ok) = (Vec::new(), store.blobs.clone(), false);
        store.update(
            "Change tile settings",
            |d| {
                let a = model::set_tile_size(d.root(), &blobs, &mut made, w, h);
                let b = model::set_tile_grid(d.root(), gx, gy);
                ok = a || b;
            },
            UpdateOpts::default(),
        );
        apply_made(store, made);
        ok
    }

    /// Picks the tile the tile tools paint with. On a tilemap layer, also switches to the tile brush if no tile tool is on.
    pub fn pick_tile(&mut self, store: &mut Store, key: u32) {
        self.ui.brush = key;
        let layer = find_layer(store.doc(), store.ui().active_layer_id.as_deref());
        if layer.is_some_and(|l| s(l, "kind") == Some("tilemap")) && !store.ui().tool.starts_with("tile-") {
            store.set_ui(UiPatch { tool: Some("tile-brush".into()), ..Default::default() });
        }
    }

    // ------------------------------------------------------------ shapes, values and terrain

    /// What a tile carries right now, including changes made while it's open on the canvas.
    pub fn tile_props(&self, store: &Store, key: u32) -> Map<String, Value> {
        self.with_root(store, |r| props_of(find_tile(r, key)))
    }

    /// Changes what a tile carries (shapes, values, terrain). While the tile is open on the canvas the change goes into the open tile, so it
    /// undoes with the drawing and lands with Done; otherwise it goes straight into the tileset.
    pub fn update_tile_props(&mut self, store: &mut Store, key: u32, label: &str, mutate: impl FnOnce(&mut Map<String, Value>)) -> bool {
        if self.editing_key(store) == key {
            let mut next = props_of(store.doc().get("ext").and_then(|e| e.get(TILE_PROPS_EXT)));
            mutate(&mut next);
            let mut ext = store.doc().get("ext").and_then(Value::as_object).cloned().unwrap_or_default();
            ext.insert(TILE_PROPS_EXT.into(), Value::Object(next));
            store.update(label, |d| void(d.put_key(&path![], "ext", Some(Value::Object(ext)))), UpdateOpts::default());
            return true;
        }
        if find_tile(store.doc(), key).is_none() {
            return false;
        }
        store.update(
            label,
            |d| {
                let Some(i) = tile_index(d.doc(), key) else { return };
                if let Some(t) = d.at(&path!["tileset", "tiles", i]) {
                    let mut next = props_of(Some(t));
                    mutate(&mut next);
                    write_props(t, &next);
                }
            },
            UpdateOpts::default(),
        );
        true
    }

    /// Changes the tileset's own lists (values, terrains), putting a tile that is open away first and opening it again after.
    fn change_tileset(&mut self, store: &mut Store, label: &str, f: impl FnOnce(&mut Value)) {
        self.change_tileset_with(store, label, UpdateOpts::default(), f);
    }

    fn change_tileset_with(&mut self, store: &mut Store, label: &str, opts: UpdateOpts, f: impl FnOnce(&mut Value)) {
        let editing = self.editing_key(store);
        self.leave_edit(store);
        store.update(label, |d| f(d.root()), opts);
        if editing != 0 && find_tile(store.doc(), editing).is_some() {
            self.edit_tile(store, editing);
        }
    }

    /// Opens a tile's shape on the canvas with the Collision tool.
    pub fn draw_shape(&mut self, store: &mut Store, key: u32, mode: ShapeMode) -> bool {
        if !self.with_root(store, |r| find_tile(r, key).is_some()) {
            return false;
        }
        if !self.edit_tile(store, key) {
            return false;
        }
        self.ui.shape_mode = mode;
        store.set_ui(UiPatch { tool: Some("tile-shape".into()), ..Default::default() });
        true
    }

    pub fn set_shapes(&mut self, store: &mut Store, key: u32, shapes: Vec<Shape>, label: &str) -> bool {
        self.update_tile_props(store, key, label, |p| {
            let one_way = p.get("collision").and_then(|c| c.get("oneWay")).is_some_and(|v| v == &Value::Bool(true));
            match clean_collision(&shapes, one_way) {
                Some(c) => {
                    p.insert("collision".into(), c);
                }
                None => {
                    p.shift_remove("collision");
                }
            }
        })
    }

    pub fn add_shape(&mut self, store: &mut Store, key: u32, shape: Shape) -> bool {
        let mut shapes = shapes_of(self.tile_props(store, key).get("collision"));
        shapes.push(shape);
        self.set_shapes(store, key, shapes, "Add collision shape")
    }

    /// Makes the whole tile solid: one box covering it.
    pub fn solid_tile(&mut self, store: &mut Store, key: u32) -> bool {
        let Some((tw, th)) = self.with_root(store, |r| r.get("tileset").filter(|t| t.is_object()).map(|t| (f(t, "tileWidth"), f(t, "tileHeight")))) else { return false };
        self.set_shapes(store, key, vec![whole_tile_box(tw, th)], "Make the tile solid")
    }

    pub fn clear_shapes(&mut self, store: &mut Store, key: u32) -> bool {
        self.update_tile_props(store, key, "Clear collision shapes", |p| void(p.shift_remove("collision")))
    }

    pub fn set_one_way(&mut self, store: &mut Store, key: u32, on: bool) -> bool {
        self.update_tile_props(store, key, if on { "Make the tile a one-way platform" } else { "Make the tile solid from every side" }, |p| {
            if let Some(c) = p.get_mut("collision").and_then(Value::as_object_mut) {
                if on {
                    c.insert("oneWay".into(), Value::Bool(true));
                } else {
                    c.shift_remove("oneWay");
                }
            }
        })
    }

    pub fn add_value(&mut self, store: &mut Store, name: &str, ty: &str) -> String {
        let mut made = String::new();
        self.change_tileset(store, "Add a custom value", |d| {
            model::ensure_tileset(d, None, None);
            made = data::add_data_layer(&mut d["tileset"], name, ty);
        });
        made
    }

    pub fn remove_value(&mut self, store: &mut Store, name: &str) {
        self.change_tileset(store, &format!("Remove the value \"{name}\""), |d| void(d.get_mut("tileset").is_some_and(|t| data::remove_data_layer(t, name))));
    }

    pub fn rename_value(&mut self, store: &mut Store, from: &str, to: &str) -> bool {
        let mut ok = false;
        self.change_tileset(store, "Rename a custom value", |d| ok = d.get_mut("tileset").is_some_and(|t| data::rename_data_layer(t, from, to)));
        ok
    }

    pub fn retype_value(&mut self, store: &mut Store, name: &str, ty: &str) {
        self.change_tileset(store, "Change what a value holds", |d| void(d.get_mut("tileset").is_some_and(|t| data::retype_data_layer(t, name, ty))));
    }

    /// Sets a tile's value; an empty text for a number or text clears it.
    pub fn set_tile_value(&mut self, store: &mut Store, key: u32, name: &str, raw: &Value) -> bool {
        let Some(ty) = self.with_root(store, |r| r.get("tileset").and_then(|t| list(t, "dataLayers").iter().find(|l| s(l, "name") == Some(name)).map(|l| s(l, "type").unwrap_or("int").to_string()))) else { return false };
        if raw.as_str() == Some("") && ty != "string" {
            return self.update_tile_props(store, key, &format!("Clear \"{name}\""), |p| {
                if let Some(d) = p.get_mut("data").and_then(Value::as_object_mut) {
                    d.shift_remove(name);
                    if d.is_empty() {
                        p.shift_remove("data");
                    }
                }
            });
        }
        let Some(v) = data::coerce_data(&ty, raw) else { return false };
        self.update_tile_props(store, key, &format!("Set \"{name}\""), |p| {
            let mut d = p.get("data").and_then(Value::as_object).cloned().unwrap_or_default();
            d.insert(name.to_string(), v);
            p.insert("data".into(), Value::Object(d));
        })
    }

    pub fn add_terrain(&mut self, store: &mut Store, name: Option<&str>) -> u32 {
        let mut id = 0;
        self.change_tileset(store, "Add a terrain", |d| {
            model::ensure_tileset(d, None, None);
            id = terrain::add_terrain(&mut d["tileset"], name, None);
        });
        self.ui.terrain = id;
        id
    }

    pub fn delete_terrain(&mut self, store: &mut Store, id: u32) {
        let left: Vec<u32> = self.with_root(store, |r| r.get("tileset").map(|t| list(t, "terrains").iter().map(|x| f(x, "id") as u32).filter(|x| *x != id).collect()).unwrap_or_default());
        self.change_tileset(store, "Delete a terrain", |d| void(d.get_mut("tileset").map(|t| terrain::delete_terrain(t, id))));
        if self.ui.terrain == id {
            self.ui.terrain = left.first().copied().unwrap_or(0);
        }
    }

    pub fn rename_terrain(&mut self, store: &mut Store, id: u32, name: &str) -> bool {
        let mut ok = false;
        self.change_tileset(store, "Rename a terrain", |d| ok = d.get_mut("tileset").is_some_and(|t| terrain::rename_terrain(t, id, name)));
        ok
    }

    pub fn recolour_terrain(&mut self, store: &mut Store, id: u32, colour: &str) -> bool {
        let mut ok = false;
        self.change_tileset(store, "Change a terrain colour", |d| ok = d.get_mut("tileset").is_some_and(|t| terrain::recolour_terrain(t, id, colour)));
        ok
    }

    /// A terrain's colour while it is being dragged: every step shows at once, and the steps of one drag are one Undo step.
    pub fn recolour_terrain_live(&mut self, store: &mut Store, id: u32, colour: &str) -> bool {
        let mut ok = false;
        let opts = UpdateOpts { coalesce: Some(format!("terrain-colour-{id}")), ..Default::default() };
        self.change_tileset_with(store, "Change a terrain colour", opts, |d| ok = d.get_mut("tileset").is_some_and(|t| terrain::recolour_terrain(t, id, colour)));
        ok
    }

    pub fn set_terrain_mode(&mut self, store: &mut Store, mode: Mode) {
        self.change_tileset(store, "Change how terrain edges match", |d| {
            model::ensure_tileset(d, None, None);
            let o = d["tileset"].as_object_mut().expect("a tileset");
            if mode == Mode::CornersAndSides {
                o.shift_remove("terrainMode");
            } else {
                o.insert("terrainMode".into(), json!(mode.id()));
            }
        });
    }

    /// Says which terrain a tile is made of (None: none).
    pub fn set_terrain_of(&mut self, store: &mut Store, key: u32, id: Option<u32>) -> bool {
        self.update_tile_props(store, key, if id.is_none() { "Take the tile out of its terrain" } else { "Put the tile in a terrain" }, |p| match id {
            None => void(p.shift_remove("terrain")),
            Some(id) => {
                let bits = terrain::bits_of(p.get("terrain"));
                p.insert("terrain".into(), terrain::terrain_value(id, bits.into_iter().collect()));
            }
        })
    }

    /// Sets what touches one side or corner of a tile (None: nothing).
    pub fn set_edge(&mut self, store: &mut Store, key: u32, bit: &str, id: Option<u32>) -> bool {
        self.update_tile_props(store, key, "Change a tile edge", |p| {
            let Some(own) = p.get("terrain").map(|t| f(t, "id") as u32) else { return };
            let mut bits = terrain::bits_of(p.get("terrain"));
            match id {
                None => void(bits.shift_remove(bit)),
                Some(id) => void(bits.insert(bit.to_string(), json!(id))),
            }
            p.insert("terrain".into(), terrain::terrain_value(own, bits));
        })
    }

    /// Works out a tile's edges from its picture (see `terrain::guess_bits`). The tile's first frame is the one looked at.
    pub fn guess_edges(&mut self, store: &mut Store, key: u32) -> bool {
        let own = self.tile_props(store, key).get("terrain").map(|t| f(t, "id") as u32);
        let guess = self.with_root(store, |r| {
            let ts = r.get("tileset")?;
            let tile = find_tile(r, key)?;
            let d = model::tile_drawing_at(r, tile, 0.0)?;
            let (tw, th) = (f(ts, "tileWidth") as usize, f(ts, "tileHeight") as usize);
            let px = super::edit::grid_pixels(d, &store.blobs, tw, th);
            Some(terrain::guess_bits(&px, tw, th, own?, terrain::mode_of(Some(ts))))
        });
        let Some(guess) = guess else { return false };
        self.update_tile_props(store, key, "Guess the tile edges from its picture", |p| void(p.insert("terrain".into(), guess)))
    }

    /// Makes a full set of edge tiles for a terrain (47 for corners and sides). Returns how many were made.
    pub fn make_edge_tiles(&mut self, store: &mut Store, id: u32) -> usize {
        self.leave_edit(store);
        let (mut made_blobs, mut keys) = (Vec::new(), Vec::new());
        store.update("Make edge tiles", |d| keys = add_edge_set(d.root(), &mut made_blobs, id), UpdateOpts::default());
        apply_made(store, made_blobs);
        if let Some(k) = keys.last() {
            self.ui.brush = *k;
        }
        keys.len()
    }

    // ------------------------------------------------------------ editing a tile

    /// Opens a tile on the canvas.
    pub fn edit_tile(&mut self, store: &mut Store, key: u32) -> bool {
        if self.editing_key(store) == key {
            return true;
        }
        if let Some(note) = crate::variations::shared_edit_note(store.doc(), "tileset") {
            self.say(note.to_string());
            return false;
        }
        if self.editing_key(store) != 0 {
            self.finish_edit(store);
        }
        let mut made = Vec::new();
        let Some(sub) = tile_document(store.doc(), key, &mut made) else { return false };
        apply_made(store, made);
        let u = store.ui();
        self.back = Back { tile_mode: self.ui.tile_mode, zoom: u.zoom, pan_x: u.pan_x, pan_y: u.pan_y };
        // Tile mode first, so the canvas fits the tile with its neighbours around it.
        self.ui.tile_mode = true;
        store.enter_nested(
            sub,
            &format!("{}{key}", super::edit::TAG),
            Box::new(move |p, n| {
                let mut d = p.clone();
                apply_tile_doc(&mut d, key, n, None);
                d
            }),
            None,
        );
        true
    }

    /// Puts the tile being edited back into the document (one undo step) and returns to it.
    pub fn finish_edit(&mut self, store: &mut Store) {
        let key = self.editing_key(store);
        if key == 0 {
            return;
        }
        self.ui.tile_mode = self.back.tile_mode;
        let Some(sub) = store.exit_nested() else { return };
        // The canvas refits for the document coming back; put the view back where it was instead.
        let tool = (store.ui().tool == "tile-shape").then(|| "tile-brush".to_string());
        store.set_ui(UiPatch { zoom: Some(self.back.zoom), pan_x: Some(self.back.pan_x), pan_y: Some(self.back.pan_y), tool, ..Default::default() });
        let name = find_tile(store.doc(), key).and_then(|t| s(t, "name")).unwrap_or("tile").to_string();
        let blobs = store.blobs.clone();
        let mut made = Vec::new();
        store.update(&format!("Edit tile \"{name}\""), |d| apply_tile_doc(d.root(), key, &sub, Some((&blobs, &mut made))), UpdateOpts::default());
        apply_made(store, made);
    }

    /// Leaves tile editing (if on) before a change to the whole document, so the change lands in the right place.
    pub fn leave_edit(&mut self, store: &mut Store) {
        if self.editing_key(store) != 0 {
            self.finish_edit(store);
        }
    }
}

fn void<T>(_: T) {}

/// Makes a ready-to-paint set of edge tiles for a terrain, drawn in its colour: 47 for corners and sides, 16 for the others. Every tile
/// already knows which sides and corners it touches. Returns the new keys.
pub fn add_edge_set(doc: &mut Value, made: &mut Vec<BlobCopy>, terrain_id: u32) -> Vec<u32> {
    model::ensure_tileset(doc, None, None);
    let Some(colour) = terrain::terrain_by_id(&doc["tileset"], terrain_id).map(|t| (s(t, "name").unwrap_or("").to_string(), s(t, "color").unwrap_or("").to_string())) else { return Vec::new() };
    let mode = terrain::mode_of(doc.get("tileset"));
    let rgb = terrain::hex_rgb(&colour.1);
    let (tw, th) = model::tile_size(doc);
    let mut keys = Vec::new();
    for (i, bits) in terrain::edge_combos(mode).iter().enumerate() {
        let px = terrain::draw_edge_tile(bits, tw as usize, th as usize, rgb);
        let key = model::add_tile(doc, made, Some(&format!("{} {}", colour.0, i + 1)), Some(px), None);
        let ix = model::tile_index(doc, key).expect("just added");
        let mut m = Map::new();
        for b in bits {
            m.insert((*b).to_string(), json!(terrain_id));
        }
        doc["tileset"]["tiles"][ix]["terrain"] = terrain::terrain_value(terrain_id, m);
        keys.push(key);
    }
    keys
}

