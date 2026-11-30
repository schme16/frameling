//! The CPU back end: vello_cpu draws the scene into 8-bit premultiplied pixels. Used by the tests and, later, exports.

use anyhow::{Result, bail};
use kurbo::Affine;
use std::sync::Arc;

use vello::peniko::{BlendMode, Extend, Fill, ImageAlphaType, ImageQuality, ImageSampler};
use vello_cpu::{Image as PaintImage, ImageSource, PixelMetadata, Pixmap, RasterizerSettings, RenderContext, RenderMode, RenderSettings, Resources};

use crate::golden::Image;
use crate::scene::{Op, Paint, Scene};

/// How the CPU back end draws.
#[derive(Clone, Copy, Debug)]
pub struct CpuOptions {
    /// Worker threads (0 = this thread only).
    pub threads: u16,
    /// The f32 pipeline (exact colours, slower) instead of the 8-bit fast one.
    pub quality: bool,
}

impl Default for CpuOptions {
    fn default() -> Self {
        CpuOptions { threads: 0, quality: true }
    }
}

/// Draws a scene on the CPU. The picture has straight alpha (what the goldens hold).
pub fn render_cpu(scene: &Scene, opts: CpuOptions) -> Result<Image> {
    if scene.width == 0 || scene.height == 0 || scene.width > u16::MAX as u32 || scene.height > u16::MAX as u32 {
        bail!("{}x{} is not a size vello_cpu can draw", scene.width, scene.height);
    }
    let (w, h) = (scene.width as u16, scene.height as u16);
    let mut ctx = RenderContext::new_with(w, h, RenderSettings { num_threads: opts.threads, ..Default::default() });
    ctx.set_transform(Affine::IDENTITY);
    for op in &scene.ops {
        match op {
            Op::Fill { path, rule, paint } => {
                ctx.set_fill_rule(*rule);
                match paint {
                    Paint::Solid(c) => {
                        ctx.reset_paint_transform();
                        ctx.set_paint(*c);
                    }
                    Paint::Gradient { gradient, transform } => {
                        match transform {
                            Some(t) => ctx.set_paint_transform(*t),
                            None => ctx.reset_paint_transform(),
                        }
                        ctx.set_paint(gradient.clone());
                    }
                }
                ctx.fill_path(path);
            }
            Op::Image { image, transform } => {
                let pm = Pixmap::from_parts(image.rgba.to_vec(), image.width as u16, image.height as u16, PixelMetadata { may_have_transparency: true, alpha_type: ImageAlphaType::Alpha });
                // Nearest neighbour, and nothing outside the bitmap: the rectangle below is what shows.
                let sampler = ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: ImageQuality::Low, alpha: 1.0 };
                ctx.set_fill_rule(Fill::NonZero);
                ctx.set_paint_transform(*transform);
                ctx.set_paint(PaintImage { image: ImageSource::Pixmap(Arc::new(pm)), sampler });
                let mut rect = kurbo::BezPath::new();
                for (k, p) in crate::pixels::image_quad(image, transform).into_iter().enumerate() {
                    if k == 0 {
                        rect.move_to(p);
                    } else {
                        rect.line_to(p);
                    }
                }
                rect.close_path();
                ctx.fill_path(&rect);
            }
            Op::PushLayer { clip, blend, alpha } => {
                ctx.set_fill_rule(Fill::NonZero);
                let b: BlendMode = *blend;
                ctx.push_layer(clip.as_ref(), Some(b), Some(*alpha), None, None);
            }
            Op::PopLayer => ctx.pop_layer(),
        }
    }
    ctx.flush();
    let mut pm = vello_cpu::Pixmap::new(w, h);
    let st = RasterizerSettings { render_mode: if opts.quality { RenderMode::OptimizeQuality } else { RenderMode::OptimizeSpeed }, ..Default::default() };
    let mut res = Resources::new();
    ctx.render_with(&mut pm, &mut res, st);
    Image::from_premultiplied(scene.width, scene.height, pm.data_as_u8_slice().to_vec())
}
