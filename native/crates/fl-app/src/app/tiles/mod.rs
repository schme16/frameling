//! The tile workspace in the app: the Tileset panel, the tile tools' options, the banner over the canvas while a tile is open, and the tile
//! commands (`src/tiles`). The tools themselves are in `draw/tile`, the logic in `fl_doc::tiles`.

pub mod banner;
pub mod commands;
pub mod options;
pub mod panel;
pub mod slots_ui;
pub mod thumbs;

use fl_doc::tiles::ops::Tiles;
use std::cell::RefCell;
use std::rc::Rc;

/// What the parts of the tile workspace share: the tile state.
#[derive(Clone, Default)]
pub struct TileHub {
    pub tiles: Rc<RefCell<Tiles>>,
}
