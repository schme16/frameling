//! The draw ops a posed frame turns into, in view space (device pixels), and nothing else.
//!
//! Every transform (camera, instance matrices, zoom, device scale) is composed in f64 on the CPU by the scene builder and
//! applied to the geometry there, so an op only holds coordinates that are the size of the view. This is what keeps Vello on
//! the GPU honest (its transforms are f32 and it draws nothing far from the origin). Both back ends read the same ops.

use std::collections::BTreeSet;
use std::sync::Arc;

use kurbo::{Affine, BezPath};
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{BlendMode, Blob, Fill, Gradient, ImageAlphaType, ImageData, ImageFormat};

use crate::pixels::Bitmap;

/// A paint: a plain colour or a gradient. Alpha (the shape's opacity) is already folded into the colours.
#[derive(Clone, Debug)]
pub enum Paint {
    /// Straight (not premultiplied) sRGB.
    Solid(AlphaColor<Srgb>),
    /// A gradient, with the transform that takes its own space to view space (None when the gradient is already in view space).
    Gradient { gradient: Gradient, transform: Option<Affine> },
    /// A picture laid with its corner at a pixel of the view, 1:1 (what a dithered gradient becomes, see `dither.rs`).
    Picture(Arc<Picture>),
}

/// An 8-bit picture to paint with, straight (not premultiplied) alpha, row by row from the top left.
#[derive(Clone, Debug)]
pub struct Picture {
    /// Where its top left pixel sits in the view.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    /// The same bytes for Vello, as a blob made once: the card knows a blob it has seen by its id, so a picture that is kept from
    /// frame to frame is uploaded once and not again, and one that is let go is let go of.
    pub image: ImageData,
}

impl Picture {
    pub fn new(x: i32, y: i32, width: u32, height: u32, rgba: Vec<u8>) -> Picture {
        let rgba = Arc::new(rgba);
        let image = ImageData { data: Blob::new(rgba.clone()), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width, height };
        Picture { x, y, width, height, rgba, image }
    }
}

/// A view-space path that can be shared: the builder keeps the paths of strokes it has already worked out (`cache.rs`) and hands
/// the same one to every frame that draws it, so a scene of thousands of strokes is mostly reference counts. Reads like a
/// `BezPath`; a plain `BezPath` turns into one with `.into()`.
#[derive(Clone, Debug, Default)]
pub struct SharedPath(Arc<BezPath>);

impl SharedPath {
    /// The path to change: the others that share it keep theirs.
    pub fn make_mut(&mut self) -> &mut BezPath {
        Arc::make_mut(&mut self.0)
    }

    /// How many bytes the path takes (what the caches count).
    pub fn bytes(&self) -> usize {
        self.0.elements().len() * std::mem::size_of::<kurbo::PathEl>()
    }
}

impl std::ops::Deref for SharedPath {
    type Target = BezPath;
    fn deref(&self) -> &BezPath {
        &self.0
    }
}

impl From<BezPath> for SharedPath {
    fn from(p: BezPath) -> SharedPath {
        SharedPath(Arc::new(p))
    }
}

impl From<Arc<BezPath>> for SharedPath {
    fn from(p: Arc<BezPath>) -> SharedPath {
        SharedPath(p)
    }
}

/// One thing to draw. (Fills are the big variant; a scene is built once and walked once, so boxing would only add a hop.)
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum Op {
    /// Fill a path (view space).
    Fill { path: SharedPath, rule: Fill, paint: Paint },
    /// Lay a bitmap (a pixel layer, a tilemap) on the picture: `transform` takes its pixels to view space (composed in f64, over
    /// the part in view only). Sampled nearest neighbour, so every pixel is a hard block at any scale, unless `smooth` (a picture
    /// stretched to stand in for a sharper one), which blends between pixels.
    Image { image: Arc<Bitmap>, transform: Affine, smooth: bool },
    /// Start a layer: what follows is drawn on its own, then laid on what is under it with `blend` and `alpha`, cut to `clip`
    /// (the whole view when None).
    PushLayer { clip: Option<BezPath>, blend: BlendMode, alpha: f32 },
    /// Start a layer laid on what is under it with a blend mode Vello has no mix for (see [`PassBlend`]), pixel by pixel. It
    /// covers the whole view and ends with the next unmatched `PopLayer`, like any layer. The back ends cut the scene into passes
    /// around it (`passes.rs`).
    PushPassLayer { mode: PassBlend, alpha: f32 },
    /// Start a group that is drawn on its own, run through `chain` (the effects of a layer, folder or shape: `fx`), and then laid on
    /// what is under it, plainly and at full strength (a layer's own blend and fade are an enclosing `PushLayer`'s). Covers the whole
    /// view and ends with the next unmatched `PopLayer`. The back ends cut the scene into passes around it (`passes.rs`).
    PushFx { chain: Arc<crate::fx::Chain> },
    /// A chalk or charcoal line drawn by the card while the view moves (`tooth_gpu.rs`): its dabs and the paper's bumps are worked out
    /// per pixel there, at this very view, so it stays sharp at any zoom with no picture made. `m` takes the line's document pixels to
    /// view pixels. Only the canvas asks for these (`tooth::set_gpu`); the CPU back end draws the same line from its picture.
    Tooth { line: Arc<crate::tooth::ToothLine>, m: Affine },
    /// End the newest layer.
    PopLayer,
}

/// The three layer blend modes that Vello (and the canvas) have no operation for: Linear dodge, Subtract and Divide.
/// Mixed with the W3C compositing formula, as `src/effects/pixelBlend.ts` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassBlend {
    LinearDodge,
    Subtract,
    Divide,
}

/// A frame as ops.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// The picture's size in pixels.
    pub width: u32,
    pub height: u32,
    pub ops: Vec<Op>,
    /// Things the frame has that this wave does not draw (text, particles, bones...), in plain words. The frame is
    /// drawn without them.
    pub unsupported: BTreeSet<String>,
}

impl Scene {
    /// How many fills the scene has.
    pub fn fills(&self) -> usize {
        self.ops.iter().filter(|o| matches!(o, Op::Fill { .. })).count()
    }
}

/// Where the picture is looking: its size in pixels and the matrix that takes document pixels to it, composed in f64.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub width: u32,
    pub height: u32,
    /// Document pixels to picture pixels: `[a, b, c, d, e, f]`, x' = a x + c y + e.
    pub transform: [f64; 6],
}

impl View {
    /// What an export draws: the stage at `scale`, as big as the document times the scale, rounded (at least 1 pixel).
    pub fn export(doc_width: f64, doc_height: f64, scale: f64) -> View {
        View { width: (doc_width * scale).round().max(1.0) as u32, height: (doc_height * scale).round().max(1.0) as u32, transform: [scale, 0.0, 0.0, scale, 0.0, 0.0] }
    }

    /// An editor view: a `width` x `height` window on the stage panned so document point `centre` is at the window's middle,
    /// at `zoom` times `device_scale` pixels per document pixel.
    pub fn window(width: u32, height: u32, centre: (f64, f64), zoom: f64, device_scale: f64) -> View {
        let k = zoom * device_scale;
        View { width, height, transform: [k, 0.0, 0.0, k, width as f64 / 2.0 - centre.0 * k, height as f64 / 2.0 - centre.1 * k] }
    }
}

/// What to draw, as `RenderOptions` in render.ts.
#[derive(Clone, Copy, Debug)]
pub struct RenderOptions {
    /// Paint the document background.
    pub background: bool,
    /// Ignore layer visibility.
    pub include_hidden: bool,
    /// Look through the camera when the document has one.
    pub camera: bool,
    /// How far (in picture pixels) the straight pieces curves are cut into may stray from the true curve; 0 keeps the curves
    /// for the engine to cut. The engines cut at about a quarter of a pixel, which is visibly rough on edges (mean error against
    /// an 8x supersampled truth, 0.33 of 255 on a curved fill, against 0.05 at 0.03), so the builder cuts finely itself.
    pub flatten: f64,
    /// Dither gradients: each is worked out pixel by pixel with a fine noise before it is rounded to 8 bits, so a long smooth
    /// ramp shows no steps (neither Vello nor vello_cpu dithers). Costs the CPU a pass over the gradient's pixels.
    pub dither: bool,
    /// Close the faint seam between opaque flat-colour shapes of a drawing that share an edge (see `seams.rs`).
    pub seams: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions { background: true, include_hidden: false, camera: true, flatten: 0.03, dither: true, seams: true }
    }
}
