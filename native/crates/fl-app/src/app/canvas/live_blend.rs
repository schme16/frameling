//! Laying the live picture (the stroke the pen has not lifted from) over the page.
//!
//! Vello writes **straight** alpha (the colour is the paint's own, the alpha says how much of it shows), and egui's own image drawing
//! expects **premultiplied** (colour already times alpha). Shown through egui, a see-through stroke came out too bright, as if its
//! colour were added on top: watercolour, which is mostly see-through, looked pale and glowing while it was being drawn and went dark
//! the moment it was finished and drawn properly with the page. So the live picture is laid by a small draw of our own, with the blend
//! straight alpha asks for (`colour * alpha + page * (1 - alpha)`), the same sum the page's own picture does.

use eframe::egui_wgpu::{self, wgpu};

const SHADER: &str = r#"
@group(0) @binding(0) var live: texture_2d<f32>;
@group(0) @binding(1) var pick: sampler;
// The part of the picture the viewport shows: left, top, width and height, each 0 to 1 (the whole picture is 0, 0, 1, 1).
@group(0) @binding(2) var<uniform> part: vec4<f32>;

struct Vert { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

// One triangle that covers the whole viewport (the callback's rectangle).
@vertex
fn vs(@builtin(vertex_index) i: u32) -> Vert {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Vert;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = part.xy + vec2<f32>(p.x, 1.0 - p.y) * part.zw;
    return o;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment
fn fs(v: Vert) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(live, pick, v.uv, 0.0);
    return vec4<f32>(SRGB_TARGET_RGB, c.a);
}
"#;

/// The pipeline and what it needs, made once. Clones share the same card objects.
#[derive(Clone)]
pub struct LiveBlend {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

/// How the picture's colours meet the page's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Meet {
    /// Colour times alpha, plus the page times what is left: what the Vello picture is made for.
    Straight,
    /// What egui's own image drawing does. Only the tests use it, to hold the old look up against the right one.
    #[cfg(test)]
    AsEguiDoes,
}

impl LiveBlend {
    /// The pipeline for a target of this format (egui's: normally non-sRGB, so the bytes go through as they are).
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> LiveBlend {
        Self::with_meet(device, format, Meet::Straight)
    }

    pub fn with_meet(device: &wgpu::Device, format: wgpu::TextureFormat, meet: Meet) -> LiveBlend {
        // An sRGB target encodes what it is given, so give it linear light; a plain one gets the bytes as they are.
        let rgb = if format.is_srgb() { "to_linear(c.rgb)" } else { "c.rgb" };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("frameling live picture"),
            source: wgpu::ShaderSource::Wgsl(SHADER.replace("SRGB_TARGET_RGB", rgb).into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frameling live picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { multisampled: false, sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2 },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("frameling live picture"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let colour = match meet {
            Meet::Straight => wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            #[cfg(test)]
            Meet::AsEguiDoes => wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("frameling live picture"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: colour,
                        alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDstAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        // One texel for one pixel on the window, so nothing is smoothed.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Nearest, min_filter: wgpu::FilterMode::Nearest, ..Default::default() });
        LiveBlend { pipeline, layout, sampler }
    }

    /// The picture `view` as a thing that can be drawn: its bind group, made now. `part` is the piece of it the callback's rectangle shows
    /// (`visible_part`); the whole picture is `WHOLE`.
    pub fn of(&self, device: &wgpu::Device, view: &wgpu::TextureView, part: [f32; 4]) -> LiveDraw {
        use wgpu::util::DeviceExt;
        let bytes: Vec<u8> = part.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("frameling live picture part"), contents: &bytes, usage: wgpu::BufferUsages::UNIFORM });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frameling live picture"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
            ],
        });
        LiveDraw { pipeline: self.pipeline.clone(), bind }
    }
}

/// The live picture ready to be laid: what egui's draw calls at the right moment, over the rectangle it was given.
pub struct LiveDraw {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}

impl LiveDraw {
    /// Draws the picture over the whole of the pass's viewport.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl egui_wgpu::CallbackTrait for LiveDraw {
    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _res: &egui_wgpu::CallbackResources) {
        self.draw(pass);
    }
}

/// The whole picture.
pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// A picture laid over `at` that reaches past the edge of the screen: the part of `at` that is on the screen, and which piece of the
/// picture (left, top, width, height, each 0 to 1) belongs there. egui cuts the callback's rectangle to the screen, and a picture laid
/// over the cut rectangle would be squeezed into it, so a box zoomed in past the window looked squashed while it was dragged. None when
/// none of it is on the screen.
pub fn visible_part(at: egui::Rect, screen: egui::Rect) -> Option<(egui::Rect, [f32; 4])> {
    let on = at.intersect(screen);
    if !(on.width() > 0.0 && on.height() > 0.0 && at.width() > 0.0 && at.height() > 0.0) {
        return None;
    }
    let part = [(on.min.x - at.min.x) / at.width(), (on.min.y - at.min.y) / at.height(), on.width() / at.width(), on.height() / at.height()];
    Some((on, part))
}

/// The shape to add to a painter: the live picture over `rect`.
pub fn shape(rect: egui::Rect, draw: LiveDraw) -> egui::Shape {
    egui::Shape::Callback(egui_wgpu::Callback::new_paint_callback(rect, draw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::backdrop::{colour, polygon};
    use fl_render::{render_cpu, CpuOptions, GpuRenderer, Op, Paint, Scene};
    use kurbo::Affine;
    use vello::peniko::Fill;

    const SIZE: u32 = 64;

    /// Two see-through blobs that overlap, the way watercolour's halo and body do, over nothing or over a white page.
    fn scene(page: bool) -> Scene {
        let mut sc = Scene { width: SIZE, height: SIZE, ..Default::default() };
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| polygon(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], &Affine::IDENTITY).into();
        if page {
            sc.ops.push(Op::Fill { path: rect(0.0, 0.0, 64.0, 64.0), rule: Fill::NonZero, paint: Paint::Solid(colour([255, 255, 255], 1.0)) });
        }
        sc.ops.push(Op::Fill { path: rect(8.0, 8.0, 40.0, 40.0), rule: Fill::NonZero, paint: Paint::Solid(colour([47, 111, 224], 0.5)) });
        sc.ops.push(Op::Fill { path: rect(24.0, 24.0, 56.0, 56.0), rule: Fill::NonZero, paint: Paint::Solid(colour([47, 111, 224], 0.14)) });
        sc
    }

    /// A card, if the machine has one, with a renderer on it.
    fn card() -> Option<(GpuRenderer, wgpu::Device, wgpu::Queue)> {
        // FL_GPU_ADAPTER=none: no card (CI's Windows runner has only a software one, which can crash).
        if std::env::var("FL_GPU_ADAPTER").is_ok_and(|w| w == "none") {
            return None;
        }
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions::default()).await.ok()?;
            let name = adapter.get_info().name;
            let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await.ok()?;
            let gpu = GpuRenderer::from_device(device.clone(), queue.clone(), name).ok()?;
            Some((gpu, device, queue))
        })
    }

    fn texture(device: &wgpu::Device, usage: wgpu::TextureUsages) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        })
    }

    /// The live picture laid on a white page by `meet`, as bytes.
    fn laid(meet: Meet) -> Option<Vec<u8>> {
        let (mut gpu, device, queue) = card()?;
        let live = texture(&device, wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        gpu.render_to_view(&scene(false), &live.create_view(&Default::default())).unwrap();
        let page = texture(&device, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let blend = LiveBlend::with_meet(&device, wgpu::TextureFormat::Rgba8Unorm, meet);
        let draw = blend.of(&device, &live.create_view(&Default::default()), WHOLE);
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let view = page.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            draw.draw(&mut pass);
        }
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (SIZE * SIZE * 4) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &page, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIZE * 4), rows_per_image: Some(SIZE) } },
            wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = buf.slice(..).get_mapped_range().unwrap().to_vec();
        Some(data)
    }

    fn worst(a: &[u8], b: &[u8]) -> u8 {
        a.chunks(4).zip(b.chunks(4)).map(|(p, q)| (0..3).map(|i| p[i].abs_diff(q[i])).max().unwrap()).max().unwrap()
    }

    /// The picture of the page drawn in one go, which is what the finished stroke looks like.
    fn finished() -> Vec<u8> {
        render_cpu(&scene(true), CpuOptions::default()).unwrap().rgba
    }

    #[test]
    fn a_see_through_live_stroke_lays_over_the_page_as_the_finished_one_does() {
        let Some(live) = laid(Meet::Straight) else {
            println!("SKIPPED: no GPU adapter on this machine");
            return;
        };
        let off = worst(&live, &finished());
        assert!(off <= 3, "the live picture is {off} off the finished one");
    }

    #[test]
    fn egui_s_own_blend_would_brighten_it() {
        let Some(live) = laid(Meet::AsEguiDoes) else {
            println!("SKIPPED: no GPU adapter on this machine");
            return;
        };
        let off = worst(&live, &finished());
        assert!(off > 40, "the old way was only {off} off, so this test no longer shows the problem");
    }
}

#[cfg(test)]
mod visible_tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1))
    }

    #[test]
    fn a_picture_wholly_on_the_screen_is_shown_whole() {
        let (on, part) = visible_part(rect(100.0, 50.0, 400.0, 300.0), rect(0.0, 0.0, 1400.0, 900.0)).unwrap();
        assert_eq!(on, rect(100.0, 50.0, 400.0, 300.0));
        assert_eq!(part, WHOLE);
    }

    /// The box of a dragged shape zoomed far in: 4000 points wide, the screen 1400. The piece shown is the piece that is on the screen, at
    /// the same scale on both sides: one picture point to one screen point, never the whole squeezed into what is left.
    #[test]
    fn a_picture_reaching_past_the_screen_shows_only_the_piece_that_is_on_it_at_the_same_scale() {
        let at = rect(-1000.0, -300.0, 3000.0, 1700.0);
        let screen = rect(0.0, 0.0, 1400.0, 900.0);
        let (on, part) = visible_part(at, screen).unwrap();
        assert_eq!(on, screen);
        // The picture is 4000 x 2000 points; the piece starts 1000 in and 300 down, and is as big as the screen.
        assert_eq!(part, [0.25, 0.15, 0.35, 0.45]);
        assert_eq!(part[2] * at.width(), on.width());
        assert_eq!(part[3] * at.height(), on.height());
    }

    #[test]
    fn a_picture_wholly_off_the_screen_is_not_shown() {
        assert!(visible_part(rect(2000.0, 0.0, 3000.0, 500.0), rect(0.0, 0.0, 1400.0, 900.0)).is_none());
    }
}
