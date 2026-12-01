//! Animated GIF (`src/export/gif.ts`): one global palette worked out from sampled frames, then every frame mapped onto it
//! (optionally dithered). The bytes come from `gifenc`, which writes what gifenc writes.

use crate::gifenc::{quantize, FrameOpts, GifEncoder, Palette};
use std::collections::{HashMap, HashSet};

pub const GIF_MAX_FPS: f64 = 50.0;

#[derive(Clone, Copy, Debug)]
pub struct GifOptions {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Repeat for ever (true) or play once.
    pub r#loop: bool,
    /// Pixels that are mostly see-through become the GIF's transparent colour.
    pub transparent: bool,
    /// Spread colour errors over neighbouring pixels so gradients look smoother.
    pub dither: bool,
}

fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Frame delays in milliseconds (multiples of 10, since GIF counts in hundredths of a second). Rounded cumulatively so the total
/// length stays true.
pub fn gif_delays(count: usize, fps: f64) -> Vec<u32> {
    let mut out = Vec::with_capacity(count);
    let mut prev = 0.0f64;
    for i in 0..count {
        let t = round(((i + 1) as f64 * 100.0) / fps.min(GIF_MAX_FPS));
        // Below two hundredths many viewers play a frame at a tenth of a second, so never go under.
        let d = (t - prev).max(2.0);
        out.push((d * 10.0) as u32);
        prev += d;
    }
    out
}

/// Up to `n` frame numbers spread evenly across `count`, always including the first and last.
pub fn sample_frames(count: usize, n: usize) -> Vec<usize> {
    if count <= n {
        return (0..count).collect();
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for i in 0..n {
        let k = round((i * (count - 1)) as f64 / (n - 1) as f64) as usize;
        if seen.insert(k) {
            out.push(k);
        }
    }
    out
}

const MAX_SAMPLE_PIXELS: usize = 600_000;

/// The palette for the whole GIF. With transparency, index 0 is reserved for "see-through" and 255 colours remain. When the
/// sampled frames use few enough colours (pixel art, flat colour), they are used exactly.
pub fn build_palette(samples: &[&[u8]], transparent: bool) -> Palette {
    let max = if transparent { 255 } else { 256 };
    let mut exact: Vec<[u8; 3]> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    let mut too_many = false;
    let mut opaque_pixels = 0usize;
    for s in samples {
        for p in s.chunks_exact(4) {
            if transparent && p[3] < 128 {
                continue;
            }
            opaque_pixels += 1;
            if too_many {
                continue;
            }
            let k = ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32;
            if seen.insert(k) {
                exact.push([p[0], p[1], p[2]]);
                if exact.len() > max {
                    too_many = true;
                }
            }
        }
    }
    let mut colours: Palette = if !too_many {
        exact
    } else {
        // Pool the opaque pixels of every sample (thinned out if there are a lot) and let the quantiser pick the colours.
        let step = opaque_pixels.div_ceil(MAX_SAMPLE_PIXELS).max(1);
        let mut pool: Vec<u8> = Vec::with_capacity(opaque_pixels.div_ceil(step) * 4 + 4);
        let mut seen_n = 0usize;
        for s in samples {
            for p in s.chunks_exact(4) {
                if transparent && p[3] < 128 {
                    continue;
                }
                let take = seen_n % step == 0;
                seen_n += 1;
                if !take {
                    continue;
                }
                pool.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        // gifenc reads the pool's whole buffer, which today's code makes one pixel longer than what it filled: that last, empty
        // pixel counts as one black one. Kept, so the same pictures give the same palette.
        pool.extend_from_slice(&[0, 0, 0, 0]);
        quantize(&pool, max)
    };
    if colours.is_empty() {
        colours = vec![[0, 0, 0]];
    }
    if transparent {
        colours.insert(0, [0, 0, 0]);
    }
    colours
}

/// Maps colours to palette indexes, remembering answers (flat art asks about the same few colours over and over).
struct Mapper<'a> {
    palette: &'a Palette,
    first: usize,
    cache: HashMap<u32, u8>,
}

impl<'a> Mapper<'a> {
    fn new(palette: &'a Palette, first: usize) -> Mapper<'a> {
        Mapper { palette, first, cache: HashMap::new() }
    }

    fn map(&mut self, r: i32, g: i32, b: i32) -> u8 {
        let k = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
        if let Some(h) = self.cache.get(&k) {
            return *h;
        }
        let mut best = self.first;
        let mut best_d = i64::MAX;
        for i in self.first..self.palette.len() {
            let p = self.palette[i];
            let (dr, dg, db) = (p[0] as i64 - r as i64, p[1] as i64 - g as i64, p[2] as i64 - b as i64);
            // A little weight towards green and away from blue, which is how eyes see it.
            let d = dr * dr * 2 + dg * dg * 4 + db * db * 3;
            if d < best_d {
                best_d = d;
                best = i;
                if d == 0 {
                    break;
                }
            }
        }
        if self.cache.len() > 300_000 {
            self.cache.clear();
        }
        self.cache.insert(k, best as u8);
        best as u8
    }
}

/// One frame as palette indexes.
pub fn index_frame(rgba: &[u8], width: usize, height: usize, palette: &Palette, transparent: bool, dither: bool) -> Vec<u8> {
    let first = usize::from(transparent);
    let mut map = Mapper::new(palette, first);
    let mut out = vec![0u8; width * height];
    if !dither {
        for (p, px) in rgba.chunks_exact(4).enumerate() {
            out[p] = if transparent && px[3] < 128 { 0 } else { map.map(px[0] as i32, px[1] as i32, px[2] as i32) };
        }
        return out;
    }
    // Floyd-Steinberg: each pixel's leftover colour error is shared with the pixels to its right and below. The error rows are
    // 32-bit floats, as today's are.
    let mut cur = vec![0f32; (width + 2) * 3];
    let mut next = vec![0f32; (width + 2) * 3];
    for y in 0..height {
        next.fill(0.0);
        for x in 0..width {
            let i = (y * width + x) * 4;
            if transparent && rgba[i + 3] < 128 {
                out[y * width + x] = 0;
                continue;
            }
            let e = (x + 1) * 3;
            let clamp = |v: f64| round(v).clamp(0.0, 255.0) as i32;
            let r = clamp(rgba[i] as f64 + cur[e] as f64);
            let g = clamp(rgba[i + 1] as f64 + cur[e + 1] as f64);
            let b = clamp(rgba[i + 2] as f64 + cur[e + 2] as f64);
            let idx = map.map(r, g, b);
            out[y * width + x] = idx;
            let p = palette[idx as usize];
            let errs = [(r - p[0] as i32) as f64, (g - p[1] as i32) as f64, (b - p[2] as i32) as f64];
            for c in 0..3 {
                let err = errs[c];
                cur[e + 3 + c] = (cur[e + 3 + c] as f64 + (err * 7.0) / 16.0) as f32;
                next[e - 3 + c] = (next[e - 3 + c] as f64 + (err * 3.0) / 16.0) as f32;
                next[e + c] = (next[e + c] as f64 + (err * 5.0) / 16.0) as f32;
                next[e + 3 + c] = (next[e + 3 + c] as f64 + err / 16.0) as f32;
            }
        }
        std::mem::swap(&mut cur, &mut next);
    }
    out
}

/// Writes frames one at a time, so a long animation never has to sit in memory all at once.
pub struct GifWriter {
    enc: GifEncoder,
    opts: GifOptions,
    palette: Palette,
    delays: Vec<u32>,
    n: usize,
}

impl GifWriter {
    pub fn new(opts: GifOptions, palette: Palette, frame_count: usize) -> GifWriter {
        GifWriter { enc: GifEncoder::new(), opts, palette, delays: gif_delays(frame_count, opts.fps), n: 0 }
    }

    pub fn add_frame(&mut self, rgba: &[u8]) {
        let o = self.opts;
        let index = index_frame(rgba, o.width as usize, o.height as usize, &self.palette, o.transparent, o.dither);
        let delay = self.delays[self.n.min(self.delays.len() - 1)];
        let pal = (self.n == 0).then_some(&self.palette);
        // See-through frames wipe to the background before the next one is drawn; solid ones just paint over.
        self.enc.write_frame(&index, o.width, o.height, &FrameOpts { delay_ms: delay, transparent: o.transparent, palette: pal, repeat_forever: o.r#loop, dispose: if o.transparent { 2 } else { 1 } });
        self.n += 1;
    }

    pub fn finish(self) -> Vec<u8> {
        self.enc.finish()
    }
}

/// All in one go, for small jobs and tests.
pub fn encode_gif(frames: &[&[u8]], opts: GifOptions) -> Vec<u8> {
    let samples: Vec<&[u8]> = sample_frames(frames.len(), 24).into_iter().map(|i| frames[i]).collect();
    let palette = build_palette(&samples, opts.transparent);
    let mut w = GifWriter::new(opts, palette, frames.len());
    for f in frames {
        w.add_frame(f);
    }
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_add_up_and_never_go_under_two_hundredths() {
        assert_eq!(gif_delays(3, 12.0), vec![80, 90, 80]);
        assert_eq!(gif_delays(24, 12.0).iter().sum::<u32>(), 2000);
        assert!(gif_delays(5, 100.0).iter().all(|d| *d == 20));
    }

    #[test]
    fn samples_spread_across_the_frames() {
        assert_eq!(sample_frames(3, 24), vec![0, 1, 2]);
        let s = sample_frames(100, 24);
        assert_eq!((s[0], *s.last().unwrap(), s.len()), (0, 99, 24));
    }

    #[test]
    fn flat_art_keeps_its_colours_exactly() {
        let px: Vec<u8> = [[10u8, 20, 30, 255], [200, 100, 50, 255], [0, 0, 0, 0]].concat();
        assert_eq!(build_palette(&[&px], false), vec![[10, 20, 30], [200, 100, 50], [0, 0, 0]]);
        assert_eq!(build_palette(&[&px], true), vec![[0, 0, 0], [10, 20, 30], [200, 100, 50]]);
    }
}
