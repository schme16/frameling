//! Effects on the card: a chain run on a picture that is already a texture, with the compute shaders in `fx.wgsl`, and nothing read
//! back. The picture goes into a premultiplied half-float working space, each effect reads one working picture and writes the next, and
//! the last is written out as straight 8-bit colour (`fx_out.wgsl`). Blur is a gaussian done in two passes along the rows and the
//! columns; a wide one is done on a picture halved until the sigma is small (`cpu::blur_levels`), so its cost hardly grows with how
//! soft it is. The shaders repeat `cpu.rs` step for step.

use std::collections::HashMap;

use super::cpu::{blur_levels, gauss_taps, mip_level, MIN_SIGMA, PAD};
use super::{Chain, KernelKind, Step};

const WORK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Free working pictures kept for the next chain, and the most memory they may hold (a 4K picture is 66 MB in half floats).
const POOL_MAX: usize = 10;
const POOL_BYTES: u64 = 400 << 20;

/// The numbers one pass reads, in the order `P` in the shaders has them.
#[derive(Clone)]
struct Params {
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    i: [i32; 4],
    size: [u32; 4],
    k: Vec<[f32; 4]>,
}

impl Params {
    fn new(out: (u32, u32), src: (u32, u32)) -> Params {
        Params { a: [0.0; 4], b: [0.0; 4], c: [0.0; 4], i: [0; 4], size: [out.0, out.1, src.0, src.1], k: Vec::new() }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(80 + 64 * 16);
        for f in [&self.a, &self.b, &self.c] {
            v.extend(f.iter().flat_map(|x| x.to_le_bytes()));
        }
        v.extend(self.i.iter().flat_map(|x| x.to_le_bytes()));
        v.extend(self.size.iter().flat_map(|x| x.to_le_bytes()));
        for n in 0..64 {
            let k = self.k.get(n).copied().unwrap_or([0.0; 4]);
            v.extend(k.iter().flat_map(|x| x.to_le_bytes()));
        }
        v
    }
}

/// The effects pipelines and the working pictures they share.
#[derive(Default)]
pub struct GpuFx {
    pipelines: HashMap<&'static str, wgpu::ComputePipeline>,
    layout_work: Option<wgpu::BindGroupLayout>,
    layout_out: Option<wgpu::BindGroupLayout>,
    free: Vec<wgpu::Texture>,
    /// How many dispatches the last chain made (for tests and timing notes).
    pub passes: usize,
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

fn layout(device: &wgpu::Device, out: wgpu::TextureFormat) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fl-render fx"),
        entries: &[
            tex_entry(0),
            tex_entry(1),
            wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: out, view_dimension: wgpu::TextureViewDimension::D2 }, count: None },
            wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
        ],
    })
}

type Tex = wgpu::Texture;

impl GpuFx {
    fn pipeline(&mut self, device: &wgpu::Device, entry: &'static str) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
        let to_out = entry == "from_work";
        if self.layout_work.is_none() {
            self.layout_work = Some(layout(device, WORK_FORMAT));
            self.layout_out = Some(layout(device, wgpu::TextureFormat::Rgba8Unorm));
        }
        let lay = if to_out { self.layout_out.clone() } else { self.layout_work.clone() }.expect("layouts");
        if let Some(p) = self.pipelines.get(entry) {
            return (p.clone(), lay);
        }
        let src = if to_out { include_str!("../fx_out.wgsl") } else { include_str!("../fx.wgsl") };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(entry), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(entry), bind_group_layouts: &[Some(&lay)], immediate_size: 0 });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry), layout: Some(&pl), module: &module, entry_point: Some(entry), compilation_options: wgpu::PipelineCompilationOptions::default(), cache: None });
        self.pipelines.insert(entry, pipeline.clone());
        (pipeline, lay)
    }

    /// A working picture of this size (a free one, or a new one).
    fn take(&mut self, device: &wgpu::Device, w: u32, h: u32) -> Tex {
        if let Some(i) = self.free.iter().position(|t| (t.width(), t.height()) == (w, h)) {
            return self.free.swap_remove(i);
        }
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fl-render fx work"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: WORK_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    }

    fn give(&mut self, t: Tex) {
        self.free.push(t);
        // Oldest out first, when there are too many or they hold too much.
        let bytes = |t: &Tex| t.width() as u64 * t.height() as u64 * 8;
        while self.free.len() > POOL_MAX || self.free.iter().map(bytes).sum::<u64>() > POOL_BYTES {
            self.free.remove(0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, entry: &'static str, t0: &Tex, t1: &Tex, out: &Tex, params: &Params) {
        let (pipeline, lay) = self.pipeline(device, entry);
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("fl-render fx params"), size: 1104, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&buf, 0, &params.bytes());
        let view = |t: &Tex| t.create_view(&wgpu::TextureViewDescriptor::default());
        let (v0, v1, vo) = (view(t0), view(t1), view(out));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(entry),
            layout: &lay,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&v0) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&v1) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&vo) },
                wgpu::BindGroupEntry { binding: 3, resource: buf.as_entire_binding() },
            ],
        });
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some(entry), timestamp_writes: None });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(params.size[0].div_ceil(8), params.size[1].div_ceil(8), 1);
        drop(pass);
        self.passes += 1;
    }

    /// Runs `chain` on `input` (a straight 8-bit picture) and writes the result into `out` (the same size and format).
    pub fn run(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, chain: &Chain, input: &Tex, out: &Tex) {
        let (w, h) = (input.width(), input.height());
        self.passes = 0;
        // Pictures bigger than this one are left from a bigger window: they are of no use now.
        self.free.retain(|t| t.width() as u64 * t.height() as u64 <= w as u64 * h as u64);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fl-render fx") });
        let mut cur = self.take(device, w, h);
        self.dispatch(device, queue, &mut enc, "to_work", input, input, &cur, &Params::new((w, h), (w, h)));
        for st in &chain.steps {
            let next = self.step(device, queue, &mut enc, st, &cur, w, h);
            self.give(cur);
            cur = next;
        }
        self.dispatch(device, queue, &mut enc, "from_work", &cur, &cur, out, &Params::new((w, h), (w, h)));
        self.give(cur);
        queue.submit([enc.finish()]);
    }

    /// One effect: reads `src`, returns a new working picture (the caller gives `src` back).
    fn step(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, st: &Step, src: &Tex, w: u32, h: u32) -> Tex {
        let full = (w, h);
        if let Step::Blur { sigma } = st {
            return self.blur(device, queue, enc, src, *sigma, w, h);
        }
        let dst = self.take(device, w, h);
        match st {
            Step::Blur { .. } => unreachable!(),
            Step::Glow { sigma, rgba, strength } => {
                let blurred = self.blur(device, queue, enc, src, *sigma, w, h);
                let mut p = Params::new(full, full);
                p.a = *rgba;
                p.b[0] = *strength;
                self.dispatch(device, queue, enc, "glow", src, &blurred, &dst, &p);
                self.give(blurred);
            }
            Step::Shadow { sigma, dx, dy, rgba } => {
                let blurred = self.blur(device, queue, enc, src, *sigma, w, h);
                let mut p = Params::new(full, full);
                p.a = *rgba;
                p.b[0] = *dx;
                p.b[1] = *dy;
                self.dispatch(device, queue, enc, "shadow", src, &blurred, &dst, &p);
                self.give(blurred);
            }
            Step::Adjust { hue, saturation, brightness, contrast } => {
                let mut p = Params::new(full, full);
                p.a = [*hue, *saturation, *brightness, *contrast];
                self.dispatch(device, queue, enc, "adjust", src, src, &dst, &p);
            }
            Step::Outline { offsets, rgba } => {
                let mut p = Params::new(full, full);
                p.a = *rgba;
                p.i[0] = offsets.len().min(128) as i32;
                for (n, o) in offsets.iter().take(128).enumerate() {
                    if p.k.len() <= n / 2 {
                        p.k.push([0.0; 4]);
                    }
                    let slot = &mut p.k[n / 2];
                    let at = (n % 2) * 2;
                    slot[at] = o[0];
                    slot[at + 1] = o[1];
                }
                self.dispatch(device, queue, enc, "outline", src, src, &dst, &p);
            }
            Step::Pixelate { cell, ox, oy } => {
                let cw = (((w as f32 - ox) / cell).ceil().max(1.0)) as u32;
                let ch = (((h as f32 - oy) / cell).ceil().max(1.0)) as u32;
                let small = self.take(device, cw, ch);
                let mut p = Params::new((cw, ch), full);
                p.a = [*cell, *ox, *oy, mip_level(*cell) as f32];
                self.dispatch(device, queue, enc, "cells", src, src, &small, &p);
                let mut p = Params::new(full, (cw, ch));
                p.a = [*cell, *ox, *oy, 0.0];
                self.dispatch(device, queue, enc, "expand", &small, &small, &dst, &p);
                self.give(small);
            }
            Step::Kernel(k) => {
                let mut p = Params::new(full, full);
                p.a = k.a;
                p.b = k.b;
                p.c = [k.c[0], k.c[1], 0.0, 0.0];
                p.i = [k.i, k.n as i32, 0, 0];
                let entry = match k.kind {
                    KernelKind::Grain => "grain",
                    KernelKind::Wave => "wave",
                    KernelKind::Fringe => "fringe",
                    KernelKind::Vignette => "vignette",
                    KernelKind::MotionBlur => "motion",
                };
                self.dispatch(device, queue, enc, entry, src, src, &dst, &p);
            }
            // Paper tooth is done on the CPU: the renderer sends a chain with one there (`GpuRenderer::run_fx`).
            Step::Tooth { .. } => {
                let mut p = Params::new(full, full);
                p.a = [0.0, 1.0, 1.0, 1.0];
                self.dispatch(device, queue, enc, "adjust", src, src, &dst, &p);
            }
        }
        dst
    }

    /// A gaussian blur of the whole working picture, as a new one. A sigma of 0 copies it.
    fn blur(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, src: &Tex, sigma: f32, w: u32, h: u32) -> Tex {
        let dst = self.take(device, w, h);
        if sigma < MIN_SIGMA {
            let mut p = Params::new((w, h), (w, h));
            p.a = [0.0, 1.0, 1.0, 1.0];
            self.dispatch(device, queue, enc, "adjust", src, src, &dst, &p);
            return dst;
        }
        let (n, s) = blur_levels(sigma);
        // The picture halved n times.
        let mut small = None::<Tex>;
        let (mut sw, mut sh) = (w, h);
        for k in 0..n {
            // The last one has room all round (`PAD`) for the blur to carry on past the edge.
            let pad = if k + 1 == n { PAD as u32 } else { 0 };
            let (nw, nh) = (sw.div_ceil(2) + 2 * pad, sh.div_ceil(2) + 2 * pad);
            let t = self.take(device, nw, nh);
            let from: &Tex = small.as_ref().unwrap_or(src);
            let mut p = Params::new((nw, nh), (sw, sh));
            p.i[1] = pad as i32;
            self.dispatch(device, queue, enc, "down", from, from, &t, &p);
            if let Some(old) = small.take() {
                self.give(old);
            }
            small = Some(t);
            (sw, sh) = (nw, nh);
        }
        let taps = gauss_taps(s);
        let mut p = Params::new((sw, sh), (sw, sh));
        p.i[0] = (taps.len() / 2) as i32;
        p.k = taps.chunks(4).map(|c| [c[0], c.get(1).copied().unwrap_or(0.0), c.get(2).copied().unwrap_or(0.0), c.get(3).copied().unwrap_or(0.0)]).collect();
        let from: Tex = small.take().unwrap_or_else(|| src.clone());
        let tmp = self.take(device, sw, sh);
        self.dispatch(device, queue, enc, "blur_h", &from, &from, &tmp, &p);
        // The second pass goes into the picture the first came from (or a new one when that is the caller's).
        if n == 0 {
            self.dispatch(device, queue, enc, "blur_v", &tmp, &tmp, &dst, &p);
        } else {
            self.dispatch(device, queue, enc, "blur_v", &tmp, &tmp, &from, &p);
            let mut up = Params::new((w, h), (sw, sh));
            up.a[0] = (1u32 << n) as f32;
            up.a[1] = PAD as f32;
            self.dispatch(device, queue, enc, "up", &from, &from, &dst, &up);
            self.give(from);
        }
        self.give(tmp);
        dst
    }
}
