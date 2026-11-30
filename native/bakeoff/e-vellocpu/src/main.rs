//! vello_cpu 0.4: CPU, SIMD, multithreaded; 8-bit fast pipeline or an f32 quality pipeline.
use bk_common::*;
use std::sync::Arc;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Affine, BezPath, Cap as KCap, Join as KJoin, Rect, Stroke};
use vello_cpu::peniko::{self, BlendMode, Compose, Extend, Fill, Gradient, ImageQuality, ImageSampler, Mix};
use vello_cpu::{Image, ImageSource, Pixmap, RasterizerSettings, RenderContext, RenderMode, RenderSettings, Resources};

struct Eng {
    notes: Vec<String>,
    threads: u16,
    quality: bool,
    resources: Resources,
    images: Vec<Arc<Pixmap>>,
    cache: Option<Pixmap>,
    ctx: Option<RenderContext>,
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

fn set_paint(ctx: &mut RenderContext, p: &Paint, a: f32) {
    match p {
        Paint::Solid { c } => ctx.set_paint(col(*c, a)),
        Paint::Linear { p0, p1, stops: st } => {
            let g = Gradient {
                kind: peniko::LinearGradientPosition { start: (p0[0] as f64, p0[1] as f64).into(), end: (p1[0] as f64, p1[1] as f64).into() }.into(),
                stops: stops(st, a),
                extend: Extend::Pad,
                interpolation_alpha_space: peniko::InterpolationAlphaSpace::Unpremultiplied,
                ..Default::default()
            };
            ctx.set_paint(g);
        }
        Paint::Radial { c, r, stops: st } => {
            let g = Gradient {
                kind: peniko::RadialGradientPosition { start_center: (c[0] as f64, c[1] as f64).into(), start_radius: 0.0, end_center: (c[0] as f64, c[1] as f64).into(), end_radius: *r }.into(),
                stops: stops(st, a),
                extend: Extend::Pad,
                interpolation_alpha_space: peniko::InterpolationAlphaSpace::Unpremultiplied,
                ..Default::default()
            };
            ctx.set_paint(g);
        }
    }
}

impl Eng {
    fn draw(&mut self, ctx: &mut RenderContext, ops: &[Op], ctm: &Xf) {
        for op in ops {
            match op {
                Op::Fill { path, rule, paint, alpha, blend: b, xf } => {
                    ctx.set_transform(affine(&mul(ctm, xf)));
                    set_paint(ctx, paint, *alpha);
                    ctx.set_blend_mode(blend(*b));
                    ctx.set_fill_rule(if *rule == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero });
                    ctx.fill_path(&bez(path));
                }
                Op::Stroke { path, width, cap, join, miter, paint, alpha, blend: b, xf } => {
                    ctx.set_transform(affine(&mul(ctm, xf)));
                    set_paint(ctx, paint, *alpha);
                    ctx.set_blend_mode(blend(*b));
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
                    ctx.set_stroke(st);
                    ctx.stroke_path(&bez(path));
                }
                Op::Image { img, xf, smooth, alpha, blend: b, clip, clip_xf } => {
                    if let Some((cp, r)) = clip {
                        ctx.set_transform(affine(&mul(ctm, clip_xf)));
                        ctx.set_fill_rule(if *r == Rule::Evenodd { Fill::EvenOdd } else { Fill::NonZero });
                        ctx.push_clip_path(&bez(cp));
                    }
                    let im = &self.images[*img];
                    ctx.set_transform(affine(&mul(ctm, xf)));
                    ctx.set_paint(Image {
                        image: ImageSource::Pixmap(im.clone()),
                        sampler: ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality: if *smooth { ImageQuality::Medium } else { ImageQuality::Low }, alpha: *alpha },
                    });
                    ctx.set_blend_mode(blend(*b));
                    ctx.fill_rect(&Rect::new(0.0, 0.0, im.width() as f64, im.height() as f64));
                    if clip.is_some() {
                        ctx.pop_clip();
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
    fn prep(&mut self, s: &Scene) {
        self.images = s
            .images
            .iter()
            .map(|i| {
                let mut pm = Pixmap::new(i.w as u16, i.h as u16);
                let d = pm.data_as_u8_slice_mut();
                for (o, c) in d.chunks_exact_mut(4).zip(i.rgba.chunks_exact(4)) {
                    let a = c[3] as u32;
                    o[0] = ((c[0] as u32 * a + 127) / 255) as u8;
                    o[1] = ((c[1] as u32 * a + 127) / 255) as u8;
                    o[2] = ((c[2] as u32 * a + 127) / 255) as u8;
                    o[3] = c[3];
                }
                Arc::new(pm)
            })
            .collect();
    }
    fn settings(&self) -> RasterizerSettings {
        RasterizerSettings { render_mode: if self.quality { RenderMode::OptimizeQuality } else { RenderMode::OptimizeSpeed }, ..Default::default() }
    }
    fn frame(&mut self, s: &Scene, view: &Xf) -> Pixmap {
        self.prep(s);
        let mut ctx = self.ctx.take().filter(|c| c.width() as u32 == s.w && c.height() as u32 == s.h).unwrap_or_else(|| {
            let st = RenderSettings { num_threads: self.threads, ..Default::default() };
            RenderContext::new_with(s.w as u16, s.h as u16, st)
        });
        ctx.reset();
        ctx.set_transform(Affine::IDENTITY);
        ctx.set_blend_mode(blend(Blend::SourceOver));
        set_paint(&mut ctx, &Paint::Solid { c: s.bg }, 1.0);
        ctx.fill_rect(&Rect::new(0.0, 0.0, s.w as f64, s.h as f64));
        self.draw(&mut ctx, &s.ops, view);
        ctx.flush();
        let mut pm = Pixmap::new(s.w as u16, s.h as u16);
        let st = self.settings();
        ctx.render_with(&mut pm, &mut self.resources, st);
        self.ctx = Some(ctx);
        pm
    }
}

impl Engine for Eng {
    fn name(&self) -> String {
        let mut n = "vello_cpu".to_string();
        if self.threads == 0 {
            n += "-1t";
        }
        if self.quality {
            n += "-f32";
        }
        n
    }
    fn info(&self) -> String {
        format!("vello_cpu 0.4, CPU, {} worker threads, {} pipeline", self.threads, if self.quality { "f32 (OptimizeQuality)" } else { "8-bit (OptimizeSpeed)" })
    }
    fn render(&mut self, s: &Scene, v: &Xf) -> Result<Pixels, String> {
        let pm = self.frame(s, v);
        Ok(Pixels { w: s.w, h: s.h, rgba: pm.data_as_u8_slice().to_vec() })
    }
    fn render_wait(&mut self, s: &Scene, v: &Xf) -> Result<(), String> {
        let pm = self.frame(s, v);
        std::hint::black_box(pm.data_as_u8_slice()[0]);
        Ok(())
    }
    fn incr_prepare(&mut self, base: &Scene, v: &Xf) -> Result<(), String> {
        self.cache = Some(self.frame(base, v));
        Ok(())
    }
    fn incr_add(&mut self, s: &Scene, op: &Op, v: &Xf) -> Result<(), String> {
        // One new stroke composited over the kept picture (TargetInit::SrcOver), not a redraw of everything.
        let mut pm = self.cache.take().ok_or("no cache")?;
        let mut ctx = self.ctx.take().unwrap_or_else(|| RenderContext::new_with(s.w as u16, s.h as u16, RenderSettings { num_threads: self.threads, ..Default::default() }));
        ctx.reset();
        self.draw(&mut ctx, std::slice::from_ref(op), v);
        ctx.flush();
        let st = RasterizerSettings { target_init: vello_cpu::TargetInit::SrcOver, ..self.settings() };
        ctx.render_with(&mut pm, &mut self.resources, st);
        std::hint::black_box(pm.data_as_u8_slice()[0]);
        self.ctx = Some(ctx);
        self.cache = Some(pm);
        Ok(())
    }
    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }
}

fn main() {
    let threads = std::env::var("BK_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(8u16);
    let quality = std::env::var("BK_F32").is_ok();
    harness::run(Box::new(Eng { notes: vec![], threads, quality, resources: Resources::new(), images: vec![], cache: None, ctx: None }));
}
