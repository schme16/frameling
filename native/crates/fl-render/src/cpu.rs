//! The CPU back end: vello_cpu draws the scene into 8-bit premultiplied pixels. Used by the tests and, later, exports.

use std::sync::Arc;

use anyhow::{Result, bail};
use kurbo::{Affine, Rect};
use vello::peniko::{BlendMode, Compose, Extend, Fill, ImageQuality, ImageSampler};
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Image as PaintImage, ImageSource, PixelMetadata, Pixmap, RasterizerSettings, RenderContext, RenderMode, RenderSettings, Resources};

use crate::golden::Image;
use crate::passes::{render_in_passes, Item, Pass};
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

/// Draws a scene on the CPU. The picture has straight alpha (what the goldens hold). Layers with a blend that needs the pixels
/// under them are drawn in passes (`passes.rs`).
pub fn render_cpu(scene: &Scene, opts: CpuOptions) -> Result<Image> {
    if scene.width == 0 || scene.height == 0 || scene.width > u16::MAX as u32 || scene.height > u16::MAX as u32 {
        bail!("{}x{} is not a size vello_cpu can draw", scene.width, scene.height);
    }
    let rgba = render_in_passes(&mut CpuPass { opts }, scene)?;
    Image::new(scene.width, scene.height, rgba)
}

struct CpuPass {
    opts: CpuOptions,
}

/// A whole-view picture as a paint: straight alpha, drawn 1:1 (nearest, so every pixel lands on its own).
fn picture_paint(w: u16, h: u16, rgba: &[u8]) -> PaintImage {
    let pm = Pixmap::from_parts(rgba.to_vec(), w, h, PixelMetadata::new(ImageAlphaType::Alpha, true));
    PaintImage { image: ImageSource::Pixmap(Arc::new(pm)), sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: ImageQuality::Low, alpha: 1.0 } }
}

/// Lays a straight-alpha picture whose pixels `transform` takes to the view, inside `quad` (nearest neighbour, or blended when `smooth`).
fn lay_picture(ctx: &mut RenderContext, rgba: &[u8], width: u32, height: u32, transform: &Affine, quad: [kurbo::Point; 4], smooth: bool) {
    let pm = Pixmap::from_parts(rgba.to_vec(), width as u16, height as u16, PixelMetadata { may_have_transparency: true, alpha_type: ImageAlphaType::Alpha });
    // Nothing outside the bitmap: the rectangle below is what shows.
    let sampler = ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: if smooth { ImageQuality::Medium } else { ImageQuality::Low }, alpha: 1.0 };
    ctx.set_fill_rule(Fill::NonZero);
    ctx.set_paint_transform(*transform);
    ctx.set_paint(PaintImage { image: ImageSource::Pixmap(Arc::new(pm)), sampler });
    let mut rect = kurbo::BezPath::new();
    for (k, p) in quad.into_iter().enumerate() {
        if k == 0 {
            rect.move_to(p);
        } else {
            rect.line_to(p);
        }
    }
    rect.close_path();
    ctx.fill_path(&rect);
}

fn cpu_blend(b: BlendMode) -> BlendMode {
    // vello_cpu has the one plus, which holds the sum to what alpha allows (the GPU's PlusLighter).
    if b.compose == Compose::PlusLighter { BlendMode::new(b.mix, Compose::Plus) } else { b }
}

impl Pass for CpuPass {
    fn draw(&mut self, width: u32, height: u32, items: &[Item<'_>], pictures: &[Vec<u8>]) -> Result<Vec<u8>> {
        let (w, h) = (width as u16, height as u16);
        let mut ctx = RenderContext::new_with(w, h, RenderSettings { num_threads: self.opts.threads, ..Default::default() });
        ctx.set_transform(Affine::IDENTITY);
        let view = Rect::new(0.0, 0.0, width as f64, height as f64);
        for item in items {
            match item {
                Item::Op(Op::Fill { path, rule, paint }) => {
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
                        Paint::Picture(p) => {
                            ctx.set_paint_transform(Affine::translate((p.x as f64, p.y as f64)));
                            ctx.set_paint(picture_paint(p.width as u16, p.height as u16, &p.rgba));
                        }
                    }
                    ctx.fill_path(path);
                }
                Item::Op(Op::Image { image, transform, smooth }) => {
                    let quad = crate::pixels::image_quad(image, transform);
                    lay_picture(&mut ctx, &image.rgba, image.width, image.height, transform, quad, *smooth);
                }
                // Drawn from its own picture at this view (the card's way of drawing it is not here).
                Item::Op(Op::Tooth { line, m }) => {
                    if let Some((pic, at)) = line.picture(m) {
                        let quad = [at * kurbo::Point::new(0.0, 0.0), at * kurbo::Point::new(pic.width as f64, 0.0), at * kurbo::Point::new(pic.width as f64, pic.height as f64), at * kurbo::Point::new(0.0, pic.height as f64)];
                        lay_picture(&mut ctx, &pic.rgba, pic.width, pic.height, &at, quad, false);
                    }
                }
                Item::Op(Op::PushLayer { clip, blend, alpha }) => {
                    ctx.set_fill_rule(Fill::NonZero);
                    ctx.push_layer(clip.as_ref(), Some(cpu_blend(*blend)), Some(*alpha), None, None);
                }
                // A pixel layer is cut out into a pass of its own before it gets here; if one is left it is drawn plainly.
                Item::Op(Op::PushPassLayer { alpha, .. }) => {
                    ctx.set_fill_rule(Fill::NonZero);
                    ctx.push_layer(None, None, Some(*alpha), None, None);
                }
                // Likewise a group with effects: drawn plainly, without them.
                Item::Op(Op::PushFx { .. }) => {
                    ctx.set_fill_rule(Fill::NonZero);
                    ctx.push_layer(None, None, None, None, None);
                }
                Item::Op(Op::PopLayer) => ctx.pop_layer(),
                Item::Picture(i) => {
                    ctx.set_fill_rule(Fill::NonZero);
                    ctx.reset_paint_transform();
                    ctx.set_paint(picture_paint(w, h, &pictures[*i]));
                    ctx.fill_rect(&view);
                }
            }
        }
        ctx.flush();
        let mut pm = vello_cpu::Pixmap::new(w, h);
        let st = RasterizerSettings { render_mode: if self.opts.quality { RenderMode::OptimizeQuality } else { RenderMode::OptimizeSpeed }, ..Default::default() };
        let mut res = Resources::new();
        ctx.render_with(&mut pm, &mut res, st);
        Ok(Image::from_premultiplied(width, height, pm.data_as_u8_slice().to_vec())?.rgba)
    }
}
