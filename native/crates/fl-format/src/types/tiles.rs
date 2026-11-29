//! The tileset: tiles, their collision, custom data and terrains.

use super::*;
use serde::{Deserialize, Serialize};

crate::str_enum! {
    /// The type of a custom value on tiles.
    pub enum TileDataType { Bool = "bool", Int = "int", Float = "float", String = "string" }
}
crate::str_enum! {
    /// What the terrains' edges are matched on.
    pub enum TerrainMode { CornersAndSides = "corners-and-sides", Corners = "corners", Sides = "sides" }
}

/// A custom value on a tile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TileDataValue {
    /// Yes or no.
    Bool(bool),
    /// A number.
    Num(f64),
    /// A word.
    Str(String),
}

/// The document's tiles. Every tile is the same size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tileset {
    /// Tile width in art pixels.
    pub tile_width: f64,
    /// Tile height in art pixels.
    pub tile_height: f64,
    /// Where a tile edge sits across the stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_x: Option<f64>,
    /// Where a tile edge sits down the stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_y: Option<f64>,
    /// The tiles, in panel order.
    pub tiles: Vec<Tile>,
    /// The key the next new tile gets.
    pub next_key: f64,
    /// The named values every tile can carry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_layers: Option<Vec<TileDataLayer>>,
    /// The terrains tiles can belong to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrains: Option<Vec<Terrain>>,
    /// What the terrains' edges are matched on (missing = corners and sides).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain_mode: Option<TerrainMode>,
    /// The key the next new terrain gets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_terrain: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A named value every tile can carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileDataLayer {
    /// Its name.
    pub name: String,
    /// Its type.
    pub r#type: TileDataType,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A terrain tiles can belong to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Terrain {
    /// Stays the same when terrains are deleted.
    pub id: f64,
    /// Its name.
    pub name: String,
    /// Hex colour.
    pub color: String,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A box a tile blocks things with, in art pixels from the tile's top-left corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileBox {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A polygon a tile blocks things with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TilePolygon {
    /// Its corners.
    pub points: Vec<Vec2>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A shape a tile blocks things with, tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TileShape {
    /// A box.
    #[serde(rename = "box")]
    Box(TileBox),
    /// A polygon.
    #[serde(rename = "polygon")]
    Polygon(TilePolygon),
}

/// What a tile blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileCollision {
    /// The shapes.
    pub shapes: Vec<TileShape>,
    /// Solid only from above (a platform).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one_way: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Which terrain a tile belongs to, and which sits against each of its sides and corners.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileTerrain {
    /// The terrain the tile is made of.
    pub id: f64,
    /// For each side or corner (`right`, `bottom-right`, ... `top-right`), which terrain touches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bits: Option<Record<f64>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One frame of a tile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileFrame {
    /// The pixel drawing.
    pub drawing_id: Id,
    /// How many document frames it shows for.
    pub duration: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One tile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    /// What map cells store.
    pub key: f64,
    /// Its name.
    pub name: String,
    /// One frame for a still tile, more for an animated one.
    pub frames: Vec<TileFrame>,
    /// What the tile blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collision: Option<TileCollision>,
    /// Custom values by the name of a data layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Record<TileDataValue>>,
    /// The terrain it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<TileTerrain>,
    #[serde(flatten)]
    pub rest: Rest,
}
