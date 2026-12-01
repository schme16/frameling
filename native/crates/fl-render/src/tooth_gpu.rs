//! Chalk and charcoal lines drawn by the card, so they stay sharp while the view moves (`tooth.wgsl`).
//!
//! A picture of a line is worked out for one view (`fl_media::tooth::tooth_stroke`: the dabs along the line, the paper's bumps under
//! them), so every zoom step needs every line made again. Here nothing is made. A line is its dabs in document pixels (`ToothLine`,
//! kept by line); each frame the dabs that show are moved to the view and sent to the card, which draws them in two steps:
//!
//! 1. every dab is a square that keeps, per pixel, the deepest reach into the line's own corner of an **atlas** (half floats, blend max);
//! 2. every line's box reads that reach, looks up the paper's height at that point of the page, works out the pigment and lays it over
//!    the lines before it, in the order they are drawn.
//!
//! Both steps are `tooth_stroke` as shader maths, so what comes out is the CPU's picture to a step of one in 255 or two (the half-float
//! reach, f32 maths, and the paper read at the exact view rather than to a quarter of a pixel). A run of lines that are drawn one after
//! the other becomes one picture, laid in the Vello frame in the place of the first of them, so lines drawn in between others keep their
//! order. The atlas is `ATLAS_SIDE` square at most; a run with more to draw than that goes through it in chunks.

use std::sync::Arc;

use fl_dab::paper::{paper_tile, PaperKind, TILE};
use fl_media::dry::paper_info;
use kurbo::Affine;

use crate::scene::Op;
use crate::tooth::ToothLine;

/// The side of the atlas, in pixels: 4096 squared half floats are 32 MB.
pub const ATLAS_SIDE: u32 = 4096;

/// What a run of lines cost the card, for the examples and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub lines: usize,
    pub dabs: usize,
    pub chunks: usize,
    /// Pixels of atlas the lines' boxes take.
    pub atlas_px: u64,
}

/// One line's work for a frame.
struct Work {
    line: Arc<ToothLine>,
    m: Affine,
    /// The box on the view: corner and size.
    bx: i32,
    by: i32,
    bw: u32,
    bh: u32,
    /// Its dabs in the frame's dab bytes.
    dabs: std::ops::Range<usize>,
    /// Where its corner is in the atlas.
    ax: u32,
    ay: u32,
}

/// The frame's lines cut into the chunks the atlas holds: the lines of each, their dabs, and how tall the atlas has to be.
pub(crate) struct Plan {
    work: Vec<Work>,
    /// The dabs of every line, 32 bytes each, in line order.
    dabs: Vec<u8>,
    chunks: Vec<Chunk>,
    atlas_h: u32,
}

struct Chunk {
    lines: std::ops::Range<usize>,
}

const DAB_BYTES: usize = 32;
const LINE_BYTES: usize = 112;

/// Shelf packing: boxes go along a row until it is full, then the next row starts under the tallest of the last.
struct Shelf {
    x: u32,
    y: u32,
    row: u32,
    side: u32,
}

impl Shelf {
    fn put(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if self.x + w > self.side {
            self.y += self.row;
            self.x = 0;
            self.row = 0;
        }
        if self.y + h > self.side {
            return None;
        }
        let at = (self.x, self.y);
        self.x += w;
        self.row = self.row.max(h);
        Some(at)
    }

    fn used(&self) -> u32 {
        self.y + self.row
    }
}

/// The lines that show on a `w` by `h` view, their dabs moved to it, and where each goes in the atlas.
pub(crate) fn plan(ops: &[Op], w: u32, h: u32, side: u32) -> Plan {
    let mut work: Vec<Work> = Vec::new();
    let mut dabs: Vec<u8> = Vec::new();
    for op in ops {
        let Op::Tooth { line, m } = op else { continue };
        let c = m.as_coeffs();
        let k = (c[0] * c[3] - c[1] * c[2]).abs().sqrt();
        if !(k > 0.0 && k.is_finite()) {
            continue;
        }
        let first = dabs.len();
        let idx = work.len() as u32;
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for d in &line.dabs {
            let x = c[0] * d.x + c[2] * d.y + c[4];
            let y = c[1] * d.x + c[3] * d.y + c[5];
            // As the CPU picture has it: no dab is thinner than half a pixel.
            let r = f64::max(0.5, d.r * k);
            if x + r + 1.0 < 0.0 || y + r + 1.0 < 0.0 || x - r - 1.0 > w as f64 || y - r - 1.0 > h as f64 {
                continue;
            }
            x0 = x0.min(x - r - 1.0);
            y0 = y0.min(y - r - 1.0);
            x1 = x1.max(x + r + 1.0);
            y1 = y1.max(y + r + 1.0);
            // The stick's heading, turned by the view's own turn and flip (the canvas's heading is a unit step in canvas pixels).
            let (hx, hy) = (c[0] * d.dx + c[2] * d.dy, c[1] * d.dx + c[3] * d.dy);
            let n = hx.hypot(hy);
            let (hx, hy) = if n > 0.0 { (hx / n, hy / n) } else { (1.0, 0.0) };
            for v in [x as f32, y as f32, r as f32, d.s as f32, hx as f32, hy as f32] {
                dabs.extend_from_slice(&v.to_le_bytes());
            }
            dabs.extend_from_slice(&idx.to_le_bytes());
            dabs.extend_from_slice(&0u32.to_le_bytes());
        }
        let (bx0, by0) = ((x0.floor().max(0.0)) as i64, (y0.floor().max(0.0)) as i64);
        let (bx1, by1) = ((x1.ceil().min(w as f64)) as i64, (y1.ceil().min(h as f64)) as i64);
        if dabs.len() == first || bx1 <= bx0 || by1 <= by0 {
            dabs.truncate(first);
            continue;
        }
        work.push(Work {
            line: line.clone(),
            m: *m,
            bx: bx0 as i32,
            by: by0 as i32,
            bw: ((bx1 - bx0) as u32).min(side),
            bh: ((by1 - by0) as u32).min(side),
            dabs: first / DAB_BYTES..dabs.len() / DAB_BYTES,
            ax: 0,
            ay: 0,
        });
    }
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut atlas_h = 0;
    let mut shelf = Shelf { x: 0, y: 0, row: 0, side };
    let mut from = 0;
    for i in 0..work.len() {
        let (bw, bh) = (work[i].bw, work[i].bh);
        let at = match shelf.put(bw, bh) {
            Some(at) => at,
            None => {
                chunks.push(Chunk { lines: from..i });
                atlas_h = atlas_h.max(shelf.used());
                from = i;
                shelf = Shelf { x: 0, y: 0, row: 0, side };
                shelf.put(bw, bh).unwrap_or((0, 0))
            }
        };
        work[i].ax = at.0;
        work[i].ay = at.1;
    }
    if from < work.len() {
        chunks.push(Chunk { lines: from..work.len() });
        atlas_h = atlas_h.max(shelf.used());
    }
    Plan { work, dabs, chunks, atlas_h }
}

impl Plan {
    /// How many lines show.
    #[cfg(test)]
    pub(crate) fn lines(&self) -> usize {
        self.work.len()
    }

    #[cfg(test)]
    pub(crate) fn chunks(&self) -> usize {
        self.chunks.len()
    }

    /// The lines' numbers for the shaders (`Line` in `tooth.wgsl`), 112 bytes each.
    fn line_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.work.len() * LINE_BYTES);
        let f = |out: &mut Vec<u8>, v: f32| out.extend_from_slice(&v.to_le_bytes());
        let i = |out: &mut Vec<u8>, v: i32| out.extend_from_slice(&v.to_le_bytes());
        for w in &self.work {
            let l = &*w.line;
            let c = w.m.as_coeffs();
            let k = (c[0] * c[3] - c[1] * c[2]).abs().sqrt();
            let inv = w.m.inverse().as_coeffs();
            let grain = l.p.grain;
            // The page's coordinate under the middle of the box's first pixel, kept inside one tile so it stays exact in f32.
            let (cx, cy) = (w.bx as f64 + 0.5, w.by as f64 + 0.5);
            let t = TILE as f64;
            let u0 = ((cx * inv[0] + cy * inv[2] + inv[4]) / grain).rem_euclid(t);
            let v0 = ((cx * inv[1] + cy * inv[3] + inv[5]) / grain).rem_euclid(t);
            for v in [w.bx, w.by, w.bw as i32, w.bh as i32, w.ax as i32, w.ay as i32, paper_layer(l.p.paper), l.p.seed] {
                i(&mut out, v);
            }
            for v in [l.rgb[0] as f64 / 255.0, l.rgb[1] as f64 / 255.0, l.rgb[2] as f64 / 255.0, l.opacity] {
                f(&mut out, v as f32);
            }
            let depth_t = (paper_info(l.p.paper).tooth * l.p.tooth).clamp(0.0, 1.0);
            for v in [l.p.hardness, l.p.streak, 1.0 / k, depth_t] {
                f(&mut out, v as f32);
            }
            for v in [l.p.soft, l.p.ceiling, 0.0, 0.0] {
                f(&mut out, v as f32);
            }
            for v in [inv[0] / grain, inv[1] / grain, inv[2] / grain, inv[3] / grain, u0, v0, 0.0, 0.0] {
                f(&mut out, v as f32);
            }
        }
        out
    }
}

/// Which layer of the paper array a paper is.
fn paper_layer(p: PaperKind) -> i32 {
    fl_dab::paper::PAPERS.iter().position(|(_, k)| *k == p).unwrap_or(2) as i32
}

// ------------------------------------------------------------------------------------------------------------- the card

const REACH: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
const ACCUM: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

struct Pipes {
    reach: wgpu::RenderPipeline,
    reach_layout: wgpu::BindGroupLayout,
    lay: wgpu::RenderPipeline,
    lay_layout: wgpu::BindGroupLayout,
    out: wgpu::ComputePipeline,
    out_layout: wgpu::BindGroupLayout,
    paper: wgpu::Texture,
    globals: wgpu::Buffer,
}

/// The card's side of paper tooth: pipelines, the paper, the atlas and the working picture, made the first time a scene needs them.
#[derive(Default)]
pub struct ToothGpu {
    pipes: Option<Pipes>,
    atlas: Option<(u32, wgpu::Texture)>,
    accum: Option<(u32, u32, wgpu::Texture)>,
    dabs: Option<(u64, wgpu::Buffer)>,
    lines: Option<(u64, wgpu::Buffer)>,
    /// What the last run sent.
    pub last: Sent,
}

fn storage(binding: u32, stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: stages, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

fn uniform(binding: u32, stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: stages, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

fn sampled(binding: u32, stages: wgpu::ShaderStages, array: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: if array { wgpu::TextureViewDimension::D2Array } else { wgpu::TextureViewDimension::D2 },
            multisampled: false,
        },
        count: None,
    }
}

impl Pipes {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Pipes {
        use wgpu::ShaderStages as S;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("fl-render tooth"), source: wgpu::ShaderSource::Wgsl(include_str!("tooth.wgsl").into()) });
        let both = S::VERTEX | S::FRAGMENT;
        // The reach step draws into the atlas, so it cannot also read it.
        let reach_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("fl-render tooth reach"), entries: &[storage(0, both), storage(1, both), uniform(2, both)] });
        let lay_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fl-render tooth lay"),
            entries: &[storage(0, both), storage(1, both), uniform(2, both), sampled(3, S::FRAGMENT, false), sampled(4, S::FRAGMENT, true)],
        });
        let pl = |label, layout: &wgpu::BindGroupLayout| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
        let max = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Max };
        let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let make = |label: &'static str, layout: &wgpu::BindGroupLayout, vs: &str, fs: &str, format, blend| {
            let pipeline_layout = pl(label, layout);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: blend, alpha: blend }), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let reach = make("fl-render tooth reach", &reach_layout, "vs_dab", "fs_dab", REACH, max);
        let lay = make("fl-render tooth lay", &lay_layout, "vs_line", "fs_line", ACCUM, over);

        let out_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("fl-render tooth out"), source: wgpu::ShaderSource::Wgsl(include_str!("tooth_out.wgsl").into()) });
        let out_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fl-render tooth out"),
            entries: &[
                sampled(0, S::COMPUTE, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: wgpu::TextureFormat::Rgba8Unorm, view_dimension: wgpu::TextureViewDimension::D2 },
                    count: None,
                },
            ],
        });
        let out_pl = pl("fl-render tooth out", &out_layout);
        let out = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("fl-render tooth out"), layout: Some(&out_pl), module: &out_module, entry_point: Some("convert"), compilation_options: Default::default(), cache: None });

        // The papers, one layer each, as the CPU reads them.
        let paper = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fl-render paper"),
            size: wgpu::Extent3d { width: TILE as u32, height: TILE as u32, depth_or_array_layers: fl_dab::paper::PAPERS.len() as u32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (layer, (_, kind)) in fl_dab::paper::PAPERS.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &paper, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: wgpu::TextureAspect::All },
                &paper_tile(*kind),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(TILE as u32), rows_per_image: Some(TILE as u32) },
                wgpu::Extent3d { width: TILE as u32, height: TILE as u32, depth_or_array_layers: 1 },
            );
        }
        let globals = device.create_buffer(&wgpu::BufferDescriptor { label: Some("fl-render tooth sizes"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        Pipes { reach, reach_layout, lay, lay_layout, out, out_layout, paper, globals }
    }
}

/// A storage buffer of at least `need` bytes, grown by doubling so a frame that has a few more dabs does not make a new one.
fn grown<'a>(device: &wgpu::Device, slot: &'a mut Option<(u64, wgpu::Buffer)>, need: usize, label: &str) -> &'a wgpu::Buffer {
    let need = (need as u64).max(256);
    if slot.as_ref().is_none_or(|(have, _)| *have < need) {
        let size = need.next_power_of_two();
        *slot = Some((size, device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })));
    }
    &slot.as_ref().unwrap().1
}

impl ToothGpu {
    /// Draws the lines of `ops` (all `Op::Tooth`, drawn one after the other) as straight-alpha 8-bit colour into `out`, a texture of the
    /// view's size that Vello can write and read (the pool's). Returns false when no line shows, and `out` is then left alone.
    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, ops: &[Op], out: &wgpu::Texture) -> bool {
        let (w, h) = (out.width(), out.height());
        let side = ATLAS_SIDE.min(device.limits().max_texture_dimension_2d);
        let plan = plan(ops, w, h, side);
        if plan.work.is_empty() {
            self.last = Sent::default();
            return false;
        }
        let pipes = self.pipes.get_or_insert_with(|| Pipes::new(device, queue));

        // The atlas is as tall as the fullest chunk needs, in steps of 64 so a zoom does not make a new one every frame.
        let atlas_h = plan.atlas_h.div_ceil(64) * 64;
        if self.atlas.as_ref().is_none_or(|(have, _)| *have < atlas_h) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("fl-render tooth atlas"),
                size: wgpu::Extent3d { width: side, height: atlas_h.max(64), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: REACH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.atlas = Some((atlas_h, tex));
        }
        if self.accum.as_ref().is_none_or(|(aw, ah, _)| (*aw, *ah) != (w, h)) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("fl-render tooth picture"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ACCUM,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.accum = Some((w, h, tex));
        }
        let atlas = self.atlas.as_ref().unwrap().1.clone();
        let accum = self.accum.as_ref().unwrap().2.clone();

        let line_bytes = plan.line_bytes();
        let dab_buf = grown(device, &mut self.dabs, plan.dabs.len(), "fl-render tooth dabs").clone();
        let line_buf = grown(device, &mut self.lines, line_bytes.len(), "fl-render tooth lines").clone();
        queue.write_buffer(&dab_buf, 0, &plan.dabs);
        queue.write_buffer(&line_buf, 0, &line_bytes);
        let sizes: Vec<u8> = [side as f32, atlas.height() as f32, w as f32, h as f32].iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&pipes.globals, 0, &sizes);

        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let accum_view = accum.create_view(&wgpu::TextureViewDescriptor::default());
        let paper_view = pipes.paper.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let reach_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fl-render tooth reach"),
            layout: &pipes.reach_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: dab_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: line_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: pipes.globals.as_entire_binding() },
            ],
        });
        let lay_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fl-render tooth lay"),
            layout: &pipes.lay_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: dab_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: line_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: pipes.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&paper_view) },
            ],
        });

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fl-render tooth") });
        for (n, chunk) in plan.chunks.iter().enumerate() {
            let (l0, l1) = (chunk.lines.start as u32, chunk.lines.end as u32);
            let (d0, d1) = (plan.work[chunk.lines.start].dabs.start as u32, plan.work[chunk.lines.end - 1].dabs.end as u32);
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fl-render tooth reach"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &atlas_view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&pipes.reach);
                pass.set_bind_group(0, &reach_group, &[]);
                pass.draw(0..6, d0..d1);
            }
            {
                let load = if n == 0 { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fl-render tooth lay"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &accum_view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&pipes.lay);
                pass.set_bind_group(0, &lay_group, &[]);
                pass.draw(0..6, l0..l1);
            }
        }
        let out_view = out.create_view(&wgpu::TextureViewDescriptor::default());
        let out_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fl-render tooth out"),
            layout: &pipes.out_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&accum_view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&out_view) }],
        });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipes.out);
            pass.set_bind_group(0, &out_group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        queue.submit([enc.finish()]);
        self.last = Sent { lines: plan.work.len(), dabs: plan.dabs.len() / DAB_BYTES, chunks: plan.chunks.len(), atlas_px: plan.work.iter().map(|w| w.bw as u64 * w.bh as u64).sum() };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_media::tooth::Dab;

    fn line(n: usize, x: f64, y: f64) -> Arc<ToothLine> {
        let dabs = (0..n).map(|i| Dab { x: x + i as f64 * 2.0, y, r: 6.0, s: 0.8, dx: 1.0, dy: 0.0 }).collect();
        Arc::new(ToothLine::for_test(dabs))
    }

    fn op(l: &Arc<ToothLine>, scale: f64, dx: f64) -> Op {
        Op::Tooth { line: l.clone(), m: Affine::new([scale, 0.0, 0.0, scale, dx, 0.0]) }
    }

    #[test]
    fn a_line_is_boxed_to_its_dabs_and_cut_to_the_view() {
        let l = line(10, 10.0, 20.0);
        let p = plan(&[op(&l, 1.0, 0.0)], 400, 300, 4096);
        assert_eq!(p.lines(), 1);
        let w = &p.work[0];
        // Dabs from x 10 to 28, six wide, and a pixel of margin.
        assert_eq!((w.bx, w.by), (3, 13));
        assert_eq!((w.bw, w.bh), (32, 14));
        assert_eq!(p.dabs.len(), 10 * DAB_BYTES);
        // Zoomed so that it is partly off the left edge, the box is cut at the picture.
        let p = plan(&[op(&l, 4.0, -60.0)], 400, 300, 4096);
        assert_eq!(p.work[0].bx, 0);
    }

    #[test]
    fn a_line_wholly_off_the_view_is_left_out() {
        let l = line(10, 10.0, 20.0);
        let p = plan(&[op(&l, 1.0, 1000.0)], 400, 300, 4096);
        assert_eq!(p.lines(), 0);
        assert!(p.dabs.is_empty());
    }

    #[test]
    fn the_atlas_fills_a_row_then_the_next_and_then_starts_a_chunk() {
        let l = line(10, 10.0, 20.0);
        // Boxes 32 wide by 14 tall: four to a row of 128.
        let ops: Vec<Op> = (0..9).map(|_| op(&l, 1.0, 0.0)).collect();
        let p = plan(&ops, 400, 300, 128);
        assert_eq!(p.lines(), 9);
        assert_eq!((p.work[3].ax, p.work[3].ay), (96, 0));
        assert_eq!((p.work[4].ax, p.work[4].ay), (0, 14));
        // Rows of 14 tall: nine fit in a side of 128, so one chunk; with a side of 32 every row holds one and the chunks split.
        assert_eq!(p.chunks(), 1);
        let p = plan(&ops, 400, 300, 32);
        assert!(p.chunks() > 1);
        let total: usize = p.chunks.iter().map(|c| c.lines.len()).sum();
        assert_eq!(total, 9);
        // Chunks follow on from each other, so lines are still laid in draw order.
        assert_eq!(p.chunks[0].lines.start, 0);
        assert_eq!(p.chunks[1].lines.start, p.chunks[0].lines.end);
    }

    #[test]
    fn the_dabs_follow_the_lines_in_order_with_their_own_line_number() {
        let a = line(3, 10.0, 20.0);
        let b = line(2, 50.0, 60.0);
        let p = plan(&[op(&a, 1.0, 0.0), op(&b, 1.0, 0.0)], 400, 300, 4096);
        assert_eq!(p.work[0].dabs, 0..3);
        assert_eq!(p.work[1].dabs, 3..5);
        let line_of = |i: usize| u32::from_le_bytes(p.dabs[i * DAB_BYTES + 24..i * DAB_BYTES + 28].try_into().unwrap());
        assert_eq!((line_of(0), line_of(2), line_of(3), line_of(4)), (0, 0, 1, 1));
        assert_eq!(p.line_bytes().len(), 2 * LINE_BYTES);
    }
}
