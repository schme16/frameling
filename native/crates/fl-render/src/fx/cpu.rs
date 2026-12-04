//! Effects on the CPU: a chain run on straight 8-bit pictures (what tests and exports draw with). Plain maths on premultiplied
//! floats, `kernels.ts` and `apply.ts` in Rust, and the reference the shaders in `fx.wgsl` repeat.
//!
//! A pixel at (x, y) is sampled at its centre (x + 0.5, y + 0.5). Blur, shadow and glow read nothing past the picture's edge (it is
//! see-through there, as the canvas filter has it); wave, fringe and motion blur read the edge pixel again, so a drawing that
//! fills the stage stays filled when it is bent or smeared. Only the part of the picture that can change is worked on.

use rayon::prelude::*;

use super::{reach, Chain, KernelKind, KernelParams, Step};

/// Sigmas below this are not worth blurring.
pub const MIN_SIGMA: f32 = 0.05;
/// The widest sigma blurred at full size: a wider one is blurred on a picture halved until it fits (`blur_levels`).
pub const DIRECT_SIGMA: f32 = 6.0;

/// A picture of premultiplied floats, four to a pixel. It is `w` x `h`, but it may keep only the part of it that has any ink: `px`
/// holds the rectangle of `sw` pixels across that starts at (`sx`, `sy`), and every pixel outside it is see-through. A picture
/// made whole (`new`, `from_straight`) has `px` for all of it, as it always did.
#[derive(Clone, Debug)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
    pub sx: usize,
    pub sy: usize,
    pub sw: usize,
}

/// What a pixel outside the kept part reads as.
static CLEAR: [f32; 4] = [0.0; 4];

impl Img {
    pub fn new(w: usize, h: usize) -> Img {
        Img { w, h, px: vec![0.0; w * h * 4], sx: 0, sy: 0, sw: w }
    }

    /// A see-through picture of `w` x `h` that keeps room only for the rectangle `win` (x0, y0, x1, y1, end exclusive, cut to the picture).
    pub fn windowed(w: usize, h: usize, win: (usize, usize, usize, usize)) -> Img {
        let (x1, y1) = (win.2.min(w), win.3.min(h));
        if win.0 >= x1 || win.1 >= y1 {
            return Img { w, h, px: Vec::new(), sx: 0, sy: 0, sw: 0 };
        }
        Img { w, h, px: vec![0.0; (x1 - win.0) * (y1 - win.1) * 4], sx: win.0, sy: win.1, sw: x1 - win.0 }
    }

    /// How many rows of the picture are kept.
    pub fn sh(&self) -> usize {
        if self.sw == 0 {
            0
        } else {
            self.px.len() / (self.sw * 4)
        }
    }

    /// Straight RGBA8 to premultiplied floats (`toPremult`).
    pub fn from_straight(rgba: &[u8], w: usize, h: usize) -> Img {
        let mut px = vec![0.0f32; w * h * 4];
        px.par_chunks_mut(4).zip(rgba.par_chunks(4)).for_each(|(o, i)| {
            let a = i[3] as f32 / 255.0;
            o[0] = i[0] as f32 / 255.0 * a;
            o[1] = i[1] as f32 / 255.0 * a;
            o[2] = i[2] as f32 / 255.0 * a;
            o[3] = a;
        });
        Img { w, h, px, sx: 0, sy: 0, sw: w }
    }

    /// [`Img::from_straight`] keeping only the rectangle that has any ink (every other pixel converts to see-through anyway).
    pub fn from_straight_windowed(rgba: &[u8], w: usize, h: usize) -> Img {
        let rows: Vec<(usize, usize, usize)> = (0..h)
            .into_par_iter()
            .filter_map(|y| {
                let row = &rgba[y * w * 4..(y + 1) * w * 4];
                let first = row.chunks_exact(4).position(|p| p[3] > 0)?;
                let last = row.chunks_exact(4).rposition(|p| p[3] > 0)?;
                Some((y, first, last))
            })
            .collect();
        let (Some(y0), Some(y1), Some(x0), Some(x1)) = (rows.iter().map(|r| r.0).min(), rows.iter().map(|r| r.0).max(), rows.iter().map(|r| r.1).min(), rows.iter().map(|r| r.2).max()) else {
            return Img::windowed(w, h, (0, 0, 0, 0));
        };
        let mut out = Img::windowed(w, h, (x0, y0, x1 + 1, y1 + 1));
        let sw = out.sw;
        out.px.par_chunks_mut(sw * 4).enumerate().for_each(|(yi, row)| {
            let src = &rgba[((y0 + yi) * w + x0) * 4..];
            for (o, i) in row.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let a = i[3] as f32 / 255.0;
                o[0] = i[0] as f32 / 255.0 * a;
                o[1] = i[1] as f32 / 255.0 * a;
                o[2] = i[2] as f32 / 255.0 * a;
                o[3] = a;
            }
        });
        out
    }

    /// Back to straight RGBA8 (`fromPremult`).
    pub fn to_straight(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.w * self.h * 4];
        if self.sw == 0 {
            return out;
        }
        let (sx, sy, sw, sh) = (self.sx, self.sy, self.sw, self.sh());
        out.par_chunks_mut(self.w * 4).enumerate().for_each(|(y, orow)| {
            if y < sy || y >= sy + sh {
                return;
            }
            let row = &self.px[(y - sy) * sw * 4..(y - sy + 1) * sw * 4];
            for (o, f) in orow[sx * 4..(sx + sw) * 4].chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                let a = f[3];
                if a <= 0.0 {
                    continue;
                }
                for c in 0..3 {
                    o[c] = ((f[c] / a).min(1.0) * 255.0 + 0.5).floor() as u8;
                }
                o[3] = (a.min(1.0) * 255.0 + 0.5).floor() as u8;
            }
        });
        out
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> &[f32] {
        if x < self.sx || y < self.sy || x >= self.sx + self.sw || y >= self.sy + self.sh() {
            return &CLEAR;
        }
        let o = ((y - self.sy) * self.sw + (x - self.sx)) * 4;
        &self.px[o..o + 4]
    }

    /// The rectangle (x0, y0, x1, y1, end exclusive) with any alpha, or None for an empty picture.
    pub fn ink(&self) -> Option<(usize, usize, usize, usize)> {
        if self.sw == 0 {
            return None;
        }
        let (sx, sy) = (self.sx, self.sy);
        let rows: Vec<(usize, usize, usize)> = self
            .px
            .par_chunks(self.sw * 4)
            .enumerate()
            .filter_map(|(yi, row)| {
                let first = row.chunks_exact(4).position(|p| p[3] > 0.0)?;
                let last = row.chunks_exact(4).rposition(|p| p[3] > 0.0)?;
                Some((sy + yi, sx + first, sx + last))
            })
            .collect();
        if rows.is_empty() {
            return None;
        }
        let y0 = rows.iter().map(|r| r.0).min()?;
        let y1 = rows.iter().map(|r| r.0).max()?;
        let x0 = rows.iter().map(|r| r.1).min()?;
        let x1 = rows.iter().map(|r| r.2).max()?;
        Some((x0, y0, x1 + 1, y1 + 1))
    }

    /// A copy of a rectangle, as a picture of its own (see-through where this one keeps nothing).
    fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Img {
        let (w, h) = (x1 - x0, y1 - y0);
        let mut out = Img::new(w, h);
        let (kx0, kx1) = (x0.max(self.sx), x1.min(self.sx + self.sw));
        if kx0 >= kx1 {
            return out;
        }
        for y in y0.max(self.sy)..y1.min(self.sy + self.sh()) {
            let from = ((y - self.sy) * self.sw + (kx0 - self.sx)) * 4;
            let to = ((y - y0) * w + (kx0 - x0)) * 4;
            out.px[to..to + (kx1 - kx0) * 4].copy_from_slice(&self.px[from..from + (kx1 - kx0) * 4]);
        }
        out
    }

    /// Lays `part` over the rectangle at (x0, y0), replacing what was there (what falls outside the kept part is left out).
    fn paste(&mut self, part: &Img, x0: usize, y0: usize) {
        let (kx0, kx1) = (x0.max(self.sx), (x0 + part.w).min(self.sx + self.sw));
        if kx0 >= kx1 {
            return;
        }
        for y in y0.max(self.sy)..(y0 + part.h).min(self.sy + self.sh()) {
            let to = ((y - self.sy) * self.sw + (kx0 - self.sx)) * 4;
            let from = ((y - y0) * part.w + (kx0 - x0)) * 4;
            self.px[to..to + (kx1 - kx0) * 4].copy_from_slice(&part.px[from..from + (kx1 - kx0) * 4]);
        }
    }
}

/// Runs a chain on a straight RGBA8 picture of `w` x `h`.
pub fn apply(chain: &Chain, rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut img = Img::from_straight_windowed(rgba, w, h);
    for st in &chain.steps {
        img = run_step(st, &img);
    }
    img.to_straight()
}

/// One effect on a picture.
pub fn run_step(st: &Step, src: &Img) -> Img {
    if let Step::Tooth { values, scale, origin } = st {
        let mut bytes = src.to_straight();
        let view = fl_media::tooth::View { a: *scale, b: 0.0, c: 0.0, d: *scale, e: origin.0, f: origin.1 };
        fl_media::tooth::tooth_bytes(&mut bytes, src.w, src.h, &fl_media::tooth::tooth_params(values), &view);
        return Img::from_straight(&bytes, src.w, src.h);
    }
    let Some((x0, y0, x1, y1)) = region(st, src) else { return Img::windowed(src.w, src.h, (0, 0, 0, 0)) };
    let win = (x0, y0, x1, y1);
    match st {
        Step::Blur { sigma } => blur_in(src, *sigma, win),
        Step::Glow { sigma, rgba, strength } => glow(src, *sigma, *rgba, *strength, win),
        Step::Shadow { sigma, dx, dy, rgba } => shadow(src, *sigma, *dx, *dy, *rgba, win),
        Step::Adjust { hue, saturation, brightness, contrast } => adjust(src, *hue, *saturation, *brightness, *contrast, win),
        Step::Outline { offsets, rgba } => outline(src, offsets, *rgba, win),
        Step::Pixelate { cell, ox, oy } => pixelate(src, *cell, *ox, *oy, win),
        Step::Kernel(k) => kernel(src, k, win),
        Step::Tooth { .. } => unreachable!(),
    }
}

/// The part of the picture a step can change: the ink grown by how far the step reaches (the whole picture when it can fill it).
fn region(st: &Step, src: &Img) -> Option<(usize, usize, usize, usize)> {
    let Some(r) = reach(st) else { return Some((0, 0, src.w, src.h)) };
    let (x0, y0, x1, y1) = src.ink()?;
    let r = r.ceil() as usize;
    Some((x0.saturating_sub(r), y0.saturating_sub(r), (x1 + r).min(src.w), (y1 + r).min(src.h)))
}

// ---------------------------------------------------------------- blur

/// How a blur of this sigma is done: the picture is halved this many times (so the sigma is 6 or less) and blurred at that size.
pub fn blur_levels(sigma: f32) -> (u32, f32) {
    let (mut n, mut s) = (0u32, sigma);
    while s > DIRECT_SIGMA && n < 6 {
        s /= 2.0;
        n += 1;
    }
    (n, s)
}

/// The taps of a gaussian: `2r + 1` weights, summing to 1.
pub fn gauss_taps(sigma: f32) -> Vec<f32> {
    let r = ((sigma * 3.0).ceil() as i32).max(1);
    let mut k: Vec<f32> = (-r..=r).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

fn conv_h(src: &Img, k: &[f32]) -> Img {
    let r = (k.len() / 2) as isize;
    let (w, h) = (src.w, src.h);
    let mut out = Img::new(w, h);
    out.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            let lo = (-r).max(-(x as isize));
            let hi = r.min(w as isize - 1 - x as isize);
            for i in lo..=hi {
                let p = src.at((x as isize + i) as usize, y);
                let wt = k[(i + r) as usize];
                for c in 0..4 {
                    acc[c] += p[c] * wt;
                }
            }
            row[x * 4..x * 4 + 4].copy_from_slice(&acc);
        }
    });
    out
}

fn conv_v(src: &Img, k: &[f32]) -> Img {
    let r = (k.len() / 2) as isize;
    let (w, h) = (src.w, src.h);
    let mut out = Img::new(w, h);
    out.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let lo = (-r).max(-(y as isize));
        let hi = r.min(h as isize - 1 - y as isize);
        for j in lo..=hi {
            let wt = k[(j + r) as usize];
            let s = &src.px[((y as isize + j) as usize) * w * 4..((y as isize + j) as usize + 1) * w * 4];
            for (o, v) in row.iter_mut().zip(s) {
                *o += v * wt;
            }
        }
    });
    out
}

/// How much room the smallest picture gets on each side before it is blurred: the blurred picture goes on past the edge of the
/// view (fading, as the blur of what is cut off does), and the way back up reads those pixels instead of making them up.
pub const PAD: usize = 1;

/// Half the size, each pixel the average of the four it stands for (see-through past the edge), with `pad` see-through pixels all round.
fn down2(src: &Img, pad: usize) -> Img {
    let (w, h) = ((src.w + 1) / 2 + 2 * pad, (src.h + 1) / 2 + 2 * pad);
    let mut out = Img::new(w, h);
    out.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for (dx, dy) in [(0isize, 0isize), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = ((x as isize - pad as isize) * 2 + dx, (y as isize - pad as isize) * 2 + dy);
                if sx >= 0 && sy >= 0 && (sx as usize) < src.w && (sy as usize) < src.h {
                    let p = src.at(sx as usize, sy as usize);
                    for c in 0..4 {
                        acc[c] += p[c];
                    }
                }
            }
            for c in 0..4 {
                row[x * 4 + c] = acc[c] * 0.25;
            }
        }
    });
    out
}

/// The picture at a point (pixel centres at +0.5), mixed from the four pixels round it; see-through outside, or the edge pixel again when `clamp`.
#[inline]
pub fn bilinear(img: &Img, px: f32, py: f32, clamp: bool) -> [f32; 4] {
    let (fx, fy) = (px - 0.5, py - 0.5);
    let (ix, iy) = (fx.floor(), fy.floor());
    let (wx, wy) = (fx - ix, fy - iy);
    let mut acc = [0.0f32; 4];
    for j in 0..2 {
        let y = iy as i64 + j;
        let ky = if j == 1 { wy } else { 1.0 - wy };
        for i in 0..2 {
            let x = ix as i64 + i;
            let k = (if i == 1 { wx } else { 1.0 - wx }) * ky;
            let (cx, cy) = if clamp { (x.clamp(0, img.w as i64 - 1), y.clamp(0, img.h as i64 - 1)) } else { (x, y) };
            if cx < 0 || cy < 0 || cx >= img.w as i64 || cy >= img.h as i64 {
                continue;
            }
            let p = img.at(cx as usize, cy as usize);
            for c in 0..4 {
                acc[c] += p[c] * k;
            }
        }
    }
    acc
}

/// Blows `small` (halved `n` times from a picture `w` x `h`, with `PAD` pixels more all round) back up to `w` x `h`, mixing between its
/// pixels.
fn up(small: &Img, n: u32, w: usize, h: usize) -> Img {
    let f = (1u32 << n) as f32;
    let mut out = Img::new(w, h);
    out.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let p = bilinear(small, (x as f32 + 0.5) / f + PAD as f32, (y as f32 + 0.5) / f + PAD as f32, true);
            row[x * 4..x * 4 + 4].copy_from_slice(&p);
        }
    });
    out
}

/// A gaussian blur of all four channels. `win` is the part that can show colour (the ink and the blur's reach).
pub fn blur_in(src: &Img, sigma: f32, win: (usize, usize, usize, usize)) -> Img {
    if sigma < MIN_SIGMA {
        return src.clone();
    }
    let (n, s) = blur_levels(sigma);
    // The window starts on a multiple of the halving, so the small picture's pixels stand for the same big ones as in the whole picture.
    let m = 1usize << n;
    let (x0, y0) = (win.0 / m * m, win.1 / m * m);
    let part = src.crop(x0, y0, win.2, win.3);
    let k = gauss_taps(s);
    let blurred = if n == 0 {
        conv_v(&conv_h(&part, &k), &k)
    } else {
        let mut small = part.clone();
        for k in 0..n {
            small = down2(&small, if k + 1 == n { PAD } else { 0 });
        }
        up(&conv_v(&conv_h(&small, &k), &k), n, part.w, part.h)
    };
    let mut out = Img::windowed(src.w, src.h, (x0, y0, win.2, win.3));
    out.paste(&blurred, x0, y0);
    out
}

/// A blur of the whole picture, for the others to use.
fn blur_all(src: &Img, sigma: f32, win: (usize, usize, usize, usize)) -> Img {
    blur_in(src, sigma, win)
}

// ---------------------------------------------------------------- glow, shadow

/// `src` over `back` (both premultiplied).
#[inline]
fn over(src: &[f32], back: &[f32; 4]) -> [f32; 4] {
    let k = 1.0 - src[3];
    [src[0] + back[0] * k, src[1] + back[1] * k, src[2] + back[2] * k, src[3] + back[3] * k]
}

fn glow(src: &Img, sigma: f32, rgba: [f32; 4], strength: f32, win: (usize, usize, usize, usize)) -> Img {
    let blurred = blur_all(src, sigma, win);
    let mut out = Img::windowed(src.w, src.h, win);
    let (sx, sy, sw) = (out.sx, out.sy, out.sw);
    out.px.par_chunks_mut(sw.max(1) * 4).enumerate().for_each(|(yi, row)| {
        let y = sy + yi;
        for x in win.0..win.2 {
            let a = blurred.at(x, y)[3] * rgba[3];
            let g = [rgba[0] * a, rgba[1] * a, rgba[2] * a, a];
            // Strength above 1 stacks the glow, so it gets denser, not just wider.
            let mut acc = [0.0f32; 4];
            let mut left = strength;
            while left > 0.0 {
                let ga = left.min(1.0);
                let k = 1.0 - g[3] * ga;
                for c in 0..4 {
                    acc[c] = g[c] * ga + acc[c] * k;
                }
                left -= 1.0;
            }
            let o = over(src.at(x, y), &acc);
            row[(x - sx) * 4..(x - sx) * 4 + 4].copy_from_slice(&o);
        }
    });
    out
}

fn shadow(src: &Img, sigma: f32, dx: f32, dy: f32, rgba: [f32; 4], win: (usize, usize, usize, usize)) -> Img {
    let blurred = blur_all(src, sigma, win);
    let mut out = Img::windowed(src.w, src.h, win);
    let (sx, sy, sw) = (out.sx, out.sy, out.sw);
    out.px.par_chunks_mut(sw.max(1) * 4).enumerate().for_each(|(yi, row)| {
        let y = sy + yi;
        for x in win.0..win.2 {
            let a = bilinear(&blurred, x as f32 + 0.5 - dx, y as f32 + 0.5 - dy, false)[3] * rgba[3];
            let sh = [rgba[0] * a, rgba[1] * a, rgba[2] * a, a];
            let o = over(src.at(x, y), &sh);
            row[(x - sx) * 4..(x - sx) * 4 + 4].copy_from_slice(&o);
        }
    });
    out
}

// ---------------------------------------------------------------- the rest

/// Hue turn, colourfulness, brightness and contrast, in that order, on straight colour (`adjustPixels`).
pub fn adjust_rgb(rgb: [f32; 3], hue: f32, sat: f32, bright: f32, contrast: f32) -> [f32; 3] {
    let clamp1 = |v: f32| v.clamp(0.0, 1.0);
    let (mut r, mut g, mut b) = (rgb[0], rgb[1], rgb[2]);
    if hue % 360.0 != 0.0 {
        let rad = hue.to_radians();
        let (c, s) = (rad.cos(), rad.sin());
        let m = [0.213 + 0.787 * c - 0.213 * s, 0.715 - 0.715 * c - 0.715 * s, 0.072 - 0.072 * c + 0.928 * s, 0.213 - 0.213 * c + 0.143 * s, 0.715 + 0.285 * c + 0.14 * s, 0.072 - 0.072 * c - 0.283 * s, 0.213 - 0.213 * c - 0.787 * s, 0.715 - 0.715 * c + 0.715 * s, 0.072 + 0.928 * c + 0.072 * s];
        let (r2, g2) = (clamp1(m[0] * r + m[1] * g + m[2] * b), clamp1(m[3] * r + m[4] * g + m[5] * b));
        b = clamp1(m[6] * r + m[7] * g + m[8] * b);
        (r, g) = (r2, g2);
    }
    if sat != 1.0 {
        let t = sat;
        let m = [0.213 + 0.787 * t, 0.715 - 0.715 * t, 0.072 - 0.072 * t, 0.213 - 0.213 * t, 0.715 + 0.285 * t, 0.072 - 0.072 * t, 0.213 - 0.213 * t, 0.715 - 0.715 * t, 0.072 + 0.928 * t];
        let (r2, g2) = (clamp1(m[0] * r + m[1] * g + m[2] * b), clamp1(m[3] * r + m[4] * g + m[5] * b));
        b = clamp1(m[6] * r + m[7] * g + m[8] * b);
        (r, g) = (r2, g2);
    }
    if bright != 1.0 {
        (r, g, b) = (clamp1(r * bright), clamp1(g * bright), clamp1(b * bright));
    }
    if contrast != 1.0 {
        let off = 0.5 - 0.5 * contrast;
        (r, g, b) = (clamp1(r * contrast + off), clamp1(g * contrast + off), clamp1(b * contrast + off));
    }
    [r, g, b]
}

fn adjust(src: &Img, hue: f32, sat: f32, bright: f32, contrast: f32, win: (usize, usize, usize, usize)) -> Img {
    let mut out = Img::windowed(src.w, src.h, win);
    let (sx, sy, sw) = (out.sx, out.sy, out.sw);
    out.px.par_chunks_mut(sw.max(1) * 4).enumerate().for_each(|(yi, row)| {
        let y = sy + yi;
        for x in win.0..win.2 {
            let p = src.at(x, y);
            let a = p[3];
            if a <= 0.0 {
                continue;
            }
            // The canvas holds 8-bit straight colour here, so the colour is brought to a whole level before and after.
            let rgb = [(p[0] / a).min(1.0), (p[1] / a).min(1.0), (p[2] / a).min(1.0)];
            let c = adjust_rgb(rgb, hue, sat, bright, contrast);
            row[(x - sx) * 4..(x - sx) * 4 + 4].copy_from_slice(&[c[0] * a, c[1] * a, c[2] * a, a]);
        }
    });
    out
}

fn outline(src: &Img, offsets: &[[f32; 2]], rgba: [f32; 4], win: (usize, usize, usize, usize)) -> Img {
    let mut out = Img::windowed(src.w, src.h, win);
    let (sx, sy, sw) = (out.sx, out.sy, out.sw);
    out.px.par_chunks_mut(sw.max(1) * 4).enumerate().for_each(|(yi, row)| {
        let y = sy + yi;
        for x in win.0..win.2 {
            // The picture stamped at every offset, each laid over the last: see-through is what is left of every copy's see-through.
            let mut clear = 1.0f32;
            for o in offsets {
                clear *= 1.0 - bilinear(src, x as f32 + 0.5 - o[0], y as f32 + 0.5 - o[1], false)[3];
            }
            let a = (1.0 - clear) * rgba[3];
            let tint = [rgba[0] * a, rgba[1] * a, rgba[2] * a, a];
            let o = over(src.at(x, y), &tint);
            row[(x - sx) * 4..(x - sx) * 4 + 4].copy_from_slice(&o);
        }
    });
    out
}

/// Which halving of the picture a shrink to one pixel a square is made from: the nearest to the shrink (Skia's "nearest mip").
pub fn mip_level(cell: f32) -> usize {
    (cell.max(1.0).log2().round() as usize).min(12)
}

/// Each half size of the picture (every pixel the average of the four it stands for), as many as a shrink to `cell` needs. The first is
/// the picture halved once; the picture itself is level 0 and is not copied.
fn mip_chain(src: &Img, cell: f32) -> Vec<Img> {
    let levels = mip_level(cell);
    let mut chain: Vec<Img> = Vec::new();
    for _ in 0..levels {
        let prev = chain.last().unwrap_or(src);
        if prev.w <= 1 && prev.h <= 1 {
            break;
        }
        let (w, h) = ((prev.w / 2).max(1), (prev.h / 2).max(1));
        let mut next = Img::new(w, h);
        next.px.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let mut acc = [0.0f32; 4];
                let (x0, y0) = (x * 2, y * 2);
                let (x1, y1) = ((x0 + 1).min(prev.w - 1), (y0 + 1).min(prev.h - 1));
                for (sx, sy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                    let p = prev.at(sx, sy);
                    for c in 0..4 {
                        acc[c] += p[c] * 0.25;
                    }
                }
                row[x * 4..x * 4 + 4].copy_from_slice(&acc);
            }
        });
        chain.push(next);
    }
    chain
}

/// One bilinear look at a level of the chain, at (`x`, `y`) in the picture's own pixels.
fn mip_bilinear(level: &Img, scale: f32, x: f32, y: f32) -> [f32; 4] {
    let (u, v) = (x / scale - 0.5, y / scale - 0.5);
    let (i0, j0) = (u.floor(), v.floor());
    let (fx, fy) = (u - i0, v - j0);
    let at = |i: f32, j: f32| -> [f32; 4] {
        let (i, j) = ((i.max(0.0) as usize).min(level.w - 1), (j.max(0.0) as usize).min(level.h - 1));
        let p = level.at(i, j);
        [p[0], p[1], p[2], p[3]]
    };
    let (a, b, c, d) = (at(i0, j0), at(i0 + 1.0, j0), at(i0, j0 + 1.0), at(i0 + 1.0, j0 + 1.0));
    let mut out = [0.0f32; 4];
    for k in 0..4 {
        out[k] = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy;
    }
    out
}

/// What a canvas shrink to `1 / cell` finds at a point: the level of the chain nearest the shrink, looked at with a bilinear filter.
fn mip_sample(src: &Img, chain: &[Img], cell: f32, x: f32, y: f32) -> [f32; 4] {
    let n = mip_level(cell);
    // A picture of one pixel has no smaller halving: the last one there is stands for every level after it.
    match n {
        0 => mip_bilinear(src, 1.0, x, y),
        _ => mip_bilinear(&chain[(n - 1).min(chain.len() - 1)], (1usize << n) as f32, x, y),
    }
}

/// The squares of `cell` pixels from (`ox`, `oy`): each is what a canvas shrink finds at its middle (the picture halved to nearly the
/// square's size, looked at with a bilinear filter, which is a little softer than the plain average and spreads a colour a little into the
/// squares beside it), and every pixel takes the square it is in.
fn pixelate(src: &Img, cell: f32, ox: f32, oy: f32, win: (usize, usize, usize, usize)) -> Img {
    let cw = ((src.w as f32 - ox) / cell).ceil().max(1.0) as usize;
    let ch = ((src.h as f32 - oy) / cell).ceil().max(1.0) as usize;
    let (c0x, c0y) = (((win.0 as f32 - ox) / cell).floor().max(0.0) as usize, ((win.1 as f32 - oy) / cell).floor().max(0.0) as usize);
    let (c1x, c1y) = ((((win.2 as f32 - ox) / cell).ceil() as usize).min(cw), (((win.3 as f32 - oy) / cell).ceil() as usize).min(ch));
    let mut cells = vec![[0.0f32; 4]; cw * ch];
    let chain = mip_chain(src, cell);
    cells.par_chunks_mut(cw).enumerate().for_each(|(j, row)| {
        if j < c0y || j >= c1y {
            return;
        }
        for (i, cellpx) in row.iter_mut().enumerate().take(c1x).skip(c0x) {
            let (cx, cy) = (ox + (i as f32 + 0.5) * cell, oy + (j as f32 + 0.5) * cell);
            *cellpx = if cx < 0.0 || cy < 0.0 || cx > src.w as f32 || cy > src.h as f32 { [0.0; 4] } else { mip_sample(src, &chain, cell, cx, cy) };
        }
    });
    let mut out = Img::windowed(src.w, src.h, win);
    let (sx, sy, sw) = (out.sx, out.sy, out.sw);
    out.px.par_chunks_mut(sw.max(1) * 4).enumerate().for_each(|(yi, row)| {
        let y = sy + yi;
        let j = (((y as f32 + 0.5 - oy) / cell).floor().max(0.0) as usize).min(ch - 1);
        for x in win.0..win.2 {
            let i = (((x as f32 + 0.5 - ox) / cell).floor().max(0.0) as usize).min(cw - 1);
            row[(x - sx) * 4..(x - sx) * 4 + 4].copy_from_slice(&cells[j * cw + i]);
        }
    });
    out
}

// ---------------------------------------------------------------- the per-pixel kernels

/// The hash both paths use: three whole numbers in, 32 random bits out.
pub fn hash3(x: i32, y: i32, z: i32) -> u32 {
    let mut h = (x.wrapping_mul(374761393u32 as i32) as u32).wrapping_add(y.wrapping_mul(668265263u32 as i32) as u32).wrapping_add(z.wrapping_mul(2246822519u32 as i32) as u32);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

/// `hash3` as a number from 0 up to (not including) 1.
pub fn hash01(x: i32, y: i32, z: i32) -> f32 {
    (hash3(x, y, z) >> 8) as f32 / 16777216.0
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn kernel(src: &Img, p: &KernelParams, win: (usize, usize, usize, usize)) -> Img {
    let mut out = Img::windowed(src.w, src.h, win);
    let (sx, sy, sw) = (out.sx, out.sy, out.sw);
    out.px.par_chunks_mut(sw.max(1) * 4).enumerate().for_each(|(yi, row)| {
        let y = sy + yi;
        for x in win.0..win.2 {
            let o = kernel_pixel(src, p, x, y);
            row[(x - sx) * 4..(x - sx) * 4 + 4].copy_from_slice(&o);
        }
    });
    out
}

/// One pixel of a kernel effect (the shaders repeat this).
pub fn kernel_pixel(src: &Img, p: &KernelParams, x: usize, y: usize) -> [f32; 4] {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    match p.kind {
        KernelKind::Grain => {
            let [k, cell, gx, gy] = p.a;
            let colourful = p.b[0];
            let s = src.at(x, y);
            let a = s[3];
            if a <= 0.0 {
                return [0.0; 4];
            }
            let cx = ((px - gx) / cell).floor() as i32;
            let cy = ((py - gy) / cell).floor() as i32;
            let base = p.i.wrapping_mul(4);
            let l = hash01(cx, cy, base) * 2.0 - 1.0;
            let mut o = [0.0, 0.0, 0.0, a];
            for c in 0..3 {
                let n = l + (hash01(cx, cy, base.wrapping_add(1 + c as i32)) * 2.0 - 1.0 - l) * colourful;
                o[c] = (s[c] + n * k * a).clamp(0.0, a);
            }
            o
        }
        KernelKind::Wave => {
            let [amp, freq, phase, ripple] = p.a;
            let [dx, dy, ux, uy] = p.b;
            let [ox, oy] = p.c;
            let t = ((px - ox) * ux + (py - oy) * uy) * freq + phase;
            let s = t.sin() * amp;
            let c = t.cos() * amp * ripple;
            bilinear(src, px + dx * s + ux * c, py + dy * s + uy * c, true)
        }
        KernelKind::Fringe => {
            let [sx, sy, _, _] = p.a;
            let r = bilinear(src, px - sx, py - sy, true);
            let g = bilinear(src, px, py, true);
            let b = bilinear(src, px + sx, py + sy, true);
            [r[0], g[1], b[2], r[3].max(g[3]).max(b[3])]
        }
        KernelKind::Vignette => {
            let [cx, cy, hx, hy] = p.a;
            let [cr, cg, cb, amount] = p.b;
            let [e0, e1] = p.c;
            let (nx, ny) = ((px - cx) / hx, (py - cy) / hy);
            let k = amount * smoothstep(e0, e1, (nx * nx + ny * ny).sqrt() * std::f32::consts::FRAC_1_SQRT_2);
            let s = src.at(x, y);
            [cr * k + s[0] * (1.0 - k), cg * k + s[1] * (1.0 - k), cb * k + s[2] * (1.0 - k), k + s[3] * (1.0 - k)]
        }
        KernelKind::MotionBlur => {
            let [dx, dy, from, to] = p.a;
            let n = p.n.max(1);
            let step = if n > 1 { (to - from) / (n - 1) as f32 } else { 0.0 };
            let mut acc = [0.0f32; 4];
            for i in 0..n {
                let s = from + step * i as f32;
                let v = bilinear(src, px + dx * s, py + dy * s, true);
                for c in 0..4 {
                    acc[c] += v[c];
                }
            }
            acc.map(|v| v / n as f32)
        }
    }
}
