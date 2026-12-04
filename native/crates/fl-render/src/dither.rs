//! Dithered gradients. A long, smooth ramp rounded to 8 bits shows steps (banding), and neither Vello nor vello_cpu dithers.
//! Today's Canvas2D does (Skia), so a gradient that looks smooth there must look smooth here.
//!
//! The fix has to happen before the rounding, so the ramp is worked out here, pixel by pixel in f32, with a fine noise added
//! before the round to a whole level (the average stays exact, the steps turn into grain a level wide), and laid on as a picture
//! painted through the fill's own path (anti-aliased edges and all). Both back ends draw the same picture, so a gradient also no
//! longer depends on the card's ramp lookup. Only gradients the scene builder makes are done (linear, plain radial and sweep,
//! padded, unpremultiplied colours in sRGB); anything else keeps the engine's own.
//!
//! The noise is interleaved gradient noise (Jimenez), a cheap, nearly blue pattern that sits still from frame to frame, keyed on
//! the pixel's place in the view so two gradients side by side share one pattern.

use std::sync::Arc;

use kurbo::{Affine, Point};
use vello::peniko::color::Srgb;
use vello::peniko::{Extend, Gradient, GradientKind, InterpolationAlphaSpace};

use crate::cache::{Fresh, Hasher, Reader};
use crate::scene::{Op, Paint, Picture, Scene};

/// Turns every gradient fill in the scene into a dithered picture fill (where it can).
pub fn dither_gradients(scene: &mut Scene, cache: &Reader, fresh: &mut Fresh) {
    let (w, h) = (scene.width as i32, scene.height as i32);
    for op in &mut scene.ops {
        let Op::Fill { path, paint, .. } = op else { continue };
        let Paint::Gradient { gradient, transform } = paint else { continue };
        let bb = path.control_box();
        let x0 = (bb.x0.floor() as i32 - 1).clamp(0, w);
        let y0 = (bb.y0.floor() as i32 - 1).clamp(0, h);
        let x1 = (bb.x1.ceil() as i32 + 1).clamp(0, w);
        let y1 = (bb.y1.ceil() as i32 + 1).clamp(0, h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let (pw, ph) = ((x1 - x0) as u32, (y1 - y0) as u32);
        // The picture is worked out from the gradient, where it is and how big it is: the same again is the same picture.
        let mut h = Hasher::default();
        h.str(&format!("{gradient:?} {transform:?}"));
        for n in [x0, y0, pw as i32, ph as i32] {
            h.u64(n as u64);
        }
        let key = h.key();
        let pic = match cache.picture(key).or_else(|| fresh.find_picture(key)) {
            Some(p) => p,
            None => {
                let Some(ramp) = Ramp::new(gradient, *transform) else { continue };
                let p = Arc::new(Picture::new(x0, y0, pw, ph, ramp.picture(x0, y0, pw, ph)));
                fresh.picture(key, p.clone());
                p
            }
        };
        *paint = Paint::Picture(pic);
    }
}

enum Shape2 {
    Linear { start: Point, dir: (f64, f64), inv_len2: f64 },
    Radial { centre: Point, r0: f64, inv_dr: f64 },
    Sweep { centre: Point, start: f64, inv_delta: f64 },
}

/// A gradient ready to be evaluated at points of the view.
pub struct Ramp {
    shape: Shape2,
    /// View space to gradient space.
    inverse: Affine,
    /// Offset and straight sRGB colour with alpha, by offset.
    stops: Vec<(f32, [f32; 4])>,
}

impl Ramp {
    /// None when the gradient is not one this does (see the module notes).
    pub fn new(g: &Gradient, to_view: Option<Affine>) -> Option<Ramp> {
        if g.extend != Extend::Pad || g.interpolation_alpha_space != InterpolationAlphaSpace::Unpremultiplied || g.stops.is_empty() {
            return None;
        }
        let shape = match g.kind {
            GradientKind::Linear(l) => {
                let d = (l.end.x - l.start.x, l.end.y - l.start.y);
                let len2 = d.0 * d.0 + d.1 * d.1;
                if len2 <= 1e-12 {
                    return None;
                }
                Shape2::Linear { start: l.start, dir: d, inv_len2: 1.0 / len2 }
            }
            GradientKind::Radial(r) => {
                let dr = (r.end_radius - r.start_radius) as f64;
                if r.start_center != r.end_center || dr.abs() <= 1e-9 {
                    return None;
                }
                Shape2::Radial { centre: r.end_center, r0: r.start_radius as f64, inv_dr: 1.0 / dr }
            }
            GradientKind::Sweep(s) => {
                let delta = (s.end_angle - s.start_angle) as f64;
                if delta.abs() <= 1e-9 {
                    return None;
                }
                Shape2::Sweep { centre: s.center, start: s.start_angle as f64, inv_delta: 1.0 / delta }
            }
        };
        let inverse = match to_view {
            Some(t) if t.determinant().abs() > 1e-18 => t.inverse(),
            Some(_) => return None,
            None => Affine::IDENTITY,
        };
        let stops = g
            .stops
            .iter()
            .map(|s| {
                let c = s.color.to_alpha_color::<Srgb>();
                (s.offset, c.components)
            })
            .collect();
        Some(Ramp { shape, inverse, stops })
    }

    /// Where along the ramp (before clamping) a point of the view is.
    fn t_at(&self, x: f64, y: f64) -> f64 {
        let p = self.inverse * Point::new(x, y);
        match &self.shape {
            Shape2::Linear { start, dir, inv_len2 } => ((p.x - start.x) * dir.0 + (p.y - start.y) * dir.1) * inv_len2,
            Shape2::Radial { centre, r0, inv_dr } => ((p.x - centre.x).hypot(p.y - centre.y) - r0) * inv_dr,
            Shape2::Sweep { centre, start, inv_delta } => {
                // The angle from the x axis towards +y (down the picture), 0 to a full turn.
                let a = (p.y - centre.y).atan2(p.x - centre.x).rem_euclid(std::f64::consts::TAU);
                (a - start) * inv_delta
            }
        }
    }

    /// The colour at `t` (clamped to the ends), straight RGBA 0 to 1.
    pub fn colour(&self, t: f64) -> [f32; 4] {
        let t = t.clamp(0.0, 1.0) as f32;
        let n = self.stops.iter().take_while(|s| s.0 <= t).count();
        if n == 0 {
            return self.stops[0].1;
        }
        if n == self.stops.len() {
            return self.stops[n - 1].1;
        }
        let (o0, c0) = self.stops[n - 1];
        let (o1, c1) = self.stops[n];
        let u = if o1 > o0 { (t - o0) / (o1 - o0) } else { 1.0 };
        [c0[0] + (c1[0] - c0[0]) * u, c0[1] + (c1[1] - c0[1]) * u, c0[2] + (c1[2] - c0[2]) * u, c0[3] + (c1[3] - c0[3]) * u]
    }

    /// The ramp over a rectangle of the view, dithered: straight RGBA8. Big pictures are split over the machine's threads.
    pub fn picture(&self, x0: i32, y0: i32, w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![0u8; w as usize * h as usize * 4];
        let rows = |first: u32, chunk: &mut [u8]| {
            for (j, row) in chunk.chunks_exact_mut(w as usize * 4).enumerate() {
                let y = y0 + (first as usize + j) as i32;
                for (i, px) in row.chunks_exact_mut(4).enumerate() {
                    let x = x0 + i as i32;
                    let c = self.colour(self.t_at(x as f64 + 0.5, y as f64 + 0.5));
                    let n = noise(x, y);
                    let na = (n + 0.5).fract();
                    px[0] = level(c[0], n);
                    px[1] = level(c[1], n);
                    px[2] = level(c[2], n);
                    px[3] = level(c[3], na);
                }
            }
        };
        let threads = if (w as usize * h as usize) < 65_536 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(16) };
        if threads <= 1 {
            rows(0, &mut out);
        } else {
            let per = (h as usize).div_ceil(threads);
            std::thread::scope(|s| {
                for (k, chunk) in out.chunks_mut(per * w as usize * 4).enumerate() {
                    let rows = &rows;
                    s.spawn(move || rows((k * per) as u32, chunk));
                }
            });
        }
        out
    }
}

/// Interleaved gradient noise at a pixel, 0 up to 1.
pub fn noise(x: i32, y: i32) -> f32 {
    let f = (0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract();
    (52.982_92 * f.abs()).fract()
}

/// A 0 to 1 channel as a whole level: rounded down after the noise (0 up to 1) is added, so the average over a patch is the true
/// value. The small nudge keeps a value that is exactly a level (a stop's own colour) from falling to the level under it.
fn level(v: f32, n: f32) -> u8 {
    (v * 255.0 + n + 1e-4).floor().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello::peniko::color::AlphaColor;
    use vello::peniko::{ColorStop, ColorStops};

    fn grey(a: f32, b: f32) -> Gradient {
        let stops: Vec<ColorStop> = vec![
            ColorStop::from((0.0, AlphaColor::<Srgb>::new([a, a, a, 1.0]))),
            ColorStop::from((1.0, AlphaColor::<Srgb>::new([b, b, b, 1.0]))),
        ];
        let g = Gradient::new_linear(Point::new(0.0, 0.0), Point::new(512.0, 0.0)).with_stops(ColorStops::from(stops.as_slice())).with_extend(Extend::Pad);
        Gradient { interpolation_alpha_space: InterpolationAlphaSpace::Unpremultiplied, ..g }
    }

    #[test]
    fn a_shallow_ramp_has_no_flat_steps_and_keeps_its_average() {
        // 0.40 to 0.42 over 512 pixels is five levels of 255: plain rounding gives five wide steps of a hundred pixels.
        let ramp = Ramp::new(&grey(0.40, 0.42), None).unwrap();
        let pic = ramp.picture(0, 0, 512, 4);
        // Every 32 pixel block's mean is the true ramp value to a tenth of a level, which plain rounding is not.
        for blk in 0..16 {
            let mut sum = 0.0;
            let mut n = 0.0;
            for y in 0..4 {
                for x in blk * 32..blk * 32 + 32 {
                    sum += pic[(y * 512 + x) * 4] as f64;
                    n += 1.0;
                }
            }
            let mid = blk as f64 * 32.0 + 16.0;
            let want = (0.40 + 0.02 * mid / 512.0) * 255.0;
            assert!((sum / n - want).abs() < 0.2, "block {blk}: {} vs {want}", sum / n);
        }
        // And the ends are exact.
        assert_eq!(pic[0], 102);
    }

    #[test]
    fn a_stops_own_colour_is_not_nudged_off() {
        let ramp = Ramp::new(&grey(128.0 / 255.0, 128.0 / 255.0), None).unwrap();
        assert!(ramp.picture(0, 0, 64, 4).chunks_exact(4).all(|p| p[0] == 128 && p[3] == 255));
    }
}
