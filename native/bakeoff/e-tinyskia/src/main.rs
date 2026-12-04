//! tiny-skia 0.12: CPU, 8-bit premultiplied, a port of a subset of Skia.
use bk_common::*;
use tiny_skia as ts;

struct Eng {
    notes: Vec<String>,
    cache: Option<ts::Pixmap>,
    imgs: Vec<ts::Pixmap>,
    cs: ts::ColorSpace,
    /// Truth mode: draw at `sup` times the size with every transform baked into the path in f64, then average down.
    sup: u32,
}

fn xf(m: &Xf) -> ts::Transform {
    ts::Transform::from_row(m[0] as f32, m[1] as f32, m[2] as f32, m[3] as f32, m[4] as f32, m[5] as f32)
}

fn color(c: Rgba, a: f32) -> ts::Color {
    ts::Color::from_rgba(c[0], c[1], c[2], (c[3] * a).clamp(0.0, 1.0)).unwrap()
}

fn path(p: &Path) -> Option<ts::Path> {
    let mut b = ts::PathBuilder::new();
    for s in p.segments() {
        match s {
            Seg::M(x, y) => b.move_to(x as f32, y as f32),
            Seg::L(x, y) => b.line_to(x as f32, y as f32),
            Seg::Q(a, bb, x, y) => b.quad_to(a as f32, bb as f32, x as f32, y as f32),
            Seg::C(a, bb, c, d, x, y) => b.cubic_to(a as f32, bb as f32, c as f32, d as f32, x as f32, y as f32),
            Seg::Z => b.close(),
        }
    }
    b.finish()
}

fn blend(b: Blend) -> ts::BlendMode {
    use ts::BlendMode as B;
    match b {
        Blend::SourceOver => B::SourceOver,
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
        Blend::DestinationOut => B::DestinationOut,
        Blend::DestinationIn => B::DestinationIn,
        Blend::SourceAtop => B::SourceAtop,
        Blend::DestinationOver => B::DestinationOver,
        Blend::Xor => B::Xor,
        Blend::Lighter => B::Plus,
    }
}

fn shader(p: &Paint, a: f32) -> Option<ts::Shader<'static>> {
    match p {
        Paint::Solid { c } => Some(ts::Shader::SolidColor(color(*c, a))),
        Paint::Linear { p0, p1, stops } => ts::LinearGradient::new(
            ts::Point::from_xy(p0[0], p0[1]),
            ts::Point::from_xy(p1[0], p1[1]),
            stops.iter().map(|s| ts::GradientStop::new(s.t, color(s.c, a))).collect(),
            ts::SpreadMode::Pad,
            ts::Transform::identity(),
        ),
        Paint::Radial { c, r, stops } => ts::RadialGradient::new(
            ts::Point::from_xy(c[0], c[1]),
            0.0,
            ts::Point::from_xy(c[0], c[1]),
            *r,
            stops.iter().map(|s| ts::GradientStop::new(s.t, color(s.c, a))).collect(),
            ts::SpreadMode::Pad,
            ts::Transform::identity(),
        ),
    }
}

fn baked_path(p: &Path, m: &Xf) -> Option<ts::Path> {
    let mut b = ts::PathBuilder::new();
    let t = |x: f64, y: f64| ((m[0] * x + m[2] * y + m[4]) as f32, (m[1] * x + m[3] * y + m[5]) as f32);
    for s in p.segments() {
        match s {
            Seg::M(x, y) => { let a = t(x, y); b.move_to(a.0, a.1) }
            Seg::L(x, y) => { let a = t(x, y); b.line_to(a.0, a.1) }
            Seg::Q(c, d, x, y) => { let (a, e) = (t(c, d), t(x, y)); b.quad_to(a.0, a.1, e.0, e.1) }
            Seg::C(c, d, e, f, x, y) => { let (a, bb, g) = (t(c, d), t(e, f), t(x, y)); b.cubic_to(a.0, a.1, bb.0, bb.1, g.0, g.1) }
            Seg::Z => b.close(),
        }
    }
    b.finish()
}

fn baked_paint(p: &Paint, a: f32, m: &Xf) -> Option<ts::Shader<'static>> {
    let t = |x: f32, y: f32| ts::Point::from_xy((m[0] * x as f64 + m[2] * y as f64 + m[4]) as f32, (m[1] * x as f64 + m[3] * y as f64 + m[5]) as f32);
    let k = (m[0] * m[3] - m[1] * m[2]).abs().sqrt() as f32;
    match p {
        Paint::Solid { .. } => shader(p, a),
        Paint::Linear { p0, p1, stops } => ts::LinearGradient::new(t(p0[0], p0[1]), t(p1[0], p1[1]), stops.iter().map(|s| ts::GradientStop::new(s.t, color(s.c, a))).collect(), ts::SpreadMode::Pad, ts::Transform::identity()),
        Paint::Radial { c, r, stops } => ts::RadialGradient::new(t(c[0], c[1]), 0.0, t(c[0], c[1]), r * k, stops.iter().map(|s| ts::GradientStop::new(s.t, color(s.c, a))).collect(), ts::SpreadMode::Pad, ts::Transform::identity()),
    }
}

fn mask_for(w: u32, h: u32, p: &Path, rule: Rule, m: &Xf, bake: bool) -> Option<ts::Mask> {
    let tp = if bake { baked_path(p, m)? } else { path(p)? };
    let m = if bake { &IDENT } else { m };
    let mut mask = ts::Mask::new(w, h)?;
    mask.fill_path(&tp, if rule == Rule::Evenodd { ts::FillRule::EvenOdd } else { ts::FillRule::Winding }, true, xf(m));
    Some(mask)
}

impl Eng {
    fn draw(&mut self, pm: &mut ts::Pixmap, ops: &[Op], ctm: &Xf) {
        let (w, h) = (pm.width(), pm.height());
        for op in ops {
            match op {
                Op::Fill { path: p, rule, paint, alpha, blend: b, xf: x } => {
                    let m = mul(ctm, x);
                    let bake = self.sup > 1;
                    let (Some(tp), Some(sh)) = (if bake { baked_path(p, &m) } else { path(p) }, if bake { baked_paint(paint, *alpha, &m) } else { shader(paint, *alpha) }) else { continue };
                    let pt = ts::Paint { shader: sh, blend_mode: blend(*b), anti_alias: true, colorspace: self.cs, force_hq_pipeline: false };
                    pm.fill_path(&tp, &pt, if *rule == Rule::Evenodd { ts::FillRule::EvenOdd } else { ts::FillRule::Winding }, if bake { ts::Transform::identity() } else { xf(&m) }, None);
                }
                Op::Stroke { path: p, width, cap, join, miter, paint, alpha, blend: b, xf: x } => {
                    let m = mul(ctm, x);
                    let bake = self.sup > 1;
                    let (Some(tp), Some(sh)) = (if bake { baked_path(p, &m) } else { path(p) }, if bake { baked_paint(paint, *alpha, &m) } else { shader(paint, *alpha) }) else { continue };
                    let pt = ts::Paint { shader: sh, blend_mode: blend(*b), anti_alias: true, colorspace: self.cs, force_hq_pipeline: false };
                    let k = (m[0] * m[3] - m[1] * m[2]).abs().sqrt() as f32;
                    let st = ts::Stroke {
                        width: if bake { *width * k } else { *width },
                        miter_limit: *miter,
                        line_cap: match cap {
                            Cap::Butt => ts::LineCap::Butt,
                            Cap::Round => ts::LineCap::Round,
                            Cap::Square => ts::LineCap::Square,
                        },
                        line_join: match join {
                            Join::Miter => ts::LineJoin::Miter,
                            Join::Round => ts::LineJoin::Round,
                            Join::Bevel => ts::LineJoin::Bevel,
                        },
                        dash: None,
                    };
                    pm.stroke_path(&tp, &pt, &st, if bake { ts::Transform::identity() } else { xf(&m) }, None);
                }
                Op::Image { img, xf: x, smooth, alpha, blend: b, clip, clip_xf } => {
                    let im = &self.imgs[*img];
                    let mask = clip.as_ref().and_then(|(cp, r)| mask_for(w, h, cp, *r, &mul(ctm, clip_xf), self.sup > 1));
                    if clip.is_some() && mask.is_none() {
                        continue;
                    }
                    let pat = ts::Pattern::new(im.as_ref(), ts::SpreadMode::Pad, if *smooth { ts::FilterQuality::Bilinear } else { ts::FilterQuality::Nearest }, *alpha, ts::Transform::identity());
                    let pt = ts::Paint { shader: pat, blend_mode: blend(*b), anti_alias: true, colorspace: self.cs, force_hq_pipeline: false };
                    let rect = ts::Rect::from_xywh(0.0, 0.0, im.width() as f32, im.height() as f32).unwrap();
                    pm.fill_rect(rect, &pt, xf(&mul(ctm, x)), mask.as_ref());
                }
                Op::Group { ops: kids, alpha, blend: b, clip, xf: x } => {
                    let c2 = mul(ctm, x);
                    let Some(mut layer) = ts::Pixmap::new(w, h) else { continue };
                    self.draw(&mut layer, kids, &c2);
                    let mask = clip.as_ref().and_then(|(cp, r)| mask_for(w, h, cp, *r, &c2, self.sup > 1));
                    let pp = ts::PixmapPaint { opacity: *alpha, blend_mode: blend(*b), quality: ts::FilterQuality::Nearest };
                    pm.draw_pixmap(0, 0, layer.as_ref(), &pp, ts::Transform::identity(), mask.as_ref());
                }
            }
        }
    }
    fn prep(&mut self, s: &Scene) {
        self.imgs = s
            .images
            .iter()
            .map(|i| {
                let mut pm = ts::Pixmap::new(i.w, i.h).unwrap();
                for (d, c) in pm.pixels_mut().iter_mut().zip(i.rgba.chunks_exact(4)) {
                    *d = ts::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
                }
                pm
            })
            .collect();
    }
    fn frame(&mut self, s: &Scene, view: &Xf) -> ts::Pixmap {
        self.prep(s);
        let k = self.sup.max(1);
        let mut pm = ts::Pixmap::new(s.w * k, s.h * k).unwrap();
        pm.fill(color(s.bg, 1.0));
        let base = mul(&scale(k as f64, k as f64), view);
        self.draw(&mut pm, &s.ops, &base);
        if k == 1 {
            return pm;
        }
        // Average each k by k block: the exact coverage the single-sample pictures are trying to reach.
        let mut out = ts::Pixmap::new(s.w, s.h).unwrap();
        let src = pm.data();
        let dst = out.data_mut();
        for y in 0..s.h as usize {
            for x in 0..s.w as usize {
                let mut acc = [0u32; 4];
                for j in 0..k as usize {
                    for i in 0..k as usize {
                        let o = ((y * k as usize + j) * (s.w * k) as usize + x * k as usize + i) * 4;
                        for c in 0..4 {
                            acc[c] += src[o + c] as u32;
                        }
                    }
                }
                for c in 0..4 {
                    dst[(y * s.w as usize + x) * 4 + c] = ((acc[c] + (k * k / 2)) / (k * k)) as u8;
                }
            }
        }
        out
    }
}

impl Engine for Eng {
    fn name(&self) -> String {
        if self.sup > 1 { "truth-8x".into() } else if self.cs == ts::ColorSpace::Linear { "tiny-skia".into() } else { "tiny-skia-linearlight".into() }
    }
    fn info(&self) -> String {
        "tiny-skia 0.12, CPU, one thread, 8-bit premultiplied".into()
    }
    fn render(&mut self, s: &Scene, v: &Xf) -> Result<Pixels, String> {
        let pm = self.frame(s, v);
        Ok(Pixels { w: s.w, h: s.h, rgba: pm.data().to_vec() })
    }
    fn render_wait(&mut self, s: &Scene, v: &Xf) -> Result<(), String> {
        let pm = self.frame(s, v);
        std::hint::black_box(pm.data()[0]);
        Ok(())
    }
    fn incr_prepare(&mut self, base: &Scene, v: &Xf) -> Result<(), String> {
        self.cache = Some(self.frame(base, v));
        Ok(())
    }
    fn incr_add(&mut self, _s: &Scene, op: &Op, v: &Xf) -> Result<(), String> {
        let mut pm = self.cache.take().ok_or("no cache")?;
        self.draw(&mut pm, std::slice::from_ref(op), v);
        self.cache = Some(pm);
        Ok(())
    }
    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }
}

fn main() {
    let cs = if std::env::var("BK_LINEAR").is_ok() { ts::ColorSpace::FullSRGBGamma } else { ts::ColorSpace::Linear };
    harness::run(Box::new(Eng { notes: vec![], cache: None, imgs: vec![], cs, sup: std::env::var("BK_SUPER").ok().and_then(|v| v.parse().ok()).unwrap_or(1) }));
}
