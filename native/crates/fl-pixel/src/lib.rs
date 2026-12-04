//! The pixel workspace as pure logic: clean pixel shapes and lines, pixel perfect corners, brush footprints, outlines, dither
//! patterns, the spray, inks (plain, shading, dither, palette lock), mirror drawing and the palette sums. From `src/pixel/` and
//! `src/canvas/pixels.ts`, held to goldens from today's TypeScript (`test/native/pixel.gen.test.ts` writes `native/goldens/pixel/`).
//!
//! `fl-app` (`app/draw/pixel`) drives these on a pixel layer and puts the result in the document.

pub mod ase;
pub mod dither;
pub mod edges;
pub mod gradient;
pub mod convert;
pub mod ink;
pub mod jumble;
pub mod mask;
pub mod palette;
pub mod palette_io;
pub mod px;
pub mod quantise;
pub mod raster;
pub mod recolour;
pub mod resample;
pub mod saved;
pub mod spray;
pub mod stamp_from;
pub mod tone;
pub mod thick;
pub mod transform;
