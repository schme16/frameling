//! vello 0.12: GPU compute renderer on wgpu 30 (the same wgpu as eframe 0.37).
use bk_common::*;
use std::sync::Arc;
use std::time::Instant;
use vello::kurbo::{Affine, BezPath, Cap as KCap, Join as KJoin, Rect, Stroke};
use vello::peniko::{self, BlendMode, Blob, Color, Compose, Extend, Fill, Gradient, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality, ImageSampler, Mix};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

struct Eng {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: String,
    renderer: Renderer,
    aa: AaConfig,
    aa_name: &'static str,
    tex: Option<(u32, u32, wgpu::Texture)>,
    cache: Option<(ImageData, wgpu::Texture)>,
    images: Vec<ImageData>,
    split: Split,
    scene: Scene,
    retained: Option<(usize, Scene)>,
}

fn affine(m: &Xf) -> Affine {
    Affine::new(*m)
}

fn col(c: Rgba, a: f32) -> Color {
    Color::new([c[0], c[1], c[2], c[3] * a])
}

/// The camera baked into the path in f64 on the CPU, so the GPU only ever sees small numbers (BK_BAKE=1, solid paints only).
fn bez_baked(p: &Path, m: &Xf) -> BezPath {
    let t = |x: f64, y: f64| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    let mut b = BezPath::new();
    for s in p.segments() {
        match s {
            Seg::M(x, y) => b.move_to(t(x, y)),
            Seg::L(x, y) => b.line_to(t(x, y)),
            Seg::Q(a, bb, x, y) => b.quad_to(t(a, bb), t(x, y)),
            Seg::C(a, bb, c, d, x, y) => b.curve_to(t(a, bb), t(c, d), t(x, y)),
            Seg::Z => b.close_path(),
        }
    }
    b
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

fn brush(p: &Paint, a: f32) -> peniko::Brush {
    match p {
        Paint::Solid { c } => peniko::Brush::Solid(col(*c, a)),
        Paint::Linear { p0, p1, stops: st } => peniko::Brush::Gradient(Gradient {
            kind: peniko::LinearGradientPosition { start: (p0[0] as f64, p0[1] as f64).into(), end: (p1[0] as f64, p1[1] as f64).into() }.into(),
            stops: stops(st, a),
            extend: Extend::Pad,
            interpolation_alpha_space: peniko::InterpolationAlphaSpace::Unpremultiplied,
            ..Default::default()
        }),
        Paint::Radial { c, r, stops: st } => peniko::Brush::Gradient(Gradient {
            kind: peniko::RadialGradientPosition { start_center: (c[0] as f64, c[1] as f64).into(), start_radius: 0.0, end_center: (c[0] as f64, c[1] as f64).into(), end_radius: *r }.into(),
            stops: stops(st, a),
            extend: Extend::Pad,
            interpolation_alpha_space: peniko::InterpolationAlphaSpace::Unpremultiplied,
            ..Default::default()
        }),
    }
}

/// Device-space bounds of a path's control points under `m`, grown a pixel: the clip for a blend layer around one fill.
fn bounds(p: &Path, m: &Xf, pad: f64) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let pts = &p.p;
    for k in (0..pts.len().saturating_sub(1)).step_by(2) {
        let (x, y) = (pts[k], pts[k + 1]);
        let dx = m[0] * x + m[2] * y + m[4];
        let dy = m[1] * x + m[3] * y + m[5];
        x0 = x0.min(dx);
        y0 = y0.min(dy);
        x1 = x1.max(dx);
        y1 = y1.max(dy);
    }
    Rect::new(x0 - pad, y0 - pad, x1 + pad, y1 + pad)
}

impl Eng {
    fn draw(&mut self, sc: &mut Scene, ops: &[Op], ctm: &Xf, cache: Option<&ImageData>) {
        for op in ops {
            match op {
                Op::Fill { path, rule, paint, alpha, blend: b, xf } => {
                    let m = mul(ctm, xf);
                    let style = if *rule == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero };
                    let bake = std::env::var("BK_BAKE").is_ok();
                    let bp = if bake { bez_baked(path, &m) } else { bez(path) };
                    let m = if bake { IDENT } else { m };
                    if *b == Blend::SourceOver {
                        sc.fill(style, affine(&m), &brush(paint, *alpha), None, &bp);
                    } else {
                        sc.push_layer(Fill::NonZero, blend(*b), 1.0, Affine::IDENTITY, &bounds(path, &m, 1.0));
                        sc.fill(style, affine(&m), &brush(paint, *alpha), None, &bp);
                        sc.pop_layer();
                    }
                }
                Op::Stroke { path, width, cap, join, miter, paint, alpha, blend: b, xf } => {
                    let m = mul(ctm, xf);
                    let st = Stroke::new(*width as f64)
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
                        .with_miter_limit(*miter as f64);
                    let bake = std::env::var("BK_BAKE").is_ok();
                    let (bp, st) = if bake { let k = (m[0] * m[3] - m[1] * m[2]).abs().sqrt(); (bez_baked(path, &m), { let mut s2 = st.clone(); s2.width *= k; s2 }) } else { (bez(path), st) };
                    let m = if bake { IDENT } else { m };
                    if *b == Blend::SourceOver {
                        sc.stroke(&st, affine(&m), &brush(paint, *alpha), None, &bp);
                    } else {
                        sc.push_layer(Fill::NonZero, blend(*b), 1.0, Affine::IDENTITY, &bounds(path, &m, *width as f64 * m[0].abs().max(1.0) + 2.0));
                        sc.stroke(&st, affine(&m), &brush(paint, *alpha), None, &bp);
                        sc.pop_layer();
                    }
                }
                Op::Image { img, xf, smooth, alpha, blend: b, clip, clip_xf } => {
                    let m = mul(ctm, xf);
                    let data = &self.images[*img];
                    let ib = ImageBrush { image: data.clone(), sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: if *smooth { ImageQuality::Medium } else { ImageQuality::Low }, alpha: *alpha } };
                    let rect = Rect::new(0.0, 0.0, data.width as f64, data.height as f64);
                    let need_layer = clip.is_some() || *b != Blend::SourceOver;
                    if need_layer {
                        let (cp, r) = clip.clone().unwrap_or_else(|| (Path::new().rect(-1e6, -1e6, 2e6, 2e6), Rule::Nonzero));
                        let cm = if clip.is_some() { mul(ctm, clip_xf) } else { IDENT };
                        sc.push_layer(if r == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero }, blend(*b), 1.0, affine(&cm), &bez(&cp));
                    }
                    sc.fill(Fill::NonZero, affine(&m), &ib, None, &rect);
                    if need_layer {
                        sc.pop_layer();
                    }
                }
                Op::Group { ops: kids, alpha, blend: b, clip, xf } => {
                    let c2 = mul(ctm, xf);
                    let (cp, r) = clip.clone().unwrap_or_else(|| (Path::new().rect(-1e5, -1e5, 2e5, 2e5), Rule::Nonzero));
                    if std::env::var("BK_BAKE").is_ok() {
                        let big = Path::new().rect(-1e5, -1e5, 2e5, 2e5);
                        sc.push_layer(Fill::NonZero, blend(*b), *alpha, Affine::IDENTITY, &bez(&big));
                    } else {
                        sc.push_layer(if r == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero }, blend(*b), *alpha, affine(&c2), &bez(&cp));
                    }
                    self.draw(sc, kids, &c2, cache);
                    sc.pop_layer();
                }
            }
        }
    }
    fn prep(&mut self, s: &Scene_) {
        if self.images.len() == s.images.len() && !self.images.is_empty() {
            return;
        }
        self.images = s
            .images
            .iter()
            .map(|i| ImageData { data: Blob::new(Arc::new(i.rgba.clone())), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: i.w, height: i.h })
            .collect();
    }
    fn target(&mut self, w: u32, h: u32) -> wgpu::TextureView {
        if self.tex.as_ref().map(|t| (t.0, t.1)) != Some((w, h)) {
            let t = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("target"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            self.tex = Some((w, h, t));
        }
        self.tex.as_ref().unwrap().2.create_view(&wgpu::TextureViewDescriptor::default())
    }
    fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }
    fn frame(&mut self, s: &Scene_, view: &Xf) -> Result<(), String> {
        let t0 = Instant::now();
        self.prep(s);
        let mut sc = std::mem::take(&mut self.scene);
        sc.reset();
        self.draw(&mut sc, &s.ops, view, None);
        let t1 = Instant::now();
        let tv = self.target(s.w, s.h);
        let bg = col(s.bg, 1.0);
        self.renderer
            .render_to_texture(&self.device, &self.queue, &sc, &tv, &RenderParams { base_color: bg, width: s.w, height: s.h, antialiasing_method: self.aa })
            .map_err(|e| format!("{e:?}"))?;
        self.wait();
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        self.scene = sc;
        Ok(())
    }
    fn readback(&self, tex: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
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
        self.wait();
        rx.recv().unwrap().unwrap();
        let data = buf.slice(..).get_mapped_range().unwrap();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            out.extend_from_slice(&data[(y * bpr) as usize..(y * bpr + w * 4) as usize]);
        }
        out
    }
}

type Scene_ = bk_common::Scene;

impl Engine for Eng {
    fn name(&self) -> String {
        format!("vello{}", self.aa_name)
    }
    fn info(&self) -> String {
        format!("vello 0.12 on wgpu 30, adapter {}, AA {:?}", self.info, self.aa_name)
    }
    fn render(&mut self, s: &Scene_, v: &Xf) -> Result<Pixels, String> {
        self.frame(s, v)?;
        let tex = self.tex.as_ref().unwrap().2.clone();
        let mut rgba = self.readback(&tex, s.w, s.h);
        harness::over_bg(&mut rgba, s.bg);
        Ok(Pixels { w: s.w, h: s.h, rgba })
    }
    fn render_wait(&mut self, s: &Scene_, v: &Xf) -> Result<(), String> {
        self.frame(s, v)
    }
    fn incr_prepare(&mut self, base: &Scene_, v: &Xf) -> Result<(), String> {
        self.frame(base, v)?;
        let _ = self.split.summary();
        // A copy of the finished picture that can be sampled as an image.
        let t = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cache"),
            size: wgpu::Extent3d { width: base.w, height: base.h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.tex.as_ref().unwrap().2, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyTextureInfo { texture: &t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::Extent3d { width: base.w, height: base.h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        self.wait();
        let img = self.renderer.register_texture(t.clone());
        self.cache = Some((img, t));
        Ok(())
    }
    fn incr_add(&mut self, s: &Scene_, op: &Op, v: &Xf) -> Result<(), String> {
        let t0 = Instant::now();
        let (img, _) = self.cache.clone().ok_or("no cache")?;
        let mut sc = std::mem::take(&mut self.scene);
        sc.reset();
        let ib = ImageBrush { image: img.clone(), sampler: ImageSampler { quality: ImageQuality::Low, ..Default::default() } };
        sc.fill(Fill::NonZero, Affine::IDENTITY, &ib, None, &Rect::new(0.0, 0.0, s.w as f64, s.h as f64));
        self.draw(&mut sc, std::slice::from_ref(op), v, None);
        let t1 = Instant::now();
        let tv = self.target(s.w, s.h);
        self.renderer
            .render_to_texture(&self.device, &self.queue, &sc, &tv, &RenderParams { base_color: col(s.bg, 1.0), width: s.w, height: s.h, antialiasing_method: self.aa })
            .map_err(|e| format!("{e:?}"))?;
        self.wait();
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        self.scene = sc;
        Ok(())
    }
    fn render_wait_retained(&mut self, s: &Scene_, v: &Xf) -> Result<(), String> {
        // The scene is encoded once; a pan appends it to a fresh scene under the new view.
        let t0 = Instant::now();
        self.prep(s);
        let key = s.ops.as_ptr() as usize;
        if self.retained.as_ref().map(|r| r.0) != Some(key) {
            let mut base = Scene::new();
            self.draw(&mut base, &s.ops, &IDENT, None);
            self.retained = Some((key, base));
        }
        let mut sc = std::mem::take(&mut self.scene);
        sc.reset();
        sc.append(&self.retained.as_ref().unwrap().1, Some(affine(v)));
        let t1 = Instant::now();
        let tv = self.target(s.w, s.h);
        self.renderer
            .render_to_texture(&self.device, &self.queue, &sc, &tv, &RenderParams { base_color: col(s.bg, 1.0), width: s.w, height: s.h, antialiasing_method: self.aa })
            .map_err(|e| format!("{e:?}"))?;
        self.wait();
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        self.scene = sc;
        Ok(())
    }
    fn take_notes(&mut self) -> Vec<String> {
        self.split.summary()
    }
}

fn main() {
    let (device, queue, info) = pollster::block_on(async {
        let inst = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let want = std::env::var("BK_ADAPTER").unwrap_or_else(|_| "NVIDIA".into());
        let all = inst.enumerate_adapters(wgpu::Backends::VULKAN).await;
        for a in &all {
            let i = a.get_info();
            eprintln!("adapter: {} ({:?}, {:?})", i.name, i.backend, i.device_type);
        }
        let a = all.into_iter().find(|a| a.get_info().name.contains(&want)).expect("no matching adapter");
        let i = a.get_info();
        let (d, q) = a.request_device(&wgpu::DeviceDescriptor::default()).await.expect("device");
        (d, q, format!("{} ({:?}, driver {})", i.name, i.backend, i.driver))
    });
    let aa_env = std::env::var("BK_AA").unwrap_or_else(|_| "area".into());
    let (aa, aa_name) = match aa_env.as_str() {
        "msaa8" => (AaConfig::Msaa8, "-msaa8"),
        "msaa16" => (AaConfig::Msaa16, "-msaa16"),
        _ => (AaConfig::Area, ""),
    };
    let renderer = Renderer::new(&device, RendererOptions { use_cpu: false, antialiasing_support: AaSupport::all(), num_init_threads: None, pipeline_cache: None }).expect("renderer");
    harness::run(Box::new(Eng { device, queue, info, renderer, aa, aa_name, tex: None, cache: None, images: vec![], split: Split::default(), scene: Scene::new(), retained: None }));
}
