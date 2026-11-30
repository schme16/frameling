//! fl-render: the picture. Today's pictures (`golden`) and the thing that draws them: an engine-neutral scene builder
//! (`build`: a posed document, a frame and a view become draw ops, every matrix composed in f64) and two back ends over
//! the same ops, vello_cpu (`cpu`, tests and exports) and Vello on wgpu (`gpu`).
//!
//! This wave draws the vector picture: background, fills, brush strokes, line styles and dashes, trims, tips, gradients,
//! symbols, tweens, repeats, the camera, scale, folders and layer opacity, and pixel layers and tilemaps (`pixels`, as
//! images sampled nearest neighbour). Blend modes, masks, effects, text and particles come later: a frame that has them is drawn without them and says so in `Scene::unsupported`.

pub mod build;
pub mod cpu;
pub mod golden;
pub mod gpu;
pub mod pixels;
pub mod scene;
pub mod tolerance;

use anyhow::Result;
use serde_json::Value;

pub use build::{build_scene, build_scene_blobs};
pub use cpu::{render_cpu, CpuOptions};
pub use gpu::GpuRenderer;
pub use scene::{Op, Paint, RenderOptions, Scene, View};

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
