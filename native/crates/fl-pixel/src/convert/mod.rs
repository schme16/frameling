//! Turn into pixels and Turn into shapes (`src/convert/`): the two halves of going between vector and pixel art. This is the maths and the
//! document edits, held to today's TypeScript (`goldens/pixelrest3/convert.json.gz`); the dialog, the rendering and the commands are in
//! `fl-app/src/app/convert/`.
//!
//! The colour separation is the palette quantiser the pixel tools already use; the tracing is `fl_geom::trace` (marching squares with holes) and
//! the curve fitting is `fl_geom::bezier`.

pub mod apply;
pub mod raster;
pub mod scope;
pub mod separate;
pub mod shapes;
pub mod size;

/// What is being turned into what: shapes into pixels, or pixels into shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Pixels,
    Shapes,
}

impl Way {
    pub fn id(self) -> &'static str {
        match self {
            Way::Pixels => "pixels",
            Way::Shapes => "shapes",
        }
    }

    /// What the undo step is called.
    pub fn name(self) -> &'static str {
        match self {
            Way::Pixels => "Turn into pixels",
            Way::Shapes => "Turn into shapes",
        }
    }
}
