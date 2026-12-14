//! The tile workspace: tilesets, tilemap layers, terrains, collision shapes and editing one tile on the canvas (`src/tiles`). Held to
//! `native/goldens/tiles` (`test/native/tiles.gen.test.ts`): the pure functions one by one (`tests/tiles_core.rs`) and scenes of
//! tools, ops and commands run through the store (`tests/tiles_scenes.rs`).

pub mod cells;
pub mod cover;
pub mod data;
pub mod model;
pub mod pick;
pub mod props;
pub mod selection;
pub mod shapes;
pub mod slots;
pub mod terrain;
pub mod edit;
pub mod ops;
pub mod ui;
