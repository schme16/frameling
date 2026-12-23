//! Tileset exports (`src/tiles/export.ts`): the picture of every tile (with padding and extruded edges), a Godot 4 TileSet and a scene
//! with one TileMapLayer for each tilemap layer, a plain JSON file, and Tiled's .tsj and .tmj. Pure functions on the document and its
//! pixel bytes, held to the files today's TypeScript writes (`test/native/tilesetExport.gen.test.ts`).
//!
//! Layout: tiles go left to right in tileset order, an animated tile's frames side by side on one row (which is how Godot and Tiled
//! expect animation frames), wrapping to a new row when a tile no longer fits.

use crate::plan::sheet_name;
use crate::pngio::encode_png;
use fl_doc::doc::{cel_at, tile_origin};
use fl_doc::jv::{f_or, list, s};
use fl_doc::tiles::cells::{cell_flags, cell_key, FLIP_D, FLIP_X, FLIP_Y};
use fl_doc::tiles::edit::grid_pixels;
use fl_doc::tiles::model::find_tile;
use fl_doc::tiles::shapes::{area2, shape_points, valid_shape, Pt, Shape};
use fl_doc::tiles::terrain::{mode_of, mode_uses, Mode, PEERING};
use fl_format::load::Blobs;
use fl_render::golden::Image;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// What the Export tileset window asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TilesetSettings {
    /// Tiles per row; 0 picks a roughly square picture.
    pub columns: i64,
    /// Empty pixels between tiles.
    pub padding: i64,
    /// Pixels of each tile's edge repeated outwards, which stops seams when a game scales or filters the picture.
    pub extrude: i64,
    /// Whole-number scale of the picture.
    pub scale: i64,
    pub godot: bool,
    pub godot_scene: bool,
    pub json: bool,
    pub tiled: bool,
    /// Where the picture will live in the Godot project, when it isn't next to the other files. Empty: next to them.
    pub godot_path: String,
}

impl Default for TilesetSettings {
    fn default() -> TilesetSettings {
        TilesetSettings { columns: 0, padding: 0, extrude: 0, scale: 1, godot: true, godot_scene: true, json: false, tiled: false, godot_path: String::new() }
    }
}

/// One tile's place in the picture: where each frame sits, in slots (column, row), and how many document frames it shows for.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasTile {
    pub key: u32,
    pub name: String,
    pub frames: Vec<Slot>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub col: i64,
    pub row: i64,
    pub duration: f64,
}

/// The picture and where every tile is in it.
pub struct Atlas<'a> {
    pub image: Image,
    /// Tile size in the picture (after scale).
    pub tile_width: i64,
    pub tile_height: i64,
    pub scale: i64,
    pub columns: i64,
    pub rows: i64,
    /// Godot's margins and Tiled's margin: the extrude.
    pub margin: i64,
    /// Godot's separation and Tiled's spacing: padding plus extrude on both sides.
    pub spacing: i64,
    pub tiles: Vec<AtlasTile>,
    /// The document the picture was cut from: its shapes, values and terrains travel with the picture.
    pub doc: &'a Value,
}

pub struct Layout {
    pub columns: i64,
    pub rows: i64,
    pub tiles: Vec<AtlasTile>,
}

fn tiles_of(doc: &Value) -> &[Value] {
    doc.get("tileset").map(|t| list(t, "tiles")).unwrap_or(&[])
}

/// Places the tiles in slots. Pure layout, no pixels.
pub fn layout_tiles(doc: &Value, columns: i64) -> Layout {
    let tiles = tiles_of(doc);
    let widest = tiles.iter().map(|t| list(t, "frames").len() as i64).max().unwrap_or(0).max(1);
    let slots: i64 = tiles.iter().map(|t| list(t, "frames").len() as i64).sum();
    let wanted = if columns > 0 { columns } else { (slots.max(1) as f64).sqrt().ceil() as i64 };
    let cols = widest.max(wanted);
    let mut out = Vec::new();
    let (mut col, mut row) = (0i64, 0i64);
    for t in tiles {
        let frames = list(t, "frames");
        if col + frames.len() as i64 > cols {
            col = 0;
            row += 1;
        }
        let at = frames.iter().enumerate().map(|(i, f)| Slot { col: col + i as i64, row, duration: f_or(f, "duration", 1.0).max(1.0) }).collect();
        out.push(AtlasTile { key: f_or(t, "key", 0.0) as u32, name: s(t, "name").unwrap_or("").to_string(), frames: at });
        col += frames.len() as i64;
    }
    Layout { columns: cols, rows: if tiles.is_empty() { 0 } else { row + 1 }, tiles: out }
}

/// The atlas picture and where every tile is in it.
pub fn build_atlas<'a>(doc: &'a Value, blobs: &Blobs, st: &TilesetSettings) -> Atlas<'a> {
    let ts = doc.get("tileset").filter(|t| t.is_object());
    let scale = st.scale.max(1);
    let (aw, ah) = (ts.map_or(16.0, |t| f_or(t, "tileWidth", 16.0)) as i64, ts.map_or(16.0, |t| f_or(t, "tileHeight", 16.0)) as i64);
    let (tw, th) = (aw * scale, ah * scale);
    let (pad, ex) = (st.padding.max(0), st.extrude.max(0));
    let lay = layout_tiles(doc, st.columns);
    let spacing = pad + 2 * ex;
    let w = (lay.columns * (tw + 2 * ex) + (lay.columns - 1) * pad).max(1);
    let h = (lay.rows * (th + 2 * ex) + (lay.rows - 1).max(0) * pad).max(1);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let tiles = tiles_of(doc);
    for (ti, at) in lay.tiles.iter().enumerate() {
        for (fi, slot) in at.frames.iter().enumerate() {
            let Some(d) = list(&tiles[ti], "frames").get(fi).and_then(|f| s(f, "drawingId")).and_then(|id| doc.get("drawings")?.get(id)) else { continue };
            if s(d, "kind") != Some("pixel") {
                continue;
            }
            let art = grid_pixels(d, blobs, aw as usize, ah as usize);
            let (ox, oy) = (ex + slot.col * (tw + spacing), ex + slot.row * (th + spacing));
            // Each destination pixel reads its art pixel; the extrude reads the nearest edge pixel.
            for y in -ex..th + ex {
                let sy = (y.div_euclid(scale)).clamp(0, ah - 1);
                for x in -ex..tw + ex {
                    let sx = (x.div_euclid(scale)).clamp(0, aw - 1);
                    let si = ((sy * aw + sx) * 4) as usize;
                    let di = (((oy + y) * w + ox + x) * 4) as usize;
                    px[di..di + 4].copy_from_slice(&art[si..si + 4]);
                }
            }
        }
    }
    Atlas { image: Image { width: w as u32, height: h as u32, rgba: px }, tile_width: tw, tile_height: th, scale, columns: lay.columns, rows: lay.rows, margin: ex, spacing, tiles: lay.tiles, doc }
}

/// A tilemap layer and the map it shows at a frame.
pub struct LayerMap<'a> {
    pub layer: &'a Value,
    pub map: Option<&'a Value>,
}

/// The tilemap layers and the map each shows at `frame`.
pub fn maps_at(doc: &Value, frame: f64) -> Vec<LayerMap<'_>> {
    fl_doc::doc::layers(doc)
        .iter()
        .filter(|l| s(l, "kind") == Some("tilemap"))
        .map(|layer| {
            let d = cel_at(layer, frame).and_then(|i| layer.get("cels")?.get(i)).and_then(|c| s(c, "drawingId")).and_then(|id| doc.get("drawings")?.get(id));
            LayerMap { layer, map: d.filter(|d| s(d, "kind") == Some("tilemap")) }
        })
        .collect()
}

fn cells_of(map: &Value) -> Vec<u32> {
    list(map, "cells").iter().map(|c| c.as_f64().unwrap_or(0.0) as u64 as u32).collect()
}

// ---------------------------------------------------------------- numbers and words as JavaScript writes them

/// `String(n)`.
fn js(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    ryu_js::Buffer::new().format(n).to_string()
}

/// `Math.round(n * 10000) / 10000`.
fn round4(n: f64) -> f64 {
    (n * 10000.0 + 0.5).floor() / 10000.0
}

fn gd_string(t: &str) -> String {
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " "))
}

fn gd_float(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.1}") } else { js(round4(n)) }
}

fn gd_num(n: f64) -> String {
    js(round4(n))
}

fn gd_points(pts: &[Pt]) -> String {
    format!("PackedVector2Array({})", pts.iter().map(|p| format!("{}, {}", gd_num(p.0), gd_num(p.1))).collect::<Vec<_>>().join(", "))
}

fn gd_colour(hex: &str) -> String {
    let c: Vec<String> = [1usize, 3, 5].iter().map(|i| js(round4(hex.get(*i..*i + 2).and_then(|x| i64::from_str_radix(x, 16).ok()).unwrap_or(0) as f64 / 255.0))).collect();
    format!("Color({}, 1)", c.join(", "))
}

/// The number a value is, as JavaScript's `Number(v)` reads it.
fn as_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(t) => {
            let t = t.trim();
            if t.is_empty() { 0.0 } else { t.parse().unwrap_or(f64::NAN) }
        }
        _ => f64::NAN,
    }
}

fn as_text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Number(n) => js(n.as_f64().unwrap_or(f64::NAN)),
        other => other.to_string(),
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(t) => !t.is_empty(),
        Value::Null => false,
        _ => true,
    }
}

fn gd_value(ty: &str, v: &Value) -> String {
    match ty {
        "bool" => truthy(v).to_string(),
        "string" => gd_string(&as_text(v)),
        "int" => js((as_number(v) + 0.5).floor()),
        _ => gd_float(as_number(v)),
    }
}

// ---------------------------------------------------------------- Godot

/// Godot's alternative-tile flags (`TileSetAtlasSource.TRANSFORM_*`).
pub const GODOT_FLIP_H: u32 = 4096;
pub const GODOT_FLIP_V: u32 = 8192;
pub const GODOT_TRANSPOSE: u32 = 16384;

pub fn godot_alternative(flags: u32) -> u32 {
    (if flags & FLIP_X != 0 { GODOT_FLIP_H } else { 0 }) | (if flags & FLIP_Y != 0 { GODOT_FLIP_V } else { 0 }) | (if flags & FLIP_D != 0 { GODOT_TRANSPOSE } else { 0 })
}

fn godot_bit(bit: &str) -> &'static str {
    match bit {
        "right" => "right_side",
        "bottom-right" => "bottom_right_corner",
        "bottom" => "bottom_side",
        "bottom-left" => "bottom_left_corner",
        "left" => "left_side",
        "top-left" => "top_left_corner",
        "top" => "top_side",
        _ => "top_right_corner",
    }
}

fn godot_mode(m: Mode) -> u8 {
    match m {
        Mode::CornersAndSides => 0,
        Mode::Corners => 1,
        Mode::Sides => 2,
    }
}

fn godot_data_type(ty: &str) -> u8 {
    match ty {
        "bool" => 1,
        "int" => 2,
        "float" => 3,
        _ => 4,
    }
}

/// A tile's shapes as polygons in Godot's centred pixels, one winding for all.
fn godot_polygons(collision: &Value, tw: f64, th: f64, scale: f64) -> Vec<Vec<Pt>> {
    let shapes: Vec<Shape> = list(collision, "shapes").iter().filter_map(Shape::from_value).filter(valid_shape).collect();
    shapes
        .iter()
        .map(|sh| {
            let mut pts: Vec<Pt> = shape_points(sh).iter().map(|p| ((p.0 - tw / 2.0) * scale, (p.1 - th / 2.0) * scale)).collect();
            // Godot wants one winding for every polygon; clockwise on screen is what its editor draws.
            if area2(&pts) < 0.0 {
                pts.reverse();
            }
            pts
        })
        .collect()
}

fn has_valid_shape(tile: &Value) -> bool {
    tile.get("collision").is_some_and(|c| list(c, "shapes").iter().filter_map(Shape::from_value).any(|sh| valid_shape(&sh)))
}

/// The lines of one tile's data that follow `x:y/0 = 0`: its terrain, shapes and values.
fn godot_tile_data(at: &str, tile: &Value, ts: &Value, scale: f64) -> Vec<String> {
    let mut out = Vec::new();
    let mode = mode_of(Some(ts));
    let terrains = list(ts, "terrains");
    let index = |id: f64| terrains.iter().position(|t| f_or(t, "id", f64::NAN) == id);
    let own = tile.get("terrain").filter(|t| t.is_object()).and_then(|t| index(f_or(t, "id", f64::NAN)).map(|i| (t, i)));
    if let Some((_, i)) = own {
        out.push(format!("{at}/0/terrain_set = 0"));
        out.push(format!("{at}/0/terrain = {i}"));
    }
    let polys = tile.get("collision").map(|c| godot_polygons(c, f_or(ts, "tileWidth", 16.0), f_or(ts, "tileHeight", 16.0), scale)).unwrap_or_default();
    let one_way = tile.get("collision").and_then(|c| c.get("oneWay")).is_some_and(truthy);
    for (i, pts) in polys.iter().enumerate() {
        out.push(format!("{at}/0/physics_layer_0/polygon_{i}/points = {}", gd_points(pts)));
        if one_way {
            out.push(format!("{at}/0/physics_layer_0/polygon_{i}/one_way = true"));
        }
    }
    if let Some((t, _)) = own {
        for p in PEERING.iter() {
            let id = t.get("bits").and_then(|b| b.get(p.0)).and_then(Value::as_f64);
            if let Some(id) = id {
                if let Some(i) = index(id) {
                    if mode_uses(mode, p.0) {
                        out.push(format!("{at}/0/terrains_peering_bit/{} = {i}", godot_bit(p.0)));
                    }
                }
            }
        }
    }
    for (i, l) in list(ts, "dataLayers").iter().enumerate() {
        if let Some(v) = tile.get("data").and_then(|d| d.get(s(l, "name").unwrap_or(""))) {
            out.push(format!("{at}/0/custom_data_{i} = {}", gd_value(s(l, "type").unwrap_or("string"), v)));
        }
    }
    out
}

/// A Godot 4 TileSet with one atlas source cut from the picture. Animated tiles keep their frames and timing. Shapes, custom values and
/// terrains become its physics layer, custom data layers and terrain set.
pub fn godot_tile_set(atlas: &Atlas, texture_path: &str, fps: f64) -> String {
    let mut out: Vec<String> = Vec::new();
    let ts = atlas.doc.get("tileset").filter(|t| t.is_object());
    out.push("[gd_resource type=\"TileSet\" load_steps=3 format=3]".into());
    out.push(String::new());
    out.push(format!("[ext_resource type=\"Texture2D\" path={} id=\"1_tiles\"]", gd_string(texture_path)));
    out.push(String::new());
    out.push("[sub_resource type=\"TileSetAtlasSource\" id=\"TileSetAtlasSource_1\"]".into());
    out.push("texture = ExtResource(\"1_tiles\")".into());
    if atlas.margin != 0 {
        out.push(format!("margins = Vector2i({}, {})", atlas.margin, atlas.margin));
    }
    if atlas.spacing != 0 {
        out.push(format!("separation = Vector2i({}, {})", atlas.spacing, atlas.spacing));
    }
    out.push(format!("texture_region_size = Vector2i({}, {})", atlas.tile_width, atlas.tile_height));
    for t in &atlas.tiles {
        let f0 = t.frames[0];
        let at = format!("{}:{}", f0.col, f0.row);
        if t.frames.len() > 1 {
            out.push(format!("{at}/animation_frames_count = {}", t.frames.len()));
            for (i, f) in t.frames.iter().enumerate() {
                out.push(format!("{at}/animation_frame_{i}/duration = {}", gd_float(f.duration / fps.max(1.0))));
            }
        }
        out.push(format!("{at}/0 = 0"));
        if let (Some(ts), Some(tile)) = (ts, find_tile(atlas.doc, t.key)) {
            out.extend(godot_tile_data(&at, tile, ts, atlas.scale as f64));
        }
    }
    out.push(String::new());
    out.push("[resource]".into());
    out.push(format!("tile_size = Vector2i({}, {})", atlas.tile_width, atlas.tile_height));
    if ts.is_some_and(|ts| list(ts, "tiles").iter().any(has_valid_shape)) {
        out.push("physics_layer_0/collision_layer = 1".into());
    }
    if let Some(ts) = ts {
        let terrains = list(ts, "terrains");
        if !terrains.is_empty() {
            out.push(format!("terrain_set_0/mode = {}", godot_mode(mode_of(Some(ts)))));
            for (i, t) in terrains.iter().enumerate() {
                out.push(format!("terrain_set_0/terrain_{i}/name = {}", gd_string(s(t, "name").unwrap_or(""))));
                out.push(format!("terrain_set_0/terrain_{i}/color = {}", gd_colour(s(t, "color").unwrap_or(""))));
            }
        }
        for (i, l) in list(ts, "dataLayers").iter().enumerate() {
            out.push(format!("custom_data_layer_{i}/name = {}", gd_string(s(l, "name").unwrap_or(""))));
            out.push(format!("custom_data_layer_{i}/type = {}", godot_data_type(s(l, "type").unwrap_or("string"))));
        }
    }
    out.push("sources/0 = SubResource(\"TileSetAtlasSource_1\")".into());
    out.push(String::new());
    out.join("\n")
}

/// Where each tile key's first frame sits.
fn first_slots(atlas: &Atlas) -> HashMap<u32, Slot> {
    let mut m = HashMap::new();
    for t in &atlas.tiles {
        m.insert(t.key, t.frames[0]);
    }
    m
}

/// A TileMapLayer's `tile_map_data`: a format number, then 12 bytes per used cell (all little-endian 16-bit).
pub fn godot_tile_map_data(map: &Value, atlas: &Atlas) -> Vec<u8> {
    let where_ = first_slots(atlas);
    let mut bytes: Vec<u8> = vec![0, 0];
    let mut u16s = |n: i64| bytes.extend([(n & 0xff) as u8, ((n >> 8) & 0xff) as u8]);
    let (cols, rows) = (f_or(map, "columns", 0.0) as i64, f_or(map, "rows", 0.0) as i64);
    let cells = cells_of(map);
    for y in 0..rows {
        for x in 0..cols {
            let v = cells.get((y * cols + x) as usize).copied().unwrap_or(0);
            let Some(slot) = (if v != 0 { where_.get(&cell_key(v)) } else { None }) else { continue };
            u16s(x);
            u16s(y);
            u16s(0);
            u16s(slot.col);
            u16s(slot.row);
            u16s(godot_alternative(cell_flags(v)) as i64);
        }
    }
    bytes
}

fn node_name(name: &str, used: &mut HashSet<String>, fallback: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !matches!(c, '.' | ':' | '@' | '/' | '"' | '%')).collect();
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let base = if trimmed.is_empty() { fallback } else { trimmed };
    let mut n = base.to_string();
    let mut i = 2;
    while used.contains(&n) {
        n = format!("{base} {i}");
        i += 1;
    }
    used.insert(n.clone());
    n
}

/// A scene with a Node2D holding one TileMapLayer for each tilemap layer (bottom layer first, as Godot draws in order). Each layer is
/// scaled by its pixel size over the picture's scale, so the level comes out the size it is in the document.
pub fn godot_tile_scene(tile_set_path: &str, root_name: &str, maps: &[LayerMap], atlas: &Atlas, origin: (f64, f64)) -> String {
    let mut used = HashSet::new();
    let root = node_name(root_name, &mut used, "Level");
    let mut out: Vec<String> = vec!["[gd_scene load_steps=2 format=3]".into(), String::new(), format!("[ext_resource type=\"TileSet\" path={} id=\"1_tiles\"]", gd_string(tile_set_path)), String::new()];
    out.push(format!("[node name={} type=\"Node2D\"]", gd_string(&root)));
    // Nearest-neighbour filtering, so pixel art stays crisp.
    out.push("texture_filter = 1".into());
    out.push(String::new());
    for lm in maps {
        let layer = lm.layer;
        out.push(format!("[node name={} type=\"TileMapLayer\" parent=\".\"]", gd_string(&node_name(s(layer, "name").unwrap_or(""), &mut used, "Tiles"))));
        if layer.get("visible").is_some_and(|v| !truthy(v)) {
            out.push("visible = false".into());
        }
        let opacity = f_or(layer, "opacity", 1.0);
        if opacity < 1.0 {
            out.push(format!("modulate = Color(1, 1, 1, {})", gd_float(opacity)));
        }
        let ps = Some(f_or(layer, "pixelSize", 1.0)).filter(|p| *p != 0.0).unwrap_or(1.0);
        let k = ps / atlas.scale as f64;
        if origin.0 != 0.0 || origin.1 != 0.0 {
            out.push(format!("position = Vector2({}, {})", gd_float(origin.0 * ps), gd_float(origin.1 * ps)));
        }
        if k != 1.0 {
            out.push(format!("scale = Vector2({}, {})", gd_float(k), gd_float(k)));
        }
        if let Some(map) = lm.map {
            out.push(format!("tile_map_data = PackedByteArray({})", godot_tile_map_data(map, atlas).iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")));
        }
        out.push("tile_set = ExtResource(\"1_tiles\")".into());
        out.push(String::new());
    }
    out.join("\n")
}

// ---------------------------------------------------------------- Tiled and JSON

/// Slot (column, row) to Tiled's local tile id.
fn local_id(atlas: &Atlas, col: i64, row: i64) -> i64 {
    row * atlas.columns + col
}

/// A cell as Tiled writes it: 0 empty, else first gid + local id, with the same three flip bits Frameling uses.
fn tiled_gid(atlas: &Atlas, v: u32, first_gid: i64, where_: &HashMap<u32, Slot>) -> u32 {
    let Some(slot) = (if v != 0 { where_.get(&cell_key(v)) } else { None }) else { return 0 };
    ((first_gid + local_id(atlas, slot.col, slot.row)) as u32) | cell_flags(v)
}

fn tiled_property(name: &str, ty: &str, value: Value) -> Value {
    json!({"name": name, "type": ty, "value": value})
}

/// A tile's custom values (and its terrain and one-way flag) as Tiled properties.
fn tiled_properties(ts: &Value, tile: Option<&Value>) -> Vec<Value> {
    let Some(tile) = tile else { return Vec::new() };
    let mut out = Vec::new();
    for l in list(ts, "dataLayers") {
        if let Some(v) = tile.get("data").and_then(|d| d.get(s(l, "name").unwrap_or(""))) {
            let ty = match s(l, "type") {
                Some("bool") => "bool",
                Some("int") => "int",
                Some("float") => "float",
                _ => "string",
            };
            out.push(tiled_property(s(l, "name").unwrap_or(""), ty, v.clone()));
        }
    }
    let own = tile.get("terrain").map(|t| f_or(t, "id", f64::NAN));
    if let Some(t) = own.and_then(|id| list(ts, "terrains").iter().find(|t| f_or(t, "id", f64::NAN) == id)) {
        out.push(tiled_property("terrain", "string", json!(s(t, "name").unwrap_or(""))));
    }
    if tile.get("collision").and_then(|c| c.get("oneWay")).is_some_and(truthy) {
        out.push(tiled_property("oneWay", "bool", json!(true)));
    }
    out
}

fn n(v: f64) -> Value {
    fl_format::load::js::n(v)
}

/// A tile's shapes as the object layer Tiled keeps its collision in, in the picture's pixels.
fn tiled_collision(tile: &Value, scale: f64) -> Option<Value> {
    let shapes: Vec<Shape> = tile.get("collision").map(|c| list(c, "shapes").iter().filter_map(Shape::from_value).filter(valid_shape).collect()).unwrap_or_default();
    if shapes.is_empty() {
        return None;
    }
    let objects: Vec<Value> = shapes
        .iter()
        .enumerate()
        .map(|(i, sh)| {
            let mut o = Map::new();
            o.insert("id".into(), json!(i + 1));
            o.insert("name".into(), json!(""));
            o.insert("type".into(), json!(""));
            o.insert("rotation".into(), json!(0));
            o.insert("visible".into(), json!(true));
            match sh {
                Shape::Box { x, y, w, h } => {
                    for (k, v) in [("x", x), ("y", y), ("width", w), ("height", h)] {
                        o.insert(k.into(), n(v * scale));
                    }
                }
                Shape::Polygon(pts) => {
                    o.insert("x".into(), json!(0));
                    o.insert("y".into(), json!(0));
                    o.insert("polygon".into(), Value::Array(pts.iter().map(|p| json!({"x": n(p.0 * scale), "y": n(p.1 * scale)})).collect()));
                }
            }
            Value::Object(o)
        })
        .collect();
    Some(json!({"draworder": "index", "id": shapes.len() + 2, "name": "", "opacity": 1, "type": "objectgroup", "visible": true, "x": 0, "y": 0, "objects": objects}))
}

pub fn tiled_tileset(atlas: &Atlas, name: &str, image: &str, fps: f64) -> Value {
    let ts = atlas.doc.get("tileset").filter(|t| t.is_object());
    let mut tiles = Vec::new();
    for t in &atlas.tiles {
        let f0 = t.frames[0];
        let tile = find_tile(atlas.doc, t.key);
        let mut props = vec![tiled_property("name", "string", json!(t.name))];
        if let Some(ts) = ts {
            props.extend(tiled_properties(ts, tile));
        }
        let mut entry = Map::new();
        entry.insert("id".into(), json!(local_id(atlas, f0.col, f0.row)));
        entry.insert("properties".into(), Value::Array(props));
        if let Some(g) = tile.and_then(|tl| tiled_collision(tl, atlas.scale as f64)) {
            entry.insert("objectgroup".into(), g);
        }
        if t.frames.len() > 1 {
            let frames: Vec<Value> = t.frames.iter().map(|f| json!({"tileid": local_id(atlas, f.col, f.row), "duration": n(((f.duration * 1000.0) / fps.max(1.0) + 0.5).floor())})).collect();
            entry.insert("animation".into(), Value::Array(frames));
        }
        tiles.push(Value::Object(entry));
    }
    json!({
        "type": "tileset",
        "version": "1.10",
        "tiledversion": "1.11.0",
        "name": name,
        "image": image,
        "imagewidth": atlas.image.width,
        "imageheight": atlas.image.height,
        "tilewidth": atlas.tile_width,
        "tileheight": atlas.tile_height,
        "margin": atlas.margin,
        "spacing": atlas.spacing,
        "columns": atlas.columns,
        "tilecount": atlas.columns * atlas.rows,
        "tiles": tiles,
    })
}

pub fn tiled_map(atlas: &Atlas, tileset_source: &str, maps: &[LayerMap], origin: (f64, f64)) -> Value {
    let where_ = first_slots(atlas);
    let dim = |k: &str| maps.iter().map(|m| m.map.map_or(0, |d| f_or(d, k, 0.0) as i64)).max().unwrap_or(0).max(1);
    let (width, height) = (dim("columns"), dim("rows"));
    let layers: Vec<Value> = maps
        .iter()
        .enumerate()
        .map(|(i, lm)| {
            let mut data = vec![0u32; (width * height) as usize];
            if let Some(map) = lm.map {
                let (cols, rows) = (f_or(map, "columns", 0.0) as i64, f_or(map, "rows", 0.0) as i64);
                let cells = cells_of(map);
                for y in 0..rows {
                    for x in 0..cols {
                        let v = cells.get((y * cols + x) as usize).copied().unwrap_or(0);
                        if let Some(slot) = data.get_mut((y * width + x) as usize) {
                            *slot = tiled_gid(atlas, v, 1, &where_);
                        }
                    }
                }
            }
            let mut l = Map::new();
            l.insert("id".into(), json!(i + 1));
            l.insert("name".into(), json!(s(lm.layer, "name").unwrap_or("")));
            l.insert("type".into(), json!("tilelayer"));
            l.insert("x".into(), json!(0));
            l.insert("y".into(), json!(0));
            if origin.0 != 0.0 || origin.1 != 0.0 {
                l.insert("offsetx".into(), n(origin.0 * atlas.scale as f64));
                l.insert("offsety".into(), n(origin.1 * atlas.scale as f64));
            }
            l.insert("width".into(), json!(width));
            l.insert("height".into(), json!(height));
            l.insert("opacity".into(), lm.layer.get("opacity").cloned().unwrap_or(Value::Null));
            l.insert("visible".into(), lm.layer.get("visible").cloned().unwrap_or(Value::Null));
            l.insert("data".into(), json!(data));
            Value::Object(l)
        })
        .collect();
    json!({
        "type": "map",
        "version": "1.10",
        "tiledversion": "1.11.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": width,
        "height": height,
        "tilewidth": atlas.tile_width,
        "tileheight": atlas.tile_height,
        "infinite": false,
        "compressionlevel": -1,
        "nextlayerid": layers.len() + 1,
        "nextobjectid": 1,
        "tilesets": [{"firstgid": 1, "source": tileset_source}],
        "layers": layers,
    })
}

/// Frameling's own plain JSON: where each tile is, and every map as tile numbers.
pub fn tileset_json(atlas: &Atlas, image: &str, fps: f64, maps: &[LayerMap]) -> Value {
    let ts = atlas.doc.get("tileset").filter(|t| t.is_object());
    let index: HashMap<u32, usize> = {
        let mut m = HashMap::new();
        for (i, t) in atlas.tiles.iter().enumerate() {
            m.insert(t.key, i);
        }
        m
    };
    let cell = |v: u32| -> u32 {
        match (v != 0).then(|| index.get(&cell_key(v))).flatten() {
            Some(i) => (*i as u32 + 1) | cell_flags(v),
            None => 0,
        }
    };
    let terrains: &[Value] = ts.map(|t| list(t, "terrains")).unwrap_or(&[]);
    let name_of = |id: f64| terrains.iter().find(|t| f_or(t, "id", f64::NAN) == id).and_then(|t| s(t, "name"));
    let mut o = Map::new();
    o.insert("format".into(), json!("frameling-tileset"));
    o.insert("version".into(), json!(1));
    o.insert("image".into(), json!(image));
    o.insert("imageWidth".into(), json!(atlas.image.width));
    o.insert("imageHeight".into(), json!(atlas.image.height));
    o.insert("tileWidth".into(), json!(atlas.tile_width));
    o.insert("tileHeight".into(), json!(atlas.tile_height));
    o.insert("margin".into(), json!(atlas.margin));
    o.insert("spacing".into(), json!(atlas.spacing));
    o.insert("fps".into(), n(fps));
    if let Some(ts) = ts {
        let layers = list(ts, "dataLayers");
        if !layers.is_empty() {
            o.insert("dataLayers".into(), Value::Array(layers.to_vec()));
        }
        if !terrains.is_empty() {
            o.insert("terrains".into(), Value::Array(terrains.iter().map(|t| json!({"name": t.get("name").cloned().unwrap_or(Value::Null), "color": t.get("color").cloned().unwrap_or(Value::Null)})).collect()));
            o.insert("terrainMode".into(), json!(mode_of(Some(ts)).id()));
        }
    }
    let tiles: Vec<Value> = atlas
        .tiles
        .iter()
        .map(|t| {
            let tile = find_tile(atlas.doc, t.key);
            let own = tile.and_then(|tl| tl.get("terrain")).and_then(|x| name_of(f_or(x, "id", f64::NAN))).filter(|x| !x.is_empty());
            let mut e = Map::new();
            e.insert("name".into(), json!(t.name));
            e.insert(
                "frames".into(),
                Value::Array(t.frames.iter().map(|f| json!({"x": atlas.margin + f.col * (atlas.tile_width + atlas.spacing), "y": atlas.margin + f.row * (atlas.tile_height + atlas.spacing), "duration": n(f.duration)})).collect()),
            );
            if let Some(c) = tile.and_then(|tl| tl.get("collision")).filter(|c| !list(c, "shapes").is_empty()) {
                let shapes: Vec<Value> = list(c, "shapes")
                    .iter()
                    .map(|sh| {
                        if s(sh, "kind") == Some("box") {
                            json!({"type": "box", "x": sh.get("x"), "y": sh.get("y"), "width": sh.get("w"), "height": sh.get("h")})
                        } else {
                            json!({"type": "polygon", "points": sh.get("points")})
                        }
                    })
                    .collect();
                e.insert("collision".into(), json!({"oneWay": c.get("oneWay").is_some_and(truthy), "shapes": shapes}));
            }
            if let Some(d) = tile.and_then(|tl| tl.get("data")) {
                e.insert("data".into(), d.clone());
            }
            if let (Some(own), Some(tl)) = (own, tile) {
                let mut edges = Map::new();
                if let Some(bits) = tl.get("terrain").and_then(|t| t.get("bits")).and_then(Value::as_object) {
                    // In the export's own order (right, then round clockwise), whatever order the file holds them in.
                    for (k, ..) in PEERING {
                        if let Some(nm) = bits.get(k).and_then(Value::as_f64).and_then(name_of).filter(|x| !x.is_empty()) {
                            edges.insert(k.into(), json!(nm));
                        }
                    }
                }
                e.insert("terrain".into(), json!({"name": own, "edges": edges}));
            }
            Value::Object(e)
        })
        .collect();
    o.insert("tiles".into(), Value::Array(tiles));
    o.insert("cellFormat".into(), json!("0 is empty. Otherwise the tile number (1 is the first tile) plus flags: 2^31 mirrored left to right, 2^30 mirrored top to bottom, 2^29 swapped across the diagonal."));
    let maps: Vec<Value> = maps
        .iter()
        .map(|lm| {
            let (cols, rows) = lm.map.map_or((0.0, 0.0), |m| (f_or(m, "columns", 0.0), f_or(m, "rows", 0.0)));
            let cells: Vec<u32> = lm.map.map(|m| cells_of(m).into_iter().map(cell).collect()).unwrap_or_default();
            json!({"name": s(lm.layer, "name").unwrap_or(""), "columns": n(cols), "rows": n(rows), "visible": lm.layer.get("visible"), "opacity": lm.layer.get("opacity"), "cells": cells})
        })
        .collect();
    o.insert("maps".into(), Value::Array(maps));
    Value::Object(o)
}

// ---------------------------------------------------------------- the files

/// Where the Godot files look for the picture: next to them, unless a path was typed.
pub fn tileset_texture_path(custom: &str, name: &str) -> String {
    let c = custom.trim().replace('\\', "/");
    if c.is_empty() {
        return format!("{}.png", sheet_name(name, "tileset"));
    }
    if c.starts_with("res://") { c } else { format!("res://{}", c.trim_start_matches('/')) }
}

/// What a tileset export would need to say before it is made: no tiles, or a picture too big to use.
pub fn tileset_problem(doc: &Value, st: &TilesetSettings) -> Option<String> {
    if tiles_of(doc).is_empty() {
        return Some("There are no tiles to export yet. Make some in the Tileset panel.".into());
    }
    let (w, h) = picture_size(doc, st);
    (w > 8192 || h > 8192).then(|| "That picture would be bigger than 8192 pixels. Use a smaller size or more columns.".into())
}

/// The size the picture will be, without making it.
pub fn picture_size(doc: &Value, st: &TilesetSettings) -> (i64, i64) {
    let ts = doc.get("tileset").filter(|t| t.is_object());
    let scale = st.scale.max(1);
    let (tw, th) = (ts.map_or(16.0, |t| f_or(t, "tileWidth", 16.0)) as i64 * scale, ts.map_or(16.0, |t| f_or(t, "tileHeight", 16.0)) as i64 * scale);
    let (pad, ex) = (st.padding.max(0), st.extrude.max(0));
    let lay = layout_tiles(doc, st.columns);
    ((lay.columns * (tw + 2 * ex) + (lay.columns - 1) * pad).max(1), (lay.rows * (th + 2 * ex) + (lay.rows - 1).max(0) * pad).max(1))
}

fn file_stem(texture: &str) -> String {
    let last = texture.rsplit('/').next().unwrap_or("");
    let stem = match last.rfind('.') {
        Some(i) => &last[..i],
        None => last,
    };
    if stem.is_empty() { "tileset".into() } else { stem.to_string() }
}

/// Every file the export makes, as (name, bytes). Pure, so tests can check it.
pub fn tileset_files(doc: &Value, blobs: &Blobs, st: &TilesetSettings, frame: f64) -> Result<Vec<(String, Vec<u8>)>, String> {
    let atlas = build_atlas(doc, blobs, st);
    let name = s(doc, "name").unwrap_or("");
    let fps = f_or(doc, "fps", 12.0);
    let texture = tileset_texture_path(&st.godot_path, name);
    let base = file_stem(&texture);
    let dir = &texture[..texture.rfind('/').map_or(0, |i| i + 1)];
    let maps = maps_at(doc, frame);
    let origin = tile_origin(doc, 1.0);
    let mut files: Vec<(String, Vec<u8>)> = vec![(format!("{base}.png"), encode_png(&atlas.image).map_err(|e| e.to_string())?)];
    let mut text = |name: String, t: String| files.push((name, t.into_bytes()));
    if st.godot || st.godot_scene {
        text(format!("{base}.tres"), godot_tile_set(&atlas, &texture, fps));
    }
    if st.godot_scene && !maps.is_empty() {
        text(format!("{base}.tscn"), godot_tile_scene(&format!("{dir}{base}.tres"), name, &maps, &atlas, origin));
    }
    let pretty = |v: &Value| -> Result<String, String> { Ok(String::from_utf8(fl_format::json::to_vec_pretty(v).map_err(|e| e.to_string())?).unwrap_or_default() + "\n") };
    if st.json {
        text(format!("{base}.json"), pretty(&tileset_json(&atlas, &format!("{base}.png"), fps, &maps))?);
    }
    if st.tiled {
        text(format!("{base}.tsj"), pretty(&tiled_tileset(&atlas, name, &format!("{base}.png"), fps))?);
        if !maps.is_empty() {
            let compact = fl_format::json::to_string(&tiled_map(&atlas, &format!("{base}.tsj"), &maps, origin)).map_err(|e| e.to_string())?;
            text(format!("{base}.tmj"), compact + "\n");
        }
    }
    Ok(files)
}
