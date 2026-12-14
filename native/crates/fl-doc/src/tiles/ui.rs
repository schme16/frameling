//! Tile state that isn't part of the document: the tile being painted with, how it is turned, and the Tileset panel's forms
//! (`src/tiles/state.ts`).

/// What the Collision tool draws next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShapeMode {
    #[default]
    Box,
    Polygon,
}

impl ShapeMode {
    pub fn id(self) -> &'static str {
        match self {
            ShapeMode::Box => "box",
            ShapeMode::Polygon => "polygon",
        }
    }

    pub fn of(id: &str) -> ShapeMode {
        if id == "polygon" { ShapeMode::Polygon } else { ShapeMode::Box }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct TileUi {
    /// The tile the tile tools paint with (a tile key), or 0 for none picked yet.
    pub brush: u32,
    /// `FLIP_*` flags the brush paints with.
    pub flags: u32,
    /// Show the drawing repeated around itself, with edits wrapping across the edges (for seamless tiles).
    pub tile_mode: bool,
    /// The Tileset panel's size and grid form is open.
    pub size_form: bool,
    /// The Tileset panel's "add a custom value" form is open.
    pub value_form: bool,
    /// The terrain the edge buttons in the panel paint with (a terrain id), or 0 for the first one.
    pub terrain: u32,
    /// What the Collision tool draws next: a box or a many-sided shape.
    pub shape_mode: ShapeMode,
    /// Show every tile's collision shapes over the tile map while painting.
    pub show_shapes: bool,
    /// The tiles chosen together in the Tileset panel, for the actions that work on many.
    pub sel: super::selection::TileSel,
}

/// The grid start handle is shown and grabs clicks only with Alt held or while the grid form is open.
pub fn grid_handle_on(alt: bool, form_open: bool) -> bool {
    alt || form_open
}

/// A whole-number position wrapped into 0..size-1.
pub fn wrap(n: i64, size: i64) -> i64 {
    ((n % size) + size) % size
}
