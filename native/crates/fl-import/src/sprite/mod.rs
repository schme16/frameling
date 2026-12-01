//! Pixel art import (`src/pixel/import/`): a picture and the choices about it become a sprite (frames cut by a grid, by gutters or taken
//! as they are), then a new drawing or layers and boards added to the open one, in one of the four ways.

pub mod build;
pub mod slicing;

pub use build::*;
pub use slicing::*;
