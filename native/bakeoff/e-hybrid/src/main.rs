//! vello_hybrid 0.2: the CPU builds sparse strips, the GPU draws them. Needs wgpu 29 (eframe 0.37 has 30).
use bk_common::*;
use std::sync::Arc;
use std::time::Instant;
use vello_common::color::{AlphaColor, Srgb};
use vello_common::kurbo::{Affine, BezPath, Cap as KCap, Join as KJoin, Rect, Stroke};
use vello_common::paint::{Image, ImageSource};
use vello_common::peniko::{self, BlendMode, Compose, Extend, Fill, Gradient, ImageQuality, ImageSampler, Mix};
use vello_common::pixmap::Pixmap;
use vello_hybrid::{RenderSize, RenderTargetConfig, Renderer, Resources, TextureBindings};

type HScene = vello_hybrid::Scene;

struct Eng {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: String,
    r: Option<(u32, u32, Renderer, Resources, wgpu::Texture)>,
    scene: Option<HScene>,
    images: Vec<vello_common::paint::ImageId>,
    dims: Vec<(u32, u32)>,
    uploaded: usize,
    notes: Vec<String>,
    split: Split,
}

fn affine(m: &Xf) -> Affine {
    Affine::new(*m)
}
fn col(c: Rgba, a: f32) -> AlphaColor<Srgb> {
    AlphaColor::new([c[0], c[1], c[2], c[3] * a])
}
fn bez(p: &Path) -> BezPath {
    let mut b = BezPath::new();
    for s in p.segments() {
        match s {
            Seg::M(x, y) => b.move_to((x, y)),
            Seg::L(x, y) => b.line_to((x, y)),
            Seg::Q(a, bb, x, y) => b.quad_to((a, bb), (x, y)),
            Seg::C(a, bb, c, d, x, y) => b.curve_to((a, bb), (c, d), (x, y)),
            Seg::Z => b.close_path(),
        }
    }
    b
}
fn blend(b: Blend) -> BlendMode {
    let (m, c) = match b {
        Blend::SourceOver => (Mix::Normal, Compose::SrcOver),
        Blend::Multiply => (Mix::Multiply, Compose::SrcOver),
        Blend::Screen => (Mix::Screen, Compose::SrcOver),
        Blend::Overlay => (Mix::Overlay, Compose::SrcOver),
        Blend::Darken => (Mix::Darken, Compose::SrcOver),
        Blend::Lighten => (Mix::Lighten, Compose::SrcOver),
        Blend::ColorDodge => (Mix::ColorDodge, Compose::SrcOver),
        Blend::ColorBurn => (Mix::ColorBurn, Compose::SrcOver),
        Blend::HardLight => (Mix::HardLight, Compose::SrcOver),
        Blend::SoftLight => (Mix::SoftLight, Compose::SrcOver),
        Blend::Difference => (Mix::Difference, Compose::SrcOver),
        Blend::Exclusion => (Mix::Exclusion, Compose::SrcOver),
        Blend::Hue => (Mix::Hue, Compose::SrcOver),
        Blend::Saturation => (Mix::Saturation, Compose::SrcOver),
        Blend::Color => (Mix::Color, Compose::SrcOver),
        Blend::Luminosity => (Mix::Luminosity, Compose::SrcOver),
        Blend::DestinationOut => (Mix::Normal, Compose::DestOut),
        Blend::DestinationIn => (Mix::Normal, Compose::DestIn),
        Blend::SourceAtop => (Mix::Normal, Compose::SrcAtop),
        Blend::DestinationOver => (Mix::Normal, Compose::DestOver),
        Blend::Xor => (Mix::Normal, Compose::Xor),
        Blend::Lighter => (Mix::Normal, Compose::Plus),
    };
    BlendMode::new(m, c)
}
fn stops(s: &[Stop], a: f32) -> peniko::ColorStops {
    let v: Vec<peniko::ColorStop> = s.iter().map(|s| peniko::ColorStop::from((s.t, col(s.c, a)))).collect();
    peniko::ColorStops::from(v.as_slice())
}
fn set_paint(ctx: &mut HScene, p: &Paint, a: f32) {
    match p {
        Paint::Solid { c } => ctx.set_paint(col(*c, a)),
        Paint::Linear { p0, p1, stops: st } => ctx.set_paint(Gradient {
            kind: peniko::LinearGradientPosition { start: (p0[0] as f64, p0[1] as f64).into(), end: (p1[0] as f64, p1[1] as f64).into() }.into(),
            stops: stops(st, a),
            extend: Extend::Pad,
            interpolation_alpha_space: peniko::InterpolationAlphaSpace::Unpremultiplied,
            ..Default::default()
        }),
        Paint::Radial { c, r, stops: st } => ctx.set_paint(Gradient {
            kind: peniko::RadialGradientPosition { start_center: (c[0] as f64, c[1] as f64).into(), start_radius: 0.0, end_center: (c[0] as f64, c[1] as f64).into(), end_radius: *r }.into(),
            stops: stops(st, a),
            extend: Extend::Pad,
            interpolation_alpha_space: peniko::InterpolationAlphaSpace::Unpremultiplied,
            ..Default::default()
        }),
    }
}

impl Eng {
    /// Destructive blends (destination-out and friends) have to go through a layer in vello_hybrid: it panics otherwise.
    fn begin_blend(&mut self, ctx: &mut HScene, b: Blend, t: Affine) -> bool {
        let bm = blend(b);
        if bm.is_destructive() {
            ctx.set_transform(Affine::IDENTITY);
            let big = Path::new().rect(-1e5, -1e5, 2e5, 2e5);
            ctx.push_layer(Some(&bez(&big)), Some(bm), None, None, None);
            ctx.set_transform(t);
            ctx.set_blend_mode(blend(Blend::SourceOver));
            true
        } else {
            ctx.set_blend_mode(bm);
            false
        }
    }
    fn draw(&mut self, ctx: &mut HScene, ops: &[Op], ctm: &Xf) {
        for op in ops {
            match op {
                Op::Fill { path, rule, paint, alpha, blend: b, xf } => {
                    ctx.set_transform(affine(&mul(ctm, xf)));
                    set_paint(ctx, paint, *alpha);
                    let layered = self.begin_blend(ctx, *b, affine(&mul(ctm, xf)));
                    ctx.set_fill_rule(if *rule == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero });
                    ctx.fill_path(&bez(path));
                    if layered { ctx.pop_layer(); }
                }
                Op::Stroke { path, width, cap, join, miter, paint, alpha, blend: b, xf } => {
                    ctx.set_transform(affine(&mul(ctm, xf)));
                    set_paint(ctx, paint, *alpha);
                    let layered = self.begin_blend(ctx, *b, affine(&mul(ctm, xf)));
                    ctx.set_stroke(
                        Stroke::new(*width as f64)
                            .with_caps(match cap {
                                Cap::Butt => KCap::Butt,
                                Cap::Round => KCap::Round,
                                Cap::Square => KCap::Square,
                            })
                            .with_join(match join {
                                Join::Miter => KJoin::Miter,
                                Join::Round => KJoin::Round,
                                Join::Bevel => KJoin::Bevel,
                            })
                            .with_miter_limit(*miter as f64),
                    );
                    ctx.stroke_path(&bez(path));
                    if layered { ctx.pop_layer(); }
                }
                Op::Image { img, xf, smooth, alpha, blend: b, clip, clip_xf } => {
                    if let Some((cp, r)) = clip {
                        ctx.set_transform(affine(&mul(ctm, clip_xf)));
                        ctx.set_fill_rule(if *r == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero });
                        ctx.push_clip_path(&bez(cp));
                    }
                    ctx.set_transform(affine(&mul(ctm, xf)));
                    ctx.set_paint(Image {
                        image: ImageSource::opaque_id(self.images[*img]),
                        sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: if *smooth { ImageQuality::Medium } else { ImageQuality::Low }, alpha: 1.0 },
                    });
                    // Image opacity is not implemented in vello_hybrid: it goes through a layer with that opacity.
                    let layered = if *alpha < 1.0 {
                        ctx.set_transform(Affine::IDENTITY);
                        let big = Path::new().rect(-1e5, -1e5, 2e5, 2e5);
                        ctx.push_layer(Some(&bez(&big)), Some(blend(*b)), Some(*alpha), None, None);
                        ctx.set_transform(affine(&mul(ctm, xf)));
                        ctx.set_blend_mode(blend(Blend::SourceOver));
                        true
                    } else {
                        self.begin_blend(ctx, *b, affine(&mul(ctm, xf)))
                    };
                    let (w, h) = self.dims.get(*img).copied().unwrap_or((16, 16));
                    ctx.fill_rect(&Rect::new(0.0, 0.0, w as f64, h as f64));
                    if layered { ctx.pop_layer(); }
                    if clip.is_some() {
                        ctx.pop_clip_path();
                    }
                }
                Op::Group { ops: kids, alpha, blend: b, clip, xf } => {
                    let c2 = mul(ctm, xf);
                    ctx.set_transform(affine(&c2));
                    let cp = clip.as_ref().map(|(p, r)| {
                        ctx.set_fill_rule(if *r == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero });
                        bez(p)
                    });
                    ctx.push_layer(cp.as_ref(), Some(blend(*b)), Some(*alpha), None, None);
                    self.draw(ctx, kids, &c2);
                    ctx.pop_layer();
                }
            }
        }
    }
}

impl Eng {
    fn ensure(&mut self, w: u32, h: u32) {
        if self.r.as_ref().map(|r| (r.0, r.1)) == Some((w, h)) {
            return;
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let (renderer, resources) = Renderer::new(&self.device, &RenderTargetConfig { format: wgpu::TextureFormat::Rgba8Unorm, width: w, height: h });
        self.r = Some((w, h, renderer, resources, tex));
        self.scene = Some(HScene::new(w as u16, h as u16));
        self.images.clear();
        self.dims.clear();
        self.uploaded = 0;
    }
    fn upload(&mut self, s: &bk_common::Scene) {
        if self.images.len() == s.images.len() {
            return;
        }
        let (_, _, renderer, resources, _) = self.r.as_mut().unwrap();
        self.images.clear();
        self.dims.clear();
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for i in &s.images {
            let mut pm = Pixmap::new(i.w as u16, i.h as u16);
            for (o, c) in pm.data_as_u8_slice_mut().chunks_exact_mut(4).zip(i.rgba.chunks_exact(4)) {
                let a = c[3] as u32;
                o[0] = ((c[0] as u32 * a + 127) / 255) as u8;
                o[1] = ((c[1] as u32 * a + 127) / 255) as u8;
                o[2] = ((c[2] as u32 * a + 127) / 255) as u8;
                o[3] = c[3];
            }
            let id = renderer.upload_image(resources, &self.device, &self.queue, &mut enc, &Arc::new(pm));
            self.images.push(id);
            self.dims.push((i.w, i.h));
        }
        self.queue.submit([enc.finish()]);
    }
    fn frame(&mut self, s: &bk_common::Scene, view: &Xf, base: Option<&Op>) -> Result<(), String> {
        let t0 = Instant::now();
        self.ensure(s.w, s.h);
        self.upload(s);
        let mut sc = self.scene.take().unwrap();
        sc.reset();
        sc.set_transform(Affine::IDENTITY);
        sc.set_blend_mode(blend(Blend::SourceOver));
        set_paint(&mut sc, &Paint::Solid { c: s.bg }, 1.0);
        sc.fill_rect(&Rect::new(0.0, 0.0, s.w as f64, s.h as f64));
        match base {
            None => self.draw(&mut sc, &s.ops, view),
            Some(op) => self.draw(&mut sc, std::slice::from_ref(op), view),
        }
        let t1 = Instant::now();
        let (w, h, renderer, resources, tex) = self.r.as_mut().unwrap();
        let tv = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let r = renderer.render(&sc, resources, &self.device, &self.queue, &mut enc, &RenderSize { width: *w, height: *h }, &tv, &TextureBindings::new());
        self.queue.submit([enc.finish()]);
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        self.scene = Some(sc);
        r.map_err(|e| format!("{e:?}"))
    }
}

impl Engine for Eng {
    fn name(&self) -> String {
        "vello_hybrid".into()
    }
    fn info(&self) -> String {
        format!("vello_hybrid 0.2 on wgpu 29, adapter {}", self.info)
    }
    fn render(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<Pixels, String> {
        self.frame(s, v, None)?;
        let tex = self.r.as_ref().unwrap().4.clone();
        let (w, h) = (s.w, s.h);
        let bpr = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = buf.slice(..).get_mapped_range();
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            rgba.extend_from_slice(&data[(y * bpr) as usize..(y * bpr + w * 4) as usize]);
        }
        Ok(Pixels { w, h, rgba })
    }
    fn render_wait(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<(), String> {
        self.frame(s, v, None)
    }
    fn take_notes(&mut self) -> Vec<String> {
        let mut n = std::mem::take(&mut self.notes);
        n.extend(self.split.summary());
        n
    }
}

fn main() {
    let (device, queue, info) = pollster::block_on(async {
        let inst = wgpu::Instance::default();
        let want = std::env::var("BK_ADAPTER").unwrap_or_else(|_| "NVIDIA".into());
        let all = inst.enumerate_adapters(wgpu::Backends::VULKAN).await;
        let a = all.into_iter().find(|a| a.get_info().name.contains(&want)).expect("no matching adapter");
        let i = a.get_info();
        let (d, q) = a.request_device(&wgpu::DeviceDescriptor::default()).await.expect("device");
        (d, q, format!("{} ({:?}, driver {})", i.name, i.backend, i.driver))
    });
    harness::run(Box::new(Eng { device, queue, info, r: None, scene: None, images: vec![], dims: vec![], uploaded: 0, notes: vec![], split: Split::default() }));
}
