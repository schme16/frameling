//! skia-safe 0.158 (Skia, the engine Chromium's Canvas2D itself uses): CPU raster in 8 bit or half-float linear light,
//! and the GPU through Ganesh or Graphite on Vulkan. BK_BACKEND picks: cpu | cpu-f16 | ganesh | ganesh-msaa4 | graphite.
use ash::vk::{self, Handle};
use bk_common::*;
use skia_safe::{self as sk, gpu, images, surfaces, AlphaType, Color4f, ColorSpace, ColorType, Data, FilterMode, ImageInfo, MipmapMode, Paint as SkPaint, SamplingOptions, TileMode};
use std::time::Instant;

enum Backend {
    Cpu { f16: bool },
    Ganesh { ctx: gpu::DirectContext, msaa: usize },
    Graphite { ctx: gpu::graphite::Context, rec: gpu::graphite::Recorder },
}

struct Vk {
    _entry: ash::Entry,
    _instance: ash::Instance,
    _device: ash::Device,
    name: String,
}

// Fields drop in this order: everything made from the context goes before it, the Vulkan device last.
struct Eng {
    surf: Option<(u32, u32, sk::Surface)>,
    incr: bool,
    pic: Option<(usize, sk::Picture)>,
    images: Vec<sk::Image>,
    be: Backend,
    _vk: Option<Vk>,
    name: String,
    info: String,
    notes: Vec<String>,
    split: Split,
}

fn mat(m: &Xf) -> sk::Matrix {
    sk::Matrix::new_all(m[0] as f32, m[2] as f32, m[4] as f32, m[1] as f32, m[3] as f32, m[5] as f32, 0.0, 0.0, 1.0)
}

fn c4(c: Rgba, a: f32) -> Color4f {
    Color4f::new(c[0], c[1], c[2], c[3] * a)
}

fn blend(b: Blend) -> sk::BlendMode {
    use sk::BlendMode as B;
    match b {
        Blend::SourceOver => B::SrcOver,
        Blend::Multiply => B::Multiply,
        Blend::Screen => B::Screen,
        Blend::Overlay => B::Overlay,
        Blend::Darken => B::Darken,
        Blend::Lighten => B::Lighten,
        Blend::ColorDodge => B::ColorDodge,
        Blend::ColorBurn => B::ColorBurn,
        Blend::HardLight => B::HardLight,
        Blend::SoftLight => B::SoftLight,
        Blend::Difference => B::Difference,
        Blend::Exclusion => B::Exclusion,
        Blend::Hue => B::Hue,
        Blend::Saturation => B::Saturation,
        Blend::Color => B::Color,
        Blend::Luminosity => B::Luminosity,
        Blend::DestinationOut => B::DstOut,
        Blend::DestinationIn => B::DstIn,
        Blend::SourceAtop => B::SrcATop,
        Blend::DestinationOver => B::DstOver,
        Blend::Xor => B::Xor,
        Blend::Lighter => B::Plus,
    }
}

fn path(p: &Path, rule: Rule) -> sk::Path {
    let mut b = sk::PathBuilder::new();
    b.set_fill_type(if rule == Rule::Evenodd { sk::PathFillType::EvenOdd } else { sk::PathFillType::Winding });
    for s in p.segments() {
        match s {
            Seg::M(x, y) => {
                b.move_to((x as f32, y as f32));
            }
            Seg::L(x, y) => {
                b.line_to((x as f32, y as f32));
            }
            Seg::Q(a, bb, x, y) => {
                b.quad_to((a as f32, bb as f32), (x as f32, y as f32));
            }
            Seg::C(a, bb, c, d, x, y) => {
                b.cubic_to((a as f32, bb as f32), (c as f32, d as f32), (x as f32, y as f32));
            }
            Seg::Z => {
                b.close();
            }
        }
    }
    b.detach()
}

fn paint_of(p: &Paint, a: f32, b: Blend) -> SkPaint {
    let srgb = ColorSpace::new_srgb();
    let mut pt = match p {
        Paint::Solid { c } => SkPaint::new(c4(*c, a), &srgb),
        _ => SkPaint::default(),
    };
    pt.set_anti_alias(true);
    pt.set_dither(std::env::var("BK_DITHER").is_ok());
    pt.set_blend_mode(blend(b));
    let (stops, pos): (Vec<Color4f>, Vec<f32>) = match p {
        Paint::Solid { .. } => (vec![], vec![]),
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => (stops.iter().map(|s| c4(s.c, a)).collect(), stops.iter().map(|s| s.t).collect()),
    };
    // Interpolate the way Canvas2D does: in sRGB, unpremultiplied.
    let interp = sk::gradient::Interpolation { in_premul: sk::gradient::interpolation::InPremul::No, ..Default::default() };
    match p {
        Paint::Solid { .. } => {}
        Paint::Linear { p0, p1, .. } => {
            pt.set_shader(sk::gradient_shader::linear_with_interpolation(((p0[0], p0[1]), (p1[0], p1[1])), (&stops, srgb.clone()), Some(&pos[..]), TileMode::Clamp, interp, None));
        }
        Paint::Radial { c, r, .. } => {
            pt.set_shader(sk::gradient_shader::radial_with_interpolation(((c[0], c[1]), *r), (&stops, srgb.clone()), Some(&pos[..]), TileMode::Clamp, interp, None));
        }
    }
    pt
}

impl Eng {
    fn draw(&mut self, cv: &sk::Canvas, ops: &[Op], ctm: &Xf) {
        for op in ops {
            let n = cv.save();
            match op {
                Op::Fill { path: p, rule, paint, alpha, blend: b, xf } => {
                    cv.concat(&mat(&mul(ctm, xf)));
                    cv.draw_path(&path(p, *rule), &paint_of(paint, *alpha, *b));
                }
                Op::Stroke { path: p, width, cap, join, miter, paint, alpha, blend: b, xf } => {
                    cv.concat(&mat(&mul(ctm, xf)));
                    let mut pt = paint_of(paint, *alpha, *b);
                    pt.set_style(sk::paint::Style::Stroke);
                    pt.set_stroke_width(*width);
                    pt.set_stroke_miter(*miter);
                    pt.set_stroke_cap(match cap {
                        Cap::Butt => sk::paint::Cap::Butt,
                        Cap::Round => sk::paint::Cap::Round,
                        Cap::Square => sk::paint::Cap::Square,
                    });
                    pt.set_stroke_join(match join {
                        Join::Miter => sk::paint::Join::Miter,
                        Join::Round => sk::paint::Join::Round,
                        Join::Bevel => sk::paint::Join::Bevel,
                    });
                    cv.draw_path(&path(p, Rule::Nonzero), &pt);
                }
                Op::Image { img, xf, smooth, alpha, blend: b, clip, clip_xf } => {
                    if let Some((cp, r)) = clip {
                        cv.concat(&mat(&mul(ctm, clip_xf)));
                        cv.clip_path(&path(cp, *r), sk::ClipOp::Intersect, true);
                        cv.reset_matrix();
                    }
                    cv.concat(&mat(&mul(ctm, xf)));
                    let mut pt = SkPaint::default();
                    pt.set_anti_alias(true);
                    pt.set_alpha_f(*alpha);
                    pt.set_blend_mode(blend(*b));
                    let samp = if *smooth { SamplingOptions::new(FilterMode::Linear, MipmapMode::Linear) } else { SamplingOptions::new(FilterMode::Nearest, MipmapMode::None) };
                    cv.draw_image_with_sampling_options(&self.images[*img], (0.0, 0.0), samp, Some(&pt));
                }
                Op::Group { ops: kids, alpha, blend: b, clip, xf } => {
                    let c2 = mul(ctm, xf);
                    if let Some((cp, r)) = clip {
                        cv.concat(&mat(&c2));
                        cv.clip_path(&path(cp, *r), sk::ClipOp::Intersect, true);
                        cv.reset_matrix();
                    }
                    let mut pt = SkPaint::default();
                    pt.set_alpha_f(*alpha);
                    pt.set_blend_mode(blend(*b));
                    cv.save_layer(&sk::canvas::SaveLayerRec::default().paint(&pt));
                    self.draw(cv, kids, &c2);
                    cv.restore();
                }
            }
            cv.restore_to_count(n);
        }
    }
    fn prep(&mut self, s: &bk_common::Scene) {
        if self.images.len() == s.images.len() && !self.images.is_empty() {
            return;
        }
        let mut out = vec![];
        for i in &s.images {
            let info = ImageInfo::new((i.w as i32, i.h as i32), ColorType::RGBA8888, AlphaType::Unpremul, ColorSpace::new_srgb());
            let img = images::raster_from_data(&info, Data::new_copy(&i.rgba), (i.w * 4) as usize).expect("image");
            // Graphite wants its own texture-backed copy; Ganesh and the CPU take the raster image as it is.
            out.push(if let Backend::Graphite { rec, .. } = &mut self.be { gpu::graphite::images::texture_from_image(rec, &img).unwrap_or(img) } else { img });
        }
        self.images = out;
    }
    fn surface(&mut self, w: u32, h: u32) -> Result<(), String> {
        if self.surf.as_ref().map(|s| (s.0, s.1)) == Some((w, h)) {
            return Ok(());
        }
        let srgb = ColorSpace::new_srgb();
        let s = match &mut self.be {
            Backend::Cpu { f16 } => {
                let info = if *f16 {
                    ImageInfo::new((w as i32, h as i32), ColorType::RGBAF16, AlphaType::Premul, ColorSpace::new_srgb_linear())
                } else {
                    ImageInfo::new((w as i32, h as i32), ColorType::RGBA8888, AlphaType::Premul, srgb)
                };
                surfaces::raster(&info, None, None)
            }
            Backend::Ganesh { ctx, msaa } => {
                let info = ImageInfo::new((w as i32, h as i32), ColorType::RGBA8888, AlphaType::Premul, srgb);
                gpu::surfaces::render_target(ctx, gpu::Budgeted::No, &info, if *msaa > 1 { Some(*msaa) } else { None }, gpu::SurfaceOrigin::TopLeft, None, false, false)
            }
            Backend::Graphite { rec, .. } => {
                let info = ImageInfo::new((w as i32, h as i32), ColorType::RGBA8888, AlphaType::Premul, srgb);
                gpu::graphite::surfaces::render_target(rec, &info, gpu::Mipmapped::No, None, Some("target"))
            }
        };
        self.surf = Some((w, h, s.ok_or("no surface")?));
        Ok(())
    }
    /// Submit what was recorded and wait until the card is done.
    fn finish(&mut self) {
        match &mut self.be {
            Backend::Cpu { .. } => {}
            Backend::Ganesh { ctx, .. } => {
                let _ = ctx.flush_submit_and_sync_cpu();
            }
            Backend::Graphite { ctx, rec } => {
                if let Some(mut r) = rec.snap() {
                    ctx.insert_recording(&gpu::graphite::InsertRecordingInfo::new(&mut r));
                }
                ctx.submit_and_wait();
            }
        }
    }
    fn frame(&mut self, s: &bk_common::Scene, view: &Xf, only: Option<&Op>) -> Result<(), String> {
        let t0 = Instant::now();
        self.prep(s);
        self.surface(s.w, s.h)?;
        let mut surf = self.surf.take().unwrap();
        {
            let cv = surf.2.canvas();
            cv.reset_matrix();
            match only {
                None => {
                    cv.clear(c4(s.bg, 1.0));
                    self.draw(cv, &s.ops, view);
                }
                // The kept picture is the target itself: only the new stroke is drawn on it.
                Some(op) => self.draw(cv, std::slice::from_ref(op), view),
            }
        }
        let t1 = Instant::now();
        self.surf = Some(surf);
        self.finish();
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        Ok(())
    }
    fn read(&mut self, w: u32, h: u32) -> Vec<u8> {
        let info = ImageInfo::new((w as i32, h as i32), ColorType::RGBA8888, AlphaType::Unpremul, ColorSpace::new_srgb());
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut surf = self.surf.take().unwrap();
        match &mut self.be {
            Backend::Graphite { ctx, .. } => {
                assert!(ctx.read_pixels(&mut surf.2, &info, &mut buf, (w * 4) as usize, (0, 0)));
            }
            _ => {
                assert!(surf.2.read_pixels(&info, &mut buf, (w * 4) as usize, (0, 0)));
            }
        }
        self.surf = Some(surf);
        buf
    }
}

impl Engine for Eng {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn info(&self) -> String {
        self.info.clone()
    }
    fn render(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<Pixels, String> {
        self.frame(s, v, None)?;
        let rgba = self.read(s.w, s.h);
        Ok(Pixels { w: s.w, h: s.h, rgba })
    }
    fn render_wait(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<(), String> {
        self.frame(s, v, None)?;
        if matches!(self.be, Backend::Cpu { .. }) {
            std::hint::black_box(&self.surf);
        }
        Ok(())
    }
    fn incr_prepare(&mut self, base: &bk_common::Scene, v: &Xf) -> Result<(), String> {
        self.frame(base, v, None)?;
        let _ = self.split.summary();
        self.incr = true;
        Ok(())
    }
    fn incr_add(&mut self, s: &bk_common::Scene, op: &Op, v: &Xf) -> Result<(), String> {
        if !self.incr {
            return Err("no cache".into());
        }
        self.frame(s, v, Some(op))
    }
    fn render_wait_retained(&mut self, s: &bk_common::Scene, v: &Xf) -> Result<(), String> {
        // The scene is recorded once as a picture; a pan replays it under the new matrix.
        let t0 = Instant::now();
        self.prep(s);
        self.surface(s.w, s.h)?;
        let key = s.ops.as_ptr() as usize;
        if self.pic.as_ref().map(|p| p.0) != Some(key) {
            let mut rec = sk::PictureRecorder::new();
            let cv = rec.begin_recording(sk::Rect::from_xywh(-300.0, -300.0, s.w as f32 + 600.0, s.h as f32 + 600.0), false);
            self.draw(cv, &s.ops, &IDENT);
            self.pic = rec.finish_recording_as_picture(None).map(|p| (key, p));
        }
        let mut surf = self.surf.take().unwrap();
        {
            let cv = surf.2.canvas();
            cv.reset_matrix();
            cv.clear(c4(s.bg, 1.0));
            cv.draw_picture(&self.pic.as_ref().unwrap().1, Some(&mat(v)), None);
        }
        let t1 = Instant::now();
        self.surf = Some(surf);
        self.finish();
        self.split.build.push((t1 - t0).as_secs_f64() * 1000.0);
        self.split.gpu.push(t1.elapsed().as_secs_f64() * 1000.0);
        Ok(())
    }
    fn take_notes(&mut self) -> Vec<String> {
        let mut n = std::mem::take(&mut self.notes);
        n.extend(self.split.summary());
        n
    }
}

fn make_vulkan() -> (Vk, vk::Instance, vk::PhysicalDevice, vk::Device, vk::Queue, u32) {
    let entry = unsafe { ash::Entry::load().expect("vulkan loader") };
    let ver = unsafe { entry.try_enumerate_instance_version() }.ok().flatten().unwrap_or(vk::API_VERSION_1_1);
    let app = vk::ApplicationInfo::default().api_version(ver);
    let instance = unsafe { entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None).expect("instance") };
    let pds = unsafe { instance.enumerate_physical_devices().unwrap() };
    let want = std::env::var("BK_ADAPTER").unwrap_or_else(|_| "NVIDIA".into());
    let mut pick = None;
    for pd in &pds {
        let p = unsafe { instance.get_physical_device_properties(*pd) };
        let name = unsafe { std::ffi::CStr::from_ptr(p.device_name.as_ptr()) }.to_string_lossy().to_string();
        eprintln!("vulkan device: {name}");
        if pick.is_none() && name.contains(&want) {
            pick = Some((*pd, name));
        }
    }
    let (pd, name) = pick.expect("no matching device");
    let qf = unsafe { instance.get_physical_device_queue_family_properties(pd) };
    let fam = qf.iter().position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS)).unwrap() as u32;
    let pr = [1.0f32];
    let qci = [vk::DeviceQueueCreateInfo::default().queue_family_index(fam).queue_priorities(&pr)];
    let device = unsafe { instance.create_device(pd, &vk::DeviceCreateInfo::default().queue_create_infos(&qci), None).expect("device") };
    let queue = unsafe { device.get_device_queue(fam, 0) };
    let (ih, dh) = (instance.handle(), device.handle());
    (Vk { _entry: entry, _instance: instance, _device: device, name }, ih, pd, dh, queue, fam)
}

fn main() {
    let be_name = std::env::var("BK_BACKEND").unwrap_or_else(|_| "cpu".into());
    let (be, vk, name, info) = match be_name.as_str() {
        "cpu" => (Backend::Cpu { f16: false }, None, "skia-cpu".to_string(), "skia-safe 0.158, CPU raster, 8-bit sRGB".to_string()),
        "cpu-f16" => (Backend::Cpu { f16: true }, None, "skia-cpu-f16-linear".to_string(), "skia-safe 0.158, CPU raster, half-float linear light".to_string()),
        other => {
            let (vk, ih, pd, dh, q, fam) = make_vulkan();
            // The entry and instance live in `vk`, which outlives every context (it is dropped last).
            let entry: &'static ash::Entry = unsafe { std::mem::transmute(&vk._entry) };
            let instance: &'static ash::Instance = unsafe { std::mem::transmute(&vk._instance) };
            let resolver = move |of: gpu::vk::GetProcOf| -> *const std::os::raw::c_void {
                unsafe {
                    match of {
                        gpu::vk::GetProcOf::Instance(i, n) => entry.get_instance_proc_addr(vk::Instance::from_raw(i as u64), n).map_or(std::ptr::null(), |f| f as *const _),
                        gpu::vk::GetProcOf::Device(d, n) => instance.get_device_proc_addr(vk::Device::from_raw(d as u64), n).map_or(std::ptr::null(), |f| f as *const _),
                    }
                }
            };
            let backend = unsafe { gpu::vk::BackendContext::new_builder(ih.as_raw() as gpu::vk::Instance, pd.as_raw() as gpu::vk::PhysicalDevice, dh.as_raw() as gpu::vk::Device, (q.as_raw() as gpu::vk::Queue, fam as usize), &resolver, None).build() };
            let label = format!("on {}", vk.name);
            match other {
                "ganesh" | "ganesh-msaa4" | "ganesh-msaa8" => {
                    let msaa = match other {
                        "ganesh-msaa4" => 4,
                        "ganesh-msaa8" => 8,
                        _ => 1,
                    };
                    let ctx = gpu::direct_contexts::make_vulkan(&backend, None).expect("ganesh context");
                    (Backend::Ganesh { ctx, msaa }, Some(vk), format!("skia-{other}"), format!("skia-safe 0.158, Ganesh on Vulkan {label}, {} samples", msaa))
                }
                "graphite" => {
                    let mut ctx = gpu::graphite::vk::context_factory::make_vulkan(&backend, None).expect("graphite context");
                    let rec = ctx.make_recorder(None).expect("recorder");
                    (Backend::Graphite { ctx, rec }, Some(vk), "skia-graphite".to_string(), format!("skia-safe 0.158, Graphite on Vulkan {label}"))
                }
                _ => panic!("unknown BK_BACKEND"),
            }
        }
    };
    harness::run(Box::new(Eng { be, _vk: vk, name, info, images: vec![], notes: vec![], split: Split::default(), incr: false, pic: None, surf: None }));
}
