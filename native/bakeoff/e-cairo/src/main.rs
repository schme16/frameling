//! cairo 1.18 through cairo-rs 0.22: CPU (pixman), 8-bit premultiplied, f64 API.
use bk_common::*;
use cairo::{Context, Extend, Filter, Format, ImageSurface, LineCap, LineJoin, Matrix, Operator};

struct Eng {
    notes: Vec<String>,
    cache: Option<ImageSurface>,
    images: Vec<ImageSurface>,
}

fn m(x: &Xf) -> Matrix {
    Matrix::new(x[0], x[1], x[2], x[3], x[4], x[5])
}

fn op_of(b: Blend) -> Operator {
    match b {
        Blend::SourceOver => Operator::Over,
        Blend::Multiply => Operator::Multiply,
        Blend::Screen => Operator::Screen,
        Blend::Overlay => Operator::Overlay,
        Blend::Darken => Operator::Darken,
        Blend::Lighten => Operator::Lighten,
        Blend::ColorDodge => Operator::ColorDodge,
        Blend::ColorBurn => Operator::ColorBurn,
        Blend::HardLight => Operator::HardLight,
        Blend::SoftLight => Operator::SoftLight,
        Blend::Difference => Operator::Difference,
        Blend::Exclusion => Operator::Exclusion,
        Blend::Hue => Operator::HslHue,
        Blend::Saturation => Operator::HslSaturation,
        Blend::Color => Operator::HslColor,
        Blend::Luminosity => Operator::HslLuminosity,
        Blend::DestinationOut => Operator::DestOut,
        Blend::DestinationIn => Operator::DestIn,
        Blend::SourceAtop => Operator::Atop,
        Blend::DestinationOver => Operator::DestOver,
        Blend::Xor => Operator::Xor,
        Blend::Lighter => Operator::Add,
    }
}

fn path(g: &Context, p: &Path) {
    g.new_path();
    let (mut cx, mut cy) = (0.0, 0.0);
    for s in p.segments() {
        match s {
            Seg::M(x, y) => {
                g.move_to(x, y);
                (cx, cy) = (x, y);
            }
            Seg::L(x, y) => {
                g.line_to(x, y);
                (cx, cy) = (x, y);
            }
            Seg::Q(a, b, x, y) => {
                g.curve_to(cx + 2.0 / 3.0 * (a - cx), cy + 2.0 / 3.0 * (b - cy), x + 2.0 / 3.0 * (a - x), y + 2.0 / 3.0 * (b - y), x, y);
                (cx, cy) = (x, y);
            }
            Seg::C(a, b, c, d, x, y) => {
                g.curve_to(a, b, c, d, x, y);
                (cx, cy) = (x, y);
            }
            Seg::Z => g.close_path(),
        }
    }
}

fn source(g: &Context, p: &Paint, a: f32) {
    match p {
        Paint::Solid { c } => g.set_source_rgba(c[0] as f64, c[1] as f64, c[2] as f64, (c[3] * a) as f64),
        Paint::Linear { p0, p1, stops } => {
            let gr = cairo::LinearGradient::new(p0[0] as f64, p0[1] as f64, p1[0] as f64, p1[1] as f64);
            for s in stops {
                gr.add_color_stop_rgba(s.t as f64, s.c[0] as f64, s.c[1] as f64, s.c[2] as f64, (s.c[3] * a) as f64);
            }
            gr.set_extend(Extend::Pad);
            g.set_source(&gr).unwrap();
        }
        Paint::Radial { c, r, stops } => {
            let gr = cairo::RadialGradient::new(c[0] as f64, c[1] as f64, 0.0, c[0] as f64, c[1] as f64, *r as f64);
            for s in stops {
                gr.add_color_stop_rgba(s.t as f64, s.c[0] as f64, s.c[1] as f64, s.c[2] as f64, (s.c[3] * a) as f64);
            }
            gr.set_extend(Extend::Pad);
            g.set_source(&gr).unwrap();
        }
    }
}

fn rule(g: &Context, r: Rule) {
    g.set_fill_rule(if r == Rule::Evenodd { cairo::FillRule::EvenOdd } else { cairo::FillRule::Winding });
}

impl Eng {
    fn draw(&mut self, g: &Context, ops: &[Op], ctm: &Xf, w: i32, h: i32) {
        for op in ops {
            g.save().unwrap();
            match op {
                Op::Fill { path: p, rule: r, paint, alpha, blend, xf } => {
                    g.set_matrix(m(&mul(ctm, xf)));
                    source(g, paint, *alpha);
                    g.set_operator(op_of(*blend));
                    rule(g, *r);
                    path(g, p);
                    let _ = g.fill();
                }
                Op::Stroke { path: p, width, cap, join, miter, paint, alpha, blend, xf } => {
                    g.set_matrix(m(&mul(ctm, xf)));
                    source(g, paint, *alpha);
                    g.set_operator(op_of(*blend));
                    g.set_line_width(*width as f64);
                    g.set_line_cap(match cap {
                        Cap::Butt => LineCap::Butt,
                        Cap::Round => LineCap::Round,
                        Cap::Square => LineCap::Square,
                    });
                    g.set_line_join(match join {
                        Join::Miter => LineJoin::Miter,
                        Join::Round => LineJoin::Round,
                        Join::Bevel => LineJoin::Bevel,
                    });
                    g.set_miter_limit(*miter as f64);
                    path(g, p);
                    let _ = g.stroke();
                }
                Op::Image { img, xf, smooth, alpha, blend, clip, clip_xf } => {
                    if let Some((cp, r)) = clip {
                        g.set_matrix(m(&mul(ctm, clip_xf)));
                        rule(g, *r);
                        path(g, cp);
                        g.clip();
                    }
                    g.set_matrix(m(&mul(ctm, xf)));
                    let im = &self.images[*img];
                    g.set_source_surface(im, 0.0, 0.0).unwrap();
                    let pat = g.source();
                    pat.set_extend(Extend::Pad);
                    pat.set_filter(if *smooth { Filter::Good } else { Filter::Nearest });
                    g.set_operator(op_of(*blend));
                    g.rectangle(0.0, 0.0, im.width() as f64, im.height() as f64);
                    g.clip();
                    let _ = g.paint_with_alpha(*alpha as f64);
                }
                Op::Group { ops: kids, alpha, blend, clip, xf } => {
                    let c2 = mul(ctm, xf);
                    g.push_group();
                    self.draw(g, kids, &c2, w, h);
                    g.pop_group_to_source().unwrap();
                    if let Some((cp, r)) = clip {
                        g.set_matrix(m(&c2));
                        rule(g, *r);
                        path(g, cp);
                        g.clip();
                    }
                    g.set_matrix(Matrix::identity());
                    g.set_operator(op_of(*blend));
                    let _ = g.paint_with_alpha(*alpha as f64);
                }
            }
            g.restore().unwrap();
        }
    }
    fn prep(&mut self, s: &Scene) {
        self.images = s
            .images
            .iter()
            .map(|i| {
                let mut surf = ImageSurface::create(Format::ARgb32, i.w as i32, i.h as i32).unwrap();
                {
                    let stride = surf.stride() as usize;
                    let mut d = surf.data().unwrap();
                    for y in 0..i.h as usize {
                        for x in 0..i.w as usize {
                            let c = &i.rgba[(y * i.w as usize + x) * 4..][..4];
                            let a = c[3] as u32;
                            let o = &mut d[y * stride + x * 4..][..4];
                            o[0] = ((c[2] as u32 * a + 127) / 255) as u8;
                            o[1] = ((c[1] as u32 * a + 127) / 255) as u8;
                            o[2] = ((c[0] as u32 * a + 127) / 255) as u8;
                            o[3] = c[3];
                        }
                    }
                }
                surf
            })
            .collect();
    }
    fn frame(&mut self, s: &Scene, view: &Xf) -> ImageSurface {
        self.prep(s);
        let surf = ImageSurface::create(Format::ARgb32, s.w as i32, s.h as i32).unwrap();
        {
            let g = Context::new(&surf).unwrap();
            g.set_source_rgba(s.bg[0] as f64, s.bg[1] as f64, s.bg[2] as f64, s.bg[3] as f64);
            g.paint().unwrap();
            self.draw(&g, &s.ops, view, s.w as i32, s.h as i32);
        }
        surf.flush();
        surf
    }
}

impl Engine for Eng {
    fn name(&self) -> String {
        "cairo".into()
    }
    fn info(&self) -> String {
        format!("cairo {} (pixman), CPU, one thread, 8-bit premultiplied", cairo::version_string())
    }
    fn render(&mut self, s: &Scene, v: &Xf) -> Result<Pixels, String> {
        let mut surf = self.frame(s, v);
        let stride = surf.stride() as usize;
        let d = surf.data().unwrap();
        let mut rgba = vec![0u8; (s.w * s.h * 4) as usize];
        for y in 0..s.h as usize {
            for x in 0..s.w as usize {
                let i = y * stride + x * 4;
                let o = (y * s.w as usize + x) * 4;
                rgba[o] = d[i + 2];
                rgba[o + 1] = d[i + 1];
                rgba[o + 2] = d[i];
                rgba[o + 3] = d[i + 3];
            }
        }
        Ok(Pixels { w: s.w, h: s.h, rgba })
    }
    fn render_wait(&mut self, s: &Scene, v: &Xf) -> Result<(), String> {
        let mut surf = self.frame(s, v);
        std::hint::black_box(surf.data().unwrap()[0]);
        Ok(())
    }
    fn incr_prepare(&mut self, base: &Scene, v: &Xf) -> Result<(), String> {
        self.cache = Some(self.frame(base, v));
        Ok(())
    }
    fn incr_add(&mut self, s: &Scene, op: &Op, v: &Xf) -> Result<(), String> {
        let surf = self.cache.take().ok_or("no cache")?;
        {
            let g = Context::new(&surf).unwrap();
            self.draw(&g, std::slice::from_ref(op), v, s.w as i32, s.h as i32);
        }
        surf.flush();
        self.cache = Some(surf);
        Ok(())
    }
    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }
}

fn main() {
    harness::run(Box::new(Eng { notes: vec![], cache: None, images: vec![] }));
}
