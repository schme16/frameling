//! fl-render: the picture. Today's pictures (`golden`) and the thing that draws them: an engine-neutral scene builder
//! (`build`: a posed document, a frame and a view become draw ops, every matrix composed in f64) and two back ends over
//! the same ops, vello_cpu (`cpu`, tests and exports) and Vello on wgpu (`gpu`).
//!
//! This wave draws the vector picture: background, fills, brush strokes, line styles and dashes, trims, tips, gradients,
//! symbols, tweens, repeats, the camera, scale, folders and layer opacity, and pixel layers and tilemaps (`pixels`, as
//! images sampled nearest neighbour). Layer and folder blend modes, clipping to the layer
//! below and masks are in (`composite`, `passes`), and so are the seam fix (`seams`) and gradient dither (`dither`), and the effects of
//! layers, folders, masks, single shapes and the layers inside a symbol (`fx`: soften, glow, shadow, colour adjust, outline, pixelate, film
//! grain, wave, colour fringe, dark corners, motion blur and paper tooth, on the card and on the CPU). Text and particles come later: a
//! frame that has them is drawn without them and says so in `Scene::unsupported`.

pub mod build;
pub mod cache;
pub mod composite;
pub mod cpu;
pub mod dither;
pub mod filter;
pub mod fx;
pub mod golden;
pub mod gpu;
pub mod layers;
pub mod measure;
pub mod mesh;
pub mod pixels;
pub mod reference;
pub mod passes;
pub mod samples;
pub mod scene;
pub mod seams;
pub mod symbol_space;
pub mod tolerance;
pub mod tooth;
pub mod tooth_gpu;

use anyhow::Result;
use serde_json::Value;

pub use build::{seed_plain_stroke, stroke_flat_key, stroke_local_key, plain_stroke_op, plain_stroke_op_grown, stamp_ops, bristle_ops, LiveBristleFlat, LiveFlat, LiveStampFlat, build_ghost_scene, build_ghost_scene_leaving, build_scene, build_scene_blobs, build_scene_leaving, Leave};
pub use cpu::{render_cpu, CpuOptions};
pub use gpu::GpuRenderer;
pub use scene::{Op, Paint, Picture, RenderOptions, Scene, View};

/// A frame of a document as ops, for an export at `scale` (the size is the stage times the scale, rounded).
pub fn export_scene(doc: &Value, frame: f64, scale: f64, opts: &RenderOptions) -> Scene {
    let w = doc.get("width").and_then(Value::as_f64).unwrap_or(1.0);
    let h = doc.get("height").and_then(Value::as_f64).unwrap_or(1.0);
    build_scene(doc, frame, opts, &View::export(w, h, scale))
}

/// A frame drawn on the CPU at `scale`.
pub fn render_frame_cpu(doc: &Value, frame: f64, scale: f64, opts: &RenderOptions) -> Result<golden::Image> {
    render_cpu(&export_scene(doc, frame, scale, opts), CpuOptions::default())
}
