//! The GPU back end: Vello on wgpu, drawing the scene into a texture and reading it back (headless), or into a texture
//! someone else shows (the app's canvas, later).

use anyhow::{Context, Result, anyhow, bail};
use kurbo::{Affine, Rect, Shape};
use vello::peniko::{Blob, BlendMode, Brush, Extend, Fill, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality, ImageSampler};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions};

use crate::golden::Image;
use crate::passes::{render_in_passes, Item, Pass};
use crate::scene::{Op, Paint, Scene};

/// A straight-alpha picture as a brush, drawn 1:1 (nearest) from its own top left.
fn image_brush(width: u32, height: u32, rgba: Vec<u8>) -> ImageBrush {
    let image = ImageData { data: Blob::from(rgba), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width, height };
    ImageBrush { image, sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: ImageQuality::Low, alpha: 1.0 } }
}

/// Vello with a device to run on.
pub struct GpuRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    renderer: Renderer,
    /// The adapter's name, for logs and sheets.
    pub adapter: String,
    target: Option<(u32, u32, wgpu::Texture)>,
    /// The strip a banded draw renders into before copying it across (see `bands`).
    band: Option<(u32, u32, wgpu::Texture)>,
}

impl GpuRenderer {
    /// Opens an adapter of its own (the one named in `FL_GPU_ADAPTER`, else the fastest) and starts Vello on it. `Ok(None)`
    /// when this machine has no adapter, so a test can skip instead of failing.
    pub fn new() -> Result<Option<GpuRenderer>> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let want = std::env::var("FL_GPU_ADAPTER").ok();
            let adapter = match want {
                Some(w) => instance.enumerate_adapters(wgpu::Backends::all()).await.into_iter().find(|a| a.get_info().name.contains(&w)),
                None => instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() }).await.ok(),
            };
            let Some(adapter) = adapter else { return Ok(None) };
            let name = adapter.get_info().name;
            let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await.with_context(|| format!("open {name}"))?;
            Ok(Some(GpuRenderer::from_device(device, queue, name)?))
        })
    }

    /// Vello on a device the caller already has (the app's own, so the picture can go straight into its textures).
    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue, adapter: String) -> Result<GpuRenderer> {
        let renderer = Renderer::new(&device, RendererOptions { use_cpu: false, antialiasing_support: AaSupport::area_only(), num_init_threads: None, pipeline_cache: None }).map_err(|e| anyhow!("start vello: {e:?}"))?;
        Ok(GpuRenderer { device, queue, renderer, adapter, target: None, band: None })
    }

    fn vello_scene(width: u32, height: u32, items: &[Item<'_>], pictures: &[Vec<u8>], shift: Affine) -> vello::Scene {
        let mut sc = vello::Scene::new();
        let view = Rect::new(0.0, 0.0, width as f64, height as f64);
        for item in items {
            match item {
                Item::Op(Op::Fill { path, rule, paint }) => match paint {
                    Paint::Solid(c) => sc.fill(*rule, shift, &Brush::Solid(*c), None, path),
                    Paint::Gradient { gradient, transform } => sc.fill(*rule, shift, &Brush::Gradient(gradient.clone()), *transform, path),
                    Paint::Picture(p) => sc.fill(*rule, shift, &Brush::Image(image_brush(p.width, p.height, p.rgba.clone())), Some(Affine::translate((p.x as f64, p.y as f64))), path),
                },
                Item::Op(Op::Image { image, transform }) => {
                    let mut rect = kurbo::BezPath::new();
                    for (k, p) in crate::pixels::image_quad(image, transform).into_iter().enumerate() {
                        if k == 0 {
                            rect.move_to(p);
                        } else {
                            rect.line_to(p);
                        }
                    }
                    rect.close_path();
                    let brush = ImageBrush { image: image.image.clone(), sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: ImageQuality::Low, alpha: 1.0 } };
                    sc.fill(Fill::NonZero, shift, &Brush::Image(brush), Some(*transform), &rect);
                }
                Item::Op(Op::PushLayer { clip, blend, alpha }) => match clip {
                    Some(p) => sc.push_layer(Fill::NonZero, *blend, *alpha, shift, p),
                    None => sc.push_layer(Fill::NonZero, *blend, *alpha, shift, &view.to_path(0.1)),
                },
                // A pixel layer is cut out into a pass of its own before it gets here; if one is left it is drawn plainly.
                Item::Op(Op::PushPixelLayer { alpha, .. }) => sc.push_layer(Fill::NonZero, BlendMode::default(), *alpha, shift, &view.to_path(0.1)),
                Item::Op(Op::PopLayer) => sc.pop_layer(),
                Item::Picture(i) => sc.fill(Fill::NonZero, shift, &Brush::Image(image_brush(width, height, pictures[*i].clone())), None, &view),
            }
        }
        sc
    }

    fn scene_items(scene: &Scene) -> Vec<Item<'_>> {
        scene.ops.iter().map(Item::Op).collect()
    }

    /// Draws the scene into `view` (an Rgba8Unorm texture with storage binding, the scene's size). A scene with a layer that
    /// needs a pass of its own (Linear dodge, Subtract, Divide) is drawn in passes and read back, then put in the texture.
    pub fn render_to_view(&mut self, scene: &Scene, view: &wgpu::TextureView) -> Result<()> {
        if scene.ops.iter().any(|o| matches!(o, Op::PushPixelLayer { .. })) {
            let rgba = render_in_passes(self, scene)?;
            let tex = view.texture();
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(scene.width * 4), rows_per_image: Some(scene.height) },
                wgpu::Extent3d { width: scene.width, height: scene.height, depth_or_array_layers: 1 },
            );
            return Ok(());
        }
        self.draw_items(scene.width, scene.height, &Self::scene_items(scene), &[], view)
    }

    fn draw_items(&mut self, width: u32, height: u32, items: &[Item<'_>], pictures: &[Vec<u8>], view: &wgpu::TextureView) -> Result<()> {
        let bands = bands(width, height, items);
        if bands <= 1 {
            let sc = Self::vello_scene(width, height, items, pictures, Affine::IDENTITY);
            let params = RenderParams { base_color: vello::peniko::color::palette::css::TRANSPARENT, width, height, antialiasing_method: AaConfig::Area };
            return self.renderer.render_to_texture(&self.device, &self.queue, &sc, view, &params).map_err(|e| anyhow!("vello: {e:?}"));
        }
        // Vello keeps some of its working memory in buffers of a fixed size (a few million entries) and draws nothing once one is
        // full: a scene with many layers over a big picture fills the blend memory (4096 tiles' worth). So a big picture is drawn
        // in strips, each with a share of the work, and the strips are copied into place on the card.
        let dest = view.texture().clone();
        let strip = (height.div_ceil(bands)).div_ceil(16) * 16;
        let mut y = 0;
        while y < height {
            let h = strip.min(height - y);
            let band = self.band_view(width, strip);
            let sc = Self::vello_scene(width, height, items, pictures, Affine::translate((0.0, -(y as f64))));
            let params = RenderParams { base_color: vello::peniko::color::palette::css::TRANSPARENT, width, height: h, antialiasing_method: AaConfig::Area };
            // The scene is clipped to the strip's own size, so what lies below it is left out.
            self.renderer.render_to_texture(&self.device, &self.queue, &sc, &band.1, &params).map_err(|e| anyhow!("vello: {e:?}"))?;
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            enc.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo { texture: &band.0, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyTextureInfo { texture: &dest, mip_level: 0, origin: wgpu::Origin3d { x: 0, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                wgpu::Extent3d { width, height: h, depth_or_array_layers: 1 },
            );
            self.queue.submit([enc.finish()]);
            y += h;
        }
        Ok(())
    }

    /// The strip texture, made again only when it has to be bigger.
    fn band_view(&mut self, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
        if self.band.as_ref().is_none_or(|b| (b.0, b.1) != (w, h)) {
            let t = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("fl-render strip"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            self.band = Some((w, h, t));
        }
        let t = self.band.as_ref().unwrap().2.clone();
        let v = t.create_view(&wgpu::TextureViewDescriptor::default());
        (t, v)
    }

    /// Draws the scene into the renderer's own target and waits for the card to finish, without reading anything back (for timing).
    pub fn render_wait(&mut self, scene: &Scene) -> Result<()> {
        let (w, h) = (scene.width, scene.height);
        let view = self.target_view(w, h)?;
        self.render_to_view(scene, &view)?;
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        Ok(())
    }

    fn target_view(&mut self, w: u32, h: u32) -> Result<wgpu::TextureView> {
        if w == 0 || h == 0 {
            bail!("{w}x{h} is not a size to draw");
        }
        if self.target.as_ref().map(|t| (t.0, t.1)) != Some((w, h)) {
            let t = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("fl-render target"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.target = Some((w, h, t));
        }
        Ok(self.target.as_ref().unwrap().2.create_view(&wgpu::TextureViewDescriptor::default()))
    }

    /// Draws the scene and reads the picture back. Vello writes straight (not premultiplied) alpha, which is what the goldens hold.
    pub fn render(&mut self, scene: &Scene) -> Result<Image> {
        let rgba = render_in_passes(self, scene)?;
        Image::new(scene.width, scene.height, rgba)
    }

    fn read_back(&self, tex: &wgpu::Texture, w: u32, h: u32) -> Result<Vec<u8>> {
        let bpr = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().context("read back")?.map_err(|e| anyhow!("map: {e:?}"))?;
        let data = buf.slice(..).get_mapped_range().map_err(|e| anyhow!("range: {e:?}"))?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            out.extend_from_slice(&data[(y * bpr) as usize..(y * bpr + w * 4) as usize]);
        }
        Ok(out)
    }
}

/// How many strips a picture of this size and this scene is drawn in: one, unless Vello's fixed blend memory (4096 spills of a 16 x 16
/// tile) or its fixed picture size would run out. A layer that starts deeper than Vello's four blend slots spills in every tile it
/// covers, so the tiles those layers cover are counted, and each strip is given about half of what the memory holds.
pub(crate) fn bands(width: u32, height: u32, items: &[Item<'_>]) -> u32 {
    const SPILLS: f64 = 4096.0;
    let tiles_wide = width.div_ceil(16) as f64;
    let view_tiles = tiles_wide * height.div_ceil(16) as f64;
    let mut depth = 0u32;
    let mut spilled = 0.0f64;
    for item in items {
        match item {
            Item::Op(Op::PushLayer { clip, .. }) => {
                depth += 1;
                if depth > 4 {
                    spilled += match clip {
                        None => view_tiles,
                        Some(p) => {
                            let b = p.bounding_box();
                            let w = (b.x1.min(width as f64) - b.x0.max(0.0)).max(0.0);
                            let h = (b.y1.min(height as f64) - b.y0.max(0.0)).max(0.0);
                            (w / 16.0 + 1.0).ceil() * (h / 16.0 + 1.0).ceil()
                        }
                    };
                }
            }
            Item::Op(Op::PushPixelLayer { .. }) => {
                depth += 1;
                if depth > 4 {
                    spilled += view_tiles;
                }
            }
            Item::Op(Op::PopLayer) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let by_blend = (spilled / (SPILLS / 2.0)).ceil();
    // Picture size alone: a few million pixels at a time.
    let by_size = ((width as f64 * height as f64) / 2_100_000.0).ceil();
    (by_blend.max(by_size).max(1.0) as u32).min((height / 16).max(1)).min(32)
}

impl Pass for GpuRenderer {
    fn draw(&mut self, width: u32, height: u32, items: &[Item<'_>], pictures: &[Vec<u8>]) -> Result<Vec<u8>> {
        let view = self.target_view(width, height)?;
        let tex = self.target.as_ref().unwrap().2.clone();
        self.draw_items(width, height, items, pictures, &view)?;
        self.read_back(&tex, width, height)
    }
}

#[cfg(test)]
mod band_tests {
    use super::*;
    use vello::peniko::BlendMode;

    fn nested(depth: usize) -> Vec<Op> {
        let mut ops: Vec<Op> = (0..depth).map(|_| Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: 1.0 }).collect();
        ops.extend((0..depth).map(|_| Op::PopLayer));
        ops
    }

    fn count(ops: &[Op], w: u32, h: u32) -> u32 {
        let items: Vec<Item> = ops.iter().map(Item::Op).collect();
        bands(w, h, &items)
    }

    #[test]
    fn a_shallow_scene_is_one_strip_and_a_deep_big_one_is_cut() {
        // Four blend slots are free: nothing spills however big the picture.
        assert_eq!(count(&nested(4), 1400, 900), 1);
        // A fifth layer over the whole of a window spills in every tile: 88 x 57 tiles is more than half of what the memory holds.
        assert!(count(&nested(5), 1400, 900) > 1);
        // The same layers over a small picture fit.
        assert_eq!(count(&nested(5), 640, 400), 1);
        // Deeper means more spills in each tile, so more strips.
        assert!(count(&nested(8), 1400, 900) > count(&nested(5), 1400, 900));
        // And a very big picture is cut by size alone.
        assert!(count(&nested(1), 3840, 2160) > 1);
    }
}
