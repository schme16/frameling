//! The GPU back end: Vello on wgpu, drawing the scene into a texture and reading it back (headless), or into a texture
//! someone else shows (the app's canvas, later).

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use kurbo::{Affine, Rect, Shape};
use vello::peniko::{BlendMode, Brush, Extend, Fill, ImageBrush, ImageData, ImageQuality, ImageSampler};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions};

use crate::golden::Image;
use crate::layers::LayerTextures;
use crate::passes::{pass_plan, Item};
use crate::scene::{Op, PassBlend, Paint, Scene};
use crate::fx::{self, gpu::GpuFx};
use crate::tooth_gpu::ToothGpu;

/// A straight-alpha picture as a brush, drawn 1:1 (nearest) from its own top left.
fn image_brush(image: ImageData) -> ImageBrush {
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
    /// Whole-picture textures that are free to use again, each already known to Vello as an image (so a layer's picture can be
    /// laid into the next pass without a trip through the CPU).
    pool: Vec<Surface>,
    /// The blend for Linear dodge, Subtract and Divide, made the first time a scene needs it.
    blend: Option<BlendPipeline>,
    /// Big pixel layers kept as textures (`layers.rs`), and which image each of the scene being drawn uses.
    layers: LayerTextures,
    layer_images: HashMap<usize, ImageData>,
    /// The effects' pipelines and working pictures (`fx`).
    fx: GpuFx,
    /// Chalk lines drawn by the card (`tooth_gpu.rs`).
    tooth: ToothGpu,
}

/// A whole-picture texture, registered with Vello as an image.
struct Surface {
    tex: wgpu::Texture,
    image: ImageData,
}

struct BlendPipeline {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

/// How many free pictures the renderer keeps for the next frame.
const POOL_MAX: usize = 6;

impl GpuRenderer {
    /// Opens an adapter of its own (the one named in `FL_GPU_ADAPTER`, else the fastest) and starts Vello on it. `Ok(None)`
    /// when this machine has no adapter, so a test can skip instead of failing. `FL_GPU_ADAPTER=none` names none on purpose.
    pub fn new() -> Result<Option<GpuRenderer>> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let want = std::env::var("FL_GPU_ADAPTER").ok().filter(|w| !w.is_empty());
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
        Ok(GpuRenderer { device, queue, renderer, adapter, target: None, band: None, pool: Vec::new(), blend: None, layers: LayerTextures::default(), layer_images: HashMap::new(), fx: GpuFx::default(), tooth: ToothGpu::default() })
    }

    fn vello_scene(width: u32, height: u32, items: &[Item<'_>], pictures: &[ImageData], layers: &HashMap<usize, ImageData>, shift: Affine) -> vello::Scene {
        let mut sc = vello::Scene::new();
        let view = Rect::new(0.0, 0.0, width as f64, height as f64);
        // Vello throws its image atlas away when it draws a scene that has no images or gradients in it (it reads the atlas size as
        // nothing), and the pictures kept from frame to frame then come out blank in the next scene that uses them. One gradient,
        // invisible and a pixel big, in every scene stops that.
        let clear = vello::peniko::color::AlphaColor::<vello::peniko::color::Srgb>::new([0.0, 0.0, 0.0, 0.0]);
        let keep_atlas = vello::peniko::Gradient::new_linear((0.0, 0.0), (1.0, 0.0)).with_stops([clear, clear]);
        sc.fill(Fill::NonZero, Affine::IDENTITY, &Brush::Gradient(keep_atlas), None, &Rect::new(0.0, 0.0, 1.0, 1.0));
        for item in items {
            match item {
                Item::Op(Op::Fill { path, rule, paint }) => match paint {
                    Paint::Solid(c) => sc.fill(*rule, shift, &Brush::Solid(*c), None, &**path),
                    Paint::Gradient { gradient, transform } => sc.fill(*rule, shift, &Brush::Gradient(gradient.clone()), *transform, &**path),
                    Paint::Picture(p) => sc.fill(*rule, shift, &Brush::Image(image_brush(p.image.clone())), Some(Affine::translate((p.x as f64, p.y as f64))), &**path),
                },
                Item::Op(Op::Image { image, transform, smooth }) => {
                    let mut rect = kurbo::BezPath::new();
                    for (k, p) in crate::pixels::image_quad(image, transform).into_iter().enumerate() {
                        if k == 0 {
                            rect.move_to(p);
                        } else {
                            rect.line_to(p);
                        }
                    }
                    rect.close_path();
                    // A big pixel layer is drawn from the texture the card keeps for it.
                    let picture = layers.get(&(Arc::as_ptr(&image.rgba) as usize)).unwrap_or(&image.image);
                    let brush = ImageBrush { image: picture.clone(), sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: if *smooth { ImageQuality::Medium } else { ImageQuality::Low }, alpha: 1.0 } };
                    sc.fill(Fill::NonZero, shift, &Brush::Image(brush), Some(*transform), &rect);
                }
                Item::Op(Op::PushLayer { clip, blend, alpha }) => match clip {
                    Some(p) => sc.push_layer(Fill::NonZero, *blend, *alpha, shift, p),
                    None => sc.push_layer(Fill::NonZero, *blend, *alpha, shift, &view.to_path(0.1)),
                },
                // A pixel layer is cut out into a pass of its own before it gets here; if one is left it is drawn plainly.
                Item::Op(Op::PushPassLayer { alpha, .. }) => sc.push_layer(Fill::NonZero, BlendMode::default(), *alpha, shift, &view.to_path(0.1)),
                // Likewise a group with effects: drawn plainly, without them.
                Item::Op(Op::PushFx { .. }) => sc.push_layer(Fill::NonZero, BlendMode::default(), 1.0, shift, &view.to_path(0.1)),
                Item::Op(Op::PopLayer) => sc.pop_layer(),
                // Drawn by the card into a picture of its own before it gets here (`GpuRun::surface`).
                Item::Op(Op::Tooth { .. }) => {}
                Item::Picture(i) => sc.fill(Fill::NonZero, shift, &Brush::Image(image_brush(pictures[*i].clone())), None, &view),
            }
        }
        sc
    }

    fn scene_items(scene: &Scene) -> Vec<Item<'_>> {
        scene.ops.iter().map(Item::Op).collect()
    }

    /// Draws the scene into `view` (an Rgba8Unorm texture with storage binding, the scene's size). A scene with a layer that
    /// needs a pass of its own (Linear dodge, Subtract, Divide) is drawn in passes, each on the card, and the mix is done by a
    /// shader there too: nothing comes back to the CPU.
    /// What the last scene cost the card in big pixel layers: how many were left alone, patched or sent whole, and the bytes.
    pub fn layers_sent(&self) -> crate::layers::Sent {
        self.layers.last
    }

    /// What the last run of chalk lines cost the card: lines, dabs, atlas chunks.
    pub fn tooth_sent(&self) -> crate::tooth_gpu::Sent {
        self.tooth.last
    }

    pub fn render_to_view(&mut self, scene: &Scene, view: &wgpu::TextureView) -> Result<()> {
        let layers = scene.ops.iter().filter_map(|o| match o {
            Op::Image { image, .. } if image.links.is_some() => Some(image),
            _ => None,
        });
        self.layer_images = self.layers.prepare(&mut self.renderer, &self.device, &self.queue, layers);
        if scene.ops.iter().any(|o| matches!(o, Op::PushPassLayer { .. } | Op::PushFx { .. } | Op::Tooth { .. })) {
            self.run_passes(scene, view)?;
            return Ok(());
        }
        self.draw_items(scene.width, scene.height, &Self::scene_items(scene), &[], view)
    }

    /// A free whole-picture texture of this size (or a new one).
    fn take_surface(&mut self, w: u32, h: u32) -> Surface {
        // Pictures of another size are of no use any more.
        let (keep, drop): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pool).into_iter().partition(|s| (s.tex.width(), s.tex.height()) == (w, h));
        self.pool = keep;
        for s in drop {
            self.renderer.unregister_texture(s.image);
        }
        if let Some(s) = self.pool.pop() {
            return s;
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fl-render pass picture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let image = self.renderer.register_texture(tex.clone());
        Surface { tex, image }
    }

    fn give_back(&mut self, s: Surface) {
        if self.pool.len() < POOL_MAX {
            self.pool.push(s);
        } else {
            self.renderer.unregister_texture(s.image);
        }
    }

    /// Puts the picture in `src` through a chain of effects into `out`, on the card. A chain with Paper tooth in it goes by way of the
    /// CPU (the picture is read back, drawn and sent up again), since the tooth is worked out there.
    fn run_fx(&mut self, chain: &fx::Chain, src: &Surface, out: &Surface) -> Result<()> {
        if chain.has_tooth() {
            let (w, h) = (src.tex.width(), src.tex.height());
            let bytes = self.read_back(&src.tex, w, h)?;
            let done = fx::cpu::apply(chain, &bytes, w as usize, h as usize);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &out.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &done,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            return Ok(());
        }
        self.fx.run(&self.device, &self.queue, chain, &src.tex, &out.tex);
        Ok(())
    }

    fn blend_pipeline(&mut self) -> &BlendPipeline {
        if self.blend.is_none() {
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("fl-render blend"), source: wgpu::ShaderSource::Wgsl(include_str!("blend.wgsl").into()) });
            let tex = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            };
            let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("fl-render blend"),
                entries: &[
                    tex(0),
                    tex(1),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: wgpu::TextureFormat::Rgba8Unorm, view_dimension: wgpu::TextureViewDimension::D2 },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                ],
            });
            let pl = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("fl-render blend"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
            let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("fl-render blend"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            });
            self.blend = Some(BlendPipeline { pipeline, layout });
        }
        self.blend.as_ref().unwrap()
    }

    /// Mixes `src` onto `back` with `mode` and `alpha` into `out`, all on the card.
    fn blend_surfaces(&mut self, back: &Surface, src: &Surface, out: &Surface, mode: PassBlend, alpha: f32) {
        let (w, h) = (out.tex.width(), out.tex.height());
        let params: [u32; 4] = [
            match mode {
                PassBlend::LinearDodge => 0,
                PassBlend::Subtract => 1,
                PassBlend::Divide => 2,
            },
            alpha.to_bits(),
            w,
            h,
        ];
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("fl-render blend params"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        self.queue.write_buffer(&buf, 0, &params.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let bp = self.blend_pipeline();
        let (pipeline, layout) = (bp.pipeline.clone(), bp.layout.clone());
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let (vb, vs, vo) = (view(&back.tex), view(&src.tex), view(&out.tex));
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fl-render blend"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&vb) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&vs) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&vo) },
                wgpu::BindGroupEntry { binding: 3, resource: buf.as_entire_binding() },
            ],
        });
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.queue.submit([enc.finish()]);
    }

    /// Draws a scene that has pass-blended layers into `view`, pass by pass on the card (the plan is `passes.rs`'s).
    fn run_passes(&mut self, scene: &Scene, view: &wgpu::TextureView) -> Result<()> {
        let plan = pass_plan(scene);
        let mut run = GpuRun { g: self, ops: &scene.ops, plan, w: scene.width, h: scene.height };
        run.surface(0, scene.ops.len(), Some(view))?;
        Ok(())
    }

    fn draw_items(&mut self, width: u32, height: u32, items: &[Item<'_>], pictures: &[ImageData], view: &wgpu::TextureView) -> Result<()> {
        let bands = bands(width, height, items);
        if bands <= 1 {
            let sc = Self::vello_scene(width, height, items, pictures, &self.layer_images, Affine::IDENTITY);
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
            let sc = Self::vello_scene(width, height, items, pictures, &self.layer_images, Affine::translate((0.0, -(y as f64))));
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
        let view = self.target_view(scene.width, scene.height)?;
        let tex = self.target.as_ref().unwrap().2.clone();
        self.render_to_view(scene, &view)?;
        let rgba = self.read_back(&tex, scene.width, scene.height)?;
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
            Item::Op(Op::PushPassLayer { .. } | Op::PushFx { .. }) => {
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

/// The passes of a scene on the card: what [`crate::passes::render_in_passes`] does with bytes, done with textures.
struct GpuRun<'a> {
    g: &'a mut GpuRenderer,
    ops: &'a [Op],
    plan: crate::passes::Plan,
    w: u32,
    h: u32,
}

impl<'a> GpuRun<'a> {
    /// Draws `ops[from..to]` on a clear surface: into `into` when there is one, else into a texture of the pool (given back).
    fn surface(&mut self, from: usize, to: usize, into: Option<&wgpu::TextureView>) -> Result<Option<Surface>> {
        let ops: &'a [Op] = self.ops;
        let mut items: Vec<Item<'a>> = Vec::new();
        let mut pictures: Vec<Surface> = Vec::new();
        let mut i = from;
        while i < to {
            let e = self.plan.end[i];
            match &ops[i] {
                Op::PushPassLayer { mode, alpha } if e < to => {
                    let src = self.surface(i + 1, e, None)?.expect("a picture");
                    let back = self.draw(&items, &pictures, None)?.expect("a picture");
                    let result = self.g.take_surface(self.w, self.h);
                    self.g.blend_surfaces(&back, &src, &result, *mode, *alpha);
                    for s in pictures.drain(..) {
                        self.g.give_back(s);
                    }
                    self.g.give_back(back);
                    self.g.give_back(src);
                    pictures.push(result);
                    items = vec![Item::Picture(0)];
                    i = e + 1;
                }
                // A group with effects: drawn on its own, put through its chain on the card, and laid on whole.
                Op::PushFx { chain } if e < to => {
                    let src = self.surface(i + 1, e, None)?.expect("a picture");
                    let result = self.g.take_surface(self.w, self.h);
                    self.g.run_fx(chain, &src, &result)?;
                    self.g.give_back(src);
                    pictures.push(result);
                    items.push(Item::Picture(pictures.len() - 1));
                    i = e + 1;
                }
                Op::PushLayer { .. } if e < to && self.plan.pass_before[e] > self.plan.pass_before[i + 1] => {
                    let inner = self.surface(i + 1, e, None)?.expect("a picture");
                    pictures.push(inner);
                    items.push(Item::Op(&ops[i]));
                    items.push(Item::Picture(pictures.len() - 1));
                    items.push(Item::Op(&ops[e]));
                    i = e + 1;
                }
                // A run of chalk lines drawn one after the other is one picture, made by the card, laid where the first of them was.
                Op::Tooth { .. } => {
                    let mut j = i;
                    while j < to && matches!(ops[j], Op::Tooth { .. }) {
                        j += 1;
                    }
                    let s = self.g.take_surface(self.w, self.h);
                    let g = &mut *self.g;
                    if g.tooth.draw(&g.device, &g.queue, &ops[i..j], &s.tex) {
                        pictures.push(s);
                        items.push(Item::Picture(pictures.len() - 1));
                    } else {
                        self.g.give_back(s);
                    }
                    i = j;
                }
                op => {
                    items.push(Item::Op(op));
                    i += 1;
                }
            }
        }
        let out = self.draw(&items, &pictures, into)?;
        for s in pictures {
            self.g.give_back(s);
        }
        Ok(out)
    }

    fn draw(&mut self, items: &[Item<'_>], pictures: &[Surface], into: Option<&wgpu::TextureView>) -> Result<Option<Surface>> {
        // The pictures were written by the card since Vello last saw them.
        let images: Vec<ImageData> = pictures
            .iter()
            .map(|p| {
                self.g.renderer.mark_override_image_dirty(&p.image);
                p.image.clone()
            })
            .collect();
        match into {
            Some(v) => {
                self.g.draw_items(self.w, self.h, items, &images, v)?;
                Ok(None)
            }
            None => {
                let s = self.g.take_surface(self.w, self.h);
                let v = s.tex.create_view(&wgpu::TextureViewDescriptor::default());
                self.g.draw_items(self.w, self.h, items, &images, &v)?;
                Ok(Some(s))
            }
        }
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
