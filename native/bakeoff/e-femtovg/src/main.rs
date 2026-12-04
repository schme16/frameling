//! femtovg 0.28 on its wgpu renderer (wgpu 30, the same as eframe 0.37): stencil-and-cover paths, layers, clip masks.
use bk_common::*;
use femtovg::{imgref::Img, renderer::WGPURenderer, rgb::RGBA8, BlendMode, Canvas, Color, CompositeOperation, FillRule, ImageFlags, ImageId, LayerEffects, LineCap, LineJoin, Paint as FPaint, Path as FPath, Transform2D};
use std::collections::HashMap;
use std::time::Instant;

struct Eng {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: String,
    canvas: Option<(u32, u32, Canvas<WGPURenderer>, wgpu::Texture)>,
    imgs: HashMap<(usize, bool), ImageId>,
    notes: Vec<String>,
    split: Split,
}

fn xf(m: &Xf) -> Transform2D {
    Transform2D::new(m[0] as f32, m[1] as f32, m[2] as f32, m[3] as f32, m[4] as f32, m[5] as f32)
}

fn col(c: Rgba, a: f32) -> Color {
    Color::rgbaf(c[0], c[1], c[2], c[3] * a)
}

fn path(p: &Path) -> FPath {
    let mut f = FPath::new();
    let (mut cx, mut cy) = (0.0f32, 0.0f32);
    for s in p.segments() {
        match s {
            Seg::M(x, y) => {
                f.move_to(x as f32, y as f32);
                (cx, cy) = (x as f32, y as f32);
            }
            Seg::L(x, y) => {
                f.line_to(x as f32, y as f32);
                (cx, cy) = (x as f32, y as f32);
            }
            Seg::Q(a, b, x, y) => {
                f.quad_to(a as f32, b as f32, x as f32, y as f32);
                (cx, cy) = (x as f32, y as f32);
            }
            Seg::C(a, b, c, d, x, y) => {
                f.bezier_to(a as f32, b as f32, c as f32, d as f32, x as f32, y as f32);
                (cx, cy) = (x as f32, y as f32);
            }
            Seg::Z => f.close(),
        }
    }
    let _ = (cx, cy);
    f
}

fn fpaint(p: &Paint, a: f32, rule: Rule) -> FPaint {
    let mut pt = match p {
        Paint::Solid { c } => FPaint::color(col(*c, a)),
        Paint::Linear { p0, p1, stops } => FPaint::linear_gradient_stops(p0[0], p0[1], p1[0], p1[1], stops.iter().map(|s| (s.t, col(s.c, a)))),
        Paint::Radial { c, r, stops } => FPaint::radial_gradient_stops(c[0], c[1], 0.0, *r, stops.iter().map(|s| (s.t, col(s.c, a)))),
    };
    pt.set_fill_rule(if rule == Rule::Evenodd { FillRule::EvenOdd } else { FillRule::NonZero });
    pt.set_anti_alias(true);
    pt
}

fn mix(b: Blend) -> Option<BlendMode> {
    Some(match b {
        Blend::Multiply => BlendMode::Multiply,
        Blend::Screen => BlendMode::Screen,
        Blend::Overlay => BlendMode::Overlay,
        Blend::Darken => BlendMode::Darken,
        Blend::Lighten => BlendMode::Lighten,
        Blend::ColorDodge => BlendMode::ColorDodge,
        Blend::ColorBurn => BlendMode::ColorBurn,
        Blend::HardLight => BlendMode::HardLight,
        Blend::SoftLight => BlendMode::SoftLight,
        Blend::Difference => BlendMode::Difference,
        Blend::Exclusion => BlendMode::Exclusion,
        Blend::Hue => BlendMode::Hue,
        Blend::Saturation => BlendMode::Saturation,
        Blend::Color => BlendMode::Color,
        Blend::Luminosity => BlendMode::Luminosity,
        _ => return None,
    })
}

fn comp(b: Blend) -> CompositeOperation {
    match b {
        Blend::DestinationOut => CompositeOperation::DestinationOut,
        Blend::DestinationIn => CompositeOperation::DestinationIn,
        Blend::SourceAtop => CompositeOperation::Atop,
        Blend::DestinationOver => CompositeOperation::DestinationOver,
        Blend::Xor => CompositeOperation::Xor,
        Blend::Lighter => CompositeOperation::Lighter,
        _ => CompositeOperation::SourceOver,
    }
}

type C = Canvas<WGPURenderer>;

impl Eng {
    fn image(&mut self, c: &mut C, s: &bk_common::Scene, idx: usize, smooth: bool) -> ImageId {
        if let Some(id) = self.imgs.get(&(idx, smooth)) {
            return *id;
        }
        let i = &s.images[idx];
        let px: Vec<RGBA8> = i.rgba.chunks_exact(4).map(|p| RGBA8::new(p[0], p[1], p[2], p[3])).collect();
        let flags = if smooth { ImageFlags::GENERATE_MIPMAPS } else { ImageFlags::NEAREST };
        let id = c.create_image(Img::new(px.as_slice(), i.w as usize, i.h as usize), flags).expect("image");
        self.imgs.insert((idx, smooth), id);
        id
    }
    fn draw(&mut self, c: &mut C, s: &bk_common::Scene, ops: &[Op], ctm: &Xf) {
        for op in ops {
            c.save();
            match op {
                Op::Fill { path: p, rule, paint, alpha, blend: b, xf: x } => {
                    c.set_transform(&xf(&mul(ctm, x)));
                    let layered = mix(*b).map(|m| c.begin_layer(&LayerEffects::new().with_blend(m)));
                    c.global_composite_operation(comp(*b));
                    c.fill_path(&path(p), &fpaint(paint, *alpha, *rule));
                    if layered.is_some() {
                        c.end_layer();
                    }
                }
                Op::Stroke { path: p, width, cap, join, miter, paint, alpha, blend: b, xf: x } => {
                    c.set_transform(&xf(&mul(ctm, x)));
                    let layered = mix(*b).map(|m| c.begin_layer(&LayerEffects::new().with_blend(m)));
                    c.global_composite_operation(comp(*b));
                    let mut pt = fpaint(paint, *alpha, Rule::Nonzero);
                    pt.set_line_width(*width);
                    pt.set_miter_limit(*miter);
                    pt.set_line_cap(match cap {
                        Cap::Butt => LineCap::Butt,
                        Cap::Round => LineCap::Round,
                        Cap::Square => LineCap::Square,
                    });
                    pt.set_line_join(match join {
                        Join::Miter => LineJoin::Miter,
                        Join::Round => LineJoin::Round,
                        Join::Bevel => LineJoin::Bevel,
                    });
                    c.stroke_path(&path(p), &pt);
                    if layered.is_some() {
                        c.end_layer();
                    }
                }
                Op::Image { img, xf: x, smooth, alpha, blend: b, clip, clip_xf } => {
                    if let Some((cp, r)) = clip {
                        c.set_transform(&xf(&mul(ctm, clip_xf)));
                        c.clip_path(&path(cp), if *r == Rule::Evenodd { FillRule::EvenOdd } else { FillRule::NonZero });
                    }
                    let id = self.image(c, s, *img, *smooth);
                    let (w, h) = (s.images[*img].w as f32, s.images[*img].h as f32);
                    c.set_transform(&xf(&mul(ctm, x)));
                    let layered = mix(*b).map(|m| c.begin_layer(&LayerEffects::new().with_blend(m)));
                    c.global_composite_operation(comp(*b));
                    let mut r = FPath::new();
                    r.rect(0.0, 0.0, w, h);
                    c.fill_path(&r, &FPaint::image(id, 0.0, 0.0, w, h, 0.0, *alpha));
                    if layered.is_some() {
                        c.end_layer();
                    }
                }
                Op::Group { ops: kids, alpha, blend: b, clip, xf: x } => {
                    let c2 = mul(ctm, x);
                    if let Some((cp, r)) = clip {
                        c.set_transform(&xf(&c2));
                        c.clip_path(&path(cp), if *r == Rule::Evenodd { FillRule::EvenOdd } else { FillRule::NonZero });
                    }
                    c.reset_transform();
                    let mut fx = LayerEffects::new().with_opacity(*alpha);
                    if let Some(m) = mix(*b) {
                        fx = fx.with_blend(m);
                    }
                    let _ = c.begin_layer(&fx);
                    self.draw(c, s, kids, &c2);
                    c.end_layer();
                }
            }
            c.restore();
        }
    }
    fn ensure(&mut self, s: &bk_common::Scene) {
        if self.canvas.as_ref().map(|c| (c.0, c.1)) == Some((s.w, s.h)) {
            return;
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("target"),
            size: wgpu::Extent3d { width: s.w, height: s.h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut canvas = Canvas::new(WGPURenderer::new(self.device.clone(), self.queue.clone())).expect("canvas");
        canvas.set_size(s.w, s.h, 1.0);
        self.canvas = Some((s.w, s.h, canvas, tex));
        self.imgs.clear();
    }
    fn frame(&mut self, s: &bk_common::Scene, view: &Xf, readback: bool) -> Result<Option<Vec<u8>>, String> {
        let t0 = Instant::now();
        self.ensure(s);
        let (w, h, mut canvas, tex) = self.canvas.take().unwrap();
        // Blend layers only work on an image target in femtovg, so the scene goes to one and is then drawn to the output.
        let tgt = canvas.create_image_empty(w as usize, h as usize, femtovg::PixelFormat::Rgba8, ImageFlags::FLIP_Y).expect("target image");
        canvas.set_render_target(femtovg::RenderTarget::Image(tgt));
        canvas.clear_rect(0, 0, w, h, col(s.bg, 1.0));
        self.draw(&mut canvas, s, &s.ops, view);
        canvas.set_render_target(femtovg::RenderTarget::Screen);
        canvas.reset_transform();
        let mut full = FPath::new();
        full.rect(0.0, 0.0, w as f32, h as f32);
        let mut pt = FPaint::image(tgt, 0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
        pt.set_anti_alias(false);
        canvas.fill_path(&full, &pt);
        let t1 = Instant::now();
        let cb = canvas.flush_to_output(&tex);
        canvas.delete_image(tgt);
        let mut out = None;
        match cb {
            Some(cb) => {
                if readback {
                    let bpr = (w * 4).div_ceil(256) * 256;
                    let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
                    let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                    enc.copy_texture_to_buffer(
                        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
                        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    );
                    self.queue.submit([cb, enc.finish()]);
                    let (tx, rx) = std::sync::mpsc::channel();
                    buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                        let _ = tx.send(r);
                    });
                    let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
                    rx.recv().unwrap().unwrap();
                    let data = buf.slice(..).get_mapped_range().unwrap();
                    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                    for y in 0..h {
                        rgba.extend_from_slice(&data[(y * bpr) as usize..(y * bpr + w * 4) as usize]);
                    }
                    out = Some(rgba);
                } else {
                    self.queue.submit([cb]);
                    let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
                }
            }
            None => return Err("flush_to_output gave no commands".into()),
        }
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        self.canvas = Some((w, h, canvas, tex));
        Ok(out)
    }
}

impl Engine for Eng {
    fn name(&self) -> String {
        "femtovg".into()
    }
    fn info(&self) -> String {
        format!("femtovg 0.28, wgpu renderer on wgpu 30, adapter {}", self.info)
    }
    fn render(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<Pixels, String> {
        let rgba = self.frame(s, v, true)?.unwrap();
        Ok(Pixels { w: s.w, h: s.h, rgba })
    }
    fn render_wait(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<(), String> {
        self.frame(s, v, false).map(|_| ())
    }
    fn take_notes(&mut self) -> Vec<String> {
        let mut n = std::mem::take(&mut self.notes);
        n.extend(self.split.summary());
        n
    }
}

fn main() {
    let (device, queue, info) = pollster::block_on(async {
        let inst = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let want = std::env::var("BK_ADAPTER").unwrap_or_else(|_| "NVIDIA".into());
        let all = inst.enumerate_adapters(wgpu::Backends::VULKAN).await;
        let a = all.into_iter().find(|a| a.get_info().name.contains(&want)).expect("no matching adapter");
        let i = a.get_info();
        let (d, q) = a.request_device(&wgpu::DeviceDescriptor { required_limits: wgpu::Limits::downlevel_defaults().using_resolution(a.limits()), ..Default::default() }).await.expect("device");
        (d, q, format!("{} ({:?}, driver {})", i.name, i.backend, i.driver))
    });
    harness::run(Box::new(Eng { device, queue, info, canvas: None, imgs: HashMap::new(), notes: vec![], split: Split::default() }));
}
